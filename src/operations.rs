// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The file operations that run, what can be undone, and which files were copied or cut. All
//! windows share this, so files can go from one window to another.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext, ClipboardEntry, ClipboardItem, Context, Entity, EventEmitter, Global,
    SharedString, Window, WindowId,
};

use crate::file_ops::{
    self, Change, Choice, Conflict, Event, Handle, Item, Job, Kind, Problem, Progress, name_of,
};
use crate::format;
use crate::remote::{is_address, transfer};
use crate::wormhole_panel::Speed;

const ON_SERVER: &str = "Changes on a server cannot be undone";
const UNDO_STEPS: usize = 50;
/// Shorter operations do not show up at all.
const SHOW_AFTER: Duration = Duration::from_millis(400);

pub struct Operations {
    pub running: Vec<Running>,
    /// Finished operations with something to tell.
    pub outcomes: Vec<Outcome>,
    history: VecDeque<Step>,
    clip: Option<Clip>,
    /// Asks before this window closes.
    pub closing: Option<WindowId>,
    count: usize,
}

pub struct Running {
    pub id: usize,
    pub title: SharedString,
    /// The window that started it.
    pub window: WindowId,
    pub progress: Progress,
    pub speed: Speed,
    pub conflict: Option<Conflict>,
    /// Long enough to be shown.
    pub is_long: bool,
    pub is_stopping: bool,
    handle: Handle,
    work: Work,
    /// Folders whose content changes.
    folders: Vec<PathBuf>,
}

pub struct Outcome {
    pub id: usize,
    pub window: WindowId,
    pub title: SharedString,
    pub problems: Vec<Problem>,
}

struct Step {
    changes: Vec<Change>,
    /// Said when nothing, or not everything, can be undone.
    note: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Transfer {
        cut: bool,
    },
    Trash,
    Undo,
    /// Something on a server changes.
    Server,
    /// A changed file goes back to its server.
    Upload,
}

struct Clip {
    paths: Rc<HashSet<PathBuf>>,
    /// In the order they were listed.
    list: Vec<PathBuf>,
    cut: bool,
    /// As long as the clipboard of the system holds this, nothing else was copied.
    text: String,
}

/// Files in the clipboard.
pub struct Clipped {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// A picture that another program copied, without a file.
pub struct Picture {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// The files changed. Windows that show one of the folders read it again.
pub struct Finished {
    /// Of the operation. 0 for a step that was done without one.
    pub id: usize,
    pub window: WindowId,
    pub folders: Vec<PathBuf>,
    /// The new files, to select them.
    pub results: Vec<PathBuf>,
}

impl EventEmitter<Finished> for Operations {}

impl Running {
    /// Whether it puts a changed file back on its server.
    pub fn is_upload(&self) -> bool {
        self.work == Work::Upload
    }
}

struct Shared(Entity<Operations>);

impl Global for Shared {}

impl Operations {
    /// The one of this app.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let new = cx.new(|_| Self {
            running: Vec::new(),
            outcomes: Vec::new(),
            history: VecDeque::new(),
            clip: None,
            closing: None,
            count: 0,
        });
        cx.set_global(Shared(new.clone()));
        new
    }

    // Clipboard

    pub fn set_clip(&mut self, paths: Vec<PathBuf>, cut: bool, cx: &mut Context<Self>) {
        let text = write_links(&paths);
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.clip = Some(Clip {
            paths: Rc::new(paths.iter().cloned().collect()),
            list: paths,
            cut,
            text,
        });
        cx.notify();
    }

    /// What can be pasted, also from other programs.
    pub fn clipped(&self, cx: &App) -> Option<Clipped> {
        let item = cx.read_from_clipboard()?;
        let text = item.text().unwrap_or_default();
        if let Some(clip) = self.clip.as_ref().filter(|clip| clip.text == text) {
            return Some(Clipped {
                paths: clip.list.clone(),
                cut: clip.cut,
            });
        }
        let files = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
            _ => None,
        });
        let paths = files.or_else(|| read_links(&text))?;
        (!paths.is_empty()).then_some(Clipped { paths, cut: false })
    }

    /// A copied picture, such as a screenshot. Text is more likely what was meant if there is both.
    pub fn picture(cx: &App) -> Option<Picture> {
        let item = cx.read_from_clipboard()?;
        if item.text().is_some() {
            return None;
        }
        let entries = item.entries();
        let image = entries.iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) if !image.bytes.is_empty() => Some(image),
            _ => None,
        })?;
        let name = entries.iter().find_map(|entry| match entry {
            ClipboardEntry::String(name) => name.metadata_json::<String>(),
            _ => None,
        });
        Some(Picture {
            name: picture_name(name.as_deref(), image.format.extension()),
            bytes: image.bytes.clone(),
        })
    }

    /// Files that will move when they are pasted.
    pub fn cut_files(&self) -> Option<Rc<HashSet<PathBuf>>> {
        let clip = self.clip.as_ref().filter(|clip| clip.cut)?;
        Some(clip.paths.clone())
    }

    /// Takes back a cut that was not pasted yet. False when there is none.
    fn undo_cut(&mut self, cx: &mut Context<Self>) -> bool {
        if self.cut_files().is_none() {
            return false;
        }
        // After something else was copied, only the marks on the files are left.
        let was_waiting = self.clipped(cx).is_some_and(|clipped| clipped.cut);
        self.end_cut(cx);
        was_waiting
    }

    /// Cut files can be pasted once.
    pub fn end_cut(&mut self, cx: &mut Context<Self>) {
        let is_ours = self.clipped(cx).is_some_and(|clipped| clipped.cut);
        if is_ours {
            cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        }
        self.clip = None;
        cx.notify();
    }

    // Running

    /// Copies or moves into a folder.
    pub fn transfer(
        &mut self,
        kind: Kind,
        paths: Vec<PathBuf>,
        dir: &Path,
        window: WindowId,
        cx: &mut Context<Self>,
    ) {
        let what = describe(&paths);
        let title = match kind {
            Kind::Copy => format!("Copying {what} to {}", name_of(dir)),
            Kind::Move => format!("Moving {what} to {}", name_of(dir)),
        };
        let mut folders = vec![dir.to_path_buf()];
        if kind == Kind::Move {
            folders.extend(parents(&paths));
        }
        let item = |from: PathBuf| {
            // Without a name it is a whole disk, and the operation explains that.
            let to = dir.join(from.file_name().unwrap_or_default());
            Item { from, to }
        };
        let on_server = is_address(dir) || paths.iter().any(|path| is_address(path));
        let items = paths.into_iter().map(item).collect();
        if on_server {
            let started = transfer::start(transfer::Task::Transfer(kind, items));
            self.begin(Work::Server, title, started, folders, window, cx);
            return;
        }
        let cut = kind == Kind::Move;
        let started = file_ops::start(Job::Transfer(kind, items));
        self.begin(Work::Transfer { cut }, title, started, folders, window, cx);
    }

    /// Deletes files on servers for ever. The user has been asked.
    pub fn delete(&mut self, paths: Vec<PathBuf>, window: WindowId, cx: &mut Context<Self>) {
        let title = format!("Deleting {}", describe(&paths));
        let folders = parents(&paths);
        let started = transfer::start(transfer::Task::Delete(paths));
        self.begin(Work::Server, title, started, folders, window, cx);
    }

    /// Copies a file from a server to `to`, to open it there. Returns the id of the operation.
    pub fn fetch(
        &mut self,
        from: PathBuf,
        to: PathBuf,
        window: WindowId,
        cx: &mut Context<Self>,
    ) -> usize {
        let title = format!("Opening “{}”", name_of(&from));
        let items = vec![Item { from, to }];
        let started = transfer::start(transfer::Task::Transfer(Kind::Copy, items));
        self.begin(Work::Undo, title, started, Vec::new(), window, cx)
    }

    /// Puts a changed file back on its server. Returns the id of the operation.
    pub fn upload(
        &mut self,
        file: &crate::remote::opened::Opened,
        window: WindowId,
        cx: &mut Context<Self>,
    ) -> usize {
        let title = format!("Uploading “{}”", name_of(&file.address));
        let folders = parents(std::slice::from_ref(&file.address));
        let started = transfer::start(transfer::Task::Upload {
            from: file.path.clone(),
            to: file.address.clone(),
            opened: file.server.clone(),
        });
        self.begin(Work::Upload, title, started, folders, window, cx)
    }

    pub fn trash(&mut self, paths: Vec<PathBuf>, window: WindowId, cx: &mut Context<Self>) {
        let title = format!("Moving {} to the trash", describe(&paths));
        let folders = parents(&paths);
        let started = file_ops::start(Job::Trash(paths));
        self.begin(Work::Trash, title, started, folders, window, cx);
    }

    /// Takes back the last step. The error is for the user.
    pub fn undo(&mut self, window: WindowId, cx: &mut Context<Self>) -> Result<(), String> {
        if self.undo_cut(cx) {
            return Ok(());
        }
        let Some(step) = self.history.pop_back() else {
            return Err("There is nothing to undo".into());
        };
        if step.changes.is_empty() {
            return Err(step.note.unwrap_or_else(|| "This cannot be undone".into()));
        }
        let paths = step.changes.iter().flat_map(|change| match change {
            Change::Made { path, .. } | Change::RemovedFolder(path) => vec![path.clone()],
            Change::Moved { from, to, .. } => vec![from.clone(), to.clone()],
            Change::Trashed(kept) => vec![kept.original.clone()],
        });
        let folders = parents(&paths.collect::<Vec<_>>());
        let started = file_ops::start(Job::Undo(step.changes));
        self.begin(Work::Undo, "Undoing".into(), started, folders, window, cx);
        step.note.map_or(Ok(()), Err)
    }

    /// Remembers a step that was done without `begin`, and tells all windows.
    pub fn did(
        &mut self,
        change: Option<Change>,
        path: PathBuf,
        window: WindowId,
        cx: &mut Context<Self>,
    ) {
        if let Some(change) = change {
            self.remember(vec![change], None);
        } else if is_address(&path) {
            self.remember(Vec::new(), Some(ON_SERVER.into()));
        }
        cx.emit(Finished {
            id: 0,
            window,
            folders: parents(std::slice::from_ref(&path)),
            results: vec![path],
        });
        cx.notify();
    }

    fn remember(&mut self, changes: Vec<Change>, note: Option<String>) {
        if changes.is_empty() && note.is_none() {
            return;
        }
        self.history.push_back(Step { changes, note });
        if self.history.len() > UNDO_STEPS {
            self.history.pop_front();
        }
    }

    fn begin(
        &mut self,
        work: Work,
        title: String,
        started: std::io::Result<Handle>,
        mut folders: Vec<PathBuf>,
        window: WindowId,
        cx: &mut Context<Self>,
    ) -> usize {
        folders.sort();
        folders.dedup();
        self.count += 1;
        let id = self.count;
        let handle = match started {
            Ok(handle) => handle,
            Err(error) => {
                let problem = Problem {
                    path: PathBuf::new(),
                    text: format!("Cannot start: {error}"),
                };
                self.outcomes.push(Outcome {
                    id,
                    window,
                    title: title.into(),
                    problems: vec![problem],
                });
                cx.notify();
                return id;
            }
        };
        let events = handle.events.clone();
        self.running.push(Running {
            id,
            title: title.into(),
            window,
            progress: Progress::default(),
            speed: Speed::default(),
            conflict: None,
            is_long: false,
            is_stopping: false,
            handle,
            work,
            folders,
        });
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let updated = this.update(cx, |this, cx| this.on_event(id, event, cx));
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOW_AFTER).await;
            this.update(cx, |this, cx| {
                if let Some(running) = this.find(id) {
                    running.is_long = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
        id
    }

    fn find(&mut self, id: usize) -> Option<&mut Running> {
        self.running.iter_mut().find(|running| running.id == id)
    }

    fn on_event(&mut self, id: usize, event: Event, cx: &mut Context<Self>) {
        let Some(running) = self.find(id) else { return };
        match event {
            Event::Progress(progress) => {
                running.speed.add(Instant::now(), progress.bytes);
                running.progress = progress;
            }
            Event::Conflict(conflict) => running.conflict = Some(conflict),
            Event::Done(report) => {
                let ix = self.running.iter().position(|running| running.id == id);
                let Some(running) = ix.map(|ix| self.running.remove(ix)) else {
                    return;
                };
                if !report.problems.is_empty() {
                    self.outcomes.push(Outcome {
                        id,
                        window: running.window,
                        title: format!("Problem while {}", lower_first(&running.title)).into(),
                        problems: report.problems,
                    });
                }
                let note = match (running.work, report.replaced) {
                    (Work::Trash, _) if report.changes.is_empty() => {
                        Some("Open the trash to put these files back".into())
                    }
                    (Work::Transfer { .. }, 1) => {
                        Some("One replaced file cannot be brought back".into())
                    }
                    (Work::Transfer { .. }, replaced @ 2..) => {
                        Some(format!("{replaced} replaced files cannot be brought back"))
                    }
                    (Work::Server | Work::Upload, _) if report.changes.is_empty() => {
                        Some(ON_SERVER.into())
                    }
                    (Work::Server, 1) => Some("One replaced file cannot be brought back".into()),
                    (Work::Server, replaced @ 2..) => {
                        Some(format!("{replaced} replaced files cannot be brought back"))
                    }
                    _ => None,
                };
                if running.work != Work::Undo {
                    self.remember(report.changes, note);
                }
                let mut folders = running.folders;
                folders.extend(parents(&report.results));
                cx.emit(Finished {
                    id,
                    window: running.window,
                    folders,
                    results: report.results,
                });
            }
        }
        cx.notify();
    }

    pub fn answer(&mut self, id: usize, choice: Choice, all: bool, cx: &mut Context<Self>) {
        if let Some(running) = self.find(id)
            && running.conflict.take().is_some()
        {
            running.handle.answer(choice, all);
            cx.notify();
        }
    }

    pub fn cancel(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(running) = self.find(id) {
            running.conflict = None;
            running.is_stopping = true;
            running.handle.cancel();
            cx.notify();
        }
    }

    pub fn dismiss(&mut self, id: usize, cx: &mut Context<Self>) {
        self.outcomes.retain(|outcome| outcome.id != id);
        cx.notify();
    }
}

/// Whether something of `owner` belongs into this window: its own, or that of a closed one.
pub fn belongs_here(owner: WindowId, here: WindowId, cx: &App) -> bool {
    owner == here
        || !cx
            .windows()
            .iter()
            .any(|window| window.window_id() == owner)
}

/// Asks first if closing this window would stop an operation.
pub fn may_close(window: &mut Window, cx: &mut App) -> bool {
    let here = window.window_handle().window_id();
    let is_last = crate::window::open_ones(cx).all(|other| other.window_id() == here);
    let operations = Operations::of(cx);
    if !is_last || operations.read(cx).running.is_empty() {
        return true;
    }
    operations.update(cx, |operations, cx| {
        operations.closing = Some(here);
        cx.notify();
    });
    false
}

/// For the last window: stops what is running and lets it clean up before the app ends or waits.
pub fn stop_and_quit(cx: &mut App) {
    let operations = Operations::of(cx);
    operations.update(cx, |operations, cx| {
        let ids: Vec<_> = operations
            .running
            .iter()
            .map(|running| running.id)
            .collect();
        for id in ids {
            operations.cancel(id, cx);
        }
    });
    cx.spawn(async move |cx| {
        while operations.read_with(cx, |operations, _| !operations.running.is_empty()) {
            let timer = cx.background_executor().timer(Duration::from_millis(20));
            timer.await;
        }
        cx.update(|cx| {
            // Another window can have been opened in the meantime.
            if crate::window::is_any_open(cx) {
                return;
            }
            #[cfg(target_os = "linux")]
            if crate::resident::stay(cx) {
                return;
            }
            cx.quit();
        });
    })
    .detach();
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().into_iter().flat_map(char::to_lowercase);
    first.chain(chars).collect()
}

fn parents(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut parents: Vec<_> = paths
        .iter()
        .filter_map(|path| path.parent())
        .map(Path::to_path_buf)
        .collect();
    parents.dedup();
    parents
}

/// `“a.txt”` or `3 items`.
pub fn describe(paths: &[PathBuf]) -> String {
    match paths {
        [path] => format!("“{}”", name_of(path)),
        paths => format::count(paths.len(), "item", "items"),
    }
}

// Links as text. GPUI only shares text with other programs on Linux.

/// The name comes from another program, so it must not lead out of the folder or hide the file.
fn picture_name(suggested: Option<&str>, ending: &str) -> String {
    let name = suggested.unwrap_or_default().trim();
    let is_known = |ending: &str| gpui::Img::extensions().contains(&&*ending.to_lowercase());
    // Only the ending of a picture goes, since the format may be another one here.
    let stem = match name.rsplit_once('.') {
        Some((stem, old)) if is_known(old) => stem,
        _ => name,
    };
    let name = format!("{stem}.{ending}");
    let is_bad = stem.is_empty()
        || stem.starts_with('.')
        || name.chars().any(|c| c.is_control() || c == '\\')
        || crate::file_ops::name_problem(&name).is_some();
    if is_bad {
        return format!("Picture.{ending}");
    }
    name
}

fn write_links(paths: &[PathBuf]) -> String {
    let links: Vec<_> = paths.iter().map(|path| write_link(path)).collect();
    links.join("\n")
}

fn write_link(path: &Path) -> String {
    if is_address(path) {
        return path.display().to_string();
    }
    let mut link = String::from("file://");
    if cfg!(windows) {
        link.push('/');
    }
    for &byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'\\' if cfg!(windows) => link.push('/'),
            b':' if cfg!(windows) => link.push(':'),
            b'/' | b'-' | b'_' | b'.' | b'~' => link.push(byte.into()),
            byte if byte.is_ascii_alphanumeric() => link.push(byte.into()),
            byte => link.push_str(&format!("%{byte:02X}")),
        }
    }
    link
}

/// Only text that is nothing but links to files. A copied path stays a text.
fn read_links(text: &str) -> Option<Vec<PathBuf>> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(read_link).collect()
}

fn read_link(link: &str) -> Option<PathBuf> {
    let path = link.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let path = path.strip_prefix('/')?;
    let mut bytes = if cfg!(windows) { vec![] } else { vec![b'/'] };
    let mut rest = path.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let hex = std::str::from_utf8(rest.get(..2)?).ok()?;
        bytes.push(u8::from_str_radix(hex, 16).ok()?);
        rest = &rest[2..];
    }
    if bytes.contains(&0) {
        return None;
    }
    let path = path_of(bytes)?;
    // `..` would lead somewhere else than it seems.
    let is_plain = |part| !matches!(part, std::path::Component::ParentDir);
    path.components().all(is_plain).then_some(path)
}

#[cfg(unix)]
fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(bytes).into())
}

#[cfg(not(unix))]
fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    Some(String::from_utf8(bytes).ok()?.replace('/', "\\").into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_links() {
        use std::os::unix::ffi::OsStringExt;
        let odd = PathBuf::from(std::ffi::OsString::from_vec(b"/a/\xff\n b%20".to_vec()));
        let paths = vec![PathBuf::from("/home/me/ä b.txt"), odd];
        let text = write_links(&paths);
        assert!(text.starts_with("file:///home/me/%C3%A4%20b.txt\nfile:///a/%FF%0A"));
        assert_eq!(read_links(&text), Some(paths));
        let one = |text| read_links(text).filter(|paths| !paths.is_empty());
        assert_eq!(one("file://localhost/a\r\n"), Some(vec!["/a".into()]));
        for text in [
            "",
            "/home/me",
            "file:///a\ntext",
            "file://server/a",
            "file:///a%0",
            "file:///a%00",
            "file:///a/%2E%2E/b",
            "https://a.org",
        ] {
            assert_eq!(one(text), None, "{text}");
        }
    }
}

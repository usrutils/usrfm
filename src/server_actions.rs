// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What can be done with files on servers: rename, new files, and opening them. An opened file is
//! a copy on this computer. When a program saves it, usrfm offers to upload it.

use std::io;

use gpui::{AnyElement, App, Div, Global, WindowId};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use super::*;
use crate::file_ops::name_of;
use crate::operations::{Finished, Operations, belongs_here};
use crate::remote::opened::{self, Opened};
use crate::remote::{Error, Item, address, is_address, is_plain_name, pool, transfer};
use crate::server_question::{buttons, column};
use crate::widgets::action_button;

/// Programs often write several times in a row.
const QUIET: Duration = Duration::from_millis(400);
/// More free names than anyone needs.
const TRIES: usize = 200;

fn to_io(error: Error) -> io::Error {
    match error {
        Error::Exists => io::ErrorKind::AlreadyExists.into(),
        error => io::Error::other(error.to_string()),
    }
}

/// Whether files that go from here to there are copied to another computer.
pub(super) fn leaves_home(from: &Path, to: &Path) -> bool {
    (is_address(from) || is_address(to)) && !address::same_server(from, to)
}

/// Reads a folder on a server like one on this computer.
pub(super) fn read(dir: &Path) -> io::Result<Vec<Entry>> {
    let (_, listing) = pool::list(dir).map_err(to_io)?;
    Ok(server_page::entries_of(dir, &listing))
}

pub(super) fn rename(from: &Path, name: &str) -> io::Result<PathBuf> {
    if !is_plain_name(name) {
        return Err(io::Error::other("this name cannot be used on a server"));
    }
    let dir = address::parent(from).ok_or_else(|| to_io(Error::Denied))?;
    let to = address::child(&dir, name);
    let is_free = pool::with(&to, |source, path| Ok(source.look(path)?.is_none()));
    if !is_free.map_err(to_io)? {
        return Err(to_io(Error::Exists));
    }
    // Not tried twice: when the line breaks, nobody knows whether it was done.
    let (source, old) = pool::source(from).map_err(to_io)?;
    let (_, new) = address::split(&to).ok_or_else(|| to_io(Error::NotFound))?;
    source.rename(&old, &new, &mut |_| true).map_err(to_io)?;
    Ok(to)
}

/// Makes a file, or a folder without a content, under the first free name.
fn make(dir: &Path, name: &str, content: Option<&[u8]>) -> Result<PathBuf, Error> {
    let (dir, listing) = pool::list(dir)?;
    let is_free = |name: &std::ffi::OsStr| {
        let mut items = listing.items.iter();
        !items.any(|item| std::ffi::OsStr::new(&item.name) == name)
    };
    let mut name = std::ffi::OsString::from(name);
    for _ in 0..TRIES {
        if !is_free(&name) {
            let free = transfer::numbered_name(&name, content.is_none(), is_free);
            name = free.ok_or(Error::Exists)?;
        }
        let path = address::child(&dir, &name.to_string_lossy());
        let (source, on_server) = pool::source(&path)?;
        // Someone else may have been faster.
        if source.look(&on_server)?.is_some() {
            name =
                transfer::numbered_name(&name, content.is_none(), is_free).ok_or(Error::Exists)?;
            continue;
        }
        match content {
            None => source.make_folder(&on_server)?,
            Some(mut content) => {
                let size = content.len() as u64;
                source.write(&on_server, &mut content, size, &mut |_| true)?;
            }
        }
        return Ok(path);
    }
    Err(Error::Exists)
}

/// A file on its way to be opened.
pub(super) struct Fetch {
    /// Of the operation.
    id: usize,
    address: PathBuf,
    path: PathBuf,
    server: Item,
}

struct OpenFile {
    window: WindowId,
    file: Opened,
    is_changed: bool,
    /// The operation that uploads it, or `Some(0)` while its new state is asked for.
    upload: Option<usize>,
}

/// The files from servers that are open in some program. All windows share them, so nothing is
/// missed when a window closes.
#[derive(Default)]
pub(super) struct OpenedFiles {
    files: Vec<OpenFile>,
    watcher: Option<RecommendedWatcher>,
    _events: Vec<Subscription>,
    _listener: Option<Task<()>>,
}

struct Shared(Entity<OpenedFiles>);

impl Global for Shared {}

impl OpenedFiles {
    pub(super) fn of(cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let operations = Operations::of(cx);
        let new = cx.new(|cx: &mut Context<Self>| {
            let done = cx.subscribe(&operations, |this, _, event: &Finished, cx| {
                this.uploaded(event, cx);
            });
            let (send, changes) = smol::channel::bounded(1);
            let watcher = notify::recommended_watcher(move |_| {
                send.try_send(()).ok();
            });
            let listener = cx.spawn(async move |this, cx| {
                while changes.recv().await.is_ok() {
                    cx.background_executor().timer(QUIET).await;
                    changes.try_recv().ok();
                    if this.update(cx, |this, cx| this.look(cx)).is_err() {
                        return;
                    }
                }
            });
            Self {
                files: Vec::new(),
                watcher: watcher.ok(),
                _events: vec![done],
                _listener: Some(listener),
            }
        });
        cx.set_global(Shared(new.clone()));
        new
    }

    /// Finds out which copies were saved by a program.
    pub(super) fn look(&mut self, cx: &mut Context<Self>) {
        for open in &mut self.files {
            open.is_changed |= open.file.is_changed();
        }
        cx.notify();
    }

    fn add(&mut self, window: WindowId, file: Opened) {
        if let (Some(watcher), Some(dir)) = (&mut self.watcher, file.path.parent()) {
            watcher.watch(dir, RecursiveMode::NonRecursive).ok();
        }
        self.files.push(OpenFile {
            window,
            file,
            is_changed: false,
            upload: None,
        });
    }

    /// The copy that can be opened again. One with changes always wins, so they are not lost.
    fn known(&mut self, address: &Path, server: &Item) -> Option<PathBuf> {
        for open in &mut self.files {
            open.is_changed |= open.file.is_changed();
        }
        let known = self.files.iter().rev().find(|open| {
            open.file.address == address
                && (open.is_changed
                    || open.upload.is_some()
                    || open.file.server.is_unchanged(server))
        })?;
        known.file.path.exists().then(|| known.file.path.clone())
    }

    fn upload(&mut self, path: &Path, window: WindowId, cx: &mut Context<Self>) {
        let mut files = self.files.iter_mut();
        let Some(open) = files.find(|open| open.file.path == path) else {
            return;
        };
        if open.upload.is_some() {
            return;
        }
        // Whatever is saved from now on is a new change.
        open.file.settle();
        open.is_changed = false;
        let file = open.file.clone();
        let operations = Operations::of(cx);
        let id = operations.update(cx, |all, cx| all.upload(&file, window, cx));
        open.upload = Some(id);
        cx.notify();
    }

    fn not_now(&mut self, path: &Path, cx: &mut Context<Self>) {
        let mut files = self.files.iter_mut();
        if let Some(open) = files.find(|open| open.file.path == path) {
            open.file.settle();
            open.is_changed = false;
            cx.notify();
        }
    }

    fn uploaded(&mut self, event: &Finished, cx: &mut Context<Self>) {
        let mut files = self.files.iter_mut();
        let Some(open) = files.find(|open| event.id != 0 && open.upload == Some(event.id)) else {
            return;
        };
        cx.notify();
        let Some(address) = event.results.first() else {
            // Cancelled, skipped or not possible. The changes are still only here.
            open.upload = None;
            open.is_changed = true;
            return;
        };
        // With "Keep both" it has another name now.
        open.file.address = address.clone();
        open.upload = Some(0);
        let (address, path) = (address.clone(), open.file.path.clone());
        let now = smol::unblock(move || pool::with(&address, |source, path| source.look(path)));
        cx.spawn(async move |this, cx| {
            let now = now.await;
            this.update(cx, |this, cx| {
                let mut files = this.files.iter_mut();
                if let Some(open) = files.find(|open| open.file.path == path) {
                    open.upload = None;
                    // If nobody knows, the next upload asks to be sure.
                    if let Ok(Some(now)) = now {
                        open.file.server = now;
                    }
                }
                this.look(cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Explorer {
    pub(super) fn make_on_server(
        &mut self,
        name: String,
        content: Option<Vec<u8>>,
        rename: bool,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = window.window_handle().window_id();
        let made = smol::unblock({
            let name = name.clone();
            move || make(&dir, &name, content.as_deref())
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            this.update(cx, |this, cx| match made {
                Ok(path) => {
                    if rename {
                        this.name_next(path.clone());
                    }
                    let operations = this.work.operations.clone();
                    operations.update(cx, |all, cx| all.did(None, path, id, cx));
                }
                Err(error) => {
                    this.report(format!("Cannot make “{name}” here: {error}"), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Copies a file here and opens the copy.
    pub(super) fn open_from_server(&mut self, address: &Path, cx: &mut Context<Self>) {
        let Some(window) = self.servers.window else {
            return;
        };
        let address = address.to_path_buf();
        let asked = address.clone();
        let ready = smol::unblock(move || opened::prepare(&asked));
        cx.spawn(async move |this, cx| {
            let ready = ready.await;
            this.update(cx, |this, cx| {
                let (server, path) = match ready {
                    Ok(ready) => ready,
                    Err(error) => {
                        let text = format!("Cannot open “{}”: {error}", name_of(&address));
                        return this.report(text, cx);
                    }
                };
                let known = this
                    .servers
                    .files
                    .update(cx, |files, _| files.known(&address, &server));
                if let Some(known) = known {
                    // The room for a new copy is not needed.
                    path.parent().map(std::fs::remove_dir);
                    return this.open_file(&known, cx);
                }
                let operations = this.work.operations.clone();
                let (from, to) = (address.clone(), path.clone());
                let id = operations.update(cx, |all, cx| all.fetch(from, to, window, cx));
                this.servers.fetching.push(Fetch {
                    id,
                    address,
                    path,
                    server,
                });
            })
            .ok();
        })
        .detach();
    }

    /// Opens a file that has arrived.
    pub(super) fn server_work_done(
        &mut self,
        event: &Finished,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut fetching = self.servers.fetching.iter();
        let Some(ix) = fetching.position(|fetch| fetch.id == event.id) else {
            return;
        };
        let fetch = self.servers.fetching.remove(ix);
        if !event.results.contains(&fetch.path) {
            return;
        }
        let id = window.window_handle().window_id();
        let path = fetch.path.clone();
        let file = Opened::new(fetch.address, fetch.path, fetch.server);
        self.servers
            .files
            .update(cx, |files, _| files.add(id, file));
        self.open_file(&path, cx);
    }

    /// Below the files: copies that were saved and are not on their server yet.
    pub(super) fn changed_files(
        &self,
        theme: Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let here = window.window_handle().window_id();
        let files = self.servers.files.read(cx).files.iter();
        let mut rows: Vec<AnyElement> = Vec::new();
        let is_shown = |open: &&OpenFile| {
            open.is_changed && open.upload.is_none() && belongs_here(open.window, here, cx)
        };
        for open in files.filter(is_shown) {
            let path = open.file.path.clone();
            let later = path.clone();
            let place = address::parent(&open.file.address).unwrap_or_default();
            let row = div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(
                    column(3.)
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .child(format!("You changed “{}”", name_of(&open.file.address))),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(theme.muted)
                                .child(format!(
                                    "The file in {} is still the old one",
                                    place.display()
                                )),
                        ),
                )
                .child(
                    buttons()
                        .child(
                            action_button("Not now", false, true, theme).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.servers
                                        .files
                                        .update(cx, |files, cx| files.not_now(&later, cx));
                                },
                            )),
                        )
                        .child(action_button("Upload changes", true, true, theme).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.servers
                                    .files
                                    .update(cx, |files, cx| files.upload(&path, here, cx));
                            }),
                        )),
                );
            rows.push(row.into_any_element());
        }
        if rows.is_empty() {
            return None;
        }
        Some(
            column(14.)
                .debug_selector(|| "changed files".into())
                .flex_none()
                .px(px(20.))
                .py(px(14.))
                .border_t_1()
                .border_color(theme.border)
                .children(rows),
        )
    }
}

#[cfg(all(test, unix))]
#[path = "server_tests.rs"]
mod tests;

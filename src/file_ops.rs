// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Copies and moves files. This module knows nothing about the UI.
//!
//! The rules, because a lost file is the worst that can happen:
//! - Nothing is replaced unless the user said so for this file. A new name is taken in one step
//!   that fails if the name exists, so another program cannot get in between.
//! - Data is written under a temporary name in the target folder and gets its real name when it
//!   is complete.
//! - A move to another disk removes the original only when everything was copied, and only the
//!   files that are still as they were when they were copied.
//! - Links are copied as links and never followed.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use smol::channel::{Receiver, Sender, unbounded};

use crate::format;
use crate::trash_bin::{self, Kept};

/// Copied between two looks at the cancel button.
const CHUNK: u64 = 4 * 1024 * 1024;
const PROGRESS_EVERY: Duration = Duration::from_millis(50);
/// Deeper folders are not copied. No real path gets here.
const MAX_DEPTH: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub from: PathBuf,
    /// The new path, not the folder around it.
    pub to: PathBuf,
}

pub enum Job {
    Transfer(Kind, Vec<Item>),
    Trash(Vec<PathBuf>),
    Undo(Vec<Change>),
}

/// Something that was done and can be undone.
#[derive(Debug, Clone)]
pub enum Change {
    /// A new file or folder.
    Made {
        path: PathBuf,
        stamp: u64,
    },
    Moved {
        from: PathBuf,
        to: PathBuf,
        stamp: u64,
    },
    /// A folder that was empty after its content was merged into another one.
    RemovedFolder(PathBuf),
    Trashed(Kept),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictKind {
    Files,
    /// `Replace` means to merge them.
    Folders,
    /// A file and a folder. Neither can replace the other.
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub kind: ConflictKind,
    pub new: Side,
    pub existing: Side,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Replace,
    KeepBoth,
    Skip,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub bytes: u64,
    pub total_bytes: u64,
    pub items: usize,
    pub total_items: usize,
}

impl Progress {
    /// Between 0 and 1.
    pub fn part(&self) -> f32 {
        let (done, total) = if self.total_bytes > 0 {
            (self.bytes as f64, self.total_bytes as f64)
        } else {
            (self.items as f64, self.total_items as f64)
        };
        if total <= 0. {
            return 0.;
        }
        (done / total).clamp(0., 1.) as f32
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Empty when it is about the whole operation.
    pub path: PathBuf,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Report {
    /// In the order they were done.
    pub changes: Vec<Change>,
    pub problems: Vec<Problem>,
    /// New paths of what the user picked.
    pub results: Vec<PathBuf>,
    /// Files that were replaced. They cannot be brought back.
    pub replaced: usize,
    pub cancelled: bool,
}

#[derive(Debug)]
pub enum Event {
    Progress(Progress),
    /// Waits for `Handle::answer`.
    Conflict(Conflict),
    /// The last event.
    Done(Report),
}

/// A running operation. Dropping it cancels.
pub struct Handle {
    pub events: Receiver<Event>,
    answers: Sender<(Choice, bool)>,
    stop: Arc<AtomicBool>,
}

impl Handle {
    /// For work that is done elsewhere, with the other ends of the channels.
    pub(crate) fn new(
        events: Receiver<Event>,
    ) -> (Self, Receiver<(Choice, bool)>, Arc<AtomicBool>) {
        let (answers, receive) = unbounded();
        let stop = Arc::<AtomicBool>::default();
        let handle = Self {
            events,
            answers,
            stop: stop.clone(),
        };
        (handle, receive, stop)
    }

    /// `all`: also for later conflicts of the same kind.
    pub fn answer(&self, choice: Choice, all: bool) {
        self.answers.try_send((choice, all)).ok();
    }

    /// The last event still comes, after the unfinished file is removed.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.answers.close();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub fn start(job: Job) -> io::Result<Handle> {
    let (send, events) = unbounded();
    let (answers, receive) = unbounded();
    let stop = Arc::<AtomicBool>::default();
    let mut worker = Worker::new(send, receive, stop.clone());
    std::thread::Builder::new()
        .name("file operation".into())
        .spawn(move || worker.run(job))?;
    Ok(Handle {
        events,
        answers,
        stop,
    })
}

// Single steps

/// Gives a file a new name in its folder. Never replaces anything.
pub fn rename(from: &Path, name: &OsStr) -> io::Result<PathBuf> {
    check_home(from).map_err(io::Error::other)?;
    let to = from.with_file_name(name);
    let meta = fs::symlink_metadata(from)?;
    match rename_new(from, &to, &meta) {
        // Where big and small letters are the same, the file is in its own way.
        Err(error)
            if error.kind() == ErrorKind::AlreadyExists
                && from.file_name().is_some_and(|old| same_letters(old, name))
                && fs::symlink_metadata(&to)
                    .is_ok_and(|other| is_same(from, &meta, &to, &other)) =>
        {
            fs::rename(from, &to)?;
        }
        result => result?,
    }
    Ok(to)
}

/// Moves one file or folder without questions, also between disks. Used for the trash.
pub fn put_back(from: &Path, to: &Path) -> Result<(), String> {
    let (events, _keep) = unbounded();
    let (_, answers) = unbounded();
    let mut worker = Worker::new(events, answers, Arc::default());
    worker.ask = false;
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    match worker.transfer(Kind::Move, vec![Item { from, to }]) {
        Ok(()) => match worker.report.problems.pop() {
            Some(problem) => Err(problem.text),
            None => Ok(()),
        },
        Err(Fail::Io(error)) => Err(reason(&error)),
        Err(Fail::Stopped) => Err("it was cancelled".into()),
    }
}

/// For undo: something new, or something with a new path.
pub fn made(path: &Path) -> Option<Change> {
    let stamp = deep_stamp(path).ok()?;
    let path = path.into();
    Some(Change::Made { path, stamp })
}

pub fn moved(from: &Path, to: &Path) -> Option<Change> {
    let stamp = stamp(to).ok()?;
    let (from, to) = (from.into(), to.into());
    Some(Change::Moved { from, to, stamp })
}

fn same_letters(a: &OsStr, b: &OsStr) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Makes a file with this content, or a folder. Takes the next free name if there is one already.
pub fn create(dir: &Path, name: &str, content: Option<&[u8]>) -> io::Result<PathBuf> {
    let wanted = dir.join(name);
    let mut path = wanted.clone();
    loop {
        let made = match content {
            None => fs::create_dir(&path),
            Some(content) => write_new(&path, content),
        };
        match made {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                path = free_name(&wanted, content.is_none())?;
            }
            Err(error) => return Err(error),
        }
    }
}

fn write_new(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    let written = io::Write::write_all(&mut file, content);
    if written.is_err() {
        drop(file);
        fs::remove_file(path).ok();
    }
    written
}

/// Why this cannot be a file name.
pub fn name_problem(name: &str) -> Option<&'static str> {
    let bad: &[char] = if cfg!(windows) {
        &['<', '>', ':', '"', '/', '\\', '|', '?', '*']
    } else {
        &['/']
    };
    if name.trim().is_empty() {
        Some("Enter a name")
    } else if name == "." || name == ".." {
        Some("This name is reserved by the system")
    } else if name.contains(bad) || name.contains('\0') {
        Some(if cfg!(windows) {
            "A name cannot contain < > : \" / \\ | ? *"
        } else {
            "A name cannot contain /"
        })
    } else if name.len() > 255 {
        Some("This name is too long")
    } else if cfg!(windows) && name.ends_with(['.', ' ']) {
        Some("A name cannot end with a dot or a space")
    } else {
        None
    }
}

/// `name (2).ext`, or the next number that is free.
pub(crate) fn free_name(path: &Path, is_dir: bool) -> io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default();
    let (stem, extension) = split_name(name, is_dir);
    let (stem, first) = match stem.to_str().and_then(numbered) {
        Some((stem, number)) => (OsString::from(stem), number + 1),
        None => (stem, 2),
    };
    for number in first..first.saturating_add(100_000) {
        let mut name = stem.clone();
        name.push(format!(" ({number})"));
        name.push(&extension);
        let free = path.with_file_name(name);
        match fs::symlink_metadata(&free) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(free),
            Err(error) => return Err(error),
            Ok(_) => {}
        }
    }
    Err(io::Error::other("there is no free name"))
}

/// The name without its extension, and the extension with its dot.
pub fn split_name(name: &OsStr, is_dir: bool) -> (OsString, OsString) {
    let path = Path::new(name);
    let (Some(stem), Some(extension), false) = (path.file_stem(), path.extension(), is_dir) else {
        return (name.into(), OsString::new());
    };
    let dotted = |extension: &OsStr| {
        let mut dotted = OsString::from(".");
        dotted.push(extension);
        dotted
    };
    // Both parts of `.tar.gz` belong together.
    let inner = Path::new(stem);
    if inner.extension() == Some(OsStr::new("tar"))
        && let Some(outer) = inner.file_stem()
    {
        let mut both = dotted(OsStr::new("tar"));
        both.push(dotted(extension));
        return (outer.into(), both);
    }
    (stem.into(), dotted(extension))
}

/// Splits `name (2)`.
pub(crate) fn numbered(stem: &str) -> Option<(&str, u32)> {
    let (name, number) = stem.strip_suffix(')')?.rsplit_once(" (")?;
    let is_number = !number.is_empty() && number.len() < 6;
    let digits = number.bytes().all(|byte| byte.is_ascii_digit());
    (is_number && digits && !name.is_empty())
        .then(|| Some((name, number.parse().ok()?)))
        .flatten()
}

/// Gives a file or folder a new path on the same disk. Fails if the path exists.
pub fn rename_new(from: &Path, to: &Path, meta: &Metadata) -> io::Result<()> {
    if meta.is_dir() {
        return rename_folder(from, to);
    }
    // A second name for the same file is made in one step and never replaces another file.
    match fs::hard_link(from, to) {
        Ok(()) => {
            let removed = fs::remove_file(from);
            if removed.is_err() {
                fs::remove_file(to).ok();
            }
            removed
        }
        Err(error) if is_final(&error) => Err(error),
        // This disk has no such links.
        Err(_) => rename_over_reserved(from, to),
    }
}

fn is_final(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::AlreadyExists | ErrorKind::CrossesDevices | ErrorKind::NotFound
    )
}

/// Takes the name with an empty file first, and then replaces only this file.
fn rename_over_reserved(from: &Path, to: &Path) -> io::Result<()> {
    drop(File::create_new(to)?);
    let renamed = fs::rename(from, to);
    if renamed.is_err() {
        let is_ours = |meta: Metadata| meta.is_file() && meta.len() == 0;
        if fs::symlink_metadata(to).is_ok_and(is_ours) {
            fs::remove_file(to).ok();
        }
    }
    renamed
}

#[cfg(unix)]
fn rename_folder(from: &Path, to: &Path) -> io::Result<()> {
    // Takes the name with an empty folder. The system replaces it only while it is empty.
    fs::create_dir(to)?;
    let renamed = fs::rename(from, to);
    if renamed.is_err() {
        fs::remove_dir(to).ok();
    }
    renamed
}

#[cfg(not(unix))]
fn rename_folder(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

// Looking at files

#[cfg(unix)]
fn id(meta: &Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

/// Whether both paths lead to the very same file or folder.
#[cfg(unix)]
fn is_same(_: &Path, a: &Metadata, _: &Path, b: &Metadata) -> bool {
    id(a) == id(b)
}

#[cfg(not(unix))]
fn is_same(a: &Path, _: &Metadata, b: &Path, _: &Metadata) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whether a move between these two needs a copy. A wrong answer only costs a better progress bar.
#[cfg(unix)]
fn other_disk(a: &Metadata, b: &Metadata) -> bool {
    id(a).0 != id(b).0
}

#[cfg(not(unix))]
fn other_disk(_: &Metadata, _: &Metadata) -> bool {
    false
}

type State = (u64, Option<SystemTime>);

/// Changes when the content of a file changes.
fn state(meta: &Metadata) -> State {
    (meta.len(), meta.modified().ok())
}

/// Identifies a file with its content, or a folder without it.
fn stamp(path: &Path) -> io::Result<u64> {
    let mut hash = std::hash::DefaultHasher::new();
    add_to_stamp(&fs::symlink_metadata(path)?, &mut hash);
    Ok(std::hash::Hasher::finish(&hash))
}

fn add_to_stamp(meta: &Metadata, hash: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    #[cfg(unix)]
    id(meta).hash(hash);
    meta.is_dir().hash(hash);
    if !meta.is_dir() {
        state(meta).hash(hash);
    }
}

/// Like `stamp`, with everything inside a folder.
fn deep_stamp(path: &Path) -> io::Result<u64> {
    fn add(path: &Path, depth: usize, hash: &mut std::hash::DefaultHasher) -> io::Result<()> {
        let meta = fs::symlink_metadata(path)?;
        add_to_stamp(&meta, hash);
        if meta.is_dir() && depth < MAX_DEPTH {
            for path in children(path)? {
                std::hash::Hash::hash(&path.file_name(), hash);
                add(&path, depth + 1, hash)?;
            }
        }
        Ok(())
    }
    let mut hash = std::hash::DefaultHasher::new();
    add(path, 0, &mut hash)?;
    Ok(std::hash::Hasher::finish(&hash))
}

/// Sorted, so the order is the same every time.
fn children(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(dir)?
        .map(|entry| Ok(entry?.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

fn side(path: &Path, meta: &Metadata) -> Side {
    Side {
        path: path.into(),
        is_dir: meta.is_dir(),
        size: meta.len(),
        modified: meta.modified().ok(),
    }
}

/// The disk of a path: where it is mounted, its free space, and whether copies can share data.
fn disk_of(path: &Path) -> Option<(PathBuf, u64, bool)> {
    let path = path.canonicalize().ok()?;
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let disk = disks
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())?;
    let system = disk.file_system().to_string_lossy().to_lowercase();
    let shares = ["btrfs", "xfs", "bcachefs", "zfs", "apfs", "refs"].contains(&system.as_str());
    // A system without a size, like some network drives, says nothing about free space.
    (disk.total_space() > 0).then(|| (disk.mount_point().into(), disk.available_space(), shares))
}

/// An error in plain words, to put behind a file name.
pub fn reason(error: &io::Error) -> String {
    match error.kind() {
        ErrorKind::PermissionDenied => "you do not have permission".into(),
        ErrorKind::NotFound => "it does not exist any more".into(),
        ErrorKind::AlreadyExists => "there is already something with this name".into(),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "the disk is full".into(),
        ErrorKind::ReadOnlyFilesystem => "the disk can only be read".into(),
        ErrorKind::FileTooLarge => "it is too large for this disk".into(),
        ErrorKind::InvalidFilename | ErrorKind::InvalidInput => {
            "this disk does not allow the name".into()
        }
        ErrorKind::ResourceBusy => "it is in use".into(),
        _ => error.to_string(),
    }
}

/// The name for people.
pub fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Removes a temporary file unless it got its real name.
pub(crate) struct Temporary(pub(crate) Option<PathBuf>);

impl Temporary {
    /// A name next to `target`. Nobody else has it, because it is used with `create_new` or alike.
    pub(crate) fn name(target: &Path) -> PathBuf {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let time = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |time| time.subsec_nanos());
        target.with_file_name(format!(
            ".usrfm-{}-{count}-{time:08x}.part",
            std::process::id()
        ))
    }

    /// Gives it the real name, which must be free.
    pub(crate) fn publish_new(mut self, target: &Path) -> io::Result<()> {
        let Some(path) = &self.0 else { return Ok(()) };
        rename_new(path, target, &fs::symlink_metadata(path)?)?;
        self.0 = None;
        Ok(())
    }

    pub(crate) fn publish_over(mut self, target: &Path) -> io::Result<()> {
        let Some(path) = &self.0 else { return Ok(()) };
        fs::rename(path, target)?;
        self.0 = None;
        Ok(())
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            fs::remove_file(path).ok();
        }
    }
}

// The work

enum Fail {
    /// The user cancelled.
    Stopped,
    Io(io::Error),
}

impl From<io::Error> for Fail {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn fail(text: impl Into<String>) -> Fail {
    Fail::Io(io::Error::other(text.into()))
}

/// What happens with one file or folder.
enum Goal {
    New(PathBuf),
    Replace,
    Merge,
    Skip,
}

/// One copied file, link or folder.
struct Copied {
    from: PathBuf,
    to: PathBuf,
    is_dir: bool,
    /// What the original was when it was read.
    state: State,
    /// Its folder was there before, so undo has to know about it.
    is_top: bool,
    /// There was a file with this name. It is gone, so the copy must stay.
    replaced: bool,
}

/// What is left at the old place after a move to another disk.
enum Left {
    Nothing,
    Some,
    Everything,
}

struct Worker {
    events: Sender<Event>,
    answers: Receiver<(Choice, bool)>,
    stop: Arc<AtomicBool>,
    kind: Kind,
    /// Answers for all other conflicts of a kind.
    known: HashMap<ConflictKind, Choice>,
    /// Without questions, a conflict is an error.
    ask: bool,
    /// Tests act as if every folder was on another disk.
    always_copy: bool,
    progress: Progress,
    sent: Option<Instant>,
    report: Report,
    /// Copied for the current item.
    copied: Vec<Copied>,
    /// Something of the current item could not be copied.
    failed: bool,
    /// The size of the current item is part of the progress.
    counted: bool,
}

impl Worker {
    fn new(
        events: Sender<Event>,
        answers: Receiver<(Choice, bool)>,
        stop: Arc<AtomicBool>,
    ) -> Self {
        Self {
            events,
            answers,
            stop,
            kind: Kind::Copy,
            known: HashMap::new(),
            ask: true,
            always_copy: false,
            progress: Progress::default(),
            sent: None,
            report: Report::default(),
            copied: Vec::new(),
            failed: false,
            counted: false,
        }
    }

    fn run(&mut self, job: Job) {
        let result = match job {
            Job::Transfer(kind, items) => self.transfer(kind, items),
            Job::Trash(paths) => self.trash(paths),
            Job::Undo(changes) => self.undo(changes),
        };
        match result {
            Ok(()) => {}
            Err(Fail::Stopped) => self.report.cancelled = true,
            Err(Fail::Io(error)) => self.problem(Path::new(""), reason(&error)),
        }
        let report = std::mem::take(&mut self.report);
        self.events.send_blocking(Event::Done(report)).ok();
    }

    fn problem(&mut self, path: &Path, text: impl Into<String>) {
        self.report.problems.push(Problem {
            path: path.into(),
            text: text.into(),
        });
    }

    fn check_stop(&self) -> Result<(), Fail> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Fail::Stopped);
        }
        Ok(())
    }

    fn show_progress(&mut self) {
        if self.sent.is_none_or(|sent| sent.elapsed() > PROGRESS_EVERY) {
            self.sent = Some(Instant::now());
            let progress = self.progress.clone();
            self.events.send_blocking(Event::Progress(progress)).ok();
        }
    }

    // Copy and move

    fn transfer(&mut self, kind: Kind, items: Vec<Item>) -> Result<(), Fail> {
        self.kind = kind;
        let mut ready = Vec::new();
        // Bytes to write and free ones, by disk.
        let mut needs: HashMap<PathBuf, (u64, u64)> = HashMap::new();
        for mut item in items {
            self.check_stop()?;
            match self.prepare(&mut item, &mut needs) {
                Ok(Some(counted)) => ready.push((item, counted)),
                // It already is where it should be.
                Ok(None) => {}
                Err(Fail::Stopped) => return Err(Fail::Stopped),
                Err(Fail::Io(error)) => self.problem(&item.from, reason(&error)),
            }
        }
        for (disk, (need, free)) in needs {
            if need > free {
                // Nothing was done yet, and half of it would help nobody.
                let text = format!(
                    "There is not enough room on {}: {} are needed, {} are free. Nothing was changed.",
                    disk.display(),
                    format::size(need),
                    format::size(free)
                );
                self.problem(Path::new(""), text);
                return Ok(());
            }
        }
        for (item, counted) in ready {
            self.check_stop()?;
            self.counted = counted;
            let result = match kind {
                Kind::Copy => self.copy_item(&item),
                Kind::Move => self.move_one(&item.from, &item.to, false).map(|_| ()),
            };
            match result {
                Ok(()) => {}
                Err(Fail::Stopped) => return Err(Fail::Stopped),
                Err(Fail::Io(error)) => self.problem(&item.from, reason(&error)),
            }
        }
        Ok(())
    }

    /// Checks one item before anything is changed. Returns whether its size was counted.
    fn prepare(
        &mut self,
        item: &mut Item,
        needs: &mut HashMap<PathBuf, (u64, u64)>,
    ) -> Result<Option<bool>, Fail> {
        let meta = fs::symlink_metadata(&item.from)?;
        let (Some(old_dir), Some(dir), Some(_)) =
            (item.from.parent(), item.to.parent(), item.to.file_name())
        else {
            return Err(fail("a whole disk cannot be copied or moved"));
        };
        if self.kind == Kind::Move {
            check_home(&item.from).map_err(fail)?;
        }
        let dir = dir.to_path_buf();
        let dir_meta = fs::metadata(&dir)?;
        let old_dir_meta = fs::metadata(old_dir)?;
        let stays = is_same(old_dir, &old_dir_meta, &dir, &dir_meta);
        if stays && item.from.file_name() == item.to.file_name() {
            if self.kind == Kind::Move {
                return Ok(None);
            }
            item.to = free_name(&item.to, meta.is_dir())?;
        }
        if meta.is_dir() {
            let real = item.from.canonicalize()?;
            if dir.canonicalize()?.starts_with(&real) {
                return Err(fail("a folder cannot go into itself"));
            }
            if item.to.canonicalize().is_ok_and(|to| real.starts_with(to)) {
                return Err(fail("the folder around it has the same name"));
            }
        }
        let crosses = self.kind == Kind::Move && other_disk(&meta, &dir_meta);
        let counts = self.kind == Kind::Copy || crosses || self.always_copy;
        if !counts {
            self.progress.total_items += 1;
            return Ok(Some(false));
        }
        if self.kind == Kind::Move {
            check_own_disk(&item.from, &meta, &old_dir_meta)?;
        }
        let bytes = self.count(&item.from, &meta, 0)?;
        if let Some((disk, free, shares)) = disk_of(&dir) {
            // Copies on such a disk can take no room at all.
            let is_free = shares && !other_disk(&meta, &dir_meta);
            let need = &mut needs.entry(disk).or_insert((0, free)).0;
            *need += if is_free { 0 } else { bytes };
        }
        Ok(Some(true))
    }

    /// Adds everything inside to the total. Returns the bytes.
    fn count(&mut self, path: &Path, meta: &Metadata, depth: usize) -> Result<u64, Fail> {
        self.check_stop()?;
        self.progress.total_items += 1;
        self.show_progress();
        if !meta.is_dir() {
            let size = if meta.is_file() { meta.len() } else { 0 };
            self.progress.total_bytes += size;
            return Ok(size);
        }
        if depth > MAX_DEPTH {
            return Err(fail("there are too many folders inside each other"));
        }
        let mut size = 0;
        // What cannot be read is reported when it is copied.
        for child in children(path).unwrap_or_default() {
            let Ok(inner) = fs::symlink_metadata(&child) else {
                continue;
            };
            if self.kind == Kind::Move && inner.is_dir() {
                check_own_disk(&child, &inner, meta)?;
            }
            size += self.count(&child, &inner, depth + 1)?;
        }
        Ok(size)
    }

    /// Takes a skipped file or folder out of the total again.
    fn forget(&mut self, path: &Path, meta: &Metadata) -> Result<(), Fail> {
        if !self.counted {
            self.progress.items += 1;
            return Ok(());
        }
        let before = self.progress.clone();
        let result = self.count(path, meta, 0);
        let added = (
            self.progress.total_items - before.total_items,
            self.progress.total_bytes - before.total_bytes,
        );
        self.progress = before;
        self.progress.total_items = self.progress.total_items.saturating_sub(added.0);
        self.progress.total_bytes = self.progress.total_bytes.saturating_sub(added.1);
        result.map(|_| ())
    }

    /// Looks for a conflict and asks. `inside`: in a folder that is being merged.
    fn goal(
        &mut self,
        from: &Path,
        meta: &Metadata,
        to: &Path,
        inside: bool,
    ) -> Result<Goal, Fail> {
        loop {
            let existing = match fs::symlink_metadata(to) {
                Ok(existing) => existing,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Ok(Goal::New(to.into()));
                }
                Err(error) => return Err(error.into()),
            };
            if is_same(from, meta, to, &existing) {
                return Err(fail("both are the same file"));
            }
            let kind = match (meta.is_dir(), existing.is_dir()) {
                (true, true) => ConflictKind::Folders,
                (false, false) => ConflictKind::Files,
                _ => ConflictKind::Mixed,
            };
            if !self.ask {
                return Err(io::Error::from(ErrorKind::AlreadyExists).into());
            }
            if kind == ConflictKind::Folders && inside {
                return Ok(Goal::Merge);
            }
            let choice = match self.known.get(&kind) {
                Some(choice) => *choice,
                None => {
                    let conflict = Conflict {
                        kind,
                        new: side(from, meta),
                        existing: side(to, &existing),
                    };
                    self.events.send_blocking(Event::Conflict(conflict)).ok();
                    let (choice, all) = self.answers.recv_blocking().map_err(|_| Fail::Stopped)?;
                    self.check_stop()?;
                    if all {
                        self.known.insert(kind, choice);
                    }
                    // Someone may have worked on the file while the question was open.
                    let now = fs::symlink_metadata(to);
                    if !now.is_ok_and(|now| state(&now) == state(&existing)) {
                        self.known.remove(&kind);
                        continue;
                    }
                    choice
                }
            };
            return Ok(match (choice, kind) {
                (Choice::Skip, _) => {
                    self.forget(from, meta)?;
                    Goal::Skip
                }
                (Choice::KeepBoth, _) => Goal::New(free_name(to, meta.is_dir())?),
                (Choice::Replace, ConflictKind::Files) => Goal::Replace,
                (Choice::Replace, ConflictKind::Folders) => Goal::Merge,
                (Choice::Replace, ConflictKind::Mixed) => {
                    return Err(fail("a file and a folder cannot replace each other"));
                }
            });
        }
    }

    /// Returns whether nothing is left at the old place.
    fn move_one(&mut self, from: &Path, to: &Path, inside: bool) -> Result<bool, Fail> {
        loop {
            self.check_stop()?;
            let meta = fs::symlink_metadata(from)?;
            let goal = self.goal(from, &meta, to, inside)?;
            let crosses = || io::Error::from(ErrorKind::CrossesDevices);
            let (target, renamed) = match &goal {
                Goal::Skip => return Ok(false),
                Goal::Merge => return self.merge(from, to, inside),
                _ if self.always_copy => (to.to_path_buf(), Err(crosses())),
                Goal::New(target) => (target.clone(), rename_new(from, target, &meta)),
                Goal::Replace => (to.to_path_buf(), fs::rename(from, to)),
            };
            match renamed {
                Ok(()) => {
                    self.report.replaced += usize::from(matches!(goal, Goal::Replace));
                    self.moved(from, &target);
                    if !inside {
                        self.report.results.push(target);
                    }
                    self.step(&meta);
                    return Ok(true);
                }
                Err(error) if error.kind() == ErrorKind::CrossesDevices => {
                    return self.move_across(from, &meta, goal, to, inside);
                }
                Err(error)
                    if error.kind() == ErrorKind::AlreadyExists && matches!(goal, Goal::New(_)) => {
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.report.changes.extend(moved(from, to));
    }

    /// Counts something that was moved without copying it.
    fn step(&mut self, meta: &Metadata) {
        if !self.counted {
            self.progress.items += 1;
        } else if !meta.is_dir() {
            self.progress.items += 1;
            self.progress.bytes += meta.len();
        }
        self.show_progress();
    }

    fn merge(&mut self, from: &Path, to: &Path, inside: bool) -> Result<bool, Fail> {
        if !inside {
            self.report.results.push(to.into());
        }
        let mut empty = true;
        for child in children(from)? {
            let target = to.join(child.file_name().unwrap_or_default());
            match self.move_one(&child, &target, true) {
                Ok(gone) => empty &= gone,
                Err(Fail::Stopped) => return Err(Fail::Stopped),
                Err(Fail::Io(error)) => {
                    empty = false;
                    self.problem(&child, reason(&error));
                }
            }
        }
        if !empty {
            return Ok(false);
        }
        // Fails when something new came in, and then the folder must stay.
        fs::remove_dir(from)?;
        let removed = Change::RemovedFolder(from.to_path_buf());
        self.report.changes.push(removed);
        Ok(true)
    }

    fn move_across(
        &mut self,
        from: &Path,
        meta: &Metadata,
        goal: Goal,
        to: &Path,
        inside: bool,
    ) -> Result<bool, Fail> {
        if !self.counted {
            // The disk only turned out to be another one now.
            if let Some(dir) = from.parent() {
                check_own_disk(from, meta, &fs::metadata(dir)?)?;
            }
            let bytes = self.count(from, meta, 0)?;
            let disk = to.parent().and_then(disk_of);
            if disk.is_some_and(|(_, free, _)| bytes > free) {
                return Err(io::Error::from(ErrorKind::StorageFull).into());
            }
        }
        self.start_item();
        let result = self.copy_to(from, meta, goal, to, 0, true);
        let result = result.map(|target| {
            if let Some(target) = target.filter(|_| !inside) {
                self.report.results.push(target);
            }
        });
        if let Err(error) = result {
            self.remove_copies();
            return Err(error);
        }
        let copied = std::mem::take(&mut self.copied);
        if self.failed {
            self.problem(
                from,
                "it stays in its old place, because not everything could be copied",
            );
            self.remember_copies(&copied);
            return Ok(false);
        }
        sync_folders(&copied);
        match self.remove_originals(&copied) {
            Left::Nothing => {
                for part in copied.iter().filter(|part| part.is_top) {
                    self.moved(&part.from, &part.to);
                }
                return Ok(true);
            }
            Left::Everything => self.remember_copies(&copied),
            // Undo could not tell what belongs where.
            Left::Some => {}
        }
        Ok(false)
    }

    fn start_item(&mut self) {
        self.copied.clear();
        self.failed = false;
    }

    fn copy_item(&mut self, item: &Item) -> Result<(), Fail> {
        self.start_item();
        let result = self.copy_one(&item.from, &item.to, 0, true);
        match result {
            Ok(target) => self.report.results.extend(target),
            Err(error) => {
                // Half a folder looks like a whole one, so it goes away.
                self.remove_copies();
                return Err(error);
            }
        }
        let copied = std::mem::take(&mut self.copied);
        self.remember_copies(&copied);
        Ok(())
    }

    fn remember_copies(&mut self, copied: &[Copied]) {
        for part in copied.iter().filter(|part| part.is_top && !part.replaced) {
            self.made(&part.to);
        }
    }

    fn made(&mut self, path: &Path) {
        self.report.changes.extend(made(path));
    }

    /// Copies a file, link or folder. Returns its new path, or none if it was skipped.
    fn copy_one(
        &mut self,
        from: &Path,
        to: &Path,
        depth: usize,
        is_top: bool,
    ) -> Result<Option<PathBuf>, Fail> {
        loop {
            self.check_stop()?;
            let meta = fs::symlink_metadata(from)?;
            let goal = self.goal(from, &meta, to, depth > 0)?;
            let before = (self.progress.bytes, self.progress.items);
            match self.copy_to(from, &meta, goal, to, depth, is_top) {
                // Someone else took the name in the meantime. Look again.
                Err(Fail::Io(error)) if error.kind() == ErrorKind::AlreadyExists && self.ask => {
                    (self.progress.bytes, self.progress.items) = before;
                }
                result => return result,
            }
        }
    }

    fn copy_to(
        &mut self,
        from: &Path,
        meta: &Metadata,
        goal: Goal,
        to: &Path,
        depth: usize,
        is_top: bool,
    ) -> Result<Option<PathBuf>, Fail> {
        let (target, replaced) = match goal {
            Goal::Skip => return Ok(None),
            Goal::Merge => {
                self.progress.items += 1;
                self.copy_children(from, to, depth, true)?;
                return Ok(Some(to.into()));
            }
            Goal::Replace => (to.to_path_buf(), true),
            Goal::New(target) => (target, false),
        };
        let kind = meta.file_type();
        if kind.is_dir() {
            if depth > MAX_DEPTH {
                return Err(fail("there are too many folders inside each other"));
            }
            private_folder(&target)?;
            self.copied(from, &target, meta, is_top, false);
            self.copy_children(from, &target, depth, false)?;
            // Last, because new files change the time and a read-only folder takes none.
            copy_folder_facts(meta, &target);
        } else if kind.is_symlink() {
            copy_link(from, &target, replaced)?;
            self.copied(from, &target, meta, is_top, replaced);
        } else if kind.is_file() {
            self.copy_file(from, meta, &target, replaced)?;
            self.copied(from, &target, meta, is_top, replaced);
        } else {
            return Err(fail("it is not a normal file"));
        }
        self.progress.items += 1;
        self.report.replaced += usize::from(replaced);
        self.show_progress();
        Ok(Some(target))
    }

    fn copied(&mut self, from: &Path, to: &Path, meta: &Metadata, is_top: bool, replaced: bool) {
        self.copied.push(Copied {
            from: from.into(),
            to: to.into(),
            is_dir: meta.is_dir(),
            state: state(meta),
            is_top,
            replaced,
        });
    }

    /// One bad file does not stop the others.
    fn copy_children(
        &mut self,
        from: &Path,
        to: &Path,
        depth: usize,
        is_top: bool,
    ) -> Result<(), Fail> {
        let children = match children(from) {
            Ok(children) => children,
            Err(error) => {
                self.failed = true;
                self.problem(from, reason(&error));
                return Ok(());
            }
        };
        for child in children {
            let target = to.join(child.file_name().unwrap_or_default());
            match self.copy_one(&child, &target, depth + 1, is_top) {
                Ok(_) => {}
                Err(Fail::Stopped) => return Err(Fail::Stopped),
                Err(Fail::Io(error)) => {
                    self.failed = true;
                    self.problem(&child, reason(&error));
                }
            }
        }
        Ok(())
    }

    fn copy_file(
        &mut self,
        from: &Path,
        meta: &Metadata,
        target: &Path,
        replace: bool,
    ) -> Result<(), Fail> {
        let source = File::open(from)?;
        let start = source.metadata()?;
        if !start.is_file() || !is_same(from, meta, from, &start) {
            return Err(fail("it was changed while it was copied"));
        }
        let name = Temporary::name(target);
        let copy = private_file(&name)?;
        let temporary = Temporary(Some(name));
        let mut written = 0;
        loop {
            self.check_stop()?;
            // On Linux this lets the disk share or copy the data by itself where it can.
            let part = io::copy(&mut (&source).take(CHUNK), &mut &copy)?;
            if part == 0 {
                break;
            }
            written += part;
            self.progress.bytes += part;
            self.show_progress();
        }
        let end = source.metadata()?;
        // A file that other programs still write to can be copied, but not moved.
        let changed = state(&start) != state(&end) || written != end.len();
        let short = written < start.len() && end.len() == start.len();
        if short || (changed && self.kind == Kind::Move) {
            return Err(fail("it was changed while it was copied"));
        }
        if copy.metadata()?.len() != written {
            return Err(fail("the copy is not complete"));
        }
        copy_file_facts(&start, &copy);
        if replace || self.kind == Kind::Move {
            // The other version is about to go, so this one must really be on the disk.
            copy.sync_all()?;
        }
        drop(copy);
        if replace {
            temporary.publish_over(target)?;
        } else {
            temporary.publish_new(target)?;
        }
        Ok(())
    }

    /// Removes the unfinished item. Files that replaced others stay, because those are gone.
    fn remove_copies(&mut self) {
        let copied = std::mem::take(&mut self.copied);
        // Finished folders can be read-only already.
        for part in copied.iter().filter(|part| part.is_dir) {
            open_folder(&part.to);
        }
        for part in copied.into_iter().rev() {
            if part.replaced {
                continue;
            }
            // Only what is still as it was written. A folder only when it is empty.
            let is_ours = |meta: Metadata| {
                meta.is_dir() == part.is_dir && (part.is_dir || meta.len() == part.state.0)
            };
            if fs::symlink_metadata(&part.to).is_ok_and(is_ours) {
                let removed = if part.is_dir {
                    fs::remove_dir(&part.to)
                } else {
                    fs::remove_file(&part.to)
                };
                if let Err(error) = removed {
                    self.problem(&part.to, format!("cannot clean up: {}", reason(&error)));
                }
            }
        }
    }

    /// Removes what was copied, and nothing else.
    fn remove_originals(&mut self, copied: &[Copied]) -> Left {
        let is_changed = |part: &&Copied| {
            let meta = fs::symlink_metadata(&part.from);
            !part.is_dir && !meta.is_ok_and(|meta| state(&meta) == part.state)
        };
        if let Some(part) = copied.iter().find(is_changed) {
            self.problem(
                &part.from,
                "it was changed after it was copied, so the original stays",
            );
            return Left::Everything;
        }
        let mut removed = 0;
        // What is inside a folder comes before the folder.
        for part in copied.iter().rev() {
            let result = if part.is_dir {
                fs::remove_dir(&part.from)
            } else {
                fs::remove_file(&part.from)
            };
            match result {
                Ok(()) => removed += 1,
                Err(error) => {
                    let text = match error.kind() {
                        ErrorKind::DirectoryNotEmpty => {
                            "something is left in it, so it stays".into()
                        }
                        _ => format!("the original stays: {}", reason(&error)),
                    };
                    self.problem(&part.from, text);
                }
            }
        }
        match removed {
            0 => Left::Everything,
            _ if removed == copied.len() => Left::Nothing,
            _ => Left::Some,
        }
    }

    // Trash and undo

    fn trash(&mut self, paths: Vec<PathBuf>) -> Result<(), Fail> {
        self.progress.total_items = paths.len();
        let mut put = Vec::new();
        let since = SystemTime::now();
        let mut result = Ok(());
        for path in paths {
            if let Err(stopped) = self.check_stop() {
                result = Err(stopped);
                break;
            }
            match check_home(&path).and_then(|()| trash_bin::put(&path)) {
                Ok(()) => put.push(path),
                Err(text) => self.problem(&path, text),
            }
            self.progress.items += 1;
            self.show_progress();
        }
        let kept = trash_bin::find(&put, since);
        self.report
            .changes
            .extend(kept.into_iter().map(Change::Trashed));
        result
    }

    /// All or nothing: a step that does not fit any more is not started.
    fn undo(&mut self, changes: Vec<Change>) -> Result<(), Fail> {
        self.kind = Kind::Move;
        self.ask = false;
        for change in &changes {
            self.check_stop()?;
            if let Err((path, text)) = check_undo(change) {
                self.problem(&path, format!("{text}. Nothing was changed."));
                return Ok(());
            }
        }
        let mut made = Vec::new();
        for change in changes.into_iter().rev() {
            self.check_stop()?;
            match change {
                Change::Made { path, .. } => made.push(path),
                Change::Moved { from, to, .. } => {
                    self.transfer(Kind::Move, vec![Item { from: to, to: from }])?;
                }
                Change::RemovedFolder(path) => {
                    if let Err(error) = fs::create_dir(&path)
                        && !path.is_dir()
                    {
                        self.problem(&path, reason(&error));
                    }
                }
                Change::Trashed(kept) => match trash_bin::restore(&kept) {
                    Ok(()) => self.report.results.push(kept.original),
                    Err(text) => self.problem(&kept.original, text),
                },
            }
        }
        self.trash(made)?;
        // There is no redo, so the way back is not remembered.
        self.report.changes.clear();
        Ok(())
    }
}

/// Whether a step can still be undone, or why not.
fn check_undo(change: &Change) -> Result<(), (PathBuf, String)> {
    let is_free = |path: &Path| match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        _ => Err((
            path.to_path_buf(),
            "there is something else with this name now".to_string(),
        )),
    };
    let is_unchanged = |path: &Path, old: u64, now: io::Result<u64>| match now {
        Ok(now) if now == old => Ok(()),
        Ok(_) => Err((path.to_path_buf(), "it was changed since then".to_string())),
        Err(error) => Err((path.to_path_buf(), reason(&error))),
    };
    match change {
        Change::Made { path, stamp } => is_unchanged(path, *stamp, deep_stamp(path)),
        Change::Moved { from, to, stamp: s } => {
            is_unchanged(to, *s, stamp(to))?;
            is_free(from)
        }
        Change::RemovedFolder(_) => Ok(()),
        Change::Trashed(kept) => is_free(&kept.original),
    }
}

/// The system does not work without the home folder and what is around it.
fn check_home(path: &Path) -> Result<(), String> {
    let is_link = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink());
    let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
    let holds_home = |real: PathBuf| home.is_some_and(|home| home.starts_with(real));
    if !is_link && path.canonicalize().is_ok_and(holds_home) {
        return Err("your home folder is in it, so it must stay".into());
    }
    Ok(())
}

/// A disk that is mounted here must not be emptied by a move.
fn check_own_disk(path: &Path, meta: &Metadata, around: &Metadata) -> Result<(), Fail> {
    if meta.is_dir() && other_disk(meta, around) {
        return Err(fail(format!(
            "“{}” is a disk of its own and cannot be moved to another one",
            name_of(path)
        )));
    }
    Ok(())
}

// Facts about files. Some disks cannot hold them, and the content matters more.

/// Only the user can read it until it has the permissions of the original.
fn private_file(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn private_folder(path: &Path) -> io::Result<()> {
    #[allow(unused_mut)]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

#[cfg(unix)]
fn open_folder(path: &Path) {
    let open = std::os::unix::fs::PermissionsExt::from_mode(0o700);
    fs::set_permissions(path, open).ok();
}

#[cfg(not(unix))]
fn open_folder(_: &Path) {}

#[cfg(unix)]
fn permissions(from: &Metadata, now: &Metadata) -> fs::Permissions {
    use std::os::unix::fs::PermissionsExt;
    // A copy belongs to someone else, so it must not run with the rights of its owner. The
    // group bit of a new folder comes from the folder around it.
    let mode = from.permissions().mode() & 0o1777 | now.permissions().mode() & 0o2000;
    fs::Permissions::from_mode(mode)
}

#[cfg(not(unix))]
fn permissions(from: &Metadata, _: &Metadata) -> fs::Permissions {
    from.permissions()
}

fn copy_file_facts(from: &Metadata, copy: &File) {
    copy.set_times(times(from)).ok();
    if let Ok(now) = copy.metadata() {
        copy.set_permissions(permissions(from, &now)).ok();
    }
}

fn copy_folder_facts(from: &Metadata, copy: &Path) {
    if let Ok(folder) = crate::paths::open_for_dates(copy) {
        folder.set_times(times(from)).ok();
    }
    if let Ok(now) = fs::symlink_metadata(copy) {
        fs::set_permissions(copy, permissions(from, &now)).ok();
    }
}

fn times(meta: &Metadata) -> fs::FileTimes {
    let mut times = fs::FileTimes::new();
    if let Ok(modified) = meta.modified() {
        times = times.set_modified(modified);
    }
    if let Ok(accessed) = meta.accessed() {
        times = times.set_accessed(accessed);
    }
    times
}

fn copy_link(from: &Path, target: &Path, replace: bool) -> io::Result<()> {
    let to = fs::read_link(from)?;
    if !replace {
        return make_link(&to, from, target);
    }
    let name = Temporary::name(target);
    make_link(&to, from, &name)?;
    Temporary(Some(name)).publish_over(target)
}

#[cfg(unix)]
fn make_link(to: &Path, _: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(to, link)
}

#[cfg(windows)]
fn make_link(to: &Path, original: &Path, link: &Path) -> io::Result<()> {
    if original.is_dir() {
        std::os::windows::fs::symlink_dir(to, link)
    } else {
        std::os::windows::fs::symlink_file(to, link)
    }
}

/// Makes sure the new names are on the disk before the old ones go.
fn sync_folders(copied: &[Copied]) {
    let mut folders: Vec<_> = copied.iter().filter_map(|part| part.to.parent()).collect();
    folders.sort();
    folders.dedup();
    for folder in folders {
        if let Ok(folder) = File::open(folder) {
            folder.sync_all().ok();
        }
    }
}

#[cfg(test)]
#[path = "file_ops_tests.rs"]
mod tests;

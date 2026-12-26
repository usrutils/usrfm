// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Copies, moves and deletes files when at least one side is a server. It talks to the UI like
//! `file_ops` and keeps the same rules:
//! - Nothing is replaced unless the user said so for this file.
//! - Data is written under a temporary name and gets its real name when it is complete.
//! - A move deletes an original only when its copy is complete and it is still as it was.
//! - Names from servers are checked again before anything is made on this computer.
//!
//! Links are not followed, except a link to a file, whose content is copied.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use smol::channel::{Receiver, Sender, unbounded};

use super::address::{self, is_address};
use super::{Error, Item, Source, is_plain_name, local_name_problem, pool};
use crate::file_ops::{
    self, Choice, Conflict, ConflictKind, Event, Handle, Kind, Problem, Progress, Report, Side,
    Temporary,
};
use crate::format;

const PROGRESS_EVERY: Duration = Duration::from_millis(50);
const MAX_DEPTH: usize = 256;
const LINKS_STAY: &str = "links cannot move to another place, so it stays";

pub enum Task {
    Transfer(Kind, Vec<file_ops::Item>),
    /// For ever, there is no trash on servers.
    Delete(Vec<PathBuf>),
    /// Puts a local file in the place of one that was opened from a server. Asks if that one is
    /// not the same any more.
    Upload {
        from: PathBuf,
        to: PathBuf,
        opened: Item,
    },
}

pub fn start(task: Task) -> io::Result<Handle> {
    let (events, receive) = unbounded();
    let (handle, answers, stop) = Handle::new(receive);
    let mut worker = Worker {
        meter: Meter::new(events, stop),
        answers,
        known: HashMap::new(),
        report: Report::default(),
    };
    std::thread::Builder::new()
        .name("server operation".into())
        .spawn(move || worker.run(task))?;
    Ok(handle)
}

/// What is in some files and folders, to show before they are deleted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub files: usize,
    pub folders: usize,
    pub bytes: u64,
}

/// Counts everything in the folders. Slow, and stops when `stop` is set.
pub fn count(paths: &[PathBuf], stop: &AtomicBool) -> Result<Count, Error> {
    let mut total = Count::default();
    let mut left: Vec<_> = paths.iter().map(|path| (path.clone(), None, 0)).collect();
    while let Some((path, facts, depth)) = left.pop() {
        if stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped);
        }
        let facts = match facts {
            Some(facts) => facts,
            None => look(&path)?.ok_or(Error::NotFound)?,
        };
        if !facts.is_dir || facts.is_link {
            total.files += 1;
            total.bytes += facts.size;
            continue;
        }
        total.folders += 1;
        if depth < MAX_DEPTH {
            let (children, _) = children(&path)?;
            let deeper = |(path, facts)| (path, Some(facts), depth + 1);
            left.extend(children.into_iter().map(deeper));
        }
    }
    Ok(total)
}

// Both sides look the same from here on

#[derive(Debug, Clone, PartialEq, Eq)]
struct Facts {
    is_dir: bool,
    is_link: bool,
    /// A file or a link to one, and nothing like a device.
    is_file: bool,
    size: u64,
    modified: Option<SystemTime>,
}

impl Facts {
    fn is_unchanged(&self, before: &Self) -> bool {
        self.is_dir == before.is_dir
            && self.is_link == before.is_link
            && (self.is_dir || (self.size, self.modified) == (before.size, before.modified))
    }
}

impl From<&Item> for Facts {
    fn from(item: &Item) -> Self {
        Self {
            is_dir: item.is_dir,
            is_link: item.is_link,
            is_file: !item.is_dir,
            size: item.size,
            modified: item.modified,
        }
    }
}

impl From<&fs::Metadata> for Facts {
    fn from(meta: &fs::Metadata) -> Self {
        Self {
            is_dir: meta.is_dir(),
            is_link: meta.is_symlink(),
            is_file: meta.is_file(),
            size: if meta.is_file() { meta.len() } else { 0 },
            modified: meta.modified().ok(),
        }
    }
}

fn look(path: &Path) -> Result<Option<Facts>, Error> {
    if is_address(path) {
        let item = pool::with(path, |source, path| source.look(path))?;
        return Ok(item.as_ref().map(Facts::from));
    }
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some((&meta).into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(local(&error)),
    }
}

/// What is in a folder, and how many entries have unusable names.
fn children(dir: &Path) -> Result<(Vec<(PathBuf, Facts)>, usize), Error> {
    if is_address(dir) {
        let listing = pool::with(dir, |source, path| source.list(path))?;
        let items = listing.items.iter();
        let items = items.map(|item| (address::child(dir, &item.name), item.into()));
        return Ok((items.collect(), listing.left_out));
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(|error| local(&error))? {
        let entry = entry.map_err(|error| local(&error))?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|error| local(&error))?;
        found.push((entry.path(), (&meta).into()));
    }
    Ok((found, 0))
}

fn local(error: &io::Error) -> Error {
    Error::Other(file_ops::reason(error))
}

/// The path of something new in `dir`. This is where hostile names end.
fn new_path(dir: &Path, name: &OsStr) -> Result<PathBuf, Error> {
    let text = name.to_str().filter(|name| is_plain_name(name));
    if is_address(dir) {
        let name = text.ok_or_else(|| Error::other("this name cannot be used on a server"))?;
        return Ok(address::child(dir, name));
    }
    if let Some(problem) = local_name_problem(text.unwrap_or_default()) {
        return Err(Error::other(problem));
    }
    let path = dir.join(name);
    if path.parent() != Some(dir) || path.file_name() != Some(name) {
        return Err(Error::other("this name cannot be used on this computer"));
    }
    Ok(path)
}

/// A file or folder with everything in it, as it was before the work began.
struct Node {
    path: PathBuf,
    facts: Facts,
    children: Vec<Node>,
    left_out: usize,
    /// Why the content of the folder could not be read.
    problem: Option<String>,
}

/// Names that are already in the target folder. None: it is new and empty.
type Taken = Option<HashMap<OsString, Facts>>;

enum Goal {
    New(PathBuf),
    Replace,
    Merge,
    Skip,
}

enum Fail {
    Stopped,
    /// The server is gone, so nothing else can work either.
    Gone(String),
    One(String),
}

impl From<Error> for Fail {
    fn from(error: Error) -> Self {
        match error {
            Error::Stopped => Self::Stopped,
            Error::Offline(text) => Self::Gone(text),
            // Only the page can ask these questions.
            Error::Secret(_) | Error::UnknownKey(_) | Error::ChangedKey(_) => {
                Self::Gone(format!("{error}. Open the server in the sidebar first"))
            }
            error => Self::One(error.to_string()),
        }
    }
}

/// Counts what is done and knows when to stop.
struct Meter {
    progress: Progress,
    events: Sender<Event>,
    stop: Arc<AtomicBool>,
    shown: Option<Instant>,
}

impl Meter {
    fn new(events: Sender<Event>, stop: Arc<AtomicBool>) -> Self {
        Self {
            progress: Progress::default(),
            events,
            stop,
            shown: None,
        }
    }

    fn step(&mut self, bytes: u64) -> bool {
        self.progress.bytes += bytes;
        let is_due = self.shown.is_none_or(|at| at.elapsed() >= PROGRESS_EVERY);
        if is_due {
            self.shown = Some(Instant::now());
            let progress = Event::Progress(self.progress.clone());
            self.events.send_blocking(progress).ok();
        }
        !self.stop.load(Ordering::Relaxed)
    }
}

struct Worker {
    meter: Meter,
    answers: Receiver<(Choice, bool)>,
    /// Answers for all conflicts of a kind.
    known: HashMap<ConflictKind, Choice>,
    report: Report,
}

impl Worker {
    fn run(&mut self, task: Task) {
        let result = match task {
            Task::Transfer(kind, items) => self.transfer(kind, items),
            Task::Delete(paths) => self.delete(&paths),
            Task::Upload { from, to, opened } => self.upload(&from, &to, &opened),
        };
        match result {
            Ok(()) => {}
            Err(Fail::Stopped) => self.report.cancelled = true,
            Err(Fail::Gone(text) | Fail::One(text)) => self.problem(Path::new(""), text),
        }
        let report = std::mem::take(&mut self.report);
        self.meter.events.send_blocking(Event::Done(report)).ok();
    }

    fn problem(&mut self, path: &Path, text: impl Into<String>) {
        self.report.problems.push(Problem {
            path: path.into(),
            text: text.into(),
        });
    }

    fn check_stop(&mut self) -> Result<(), Fail> {
        if self.meter.step(0) {
            Ok(())
        } else {
            Err(Fail::Stopped)
        }
    }

    fn transfer(&mut self, kind: Kind, items: Vec<file_ops::Item>) -> Result<(), Fail> {
        let mut plans = Vec::new();
        for item in items {
            match self.plan(kind, &item) {
                Ok(Some(plan)) => plans.push(plan),
                Ok(None) => {}
                Err(Fail::One(text)) => self.problem(&item.from, text),
                Err(fail) => return Err(fail),
            }
        }
        for (node, to, stays_on_server) in plans {
            let done = if kind == Kind::Move && stays_on_server {
                self.rename(&node, &to, false).map(|_| ())
            } else {
                self.copy_top(kind, &node, &to)
            };
            match done {
                Ok(()) => {}
                Err(Fail::One(text)) => self.problem(&node.path, text),
                Err(fail) => return Err(fail),
            }
        }
        Ok(())
    }

    /// Looks at one item before anything changes. Returns it with its new path, and whether it
    /// can move without a copy.
    fn plan(
        &mut self,
        kind: Kind,
        item: &file_ops::Item,
    ) -> Result<Option<(Node, PathBuf, bool)>, Fail> {
        let one = |text: &str| Fail::One(text.into());
        let from = &item.from;
        let (Some(name), Some(dir)) = (item.to.file_name(), parent(&item.to)) else {
            return Err(one("a whole server cannot be copied or moved"));
        };
        if parent(from).is_none() {
            return Err(one("a whole server cannot be copied or moved"));
        }
        let mut to = new_path(&dir, name)?;
        let facts = look(from)?.ok_or(Error::NotFound)?;
        if *from == to {
            if kind == Kind::Move {
                return Ok(None);
            }
            to = self.free_name(&to, facts.is_dir)?;
        }
        if facts.is_dir && to.starts_with(from) {
            return Err(one("a folder cannot go into itself"));
        }
        if from.starts_with(&to) {
            return Err(one("the folder around it has the same name"));
        }
        let same = address::same_server(from, &to);
        if kind == Kind::Move && same {
            self.meter.progress.total_items += 1;
            let node = Node {
                path: from.clone(),
                facts,
                children: Vec::new(),
                left_out: 0,
                problem: None,
            };
            return Ok(Some((node, to, true)));
        }
        // Between two servers everything goes through this computer.
        let ways = if is_address(from) && is_address(&to) {
            2
        } else {
            1
        };
        let is_followed = kind == Kind::Copy;
        let node = self.read(from.clone(), facts, ways, is_followed, 0)?;
        Ok(Some((node, to, false)))
    }

    /// Reads everything in a folder and adds it to the total.
    fn read(
        &mut self,
        path: PathBuf,
        facts: Facts,
        ways: u64,
        is_followed: bool,
        depth: usize,
    ) -> Result<Node, Fail> {
        self.check_stop()?;
        let mut node = Node {
            path,
            facts,
            children: Vec::new(),
            left_out: 0,
            problem: None,
        };
        self.meter.progress.total_items += 1;
        if !node.facts.is_dir {
            self.meter.progress.total_bytes += node.facts.size * ways;
            return Ok(node);
        }
        if node.facts.is_link && !is_followed {
            return Ok(node);
        }
        if depth > MAX_DEPTH {
            node.problem = Some("there are too many folders inside each other".into());
            return Ok(node);
        }
        match children(&node.path).map_err(Fail::from) {
            Ok((children, left_out)) => {
                node.left_out = left_out;
                for (path, facts) in children {
                    // Links inside are never followed, they could go round in circles.
                    node.children
                        .push(self.read(path, facts, ways, false, depth + 1)?);
                }
            }
            Err(Fail::One(text)) => node.problem = Some(text),
            Err(fail) => return Err(fail),
        }
        Ok(node)
    }

    // Copying

    fn copy_top(&mut self, kind: Kind, node: &Node, to: &Path) -> Result<(), Fail> {
        if kind == Kind::Move && node.facts.is_link {
            return Err(Fail::One(LINKS_STAY.into()));
        }
        let goal = self.goal(node, to, None, false)?;
        let is_new = matches!(goal, Goal::New(_));
        let mut copied = Vec::new();
        let target = self.copy_to(kind, node, to, goal, &mut copied)?;
        if let Some(target) = target {
            // Only what is new on this computer can be taken back.
            if kind == Kind::Copy && is_new && !is_address(&target) {
                self.report.changes.extend(file_ops::made(&target));
            }
            self.report.results.push(target);
        }
        if kind == Kind::Move {
            self.remove_originals(&copied)?;
        }
        Ok(())
    }

    /// `copied` gets everything that is complete, folders behind their content.
    /// Returns the path of the copy, if there is one.
    fn copy_to<'a>(
        &mut self,
        kind: Kind,
        node: &'a Node,
        to: &Path,
        goal: Goal,
        copied: &mut Vec<&'a Node>,
    ) -> Result<Option<PathBuf>, Fail> {
        self.check_stop()?;
        let (target, is_new) = match &goal {
            Goal::Skip => {
                self.forget(node);
                return Ok(None);
            }
            Goal::New(target) => (target.clone(), true),
            Goal::Replace | Goal::Merge => (to.to_path_buf(), false),
        };
        if !node.facts.is_dir {
            self.copy_file(node, &target, !is_new)?;
            self.report.replaced += usize::from(!is_new);
            self.meter.progress.items += 1;
            copied.push(node);
            return Ok(Some(target));
        }
        let taken: Taken = if is_new {
            make_folder(&target)?;
            None
        } else {
            let (children, _) = children(&target)?;
            let named =
                |(path, facts): (PathBuf, Facts)| Some((path.file_name()?.to_os_string(), facts));
            Some(children.into_iter().filter_map(named).collect())
        };
        self.meter.progress.items += 1;
        let before = self.report.problems.len();
        if let Some(text) = &node.problem {
            self.problem(&node.path, text.clone());
        }
        if node.left_out > 0 {
            let names = format::count(node.left_out, "entry has", "entries have");
            let text = format!("{names} a name that cannot be used, so they were left out");
            self.problem(&node.path, text);
        }
        for child in &node.children {
            match self.copy_child(kind, child, &target, taken.as_ref(), copied) {
                Ok(()) => {}
                Err(Fail::One(text)) => self.problem(&child.path, text),
                Err(fail) => return Err(fail),
            }
        }
        if self.report.problems.len() == before {
            copied.push(node);
        }
        Ok(Some(target))
    }

    fn copy_child<'a>(
        &mut self,
        kind: Kind,
        child: &'a Node,
        dir: &Path,
        taken: Option<&HashMap<OsString, Facts>>,
        copied: &mut Vec<&'a Node>,
    ) -> Result<(), Fail> {
        if child.facts.is_link && child.facts.is_dir {
            return Err(Fail::One("links to folders are not copied".into()));
        }
        if child.facts.is_link && kind == Kind::Move {
            return Err(Fail::One(LINKS_STAY.into()));
        }
        let name = child.path.file_name().unwrap_or_default();
        let to = new_path(dir, name)?;
        let goal = match taken {
            None => Goal::New(to.clone()),
            Some(taken) => match taken.get(name) {
                None => Goal::New(to.clone()),
                Some(existing) => self.goal(child, &to, Some(existing.clone()), true)?,
            },
        };
        self.copy_to(kind, child, &to, goal, copied).map(|_| ())
    }

    /// Skipped things count as done.
    fn forget(&mut self, node: &Node) {
        self.meter.progress.items += 1;
        if !node.facts.is_dir {
            let total = &mut self.meter.progress.total_bytes;
            *total = total.saturating_sub(node.facts.size);
        }
        for child in &node.children {
            self.forget(child);
        }
    }

    /// Looks for a conflict and asks. `inside`: in a folder that is being merged.
    fn goal(
        &mut self,
        node: &Node,
        to: &Path,
        mut existing: Option<Facts>,
        inside: bool,
    ) -> Result<Goal, Fail> {
        loop {
            let now = match existing.take() {
                Some(facts) => Some(facts),
                None => look(to)?,
            };
            let Some(now) = now else {
                return Ok(Goal::New(to.into()));
            };
            // A link is never merged into, it could lead anywhere.
            let is_folder = now.is_dir && !now.is_link;
            let kind = match (node.facts.is_dir, is_folder) {
                (true, true) => ConflictKind::Folders,
                (false, false) if !now.is_dir => ConflictKind::Files,
                _ => ConflictKind::Mixed,
            };
            if kind == ConflictKind::Folders && inside {
                return Ok(Goal::Merge);
            }
            let choice = match self.known.get(&kind) {
                Some(choice) => *choice,
                None => {
                    let conflict = Conflict {
                        kind,
                        new: side(&node.path, &node.facts),
                        existing: side(to, &now),
                    };
                    let asked = Event::Conflict(conflict);
                    self.meter.events.send_blocking(asked).ok();
                    let (choice, all) = self.answers.recv_blocking().map_err(|_| Fail::Stopped)?;
                    self.check_stop()?;
                    if all {
                        self.known.insert(kind, choice);
                    }
                    // Someone may have worked on it while the question was open.
                    if !look(to)?.is_some_and(|later| later.is_unchanged(&now)) {
                        self.known.remove(&kind);
                        continue;
                    }
                    choice
                }
            };
            return Ok(match (choice, kind) {
                (Choice::Skip, _) => Goal::Skip,
                (Choice::KeepBoth, _) => Goal::New(self.free_name(to, node.facts.is_dir)?),
                (Choice::Replace, ConflictKind::Files) => Goal::Replace,
                (Choice::Replace, ConflictKind::Folders) => Goal::Merge,
                (Choice::Replace, ConflictKind::Mixed) => {
                    let text = "a file and a folder cannot replace each other";
                    return Err(Fail::One(text.into()));
                }
            });
        }
    }

    fn free_name(&mut self, to: &Path, is_dir: bool) -> Result<PathBuf, Fail> {
        if !is_address(to) {
            return Ok(file_ops::free_name(to, is_dir).map_err(|error| local(&error))?);
        }
        let dir = parent(to).ok_or(Error::NotFound)?;
        let (taken, _) = children(&dir)?;
        let name = to.file_name().unwrap_or_default();
        let is_free = |name: &OsStr| !taken.iter().any(|(path, _)| path.file_name() == Some(name));
        let name = numbered_name(name, is_dir, is_free);
        let name = name.ok_or_else(|| Error::other("there is no free name"))?;
        Ok(new_path(&dir, &name)?)
    }

    // One file

    /// Tries a second time when the connection is lost, with a new one.
    fn copy_file(&mut self, node: &Node, to: &Path, replace: bool) -> Result<(), Fail> {
        if !node.facts.is_file {
            return Err(Fail::One(if node.facts.is_link {
                "links cannot be copied to a server".into()
            } else {
                "only files and folders can be copied to a server".into()
            }));
        }
        let before = self.meter.progress.clone();
        match self.copy_file_once(node, to, replace) {
            Err(Error::Offline(_)) => {
                for path in [&node.path, to] {
                    if is_address(path) {
                        pool::drop_connection(path);
                    }
                }
                self.meter.progress = before;
                // The first try may have come through before the connection was lost.
                if !replace && look(to)?.is_some() {
                    let text = "the connection was lost at the end. Look at the copy";
                    return Err(Fail::One(text.into()));
                }
                Ok(self.copy_file_once(node, to, replace)?)
            }
            result => Ok(result?),
        }
    }

    fn copy_file_once(&mut self, node: &Node, to: &Path, replace: bool) -> Result<(), Error> {
        match (is_address(&node.path), is_address(to)) {
            (true, false) => self.download(node, to, replace),
            (false, true) => self.send(&node.path, &node.facts, to, replace),
            _ => {
                let waiting = waiting_room()?.join("copy");
                let temporary = Temporary(Some(Temporary::name(&waiting)));
                let path = temporary.0.clone().unwrap_or_default();
                self.fetch(node, &path)?;
                let meta = fs::symlink_metadata(&path).map_err(|error| local(&error))?;
                self.send(&path, &(&meta).into(), to, replace)
            }
        }
    }

    /// Reads a file from a server into a new local file.
    fn fetch(&mut self, node: &Node, to: &Path) -> Result<File, Error> {
        let mut file = File::create_new(to).map_err(|error| local(&error))?;
        let before = self.meter.progress.bytes;
        let (source, path) = pool::source(&node.path)?;
        source.read(&path, &mut file, &mut |bytes| self.meter.step(bytes))?;
        let count = self.meter.progress.bytes - before;
        if count != node.facts.size {
            let now = look(&node.path)?;
            return Err(Error::other(match now {
                Some(now) if now.size == node.facts.size => "the server did not send everything",
                _ => "it changed while it was copied",
            }));
        }
        Ok(file)
    }

    fn download(&mut self, node: &Node, to: &Path, replace: bool) -> Result<(), Error> {
        let temporary = Temporary(Some(Temporary::name(to)));
        let path = temporary.0.clone().unwrap_or_default();
        let file = self.fetch(node, &path)?;
        if let Some(time) = node.facts.modified {
            file.set_modified(time).ok();
        }
        if replace
            && let Ok(old) = fs::symlink_metadata(to)
            && old.is_file()
        {
            fs::set_permissions(&path, old.permissions()).ok();
        }
        file.sync_all().map_err(|error| local(&error))?;
        drop(file);
        let named = if replace {
            temporary.publish_over(to)
        } else {
            temporary.publish_new(to)
        };
        named.map_err(|error| local(&error))
    }

    /// Writes a local file to a server.
    fn send(&mut self, from: &Path, facts: &Facts, to: &Path, replace: bool) -> Result<(), Error> {
        let mut file = File::open(from).map_err(|error| local(&error))?;
        let is_same = |file: &File| {
            let meta = file.metadata();
            meta.is_ok_and(|meta| Facts::from(&meta).is_unchanged(facts))
        };
        let changed = || Error::other("it changed while it was copied");
        if !is_same(&file) {
            return Err(changed());
        }
        let (source, path) = pool::source(to)?;
        let mut step = |bytes| self.meter.step(bytes);
        if source.writes_whole() {
            source.write(&path, &mut file, facts.size, &mut step)?;
            return check_size(source.as_ref(), &path, facts.size);
        }
        // Next to the goal, so the last step is only a new name.
        let temporary = Temporary::name(Path::new(&path));
        let temporary = temporary.to_string_lossy().replace('\\', "/");
        let mut result = source.write(&temporary, &mut file, facts.size, &mut step);
        if result.is_ok() {
            result = check_size(source.as_ref(), &temporary, facts.size);
        }
        if result.is_ok() && !is_same(&file) {
            result = Err(changed());
        }
        let result = result.and_then(|()| {
            if replace {
                return source.replace(&temporary, &path);
            }
            // The name was free before, but that can be a while ago.
            if source.look(&path)?.is_some() {
                return Err(Error::Exists);
            }
            source.rename(&temporary, &path, &mut |_| true)
        });
        if result.is_err() {
            // On a new connection if this one is gone.
            let unfinished = address_like(to, &temporary);
            if let Some((source, path)) = unfinished.and_then(|path| pool::source(&path).ok()) {
                source.remove(&path, false).ok();
            }
        }
        result
    }

    // Moving

    /// Gives something a new path on the same server. Returns whether nothing is left behind.
    fn rename(&mut self, node: &Node, to: &Path, inside: bool) -> Result<bool, Fail> {
        self.check_stop()?;
        let from = &node.path;
        let goal = self.goal(node, to, None, inside)?;
        let (source, old) = pool::source(from)?;
        let on_server = |path: &Path| {
            let split = address::split(path);
            split
                .map(|(_, path)| path)
                .ok_or(Fail::One("this name cannot be used".into()))
        };
        let result = match goal {
            Goal::Skip => return Ok(false),
            Goal::New(target) => {
                let new = on_server(&target)?;
                source.rename(&old, &new, &mut |bytes| self.meter.step(bytes))?;
                target
            }
            Goal::Replace => {
                source.replace(&old, &on_server(to)?)?;
                self.report.replaced += 1;
                to.to_path_buf()
            }
            Goal::Merge => {
                let (inner, left_out) = children(from)?;
                let mut is_empty = left_out == 0;
                for (path, facts) in inner {
                    let child = Node {
                        path,
                        facts,
                        children: Vec::new(),
                        left_out: 0,
                        problem: None,
                    };
                    let target = new_path(to, child.path.file_name().unwrap_or_default());
                    let moved = target
                        .map_err(Fail::from)
                        .and_then(|target| self.rename(&child, &target, true));
                    match moved {
                        Ok(gone) => is_empty &= gone,
                        Err(Fail::One(text)) => {
                            is_empty = false;
                            self.problem(&child.path, text);
                        }
                        Err(fail) => return Err(fail),
                    }
                }
                if is_empty {
                    source.remove(&old, true)?;
                }
                if !inside {
                    self.report.results.push(to.to_path_buf());
                }
                return Ok(is_empty);
            }
        };
        self.meter.progress.items += 1;
        if !inside {
            self.report.results.push(result);
        }
        Ok(true)
    }

    /// The last step of a move: only what was copied, and only if it is still the same.
    fn remove_originals(&mut self, copied: &[&Node]) -> Result<(), Fail> {
        for node in copied {
            // Everything is copied, so stopping here leaves both.
            self.check_stop()?;
            let result = match look(&node.path) {
                Ok(Some(now)) if now.is_unchanged(&node.facts) => remove(&node.path, now.is_dir),
                Ok(Some(_)) => Err(Error::other("it changed while it was copied, so it stays")),
                Ok(None) => Ok(()),
                Err(error) => Err(error),
            };
            match result.map_err(Fail::from) {
                Ok(()) => {}
                Err(Fail::One(text)) => {
                    let text = format!("copied, but the original was not removed: {text}");
                    self.problem(&node.path, text);
                }
                Err(fail) => return Err(fail),
            }
        }
        Ok(())
    }

    // Deleting

    fn delete(&mut self, paths: &[PathBuf]) -> Result<(), Fail> {
        for path in paths {
            let deleted = match look(path) {
                Ok(Some(facts)) => self.delete_one(path, &facts, 0),
                Ok(None) => continue,
                Err(error) => Err(error.into()),
            };
            match deleted {
                Ok(_) => {}
                Err(Fail::One(text)) => self.problem(path, text),
                Err(fail) => return Err(fail),
            }
        }
        Ok(())
    }

    /// Returns whether it is gone.
    fn delete_one(&mut self, path: &Path, facts: &Facts, depth: usize) -> Result<bool, Fail> {
        self.check_stop()?;
        if parent(path).is_none() || !is_address(path) {
            return Err(Fail::One("a whole server cannot be deleted".into()));
        }
        self.meter.progress.total_items += 1;
        // A link itself is deleted, never what it leads to.
        let is_folder = facts.is_dir && !facts.is_link;
        if is_folder {
            if depth > MAX_DEPTH {
                let text = "there are too many folders inside each other";
                return Err(Fail::One(text.into()));
            }
            let (children, left_out) = children(path)?;
            let mut is_empty = left_out == 0;
            if left_out > 0 {
                let text = "it holds names that cannot be used, so it was not deleted";
                self.problem(path, text);
            }
            for (child, facts) in children {
                match self.delete_one(&child, &facts, depth + 1) {
                    Ok(gone) => is_empty &= gone,
                    Err(Fail::One(text)) => {
                        is_empty = false;
                        self.problem(&child, text);
                    }
                    Err(fail) => return Err(fail),
                }
            }
            if !is_empty {
                return Ok(false);
            }
        }
        match remove(path, is_folder) {
            Ok(()) | Err(Error::NotFound) => {}
            Err(error) => return Err(error.into()),
        }
        self.meter.progress.items += 1;
        Ok(true)
    }

    // Files that were opened

    fn upload(&mut self, from: &Path, to: &Path, opened: &Item) -> Result<(), Fail> {
        let facts = look(from)?.ok_or(Error::NotFound)?;
        self.meter.progress.total_items = 1;
        self.meter.progress.total_bytes = facts.size;
        let node = Node {
            path: from.into(),
            facts,
            children: Vec::new(),
            left_out: 0,
            problem: None,
        };
        let is_same = |now: &Facts| now.is_unchanged(&opened.into());
        let goal = match look(to)? {
            Some(now) if is_same(&now) => Goal::Replace,
            now => self.goal(&node, to, now, false)?,
        };
        if let Some(target) = self.copy_to(Kind::Copy, &node, to, goal, &mut Vec::new())? {
            self.report.results.push(target);
        }
        Ok(())
    }
}

fn side(path: &Path, facts: &Facts) -> Side {
    Side {
        path: path.into(),
        is_dir: facts.is_dir,
        size: facts.size,
        modified: facts.modified,
    }
}

fn parent(path: &Path) -> Option<PathBuf> {
    if is_address(path) {
        address::parent(path)
    } else {
        path.parent().map(Path::to_path_buf)
    }
}

fn make_folder(path: &Path) -> Result<(), Error> {
    if is_address(path) {
        let (source, path) = pool::source(path)?;
        source.make_folder(&path)
    } else {
        fs::create_dir(path).map_err(|error| local(&error))
    }
}

fn remove(path: &Path, is_dir: bool) -> Result<(), Error> {
    if is_address(path) {
        let (source, path) = pool::source(path)?;
        return source.remove(&path, is_dir);
    }
    let removed = if is_dir {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    };
    removed.map_err(|error| local(&error))
}

fn check_size(source: &dyn Source, path: &str, size: u64) -> Result<(), Error> {
    match source.look(path)? {
        Some(item) if item.size == size => Ok(()),
        _ => Err(Error::other("the server did not keep everything")),
    }
}

/// Another path on the server of this address.
fn address_like(address: &Path, path: &str) -> Option<PathBuf> {
    let (server, _) = address::split(address)?;
    Some(address::join_path(&server, path))
}

/// `name (2).ext`, or the next number that is free.
pub fn numbered_name(
    name: &OsStr,
    is_dir: bool,
    is_free: impl Fn(&OsStr) -> bool,
) -> Option<OsString> {
    let (stem, extension) = file_ops::split_name(name, is_dir);
    let (stem, first) = match stem.to_str().and_then(file_ops::numbered) {
        Some((stem, number)) => (OsString::from(stem), number + 1),
        None => (stem, 2),
    };
    (first..first.saturating_add(100_000)).find_map(|number| {
        let mut name = stem.clone();
        name.push(format!(" ({number})"));
        name.push(&extension);
        is_free(&name).then_some(name)
    })
}

/// A folder of its own for files between two servers. Only the user can look into it.
fn waiting_room() -> Result<PathBuf, Error> {
    let dir = super::opened::folder().join("between");
    super::opened::private_folder(&dir).map_err(|error| local(&error))?;
    Ok(dir)
}

#[cfg(all(test, unix))]
#[path = "transfer_tests.rs"]
mod tests;

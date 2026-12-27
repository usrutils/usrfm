// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Unpacks archives into a hidden folder first, and then moves everything into place.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use super::names::{self, file_name, shown};
use super::place::{self, Staging};
use super::read::{self, Entry, Kind, Position};
use super::{Answer, Choice, Format, Link, Question, Report, Secret, Stop, detect, program};

/// A target of a link that is longer than this is not one.
const MAX_TARGET: u64 = 4096;
/// How often the free space is looked up, in bytes written.
const SPACE_STEP: u64 = 64 * 1024 * 1024;
/// Never fills the disk completely.
const KEEP_FREE: u64 = 100 * 1024 * 1024;
/// Text packs to about a tenth, and even logs rarely below a hundredth.
const HUGE_RATIO: u64 = 200;
const HUGE_SIZE: u64 = 1024 * 1024 * 1024;
const HUGE_COUNT: usize = 1_000_000;
/// Reasons in the report. More are only counted.
const MAX_NAMES: usize = 3;

pub struct Extract {
    pub archives: Vec<PathBuf>,
    /// None: beside each archive.
    pub target: Option<PathBuf>,
    /// Makes a folder with the name of the archive.
    pub own_folder: bool,
    pub password: Option<Secret>,
}

pub fn run(request: &Extract, link: &mut Link) -> Result<Report, Stop> {
    let mut report = Report::default();
    let mut problems = Vec::new();
    let mut password = request.password.clone();
    let mut for_all = None;
    let count = request.archives.len();
    for (ix, archive) in request.archives.iter().enumerate() {
        let part = (ix as f64 / count as f64, 1. / count as f64);
        let result = extract_one(
            archive,
            request,
            &mut password,
            &mut for_all,
            part,
            link,
            &mut report,
        );
        match result {
            Ok(()) => {}
            Err(Stop::Failed(problem)) if count > 1 => problems.push(problem),
            Err(stop) => return Err(stop),
        }
    }
    if problems.len() == count {
        return Stop::failed(problems.join("\n"));
    }
    report.notes.splice(0..0, problems);
    Ok(report)
}

fn extract_one(
    archive: &Path,
    request: &Extract,
    password: &mut Option<Secret>,
    for_all: &mut Option<Choice>,
    part: (f64, f64),
    link: &mut Link,
    report: &mut Report,
) -> Result<(), Stop> {
    let format = detect(archive)?;
    let target = match (&request.target, archive.parent()) {
        (Some(target), _) => target.as_path(),
        (None, Some(parent)) => parent,
        (None, None) => return Stop::failed("The archive is in no folder."),
    };
    let staging = Staging::new(target)?;
    let unpacked = loop {
        let mut unpacker = Unpacker::new(archive, &staging, part, link)?;
        match unpacker.unpack(archive, format, password.as_ref()) {
            Ok(()) => break unpacker.finish()?,
            Err(Stop::Password(wrong)) => {
                staging.clear()?;
                let archive = shown(&file_name(archive));
                match link.ask(Question::Password { archive, wrong })? {
                    Answer::Password(new) => *password = Some(new),
                    _ => return Err(Stop::Cancelled),
                }
            }
            Err(stop) => return Err(stop),
        }
    };
    link.check()?;

    if request.own_folder {
        let name = file_name(archive);
        let folder = place::free_name(target, names::stem(&name), true, |_| false);
        place::move_new(&staging.files(), &folder)
            .map_err(|error| Stop::io("move the files to their place", &error))?;
        report.made.push(folder);
    } else {
        let mut plan = place::plan(&staging.files(), target, for_all, link)?;
        link.check()?;
        place::commit(&plan.steps, &staging)?;
        report.made.append(&mut plan.made);
        if !plan.skipped.is_empty() {
            let note = "kept the existing one";
            report
                .notes
                .push(listed(&plan.skipped, plan.skipped.len(), note));
        }
    }
    report.files += unpacked.files;
    report.bytes += unpacked.bytes;
    report.notes.extend(unpacked.notes);
    Ok(())
}

/// "a, b, c and 4 more: `why`"
pub fn listed(names: &[String], count: usize, why: &str) -> String {
    let some = names[..names.len().min(MAX_NAMES)].join(", ");
    match count.saturating_sub(MAX_NAMES) {
        0 => format!("{some}: {why}"),
        more => format!("{some} and {more} more: {why}"),
    }
}

// Unpacking

/// Why an entry is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Why {
    Outside,
    LinkOutside,
    Special,
    Clash,
    BadName,
    NoLinks,
    LostOriginal,
}

impl Why {
    const ALL: [Self; 7] = [
        Self::Outside,
        Self::LinkOutside,
        Self::Special,
        Self::Clash,
        Self::BadName,
        Self::NoLinks,
        Self::LostOriginal,
    ];

    fn text(self) -> &'static str {
        match self {
            Self::Outside => "left out, it would be saved outside of the folder",
            Self::LinkOutside => "left out, the link points outside of the folder",
            Self::Special => "left out, it is a device and not a file",
            Self::Clash => "left out, something else in the archive has this name",
            Self::BadName => "left out, this system cannot have such a name",
            Self::NoLinks => "left out, links are not possible here",
            Self::LostOriginal => "left out, the file it belongs to is missing",
        }
    }
}

struct Unpacked {
    files: usize,
    bytes: u64,
    notes: Vec<String>,
}

struct Unpacker<'a> {
    link: &'a mut Link,
    archive: String,
    /// Size of the archive.
    packed: u64,
    root: PathBuf,
    /// Bits that new files do not get here.
    umask: u32,
    /// Files of the archive that are there already.
    written: HashSet<PathBuf>,
    links: Vec<(PathBuf, PathBuf)>,
    folders: Vec<(PathBuf, Option<u32>, Option<SystemTime>)>,
    left_out: HashMap<Why, (Vec<String>, usize)>,
    files: usize,
    bytes: u64,
    /// Size of the content, if it is known before.
    total: Option<u64>,
    position: Position,
    /// Where the progress of this archive starts, and how much of the whole it is.
    part: (f64, f64),
    next_space: u64,
    may_be_huge: bool,
}

impl<'a> Unpacker<'a> {
    fn new(
        archive: &Path,
        staging: &Staging,
        part: (f64, f64),
        link: &'a mut Link,
    ) -> Result<Self, Stop> {
        let root = staging.files();
        let made = fs::metadata(&root).map_err(|error| Stop::io("read a new folder", &error))?;
        Ok(Self {
            link,
            archive: shown(&file_name(archive)),
            packed: fs::metadata(archive).map_or(0, |data| data.len()),
            root,
            umask: read::permissions(&made).map_or(0, |mode| !mode & 0o777),
            written: HashSet::new(),
            links: Vec::new(),
            folders: Vec::new(),
            left_out: HashMap::new(),
            files: 0,
            bytes: 0,
            total: None,
            position: Position::default(),
            part,
            next_space: SPACE_STEP,
            may_be_huge: false,
        })
    }

    fn unpack(
        &mut self,
        archive: &Path,
        format: Format,
        password: Option<&Secret>,
    ) -> Result<(), Stop> {
        if format == Format::Rar {
            return self.unpack_with_program(archive, password);
        }
        if matches!(format, Format::Zip | Format::SevenZip) {
            // The sizes are listed, so problems show before anything is written.
            let mut total = 0u64;
            let mut count = 0;
            let position = Position::default();
            read::walk(
                archive,
                format,
                password,
                true,
                &position,
                &mut |entry, _| {
                    total = total.saturating_add(entry.size.unwrap_or(0));
                    count += 1;
                    Ok(())
                },
            )?;
            self.check_total(total, count)?;
        }
        let position = self.position.clone();
        read::walk(
            archive,
            format,
            password,
            false,
            &position,
            &mut |entry, content| self.add(entry, content),
        )
    }

    fn check_total(&mut self, total: u64, count: usize) -> Result<(), Stop> {
        self.total = Some(total);
        self.check_space(total)?;
        if is_huge(total, self.packed) || count > HUGE_COUNT {
            self.ask_huge(total, true)?;
        }
        Ok(())
    }

    fn check_space(&self, needed: u64) -> Result<(), Stop> {
        match crate::wormhole::free_space(&self.root) {
            Some(free) if free < needed => Stop::failed(format!(
                "Not enough space: the content needs {}, and {} are free.",
                crate::format::size(needed),
                crate::format::size(free)
            )),
            _ => Ok(()),
        }
    }

    fn ask_huge(&mut self, size: u64, is_total: bool) -> Result<(), Stop> {
        let answer = self.link.ask(Question::Huge {
            archive: self.archive.clone(),
            packed: self.packed,
            size,
            is_total,
        })?;
        if answer != Answer::GoOn {
            return Err(Stop::Cancelled);
        }
        self.may_be_huge = true;
        Ok(())
    }

    fn leave_out(&mut self, name: &[u8], why: Why) {
        let (names, count) = self.left_out.entry(why).or_default();
        *count += 1;
        if names.len() < MAX_NAMES {
            names.push(shown(&String::from_utf8_lossy(name)));
        }
    }

    fn add(&mut self, entry: &Entry, content: &mut dyn Read) -> Result<(), Stop> {
        self.link.check()?;
        let Some(path) = names::inside(&entry.name, entry.backslash) else {
            self.leave_out(&entry.name, Why::Outside);
            return Ok(());
        };
        if path.as_os_str().is_empty() {
            // `./` is the target itself.
            return Ok(());
        }
        let result = match &entry.kind {
            Kind::Folder => self.add_folder(&path, entry),
            Kind::File => self.add_file(&path, entry, content),
            Kind::Same(original) => self.add_same(&path, original, entry),
            Kind::LinkTo(target) => self.add_link(&path, target),
            Kind::Link => {
                let mut target = Vec::new();
                content
                    .take(MAX_TARGET + 1)
                    .read_to_end(&mut target)
                    .map_err(|error| self.read_problem(entry, &error))?;
                self.add_link(&path, &target)
            }
            Kind::Special => Ok(Some(Why::Special)),
        }?;
        if let Some(why) = result {
            self.leave_out(&entry.name, why);
        }
        Ok(())
    }

    /// Makes the folders around an entry. There are no links yet, so this stays inside.
    fn make_parents(&self, path: &Path) -> Result<Option<Why>, Stop> {
        self.make_folder(path.parent().unwrap_or(Path::new("")))
    }

    fn make_folder(&self, path: &Path) -> Result<Option<Why>, Stop> {
        match fs::create_dir_all(self.root.join(path)) {
            Ok(()) => Ok(None),
            Err(error) => match error.kind() {
                io::ErrorKind::AlreadyExists | io::ErrorKind::NotADirectory => Ok(Some(Why::Clash)),
                io::ErrorKind::InvalidFilename => Ok(Some(Why::BadName)),
                _ => Err(self.write_problem(path, &error)),
            },
        }
    }

    fn write_problem(&self, path: &Path, error: &io::Error) -> Stop {
        let name = shown(&path.to_string_lossy());
        Stop::io(format!("write {name}"), error)
    }

    fn read_problem(&self, entry: &Entry, error: &io::Error) -> Stop {
        if entry.encrypted {
            // Old zip encryption only notices some wrong passwords at the start.
            return Stop::Password(true);
        }
        let name = shown(&String::from_utf8_lossy(&entry.name));
        let error = shown(&error.to_string());
        Stop::Failed(format!("{} is damaged at {name}: {error}", self.archive))
    }

    fn add_folder(&mut self, path: &Path, entry: &Entry) -> Result<Option<Why>, Stop> {
        let result = self.make_folder(path)?;
        if result.is_none() {
            let mode = entry.mode.filter(|mode| mode & 0o777 != 0);
            self.folders.push((path.into(), mode, entry.modified));
        }
        Ok(result)
    }

    fn add_file(
        &mut self,
        path: &Path,
        entry: &Entry,
        content: &mut dyn Read,
    ) -> Result<Option<Why>, Stop> {
        if let Some(why) = self.make_parents(path)? {
            return Ok(Some(why));
        }
        let mut full = self.root.join(path);
        if let Ok(there) = fs::symlink_metadata(&full) {
            if there.is_dir() {
                return Ok(Some(Why::Clash));
            }
            if self.written.contains(path) {
                // An archive can hold newer versions of a file. The last one counts.
                fs::remove_file(&full).map_err(|error| self.write_problem(path, &error))?;
            } else {
                // "A" and "a" are the same name on some disks.
                let name = file_name(path);
                full =
                    place::free_name(full.parent().unwrap_or(&self.root), &name, false, |_| false);
            }
        }
        let mut file = match place::new_file(&full) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::InvalidFilename => {
                return Ok(Some(Why::BadName));
            }
            Err(error) => return Err(self.write_problem(path, &error)),
        };
        self.copy(path, entry, content, &mut file)?;
        self.set_mode(&file, entry.mode);
        if let Some(modified) = entry.modified {
            file.set_modified(modified).ok();
        }
        self.written.insert(path.into());
        self.files += 1;
        Ok(None)
    }

    fn copy(
        &mut self,
        path: &Path,
        entry: &Entry,
        content: &mut dyn Read,
        file: &mut File,
    ) -> Result<(), Stop> {
        let name = file_name(path);
        let mut buffer = vec![0; 128 * 1024];
        let mut size = 0u64;
        loop {
            self.link.check()?;
            let count = match content.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(self.read_problem(entry, &error)),
            };
            size += count as u64;
            if entry.size.is_some_and(|known| size > known) {
                let error = io::Error::other("there is more content than announced");
                return Err(self.read_problem(entry, &error));
            }
            file.write_all(&buffer[..count])
                .map_err(|error| self.write_problem(path, &error))?;
            self.bytes += count as u64;
            self.watch()?;
            self.report(&name);
        }
        if entry.size.is_some_and(|known| size < known) {
            let error = io::Error::other("the end is missing");
            return Err(self.read_problem(entry, &error));
        }
        Ok(())
    }

    /// Stops content that never ends.
    fn watch(&mut self) -> Result<(), Stop> {
        if !self.may_be_huge && self.total.is_none() && is_huge(self.bytes, self.packed) {
            self.ask_huge(self.bytes, false)?;
        }
        if self.bytes >= self.next_space {
            self.next_space = self.bytes + SPACE_STEP;
            if crate::wormhole::free_space(&self.root).is_some_and(|free| free < KEEP_FREE) {
                return Stop::failed("The disk is almost full. Nothing was extracted.");
            }
        }
        Ok(())
    }

    fn report(&mut self, name: &str) {
        let part = match self.total {
            Some(0) => 1.,
            Some(total) => self.bytes as f64 / total as f64,
            None => self.position.get() as f64 / self.packed.max(1) as f64,
        };
        let (start, length) = self.part;
        self.link
            .progress(start + part.min(1.) * length, self.bytes, name);
    }

    #[cfg(unix)]
    fn set_mode(&self, file: &File, mode: Option<u32>) {
        use std::os::unix::fs::PermissionsExt;

        // Never setuid and the like, and no more rights than new files get here.
        if let Some(mode) = mode.map(|mode| mode & 0o777 & !self.umask)
            && mode != 0
        {
            file.set_permissions(fs::Permissions::from_mode(mode)).ok();
        }
    }

    #[cfg(not(unix))]
    fn set_mode(&self, _: &File, _: Option<u32>) {}

    /// A second name for a file that is already unpacked.
    fn add_same(
        &mut self,
        path: &Path,
        original: &[u8],
        entry: &Entry,
    ) -> Result<Option<Why>, Stop> {
        let original = match names::inside(original, entry.backslash) {
            Some(original) if self.written.contains(&original) => original,
            Some(_) => return Ok(Some(Why::LostOriginal)),
            None => return Ok(Some(Why::LinkOutside)),
        };
        if original == path {
            return Ok(None);
        }
        if let Some(why) = self.make_parents(path)? {
            return Ok(Some(why));
        }
        let (from, to) = (self.root.join(&original), self.root.join(path));
        if fs::symlink_metadata(&to).is_ok() {
            return Ok(Some(Why::Clash));
        }
        fs::hard_link(&from, &to)
            .or_else(|_| fs::copy(&from, &to).map(|_| ()))
            .map_err(|error| self.write_problem(path, &error))?;
        self.written.insert(path.into());
        self.files += 1;
        Ok(None)
    }

    fn add_link(&mut self, path: &Path, target: &[u8]) -> Result<Option<Why>, Stop> {
        if target.is_empty() || target.len() as u64 > MAX_TARGET || target.contains(&0) {
            return Ok(Some(Why::LinkOutside));
        }
        // Links are made at the end, so nothing is ever written through one.
        self.links.push((path.into(), link_target(target)));
        Ok(None)
    }

    /// Makes the links, and sets the times of the folders after everything is in them.
    fn finish(mut self) -> Result<Unpacked, Stop> {
        let links = std::mem::take(&mut self.links);
        let targets: HashMap<&Path, &Path> = links
            .iter()
            .map(|(path, target)| (path.as_path(), target.as_path()))
            .collect();
        for (path, target) in &links {
            self.link.check()?;
            let name = path.to_string_lossy();
            // An older version of a link that comes again.
            if targets.get(path.as_path()) != Some(&target.as_path()) {
                continue;
            }
            if !names::link_stays_inside(path, |path| targets.get(path).copied()) {
                self.leave_out(name.as_bytes(), Why::LinkOutside);
                continue;
            }
            let full = self.root.join(path);
            // The parents can hold no links: a link is only made where nothing is, and
            // folders are never made through one.
            let blocked = self.has_link_above(path) || fs::symlink_metadata(&full).is_ok();
            let why = if blocked {
                Some(Why::Clash)
            } else {
                match self.make_parents(path)? {
                    Some(why) => Some(why),
                    None => make_link(target, &full).err().map(|_| Why::NoLinks),
                }
            };
            match why {
                Some(why) => self.leave_out(name.as_bytes(), why),
                None => self.files += 1,
            }
        }
        // The innermost first, since a change inside changes the time.
        self.folders
            .sort_by_key(|(path, ..)| path.components().count());
        for (path, mode, modified) in self.folders.iter().rev() {
            let full = self.root.join(path);
            // A folder that is open can be changed and looked into by its owner.
            #[cfg(unix)]
            if let Some(mode) = mode {
                use std::os::unix::fs::PermissionsExt;
                let mode = (mode & 0o777 & !self.umask) | 0o700;
                fs::set_permissions(&full, fs::Permissions::from_mode(mode)).ok();
            }
            #[cfg(not(unix))]
            let _ = mode;
            if let Some(modified) = modified {
                crate::paths::open_for_dates(&full)
                    .and_then(|folder| folder.set_modified(*modified))
                    .ok();
            }
        }
        let notes = Why::ALL.into_iter().filter_map(|why| {
            let (names, count) = self.left_out.get(&why)?;
            Some(listed(names, *count, why.text()))
        });
        Ok(Unpacked {
            notes: notes.collect(),
            files: self.files,
            bytes: self.bytes,
        })
    }

    fn has_link_above(&self, path: &Path) -> bool {
        let above = path.ancestors().skip(1);
        above
            .take_while(|dir| !dir.as_os_str().is_empty())
            .any(|dir| fs::symlink_metadata(self.root.join(dir)).is_ok_and(|d| d.is_symlink()))
    }

    // RAR

    fn unpack_with_program(
        &mut self,
        archive: &Path,
        password: Option<&Secret>,
    ) -> Result<(), Stop> {
        let program = program::find(archive, password, self.link)?;
        let mut names = HashMap::new();
        for name in &program.names {
            let path = names::inside(name.as_encoded_bytes(), true);
            // Another program writes these files, so one bad name is enough to stop.
            let Some(path) = path else {
                return Stop::failed(format!(
                    "{} was not extracted. {} would be saved outside of the folder.",
                    self.archive,
                    shown(&name.to_string_lossy())
                ));
            };
            names.insert(path, name.clone());
        }
        self.check_total(program.size.unwrap_or(0), names.len())?;
        let root = self.root.clone();
        program.extract(&root, password, self.link, |link, percent, name| {
            let (start, length) = self.part;
            link.progress(start + percent * length, 0, name);
        })?;
        self.take_over(Path::new(""), &mut names)?;
        // What the program did not write must not go unnoticed.
        for name in names.into_values() {
            self.leave_out(name.as_encoded_bytes(), Why::NoLinks);
        }
        Ok(())
    }

    /// Checks what the other program has written. Links are not wanted.
    fn take_over(
        &mut self,
        dir: &Path,
        names: &mut HashMap<PathBuf, OsString>,
    ) -> Result<(), Stop> {
        let failed = |error: io::Error| Stop::io("read the new files", &error);
        for entry in fs::read_dir(self.root.join(dir)).map_err(failed)? {
            self.link.check()?;
            let entry = entry.map_err(failed)?;
            let path = dir.join(entry.file_name());
            let data = fs::symlink_metadata(entry.path()).map_err(failed)?;
            if data.is_dir() {
                names.remove(&path);
                self.take_over(&path, names)?;
            } else if data.is_file() {
                names.remove(&path);
                if let Ok(file) = File::open(entry.path()) {
                    self.set_mode(&file, read::permissions(&data));
                }
                self.files += 1;
                self.bytes += data.len();
            } else {
                fs::remove_file(entry.path()).map_err(failed)?;
            }
        }
        Ok(())
    }
}

fn is_huge(size: u64, packed: u64) -> bool {
    size > HUGE_SIZE && size / packed.max(1) > HUGE_RATIO
}

#[cfg(unix)]
fn link_target(target: &[u8]) -> PathBuf {
    let target: OsString = std::os::unix::ffi::OsStringExt::from_vec(target.to_vec());
    target.into()
}

#[cfg(not(unix))]
fn link_target(target: &[u8]) -> PathBuf {
    String::from_utf8_lossy(target).replace('/', "\\").into()
}

#[cfg(unix)]
fn make_link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(windows)]
fn make_link(target: &Path, at: &Path) -> io::Result<()> {
    let is_dir = at.parent().is_some_and(|dir| dir.join(target).is_dir());
    if is_dir {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    }
}

// Looking inside

/// What the dialog shows about archives before they are unpacked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub files: usize,
    pub folders: usize,
    pub size: u64,
    /// The content or the list of files needs a password.
    pub encrypted: bool,
    /// The files are not even listed without the password.
    pub hidden: bool,
}

/// Adds up the content. A packed tar file has to be read as a whole for that, so it can take
/// a while and can be stopped, which gives None.
pub fn summary(archives: &[PathBuf], stop: &AtomicBool) -> Option<Result<Summary, String>> {
    let stopped = || stop.load(std::sync::atomic::Ordering::Relaxed);
    let mut sum = Summary::default();
    for archive in archives {
        match add_up(archive, &mut sum, &stopped) {
            Ok(()) => {}
            Err(Stop::Cancelled) => return None,
            Err(Stop::Password(_)) => {
                sum.encrypted = true;
                sum.hidden = true;
            }
            Err(Stop::Failed(error)) => return Some(Err(error)),
        }
    }
    Some(Ok(sum))
}

fn add_up(archive: &Path, sum: &mut Summary, stopped: &dyn Fn() -> bool) -> Result<(), Stop> {
    let format = detect(archive)?;
    if format == Format::Rar {
        let (_job, link) = super::channels();
        let program = program::find(archive, None, &link)?;
        sum.files += program.names.len();
        sum.size += program.size.unwrap_or(0);
        return Ok(());
    }
    let mut buffer = vec![0; 128 * 1024];
    let position = Position::default();
    read::walk(
        archive,
        format,
        None,
        true,
        &position,
        &mut |entry, content| {
            if entry.kind == Kind::Folder {
                sum.folders += 1;
            } else {
                sum.files += 1;
            }
            sum.encrypted |= entry.encrypted;
            sum.size = sum.size.saturating_add(entry.size.unwrap_or(0));
            loop {
                if stopped() {
                    return Err(Stop::Cancelled);
                }
                // Zip and 7z know their sizes.
                if matches!(format, Format::Zip | Format::SevenZip) {
                    return Ok(());
                }
                let count = content
                    .read(&mut buffer)
                    .map_err(|error| Stop::io("read the archive", &error))?;
                if count == 0 {
                    return Ok(());
                }
                if entry.size.is_none() {
                    sum.size += count as u64;
                }
            }
        },
    )
}

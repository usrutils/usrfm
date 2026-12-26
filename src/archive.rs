// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Unpacks and packs archives. Every job has its own thread.
//!
//! An archive can come from anywhere, so nothing in it is trusted: names cannot leave the
//! target, links are made last and only if they stay inside, and nothing is replaced without
//! asking. Everything is written to a hidden folder beside the target first.

mod create;
mod extract;
mod names;
mod place;
mod program;
mod read;

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use smol::channel::{Receiver, Sender, unbounded};

pub use create::{Compress, Dictionary, Level, NewFormat, Solid};
pub use extract::{Extract, Summary, summary};
pub use names::{file_name, numbered, shown, stem};

const PROGRESS_TIME: Duration = Duration::from_millis(80);

/// A password. It never shows up in debug texts.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// None for an empty password.
    pub fn new(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self(text.into()))
    }

    fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Progress(Progress),
    /// Waits for `Job::answer`.
    Ask(Question),
    Done(Report),
    Failed(String),
    /// Nothing is left of the job.
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Progress {
    /// From 0 to 1.
    pub part: f32,
    /// Unpacked or read so far.
    pub bytes: u64,
    /// The file it works on.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    Password {
        archive: String,
        /// The last one did not work.
        wrong: bool,
    },
    Conflict {
        name: String,
        folder: String,
        old: Facts,
        new: Facts,
        /// A folder is never replaced by a file, or the other way round.
        can_replace: bool,
    },
    /// The content is absurdly large for the size of the archive.
    Huge {
        archive: String,
        packed: u64,
        /// The whole size, or what came out so far when it is not known.
        size: u64,
        is_total: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub size: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Password(Secret),
    Conflict {
        choice: Choice,
        /// Also for all conflicts that follow.
        all: bool,
    },
    GoOn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    KeepBoth,
    Replace,
    Skip,
}

/// What a job has done.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    /// The new files and folders at the top.
    pub made: Vec<PathBuf>,
    pub files: usize,
    pub bytes: u64,
    /// What was left out or changed, and why.
    pub notes: Vec<String>,
}

/// A running job. Dropping it cancels it.
pub struct Job {
    /// Closes when the thread has cleaned up.
    pub events: Receiver<Event>,
    answers: Sender<Answer>,
    cancel: Arc<AtomicBool>,
}

impl Job {
    pub fn answer(&self, answer: Answer) {
        self.answers.try_send(answer).ok();
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.answers.close();
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Why a job ends early.
#[derive(Debug)]
enum Stop {
    Cancelled,
    /// A password is missing (false) or wrong (true).
    Password(bool),
    Failed(String),
}

impl Stop {
    fn failed<T>(text: impl Into<String>) -> Result<T, Self> {
        Err(Self::Failed(text.into()))
    }

    /// For problems of the disk. `what` is like "write a.txt".
    fn io(what: impl fmt::Display, error: &io::Error) -> Self {
        Self::Failed(match error.kind() {
            io::ErrorKind::StorageFull => "The disk is full.".into(),
            io::ErrorKind::PermissionDenied => format!("No permission to {what}."),
            _ => format!("Cannot {what}: {error}"),
        })
    }
}

/// The side of the thread.
struct Link {
    events: Sender<Event>,
    answers: Receiver<Answer>,
    cancel: Arc<AtomicBool>,
    last: Option<Instant>,
}

impl Link {
    fn check(&self) -> Result<(), Stop> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(Stop::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Reports a few times per second.
    fn progress(&mut self, part: f64, bytes: u64, name: &str) {
        if self.last.is_none_or(|last| last.elapsed() >= PROGRESS_TIME) {
            self.last = Some(Instant::now());
            let event = Event::Progress(Progress {
                part: part.clamp(0., 1.) as f32,
                bytes,
                name: shown(name),
            });
            self.events.try_send(event).ok();
        }
    }

    fn ask(&self, question: Question) -> Result<Answer, Stop> {
        self.events.try_send(Event::Ask(question)).ok();
        self.answers.recv_blocking().map_err(|_| Stop::Cancelled)
    }
}

fn channels() -> (Job, Link) {
    let (events, events_out) = unbounded();
    let (answers, answers_out) = unbounded();
    let cancel = Arc::<AtomicBool>::default();
    let job = Job {
        events: events_out,
        answers,
        cancel: cancel.clone(),
    };
    let link = Link {
        events,
        answers: answers_out,
        cancel,
        last: None,
    };
    (job, link)
}

fn start(run: impl FnOnce(&mut Link) -> Result<Report, Stop> + Send + 'static) -> Job {
    let (job, mut link) = channels();
    let events = link.events.clone();
    let started = thread::Builder::new()
        .name("archive".into())
        .spawn(move || {
            let end = match run(&mut link) {
                Ok(report) => Event::Done(report),
                Err(Stop::Cancelled) => Event::Cancelled,
                Err(Stop::Password(_)) => Event::Failed("The password is wrong.".into()),
                Err(Stop::Failed(text)) => Event::Failed(text),
            };
            link.events.try_send(end).ok();
        });
    if let Err(error) = started {
        let text = format!("Cannot start: {error}");
        events.try_send(Event::Failed(text)).ok();
    }
    job
}

pub fn extract(request: Extract) -> Job {
    start(move |link| extract::run(&request, link))
}

pub fn compress(request: Compress) -> Job {
    start(move |link| create::run(&request, link))
}

/// A job that a test answers itself.
#[cfg(test)]
pub fn fake() -> (Job, Sender<Event>, Receiver<Answer>) {
    let (job, link) = channels();
    (job, link.events, link.answers)
}

// Formats

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    SevenZip,
    /// Read with an installed program.
    Rar,
    Tar(Packing),
    /// One file without a name.
    Single(Packing),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Packing {
    None,
    Gzip,
    Xz,
    Zstd,
    Bzip2,
}

/// Looks into the file. The name only helps when the content says nothing.
fn detect(path: &Path) -> Result<Format, Stop> {
    let name = file_name(path);
    let failed = |error: io::Error| Stop::io(format!("read {}", shown(&name)), &error);
    let mut file = File::open(path).map_err(failed)?;
    if file.metadata().map_err(failed)?.is_dir() {
        return Stop::failed(format!("{} is a folder.", shown(&name)));
    }
    let start = read_start(&mut file).map_err(failed)?;
    let packing = match start.as_slice() {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] | [b'P', b'K', 7, 8, ..] => {
            return Ok(Format::Zip);
        }
        [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..] => return Ok(Format::SevenZip),
        [b'R', b'a', b'r', b'!', 0x1a, 7, ..] => return Ok(Format::Rar),
        [0x1f, 0x8b, ..] => Packing::Gzip,
        [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => Packing::Xz,
        [0x28, 0xb5, 0x2f, 0xfd, ..] => Packing::Zstd,
        [b'B', b'Z', b'h', b'1'..=b'9', ..] => Packing::Bzip2,
        _ if is_tar(&start, &name) => return Ok(Format::Tar(Packing::None)),
        // Programs that unpack themselves have the archive at their end.
        _ if name.to_ascii_lowercase().ends_with(".zip") => return Ok(Format::Zip),
        _ => {
            return Stop::failed(format!(
                "{} is damaged, or not an archive that usrfm knows.",
                shown(&name)
            ));
        }
    };
    file.rewind().map_err(failed)?;
    // Damaged content is reported when it is read as a whole.
    let start = read::decoder(file, packing)
        .and_then(|mut content| read_start(&mut content))
        .unwrap_or_default();
    Ok(if is_tar(&start, &name) {
        Format::Tar(packing)
    } else {
        Format::Single(packing)
    })
}

fn read_start(reader: &mut dyn Read) -> io::Result<Vec<u8>> {
    let mut start = Vec::new();
    reader.take(512).read_to_end(&mut start)?;
    Ok(start)
}

/// Every tar header has a sum of its bytes. An empty tar file has only zeros, like many
/// other files, so there the name decides.
fn is_tar(start: &[u8], name: &str) -> bool {
    let Ok(block) = <&[u8; 512]>::try_from(start) else {
        return false;
    };
    if block.iter().all(|byte| *byte == 0) {
        return names::is_tar_name(name);
    }
    let text = block[148..156].iter().map(|byte| *byte as char);
    let digits: String = text.filter(char::is_ascii_digit).collect();
    let sum = |from: usize, to: usize| block[from..to].iter().map(|b| u32::from(*b)).sum::<u32>();
    u32::from_str_radix(&digits, 8) == Ok(sum(0, 148) + 8 * 32 + sum(156, 512))
}

#[cfg(test)]
#[path = "archive/tests.rs"]
mod tests;

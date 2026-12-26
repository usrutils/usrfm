// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Local copies of files that were opened from a server. Each one has a folder of its own in
//! the cache, so an older copy with unsent changes is never replaced.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use super::{Error, Item, Result, local_name_problem, pool};

/// Older copies are deleted at the start.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Says where the copies go. Called once at the start.
pub fn use_folder(path: PathBuf) {
    FOLDER.set(path).ok();
}

pub fn folder() -> &'static Path {
    let fallback = || std::env::temp_dir().join(format!("usrfm-servers-{}", std::process::id()));
    FOLDER.get_or_init(fallback)
}

/// A file from a server that is open in some program.
#[derive(Debug, Clone)]
pub struct Opened {
    pub address: PathBuf,
    /// The local copy.
    pub path: PathBuf,
    /// The file on the server when it was read.
    pub server: Item,
    stamp: Stamp,
}

type Stamp = Option<(u64, SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Looks at the file on the server and makes room for its copy. The copy itself is made like
/// every other one.
pub fn prepare(address: &Path) -> Result<(Item, PathBuf)> {
    let item = pool::with(address, |source, path| source.look(path))?;
    let item = item.ok_or(Error::NotFound)?;
    if let Some(problem) = local_name_problem(&item.name) {
        return Err(Error::other(problem));
    }
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_micros());
    let dir = folder().join(format!("{now:x}-{}-{count}", std::process::id()));
    private_folder(&dir).map_err(|error| Error::Other(crate::file_ops::reason(&error)))?;
    let path = dir.join(&item.name);
    Ok((item, path))
}

impl Opened {
    /// The copy is complete.
    pub fn new(address: PathBuf, path: PathBuf, server: Item) -> Self {
        let stamp = stamp(&path);
        Self {
            address,
            path,
            server,
            stamp,
        }
    }

    /// Whether a program has saved something else. False while the file is away, because many
    /// programs replace it.
    pub fn is_changed(&self) -> bool {
        let now = stamp(&self.path);
        now.is_some() && now != self.stamp
    }

    /// The changes so far are dealt with.
    pub fn settle(&mut self) {
        self.stamp = stamp(&self.path);
    }
}

/// Makes a folder that only the user can look into.
pub fn private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Deletes copies nobody has touched for a long time.
pub fn clean_up() {
    let Ok(dirs) = fs::read_dir(folder()) else {
        return;
    };
    for dir in dirs.flatten() {
        let files = fs::read_dir(dir.path()).into_iter().flatten().flatten();
        let mut times = files.filter_map(|file| file.metadata().ok()?.modified().ok());
        let is_new = |time: SystemTime| time.elapsed().is_ok_and(|age| age < KEEP);
        // A file keeps the time it has on the server, so the folder counts too.
        let made = dir.metadata().ok().and_then(|meta| meta.modified().ok());
        if dir.file_type().is_ok_and(|kind| kind.is_dir())
            && !times.any(is_new)
            && made.is_some_and(|made| !is_new(made))
        {
            fs::remove_dir_all(dir.path()).ok();
        }
    }
}

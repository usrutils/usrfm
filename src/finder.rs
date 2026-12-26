// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Finds files by name in a folder and everything below it.
//!
//! Several threads read the folders once and keep the names in memory. Every change of the
//! search text only looks through these names, so it needs no index on the disk.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread;

use crate::listing::{self, Entry};

const THREADS: usize = 4;
/// Names kept in memory, about 200 MB at most.
const MOST: usize = 1_500_000;
/// Results that are listed. Nobody reads more, and each one costs a look at the disk.
pub const SHOWN: usize = 1000;

struct Item {
    path: PathBuf,
    /// The file name in lower case.
    name: Box<str>,
    /// It or a folder around it is hidden.
    is_hidden: bool,
    is_link: bool,
}

/// All names below a folder. Dropping it stops the reading.
pub struct Finder {
    root: PathBuf,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    items: RwLock<Vec<Item>>,
    /// Folders to read, and how many threads are reading one now.
    queue: Mutex<(Vec<(PathBuf, bool)>, usize)>,
    more: Condvar,
    stop: AtomicBool,
    done: AtomicBool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub entries: Vec<Entry>,
    pub total: usize,
}

impl Finder {
    pub fn new(root: &Path) -> Self {
        let shared = Arc::new(Shared::default());
        shared.queue.lock().unwrap().0.push((root.into(), false));
        for _ in 0..THREADS {
            let shared = shared.clone();
            thread::spawn(move || shared.work());
        }
        Self {
            root: root.into(),
            shared,
        }
    }

    pub fn is_done(&self) -> bool {
        self.shared.done.load(Ordering::Acquire)
    }

    /// The best matches. Their names are paths from the folder that is searched.
    pub fn find(&self, query: &Query, hidden: bool) -> Found {
        let items = self.shared.items.read().unwrap();
        let mut found: Vec<_> = items
            .iter()
            .filter(|item| hidden || !item.is_hidden)
            .filter_map(|item| Some((query.rank(&item.name)?, item)))
            .collect();
        let total = found.len();
        let order = |(rank, item): &(usize, &Item)| (*rank, item.path.as_os_str().len());
        if total > SHOWN {
            found.select_nth_unstable_by_key(SHOWN, order);
            found.truncate(SHOWN);
        }
        found.sort_unstable_by(|a, b| {
            order(a)
                .cmp(&order(b))
                .then_with(|| a.1.path.cmp(&b.1.path))
        });
        let found: Vec<_> = found
            .into_iter()
            .map(|(_, item)| (item.path.clone(), item.is_hidden, item.is_link))
            .collect();
        // The disk is slow, and the readers want to write.
        drop(items);
        let entry = |(path, is_hidden, is_link): (PathBuf, bool, bool)| {
            let name = path.strip_prefix(&self.root).unwrap_or(&path);
            let name = OsString::from(name);
            listing::entry(path, name, is_hidden, is_link)
        };
        Found {
            entries: found.into_iter().map(entry).collect(),
            total,
        }
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.more.notify_all();
    }
}

impl Shared {
    fn work(&self) {
        while let Some((dir, is_hidden)) = self.next() {
            let (items, dirs) = read(&dir, is_hidden);
            let is_full = {
                let mut all = self.items.write().unwrap();
                all.extend(items);
                all.len() >= MOST
            };
            let mut queue = self.queue.lock().unwrap();
            if is_full {
                queue.0.clear();
            } else {
                queue.0.extend(dirs);
            }
            queue.1 -= 1;
            if queue.0.is_empty() && queue.1 == 0 {
                self.done.store(true, Ordering::Release);
            }
            self.more.notify_all();
        }
    }

    /// Waits for the next folder. None: everything is read, or nobody waits for it any more.
    fn next(&self) -> Option<(PathBuf, bool)> {
        let mut queue = self.queue.lock().unwrap();
        loop {
            if self.stop.load(Ordering::Relaxed) || self.done.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(dir) = queue.0.pop() {
                queue.1 += 1;
                return Some(dir);
            }
            queue = self.more.wait(queue).unwrap();
        }
    }
}

/// Folders that are closed to us are skipped, and links are listed but not followed.
fn read(dir: &Path, is_hidden: bool) -> (Vec<Item>, Vec<(PathBuf, bool)>) {
    let mut items = Vec::new();
    let mut dirs = Vec::new();
    // These are made up by the system and never end.
    let is_made_up = ["/proc", "/sys", "/dev"]
        .iter()
        .any(|path| dir == Path::new(path));
    if is_made_up {
        return (items, dirs);
    }
    for item in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = item.file_type() else { continue };
        let is_hidden = is_hidden || listing::is_hidden(&item);
        let path = item.path();
        if kind.is_dir() {
            dirs.push((path.clone(), is_hidden));
        }
        items.push(Item {
            name: item.file_name().to_string_lossy().to_lowercase().into(),
            path,
            is_hidden,
            is_link: kind.is_symlink(),
        });
    }
    (items, dirs)
}

/// Words that all have to be in the name, in any order and case.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query(Vec<String>);

impl Query {
    pub fn new(text: &str) -> Self {
        Self(text.split_whitespace().map(str::to_lowercase).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How well a name in lower case fits. Less is better, None does not fit.
    pub fn rank(&self, name: &str) -> Option<usize> {
        if !self.0.iter().all(|word| name.contains(word.as_str())) {
            return None;
        }
        let first = self.0.first()?;
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        Some(if name == first || stem == first {
            0
        } else if name.starts_with(first.as_str()) {
            1
        } else {
            2
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn names(finder: &Finder, text: &str, hidden: bool) -> Vec<String> {
        while !finder.is_done() {
            thread::sleep(Duration::from_millis(1));
        }
        let found = finder.find(&Query::new(text), hidden).entries;
        found
            .into_iter()
            .map(|entry| entry.name.to_string_lossy().replace('\\', "/"))
            .collect()
    }

    #[test]
    fn finds_names_below_a_folder() {
        let root = std::env::temp_dir().join(format!("usrfm-finder-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(root.join("a/b/Nemo")).unwrap();
        fs::create_dir_all(root.join(".secret")).unwrap();
        for file in ["a/my nemo.txt", "a/b/nemo-2.txt", ".secret/nemo", "other"] {
            fs::write(root.join(file), "").unwrap();
        }
        let finder = Finder::new(&root);
        assert_eq!(
            names(&finder, "nemo", false),
            ["a/b/Nemo", "a/b/nemo-2.txt", "a/my nemo.txt"]
        );
        assert_eq!(names(&finder, "TXT my", false), ["a/my nemo.txt"]);
        assert_eq!(names(&finder, "nemo", true).len(), 4);
        // A link to the folder above does not go around in circles.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, root.join("a/loop")).unwrap();
            let finder = Finder::new(&root);
            assert_eq!(names(&finder, "loop", false), ["a/loop"]);
            assert_eq!(names(&finder, "other", false), ["other"]);
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// Run with `cargo test --release speed -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures the home folder"]
    fn speed() {
        let start = std::time::Instant::now();
        let finder = Finder::new(&std::env::home_dir().unwrap());
        while !finder.is_done() {
            thread::sleep(Duration::from_millis(1));
        }
        let read = start.elapsed();
        let count = finder.shared.items.read().unwrap().len();
        let start = std::time::Instant::now();
        let found = finder.find(&Query::new("read"), true).total;
        println!(
            "{count} names in {read:?}, {found} found in {:?}",
            start.elapsed()
        );
    }
}

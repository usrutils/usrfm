// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Counts what is in folders while the window already shows the numbers.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use super::facts::on_disk;
use crate::folder_size::Seen;

#[derive(Default)]
pub struct Count {
    files: AtomicU64,
    folders: AtomicU64,
    size: AtomicU64,
    on_disk: AtomicU64,
    /// Folders that could not be read.
    locked: AtomicU64,
    is_done: AtomicBool,
    stop: AtomicBool,
}

/// The numbers at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counted {
    pub files: u64,
    pub folders: u64,
    pub size: u64,
    pub on_disk: u64,
    pub locked: u64,
    /// False while it is counting, and when it was stopped.
    pub is_done: bool,
}

impl Count {
    pub fn now(&self) -> Counted {
        Counted {
            is_done: self.is_done.load(Relaxed),
            files: self.files.load(Relaxed),
            folders: self.folders.load(Relaxed),
            size: self.size.load(Relaxed),
            on_disk: self.on_disk.load(Relaxed),
            locked: self.locked.load(Relaxed),
        }
    }

    pub fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }

    /// Adds up everything below `roots`, and the roots that are files. Links count as files
    /// and are not followed. Like `folder_size`, it stays on the file system of each root and
    /// counts a file with several names once.
    pub fn run(&self, roots: &[PathBuf]) {
        for root in roots {
            let Ok(data) = fs::symlink_metadata(root) else {
                continue;
            };
            if !data.is_dir() {
                self.add_file(&data);
                continue;
            }
            self.on_disk.fetch_add(on_disk(&data).unwrap_or(0), Relaxed);
            // What was selected counts as well, but not when it is the only thing.
            if roots.len() > 1 {
                self.folders.fetch_add(1, Relaxed);
            }
            let mut seen = Seen::default();
            seen.start(&data);
            let mut open = vec![root.clone()];
            while let Some(dir) = open.pop() {
                if self.stop.load(Relaxed) {
                    return;
                }
                let Ok(items) = fs::read_dir(dir) else {
                    self.locked.fetch_add(1, Relaxed);
                    continue;
                };
                for item in items.flatten() {
                    if self.stop.load(Relaxed) {
                        return;
                    }
                    // Describes a link itself, not its target.
                    let Ok(data) = item.metadata() else { continue };
                    if !seen.is_new(&data) {
                        continue;
                    }
                    if data.is_dir() {
                        self.folders.fetch_add(1, Relaxed);
                        self.on_disk.fetch_add(on_disk(&data).unwrap_or(0), Relaxed);
                        open.push(item.path());
                    } else {
                        self.add_file(&data);
                    }
                }
            }
        }
        self.is_done.store(true, Relaxed);
    }

    fn add_file(&self, data: &fs::Metadata) {
        self.files.fetch_add(1, Relaxed);
        if data.is_file() {
            self.size.fetch_add(data.len(), Relaxed);
        }
        self.on_disk.fetch_add(on_disk(data).unwrap_or(0), Relaxed);
    }
}

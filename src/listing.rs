// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Reading folders. This module knows nothing about the UI.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub path: PathBuf,
    /// True for folders and for links that point to a folder.
    pub is_dir: bool,
    pub is_hidden: bool,
    /// None for folders and for files that cannot be read.
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    /// None where the file system does not know it.
    pub created: Option<SystemTime>,
    pub opened: Option<SystemTime>,
    /// Permission bits and user number, on Unix.
    pub mode: Option<u32>,
    pub owner: Option<u32>,
    /// Where a link points to.
    pub target: Option<PathBuf>,
}

/// Number of entries that are not hidden.
pub fn count(dir: &Path) -> Option<usize> {
    let items = fs::read_dir(dir).ok()?;
    Some(items.flatten().filter(|item| !is_hidden(item)).count())
}

/// Reads a folder, folders first, then by name without regard to case.
pub fn read(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        let link = item.file_type().is_ok_and(|kind| kind.is_symlink());
        entries.push(entry(item.path(), item.file_name(), is_hidden(&item), link));
    }
    entries.sort_by(compare);
    Ok(entries)
}

/// Reads what is shown about one file.
pub fn entry(path: PathBuf, name: OsString, is_hidden: bool, is_link: bool) -> Entry {
    // Follows links. A broken link is still listed, with what the link itself says.
    let meta = fs::metadata(&path)
        .or_else(|_| fs::symlink_metadata(&path))
        .ok();
    let is_dir = meta.as_ref().is_some_and(fs::Metadata::is_dir);
    Entry {
        name,
        is_dir,
        is_hidden,
        size: meta.as_ref().filter(|_| !is_dir).map(fs::Metadata::len),
        modified: meta.as_ref().and_then(|meta| meta.modified().ok()),
        created: meta.as_ref().and_then(|meta| meta.created().ok()),
        opened: meta.as_ref().and_then(|meta| meta.accessed().ok()),
        mode: meta.as_ref().and_then(mode),
        owner: meta.as_ref().and_then(owner),
        target: is_link.then(|| fs::read_link(&path).ok()).flatten(),
        path,
    }
}

#[cfg(unix)]
fn mode(meta: &fs::Metadata) -> Option<u32> {
    Some(std::os::unix::fs::MetadataExt::mode(meta))
}

#[cfg(unix)]
fn owner(meta: &fs::Metadata) -> Option<u32> {
    Some(std::os::unix::fs::MetadataExt::uid(meta))
}

#[cfg(not(unix))]
fn mode(_: &fs::Metadata) -> Option<u32> {
    None
}

#[cfg(not(unix))]
fn owner(_: &fs::Metadata) -> Option<u32> {
    None
}

pub fn is_hidden(item: &fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 2;
        if item
            .metadata()
            .is_ok_and(|meta| meta.file_attributes() & HIDDEN != 0)
        {
            return true;
        }
    }
    item.file_name().as_encoded_bytes().starts_with(b".")
}

/// Folders first, then by name.
pub fn compare(a: &Entry, b: &Entry) -> Ordering {
    let key = |e: &Entry| e.name.to_string_lossy().to_lowercase();
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| key(a).cmp(&key(b)))
        .then_with(|| a.name.cmp(&b.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry {
            name: name.into(),
            path: name.into(),
            is_dir,
            is_hidden: false,
            size: None,
            modified: None,
            created: None,
            opened: None,
            mode: None,
            owner: None,
            target: None,
        }
    }

    #[test]
    fn sorts_folders_first_and_ignores_case() {
        let mut entries = [
            entry("b.txt", false),
            entry("Zoo", true),
            entry("A.txt", false),
            entry("apps", true),
        ];
        entries.sort_by(compare);
        let names: Vec<_> = entries.iter().map(|e| e.name.to_str().unwrap()).collect();
        assert_eq!(names, ["apps", "Zoo", "A.txt", "b.txt"]);
    }

    #[test]
    fn reads_a_real_folder() {
        let dir = std::env::temp_dir().join(format!("usrfm-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join(".file"), "abc").unwrap();
        assert_eq!(count(&dir), Some(1));
        let entries = read(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir && entries[0].name == "sub");
        assert!(!entries[1].is_dir && entries[1].name == ".file");
        assert!(!entries[0].is_hidden && entries[1].is_hidden);
        assert_eq!((entries[0].size, entries[1].size), (None, Some(3)));
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(read(Path::new("/this/folder/does/not/exist")).is_err());
    }
}

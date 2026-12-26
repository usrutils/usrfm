// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Reading folders. This module knows nothing about the UI.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub path: PathBuf,
    /// True for folders and for links that point to a folder.
    pub is_dir: bool,
}

/// Reads a folder, folders first, then by name without regard to case.
pub fn read(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        entries.push(Entry {
            name: item.file_name(),
            is_dir: path.is_dir(),
            path,
        });
    }
    entries.sort_by(compare);
    Ok(entries)
}

fn compare(a: &Entry, b: &Entry) -> Ordering {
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
        fs::write(dir.join("file"), "").unwrap();
        let entries = read(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir && entries[0].name == "sub");
        assert!(!entries[1].is_dir && entries[1].name == "file");
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(read(Path::new("/this/folder/does/not/exist")).is_err());
    }
}

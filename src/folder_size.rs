// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How much a folder holds.

use std::fs::{self, Metadata};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The length of all files below `dir`. Slow for large folders, so call it in the background.
///
/// Does not follow links, not even if `dir` is one, and stays on the file system of `dir`.
/// Leaves out what it cannot read. `None` when `cancelled` was set.
pub fn folder_size(dir: &Path, cancelled: &AtomicBool) -> Option<u64> {
    let mut size = 0u64;
    let mut open = Vec::new();
    let mut seen = Seen::default();
    if let Ok(root) = fs::symlink_metadata(dir)
        && root.is_dir()
    {
        seen.start(&root);
        open.push(dir.to_path_buf());
    }
    while let Some(dir) = open.pop() {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(items) = fs::read_dir(dir) else {
            continue;
        };
        for item in items {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            // `DirEntry::metadata` describes a link itself, not its target.
            let Ok(item) = item else { continue };
            let Ok(data) = item.metadata() else { continue };
            if !seen.is_new(&data) {
                continue;
            }
            if data.is_dir() {
                open.push(item.path());
            } else if data.is_file() {
                size = size.saturating_add(data.len());
            }
        }
    }
    (!cancelled.load(Ordering::Relaxed)).then_some(size)
}

#[cfg(unix)]
#[derive(Default)]
pub struct Seen {
    device: u64,
    /// Files with more than one name.
    files: std::collections::HashSet<u64>,
}

#[cfg(unix)]
impl Seen {
    pub fn start(&mut self, root: &Metadata) {
        self.device = std::os::unix::fs::MetadataExt::dev(root);
    }

    /// False for other file systems and for another name of a counted file.
    pub fn is_new(&mut self, data: &Metadata) -> bool {
        use std::os::unix::fs::MetadataExt;
        data.dev() == self.device
            && (!data.is_file() || data.nlink() < 2 || self.files.insert(data.ino()))
    }
}

#[cfg(not(unix))]
#[derive(Default)]
pub struct Seen;

#[cfg(not(unix))]
impl Seen {
    pub fn start(&mut self, _: &Metadata) {}

    pub fn is_new(&mut self, _: &Metadata) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A folder with test files, removed at the end.
    struct Files(PathBuf);

    impl Files {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("usrfm-size-{name}-{}", std::process::id()));
            fs::create_dir_all(root.join("sub/deep")).unwrap();
            fs::write(root.join("a"), [0; 10]).unwrap();
            fs::write(root.join("sub/.b"), [0; 200]).unwrap();
            fs::write(root.join("sub/deep/c"), [0; 3000]).unwrap();
            Self(root)
        }

        fn size(&self, path: &str) -> Option<u64> {
            folder_size(&self.0.join(path), &AtomicBool::new(false))
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn adds_up_all_levels() {
        let files = Files::new("levels");
        assert_eq!(files.size(""), Some(3210));
        assert_eq!(files.size("sub/deep"), Some(3000));
        assert_eq!(files.size("missing"), Some(0));
    }

    #[test]
    fn stops_when_cancelled() {
        let files = Files::new("cancel");
        assert_eq!(folder_size(&files.0, &AtomicBool::new(true)), None);
    }

    #[cfg(unix)]
    #[test]
    fn counts_links_once_or_not_at_all() {
        let files = Files::new("links");
        let path = |name: &str| files.0.join(name);
        fs::hard_link(path("sub/.b"), path("same")).unwrap();
        std::os::unix::fs::symlink(path("a"), path("link")).unwrap();
        // Would never end when followed.
        std::os::unix::fs::symlink(&files.0, path("sub/loop")).unwrap();
        assert_eq!(files.size(""), Some(3210));
        assert_eq!(files.size("sub/loop"), Some(0));
    }

    #[cfg(unix)]
    #[test]
    fn skips_unreadable_folders() {
        use std::os::unix::fs::PermissionsExt;
        let files = Files::new("locked");
        let deep = files.0.join("sub/deep");
        fs::set_permissions(&deep, fs::Permissions::from_mode(0o000)).unwrap();
        // Root can read it anyway.
        let locked = fs::read_dir(&deep).is_err();
        let size = files.size("");
        fs::set_permissions(&deep, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(size, Some(if locked { 210 } else { 3210 }));
    }
}

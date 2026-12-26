// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Changes the rights of files on Unix.

use std::io;
use std::path::Path;

use super::checksum::Progress;

/// Read and write for everyone. Only these are changed below a folder.
const READ_WRITE: u32 = 0o666;

/// What happened below a folder.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub changed: u64,
    pub failed: u64,
    /// For the first one that failed.
    pub error: Option<String>,
}

/// An error in words for people.
pub fn reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "only the owner can change this".into(),
        io::ErrorKind::ReadOnlyFilesystem => "this disk can only be read".into(),
        io::ErrorKind::NotFound => "it does not exist any more".into(),
        _ => error.to_string(),
    }
}

/// The rights something below the folder gets: read and write as chosen. Who can run a file
/// or enter a folder stays, so programs still start and no folder is locked by accident.
#[cfg(unix)]
fn inside(old: u32, wanted: u32) -> u32 {
    (old & 0o7777 & !READ_WRITE) | (wanted & READ_WRITE)
}

#[cfg(unix)]
fn set(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

/// Changes one file or folder. Refuses links, because the change would hit the target.
#[cfg(unix)]
pub fn apply(path: &Path, mode: u32) -> io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_symlink() {
        return Err(io::Error::other("a link has no rights of its own"));
    }
    set(path, mode)
}

/// Changes everything below `dir`, but not `dir` itself. Skips links and other disks.
#[cfg(unix)]
pub fn apply_inside(dir: &Path, wanted: u32, progress: &Progress) -> Outcome {
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;

    enum Step {
        Enter(PathBuf, Option<u32>),
        /// After its content, because the new rights can forbid to read it.
        Leave(PathBuf, u32),
    }

    let mut outcome = Outcome::default();
    let Ok(device) = std::fs::symlink_metadata(dir).map(|data| data.dev()) else {
        return outcome;
    };
    let mut steps = vec![Step::Enter(dir.to_path_buf(), None)];
    let mut done = |result: io::Result<()>| match result {
        Ok(()) => {
            outcome.changed += 1;
            progress.done.fetch_add(1, Ordering::Relaxed);
        }
        Err(error) => {
            outcome.failed += 1;
            outcome.error.get_or_insert_with(|| reason(&error));
        }
    };
    while let Some(step) = steps.pop() {
        if progress.is_stopped() {
            break;
        }
        let (dir, mode) = match step {
            Step::Leave(dir, mode) => {
                done(set(&dir, mode));
                continue;
            }
            Step::Enter(dir, mode) => (dir, mode),
        };
        let mut items = std::fs::read_dir(&dir);
        if let (Err(_), Some(mode)) = (&items, mode) {
            // The new rights may allow what the old ones did not.
            let _ = set(&dir, mode);
            items = std::fs::read_dir(&dir);
        }
        if let Some(mode) = mode {
            steps.push(Step::Leave(dir, mode));
        }
        let items = match items {
            Ok(items) => items,
            Err(error) => {
                done(Err(error));
                continue;
            }
        };
        for item in items.flatten() {
            if progress.is_stopped() {
                break;
            }
            // Describes a link itself, not its target.
            let Ok(data) = item.metadata() else { continue };
            if data.is_symlink() || data.dev() != device {
                continue;
            }
            let mode = inside(data.mode(), wanted);
            if data.is_dir() {
                steps.push(Step::Enter(item.path(), Some(mode)));
            } else {
                done(set(&item.path(), mode));
            }
        }
    }
    outcome
}

#[cfg(not(unix))]
pub fn apply(_: &Path, _: u32) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(unix))]
pub fn apply_inside(_: &Path, _: u32, _: &Progress) -> Outcome {
    let _ = READ_WRITE;
    Outcome::default()
}

/// Whether the signed-in user may change it. None: only trying it can tell.
pub fn may_change(owner: u32) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let me = std::fs::metadata("/proc/self").ok()?.uid();
        Some(me == 0 || me == owner)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = owner;
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[test]
    fn keeps_who_can_run() {
        assert_eq!(inside(0o100_755, 0o640), 0o751);
        assert_eq!(inside(0o100_600, 0o777), 0o666);
        assert_eq!(inside(0o42_700, 0o755), 0o2744);
    }

    #[test]
    fn changes_everything_inside_but_no_links() {
        let root = std::env::temp_dir().join(format!("usrfm-chmod-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("dir/sub/locked")).unwrap();
        for (file, mode) in [
            ("outside", 0o644),
            ("dir/run", 0o755),
            ("dir/sub/locked/a", 0o600),
        ] {
            fs::write(root.join(file), "x").unwrap();
            set(&root.join(file), mode).unwrap();
        }
        symlink(root.join("outside"), root.join("dir/link")).unwrap();
        symlink(&root, root.join("dir/loop")).unwrap();
        set(&root.join("dir/sub/locked"), 0o300).unwrap();
        let mode = |file: &str| {
            let data = fs::symlink_metadata(root.join(file)).unwrap();
            data.permissions().mode() & 0o7777
        };
        let before = mode("dir");

        let outcome = apply_inside(&root.join("dir"), 0o640, &Progress::default());
        assert_eq!((outcome.changed, outcome.failed), (4, 0), "{outcome:?}");
        assert_eq!(
            mode("dir"),
            before,
            "the folder itself is changed by `apply`"
        );
        assert_eq!(mode("outside"), 0o644);
        assert_eq!(mode("dir/run"), 0o751);
        assert_eq!(mode("dir/sub"), 0o751);
        assert_eq!(mode("dir/sub/locked"), 0o740);
        assert_eq!(mode("dir/sub/locked/a"), 0o640);

        assert!(apply(&root.join("dir/link"), 0o777).is_err());
        assert_eq!(mode("outside"), 0o644);
        assert!(apply(&root.join("gone"), 0o777).is_err());

        let stopped = Progress::default();
        stopped.cancel();
        assert_eq!(
            apply_inside(&root.join("dir"), 0o777, &stopped),
            Outcome::default()
        );
        fs::remove_dir_all(&root).unwrap();
    }
}

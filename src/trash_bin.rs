// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The trash of the system. Tests get their own folder, so they never touch the real one.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[cfg(test)]
use test_bin as bin;

/// A file in the trash that can be put back.
#[derive(Debug, Clone)]
pub struct Kept {
    pub original: PathBuf,
    place: bin::Place,
}

/// Moves a file or folder to the trash. If that is not possible, nothing happens to it.
pub fn put(path: &Path) -> Result<(), String> {
    bin::put(path)
}

/// The files that `put` got since then, where the system can tell.
pub fn find(paths: &[PathBuf], since: SystemTime) -> Vec<Kept> {
    if paths.is_empty() {
        return Vec::new();
    }
    let found = bin::find(paths, since).into_iter();
    found
        .map(|(original, place)| Kept { original, place })
        .collect()
}

/// Puts a file back. Never replaces anything.
pub fn restore(kept: &Kept) -> Result<(), String> {
    bin::restore(&kept.place, &kept.original)
}

#[cfg(test)]
pub use test_bin::fail_with;

/// Finds trash items by the paths they had. `items` are pairs of a path and a time in seconds.
#[cfg(not(target_os = "macos"))]
fn newest<T: Clone>(
    path: &Path,
    since: SystemTime,
    items: &[T],
    facts: impl Fn(&T) -> (PathBuf, i64),
) -> Option<T> {
    // The trash knows the path without links in it.
    let real = path
        .parent()
        .and_then(|dir| dir.canonicalize().ok())
        .map(|dir| dir.join(path.file_name().unwrap_or_default()));
    let since = since
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64);
    items
        .iter()
        .filter(|item| {
            let (original, time) = facts(item);
            time >= since && (original == path || Some(&original) == real.as_ref())
        })
        .max_by_key(|item| facts(item).1)
        .cloned()
}

#[cfg_attr(test, allow(dead_code))]
#[cfg(not(target_os = "macos"))]
mod bin_of_system {
    use super::*;

    pub type Place = trash::TrashItem;

    pub fn put(path: &Path) -> Result<(), String> {
        trash::delete(path).map_err(|error| words(&error))
    }

    pub fn find(paths: &[PathBuf], since: SystemTime) -> Vec<(PathBuf, Place)> {
        let items = trash::os_limited::list().unwrap_or_default();
        let facts = |item: &Place| (item.original_path(), item.time_deleted);
        let find = |path: &PathBuf| Some((path.clone(), newest(path, since, &items, facts)?));
        paths.iter().filter_map(find).collect()
    }

    /// The trash is made of normal files here, so our own strict move puts them back.
    #[cfg(target_os = "linux")]
    pub fn restore(place: &Place, original: &Path) -> Result<(), String> {
        let info = Path::new(&place.id);
        let missing = || "it is not in the trash any more".to_string();
        let folder = info.parent().and_then(Path::parent).ok_or_else(missing)?;
        let name = info.file_stem().ok_or_else(missing)?;
        let file = folder.join("files").join(name);
        crate::file_ops::put_back(&file, original)?;
        std::fs::remove_file(info).ok();
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    pub fn restore(place: &Place, _: &Path) -> Result<(), String> {
        trash::os_limited::restore_all([place.clone()]).map_err(|error| words(&error))
    }

    fn words(error: &trash::Error) -> String {
        match error {
            #[cfg(target_os = "linux")]
            trash::Error::FileSystem { source, .. } => crate::file_ops::reason(source),
            trash::Error::CouldNotAccess { .. } => "it cannot be opened".into(),
            trash::Error::TargetedRoot => "a whole disk cannot go to the trash".into(),
            trash::Error::RestoreCollision { .. } => {
                "there is already something with this name".into()
            }
            trash::Error::Unknown { description } | trash::Error::Os { description, .. } => {
                description.clone()
            }
            error => error.to_string(),
        }
    }
}

/// macOS does not tell programs what is in the trash, so nothing can be put back from here.
#[cfg_attr(test, allow(dead_code))]
#[cfg(target_os = "macos")]
mod bin_of_system {
    use super::*;

    #[derive(Debug, Clone)]
    pub struct Place;

    pub fn put(path: &Path) -> Result<(), String> {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut context = trash::TrashContext::default();
        // The other way asks for permission to control the Finder.
        context.set_delete_method(DeleteMethod::NsFileManager);
        context.delete(path).map_err(|error| error.to_string())
    }

    pub fn find(_: &[PathBuf], _: SystemTime) -> Vec<(PathBuf, Place)> {
        Vec::new()
    }

    pub fn restore(_: &Place, _: &Path) -> Result<(), String> {
        Err("open the trash to put it back".into())
    }
}

#[cfg(not(test))]
use bin_of_system as bin;

#[cfg(test)]
mod test_bin {
    use std::fs;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    pub type Place = PathBuf;

    static ITEMS: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());
    static BROKEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// From now on this path cannot go to the trash.
    pub fn fail_with(path: &Path) {
        BROKEN.lock().unwrap().push(path.into());
    }

    pub fn put(path: &Path) -> Result<(), String> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        if BROKEN.lock().unwrap().iter().any(|p| p == path) {
            return Err("this disk has no trash".into());
        }
        // Next to the files, so each test removes its own.
        let dir = path.ancestors().find(|dir| {
            let name = dir.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("usrfm-")
        });
        let dir = dir.ok_or("not a test folder")?.join("trash");
        fs::create_dir_all(&dir).unwrap();
        let place = dir.join(COUNT.fetch_add(1, Ordering::Relaxed).to_string());
        fs::rename(path, &place).map_err(|error| error.to_string())?;
        ITEMS.lock().unwrap().push((path.into(), place));
        Ok(())
    }

    pub fn find(paths: &[PathBuf], _: SystemTime) -> Vec<(PathBuf, Place)> {
        let items = ITEMS.lock().unwrap();
        let find = |path: &PathBuf| items.iter().rev().find(|(known, _)| known == path).cloned();
        paths.iter().filter_map(find).collect()
    }

    pub fn restore(place: &Place, original: &Path) -> Result<(), String> {
        crate::file_ops::put_back(place, original)
    }
}

/// Uses the real code with a trash in a temporary folder. Only runs when it is asked for, with
/// `XDG_DATA_HOME` and `USRFM_TRASH_TEST` set to the same new folder below the temporary one.
#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore]
fn real_trash_takes_and_gives_back() {
    use std::fs;
    let root = PathBuf::from(std::env::var_os("USRFM_TRASH_TEST").expect("no test folder"));
    assert_eq!(std::env::var_os("XDG_DATA_HOME"), Some(root.clone().into()));
    assert!(root.starts_with(std::env::temp_dir()));
    let dir = root.join("files here/100% ü");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/a.txt"), "a").unwrap();
    let since = SystemTime::now();
    bin_of_system::put(&dir).unwrap();
    assert!(!dir.exists());
    let found = bin_of_system::find(std::slice::from_ref(&dir), since);
    let [(original, place)] = &found[..] else {
        panic!("not found in the trash: {found:?}");
    };
    assert_eq!(*original, dir);
    let info = PathBuf::from(&place.id);
    assert!(info.starts_with(&root) && info.is_file());

    fs::create_dir(&dir).unwrap();
    bin_of_system::restore(place, original).unwrap_err();
    assert!(info.is_file(), "still in the trash");
    fs::remove_dir(&dir).unwrap();
    bin_of_system::restore(place, original).unwrap();
    assert!(!info.exists());
    assert_eq!(fs::read(dir.join("sub/a.txt")).unwrap(), b"a");
}

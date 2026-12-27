// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Where usrfm keeps its files.
//!
//! |          | Linux                           | Windows                               |
//! |----------|---------------------------------|---------------------------------------|
//! | settings | `~/.config/usrutils/usrfm`      | `%APPDATA%\usrutils\usrfm`            |
//! | state    | `~/.local/state/usrutils/usrfm` | `%LOCALAPPDATA%\usrutils\usrfm`       |
//! | cache    | `~/.cache/usrutils/usrfm`       | `%LOCALAPPDATA%\usrutils\usrfm\cache` |
//!
//! On macOS the cache is in `~/Library/Caches/usrutils/usrfm`, the others are in
//! `~/Library/Application Support/usrutils/usrfm`.
//!
//! If there is a folder `usrfm-data` next to the program, everything is in there instead. That
//! makes usrfm portable. Only passwords of servers stay in the password store of the system.

use std::env;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::root;

/// Next to the program, or next to the app on macOS.
const PORTABLE: &str = "usrfm-data";

/// Read once, because an update can move the program while it runs.
static PORTABLE_DIR: LazyLock<Option<PathBuf>> =
    LazyLock::new(|| portable_dir(&env::current_exe().ok()?.canonicalize().ok()?));

fn portable_dir(program: &Path) -> Option<PathBuf> {
    let mut dir = program.parent()?;
    if dir.ends_with("Contents/MacOS") {
        dir = dir.ancestors().nth(3)?;
    }
    Some(dir.join(PORTABLE)).filter(|dir| dir.is_dir())
}

/// Whether usrfm keeps its files next to itself.
pub fn is_portable() -> bool {
    PORTABLE_DIR.is_some()
}

/// The real place of a file, without links. Windows writes it as `\\?\C:\a`, which neither
/// people nor lists of disks do.
pub fn real(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(plain)
}

#[cfg(not(windows))]
fn plain(path: PathBuf) -> PathBuf {
    path
}

#[cfg(windows)]
fn plain(path: PathBuf) -> PathBuf {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return path;
    };
    let Some(text) = path.to_str() else {
        return path;
    };
    // Longer paths only work the way they are.
    let is_short = text.len() < 260;
    match prefix.kind() {
        Prefix::VerbatimDisk(_) if is_short => text[4..].into(),
        Prefix::VerbatimUNC(..) if is_short => format!(r"\\{}", &text[8..]).into(),
        _ => path,
    }
}

/// Opens a file or folder to change its dates. Windows only opens folders when it is asked to.
pub fn open_for_dates(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.access_mode(FILE_WRITE_ATTRIBUTES);
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(path)
}

/// With `/` on every system, for names of things in the window.
pub fn slashed(path: &Path) -> String {
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
    parts.join("/")
}

pub struct Paths {
    /// Edited by hand or on the settings page.
    pub settings: PathBuf,
    /// Folder with the user's own entries for the right-click menu.
    pub context_menu: PathBuf,
    /// Recent folders. Kept apart from the settings, so sharing those does not share history.
    pub state: PathBuf,
    /// Folder with the thumbnails. It can be deleted at any time.
    pub cache: PathBuf,
}

impl Paths {
    pub fn of_user() -> Option<Self> {
        // Root must not leave files there that the user cannot change.
        if let Some(dir) = PORTABLE_DIR.as_ref().filter(|_| !root::is_root()) {
            return Some(Self::inside(dir));
        }
        let app = |dir: PathBuf| dir.join("usrutils").join("usrfm");
        let state = dirs::state_dir().or_else(dirs::data_local_dir)?;
        let mut cache = app(dirs::cache_dir()?);
        if cfg!(windows) {
            // The state is in the same folder there.
            cache.push("cache");
        }
        let config = app(dirs::config_dir()?);
        Some(Self {
            settings: config.join("settings.toml"),
            context_menu: config.join("context-menu"),
            state: app(state).join("state.db"),
            cache,
        })
    }

    fn inside(dir: &Path) -> Self {
        Self {
            settings: dir.join("settings.toml"),
            context_menu: dir.join("context-menu"),
            state: dir.join("state").join("state.db"),
            cache: dir.join("cache"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_folder_of_a_portable_copy() {
        let dir = env::temp_dir().join(format!("usrfm-portable-{}", std::process::id()));
        let app = dir.join("usrfm.app/Contents/MacOS");
        std::fs::create_dir_all(&app).unwrap();
        for program in [dir.join("usrfm"), app.join("usrfm")] {
            assert_eq!(portable_dir(&program), None);
        }
        let data = dir.join(PORTABLE);
        // A file with this name means nothing.
        std::fs::write(&data, "").unwrap();
        assert_eq!(portable_dir(&dir.join("usrfm")), None);
        std::fs::remove_file(&data).unwrap();
        std::fs::create_dir(&data).unwrap();
        for program in [dir.join("usrfm"), app.join("usrfm")] {
            assert_eq!(portable_dir(&program), Some(data.clone()));
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(Paths::inside(&data).state.starts_with(&data));
    }
}

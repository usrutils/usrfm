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

use std::path::PathBuf;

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
}

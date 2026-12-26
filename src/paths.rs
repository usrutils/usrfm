// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Where usrfm keeps its files.
//!
//! |          | Linux                           | Windows                         |
//! |----------|---------------------------------|---------------------------------|
//! | settings | `~/.config/usrutils/usrfm`      | `%APPDATA%\usrutils\usrfm`      |
//! | state    | `~/.local/state/usrutils/usrfm` | `%LOCALAPPDATA%\usrutils\usrfm` |
//!
//! On macOS both are in `~/Library/Application Support/usrutils/usrfm`.

use std::path::PathBuf;

pub struct Paths {
    /// Edited by hand or on the settings page.
    pub settings: PathBuf,
    /// Recent folders. Kept apart from the settings, so sharing those does not share history.
    pub state: PathBuf,
}

impl Paths {
    pub fn of_user() -> Option<Self> {
        let app = |dir: PathBuf| dir.join("usrutils").join("usrfm");
        let state = dirs::state_dir().or_else(dirs::data_local_dir)?;
        Some(Self {
            settings: app(dirs::config_dir()?).join("settings.toml"),
            state: app(state).join("state.db"),
        })
    }
}

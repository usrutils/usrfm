// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Parts of usrfm that can be switched off like plugins. Their code is always there.
//!
//! To add one: a name in `Part`, an entry in `PARTS`, `is_on` around its settings, and what has
//! to end when it is switched off in `Explorer::end_switched_off`.

use std::cell::RefCell;

use crate::custom_menu::BuiltIn;
use crate::icon::Icon;
use crate::plugins::{ColumnInfo, PluginColumn};
use crate::settings::Plugins;

/// Columns of parts are called `usrfm/…`, so no plugin can have this name.
pub const OWNER: &str = "usrfm";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Previews,
    Archives,
    Wormhole,
    GitStatus,
}

/// What belongs to a part, and is gone when it is off.
pub struct Info {
    pub part: Part,
    /// Name in the settings file.
    pub id: &'static str,
    pub name: &'static str,
    pub icon: Icon,
    pub text: &'static str,
    /// Without anything in the settings file.
    pub is_on: bool,
    /// Ids from `actions.rs`.
    commands: &'static [&'static str],
    /// Entries of the right-click menu.
    entries: &'static [BuiltIn],
    pub column: Option<ColumnInfo>,
}

pub const PARTS: &[Info] = &[
    Info {
        part: Part::Previews,
        id: "previews",
        name: "Previews",
        icon: Icon::Visible,
        text: "Shows what is in a file without opening it, large or beside the files.",
        is_on: true,
        commands: &["preview", "preview-pane"],
        entries: &[BuiltIn::Preview, BuiltIn::TogglePreviewPane],
        column: None,
    },
    Info {
        part: Part::Archives,
        id: "archives",
        name: "Archives",
        icon: Icon::Archive,
        text: "Extracts zip, 7z, rar and tar files, and packs files into new ones.",
        is_on: true,
        commands: &[],
        entries: &[
            BuiltIn::ExtractHere,
            BuiltIn::ExtractToFolder,
            BuiltIn::ExtractTo,
            BuiltIn::Compress,
        ],
        column: None,
    },
    Info {
        part: Part::Wormhole,
        id: "wormhole",
        name: "Wormhole",
        icon: Icon::Up,
        text: "Sends files to another device and receives them, with a code that you share.",
        is_on: true,
        commands: &["wormhole-send", "wormhole-receive"],
        entries: &[BuiltIn::Send, BuiltIn::Receive],
        column: None,
    },
    Info {
        part: Part::GitStatus,
        id: "git-status",
        name: "Git status",
        icon: Icon::Code,
        text: "Adds the column “Git”, which shows what changed since the last commit. Needs Git.",
        is_on: false,
        commands: &[],
        entries: &[],
        column: Some(ColumnInfo {
            column: PluginColumn::built_in("usrfm/git"),
            title: "Git",
            width: 104.,
            is_right: false,
            by_number: false,
            // A commit changes the state, but not the file.
            cache: false,
        }),
    },
];

thread_local! {
    // Like the theme: the interface runs on one thread and asks for this everywhere.
    static CHOSEN: RefCell<Plugins> = RefCell::default();
}

/// Uses what the settings say.
pub fn choose(settings: &Plugins) {
    CHOSEN.set(settings.clone());
}

/// In the list of plugins that are on, where a plugin in a folder can have the same name.
fn long_id(info: &Info) -> String {
    format!("{OWNER}/{}", info.id)
}

fn is_chosen(info: &Info, settings: &Plugins) -> bool {
    if info.is_on {
        !settings.off.iter().any(|id| id == info.id)
    } else {
        settings.on.contains(&long_id(info))
    }
}

pub fn switch(info: &Info, on: bool, settings: &mut Plugins) {
    let (list, id, listed) = if info.is_on {
        (&mut settings.off, info.id.to_string(), !on)
    } else {
        (&mut settings.on, long_id(info), on)
    };
    list.retain(|known| *known != id);
    if listed {
        list.push(id);
    }
}

fn active() -> impl Iterator<Item = &'static Info> {
    let settings = CHOSEN.with_borrow(Clone::clone);
    PARTS.iter().filter(move |info| is_chosen(info, &settings))
}

pub fn is_on(part: Part) -> bool {
    active().any(|info| info.part == part)
}

/// False when the command belongs to a part that is off.
pub fn has_command(id: &str) -> bool {
    let owner = PARTS.iter().find(|info| info.commands.contains(&id));
    owner.is_none_or(|info| is_on(info.part))
}

/// False when the entry belongs to a part that is off.
pub fn has_entry(entry: BuiltIn) -> bool {
    let owner = PARTS.iter().find(|info| info.entries.contains(&entry));
    owner.is_none_or(|info| is_on(info.part))
}

/// The columns of the parts that are on.
pub fn columns() -> impl Iterator<Item = ColumnInfo> {
    active().filter_map(|info| info.column)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::COMMANDS;

    #[test]
    fn the_settings_only_have_what_differs() {
        for info in PARTS {
            let mut settings = Plugins::default();
            assert_eq!(is_chosen(info, &settings), info.is_on);
            for on in [!info.is_on, !info.is_on, info.is_on] {
                switch(info, on, &mut settings);
                assert_eq!(is_chosen(info, &settings), on);
            }
            assert_eq!(settings, Plugins::default());
        }
        let mut settings = Plugins::default();
        switch(&PARTS[2], false, &mut settings);
        assert_eq!(settings.off, ["wormhole"]);
    }

    #[test]
    fn everything_in_the_list_exists() {
        for info in PARTS {
            for id in info.commands {
                assert!(COMMANDS.iter().any(|command| command.id == *id), "{id}");
            }
            if let Some(info) = info.column {
                assert_eq!(info.column.plugin(), OWNER);
            }
        }
    }
}

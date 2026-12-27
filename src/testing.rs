// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The tests are written for Linux. This says the same for the other systems.

use gpui::Modifiers;

const MAC: bool = cfg!(target_os = "macos");

/// Shortcuts of the usrfm preset. A Mac has cmd in place of ctrl, but not for tabs.
pub fn keys(keys: &str) -> String {
    let own = |key: &str| {
        if MAC && !key.ends_with("-tab") {
            key.replace("ctrl-", "cmd-")
        } else {
            key.into()
        }
    };
    keys.split(' ').map(own).collect::<Vec<_>>().join(" ")
}

/// Held while clicking, it adds to the selection.
pub fn adding() -> Modifiers {
    if MAC {
        Modifiers::command()
    } else {
        Modifiers::control()
    }
}

/// Held while dragging, it copies.
pub fn copying() -> Modifiers {
    if MAC {
        Modifiers::alt()
    } else {
        Modifiers::control()
    }
}

/// Windows needs a drive in front of whole paths, alone or in quotes in a file.
pub fn whole(text: &str) -> String {
    if !cfg!(windows) {
        return text.into();
    }
    let text = text.replace("\"/", "\"C:/");
    if text.starts_with('/') {
        format!("C:{text}")
    } else {
        text
    }
}

/// A path as on Linux.
pub fn slashes(path: impl AsRef<std::path::Path>) -> String {
    let path = path.as_ref().to_string_lossy();
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.into_owned()
    }
}

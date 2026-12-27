// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! A second window with all rights, for folders that are closed to the user.
//!
//! On Linux `pkexec` asks for the password and starts usrfm again. It passes on no variables, so
//! the ones that lead to the user's screen are given as arguments.

use std::ffi::OsString;
use std::path::Path;
use std::sync::{LazyLock, OnceLock};
use std::{env, io};

use gpui::{Div, FontWeight, div, prelude::*, px};

use crate::settings::{Appearance, Settings, ThemeChoice};
use crate::theme::Theme;

/// `usrfm --root-window WAYLAND_DISPLAY=… DISPLAY=… USRFM_LOOK=… FOLDER`
pub const OPTION: &str = "--root-window";

/// The look of the user's window as TOML. Root has settings of its own, usually none.
const LOOK: &str = "USRFM_LOOK";
static LOOK_OF_USER: OnceLock<String> = OnceLock::new();

/// Nothing else is taken over from the arguments.
const DISPLAY: [&str; 3] = ["WAYLAND_DISPLAY", "DISPLAY", "XAUTHORITY"];

pub fn is_root() -> bool {
    static IS_ROOT: LazyLock<bool> = LazyLock::new(|| {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0)
        }
        #[cfg(not(target_os = "linux"))]
        false
    });
    *IS_ROOT
}

pub fn is_possible() -> bool {
    static HAS_PKEXEC: LazyLock<bool> = LazyLock::new(|| {
        let paths = env::var_os("PATH").unwrap_or_default();
        cfg!(target_os = "linux") && env::split_paths(&paths).any(|dir| dir.join("pkexec").exists())
    });
    *HAS_PKEXEC && !is_root()
}

pub fn open(dir: &Path, look: &str) -> io::Result<()> {
    let program = env::current_exe()?;
    let args = arguments(dir, look, |name| env::var_os(name));
    // The folder itself may be closed to us, so start somewhere else.
    crate::launch::spawn(
        "pkexec",
        [program.into_os_string()].into_iter().chain(args),
        Path::new("/"),
    )
}

/// Only how it looks: programs, folders and an own icon pack stay behind.
pub fn look(settings: &Settings, dark: bool) -> String {
    let theme = if dark {
        ThemeChoice::Dark
    } else {
        ThemeChoice::Light
    };
    let mut look = Settings {
        appearance: Appearance {
            theme,
            ..settings.appearance.clone()
        },
        ..Settings::default()
    };
    if settings.icons.pack != "custom" {
        look.icons = settings.icons.clone();
        look.icons.custom = None;
    }
    toml_edit::ser::to_string(&look).unwrap_or_default()
}

/// For a root window without a settings file.
pub fn look_of_user() -> Option<&'static str> {
    LOOK_OF_USER.get().map(String::as_str)
}

fn arguments(dir: &Path, look: &str, variable: impl Fn(&str) -> Option<OsString>) -> Vec<OsString> {
    let mut args = vec![OPTION.into()];
    for name in DISPLAY {
        let Some(mut value) = variable(name).filter(|value| !value.is_empty()) else {
            continue;
        };
        // Usually only a file name in a folder that root does not know.
        if name == "WAYLAND_DISPLAY"
            && let Some(runtime) = variable("XDG_RUNTIME_DIR")
        {
            value = Path::new(&runtime).join(value).into();
        }
        let mut arg = OsString::from(name);
        arg.push("=");
        arg.push(value);
        args.push(arg);
    }
    args.push(format!("{LOOK}={look}").into());
    args.push(dir.into());
    args
}

/// Has to run before anything else, while there is only one thread.
pub fn take_display() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|first| first != OPTION) {
        return;
    }
    let args: Vec<_> = args.collect();
    // The last one is the folder.
    for arg in args.iter().take(args.len().saturating_sub(1)) {
        let Some((name, value)) = arg.to_str().and_then(|arg| arg.split_once('=')) else {
            continue;
        };
        if name == LOOK {
            LOOK_OF_USER.set(value.to_string()).ok();
        } else if DISPLAY.contains(&name) {
            // SAFETY: `main` calls this first, so no other thread reads the variables.
            unsafe { env::set_var(name, value) };
        }
    }
}

pub fn banner(theme: Theme) -> Div {
    div()
        .mx(px(8.))
        .mb(px(8.))
        .px(px(14.))
        .py(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .rounded(px(8.))
        .bg(theme.danger)
        .text_color(theme.panel)
        .child(div().font_weight(FontWeight::BOLD).child("Root window"))
        .child("You can change and break system files here. Programs you open also run as root.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn passes_on_the_screen() {
        let variable = |name: &str| match name {
            "WAYLAND_DISPLAY" => Some("wayland-0".into()),
            "XDG_RUNTIME_DIR" => Some("/run/user/1000".into()),
            "DISPLAY" => Some("".into()),
            _ => None,
        };
        assert_eq!(
            arguments(Path::new("/root"), "x = 1", variable),
            [
                OPTION,
                "WAYLAND_DISPLAY=/run/user/1000/wayland-0",
                "USRFM_LOOK=x = 1",
                "/root"
            ]
        );
    }

    #[test]
    fn looks_like_the_window_of_the_user() {
        let mut settings = Settings::default();
        settings.appearance.accent = Some("#8b61e3".into());
        settings.open.terminal = vec!["own-terminal".into()];
        let look = crate::settings::parse(&look(&settings, true)).unwrap();
        assert_eq!(look.appearance.theme, ThemeChoice::Dark);
        assert_eq!(look.appearance.accent.as_deref(), Some("#8b61e3"));
        assert_eq!(look.open, Settings::default().open);
    }
}

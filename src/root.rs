// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! A second window with all rights, for folders that are closed to the user.
//!
//! On Linux `pkexec` asks for the password and starts usrfm again. It passes on no variables, so
//! the ones that lead to the user's screen are given as arguments.

use std::ffi::OsString;
use std::path::Path;
use std::sync::LazyLock;
use std::{env, io};

use gpui::{Div, FontWeight, div, prelude::*, px};

use crate::theme::Theme;

/// `usrfm --root-window WAYLAND_DISPLAY=… DISPLAY=… FOLDER`
pub const OPTION: &str = "--root-window";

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

pub fn open(dir: &Path) -> io::Result<()> {
    let program = env::current_exe()?;
    let args = arguments(dir, |name| env::var_os(name));
    // The folder itself may be closed to us, so start somewhere else.
    crate::launch::spawn(
        "pkexec",
        [program.into_os_string()].into_iter().chain(args),
        Path::new("/"),
    )
}

fn arguments(dir: &Path, variable: impl Fn(&str) -> Option<OsString>) -> Vec<OsString> {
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
        if DISPLAY.contains(&name) {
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

    #[test]
    fn passes_on_the_screen() {
        let variable = |name: &str| match name {
            "WAYLAND_DISPLAY" => Some("wayland-0".into()),
            "XDG_RUNTIME_DIR" => Some("/run/user/1000".into()),
            "DISPLAY" => Some("".into()),
            _ => None,
        };
        assert_eq!(
            arguments(Path::new("/root"), variable),
            [OPTION, "WAYLAND_DISPLAY=/run/user/1000/wayland-0", "/root"]
        );
    }
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Facts for problem reports, and a file for every crash. Nothing is sent anywhere.

use std::backtrace::Backtrace;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, PoisonError, RwLock};
use std::{env, fs, io, panic, thread};

use gpui::{App, Window};
use jiff::{Timestamp, tz::TimeZone};
use sysinfo::System;

use crate::settings::Settings;

/// Older reports are deleted.
const KEPT: usize = 20;

/// What the crash report says about the computer. The window fills it in.
static DETAILS: RwLock<String> = RwLock::new(String::new());

/// Like 13.1-rwx, see docs/versions.md.
pub fn release() -> String {
    short(env!("CARGO_PKG_VERSION"))
}

/// Cargo needs three numbers: 13.1.0-rwx.
fn short(version: &str) -> String {
    let (number, letters) = version.split_once('-').unwrap_or((version, "rwx"));
    let number = number.strip_suffix(".0").unwrap_or(number);
    let number = number.strip_suffix(".0").unwrap_or(number);
    format!("{number}-{letters}")
}

/// With the exact build, like 13.1-rwx@a1b2c3d (2026-12-26).
pub fn version() -> String {
    let kind = if cfg!(debug_assertions) {
        ", debug build"
    } else {
        ""
    };
    let commit =
        option_env!("USRFM_COMMIT").map_or(String::new(), |commit| match commit.split_once(", ") {
            Some((hash, date)) => format!("@{hash} ({date})"),
            None => format!("@{commit}"),
        });
    format!("{}{commit}{kind}", release())
}

/// Name and value of everything that helps with a problem.
pub fn details(settings: &Settings, window: &Window, cx: &App) -> Vec<(&'static str, String)> {
    static SYSTEM: LazyLock<(String, Option<String>)> = LazyLock::new(|| {
        let system = System::long_os_version().unwrap_or_else(|_| env::consts::OS.into());
        (system, System::kernel_version().ok())
    });
    let (system, kernel) = &*SYSTEM;
    let variable = |name| env::var(name).ok().filter(|value| !value.is_empty());
    let mut details = vec![("usrfm", version()), ("System", system.clone())];
    if let Some(kernel) = kernel {
        details.push(("Kernel", format!("{kernel}, {}", env::consts::ARCH)));
    }
    let desktop = variable("XDG_CURRENT_DESKTOP");
    let screen = Some(cx.compositor_name()).filter(|name| !name.is_empty());
    let desktop: Vec<_> = desktop
        .into_iter()
        .chain(screen.map(str::to_string))
        .collect();
    if !desktop.is_empty() {
        details.push(("Desktop", desktop.join(", ")));
    }
    if let Some(gpu) = window.gpu_specs() {
        let software = if gpu.is_software_emulated {
            ", drawn by the CPU"
        } else {
            ""
        };
        let driver = [gpu.driver_name, gpu.driver_info];
        let driver = driver.into_iter().filter(|text| !text.is_empty());
        let driver = driver.collect::<Vec<_>>().join(" ");
        details.push(("Graphics", format!("{}{software}", gpu.device_name)));
        if !driver.is_empty() {
            details.push(("Driver", driver));
        }
    }
    let size = window.viewport_size();
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    let scale = window.scale_factor();
    details.push(("Window", format!("{width:.0} × {height:.0}, scale {scale}")));
    let theme = format!("{:?}", settings.appearance.theme).to_lowercase();
    details.push(("Theme", theme));
    details.push(("Icons", settings.icons.pack.clone()));
    details
}

pub fn as_text(details: &[(&'static str, String)]) -> String {
    let line = |(name, value): &(&str, String)| format!("{name}: {value}\n");
    details.iter().map(line).collect()
}

/// Keeps the facts for a crash, when nobody can be asked any more.
pub fn remember(details: &[(&'static str, String)]) {
    *DETAILS.write().unwrap_or_else(PoisonError::into_inner) = as_text(details);
}

/// The folder of the reports, beside the state database.
pub fn folder(state: &Path) -> PathBuf {
    state.with_file_name("crashes")
}

/// Every panic writes a report, and is still printed as usual.
pub fn catch_crashes(dir: PathBuf) {
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        usual(info);
        let thread = thread::current();
        let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
        let text = format!(
            "{info}\n\nThread: {}\nTime: {}\n{}\n{}",
            thread.name().unwrap_or("unnamed"),
            now.strftime("%Y-%m-%d %H:%M:%S %:z"),
            // Locked while it is written: then the crash is about this, so do not wait.
            DETAILS
                .try_read()
                .map(|text| text.clone())
                .unwrap_or_default(),
            Backtrace::force_capture(),
        );
        match write(&dir, &text) {
            Ok(path) => eprintln!("usrfm: wrote a crash report: {}", path.display()),
            Err(error) => eprintln!("usrfm: cannot write a crash report: {error}"),
        }
    }));
}

fn write(dir: &Path, text: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    // Names sort by time, and two crashes in one second get different ones.
    let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
    let time = now.strftime("%Y-%m-%d_%H-%M-%S");
    let path = dir.join(format!("{time}_{}.txt", uuid::Uuid::now_v7().simple()));
    fs::write(&path, text)?;
    let old = reports(dir);
    for path in old.iter().rev().skip(KEPT) {
        fs::remove_file(path).ok();
    }
    Ok(path)
}

/// Our own files only, oldest first.
pub fn reports(dir: &Path) -> Vec<PathBuf> {
    let is_report = |path: &PathBuf| {
        let name = path.file_name().map(|name| name.to_string_lossy());
        name.is_some_and(|name| {
            name.starts_with("20") && name.ends_with(".txt") && name.len() == 56
        })
    };
    let files = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.map(|file| file.path()).filter(is_report).collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_have_a_short_form() {
        let versions = ["1.0.0-rw", "13.1.0-rwx", "10.0.0-r", "13.10.0-rwx"];
        let expected = ["1-rw", "13.1-rwx", "10-r", "13.10-rwx"];
        assert_eq!(versions.map(short), expected);
        // The one in Cargo.toml has the right form.
        let release = release();
        let (number, letters) = release.split_once('-').unwrap();
        assert!(["r", "rw", "rwx"].contains(&letters));
        let parts: Vec<_> = number.split('.').collect();
        assert!(parts.len() <= 2 && parts.iter().all(|part| part.parse::<u32>().is_ok()));
    }

    #[test]
    fn keeps_the_newest_reports() {
        let dir = env::temp_dir().join(format!("usrfm-crashes-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        let first = write(&dir, "first").unwrap();
        for _ in 0..KEPT {
            write(&dir, "later").unwrap();
        }
        assert_eq!(reports(&dir).len(), KEPT);
        assert!(!first.exists() && dir.join("notes.txt").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}

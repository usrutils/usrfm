// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Starts usrfm in the background when the user logs in, so the first window opens at once too.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

const FILE: &str = "autostart/org.usrutils.usrfm.desktop";

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join(FILE))
}

/// Adds or removes the entry that desktops read at login.
pub fn set(on: bool) -> io::Result<()> {
    let file = file().ok_or_else(|| io::Error::other("there is no folder for settings"))?;
    if on {
        write(&file, &env::current_exe()?)
    } else {
        remove(&file)
    }
}

fn write(file: &Path, program: &Path) -> io::Result<()> {
    let program = program
        .to_str()
        .ok_or_else(|| io::Error::other("the path of usrfm is not plain text"))?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = format!(
        "# Made by usrfm: Settings > Start > Get ready at login
[Desktop Entry]
Type=Application
Name=usrfm
Comment=Waits in the background, so the first window opens at once
Icon=org.usrutils.usrfm
Exec=\"{}\" --background
NoDisplay=true
",
        quoted(program)
    );
    fs::write(file, text)
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Desktop entries read this twice: as a string, and then as an argument in quotes.
fn quoted(program: &str) -> String {
    let mut text = String::new();
    for char in program.chars() {
        match char {
            '\\' => text.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                text.push_str(r"\\");
                text.push(char);
            }
            '%' => text.push_str("%%"),
            _ => text.push(char),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_and_removes_the_entry() {
        let dir = env::temp_dir().join(format!("usrfm-autostart-{}", std::process::id()));
        let file = dir.join(FILE);
        write(&file, Path::new("/opt/my $files/usrfm")).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let line = "Exec=\"/opt/my \\\\$files/usrfm\" --background";
        assert!(text.lines().any(|found| found == line), "{text}");
        remove(&file).unwrap();
        assert!(!file.exists());
        // It can also be gone already.
        remove(&file).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}

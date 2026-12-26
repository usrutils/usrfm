// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Starts other programs that keep running on their own.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, Stdio};
use std::{io, thread};

/// Starts a program in `dir` without waiting for it.
pub fn spawn<A: AsRef<OsStr>>(
    program: impl AsRef<OsStr>,
    args: impl IntoIterator<Item = A>,
    dir: &Path,
) -> io::Result<()> {
    // Otherwise the error reads as if the program were missing.
    if !dir.is_dir() {
        let message = format!("the folder {} does not exist", dir.display());
        return Err(io::Error::new(io::ErrorKind::NotADirectory, message));
    }
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        // Ctrl+C in the terminal that runs usrfm must not reach the program.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    // Unix keeps an ended child until someone asks for its result.
    thread::Builder::new()
        .name("wait for program".into())
        .spawn(move || child.wait())?;
    Ok(())
}

/// Opens the user's terminal in `dir`.
pub fn terminal(dir: &Path) -> io::Result<()> {
    first_found(terminals(dir), |(program, args)| spawn(program, args, dir))
}

type Call = (OsString, Vec<OsString>);

/// Tries one after the other until one is installed.
fn first_found(calls: Vec<Call>, mut start: impl FnMut(&Call) -> io::Result<()>) -> io::Result<()> {
    for call in &calls {
        match start(call) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => return result,
        }
    }
    let message = "no terminal found. Set the variable TERMINAL to the one you use";
    Err(io::Error::new(io::ErrorKind::NotFound, message))
}

#[cfg(target_os = "macos")]
fn terminals(dir: &Path) -> Vec<Call> {
    vec![(
        "open".into(),
        vec!["-a".into(), "Terminal".into(), dir.into()],
    )]
}

#[cfg(windows)]
fn terminals(dir: &Path) -> Vec<Call> {
    vec![
        ("wt".into(), vec!["-d".into(), dir.into()]),
        // `start` gives the new cmd a window of its own. It opens in the current folder.
        (
            "cmd".into(),
            vec!["/c".into(), "start".into(), "cmd".into()],
        ),
    ]
}

#[cfg(all(unix, not(target_os = "macos")))]
fn terminals(dir: &Path) -> Vec<Call> {
    let chosen = std::env::var("TERMINAL").ok();
    let kde = dirs::config_dir()
        .and_then(|config| std::fs::read_to_string(config.join("kdeglobals")).ok())
        .and_then(|text| kde_terminal(&text));
    unix_terminals(chosen.as_deref(), kde.as_deref(), dir)
}

/// All known terminals, the preferred ones first.
#[cfg(all(unix, not(target_os = "macos")))]
fn unix_terminals(chosen: Option<&str>, kde: Option<&str>, dir: &Path) -> Vec<Call> {
    let known = [
        "konsole",
        "ghostty",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "gnome-terminal",
        "ptyxis",
        "xfce4-terminal",
        "xterm",
    ];
    chosen
        .into_iter()
        .chain(["xdg-terminal-exec"])
        .chain(kde)
        .chain(known)
        .filter_map(|line| unix_terminal(line, dir))
        .collect()
}

/// `line` is a program, maybe with arguments. The program starts in `dir`, but some hand
/// the new window to a running process, which only knows the folder from an argument.
#[cfg(all(unix, not(target_os = "macos")))]
fn unix_terminal(line: &str, dir: &Path) -> Option<Call> {
    let mut words = line.split_whitespace();
    let program = words.next()?;
    let mut args: Vec<OsString> = words.map(OsString::from).collect();
    let joined = |flag: &str| {
        let mut arg = OsString::from(flag);
        arg.push(dir);
        arg
    };
    match Path::new(program).file_name()?.to_str()? {
        "konsole" => args.extend(["--workdir".into(), dir.into()]),
        "kitty" => args.extend(["--directory".into(), dir.into()]),
        "ghostty" | "gnome-terminal" | "xfce4-terminal" => {
            args.push(joined("--working-directory="));
        }
        "ptyxis" => args.extend(["--new-window".into(), joined("--working-directory=")]),
        "wezterm" => {
            if args.is_empty() {
                args.push("start".into());
            }
            args.extend(["--cwd".into(), dir.into()]);
        }
        _ => {}
    }
    Some((program.into(), args))
}

/// The terminal chosen in the KDE settings.
#[cfg(all(unix, not(target_os = "macos")))]
fn kde_terminal(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .skip_while(|line| *line != "[General]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "TerminalApplication").then(|| value.trim().to_string())
        })
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(unix, not(target_os = "macos")))]
    fn calls(chosen: Option<&str>, kde: Option<&str>) -> Vec<String> {
        unix_terminals(chosen, kde, Path::new("/my files"))
            .into_iter()
            .map(|(program, args)| {
                let mut call = vec![program];
                call.extend(args);
                call.join(OsStr::new("|")).into_string().unwrap()
            })
            .collect()
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn prefers_the_chosen_terminal() {
        let calls = calls(Some("kitty --single-instance"), Some("ghostty"));
        assert_eq!(calls[0], "kitty|--single-instance|--directory|/my files");
        assert_eq!(calls[1], "xdg-terminal-exec");
        assert_eq!(calls[2], "ghostty|--working-directory=/my files");
        assert_eq!(calls[3], "konsole|--workdir|/my files");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn ignores_empty_choices_and_knows_paths() {
        assert_eq!(calls(Some(" "), None)[0], "xdg-terminal-exec");
        assert_eq!(
            calls(Some("/opt/bin/wezterm"), None)[0],
            "/opt/bin/wezterm|start|--cwd|/my files"
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn reads_the_kde_setting() {
        let text =
            "[Icons]\nTerminalApplication=no\n[General]\nX=1\nTerminalApplication=ghostty\n[A]\n";
        assert_eq!(kde_terminal(text).as_deref(), Some("ghostty"));
        assert_eq!(
            kde_terminal("[General]\n[A]\nTerminalApplication=no\n"),
            None
        );
        assert_eq!(kde_terminal("[General]\nTerminalApplication=\n"), None);
    }

    #[test]
    fn goes_on_only_when_a_terminal_is_missing() {
        let calls = || vec![("a".into(), vec![]), ("b".into(), vec![])];
        let missing = || Err(io::ErrorKind::NotFound.into());
        let mut tried = Vec::new();
        let result = first_found(calls(), |(program, _)| {
            tried.push(program.clone());
            if program == "a" { missing() } else { Ok(()) }
        });
        assert!(result.is_ok());
        assert_eq!(tried, ["a", "b"]);
        assert!(first_found(calls(), |_| missing()).is_err());
        let denied = first_found(calls(), |_| Err(io::ErrorKind::PermissionDenied.into()));
        assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn reports_what_is_missing() {
        let none: [&str; 0] = [];
        let dir = std::env::temp_dir();
        let error = spawn("usrfm-no-such-program", none, &dir).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let error = spawn("true", none, &dir.join("usrfm-no-such-folder")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
    }
}

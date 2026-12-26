// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What usrfm understands in a terminal.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::paths::Paths;
use crate::{report, root};

const HELP: &str = "\
A file manager.

Usage: usrfm [OPTION] [PATH]

  PATH              Open this folder, or the folder of this file with the file selected.
                    An address such as sftp://name@host/folder opens a server

Options:
      --settings    Open the settings
      --background  Wait without a window, so the first one opens at once (Linux)
      --paths       Show where usrfm keeps its files
  -h, --help        Show this help
  -V, --version     Show the version

Put -- before a path that starts with a dash.";

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// None: what the settings say.
    Open(Option<PathBuf>),
    Settings,
    /// Without a window, ready to open one.
    Background,
    Paths,
    Help,
    Version,
}

/// Reads the arguments after the name of the program.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter().peekable();
    if args.next_if(|arg| arg == root::OPTION).is_some() {
        // `take_display` has read the others.
        return Ok(Command::Open(args.last().map(PathBuf::from)));
    }
    let mut path = None;
    let mut command = None;
    let mut only_paths = false;
    for arg in args {
        let option = arg
            .to_str()
            .filter(|arg| !only_paths && arg.starts_with('-'));
        let new = match option {
            Some("--") => {
                only_paths = true;
                continue;
            }
            // Help and version win over everything else.
            Some("-h" | "--help") => return Ok(Command::Help),
            Some("-V" | "--version") => return Ok(Command::Version),
            Some("--settings") => Command::Settings,
            Some("--background") if cfg!(target_os = "linux") => Command::Background,
            Some("--paths") => Command::Paths,
            Some(other) => return Err(format!("unknown option {other}")),
            None if arg.is_empty() => return Err("the path is empty".into()),
            None if path.is_some() => return Err("only one path is possible".into()),
            None => {
                path = Some(PathBuf::from(arg));
                continue;
            }
        };
        if command.is_some() {
            return Err("only one option is possible".into());
        }
        command = Some(new);
    }
    match (command, path) {
        (Some(_), Some(_)) => Err("this option does not take a path".into()),
        (Some(command), None) => Ok(command),
        (None, path) => Ok(Command::Open(path)),
    }
}

/// The text to print, for commands that open no window.
pub fn answer(command: &Command) -> Option<String> {
    Some(match command {
        Command::Help => HELP.into(),
        Command::Version => format!("usrfm {}", report::version()),
        Command::Paths => match Paths::of_user() {
            Some(paths) => [
                ("Settings", paths.settings.clone()),
                ("Right-click menu", paths.context_menu.clone()),
                ("State", paths.state.clone()),
                ("Cache", paths.cache.clone()),
                ("Crash reports", report::folder(&paths.state)),
            ]
            .map(|(name, path)| format!("{name:<18}{}", path.display()))
            .join("\n"),
            None => "There is no home folder, so usrfm keeps nothing.".into(),
        },
        Command::Open(_) | Command::Settings | Command::Background => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn reads_arguments() {
        let open = |path: &str| Ok(Command::Open(Some(path.into())));
        assert_eq!(read(&[]), Ok(Command::Open(None)));
        assert_eq!(read(&["/tmp"]), open("/tmp"));
        assert_eq!(read(&["sftp://host/a"]), open("sftp://host/a"));
        assert_eq!(read(&["--", "--help"]), open("--help"));
        assert_eq!(read(&["--settings"]), Ok(Command::Settings));
        assert_eq!(read(&["--paths"]), Ok(Command::Paths));
        #[cfg(target_os = "linux")]
        assert_eq!(read(&["--background"]), Ok(Command::Background));
        assert_eq!(read(&["/tmp", "-h"]), Ok(Command::Help));
        assert_eq!(read(&["-V"]), Ok(Command::Version));
        assert_eq!(read(&[root::OPTION, "DISPLAY=:0", "/root"]), open("/root"));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        for args in [
            &["--nonsense"][..],
            &["-x", "/tmp"],
            &["/tmp", "/usr"],
            &["--settings", "/tmp"],
            &["--settings", "--paths"],
            &[""],
        ] {
            assert!(read(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn answers_without_a_window() {
        assert!(answer(&Command::Version).unwrap().starts_with("usrfm "));
        assert!(answer(&Command::Help).unwrap().contains("--settings"));
        assert_eq!(answer(&Command::Settings), None);
    }
}

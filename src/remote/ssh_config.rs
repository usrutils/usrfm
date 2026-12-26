// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Reads the simple part of `~/.ssh/config`: `HostName`, `User`, `Port` and `IdentityFile` of
//! hosts that are named in full. Patterns, `Match` and `Include` are left out.

use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    pub host: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub key_file: Option<PathBuf>,
}

/// What the user wrote about this host. Tests never read the file of the user.
pub fn look_up(name: &str) -> Host {
    if cfg!(test) {
        return Host::default();
    }
    let text = home().map(|home| std::fs::read_to_string(home.join(".ssh/config")));
    match text {
        Some(Ok(text)) => find(&text, name),
        _ => Host::default(),
    }
}

/// The first value counts, as in OpenSSH.
pub fn find(text: &str, name: &str) -> Host {
    let mut found = Host::default();
    let mut applies = false;
    for line in text.lines() {
        let line = line.trim();
        let Some((word, value)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else {
            continue;
        };
        let value = value.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
        let value = value.trim_matches('"');
        match word.to_ascii_lowercase().as_str() {
            "host" => {
                let mut names = value.split_whitespace();
                applies = names.any(|known| known.eq_ignore_ascii_case(name));
            }
            "match" => applies = false,
            _ if !applies => {}
            // %h and alike are not known here.
            _ if value.contains('%') => {}
            "hostname" if found.host.is_none() => found.host = Some(value.into()),
            "user" if found.user.is_none() => found.user = Some(value.into()),
            "port" if found.port.is_none() => found.port = value.parse().ok(),
            "identityfile" if found.key_file.is_none() => found.key_file = Some(expand(value)),
            _ => {}
        }
    }
    found
}

/// `~/` is the home folder.
pub fn expand(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => path.into(),
    }
}

pub fn home() -> Option<PathBuf> {
    std::env::home_dir()
}

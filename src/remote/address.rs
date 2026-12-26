// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Addresses of folders and files on servers: `sftp://user@host:port/folder`. For S3 it is
//! `s3://bucket@host/folder`.
//!
//! They are kept in a `PathBuf`. That works because `file_name`, `starts_with` and comparing go
//! by the parts between slashes. Going up must use [`parent`], which stops at the server.
//! Signs are written as they are, there is no `%20`.

use std::path::{Path, PathBuf};

use super::Kind;

/// The folder part of an address that means "the folder the server opens by itself".
pub const HOME: &str = "/~";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub kind: Kind,
    /// For S3 the bucket.
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    /// Starts with `/`.
    pub path: String,
}

/// Whether this path is on a server and not on this computer.
pub fn is_address(path: &Path) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    Kind::ALL.iter().any(|kind| {
        let rest = bytes.strip_prefix(kind.scheme().as_bytes());
        rest.is_some_and(|rest| rest.starts_with(b"://"))
    })
}

/// Reads what a user typed or a file holds. None if it is no address at all.
pub fn parse(text: &str) -> Option<Result<Address, String>> {
    let (scheme, rest) = text.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let kind = Kind::ALL.into_iter().find(|kind| kind.scheme() == scheme)?;
    Some(parse_rest(kind, rest))
}

fn parse_rest(kind: Kind, rest: &str) -> Result<Address, String> {
    let (server, path) = match rest.find('/') {
        Some(slash) => rest.split_at(slash),
        None => (rest, ""),
    };
    // User names of FTP servers can hold an @ themselves.
    let (user, place) = match server.rsplit_once('@') {
        Some((user, place)) => (Some(user), place),
        None => (None, server),
    };
    if user.is_some_and(|user| user.contains(':')) {
        return Err("Leave the password out of the address. usrfm asks for it.".into());
    }
    let (host, port) = split_port(place)?;
    if let Some(problem) = host_problem(&host) {
        return Err(problem.into());
    }
    let user = user.filter(|user| !user.is_empty()).map(str::to_string);
    Ok(Address {
        kind,
        user,
        host: host.to_lowercase(),
        port: port.filter(|&port| Some(port) != kind.port()),
        path: clean(path).ok_or("This is not a folder on a server")?,
    })
}

/// Splits `host:port`. A host with colons is in brackets.
pub fn split_port(place: &str) -> Result<(String, Option<u16>), String> {
    let (host, port) = if let Some(rest) = place.strip_prefix('[') {
        let (host, rest) = rest
            .split_once(']')
            .ok_or("A ] is missing in the address")?;
        (host, rest.strip_prefix(':'))
    } else if place.matches(':').count() > 1 {
        (place, None)
    } else {
        match place.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (place, None),
        }
    };
    let port = port.filter(|port| !port.is_empty()).map(|port| {
        let port = port.parse::<u16>().ok().filter(|&port| port > 0);
        port.ok_or("A port is a number between 1 and 65535")
    });
    Ok((host.to_string(), port.transpose()?))
}

pub fn host_problem(host: &str) -> Option<&'static str> {
    if host.is_empty() {
        return Some("Enter an address");
    }
    let bad = |c: char| c.is_whitespace() || c.is_control() || "/\\@?#[]<>\"'`".contains(c);
    host.contains(bad)
        .then_some("This is not the address of a server")
}

/// Whether this can be the user name, or the bucket, in an address.
pub fn is_user(user: &str) -> bool {
    !user.contains(['/', ':']) && !user.chars().any(char::is_control)
}

/// Without double slashes and a slash at the end. None if it could lead somewhere else.
pub fn clean(path: &str) -> Option<String> {
    let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    let is_plain = |part: &&str| super::is_plain_name(part);
    parts
        .iter()
        .all(is_plain)
        .then(|| format!("/{}", parts.join("/")))
}

impl Address {
    /// The part that names the server, for example `sftp://user@host`.
    pub fn server(&self) -> String {
        let mut text = format!("{}://", self.kind.scheme());
        if let Some(user) = &self.user {
            text.push_str(user);
            text.push('@');
        }
        if self.host.contains(':') {
            text.push_str(&format!("[{}]", self.host));
        } else {
            text.push_str(&self.host);
        }
        if let Some(port) = self.port {
            text.push_str(&format!(":{port}"));
        }
        text
    }

    pub fn full(&self) -> PathBuf {
        join_path(&self.server(), &self.path)
    }
}

/// The address of a path on a server.
pub fn join_path(server: &str, path: &str) -> PathBuf {
    PathBuf::from(format!("{server}{path}"))
}

/// Splits an address into the server and the path on it.
pub fn split(address: &Path) -> Option<(String, String)> {
    let text = address.to_str()?;
    let (scheme, rest) = text.split_once("://")?;
    let (server, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    Some((format!("{scheme}://{server}"), clean(path)?))
}

/// The address of something in this folder.
pub fn child(dir: &Path, name: &str) -> PathBuf {
    let dir = dir.to_string_lossy();
    PathBuf::from(format!("{}/{name}", dir.trim_end_matches('/')))
}

/// The folder around it. None for the top folder of a server.
pub fn parent(address: &Path) -> Option<PathBuf> {
    let (server, path) = split(address)?;
    let (around, name) = path.rsplit_once('/')?;
    let around = if around.is_empty() { "/" } else { around };
    (!name.is_empty()).then(|| join_path(&server, around))
}

/// The folders from the top folder of the server down to this one, with their names.
pub fn crumbs(address: &Path, name: String) -> Vec<(String, PathBuf)> {
    let Some((server, path)) = split(address) else {
        return Vec::new();
    };
    let mut crumbs = vec![(name, join_path(&server, "/"))];
    let mut so_far = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        so_far = format!("{so_far}/{part}");
        crumbs.push((part.to_string(), join_path(&server, &so_far)));
    }
    crumbs
}

/// Whether both are on the same server, so files can move there without a copy.
pub fn same_server(a: &Path, b: &Path) -> bool {
    match (split(a), split(b)) {
        (Some((a, _)), Some((b, _))) => a == b,
        _ => false,
    }
}

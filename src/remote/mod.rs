// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Folders on servers: SFTP, FTP and S3. This module knows nothing about the UI.
//!
//! Every kind of server is a [`Source`]. A folder or file on a server has an address like
//! `sftp://user@host/folder/file`, and the rest of usrfm keeps it in a `PathBuf` like a local
//! path, see [`address`]. All calls here block, so they never run on the thread of the window.
//!
//! Names come from the server and are not trusted: [`Listing::add`] is the only way into a
//! listing and drops every name that is not a plain name.

pub mod address;
mod ftp;
pub mod host_keys;
pub mod opened;
pub mod pool;
mod runtime;
mod s3;
pub mod secrets;
pub mod server;
mod sftp;
pub mod ssh_config;
#[cfg(all(test, unix))]
pub mod test_servers;
pub mod transfer;

use std::fmt;
use std::io::{Read, Write};
use std::time::SystemTime;

pub use address::is_address;
pub use host_keys::HostKey;
pub use server::{Kind, Server, SignIn};

/// Before the first window: says where files of the servers go, and which ones are known.
pub fn start(paths: &crate::paths::Paths) {
    host_keys::use_file(paths.settings.with_file_name("known_hosts"));
    opened::use_folder(paths.cache.join("servers"));
    let sidebar = paths.settings.with_file_name("sidebar");
    let folder = crate::sidebar_files::Folder::new(sidebar, std::env::home_dir());
    if let Ok(files) = folder.read() {
        let servers = files.all().filter_map(crate::sidebar_files::Item::server);
        pool::set_saved(servers.cloned().collect());
    }
    std::thread::spawn(opened::clean_up);
}

/// The full form of an address. One that has a mistake stays as it is, and its page explains it.
pub fn full(address: std::path::PathBuf) -> std::path::PathBuf {
    match address.to_str().and_then(pool::complete) {
        Some(Ok(full)) => full,
        _ => address,
    }
}

/// Called with the number of bytes since the last call, and now and then with 0 while the
/// server is quiet. `false` stops the work with [`Error::Stopped`].
pub type Step<'a> = &'a mut dyn FnMut(u64) -> bool;

/// A place with files that is not on this computer.
///
/// Paths are absolute, start with `/` and never end with one, except the root `/` itself. All
/// calls block and may come from several threads at once.
pub trait Source: Send + Sync {
    /// The folder that opens when an address names none.
    fn home(&self) -> Result<String>;

    fn list(&self, dir: &str) -> Result<Listing>;

    /// None if there is nothing. Does not follow links.
    fn look(&self, path: &str) -> Result<Option<Item>>;

    /// Reads a whole file, or what a link leads to.
    fn read(&self, path: &str, to: &mut dyn Write, step: Step) -> Result<()>;

    /// Writes a whole file. The name is free, or `writes_whole` is true and what is there is
    /// replaced. `size` is only a hint.
    fn write(&self, path: &str, from: &mut dyn Read, size: u64, step: Step) -> Result<()>;

    /// Whether a file only appears after `write` got everything. If not, the caller writes to a
    /// temporary name first.
    fn writes_whole(&self) -> bool {
        false
    }

    /// The caller has checked that `to` is free. Servers that can refuse to replace do so too.
    fn rename(&self, from: &str, to: &str, step: Step) -> Result<()>;

    /// Gives a file the name of another file, which is gone afterwards.
    fn replace(&self, from: &str, to: &str) -> Result<()>;

    /// Deletes a file, a link itself or an empty folder.
    fn remove(&self, path: &str, is_dir: bool) -> Result<()>;

    fn make_folder(&self, path: &str) -> Result<()>;

    /// `false` when the connection is known to be lost, so a new one is made.
    fn is_open(&self) -> bool {
        true
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    /// Also for a link to a folder.
    pub is_dir: bool,
    pub is_link: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl Item {
    /// Whether this is still the same content, as far as the server tells.
    pub fn is_unchanged(&self, before: &Self) -> bool {
        (self.is_dir, self.size, self.modified) == (before.is_dir, before.size, before.modified)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub items: Vec<Item>,
    /// Entries with names that cannot be used safely.
    pub left_out: usize,
}

impl Listing {
    pub fn add(&mut self, item: Item) {
        if is_plain_name(&item.name) {
            self.items.push(item);
        } else {
            self.left_out += 1;
        }
    }
}

/// Whether a name from a server is only a name. Everything else could lead out of the folder, or
/// change what the server or a terminal understands.
pub fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.chars().any(|c| c.is_control() || is_direction(c))
}

/// Signs that turn text around and can make `exe.txt` out of `txt.exe`.
fn is_direction(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Why a name from a server cannot be used on this computer.
pub fn local_name_problem(name: &str) -> Option<&'static str> {
    if !is_plain_name(name) || name.chars().any(std::path::is_separator) {
        return Some("this name cannot be used on this computer");
    }
    if cfg!(windows) {
        let stem = name.split('.').next().unwrap_or_default().trim_end();
        let device = ["con", "prn", "aux", "nul"];
        let numbered = |start: &str| {
            let rest = stem.to_lowercase();
            rest.strip_prefix(start)
                .is_some_and(|rest| rest.chars().count() == 1)
        };
        if device.contains(&stem.to_lowercase().as_str()) || numbered("com") || numbered("lpt") {
            return Some("this name is reserved by Windows");
        }
    }
    crate::file_ops::name_problem(name).map(|_| "this name cannot be used on this computer")
}

/// What went wrong. The texts are shown to the user, so they never hold a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The user cancelled.
    Stopped,
    /// The server is away, or stopped answering.
    Offline(String),
    /// A password, passphrase or secret key is needed.
    Secret(Wanted),
    /// The server has shown this key for the first time. The user decides.
    UnknownKey(Box<HostKey>),
    /// The server has another key than before.
    ChangedKey(Box<HostKey>),
    NotFound,
    Denied,
    Exists,
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    pub what: SecretKind,
    /// The last one was refused.
    pub was_wrong: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    /// Opens the key file.
    Passphrase,
    /// Of S3 storage.
    SecretKey,
}

impl Error {
    pub fn other(text: impl Into<String>) -> Self {
        Self::Other(text.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let text = match self {
            Self::Stopped => "it was cancelled",
            Self::Offline(text) | Self::Other(text) => text,
            Self::Secret(wanted) => match (wanted.what, wanted.was_wrong) {
                (SecretKind::Password, false) => "the server wants a password",
                (SecretKind::Password, true) => "the user name or password is wrong",
                (SecretKind::Passphrase, false) => "the key file needs its passphrase",
                (SecretKind::Passphrase, true) => "the passphrase of the key file is wrong",
                (SecretKind::SecretKey, false) => "the storage wants its secret key",
                (SecretKind::SecretKey, true) => "the access key or secret key is wrong",
            },
            Self::UnknownKey(_) => "the key of this server is not known yet",
            Self::ChangedKey(_) => "the server has another key than before",
            Self::NotFound => "it does not exist",
            Self::Denied => "the server does not allow this",
            Self::Exists => "there is already something with this name",
        };
        f.write_str(text)
    }
}

/// Text from a server for one line on the screen: short, and without control characters.
fn tidy(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe = words
        .chars()
        .filter(|&c| !c.is_control() && !is_direction(c));
    let text: String = safe.take(200).collect();
    text.trim_end_matches('.').to_string()
}

#[cfg(all(test, unix))]
#[path = "tests.rs"]
mod tests;

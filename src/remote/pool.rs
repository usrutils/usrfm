// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The connections of this program, shared by all windows, and what is known about servers.
//! Everything here can wait for the network, except what says otherwise.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use super::address::{self, HOME};
use super::secrets::{self, NoStore, Secret};
use super::{Error, Kind, Listing, Result, Server, SignIn, Source, ftp, s3, sftp};

#[derive(Default)]
struct State {
    /// The servers in the sidebar.
    saved: Vec<Server>,
    slots: HashMap<String, Slot>,
    /// Passwords the user typed, until the program ends.
    typed: HashMap<String, Secret>,
}

/// Locked while a connection is made, so there is only one.
type Slot = Arc<Mutex<Option<Arc<dyn Source>>>>;

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    work(state.get_or_insert_default())
}

fn locked(slot: &Slot) -> MutexGuard<'_, Option<Arc<dyn Source>>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tells which servers are in the sidebar. A changed one gets a new connection. Does not wait.
pub fn set_saved(servers: Vec<Server>) {
    state(|state| {
        // Tests run at the same time, so none may take away the servers of another.
        let mut servers = servers;
        if cfg!(test) {
            let is_new = |server: &&Server| servers.iter().all(|new| new.key() != server.key());
            let others: Vec<_> = state.saved.iter().filter(is_new).cloned().collect();
            servers.extend(others);
        }
        for old in &state.saved {
            let key = old.key();
            let now = servers.iter().find(|server| server.key() == key);
            if now.is_none_or(|now| !connects_alike(now, old)) {
                state.slots.remove(&key);
            }
        }
        state.saved = servers;
    });
}

/// Tests run at the same time, so none may take away the servers of another.
#[cfg(all(test, unix))]
pub fn set_saved_for_test(server: Server) {
    state(|state| state.saved.push(server));
}

fn connects_alike(a: &Server, b: &Server) -> bool {
    let without_folder = |server: &Server| Server {
        folder: String::new(),
        ..server.clone()
    };
    without_folder(a) == without_folder(b)
}

/// Everything known about the server of an address. Does not wait.
pub fn server_of(address: &Path) -> Option<Server> {
    let (key, _) = address::split(address)?;
    let saved = state(|state| {
        let mut saved = state.saved.iter();
        saved.find(|server| server.key() == key).cloned()
    });
    saved.or_else(|| {
        let address = address::parse(&key)?.ok()?;
        Some(Server::of(&address))
    })
}

/// Turns what the user typed into a full address. None if it is no address of a server.
/// Does not wait.
pub fn complete(typed: &str) -> Option<std::result::Result<PathBuf, String>> {
    let address = match address::parse(typed.trim())? {
        Ok(address) => address,
        Err(problem) => return Some(Err(problem)),
    };
    let has_path = address.path != "/" || typed.trim().ends_with('/');
    let saved = state(|state| state.saved.clone())
        .into_iter()
        .find(|server| {
            let fits = server.kind == address.kind;
            // The usual way to write a bucket names no storage.
            let is_bucket = address.kind == Kind::S3
                && address.user.is_none()
                && server.user.eq_ignore_ascii_case(&address.host);
            let is_host = server.host.eq_ignore_ascii_case(&address.host)
                && server.port.or(server.kind.port()) == address.port.or(address.kind.port())
                && address
                    .user
                    .as_ref()
                    .is_none_or(|user| *user == server.user);
            fits && (is_bucket || is_host)
        });
    let Some(server) = saved else {
        if address.kind == Kind::S3 {
            return Some(Err("Add this storage to the sidebar first".into()));
        }
        let server = Server::of(&address);
        let path = if has_path { &address.path } else { HOME };
        return Some(Ok(address::join_path(&server.key(), path)));
    };
    Some(Ok(if has_path {
        address::join_path(&server.key(), &address.path)
    } else {
        server.start()
    }))
}

/// Whether there is a connection. Does not wait.
pub fn is_connected(address: &Path) -> bool {
    let Some((key, _)) = address::split(address) else {
        return false;
    };
    let Some(slot) = state(|state| state.slots.get(&key).cloned()) else {
        return false;
    };
    match slot.try_lock() {
        Ok(source) => source.as_ref().is_some_and(|source| source.is_open()),
        Err(TryLockError::Poisoned(_) | TryLockError::WouldBlock) => false,
    }
}

/// Makes a connection that nobody shares, to see whether it works.
pub fn connect(server: &Server, secret: Option<&Secret>) -> Result<Arc<dyn Source>> {
    Ok(match server.kind {
        Kind::Sftp => Arc::new(sftp::connect(server, secret)?),
        Kind::Ftp | Kind::Ftps => Arc::new(ftp::connect(server, secret)?),
        Kind::S3 => Arc::new(s3::connect(server, secret)?),
    })
}

/// Connects with the secrets that are known.
fn sign_in(server: &Server, key: &str) -> Result<Arc<dyn Source>> {
    let typed = state(|state| state.typed.get(key).cloned());
    let is_guest = server.user.is_empty() || server.user == "anonymous";
    // Where a password is needed for sure, the first try already has it.
    let is_needed = match server.kind {
        Kind::Sftp => server.sign_in == SignIn::Password,
        Kind::Ftp | Kind::Ftps => !is_guest,
        Kind::S3 => true,
    };
    let kept = || secrets::load(key).ok().flatten();
    let asks_first = is_needed && typed.is_none();
    let secret = if asks_first { kept() } else { typed };
    let result = connect(server, secret.as_ref());
    match result {
        Err(Error::Secret(wanted)) if wanted.was_wrong => {
            // Trying a wrong password again and again can lock the user out.
            state(|state| state.typed.remove(key));
            result
        }
        Err(Error::Secret(_)) if !asks_first => match kept() {
            Some(secret) => connect(server, Some(&secret)),
            None => result,
        },
        result => result,
    }
}

/// The connection for an address and the path on the server.
pub fn source(address: &Path) -> Result<(Arc<dyn Source>, String)> {
    let not_known = || Error::other("this is not the address of a server");
    let (key, path) = address::split(address).ok_or_else(not_known)?;
    let slot = state(|state| state.slots.entry(key.clone()).or_default().clone());
    let mut source = locked(&slot);
    if let Some(source) = source.as_ref().filter(|source| source.is_open()) {
        return Ok((source.clone(), path));
    }
    *source = None;
    let server = server_of(address).ok_or_else(not_known)?;
    let new = sign_in(&server, &key)?;
    *source = Some(new.clone());
    Ok((new, path))
}

/// Uses a password the user has just typed. Fails without keeping it when it is wrong. The
/// second result is whether it could be kept in the password store, when that was wanted.
pub fn answer(
    address: &Path,
    secret: Secret,
    keep: bool,
) -> Result<std::result::Result<(), NoStore>> {
    let not_known = || Error::other("this is not the address of a server");
    let (key, _) = address::split(address).ok_or_else(not_known)?;
    let server = server_of(address).ok_or_else(not_known)?;
    let slot = state(|state| state.slots.entry(key.clone()).or_default().clone());
    let mut source = locked(&slot);
    *source = Some(connect(&server, Some(&secret))?);
    drop(source);
    let kept = if keep {
        secrets::save(&key, &secret)
    } else {
        Ok(())
    };
    state(|state| state.typed.insert(key, secret));
    Ok(kept)
}

/// A password that was typed before or is in the password store.
pub fn known_secret(key: &str) -> Option<Secret> {
    let typed = state(|state| state.typed.get(key).cloned());
    typed.or_else(|| secrets::load(key).ok().flatten())
}

/// Remembers a password for this run without trying it. Does not wait.
pub fn use_secret(key: &str, secret: Option<Secret>) {
    state(|state| match secret {
        Some(secret) => state.typed.insert(key.into(), secret),
        None => state.typed.remove(key),
    });
}

/// Forgets the connection, because it does not answer any more. Does not wait.
pub fn drop_connection(address: &Path) {
    if let Some((key, _)) = address::split(address) {
        state(|state| state.slots.remove(&key));
    }
}

/// Runs something that can be done twice, with a new connection if the old one was lost.
pub fn with<T>(address: &Path, work: impl Fn(&dyn Source, &str) -> Result<T>) -> Result<T> {
    let had_one = is_connected(address);
    let (first, path) = source(address)?;
    match work(first.as_ref(), &path) {
        Err(Error::Offline(_)) if had_one => {
            drop_connection(address);
            let (again, path) = source(address)?;
            work(again.as_ref(), &path)
        }
        result => {
            if matches!(result, Err(Error::Offline(_))) {
                drop_connection(address);
            }
            result
        }
    }
}

/// Reads a folder. Also returns its real address, because `/~` means the start folder.
pub fn list(dir: &Path) -> Result<(PathBuf, Listing)> {
    let (key, _) = address::split(dir).ok_or(Error::NotFound)?;
    with(dir, |source, path| {
        let path = if path == HOME {
            source.home()?
        } else {
            path.to_string()
        };
        Ok((address::join_path(&key, &path), source.list(&path)?))
    })
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Passwords. They are kept in the password store of the system and nowhere else, or only in
//! memory until usrfm ends. Tests use a store in memory and never the one of the user.

use std::fmt;

/// A password. It cannot get into a text by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// Only for signing in and for the password store.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a secret")
    }
}

/// The system has no password store, or it is locked. What is needed is asked every time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoStore;

/// Asks the password store. `server` is the start of its addresses. May wait for the user, who
/// has to unlock the store.
pub fn load(server: &str) -> Result<Option<Secret>, NoStore> {
    store::load(server)
}

pub fn save(server: &str, secret: &Secret) -> Result<(), NoStore> {
    store::save(server, secret)
}

/// Fine when there is none.
pub fn forget(server: &str) -> Result<(), NoStore> {
    store::forget(server)
}

/// Whether passwords can be kept.
pub fn has_store() -> bool {
    // Asking for something that is not there changes nothing.
    load("usrfm").is_ok()
}

#[cfg(not(test))]
use system as store;

/// Tests only compile this. They must never reach the passwords of whoever runs them.
#[cfg_attr(test, expect(dead_code))]
mod system {
    use keyring::{Entry, Error};

    use super::{NoStore, Secret};

    // The errors of the store can hold the secret, so they are never shown.

    fn entry(server: &str) -> Result<Entry, NoStore> {
        Entry::new("usrfm", server).map_err(|_| NoStore)
    }

    pub fn load(server: &str) -> Result<Option<Secret>, NoStore> {
        match entry(server)?.get_password() {
            Ok(secret) => Ok(Some(Secret::new(secret))),
            Err(Error::NoEntry) => Ok(None),
            Err(_) => Err(NoStore),
        }
    }

    pub fn save(server: &str, secret: &Secret) -> Result<(), NoStore> {
        let saved = entry(server)?.set_password(secret.reveal());
        saved.map_err(|_| NoStore)
    }

    pub fn forget(server: &str) -> Result<(), NoStore> {
        match entry(server)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => Err(NoStore),
        }
    }
}

/// A store in memory. There is none for servers with the user `nostore`.
#[cfg(test)]
mod store {
    use std::collections::HashMap;
    use std::sync::{Mutex, PoisonError};

    use super::{NoStore, Secret};

    static STORE: Mutex<Option<HashMap<String, Secret>>> = Mutex::new(None);

    fn with<T>(
        server: &str,
        work: impl FnOnce(&mut HashMap<String, Secret>) -> T,
    ) -> Result<T, NoStore> {
        if server.contains("nostore") {
            return Err(NoStore);
        }
        let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(work(store.get_or_insert_default()))
    }

    pub fn load(server: &str) -> Result<Option<Secret>, NoStore> {
        with(server, |store| store.get(server).cloned())
    }

    pub fn save(server: &str, secret: &Secret) -> Result<(), NoStore> {
        with(server, |store| {
            store.insert(server.into(), secret.clone());
        })
    }

    pub fn forget(server: &str) -> Result<(), NoStore> {
        with(server, |store| {
            store.remove(server);
        })
    }
}

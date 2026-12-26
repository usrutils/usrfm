// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Which key belongs to which SSH server. `~/.ssh/known_hosts` is only read. Keys the user
//! accepts here go to an own file in the settings folder.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use russh::keys::known_hosts::{known_host_keys_path, learn_known_hosts_path};
use russh::keys::{Algorithm, HashAlg, PublicKey};

use super::{Error, Result, ssh_config};

/// What the user sees before a key is accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKey {
    pub host: String,
    pub port: u16,
    /// For example `SHA256:…`, as `ssh-keygen -l` writes it.
    pub fingerprint: String,
    /// For example `ssh-ed25519`.
    pub kind: String,
    /// The whole key, as in a `known_hosts` file.
    pub key: String,
    /// The file with the other key, when it has changed.
    pub known_in: Option<PathBuf>,
}

static OWN: OnceLock<PathBuf> = OnceLock::new();
static WRITING: Mutex<()> = Mutex::new(());

/// Says where the own file is. Called once at the start.
pub fn use_file(path: PathBuf) {
    OWN.set(path).ok();
}

fn own() -> Option<&'static Path> {
    #[cfg(test)]
    OWN.get_or_init(|| std::env::temp_dir().join(format!("usrfm-hosts-{}", std::process::id())));
    OWN.get().map(PathBuf::as_path)
}

fn files() -> Vec<PathBuf> {
    let mut files: Vec<_> = own().map(Path::to_path_buf).into_iter().collect();
    if !cfg!(test) {
        files.extend(ssh_config::home().map(|home| home.join(".ssh").join("known_hosts")));
    }
    files
}

fn known(host: &str, port: u16, file: &Path) -> Result<Vec<PublicKey>> {
    let keys = known_host_keys_path(host, port, file).map_err(|_| {
        let file = file.display();
        Error::Other(format!("a line about this server in {file} cannot be read"))
    })?;
    Ok(keys.into_iter().map(|(_, key)| key).collect())
}

/// The kinds of keys this server is known for. It should show one of these.
pub fn known_kinds(host: &str, port: u16) -> Vec<Algorithm> {
    let files = files().into_iter();
    let keys = files.flat_map(|file| known(host, port, &file).unwrap_or_default());
    keys.map(|key| key.algorithm()).collect()
}

/// Fails unless the key is known.
pub fn check(host: &str, port: u16, key: &PublicKey) -> Result<()> {
    check_in(&files(), host, port, key)
}

pub fn check_in(files: &[PathBuf], host: &str, port: u16, key: &PublicKey) -> Result<()> {
    let text = key.to_openssh().unwrap_or_default();
    let shown = |known_in| HostKey {
        host: host.into(),
        port,
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        kind: key.algorithm().to_string(),
        key: text.clone(),
        known_in,
    };
    let mut is_known = false;
    let mut other = None;
    for file in files {
        if is_revoked(file, &text) {
            return Err(Error::ChangedKey(shown(Some(file.clone())).into()));
        }
        let keys = known(host, port, file)?;
        if keys.iter().any(|known| known.key_data() == key.key_data()) {
            is_known = true;
        } else if !keys.is_empty() {
            // Another kind of key counts too, or it would be an easy way around the check.
            other = other.or(Some(file.clone()));
        }
    }
    match (is_known, other) {
        (true, _) => Ok(()),
        (false, Some(file)) => Err(Error::ChangedKey(shown(Some(file)).into())),
        (false, None) => Err(Error::UnknownKey(shown(None).into())),
    }
}

fn is_revoked(file: &Path, key: &str) -> bool {
    let Some(data) = key.split(' ').nth(1) else {
        return false;
    };
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut lines = text.lines();
    lines.any(|line| line.starts_with("@revoked") && line.split_whitespace().any(|w| w == data))
}

/// The user has compared the fingerprint and trusts the key from now on.
pub fn accept(key: &HostKey) -> Result<()> {
    let failed = |text: String| Error::Other(format!("the key cannot be saved: {text}"));
    let file = own().ok_or_else(|| failed("there is no settings folder".into()))?;
    let public = PublicKey::from_openssh(&key.key).map_err(|error| failed(error.to_string()))?;
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    learn_known_hosts_path(&key.host, key.port, &public, file)
        .map_err(|error| failed(error.to_string()))
}

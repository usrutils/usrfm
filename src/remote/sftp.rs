// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Files on an SSH server. One connection does everything, also at the same time.

use std::borrow::Cow;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::client::AgentClient;
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};
use russh::{MethodKind, MethodSet, Preferred};
use russh_sftp::client::SftpSession;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::fs::Metadata;
use russh_sftp::protocol::{OpenFlags, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::runtime::{PATIENCE, block_on, go_on, patient, spawn, timely};
use super::secrets::Secret;
use super::{
    Error, Item, Listing, Result, SecretKind, Server, SignIn, Source, Step, Wanted, host_keys,
    ssh_config, tidy,
};

const CONNECT: Duration = Duration::from_secs(15);
const PART: usize = 256 * 1024;
/// A huge folder takes many answers.
const LONG: Duration = Duration::from_secs(600);
/// Servers close the connection after a few keys that do not fit.
const AGENT_KEYS: usize = 5;

pub struct Sftp {
    /// Keeps the connection open.
    ssh: Handle<Guard>,
    files: Arc<SftpSession>,
}

/// Looks at the key of the server.
struct Guard {
    host: String,
    port: u16,
    /// Why the key was refused.
    refused: Arc<Mutex<Option<Error>>>,
}

impl client::Handler for Guard {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let result = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => {
                host_keys::check(&self.host, self.port, key)
            }
            // They are never asked for.
            PublicKeyOrCertificate::Certificate(_) => Err(Error::other(
                "the server shows a certificate instead of a key",
            )),
        };
        let is_known = result.is_ok();
        *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = result.err();
        Ok(is_known)
    }
}

pub fn connect(server: &Server, secret: Option<&Secret>) -> Result<Sftp> {
    block_on(open(server, secret))
}

/// Why no connection could be made, in plain words.
pub fn describe(error: &std::io::Error) -> Error {
    use std::io::ErrorKind as Kind;
    let text = match error.kind() {
        Kind::ConnectionRefused => "no server answers at this address and port",
        Kind::TimedOut => "the server does not answer",
        Kind::HostUnreachable | Kind::NetworkUnreachable | Kind::NetworkDown => {
            "the server cannot be reached from this network"
        }
        Kind::ConnectionReset
        | Kind::ConnectionAborted
        | Kind::BrokenPipe
        | Kind::NotConnected
        | Kind::UnexpectedEof => "the connection was lost",
        _ if error.to_string().contains("lookup") => "there is no server with this name",
        _ => "the connection failed",
    };
    Error::Offline(text.into())
}

pub async fn dial(host: &str, port: u16) -> Result<TcpStream> {
    match tokio::time::timeout(CONNECT, TcpStream::connect((host, port))).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(error)) => Err(describe(&error)),
        Err(_) => Err(Error::Offline("the server does not answer".into())),
    }
}

async fn open(server: &Server, secret: Option<&Secret>) -> Result<Sftp> {
    let known = ssh_config::look_up(&server.host);
    let host = known.host.unwrap_or_else(|| server.host.clone());
    let port = server.port.or(known.port).unwrap_or(22);
    // The kind of key that is already known comes first, or a new kind would look like a new
    // server.
    let mut kinds = host_keys::known_kinds(&host, port);
    let usual = Preferred::DEFAULT.key;
    kinds.retain(|kind| usual.contains(kind));
    kinds.extend(usual.iter().cloned());
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(15));
    config.nodelay = true;
    config.preferred.key = Cow::Owned(kinds);
    let stream = dial(&host, port).await?;
    let refused = Arc::<Mutex<Option<Error>>>::default();
    let guard = Guard {
        host,
        port,
        refused: refused.clone(),
    };
    let hello = client::connect_stream(Arc::new(config), stream, guard);
    let mut ssh = timely(async {
        hello.await.map_err(|error| {
            let refused = refused.lock().unwrap_or_else(PoisonError::into_inner);
            refused.clone().unwrap_or_else(|| no_ssh(&error))
        })
    })
    .await?;
    timely(sign_in(&mut ssh, server, known.key_file.as_deref(), secret)).await?;
    let files = timely(async {
        let refused = |_| Error::other("the server lets you in, but offers no files (SFTP)");
        let channel = ssh.channel_open_session().await.map_err(refused)?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(refused)?;
        let files = SftpSession::new(channel.into_stream()).await;
        files.map_err(|_| Error::other("the server lets you in, but offers no files (SFTP)"))
    })
    .await?;
    files.set_timeout(PATIENCE.as_secs());
    Ok(Sftp {
        ssh,
        files: Arc::new(files),
    })
}

fn no_ssh(error: &russh::Error) -> Error {
    match error {
        russh::Error::IO(error) => describe(error),
        russh::Error::NoCommonAlgo { .. } => {
            Error::other("this server only offers old encryption that is not safe any more")
        }
        _ => Error::Offline("this does not answer like an SSH server".into()),
    }
}

fn lost() -> Error {
    Error::Offline("the connection was lost".into())
}

fn wanted(what: SecretKind, was_wrong: bool) -> Error {
    Error::Secret(Wanted { what, was_wrong })
}

async fn sign_in(
    ssh: &mut Handle<Guard>,
    server: &Server,
    usual_key: Option<&Path>,
    secret: Option<&Secret>,
) -> Result<()> {
    let user = &server.user;
    match &server.sign_in {
        SignIn::Password => by_password(ssh, user, secret).await,
        SignIn::KeyFile(path) => by_key(ssh, user, path, secret).await,
        SignIn::Agent => match by_agent(ssh, user).await {
            Ok(true) => Ok(()),
            Ok(false) if ssh.is_closed() => Err(lost()),
            Ok(false) => Err(Error::other("the server accepts no key of the SSH agent")),
            Err(()) => Err(Error::other("there is no SSH agent running")),
        },
        SignIn::Any => {
            // Nobody wants to wait for all keys again when a password is already there.
            if secret.is_none() {
                if by_agent(ssh, user).await == Ok(true) {
                    return Ok(());
                }
                if let Some(path) = usual_key
                    && by_key(ssh, user, path, None).await.is_ok()
                {
                    return Ok(());
                }
            }
            by_password(ssh, user, secret).await
        }
    }
}

async fn by_password(ssh: &mut Handle<Guard>, user: &str, secret: Option<&Secret>) -> Result<()> {
    let Some(secret) = secret else {
        return Err(wanted(SecretKind::Password, false));
    };
    let result = ssh.authenticate_password(user, secret.reveal()).await;
    let left = match result.map_err(|_| lost())? {
        AuthResult::Success => return Ok(()),
        AuthResult::Failure {
            partial_success: true,
            ..
        } => return Err(second_step()),
        AuthResult::Failure {
            remaining_methods, ..
        } => remaining_methods,
    };
    if left.contains(&MethodKind::KeyboardInteractive) && by_questions(ssh, user, secret).await? {
        return Ok(());
    }
    if left.is_empty() && ssh.is_closed() {
        return Err(lost());
    }
    let any = |left: &MethodSet| {
        left.contains(&MethodKind::Password) || left.contains(&MethodKind::KeyboardInteractive)
    };
    if !left.is_empty() && !any(&left) {
        let text = "the server accepts no passwords. Use a key file or the SSH agent";
        return Err(Error::other(text));
    }
    Err(wanted(SecretKind::Password, true))
}

/// Some servers ask for the password in a question of their own.
async fn by_questions(ssh: &mut Handle<Guard>, user: &str, secret: &Secret) -> Result<bool> {
    let start = ssh.authenticate_keyboard_interactive_start(user, None::<String>);
    let mut answer = start.await.map_err(|_| lost())?;
    let mut was_asked = false;
    // A server could ask for ever.
    for _ in 0..5 {
        let questions = match answer {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure {
                partial_success, ..
            } => {
                return if partial_success {
                    Err(second_step())
                } else {
                    Ok(false)
                };
            }
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => prompts,
        };
        let replies = match questions.as_slice() {
            [] => Vec::new(),
            [question] if !question.echo && !was_asked => {
                was_asked = true;
                vec![secret.reveal().to_string()]
            }
            _ => return Err(second_step()),
        };
        let next = ssh.authenticate_keyboard_interactive_respond(replies);
        answer = next.await.map_err(|_| lost())?;
    }
    Ok(false)
}

fn second_step() -> Error {
    Error::other("the server wants a second step to sign in, and usrfm cannot do that yet")
}

async fn by_key(
    ssh: &mut Handle<Guard>,
    user: &str,
    path: &Path,
    secret: Option<&Secret>,
) -> Result<()> {
    use russh::keys::Error as KeyError;
    let key = match load_secret_key(path, None) {
        Err(KeyError::KeyIsEncrypted) => {
            let Some(secret) = secret else {
                return Err(wanted(SecretKind::Passphrase, false));
            };
            load_secret_key(path, Some(secret.reveal()))
                .map_err(|_| wanted(SecretKind::Passphrase, true))?
        }
        Err(KeyError::IO(error)) if error.kind() == std::io::ErrorKind::InvalidData => {
            return Err(Error::other("the key file is not a private key"));
        }
        Err(KeyError::IO(error)) => {
            let reason = crate::file_ops::reason(&error);
            return Err(Error::Other(format!(
                "the key file cannot be read: {reason}"
            )));
        }
        Err(_) => return Err(Error::other("the key file is not a private key")),
        Ok(key) => key,
    };
    let hash = ssh.best_supported_rsa_hash().await.map_err(|_| lost())?;
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash.flatten());
    match ssh.authenticate_publickey(user, key).await {
        Ok(AuthResult::Success) => Ok(()),
        Ok(AuthResult::Failure {
            partial_success: true,
            ..
        }) => Err(second_step()),
        Ok(_) if !ssh.is_closed() => Err(Error::other("the server does not accept this key")),
        _ => Err(lost()),
    }
}

/// Whether a key fitted. Fails when there is no agent.
async fn by_agent(ssh: &mut Handle<Guard>, user: &str) -> std::result::Result<bool, ()> {
    // Tests never talk to the agent of the user.
    if cfg!(test) {
        return Err(());
    }
    #[cfg(unix)]
    let agent = AgentClient::connect_env().await;
    #[cfg(windows)]
    let agent = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await;
    let mut agent = agent.map_err(|_| ())?;
    let keys = agent.request_identities().await.map_err(|_| ())?;
    let hash = ssh.best_supported_rsa_hash().await.map_err(|_| ())?;
    for key in keys.into_iter().take(AGENT_KEYS) {
        let key = key.public_key().into_owned();
        let hash = hash.flatten().filter(|_| key.algorithm().is_rsa());
        let result = ssh.authenticate_publickey_with(user, key, hash, &mut agent);
        match result.await {
            Ok(result) if result.success() => return Ok(true),
            Ok(_) => {}
            Err(_) => return Ok(false),
        }
    }
    Ok(false)
}

impl Sftp {
    fn error(&self, error: SftpError) -> Error {
        match error {
            SftpError::Status(status) => match status.status_code {
                StatusCode::NoSuchFile => Error::NotFound,
                StatusCode::PermissionDenied => Error::Denied,
                StatusCode::NoConnection | StatusCode::ConnectionLost => lost(),
                StatusCode::OpUnsupported => Error::other("the server cannot do this"),
                _ => refused(&status.error_message),
            },
            SftpError::Timeout => Error::Offline("the server does not answer".into()),
            _ if self.ssh.is_closed() => lost(),
            SftpError::IO(_) => lost(),
            _ => Error::other("the server gave an answer that makes no sense"),
        }
    }

    fn io_error(&self, error: &std::io::Error) -> Error {
        if self.ssh.is_closed() {
            return lost();
        }
        refused(&error.to_string())
    }

    async fn item(&self, name: String, path: &str, facts: &Metadata) -> Item {
        let is_link = facts.is_symlink();
        // A link that leads nowhere is shown as a file.
        let target = if is_link {
            self.files.metadata(path).await.ok()
        } else {
            None
        };
        let facts = target.as_ref().unwrap_or(facts);
        Item {
            name,
            is_dir: facts.is_dir(),
            is_link,
            size: if facts.is_dir() { 0 } else { facts.len() },
            modified: facts.modified().ok(),
        }
    }
}

fn refused(text: &str) -> Error {
    match tidy(text).as_str() {
        "" | "Failure" => Error::other("the server could not do this"),
        text => Error::Other(format!("the server says: {text}")),
    }
}

impl Source for Sftp {
    fn home(&self) -> Result<String> {
        block_on(timely(async {
            let home = self.files.canonicalize(".").await;
            let home = home.map_err(|error| self.error(error))?;
            let home = home.to_str().ok().and_then(super::address::clean);
            home.ok_or_else(|| Error::other("the name of the start folder cannot be shown"))
        }))
    }

    fn list(&self, dir: &str) -> Result<Listing> {
        let read = async {
            let entries = self.files.read_dir(dir).await;
            let mut listing = Listing::default();
            for entry in entries.map_err(|error| self.error(error))? {
                let Ok(name) = entry.file_name().into_string() else {
                    listing.left_out += 1;
                    continue;
                };
                if !super::is_plain_name(&name) {
                    listing.left_out += 1;
                    continue;
                }
                let path = format!("{}/{name}", dir.trim_end_matches('/'));
                listing.add(self.item(name, &path, &entry.metadata()).await);
            }
            Ok(listing)
        };
        block_on(patient(read, LONG, &mut |_| true))
    }

    fn look(&self, path: &str) -> Result<Option<Item>> {
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        block_on(timely(async {
            match self.files.symlink_metadata(path).await {
                Ok(facts) => Ok(Some(self.item(name, path, &facts).await)),
                Err(error) => match self.error(error) {
                    Error::NotFound => Ok(None),
                    error => Err(error),
                },
            }
        }))
    }

    fn read(&self, path: &str, to: &mut dyn Write, step: Step) -> Result<()> {
        block_on(async {
            let open = async {
                self.files
                    .open(path)
                    .await
                    .map_err(|error| self.error(error))
            };
            let mut file = patient(open, PATIENCE, step).await?;
            let mut part = vec![0; PART];
            loop {
                let read = async {
                    let read = file.read(&mut part).await;
                    read.map_err(|error| self.io_error(&error))
                };
                let count = patient(read, PATIENCE, step).await?;
                if count == 0 {
                    return Ok(());
                }
                to.write_all(&part[..count])
                    .map_err(|error| local(&error))?;
                go_on(step, count as u64)?;
            }
        })
    }

    fn write(&self, path: &str, from: &mut dyn Read, _: u64, step: Step) -> Result<()> {
        block_on(async {
            // The name is new, so nobody can lead the data somewhere else with a link.
            let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
            let open = async {
                let file = self.files.open_with_flags(path, flags).await;
                file.map_err(|error| self.error(error))
            };
            let mut file = patient(open, PATIENCE, step).await?;
            let mut part = vec![0; PART];
            loop {
                let count = from.read(&mut part).map_err(|error| local(&error))?;
                if count == 0 {
                    break;
                }
                let write = async {
                    let written = file.write_all(&part[..count]).await;
                    written.map_err(|error| self.io_error(&error))
                };
                patient(write, PATIENCE, step).await?;
                go_on(step, count as u64)?;
            }
            let close = async {
                // Not every server can do this, and closing tells the errors too.
                file.sync_all().await.ok();
                let closed = file.close().await;
                closed.map_err(|error| self.io_error(&error))
            };
            patient(close, 2 * PATIENCE, step).await
        })
    }

    fn rename(&self, from: &str, to: &str, _: Step) -> Result<()> {
        block_on(timely(async {
            let renamed = self.files.rename(from, to).await;
            renamed.map_err(|error| self.error(error))
        }))
    }

    fn replace(&self, from: &str, to: &str) -> Result<()> {
        block_on(timely(async {
            // The new file gets the rights of the old one.
            if let Ok(old) = self.files.metadata(to).await
                && old.permissions.is_some()
            {
                let mut rights = Metadata::empty();
                rights.permissions = old.permissions.map(|rights| rights & 0o777);
                self.files.set_metadata(from, rights).await.ok();
            }
            match self.files.posix_rename(from, to).await {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(error) => return Err(self.error(error)),
            }
            // Without this step in one, the old file waits under another name.
            let kept = format!("{from}.old");
            let set_aside = self.files.rename(to, &kept).await;
            set_aside.map_err(|error| self.error(error))?;
            match self.files.rename(from, to).await {
                Ok(()) => {
                    self.files.remove_file(&kept).await.ok();
                    Ok(())
                }
                Err(error) => {
                    self.files.rename(&kept, to).await.ok();
                    Err(self.error(error))
                }
            }
        }))
    }

    fn remove(&self, path: &str, is_dir: bool) -> Result<()> {
        block_on(timely(async {
            let removed = if is_dir {
                self.files.remove_dir(path).await
            } else {
                self.files.remove_file(path).await
            };
            removed.map_err(|error| self.error(error))
        }))
    }

    fn make_folder(&self, path: &str) -> Result<()> {
        block_on(timely(async {
            let made = self.files.create_dir(path).await;
            made.map_err(|error| self.error(error))
        }))
    }

    fn is_open(&self) -> bool {
        !self.ssh.is_closed()
    }
}

/// A problem with the file on this computer.
pub fn local(error: &std::io::Error) -> Error {
    Error::Other(crate::file_ops::reason(error))
}

impl Drop for Sftp {
    fn drop(&mut self) {
        // Says goodbye, so the server does not wait for the connection to time out.
        let files = self.files.clone();
        spawn(async move {
            files.close().await.ok();
        });
    }
}

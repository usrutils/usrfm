// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Files on an FTP server, with or without TLS.
//!
//! One FTP connection can only do one thing at a time, so there are several when needed. A
//! connection on which something went wrong is not used again.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use suppaftp::list::{File as Entry, ListParser};
use suppaftp::tokio::{AsyncFtpStream, AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::tokio_rustls::TlsConnector;
use suppaftp::tokio_rustls::rustls::pki_types::{CertificateDer, pem::PemObject};
use suppaftp::tokio_rustls::rustls::{ClientConfig, RootCertStore, crypto::ring};
use suppaftp::types::FileType;
use suppaftp::{FtpError, Mode, Status};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::runtime::{PATIENCE, block_on, go_on, patient, spawn, timely};
use super::secrets::Secret;
use super::sftp::{describe, dial, local};
use super::{Error, Item, Kind, Listing, Result, SecretKind, Server, Source, Step, Wanted, tidy};

const PART: usize = 256 * 1024;
const LONG: Duration = Duration::from_secs(600);
/// After such a break the server may have closed the connection.
const IDLE: Duration = Duration::from_secs(20);
/// Waiting for the answer to a transfer that was cancelled.
const LAST_WORD: Duration = Duration::from_secs(3);
/// Links whose target is looked at in one folder.
const LINKS: usize = 50;

pub struct Ftp {
    server: Server,
    secret: Secret,
    idle: Mutex<Vec<(Connection, Instant)>>,
    home: String,
}

struct Connection {
    ftp: Stream,
    /// The server can list files in a way that is made for programs.
    has_facts: bool,
}

enum Stream {
    Plain(AsyncFtpStream),
    Tls(AsyncRustlsFtpStream),
}

/// Runs the same command on both kinds of streams.
macro_rules! ftp {
    ($connection:expr, $ftp:ident => $work:expr) => {
        match &mut $connection.ftp {
            Stream::Plain($ftp) => $work,
            Stream::Tls($ftp) => $work,
        }
    };
}

pub fn connect(server: &Server, secret: Option<&Secret>) -> Result<Ftp> {
    let is_guest = server.user.is_empty() || server.user == "anonymous";
    let secret = match secret {
        Some(secret) => secret.clone(),
        // By custom a guest signs in with any text.
        None if is_guest => Secret::new("guest"),
        None => {
            return Err(Error::Secret(Wanted {
                what: SecretKind::Password,
                was_wrong: false,
            }));
        }
    };
    let (connection, home) = block_on(async {
        let mut connection = open(server, &secret).await?;
        let home = timely(async { Ok(ftp!(connection, ftp => ftp.pwd().await)) }).await?;
        let home = home.ok().and_then(|home| super::address::clean(&home));
        Ok((connection, home.unwrap_or_else(|| "/".into())))
    })?;
    Ok(Ftp {
        server: server.clone(),
        secret,
        idle: Mutex::new(vec![(connection, Instant::now())]),
        home,
    })
}

async fn open(server: &Server, secret: &Secret) -> Result<Connection> {
    let port = server.port.unwrap_or(21);
    let stream = dial(&server.host, port).await?;
    stream.set_nodelay(true).ok();
    let peer = stream.peer_addr().map_err(|error| describe(&error))?;
    let mut ftp = timely(async {
        if server.kind == Kind::Ftps {
            let start = AsyncRustlsFtpStream::connect_with_stream(stream);
            let ftp = start.await.map_err(|error| no_ftp(&error))?;
            let tls = tls()?;
            let secure = ftp.into_secure(tls, &server.host).await;
            Ok(Stream::Tls(secure.map_err(|error| no_tls(&error))?))
        } else {
            let start = AsyncFtpStream::connect_with_stream(stream);
            Ok(Stream::Plain(start.await.map_err(|error| no_ftp(&error))?))
        }
    })
    .await?;
    let mode = if peer.is_ipv6() {
        Mode::ExtendedPassive
    } else {
        Mode::Passive
    };
    ftp = match ftp {
        Stream::Plain(ftp) => Stream::Plain(ftp.passive_stream_builder(data(peer))),
        Stream::Tls(ftp) => Stream::Tls(ftp.passive_stream_builder(data(peer))),
    };
    let mut connection = Connection {
        ftp,
        has_facts: false,
    };
    timely(async {
        let user = if server.user.is_empty() {
            "anonymous"
        } else {
            &server.user
        };
        ftp!(connection, ftp => {
            ftp.set_mode(mode);
            ftp.login(user, secret.reveal()).await.map_err(|error| no_login(&error))?;
            // Everything else would change line ends in files.
            let binary = ftp.transfer_type(FileType::Binary).await;
            binary.map_err(|error| describe_ftp(&error))?;
            if let Ok(features) = ftp.feat().await {
                connection.has_facts = features.keys().any(|name| name.eq_ignore_ascii_case("MLST"));
            }
        });
        Ok(())
    })
    .await?;
    Ok(connection)
}

type Data =
    std::pin::Pin<Box<dyn Future<Output = std::result::Result<TcpStream, FtpError>> + Send + Sync>>;

/// Opens connections for data only to the server itself, whatever address it names. Many servers
/// name a private one, and nobody should be able to send usrfm somewhere else.
fn data(peer: SocketAddr) -> impl Fn(SocketAddr) -> Data + Send + Sync + 'static {
    move |named| {
        let goal = SocketAddr::new(peer.ip(), named.port());
        Box::pin(async move {
            let stream = TcpStream::connect(goal).await;
            stream.map_err(FtpError::ConnectionError)
        })
    }
}

/// Trusts what the system trusts. The other choice than ring needs a C compiler and cmake.
#[expect(deprecated)]
fn tls() -> Result<AsyncRustlsConnector> {
    let mut trusted = RootCertStore::empty();
    trusted.add_parsable_certificates(certificates());
    if trusted.is_empty() {
        let text = "the certificates of this system were not found, so nothing can be checked";
        return Err(Error::other(text));
    }
    let provider = Arc::new(ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| Error::other("the encryption cannot start"))?
        .with_root_certificates(trusted)
        .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(config)).into())
}

#[cfg(not(all(test, unix)))]
fn certificates() -> Vec<CertificateDer<'static>> {
    let own = std::env::var_os("SSL_CERT_FILE").map(std::path::PathBuf::from);
    let usual = [
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/ssl/ca-bundle.pem",
        "/etc/ssl/cert.pem",
    ];
    let mut files = own.into_iter().chain(usual.map(Into::into));
    let read = |file: std::path::PathBuf| {
        let found = CertificateDer::pem_file_iter(file).ok()?;
        let found: Vec<_> = found.flatten().collect();
        (!found.is_empty()).then_some(found)
    };
    files.find_map(read).unwrap_or_default()
}

#[cfg(all(test, unix))]
fn certificates() -> Vec<CertificateDer<'static>> {
    CertificateDer::from_pem_slice(super::test_servers::CERTIFICATE.as_bytes())
        .into_iter()
        .collect()
}

fn no_ftp(error: &FtpError) -> Error {
    match error {
        FtpError::ConnectionError(error) => describe(error),
        FtpError::UnexpectedResponse(response) => refused(&response.body),
        _ => Error::Offline("this does not answer like an FTP server".into()),
    }
}

fn no_tls(error: &FtpError) -> Error {
    match error {
        FtpError::ConnectionError(error) => describe(error),
        FtpError::SecureError(text) if text.contains("certificate") => {
            let why = if text.contains("Expired") || text.contains("expired") {
                "it has expired"
            } else if text.contains("NotValidForName") || text.contains("valid for name") {
                "it belongs to another name"
            } else {
                "nobody this computer trusts has signed it"
            };
            Error::Other(format!("the certificate of the server is not valid: {why}"))
        }
        FtpError::UnexpectedResponse(_) => Error::other("this server offers no encryption (TLS)"),
        _ => Error::other("the encrypted connection (TLS) failed"),
    }
}

fn no_login(error: &FtpError) -> Error {
    match error {
        FtpError::UnexpectedResponse(response) if response.status == Status::NotLoggedIn => {
            Error::Secret(Wanted {
                what: SecretKind::Password,
                was_wrong: true,
            })
        }
        error => describe_ftp(error),
    }
}

fn describe_ftp(error: &FtpError) -> Error {
    match error {
        FtpError::ConnectionError(error) => describe(error),
        FtpError::UnexpectedResponse(response) => {
            let text = String::from_utf8_lossy(&response.body).to_lowercase();
            let is_missing = ["no such", "not found", "not exist", "cannot find"];
            if response.status == Status::NotAvailable {
                Error::Offline("the server has ended the connection".into())
            } else if is_missing.iter().any(|part| text.contains(part)) {
                Error::NotFound
            } else if text.contains("denied") || text.contains("not permitted") {
                Error::Denied
            } else {
                refused(&response.body)
            }
        }
        _ => Error::other("the server gave an answer that makes no sense"),
    }
}

/// Answers start with a number that says nothing to people.
fn refused(body: &[u8]) -> Error {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches(|c: char| c.is_ascii_digit() || " -".contains(c));
    match tidy(text).as_str() {
        "" => Error::other("the server could not do this"),
        text => Error::Other(format!("the server says: {text}")),
    }
}

/// A command ends with a line break, so a name with one could hold a second command.
fn check(path: &str) -> Result<()> {
    if path.chars().any(char::is_control) {
        return Err(Error::other("this name cannot be used on an FTP server"));
    }
    Ok(())
}

impl Ftp {
    async fn take(&self) -> Result<Connection> {
        loop {
            let idle = self
                .idle
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop();
            let Some((mut connection, since)) = idle else {
                return open(&self.server, &self.secret).await;
            };
            if since.elapsed() < IDLE {
                return Ok(connection);
            }
            let answer = async { Ok(ftp!(connection, ftp => ftp.noop().await).is_ok()) };
            if timely(answer).await == Ok(true) {
                return Ok(connection);
            }
        }
    }

    fn give_back(&self, connection: Connection) {
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        if idle.len() < 4 {
            idle.push((connection, Instant::now()));
        }
    }

    /// Runs commands on a free connection.
    async fn on_connection<T>(
        &self,
        work: impl AsyncFnOnce(&mut Connection) -> std::result::Result<T, FtpError>,
    ) -> Result<T> {
        let mut connection = self.take().await?;
        let result = work(&mut connection).await;
        // An answer with an error is fine, but after anything else the order is lost.
        if matches!(result, Ok(_) | Err(FtpError::UnexpectedResponse(_))) {
            self.give_back(connection);
        }
        result.map_err(|error| describe_ftp(&error))
    }

    async fn is_folder(&self, path: &str) -> bool {
        let look = async |connection: &mut Connection| ftp!(connection, ftp => ftp.cwd(path).await);
        self.on_connection(look).await.is_ok()
    }
}

/// Reads one line with facts, like `type=file;size=3;modify=20260101120000; name`.
fn read_facts(line: &str) -> Option<Item> {
    let (facts, name) = line.split_once(' ')?;
    let mut kind = "file".to_string();
    // The crate does not know the types of links and stops at them.
    let known = facts.split(';').filter(|fact| {
        let Some((key, value)) = fact.split_once('=') else {
            return false;
        };
        if key.eq_ignore_ascii_case("type") {
            kind = value.to_lowercase();
        }
        key.eq_ignore_ascii_case("size") || key.eq_ignore_ascii_case("modify")
    });
    let known: Vec<_> = known.collect();
    if kind == "cdir" || kind == "pdir" {
        return None;
    }
    let facts = ListParser::parse_mlsd(&format!("{}; x", known.join(";")));
    let is_dir = kind == "dir";
    Some(Item {
        name: name.to_string(),
        is_dir,
        is_link: kind.contains("link"),
        size: facts.as_ref().map_or(0, |facts| facts.size() as u64),
        modified: facts.ok().and_then(|facts| time(&facts)),
    })
}

fn time(entry: &Entry) -> Option<SystemTime> {
    Some(entry.modified()).filter(|&time| time != SystemTime::UNIX_EPOCH)
}

/// Reads one line as `ls -l` or Windows writes it.
fn read_line(line: &str) -> Option<Item> {
    let posix = ListParser::parse_posix(line);
    let entry = posix.or_else(|_| ListParser::parse_dos(line)).ok()?;
    Some(Item {
        name: entry.name().to_string(),
        is_dir: entry.is_directory(),
        is_link: entry.is_symlink(),
        size: if entry.is_directory() {
            0
        } else {
            entry.size() as u64
        },
        modified: time(&entry),
    })
}

fn is_no_entry(line: &str) -> bool {
    line.trim().is_empty() || line.starts_with("total ")
}

impl Source for Ftp {
    fn home(&self) -> Result<String> {
        Ok(self.home.clone())
    }

    fn list(&self, dir: &str) -> Result<Listing> {
        check(dir)?;
        let read = async {
            // Into the folder first, because a server can take a name in LIST for an option.
            let read = async |connection: &mut Connection| {
                ftp!(connection, ftp => ftp.cwd(dir).await)?;
                if connection.has_facts {
                    let lines = ftp!(connection, ftp => ftp.mlsd(None).await)?;
                    return Ok((lines, true));
                }
                let lines = ftp!(connection, ftp => ftp.list(None).await)?;
                Ok((lines, false))
            };
            let (lines, has_facts) = self.on_connection(read).await?;
            let mut listing = Listing::default();
            for line in &lines {
                let item = if has_facts {
                    read_facts(line)
                } else {
                    read_line(line)
                };
                match item {
                    Some(item) if item.name == "." || item.name == ".." => {}
                    Some(item) => listing.add(item),
                    None if has_facts || is_no_entry(line) => {}
                    None => listing.left_out += 1,
                }
            }
            let links = listing.items.iter_mut().filter(|item| item.is_link);
            for link in links.take(LINKS) {
                let path = format!("{}/{}", dir.trim_end_matches('/'), link.name);
                link.is_dir = self.is_folder(&path).await;
            }
            Ok(listing)
        };
        block_on(patient(read, LONG, &mut |_| true))
    }

    fn look(&self, path: &str) -> Result<Option<Item>> {
        check(path)?;
        let (dir, name) = path.rsplit_once('/').unwrap_or_default();
        if name.is_empty() {
            return Ok(Some(Item {
                name: String::new(),
                is_dir: true,
                is_link: false,
                size: 0,
                modified: None,
            }));
        }
        let ask = async |connection: &mut Connection| {
            if !connection.has_facts {
                return Ok(None);
            }
            ftp!(connection, ftp => ftp.mlst(Some(path)).await).map(Some)
        };
        match block_on(timely(self.on_connection(ask))) {
            Ok(Some(line)) => {
                // Servers repeat the whole path, and the file is not called like that.
                let item = read_facts(&line);
                let item = item.ok_or_else(|| Error::other("the server gave no answer"))?;
                let name = name.to_string();
                return Ok(Some(Item { name, ..item }));
            }
            Err(Error::NotFound) => return Ok(None),
            // Some servers say "failed" for a missing file, so the folder has to tell.
            Ok(None) | Err(Error::Other(_)) => {}
            Err(error) => return Err(error),
        }
        let dir = if dir.is_empty() { "/" } else { dir };
        match self.list(dir) {
            Ok(listing) => Ok(listing.items.into_iter().find(|item| item.name == name)),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn read(&self, path: &str, to: &mut dyn Write, step: Step) -> Result<()> {
        check(path)?;
        block_on(async {
            let mut connection = patient(self.take(), 2 * PATIENCE, step).await?;
            // On any error the connection is dropped, and with it what is still on the way.
            ftp!(connection, ftp => {
                let open = async {
                    ftp.retr_as_stream(path).await.map_err(|error| describe_ftp(&error))
                };
                let mut data = patient(open, PATIENCE, step).await?;
                let mut part = vec![0; PART];
                loop {
                    let read = async { data.read(&mut part).await.map_err(|error| describe(&error)) };
                    let count = patient(read, PATIENCE, step).await?;
                    if count == 0 {
                        break;
                    }
                    to.write_all(&part[..count]).map_err(|error| local(&error))?;
                    go_on(step, count as u64)?;
                }
                let finish = async { data.finish().await.map_err(|error| describe_ftp(&error)) };
                patient(finish, PATIENCE, step).await?;
            });
            self.give_back(connection);
            Ok(())
        })
    }

    fn write(&self, path: &str, from: &mut dyn Read, _: u64, step: Step) -> Result<()> {
        check(path)?;
        block_on(async {
            let mut connection = patient(self.take(), 2 * PATIENCE, step).await?;
            ftp!(connection, ftp => {
                let open = async {
                    ftp.put_with_stream(path).await.map_err(|error| describe_ftp(&error))
                };
                let mut data = patient(open, PATIENCE, step).await?;
                let mut part = vec![0; PART];
                let sent = async {
                    loop {
                        let count = from.read(&mut part).map_err(|error| local(&error))?;
                        if count == 0 {
                            break Ok(());
                        }
                        let write = async {
                            data.write_all(&part[..count]).await.map_err(|error| describe(&error))
                        };
                        patient(write, PATIENCE, step).await?;
                        go_on(step, count as u64)?;
                    }
                }
                .await;
                if let Err(error) = sent {
                    // The server may write the file only now. Whoever removes it has to come later.
                    tokio::time::timeout(LAST_WORD, data.finish()).await.ok();
                    return Err(error);
                }
                let finish = async {
                    data.flush().await.map_err(|error| describe(&error))?;
                    data.finish().await.map_err(|error| describe_ftp(&error))
                };
                patient(finish, 2 * PATIENCE, step).await?;
            });
            self.give_back(connection);
            Ok(())
        })
    }

    fn rename(&self, from: &str, to: &str, _: Step) -> Result<()> {
        check(from)?;
        check(to)?;
        let rename =
            async |connection: &mut Connection| ftp!(connection, ftp => ftp.rename(from, to).await);
        block_on(timely(self.on_connection(rename)))
    }

    fn replace(&self, from: &str, to: &str) -> Result<()> {
        let mut go_on = |_| true;
        // Some servers replace and some refuse, so the old file waits under another name.
        let kept = format!("{from}.old");
        self.rename(to, &kept, &mut go_on)?;
        match self.rename(from, to, &mut go_on) {
            Ok(()) => {
                self.remove(&kept, false).ok();
                Ok(())
            }
            Err(error) => {
                self.rename(&kept, to, &mut go_on).ok();
                Err(error)
            }
        }
    }

    fn remove(&self, path: &str, is_dir: bool) -> Result<()> {
        check(path)?;
        let remove = async |connection: &mut Connection| ftp!(connection, ftp => if is_dir { ftp.rmdir(path).await } else { ftp.rm(path).await });
        block_on(timely(self.on_connection(remove)))
    }

    fn make_folder(&self, path: &str) -> Result<()> {
        check(path)?;
        let make =
            async |connection: &mut Connection| ftp!(connection, ftp => ftp.mkdir(path).await);
        block_on(timely(self.on_connection(make)))
    }
}

impl Drop for Ftp {
    fn drop(&mut self) {
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        for (mut connection, _) in idle.drain(..) {
            spawn(async move {
                let quit = async { ftp!(connection, ftp => ftp.quit().await) };
                tokio::time::timeout(Duration::from_secs(2), quit)
                    .await
                    .ok();
            });
        }
    }
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Sends and receives files with Magic Wormhole. Each transfer has its own thread.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use magic_wormhole::rendezvous::RendezvousError;
use magic_wormhole::transfer::{self, APP_CONFIG, TransferError};
use magic_wormhole::transit::{Abilities, DEFAULT_RELAY_SERVER, RelayHint};
use magic_wormhole::uri::WormholeTransferUri;
use magic_wormhole::{AppConfig, Code, MailboxConnection, Wormhole, WormholeError};
use smol::channel::{Receiver, Sender, unbounded};
use smol::future::FutureExt;
use smol::io::AsyncWrite;

use crate::settings;

const CODE_WORDS: usize = 2;
const SERVER_TIME: Duration = Duration::from_secs(30);
const PROGRESS_TIME: Duration = Duration::from_millis(100);
/// Leaves room for " (2)" and ".part" in the 255 bytes most file systems allow.
const MAX_NAME: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Sending: what will be sent.
    Prepared(Offer),
    Connecting,
    Code {
        code: String,
        /// `wormhole-transfer:` link for the QR code.
        uri: String,
    },
    /// The other device is there.
    Connected,
    /// Receiving: waits for `accept` or `decline`.
    Offer(Offer),
    /// The chosen folder cannot be used. The offer is still open.
    Refused(String),
    Progress {
        done: u64,
        total: u64,
    },
    /// The new file when receiving.
    Done(Option<PathBuf>),
    Failed(String),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub name: String,
    pub size: u64,
    /// Folders travel as one archive.
    pub is_archive: bool,
}

/// A running transfer. Dropping it stops the transfer.
pub struct Transfer {
    /// Closes when the thread has cleaned up.
    pub events: Receiver<Event>,
    answer: Sender<Option<PathBuf>>,
    cancel: Sender<()>,
}

impl Transfer {
    pub fn accept(&self, dir: PathBuf) {
        self.answer.try_send(Some(dir)).ok();
    }

    pub fn decline(&self) {
        self.answer.try_send(None).ok();
    }

    pub fn cancel(&self) {
        self.cancel.close();
    }
}

/// The side of the thread.
#[derive(Clone)]
pub struct Link {
    pub events: Sender<Event>,
    pub answer: Receiver<Option<PathBuf>>,
    pub cancel: Receiver<()>,
}

enum Stop {
    Cancelled,
    Failed(String),
}

impl From<WormholeError> for Stop {
    fn from(error: WormholeError) -> Self {
        Self::Failed(explain(&error.into()))
    }
}

impl From<TransferError> for Stop {
    fn from(error: TransferError) -> Self {
        Self::Failed(explain(&error))
    }
}

impl Link {
    fn send(&self, event: Event) {
        self.events.try_send(event).ok();
    }

    async fn cancelled(&self) {
        // Nothing is ever sent, so this ends when the channel closes.
        self.cancel.recv().await.ok();
    }

    async fn or_cancel<T>(&self, work: impl Future<Output = T>) -> Result<T, Stop> {
        let cancel = async {
            self.cancelled().await;
            Err(Stop::Cancelled)
        };
        cancel.or(async { Ok(work.await) }).await
    }

    /// Reports the progress a few times per second.
    fn progress(&self) -> impl FnMut(u64, u64) + 'static {
        let link = self.clone();
        let mut last: Option<Instant> = None;
        move |done, total| {
            if done == total || last.is_none_or(|last| last.elapsed() >= PROGRESS_TIME) {
                last = Some(Instant::now());
                link.send(Event::Progress { done, total });
            }
        }
    }
}

pub fn channels() -> (Transfer, Link) {
    let (events, events_out) = unbounded();
    let (answer, answer_out) = unbounded();
    let (cancel, cancel_out) = unbounded();
    let transfer = Transfer {
        events: events_out,
        answer,
        cancel,
    };
    let link = Link {
        events,
        answer: answer_out,
        cancel: cancel_out,
    };
    (transfer, link)
}

pub fn send(paths: Vec<PathBuf>, settings: &settings::Wormhole) -> Result<Transfer, String> {
    let servers = Servers::new(settings)?;
    start(move |link| run_send(paths, servers, link))
}

/// `code` is a wormhole code or a `wormhole-transfer:` link.
pub fn receive(code: &str, settings: &settings::Wormhole) -> Result<Transfer, String> {
    let servers = Servers::new(settings)?;
    let code = parse_code(code, settings)?;
    start(move |link| run_receive(code, servers, link))
}

fn start<F>(run: impl FnOnce(Link) -> F + Send + 'static) -> Result<Transfer, String>
where
    F: Future<Output = Result<Option<PathBuf>, Stop>>,
{
    let (transfer, link) = channels();
    thread::Builder::new()
        .name("wormhole".into())
        .spawn(move || {
            let end = smol::block_on(run(link.clone()));
            link.send(match end {
                Ok(path) => Event::Done(path),
                Err(Stop::Cancelled) => Event::Cancelled,
                Err(Stop::Failed(text)) => Event::Failed(text),
            });
        })
        .map_err(|error| format!("Cannot start the transfer: {error}"))?;
    Ok(transfer)
}

async fn run_send(
    paths: Vec<PathBuf>,
    servers: Servers,
    link: Link,
) -> Result<Option<PathBuf>, Stop> {
    let package = Package::new(&paths, &|| link.cancel.is_closed())?;
    let Offer { name, size, .. } = package.offer.clone();
    link.send(Event::Prepared(package.offer.clone()));
    link.send(Event::Connecting);
    let config = servers.config();
    let mailbox = link
        .or_cancel(in_time(MailboxConnection::create(config, CODE_WORDS)))
        .await??;
    let code = mailbox.code().clone();
    link.send(Event::Code {
        uri: servers.uri(code.clone()),
        code: code.to_string(),
    });
    let wormhole = link.or_cancel(Wormhole::connect(mailbox)).await??;
    link.send(Event::Connected);
    let mut reader = smol::Unblock::new(package.into_reader());
    transfer::send_file(
        wormhole,
        servers.relay,
        &mut reader,
        name,
        size,
        Abilities::ALL,
        |_| {},
        link.progress(),
        link.cancelled(),
    )
    .await?;
    // The crate reports a cancelled transfer as success.
    if link.cancel.is_closed() {
        return Err(Stop::Cancelled);
    }
    Ok(None)
}

async fn run_receive(code: Code, servers: Servers, link: Link) -> Result<Option<PathBuf>, Stop> {
    link.send(Event::Connecting);
    let config = servers.config();
    let mailbox = link
        .or_cancel(in_time(MailboxConnection::connect(config, code, false)))
        .await??;
    let wormhole = link.or_cancel(Wormhole::connect(mailbox)).await??;
    link.send(Event::Connected);
    let request = transfer::request_file(wormhole, servers.relay, Abilities::ALL, link.cancelled())
        .await?
        .ok_or(Stop::Cancelled)?;

    let name = clean_name(&request.file_name());
    let size = request.file_size();
    let lower = name.to_lowercase();
    link.send(Event::Offer(Offer {
        is_archive: lower.ends_with(".zip") || lower.ends_with(".tar"),
        name: name.clone(),
        size,
    }));

    let (dir, part, file) = loop {
        let Ok(Ok(Some(dir))) = link.or_cancel(link.answer.recv()).await else {
            // Tells the other side, but never waits long for it.
            let reject = async { request.reject().await.ok() };
            let limit = async {
                smol::Timer::after(Duration::from_secs(3)).await;
                None
            };
            reject.or(limit).await;
            return Err(Stop::Cancelled);
        };
        match check_space(&dir, size).and_then(|()| Part::new(&dir, &name)) {
            Ok((part, file)) => break (dir, part, file),
            Err(text) => link.send(Event::Refused(text)),
        }
    };

    let mut writer = Limited {
        file: smol::fs::File::from(file),
        left: size,
    };
    let cancel = async {
        link.cancelled().await;
        // At once: the app may be closing, and saying goodbye takes a while.
        fs::remove_file(&part.0).ok();
    };
    request
        .accept(|_| {}, link.progress(), &mut writer, cancel)
        .await?;
    if link.cancel.is_closed() {
        return Err(Stop::Cancelled);
    }
    drop(writer);
    let path = part
        .finish(&dir, &name)
        .map_err(|error| Stop::Failed(format!("Cannot save the file: {error}")))?;
    Ok(Some(path))
}

async fn in_time<T>(work: impl Future<Output = Result<T, WormholeError>>) -> Result<T, Stop> {
    let limit = async {
        smol::Timer::after(SERVER_TIME).await;
        Err(Stop::Failed("The mailbox server does not answer.".into()))
    };
    async { work.await.map_err(Stop::from) }.or(limit).await
}

/// Errors as text for people.
fn explain(error: &TransferError) -> String {
    use TransferError as T;
    match error {
        T::Wormhole(WormholeError::PakeFailed) => {
            "The code was wrong. Each code works once, so start again with a new one.".into()
        }
        T::Wormhole(WormholeError::UnclaimedNameplate(_)) => {
            "Nobody is sending with this code. Check it, or ask for a new one.".into()
        }
        T::Wormhole(WormholeError::ServerError(RendezvousError::IO(_))) => {
            "Cannot reach the mailbox server. Check the internet connection.".into()
        }
        T::Wormhole(WormholeError::ServerError(error)) => {
            format!("Problem with the mailbox server: {}", chain(error))
        }
        T::PeerError(text) if text.contains("rejected") => {
            "The other side declined the file.".into()
        }
        T::PeerError(text) if text.contains("cancelled") => {
            "The other side stopped the transfer.".into()
        }
        // Free text from the other side.
        T::PeerError(text) => {
            let text: String = printable(text).take(200).collect();
            format!("The other side reports a problem: {text}")
        }
        T::UnsupportedOffer => "The other side sends something that is not a file.".into(),
        T::TransitConnect(_) => "Cannot reach the other device for the transfer.".into(),
        T::Transit(_) => "The connection to the other device was lost.".into(),
        T::Checksum => "The file was damaged on its way.".into(),
        T::FileSize { .. } | T::FilesystemSkew => "A file changed while it was sent.".into(),
        T::IO(error) if error.kind() == io::ErrorKind::StorageFull => "The disk is full.".into(),
        T::IO(error) => error.to_string(),
        error => chain(error),
    }
}

fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(error) = source {
        text = format!("{text}: {error}");
        source = error.source();
    }
    text
}

// Servers and codes

struct Servers {
    /// None: the public server.
    mailbox: Option<String>,
    relay: Vec<RelayHint>,
}

impl Servers {
    fn new(settings: &settings::Wormhole) -> Result<Self, String> {
        let mailbox = settings.mailbox.as_deref().map(mailbox_url).transpose()?;
        let relay = relay_url(settings.relay.as_deref().unwrap_or(DEFAULT_RELAY_SERVER))?;
        Ok(Self { mailbox, relay })
    }

    fn config(&self) -> AppConfig<transfer::AppVersion> {
        match &self.mailbox {
            Some(url) => APP_CONFIG.rendezvous_url(url.clone().into()),
            None => APP_CONFIG,
        }
    }

    fn uri(&self, code: Code) -> String {
        let mut uri = WormholeTransferUri::new(code);
        uri.rendezvous_server = self.mailbox.as_ref().and_then(|url| url.parse().ok());
        uri.to_string()
    }
}

/// Accepts `host:port` and `ws://host:port/v1`.
pub fn mailbox_url(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.starts_with("wss://") {
        return Err("Mailbox servers with wss:// are not supported yet. Use ws://.".into());
    }
    let mut url = match text.split_once("://") {
        Some(("ws", _)) => text.to_string(),
        Some(_) => return Err("The mailbox server must start with ws://.".into()),
        None => format!("ws://{text}"),
    };
    let rest = url["ws://".len()..].trim_end_matches('/');
    if rest.is_empty() || rest.starts_with(['/', ':']) {
        return Err("The address of the mailbox server is not valid.".into());
    }
    if !rest.contains('/') {
        url = format!("ws://{rest}/v1");
    }
    url.parse()
        .ok()
        .and_then(|parsed| RelayHint::from_urls(None, [parsed]).ok())
        .ok_or("The address of the mailbox server is not valid.")?;
    Ok(url)
}

/// Accepts `host:port`, `tcp://host:port` and `tcp:host:port` of the `wormhole` command.
pub fn relay_url(text: &str) -> Result<Vec<RelayHint>, String> {
    let text = text.trim();
    let address = text
        .strip_prefix("tcp://")
        .or_else(|| text.strip_prefix("tcp:"))
        .unwrap_or(text);
    format!("tcp://{address}")
        .parse()
        .ok()
        .and_then(|url| RelayHint::from_urls(None, [url]).ok())
        .map(|hint| vec![hint])
        .ok_or_else(|| "The transit relay must look like relay.example.org:4001.".into())
}

/// Accepts a code, a link from a QR code, and the whole `wormhole receive` command.
pub fn parse_code(text: &str, settings: &settings::Wormhole) -> Result<Code, String> {
    let text = text.trim();
    if text.starts_with("wormhole-transfer:") {
        let uri: WormholeTransferUri = text
            .parse()
            .map_err(|_| "This wormhole link is not valid.".to_string())?;
        let ours = match &settings.mailbox {
            Some(mailbox) => mailbox_url(mailbox)?,
            None => APP_CONFIG.rendezvous_url.into_owned(),
        };
        // A link must not choose a server the user does not know about.
        if let Some(server) = uri.rendezvous_server
            && Some(&server) != ours.parse().ok().as_ref()
        {
            return Err(format!(
                "This link uses the mailbox server {server}. Add it in the settings first."
            ));
        }
        return Ok(uri.code);
    }
    let code = text.strip_prefix("wormhole receive").unwrap_or(text);
    // Spoken codes are often typed with spaces.
    let words: Vec<_> = code.split_whitespace().collect();
    words
        .join("-")
        .parse()
        .map_err(|_| "A code looks like 7-crossover-clockwork.".into())
}

// Sending

/// What is sent: one file as it is, or an archive that is built while it is sent.
struct Package {
    offer: Offer,
    items: VecDeque<Item>,
}

struct Item {
    source: PathBuf,
    /// Path in the archive. None: the plain file.
    name: Option<PathBuf>,
    kind: Kind,
    mode: u32,
    modified: u64,
}

enum Kind {
    File(u64),
    Folder,
    Link(PathBuf),
}

impl Package {
    fn new(paths: &[PathBuf], cancelled: &dyn Fn() -> bool) -> Result<Self, Stop> {
        let failed = |path: &Path, error: io::Error| {
            Stop::Failed(format!("Cannot read {}: {error}", path.display()))
        };
        let first = paths
            .first()
            .ok_or_else(|| Stop::Failed("There is nothing to send.".into()))?;
        let metadata = fs::metadata(first).map_err(|error| failed(first, error))?;
        if paths.len() == 1 && metadata.is_file() {
            File::open(first).map_err(|error| failed(first, error))?;
            let item = Item::new(first.clone(), None, Kind::File(metadata.len()), &metadata);
            let offer = Offer {
                name: file_name(first),
                size: metadata.len(),
                is_archive: false,
            };
            return Ok(Self {
                offer,
                items: [item].into(),
            });
        }

        let name = match paths {
            [folder] => file_name(folder),
            _ => first.parent().map_or("Files".into(), file_name),
        };
        let mut items = VecDeque::new();
        let mut used = Vec::new();
        // Last in, first out, so everything is added in reverse.
        let mut open = Vec::new();
        for path in paths {
            // Files from different folders can have the same name.
            let name = (1..)
                .map(|n| numbered(&file_name(path), n))
                .find(|name| !used.contains(name))
                .expect("endless");
            used.push(name.clone());
            // What the user picked is followed when it is a link, links further down are kept.
            let metadata = fs::metadata(path).map_err(|error| failed(path, error))?;
            open.push((path.clone(), PathBuf::from(name), metadata));
        }
        open.reverse();
        while let Some((path, name, metadata)) = open.pop() {
            if cancelled() {
                return Err(Stop::Cancelled);
            }
            let kind = if metadata.is_dir() {
                let mut children = fs::read_dir(&path)
                    .and_then(|dir| {
                        dir.map(|child| {
                            let child = child?;
                            let path = child.path();
                            let metadata = fs::symlink_metadata(&path)?;
                            Ok((path, name.join(child.file_name()), metadata))
                        })
                        .collect::<io::Result<Vec<_>>>()
                    })
                    .map_err(|error| failed(&path, error))?;
                children.sort_by(|a, b| b.1.cmp(&a.1));
                open.extend(children);
                Kind::Folder
            } else if metadata.is_symlink() {
                Kind::Link(fs::read_link(&path).map_err(|error| failed(&path, error))?)
            } else if metadata.is_file() {
                // Better now than in the middle of the transfer.
                File::open(&path).map_err(|error| failed(&path, error))?;
                Kind::File(metadata.len())
            } else {
                // Sockets and devices have no content.
                continue;
            };
            items.push_back(Item::new(path, Some(name), kind, &metadata));
        }
        let mut size = ARCHIVE_END;
        for item in &items {
            size += item.size().map_err(|error| failed(&item.source, error))?;
        }
        Ok(Self {
            offer: Offer {
                name: format!("{name}.tar"),
                size,
                is_archive: true,
            },
            items,
        })
    }

    fn into_reader(self) -> PackageReader {
        PackageReader {
            items: self.items,
            end: self.offer.is_archive,
            current: Box::new(io::empty()),
            left: 0,
            source: PathBuf::new(),
        }
    }
}

const BLOCK: u64 = 512;
/// Two empty blocks end a tar file.
const ARCHIVE_END: u64 = 2 * BLOCK;

impl Item {
    fn new(source: PathBuf, name: Option<PathBuf>, kind: Kind, metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let mode = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o777;
        #[cfg(not(unix))]
        let mode = if metadata.is_dir() { 0o755 } else { 0o644 };
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_secs());
        Self {
            source,
            name,
            kind,
            mode,
            modified,
        }
    }

    fn header(&self) -> io::Result<Vec<u8>> {
        let Some(name) = &self.name else {
            return Ok(Vec::new());
        };
        let mut header = tar::Header::new_gnu();
        header.set_mode(self.mode);
        header.set_mtime(self.modified);
        header.set_size(0);
        let mut archive = tar::Builder::new(Vec::new());
        match &self.kind {
            // Only the header. The content follows from the file.
            Kind::File(size) => {
                header.set_entry_type(tar::EntryType::Regular);
                header.set_size(*size);
                archive.append_data(&mut header, name, io::empty())?;
            }
            Kind::Folder => {
                header.set_entry_type(tar::EntryType::Directory);
                archive.append_data(&mut header, name, io::empty())?;
            }
            Kind::Link(target) => {
                header.set_entry_type(tar::EntryType::Symlink);
                archive.append_link(&mut header, name, target)?;
            }
        }
        Ok(archive.get_ref().clone())
    }

    fn content(&self) -> u64 {
        match self.kind {
            Kind::File(size) => size,
            _ => 0,
        }
    }

    /// Fills the last block of an archived file.
    fn padding(&self) -> u64 {
        match self.name {
            Some(_) => self.content().next_multiple_of(BLOCK) - self.content(),
            None => 0,
        }
    }

    fn size(&self) -> io::Result<u64> {
        Ok(self.header()?.len() as u64 + self.content() + self.padding())
    }

    fn open(&self) -> io::Result<Box<dyn Read + Send>> {
        let header = io::Cursor::new(self.header()?);
        Ok(match self.kind {
            Kind::File(size) => Box::new(
                header
                    .chain(File::open(&self.source)?.take(size))
                    .chain(io::repeat(0).take(self.padding())),
            ),
            _ => Box::new(header),
        })
    }
}

struct PackageReader {
    items: VecDeque<Item>,
    /// The end of the archive must still be written.
    end: bool,
    current: Box<dyn Read + Send>,
    /// What `current` must still give.
    left: u64,
    source: PathBuf,
}

impl Read for PackageReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        loop {
            let count = self.current.read(buffer)?;
            self.left = self.left.saturating_sub(count as u64);
            if count > 0 {
                return Ok(count);
            }
            if self.left > 0 {
                return Err(io::Error::other(format!(
                    "{} changed while it was sent.",
                    self.source.display()
                )));
            }
            if let Some(item) = self.items.pop_front() {
                let describe = |error: io::Error| {
                    let path = item.source.display();
                    io::Error::new(error.kind(), format!("Cannot read {path}: {error}"))
                };
                self.current = item.open().map_err(describe)?;
                self.left = item.size().map_err(describe)?;
                self.source = item.source;
            } else if std::mem::take(&mut self.end) {
                self.current = Box::new(io::repeat(0).take(ARCHIVE_END));
                self.left = ARCHIVE_END;
            } else {
                return Ok(0);
            }
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or("Files".into(), |name| name.to_string_lossy().into_owned())
}

// Receiving

/// Characters that can be shown without changing the text around them.
fn printable(text: &str) -> impl Iterator<Item = char> {
    text.chars().filter(|c| {
        !c.is_control()
            && !matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}')
    })
}

/// Makes a safe file name from what the other side sends.
pub fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = printable(last)
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c => c,
        })
        .collect();
    // Windows drops dots and spaces at the end, which also covers "." and "..".
    let name = name.trim_end_matches(['.', ' ']).trim_start();
    if name.is_empty() {
        return "Received file".into();
    }
    let device = name.split('.').next().unwrap_or_default().trim_end();
    let device = device.to_uppercase();
    let numbered = |prefix| {
        device.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    };
    let reserved = matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT");
    let name = if reserved {
        format!("_{name}")
    } else {
        name.to_string()
    };
    if name.len() <= MAX_NAME {
        return name;
    }
    let (stem, extension) = split_name(&name);
    let extension = if extension.len() <= 20 { extension } else { "" };
    let mut end = MAX_NAME - extension.len();
    end = end.min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", stem[..end].trim_end_matches(['.', ' ']))
}

/// Stem and extension with its dot. `.tar.gz` counts as one extension.
fn split_name(name: &str) -> (&str, &str) {
    let dot = |name: &str| name.rfind('.').filter(|&at| at > 0);
    let Some(mut at) = dot(name) else {
        return (name, "");
    };
    if let Some(before) = dot(&name[..at])
        && name[before..at].eq_ignore_ascii_case(".tar")
    {
        at = before;
    }
    name.split_at(at)
}

/// "photo.jpg", "photo (2).jpg", …
fn numbered(name: &str, n: usize) -> String {
    if n == 1 {
        return name.to_string();
    }
    let (stem, extension) = split_name(name);
    format!("{stem} ({n}){extension}")
}

/// Creates the first file that does not exist yet. Never opens an existing one.
fn create_free(dir: &Path, names: impl Iterator<Item = String>) -> io::Result<(PathBuf, File)> {
    for name in names {
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!("names never end")
}

/// The unfinished file. Removed unless `finish` was called.
struct Part(PathBuf);

impl Part {
    fn new(dir: &Path, name: &str) -> Result<(Self, File), String> {
        let names = (1..).map(|n| format!("{}.part", numbered(name, n)));
        let (path, file) = create_free(dir, names)
            .map_err(|error| format!("Cannot save in {}: {error}", dir.display()))?;
        Ok((Self(path), file))
    }

    fn finish(self, dir: &Path, name: &str) -> io::Result<PathBuf> {
        // A rename replaces what is there, so first take the name with an empty file.
        let (path, _) = create_free(dir, (1..).map(|n| numbered(name, n)))?;
        if let Err(error) = fs::rename(&self.0, &path) {
            fs::remove_file(&path).ok();
            return Err(error);
        }
        Ok(path)
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        fs::remove_file(&self.0).ok();
    }
}

/// Stops when more arrives than was announced. The crate does not check that.
struct Limited<W> {
    file: W,
    left: u64,
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Limited<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        if data.len() as u64 > self.left {
            return Poll::Ready(Err(io::Error::other(
                "The other side sent more than it announced.",
            )));
        }
        let written = std::task::ready!(Pin::new(&mut self.file).poll_write(cx, data))?;
        self.left -= written as u64;
        Poll::Ready(Ok(written))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.file).poll_flush(cx)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.file).poll_close(cx)
    }
}

fn check_space(dir: &Path, size: u64) -> Result<(), String> {
    match free_space(dir) {
        Some(free) if free < size => Err(format!(
            "Not enough space: the file needs {}, and {} are free.",
            crate::format::size(size),
            crate::format::size(free)
        )),
        // Unknown is fine. A full disk is noticed while writing.
        _ => Ok(()),
    }
}

pub fn free_space(dir: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    #[cfg(unix)]
    let same = {
        use std::os::unix::fs::MetadataExt;
        let device = fs::metadata(dir).ok()?.dev();
        move |mount: &Path| fs::metadata(mount).is_ok_and(|mount| mount.dev() == device)
    };
    #[cfg(not(unix))]
    let same = {
        let dir = std::path::absolute(dir).ok()?;
        move |mount: &Path| dir.starts_with(mount)
    };
    disks
        .iter()
        .filter(|disk| disk.total_space() > 0 && same(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| disk.available_space())
}

#[cfg(test)]
#[path = "wormhole_tests.rs"]
mod tests;

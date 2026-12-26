// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Small servers for tests. They only listen on 127.0.0.1, keep their files in a temporary
//! folder or in memory, and know one user with one password.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use russh::keys::{PrivateKey, ssh_key::LineEnding};
use russh::server::{Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status,
    StatusCode, Version,
};
use suppaftp::tokio_rustls::TlsAcceptor;
use suppaftp::tokio_rustls::rustls::{
    ServerConfig,
    crypto::ring,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;

pub const USER: &str = "tester";
pub const PASSWORD: &str = "right password";

/// Made for these tests and for nothing else.
pub const CERTIFICATE: &str = "\
-----BEGIN CERTIFICATE-----
MIIBczCCARmgAwIBAgIUflpdFk6q046ePrLNhdXQSwKZQIcwCgYIKoZIzj0EAwIw
FTETMBEGA1UEAwwKdXNyZm0gdGVzdDAgFw0yNjEyMjYyMDI4NDVaGA8yMTI2MTIw
MjIwMjg0NVowFTETMBEGA1UEAwwKdXNyZm0gdGVzdDBZMBMGByqGSM49AgEGCCqG
SM49AwEHA0IABBlMz+HnZ2ydeZPnlojpm5+P5bclRnGKzLIoeNxeFWCG0V/49NqY
Azm20cP/RR2HdJWybxfmKm4+M4WsQodMKH2jRTBDMB0GA1UdDgQWBBScIl6+V17X
dBbjjDvgXIWpnQ5tNDAUBgNVHREEDTALgglsb2NhbGhvc3QwDAYDVR0TAQH/BAIw
ADAKBggqhkjOPQQDAgNIADBFAiEAxONm1elFs3b1bjIWhs1wnpw/A51gD8+1MgAg
+vKXvzgCIGIm3jCMEzBQIscMhl0RBJHou9GlCeDIfBHdmnBJa4hB
-----END CERTIFICATE-----
";
const CERTIFICATE_KEY: &str = "\
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgvv1k47Z+cb1iO5k6
rB92ihbNpquTLVvvTyzhC9H3LlWhRANCAAQZTM/h52dsnXmT55aI6Zufj+W3JUZx
isyyKHjcXhVghtFf+PTamAM5ttHD/0Udh3SVsm8X5ipuPjOFrEKHTCh9
-----END PRIVATE KEY-----
";

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.worker_threads(2).enable_all().build().unwrap()
    })
}

/// A temporary folder that goes away with the test.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("usrfm-server-{}-{count}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    pub fn has(&self, name: &str) -> bool {
        fs::symlink_metadata(self.0.join(name)).is_ok()
    }

    /// Sorted names, also the hidden ones.
    pub fn names(&self, dir: &str) -> Vec<String> {
        let entries = fs::read_dir(self.0.join(dir)).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

/// Stands between usrfm and a server and can break the line.
pub struct Line {
    pub port: u16,
    is_cut: Arc<AtomicBool>,
    is_silent: Arc<AtomicBool>,
    /// Bytes until the line breaks by itself, once.
    pub fuse: Arc<Mutex<Option<usize>>>,
    pub connections: Arc<AtomicUsize>,
}

impl Line {
    pub fn to(port: u16) -> Self {
        let line = Self {
            port: 0,
            is_cut: Arc::default(),
            is_silent: Arc::default(),
            fuse: Arc::default(),
            connections: Arc::default(),
        };
        let listener = runtime()
            .block_on(TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let own = listener.local_addr().unwrap().port();
        let (cut, silent) = (line.is_cut.clone(), line.is_silent.clone());
        let (fuse, connections) = (line.fuse.clone(), line.connections.clone());
        runtime().spawn(async move {
            while let Ok((mut near, _)) = listener.accept().await {
                if cut.load(Ordering::Relaxed) {
                    continue;
                }
                connections.fetch_add(1, Ordering::Relaxed);
                let (cut, silent, fuse) = (cut.clone(), silent.clone(), fuse.clone());
                tokio::spawn(async move {
                    let Ok(mut far) = TcpStream::connect(("127.0.0.1", port)).await else {
                        return;
                    };
                    let (mut there, mut back) = (vec![0; 16384], vec![0; 16384]);
                    loop {
                        if cut.load(Ordering::Relaxed) {
                            return;
                        }
                        if silent.load(Ordering::Relaxed) {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                            continue;
                        }
                        let wait = Duration::from_millis(20);
                        let count = tokio::select! {
                            count = near.read(&mut there) => {
                                let count = count.unwrap_or(0);
                                if count == 0 || far.write_all(&there[..count]).await.is_err() {
                                    return;
                                }
                                count
                            }
                            count = far.read(&mut back) => {
                                let count = count.unwrap_or(0);
                                if count == 0 || near.write_all(&back[..count]).await.is_err() {
                                    return;
                                }
                                count
                            }
                            () = tokio::time::sleep(wait) => 0,
                        };
                        let mut fuse = fuse.lock().unwrap();
                        if let Some(left) = &mut *fuse {
                            if *left < count {
                                *fuse = None;
                                return;
                            }
                            *left -= count;
                        }
                    }
                });
            }
        });
        Self { port: own, ..line }
    }

    /// All connections end, and new ones too.
    pub fn cut(&self, cut: bool) {
        self.is_cut.store(cut, Ordering::Relaxed);
    }

    /// Nothing gets through, but nothing is closed.
    pub fn silence(&self, silent: bool) {
        self.is_silent.store(silent, Ordering::Relaxed);
    }

    pub fn break_after(&self, bytes: usize) {
        *self.fuse.lock().unwrap() = Some(bytes);
    }
}

// SFTP

#[derive(Clone)]
pub struct SshServer {
    pub root: PathBuf,
    /// What else the server claims to have in every folder.
    pub extra_names: Vec<Vec<u8>>,
    pub asks_questions: bool,
    pub knows_posix_rename: bool,
    pub accepted_key: Option<String>,
    pub host_key: PrivateKey,
}

/// A new key. Keys of the user are never touched.
pub fn new_key() -> PrivateKey {
    // The crate for random numbers is not one of ours, so the seed is made from the clock.
    let mut seed = [0; 32];
    fs::File::open("/dev/urandom")
        .and_then(|mut random| std::io::Read::read_exact(&mut random, &mut seed))
        .unwrap();
    let pair = russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&seed);
    PrivateKey::from(pair)
}

pub fn write_key(key: &PrivateKey, path: &Path) {
    fs::write(path, key.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
}

impl SshServer {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            extra_names: Vec::new(),
            asks_questions: false,
            knows_posix_rename: true,
            accepted_key: None,
            host_key: new_key(),
        }
    }

    /// Returns the port.
    pub fn start(self) -> u16 {
        let listener = runtime()
            .block_on(TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        self.start_on(listener);
        port
    }

    fn start_on(self, listener: TcpListener) {
        let mut config = russh::server::Config::default();
        config.auth_rejection_time = Duration::from_millis(1);
        config.auth_rejection_time_initial = Some(Duration::ZERO);
        config.keys = vec![self.host_key.clone()];
        let config = Arc::new(config);
        runtime().spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let user = SshUser {
                    server: self.clone(),
                    channels: HashMap::new(),
                };
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, stream, user).await {
                        session.await.ok();
                    }
                });
            }
        });
    }
}

struct SshUser {
    server: SshServer,
    channels: HashMap<ChannelId, Channel<Msg>>,
}

impl russh::server::Handler for SshUser {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        let fits = user == USER && password == PASSWORD && !self.server.asks_questions;
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey(
        &mut self,
        _: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let key = key.public_key.to_openssh().ok();
        let fits = key.is_some() && key == self.server.accepted_key;
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _: &str,
        response: Option<russh::server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if !self.server.asks_questions {
            return Ok(Auth::reject());
        }
        let Some(mut response) = response else {
            return Ok(Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![("Password: ".into(), false)].into(),
            });
        };
        let answer = response.next().unwrap_or_default();
        let fits = user == USER && answer[..] == *PASSWORD.as_bytes();
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        _: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let channel = self.channels.remove(&id).unwrap();
        session.channel_success(id)?;
        let files = SftpFiles {
            server: self.server.clone(),
            open: HashMap::new(),
            count: 0,
        };
        tokio::spawn(async move {
            russh_sftp::server::run(channel.into_stream(), files).await;
        });
        Ok(())
    }
}

struct SftpFiles {
    server: SshServer,
    open: HashMap<Vec<u8>, Open>,
    count: usize,
}

enum Open {
    File(fs::File),
    Folder(Vec<File>),
}

fn code(error: std::io::Error) -> StatusCode {
    match error.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        std::io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

fn done(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".into(),
        language_tag: "en".into(),
    }
}

impl SftpFiles {
    fn path(&self, path: &SftpString) -> PathBuf {
        let path = path.to_str().unwrap().trim_start_matches('/').to_string();
        self.server.root.join(path)
    }

    fn keep(&mut self, open: Open) -> SftpHandle {
        self.count += 1;
        let name = self.count.to_string();
        self.open.insert(name.clone().into_bytes(), open);
        SftpString::from(name).into()
    }

    fn file(&self, handle: &SftpHandle) -> Result<&fs::File, StatusCode> {
        match self.open.get(handle.as_bytes()) {
            Some(Open::File(file)) => Ok(file),
            _ => Err(StatusCode::BadMessage),
        }
    }

    fn set(&self, path: &Path, attrs: &FileAttributes) {
        use std::os::unix::fs::PermissionsExt;
        if let Some(rights) = attrs.permissions {
            let rights = fs::Permissions::from_mode(rights & 0o777);
            fs::set_permissions(path, rights).unwrap();
        }
    }
}

impl russh_sftp::server::Handler for SftpFiles {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _: u32, _: HashMap<String, String>) -> Result<Version, StatusCode> {
        let mut version = Version::new();
        if self.server.knows_posix_rename {
            let name = "posix-rename@openssh.com".to_string();
            version.extensions.insert(name, "1".into());
        }
        Ok(version)
    }

    async fn open(
        &mut self,
        id: u32,
        path: SftpString,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        let mut options = fs::OpenOptions::new();
        options
            .read(flags.contains(OpenFlags::READ))
            .write(flags.contains(OpenFlags::WRITE))
            .create(flags.contains(OpenFlags::CREATE))
            .truncate(flags.contains(OpenFlags::TRUNCATE))
            .create_new(flags.contains(OpenFlags::EXCLUDE));
        let file = options.open(self.path(&path)).map_err(code)?;
        let handle = self.keep(Open::File(file));
        Ok(Handle { id, handle })
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, StatusCode> {
        self.open.remove(handle.as_bytes());
        Ok(done(id))
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        let mut data = vec![0; len as usize];
        let count = self
            .file(&handle)?
            .read_at(&mut data, offset)
            .map_err(code)?;
        data.truncate(count);
        if count == 0 {
            return Err(StatusCode::Eof);
        }
        Ok(Data { id, data })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        let file = self.file(&handle)?;
        file.write_all_at(&data, offset).map_err(code)?;
        Ok(done(id))
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let meta = fs::symlink_metadata(self.path(&path)).map_err(code)?;
        let attrs = (&meta).into();
        Ok(Attrs { id, attrs })
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let meta = fs::metadata(self.path(&path)).map_err(code)?;
        let attrs = (&meta).into();
        Ok(Attrs { id, attrs })
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: SftpString,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        self.set(&self.path(&path), &attrs);
        Ok(done(id))
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, StatusCode> {
        let mut files = Vec::new();
        for entry in fs::read_dir(self.path(&path)).map_err(code)? {
            let entry = entry.map_err(code)?;
            let meta = entry.metadata().map_err(code)?;
            files.push(File::new(entry.file_name(), (&meta).into()));
        }
        for name in &self.server.extra_names {
            files.push(File::new(name.clone(), FileAttributes::dummy()));
        }
        let handle = self.keep(Open::Folder(files));
        Ok(Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, StatusCode> {
        let Some(Open::Folder(files)) = self.open.get_mut(handle.as_bytes()) else {
            return Err(StatusCode::BadMessage);
        };
        if files.is_empty() {
            return Err(StatusCode::Eof);
        }
        let files = files.drain(..files.len().min(100)).collect();
        Ok(Name { id, files })
    }

    async fn remove(&mut self, id: u32, path: SftpString) -> Result<Status, StatusCode> {
        fs::remove_file(self.path(&path)).map_err(code)?;
        Ok(done(id))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: SftpString,
        _: FileAttributes,
    ) -> Result<Status, StatusCode> {
        fs::create_dir(self.path(&path)).map_err(code)?;
        Ok(done(id))
    }

    async fn rmdir(&mut self, id: u32, path: SftpString) -> Result<Status, StatusCode> {
        fs::remove_dir(self.path(&path)).map_err(code)?;
        Ok(done(id))
    }

    async fn realpath(&mut self, id: u32, _: SftpString) -> Result<Name, StatusCode> {
        let files = vec![File::dummy("/home")];
        Ok(Name { id, files })
    }

    async fn rename(
        &mut self,
        id: u32,
        old: SftpString,
        new: SftpString,
    ) -> Result<Status, StatusCode> {
        let new = self.path(&new);
        if fs::symlink_metadata(&new).is_ok() {
            return Err(StatusCode::Failure);
        }
        fs::rename(self.path(&old), new).map_err(code)?;
        Ok(done(id))
    }

    async fn extended(
        &mut self,
        id: u32,
        request: String,
        data: Vec<u8>,
    ) -> Result<russh_sftp::protocol::Packet, StatusCode> {
        if request != "posix-rename@openssh.com" {
            return Err(StatusCode::OpUnsupported);
        }
        // Two texts, each behind its length.
        let mut rest = data.as_slice();
        let mut next = || {
            let (len, tail) = rest.split_at(4);
            let len = u32::from_be_bytes(len.try_into().unwrap()) as usize;
            let (text, tail) = tail.split_at(len);
            rest = tail;
            SftpString::from(text.to_vec())
        };
        let (old, new) = (next(), next());
        fs::rename(self.path(&old), self.path(&new)).map_err(code)?;
        Ok(russh_sftp::protocol::Packet::Status(done(id)))
    }
}

// FTP

#[derive(Clone)]
pub struct FtpServer {
    pub root: PathBuf,
    /// Knows MLSD and MLST.
    pub has_facts: bool,
    pub has_tls: bool,
    /// More lines at the end of every listing.
    pub extra_lines: Vec<String>,
    pub commands: Arc<Mutex<Vec<String>>>,
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

impl FtpServer {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            has_facts: true,
            has_tls: false,
            extra_lines: Vec::new(),
            commands: Arc::default(),
        }
    }

    pub fn start(self) -> u16 {
        let listener = runtime()
            .block_on(TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        runtime().spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let server = self.clone();
                tokio::spawn(async move {
                    server.serve(stream).await.ok();
                });
            }
        });
        port
    }

    fn path(&self, folder: &str, name: &str) -> (PathBuf, String) {
        let full = if name.starts_with('/') {
            name.to_string()
        } else {
            format!("{}/{name}", folder.trim_end_matches('/'))
        };
        (self.root.join(full.trim_start_matches('/')), full)
    }

    fn line(&self, name: &str, path: &Path, facts: bool) -> Option<String> {
        let link = fs::symlink_metadata(path).ok()?;
        let since = link.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
        let date = date(since.ok()?.as_secs());
        let size = link.len();
        if facts {
            let kind = if link.is_dir() {
                "dir"
            } else if link.is_symlink() {
                "OS.unix=slink:"
            } else {
                "file"
            };
            return Some(format!("type={kind};size={size};modify={date}; {name}"));
        }
        let kind = if link.is_dir() {
            'd'
        } else if link.is_symlink() {
            'l'
        } else {
            '-'
        };
        let end = if link.is_symlink() {
            " -> somewhere"
        } else {
            ""
        };
        Some(format!(
            "{kind}rw-r--r-- 1 user group {size} Jan 02 2024 {name}{end}"
        ))
    }

    async fn serve(self, stream: TcpStream) -> std::io::Result<()> {
        let mut control: BufReader<Box<dyn Io>> = BufReader::new(Box::new(stream));
        control.write_all(b"220 Test server\r\n").await?;
        let mut folder = "/home".to_string();
        let mut user = String::new();
        let mut is_in = false;
        let mut is_secret = false;
        let mut from = PathBuf::new();
        let mut data: Option<TcpListener> = None;
        loop {
            let mut line = String::new();
            if control.read_line(&mut line).await? == 0 {
                return Ok(());
            }
            let line = line.trim_end_matches(['\r', '\n']);
            let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
            let command = command.to_uppercase();
            self.commands.lock().unwrap().push(command.clone());
            let (path, full) = self.path(&folder, rest);
            let ok = |worked: std::io::Result<()>| match worked {
                Ok(()) => "250 Done".to_string(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    "550 No such file or directory".into()
                }
                Err(_) => "550 Failed".into(),
            };
            let reply = match command.as_str() {
                "AUTH" if self.has_tls => {
                    control.write_all(b"234 Go on\r\n").await?;
                    let stream = tls().accept(control.into_inner()).await?;
                    control = BufReader::new(Box::new(stream));
                    continue;
                }
                "PBSZ" => "200 Fine".into(),
                "PROT" => {
                    is_secret = rest == "P";
                    "200 Fine".into()
                }
                "USER" => {
                    user = rest.into();
                    "331 Password".into()
                }
                "PASS" => {
                    is_in = user == USER && rest == PASSWORD || user == "anonymous";
                    if is_in {
                        "230 Welcome".into()
                    } else {
                        "530 Wrong".to_string()
                    }
                }
                "QUIT" => "221 Bye".into(),
                _ if !is_in => "530 Sign in first".into(),
                "FEAT" if self.has_facts => "211-Features\r\n MLST type*;size*;\r\n211 End".into(),
                "TYPE" | "NOOP" => "200 Fine".into(),
                "PWD" => format!("257 \"{folder}\""),
                "CWD" if path.is_dir() => {
                    folder = full;
                    "250 Done".into()
                }
                "CWD" => "550 No such file or directory".into(),
                "PASV" => {
                    let listener = TcpListener::bind("127.0.0.1:0").await?;
                    let port = listener.local_addr()?.port();
                    data = Some(listener);
                    // A wrong address on purpose. Only the port counts.
                    format!("227 Go (10,99,99,99,{},{})", port / 256, port % 256)
                }
                "MLST" => match self.line(&full, &path, true) {
                    Some(line) => format!("250-Here\r\n {line}\r\n250 End"),
                    None => "550 No such file or directory".into(),
                },
                "DELE" => ok(fs::remove_file(path)),
                "RMD" => ok(fs::remove_dir(path)),
                "MKD" => match fs::create_dir(path) {
                    Ok(()) => format!("257 \"{full}\""),
                    Err(_) => "550 Failed".into(),
                },
                "RNFR" if fs::symlink_metadata(&path).is_ok() => {
                    from = path;
                    "350 And then".into()
                }
                "RNFR" => "550 No such file or directory".into(),
                "RNTO" => ok(fs::rename(&from, path)),
                "LIST" | "MLSD" | "RETR" | "STOR" => {
                    let Some(listener) = data.take() else {
                        control.write_all(b"425 No data\r\n").await?;
                        continue;
                    };
                    let source = match command.as_str() {
                        "RETR" => fs::read(&path),
                        "STOR" => Ok(Vec::new()),
                        _ => {
                            let dir = self.root.join(folder.trim_start_matches('/'));
                            let mut text = String::new();
                            for entry in fs::read_dir(&dir)?.flatten() {
                                let name = entry.file_name().into_string().unwrap();
                                let line = self.line(&name, &entry.path(), command == "MLSD");
                                text.push_str(&format!("{}\r\n", line.unwrap()));
                            }
                            for line in &self.extra_lines {
                                text.push_str(&format!("{line}\r\n"));
                            }
                            Ok(text.into_bytes())
                        }
                    };
                    let Ok(source) = source else {
                        control
                            .write_all(b"550 No such file or directory\r\n")
                            .await?;
                        continue;
                    };
                    control.write_all(b"150 Here it comes\r\n").await?;
                    let (stream, _) = listener.accept().await?;
                    let mut stream: Box<dyn Io> = if is_secret {
                        Box::new(tls().accept(stream).await?)
                    } else {
                        Box::new(stream)
                    };
                    if command == "STOR" {
                        let mut content = Vec::new();
                        stream.read_to_end(&mut content).await?;
                        // Like a busy server: the file is there later than the line is closed.
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        fs::write(&path, content)?;
                    } else {
                        stream.write_all(&source).await?;
                    }
                    stream.shutdown().await?;
                    drop(stream);
                    "226 Complete".into()
                }
                _ => "502 What".into(),
            };
            control.write_all(format!("{reply}\r\n").as_bytes()).await?;
        }
    }
}

fn tls() -> TlsAcceptor {
    static CONFIG: OnceLock<Arc<ServerConfig>> = OnceLock::new();
    #[expect(deprecated)]
    let provider = ring::default_provider;
    let config = CONFIG.get_or_init(|| {
        let certificate = CertificateDer::from_pem_slice(CERTIFICATE.as_bytes()).unwrap();
        let key = PrivateKeyDer::from_pem_slice(CERTIFICATE_KEY.as_bytes()).unwrap();
        let config = ServerConfig::builder_with_provider(Arc::new(provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key);
        Arc::new(config.unwrap())
    });
    config.clone().into()
}

/// `YYYYMMDDHHMMSS`
fn date(seconds: u64) -> String {
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    let (hour, minute) = (seconds / 3_600 % 24, seconds / 60 % 60);
    format!(
        "{year:04}{month:02}{date:02}{hour:02}{minute:02}{:02}",
        seconds % 60
    )
}

// S3

pub const BUCKET: &str = "bucket";
pub const ACCESS_KEY: &str = "test-key";

#[derive(Clone, Default)]
pub struct S3Server {
    pub files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    parts: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    pub page: Arc<AtomicUsize>,
    pub aborted: Arc<AtomicUsize>,
}

impl S3Server {
    pub fn start(&self) -> u16 {
        let listener = runtime()
            .block_on(TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = self.clone();
        runtime().spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let server = server.clone();
                tokio::spawn(async move {
                    server.serve(stream).await.ok();
                });
            }
        });
        port
    }

    pub fn put(&self, key: &str, content: impl Into<Vec<u8>>) {
        self.files
            .lock()
            .unwrap()
            .insert(key.into(), content.into());
    }

    pub fn keys(&self) -> Vec<String> {
        self.files.lock().unwrap().keys().cloned().collect()
    }

    async fn serve(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut stream = BufReader::new(stream);
        loop {
            let mut first = String::new();
            if stream.read_line(&mut first).await? == 0 {
                return Ok(());
            }
            let mut headers = HashMap::new();
            loop {
                let mut line = String::new();
                stream.read_line(&mut line).await?;
                let Some((name, value)) = line.trim_end().split_once(": ") else {
                    break;
                };
                headers.insert(name.to_lowercase(), value.to_string());
            }
            let length = headers.get("content-length");
            let length = length.map_or(0, |length| length.parse().unwrap());
            let mut body = vec![0; length];
            stream.read_exact(&mut body).await?;
            let mut words = first.split(' ');
            let (method, target) = (words.next().unwrap(), words.next().unwrap());
            let (status, reply) = self.answer(method, target, &headers, body);
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\netag: \"x\"\r\n\r\n",
                reply.len()
            );
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(&reply).await?;
        }
    }

    fn answer(
        &self,
        method: &str,
        target: &str,
        headers: &HashMap<String, String>,
        body: Vec<u8>,
    ) -> (u16, Vec<u8>) {
        let error = |status, code: &str| {
            let text =
                format!("<Error><Code>{code}</Code><AWSAccessKeyId>x</AWSAccessKeyId></Error>");
            (status, text.into_bytes())
        };
        let signed = headers.get("authorization").cloned().unwrap_or_default();
        if !signed.contains(&format!("Credential={ACCESS_KEY}/")) {
            return error(403, "InvalidAccessKeyId");
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let path = decode(path);
        let Some(key) = path.strip_prefix(&format!("/{BUCKET}")) else {
            return error(404, "NoSuchBucket");
        };
        let key = key.strip_prefix('/').unwrap_or(key).to_string();
        let query: HashMap<_, _> = query
            .split('&')
            .filter(|part| !part.is_empty())
            .map(|part| part.split_once('=').unwrap_or((part, "")))
            .map(|(name, value)| (decode(name), decode(&value.replace('+', " "))))
            .collect();
        let mut files = self.files.lock().unwrap();
        if let Some(upload) = query.get("uploadId") {
            let mut parts = self.parts.lock().unwrap();
            match method {
                "PUT" => {
                    let number: usize = query["partNumber"].parse().unwrap();
                    parts.insert(format!("{upload} {number:05}"), body);
                }
                "POST" => {
                    let content = parts.values().flatten().copied().collect();
                    parts.clear();
                    files.insert(key, content);
                    let text = "<CompleteMultipartUploadResult><Key>x</Key></CompleteMultipartUploadResult>";
                    return (200, text.into());
                }
                _ => {
                    self.aborted.fetch_add(1, Ordering::Relaxed);
                    parts.clear();
                    return (204, Vec::new());
                }
            }
            return (200, Vec::new());
        }
        match method {
            "POST" => {
                let text = format!(
                    "<InitiateMultipartUploadResult><Bucket>{BUCKET}</Bucket><Key>{}</Key>\
                     <UploadId>up</UploadId></InitiateMultipartUploadResult>",
                    escape(&key)
                );
                (200, text.into_bytes())
            }
            "PUT" => {
                let content = match headers.get("x-amz-copy-source") {
                    Some(source) => {
                        let source = decode(source);
                        let source = source.trim_start_matches('/');
                        let source = source.strip_prefix(&format!("{BUCKET}/")).unwrap();
                        match files.get(source) {
                            Some(content) => content.clone(),
                            None => return error(404, "NoSuchKey"),
                        }
                    }
                    None => body,
                };
                files.insert(key, content);
                let text = "<CopyObjectResult><ETag>x</ETag></CopyObjectResult>";
                (200, text.into())
            }
            "DELETE" => {
                files.remove(&key);
                (204, Vec::new())
            }
            _ if !key.is_empty() => match files.get(&key) {
                Some(content) => (200, content.clone()),
                None => error(404, "NoSuchKey"),
            },
            _ => (200, self.page(&files, &query).into_bytes()),
        }
    }

    fn page(&self, files: &BTreeMap<String, Vec<u8>>, query: &HashMap<String, String>) -> String {
        let prefix = query.get("prefix").cloned().unwrap_or_default();
        let after = query.get("continuation-token").cloned().unwrap_or_default();
        let most = query
            .get("max-keys")
            .map_or(1000, |most| most.parse().unwrap());
        let most = match self.page.load(Ordering::Relaxed) {
            0 => most,
            page => page.min(most),
        };
        let mut found = BTreeMap::new();
        for (key, content) in files.iter().filter(|(key, _)| key.starts_with(&prefix)) {
            let rest = &key[prefix.len()..];
            match rest.find('/') {
                Some(end) if query.contains_key("delimiter") => {
                    found.insert(format!("{prefix}{}", &rest[..=end]), None);
                }
                _ => {
                    found.insert(key.clone(), Some(content.len()));
                }
            }
        }
        let mut found = found.into_iter().filter(|(key, _)| *key > after).peekable();
        let mut text = format!("<ListBucketResult><Name>{BUCKET}</Name>");
        let mut last = String::new();
        // Real storage writes the files first, too.
        let mut folders = String::new();
        for (key, size) in found.by_ref().take(most) {
            let name = escape(&key);
            match size {
                Some(size) => text.push_str(&format!(
                    "<Contents><Key>{name}</Key><Size>{size}</Size>\
                     <LastModified>2024-01-02T03:04:05.000Z</LastModified></Contents>"
                )),
                None => folders.push_str(&format!(
                    "<CommonPrefixes><Prefix>{name}</Prefix></CommonPrefixes>"
                )),
            }
            last = key;
        }
        text.push_str(&folders);
        let more = found.peek().is_some();
        text.push_str(&format!("<IsTruncated>{more}</IsTruncated>"));
        if more {
            let next = escape(&last);
            text.push_str(&format!(
                "<NextContinuationToken>{next}</NextContinuationToken>"
            ));
        }
        text.push_str("</ListBucketResult>");
        text
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte == b'%' {
            let hex = std::str::from_utf8(&rest[..2]).unwrap();
            bytes.push(u8::from_str_radix(hex, 16).unwrap());
            rest = &rest[2..];
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).unwrap()
}

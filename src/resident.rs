// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Keeps usrfm ready after its last window, so the next one opens at once.
//!
//! Most of a start goes into the graphics driver. A usrfm that is already running has done that,
//! so a new one only asks it for a window and ends. They talk through a socket in the folder that
//! the system keeps for the user while they are logged in. Nobody else can open it.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, UNIX_EPOCH};
use std::{env, fs, thread};

use gpui::{App, AsyncApp, Global};
use serde::{Deserialize, Serialize};

use crate::explorer::Page;
use crate::paths::Paths;
use crate::{report, root, settings, window};

/// The new usrfm starts by itself when the other one takes longer.
const PATIENCE: Duration = Duration::from_millis(1500);
/// How often one without a window looks if it can still be reached.
const LOOK_AGAIN: Duration = Duration::from_secs(60);
const YES: &[u8] = b"yes";

/// What the new usrfm was asked to open. Paths can be any bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Request {
    build: String,
    page: Option<Target>,
    select: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Target {
    Computer,
    Settings,
    Folder(Vec<u8>),
    /// On a server.
    Remote(Vec<u8>),
}

struct Resident {
    socket: PathBuf,
    /// Another usrfm can put its own socket at the same place.
    inode: u64,
    /// A newer usrfm was started, so this one ends with its last window.
    outdated: bool,
}

impl Global for Resident {}

enum Message {
    Open(Request, UnixStream),
    Outdated,
}

/// Changes with every installed build. Read before an update can replace the file.
static BUILD: LazyLock<String> = LazyLock::new(|| {
    let program = env::current_exe().and_then(|path| Ok((path.metadata()?.modified()?, path)));
    let program = program.map(|(time, path)| {
        let time = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        format!("{} {}", path.display(), time.as_nanos())
    });
    format!("{} {}", report::version(), program.unwrap_or_default())
});

/// One for each screen and settings file. None: there is no private folder for it.
fn socket() -> Option<PathBuf> {
    if root::is_root() || env::var_os("WAYLAND_SOCKET").is_some() {
        return None;
    }
    let mut key = Paths::of_user()?.settings.into_os_string();
    for name in ["WAYLAND_DISPLAY", "DISPLAY"] {
        key.push("\n");
        key.push(env::var_os(name).unwrap_or_default());
    }
    let key = crc32fast::hash(key.as_bytes());
    let dir = dirs::runtime_dir().filter(|dir| dir.is_dir())?;
    Some(dir.join(format!("usrfm-{key:08x}.sock")))
}

/// Lets a running usrfm open the window. False: this one has to do it.
pub fn hand_over(page: Option<&Page>, select: Option<&Path>) -> bool {
    LazyLock::force(&BUILD);
    let bytes = |path: &Path| path.as_os_str().as_bytes().to_vec();
    let request = Request {
        build: BUILD.clone(),
        page: page.map(|page| match page {
            Page::Computer => Target::Computer,
            Page::Settings => Target::Settings,
            Page::Folder(path) => Target::Folder(bytes(path)),
            Page::Remote(address) => Target::Remote(bytes(address)),
        }),
        select: select.map(bytes),
    };
    socket().is_some_and(|socket| ask(&socket, &request).unwrap_or(false))
}

pub fn is_running() -> bool {
    socket().is_some_and(|socket| UnixStream::connect(socket).is_ok())
}

fn ask(socket: &Path, request: &Request) -> io::Result<bool> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.write_all(&serde_json::to_vec(request)?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(answer == YES)
}

/// Listens for others from now on.
pub fn listen(cx: &mut App) {
    let Some(socket) = socket() else {
        return;
    };
    // Nobody answered there before, so it is a leftover or belongs to an older build.
    fs::remove_file(&socket).ok();
    let listener = UnixListener::bind(&socket).and_then(|listener| {
        let inode = fs::symlink_metadata(&socket)?.ino();
        Ok((listener, inode))
    });
    let (listener, inode) = match listener {
        Ok(listener) => listener,
        Err(error) => return eprintln!("usrfm: cannot listen for other windows: {error}"),
    };
    cx.set_global(Resident {
        socket,
        inode,
        outdated: false,
    });
    cx.on_app_quit(|cx| {
        if is_ours(cx) {
            fs::remove_file(&cx.global::<Resident>().socket).ok();
        }
        async {}
    })
    .detach();
    let (sender, messages) = smol::channel::unbounded();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let message = match read(&stream) {
                Ok(request) if request.build == *BUILD => Message::Open(request, stream),
                Ok(_) => Message::Outdated,
                Err(_) => continue,
            };
            if sender.send_blocking(message).is_err() {
                return;
            }
        }
    });
    cx.spawn(async move |cx| {
        while let Ok(message) = messages.recv().await {
            cx.update(|cx| match message {
                Message::Open(request, mut stream) => {
                    let (page, select) = request.targets();
                    window::open_window_with(page, select, cx);
                    cx.activate(true);
                    stream.write_all(YES).ok();
                }
                Message::Outdated => {
                    cx.global_mut::<Resident>().outdated = true;
                    window::drop_waiting(cx);
                    if !window::is_any_open(cx) {
                        cx.quit();
                    }
                }
            });
        }
    })
    .detach();
}

fn read(stream: &UnixStream) -> io::Result<Request> {
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut text = Vec::new();
    stream.take(1 << 16).read_to_end(&mut text)?;
    Ok(serde_json::from_slice(&text)?)
}

impl Request {
    fn targets(self) -> (Option<Page>, Option<PathBuf>) {
        let path = |bytes| PathBuf::from(OsString::from_vec(bytes));
        let page = self.page.map(|page| match page {
            Target::Computer => Page::Computer,
            Target::Settings => Page::Settings,
            Target::Folder(bytes) => Page::Folder(path(bytes)),
            Target::Remote(bytes) => Page::Remote(path(bytes)),
        });
        (page, self.select.map(path))
    }
}

/// Others can ask this usrfm for windows, and the user wants that.
pub fn is_wanted(cx: &App) -> bool {
    let settings = || {
        Paths::of_user()
            .and_then(|paths| settings::load(&paths.settings).ok())
            .unwrap_or_default()
    };
    is_reachable(cx) && settings().start.keep_ready
}

/// After the last window. False: usrfm should end now.
pub fn stay(cx: &mut App) -> bool {
    if !is_wanted(cx) {
        return false;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(LOOK_AGAIN).await;
            let done = cx.update(|cx| {
                let has_windows = window::is_any_open(cx);
                if !has_windows && !is_reachable(cx) {
                    cx.quit();
                }
                has_windows
            });
            if done {
                return;
            }
        }
    })
    .detach();
    true
}

fn is_reachable(cx: &App) -> bool {
    is_ours(cx) && !cx.global::<Resident>().outdated
}

/// The socket is still the one this usrfm made.
fn is_ours(cx: &App) -> bool {
    cx.try_global::<Resident>().is_some_and(|resident| {
        let socket = fs::symlink_metadata(&resident.socket);
        socket.is_ok_and(|socket| socket.ino() == resident.inode)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        Request {
            build: "1".into(),
            page: Some(Target::Folder(b"/a\xff b".to_vec())),
            select: Some(b"/a\xff b/c".to_vec()),
        }
    }

    #[test]
    fn passes_on_any_path() {
        let text = serde_json::to_vec(&request()).unwrap();
        let read: Request = serde_json::from_slice(&text).unwrap();
        let path = |bytes: &[u8]| PathBuf::from(OsString::from_vec(bytes.to_vec()));
        let expected = (
            Some(Page::Folder(path(b"/a\xff b"))),
            Some(path(b"/a\xff b/c")),
        );
        assert_eq!(read.targets(), expected);
    }

    #[test]
    fn asks_through_the_socket() {
        let dir = env::temp_dir().join(format!("usrfm-resident-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("socket");
        assert!(ask(&socket, &request()).is_err());
        let listener = UnixListener::bind(&socket).unwrap();
        let other = thread::spawn(move || {
            for answer in [YES, b""] {
                let (mut stream, _) = listener.accept().unwrap();
                assert_eq!(read(&stream).unwrap(), request());
                stream.write_all(answer).unwrap();
            }
        });
        assert!(ask(&socket, &request()).unwrap());
        // It ended or did not want to.
        assert!(!ask(&socket, &request()).unwrap());
        other.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}

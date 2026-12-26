// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Unpacks RAR files with 7-Zip or WinRAR, if one of them is installed. The format is not
//! free, so usrfm cannot read it alone.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::names::{file_name, shown};
use super::{Link, Secret, Stop};

/// How often the program is asked whether it is done.
const WAIT: Duration = Duration::from_millis(50);
const MAX_LIST: u64 = 256 * 1024 * 1024;
/// WinRAR ends with this after a wrong password.
const WRONG_PASSWORD: i32 = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    SevenZip,
    Unrar,
}

/// A program that can read the archive, and what it says is in there.
pub struct Program {
    kind: Kind,
    path: PathBuf,
    archive: PathBuf,
    pub names: Vec<OsString>,
    pub size: Option<u64>,
}

fn installed() -> Vec<(Kind, PathBuf)> {
    let known = [
        (Kind::SevenZip, "7z"),
        (Kind::SevenZip, "7zz"),
        (Kind::Unrar, "unrar"),
    ];
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if cfg!(windows) {
        for root in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(root) = std::env::var_os(root).map(PathBuf::from) {
                dirs.extend([root.join("7-Zip"), root.join("WinRAR")]);
            }
        }
    }
    // A relative folder would mean the open one, which can hold anything.
    dirs.retain(|dir| dir.is_absolute());
    let find = |(kind, name): (Kind, &str)| {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let path = dirs.iter().map(|dir| dir.join(&name)).find(|p| p.is_file());
        path.map(|path| (kind, path))
    };
    known.into_iter().filter_map(find).collect()
}

/// Finds a program that can list the content. Not every 7-Zip can read RAR.
pub fn find(archive: &Path, password: Option<&Secret>, link: &Link) -> Result<Program, Stop> {
    let archive = std::path::absolute(archive).unwrap_or_else(|_| archive.into());
    let mut problem = "To extract RAR files, install 7-Zip or WinRAR (unrar).".to_string();
    for (kind, path) in installed() {
        let mut program = Program {
            kind,
            path,
            archive: archive.clone(),
            names: Vec::new(),
            size: None,
        };
        let mut output = Vec::new();
        let result = program.run(program.list_args(), password, link, |data| {
            if (output.len() as u64) < MAX_LIST {
                output.extend_from_slice(data);
            }
        });
        match result {
            Ok(()) => {
                match kind {
                    Kind::SevenZip => program.read_7z(&output),
                    Kind::Unrar => program.names = lines(&output).map(os_name).collect(),
                }
                return Ok(program);
            }
            Err(Stop::Failed(error)) => problem = error,
            Err(stop) => return Err(stop),
        }
    }
    Err(Stop::Failed(problem))
}

impl Program {
    fn list_args(&self) -> Vec<OsString> {
        let args: &[&str] = match self.kind {
            Kind::SevenZip => &["l", "-slt", "-ba", "-sccUTF-8", "--"],
            Kind::Unrar => &["lb", "--"],
        };
        let args = args.iter().map(OsString::from);
        args.chain([self.archive.clone().into()]).collect()
    }

    fn extract_args(&self, dir: &Path) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        match self.kind {
            Kind::SevenZip => {
                // Without links, with the progress on the output.
                args.extend(["x", "-y", "-snl-", "-bso0", "-bsp1", "-sccUTF-8"].map(Into::into));
                let mut target = OsString::from("-o");
                target.push(dir);
                args.extend([target, "--".into(), self.archive.clone().into()]);
            }
            Kind::Unrar => {
                args.extend(["x", "-y", "-ol-", "--"].map(Into::into));
                // The separator at the end says that it is a folder.
                args.extend([self.archive.clone().into(), dir.join("").into()]);
            }
        }
        args
    }

    fn read_7z(&mut self, output: &[u8]) {
        let mut size = 0u64;
        for line in lines(output) {
            if let Some(name) = line.strip_prefix(b"Path = ") {
                self.names.push(os_name(name));
            } else if let Some(number) = line.strip_prefix(b"Size = ") {
                let number = std::str::from_utf8(number).unwrap_or("");
                size = size.saturating_add(number.parse().unwrap_or(0));
            }
        }
        self.size = Some(size);
    }

    /// `progress` gets a part from 0 to 1 and a file name, if there is one.
    pub fn extract(
        &self,
        dir: &Path,
        password: Option<&Secret>,
        link: &mut Link,
        mut progress: impl FnMut(&mut Link, f64, &str),
    ) -> Result<(), Stop> {
        let mut part = 0.;
        let name = file_name(&self.archive);
        let (sender, percents) = mpsc::channel();
        let args = self.extract_args(dir);
        // Only the last lines matter, so reading and showing are apart.
        let result = thread::scope(|scope| {
            let quiet = Link {
                events: link.events.clone(),
                answers: link.answers.clone(),
                cancel: link.cancel.clone(),
                last: None,
            };
            let work = scope.spawn(move || {
                self.run(args, password, &quiet, |data| {
                    if let Some(percent) = last_percent(data) {
                        sender.send(percent).ok();
                    }
                })
            });
            while let Ok(percent) = percents.recv() {
                part = f64::max(part, percent);
                progress(link, part, &name);
            }
            work.join()
        });
        result.unwrap_or_else(|_| Stop::failed("The other program could not be watched."))
    }

    /// Runs the program without a shell. The password goes through a pipe, because everyone
    /// on this computer can see the arguments of a program.
    fn run(
        &self,
        args: Vec<OsString>,
        password: Option<&Secret>,
        link: &Link,
        mut output: impl FnMut(&[u8]),
    ) -> Result<(), Stop> {
        let program = shown(&file_name(&self.path));
        let failed = |error: io::Error| Stop::io(format!("run {program}"), &error);
        let mut command = Command::new(&self.path);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // No console window.
            std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        }
        let mut child = Running(command.spawn().map_err(failed)?);
        if let Some(mut input) = child.0.stdin.take()
            && let Some(password) = password
        {
            // It may not want one and be gone already.
            writeln!(input, "{}", password.text()).ok();
        }
        let (sender, data) = mpsc::channel();
        let out = child.0.stdout.take().map(|pipe| read(pipe, sender));
        let (sender, problems) = mpsc::channel();
        let err = child.0.stderr.take().map(|pipe| read(pipe, sender));
        let mut text = Vec::new();
        let status = loop {
            link.check()?;
            match data.recv_timeout(WAIT) {
                Ok(data) => {
                    // Both write problems here and there.
                    if text.len() < 64 * 1024 {
                        text.extend_from_slice(&data);
                    }
                    output(&data);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if let Some(status) = child.0.try_wait().map_err(failed)? {
                        break status;
                    }
                    thread::sleep(WAIT);
                }
            }
        };
        for reader in [out, err].into_iter().flatten() {
            reader.join().ok();
        }
        if status.success() {
            return Ok(());
        }
        let errors: Vec<u8> = problems.try_iter().flatten().collect();
        let text = [errors, text].concat();
        let text = String::from_utf8_lossy(&text).to_lowercase();
        // 7-Zip breaks off when it asks for a password and gets none.
        let asked = text.contains("password") || text.contains("break signaled");
        if status.code() == Some(WRONG_PASSWORD) || asked {
            return Err(Stop::Password(password.is_some()));
        }
        let name = shown(&file_name(&self.archive));
        Stop::failed(format!("{program} cannot read {name}. It may be damaged."))
    }
}

/// Ends the program when nobody waits for it any more.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

fn read(mut pipe: impl Read + Send + 'static, to: mpsc::Sender<Vec<u8>>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buffer = [0; 8192];
        while let Ok(count @ 1..) = pipe.read(&mut buffer) {
            if to.send(buffer[..count].to_vec()).is_err() {
                break;
            }
        }
    })
}

/// `42` of the last "42%" as 0.42.
fn last_percent(output: &[u8]) -> Option<f64> {
    let end = output.iter().rposition(|byte| *byte == b'%')?;
    let before = &output[..end];
    let digits = before
        .iter()
        .rev()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let digits = std::str::from_utf8(&before[end - digits..]).ok()?;
    let percent: f64 = digits.parse().ok()?;
    Some((percent / 100.).min(1.))
}

fn lines(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output
        .split(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| !line.is_empty())
}

#[cfg(unix)]
fn os_name(name: &[u8]) -> OsString {
    std::os::unix::ffi::OsStringExt::from_vec(name.to_vec())
}

#[cfg(not(unix))]
fn os_name(name: &[u8]) -> OsString {
    String::from_utf8_lossy(name).into_owned().into()
}

#[cfg(test)]
pub fn test_program(kind_7z: bool, path: &std::ffi::OsStr, archive: &Path) -> Program {
    Program {
        kind: if kind_7z { Kind::SevenZip } else { Kind::Unrar },
        path: path.into(),
        archive: archive.into(),
        names: Vec::new(),
        size: None,
    }
}

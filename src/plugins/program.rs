// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Runs the program of one plugin and talks to it. All of this happens in threads of its own, so
//! a program that hangs never holds up a window.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use smol::channel;

/// Counts up when plugins have to change.
pub const PROTOCOL: u64 = 1;
const LOG_LINES: usize = 200;
const LOG_LINE: u64 = 1000;
/// How often to look whether a program without work is still there.
const LOOK: Duration = Duration::from_secs(1);
/// How long a program may take to end by itself.
const GRACE: Duration = Duration::from_millis(1000);

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub start: Duration,
    pub action: Duration,
    pub columns: Duration,
    pub preview: Duration,
    /// Without a request for this long, the program ends.
    pub idle: Duration,
    /// Bytes in one line.
    pub message: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(10),
            action: Duration::from_secs(10 * 60),
            columns: Duration::from_secs(10),
            preview: Duration::from_secs(20),
            idle: Duration::from_secs(5 * 60),
            message: 4 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// The program answered with an error, and is fine.
    Refused(String),
    /// Ended by the user or by usrfm.
    Stopped,
    /// The program broke and can be started again.
    Failed(String),
    /// Starting it again would not help.
    Hopeless(String),
}

impl Problem {
    pub fn text(&self) -> &str {
        match self {
            Self::Refused(text) | Self::Failed(text) | Self::Hopeless(text) => text,
            Self::Stopped => "It was stopped",
        }
    }
}

pub type Answer = Result<Value, Problem>;

pub struct Job {
    pub method: &'static str,
    pub params: Value,
    pub limit: Duration,
    pub answer: channel::Sender<Answer>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The last lines a plugin wrote to stderr, and what usrfm did with it.
#[derive(Clone)]
pub struct Log {
    lines: Arc<Mutex<VecDeque<String>>>,
    /// Hears that there is something new.
    changed: channel::Sender<()>,
}

impl Log {
    pub fn new(changed: channel::Sender<()>) -> Self {
        Self {
            lines: Arc::default(),
            changed,
        }
    }

    pub fn add(&self, line: &str) {
        let mut lines = locked(&self.lines);
        if lines.len() == LOG_LINES {
            lines.pop_front();
        }
        let line = line.trim_end().replace('\t', "    ");
        lines.push_back(line.chars().filter(|c| !c.is_control()).collect());
        self.changed.try_send(()).ok();
    }

    pub fn last(&self, count: usize) -> Vec<String> {
        let lines = locked(&self.lines);
        let skipped = lines.len().saturating_sub(count);
        lines.iter().skip(skipped).cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        locked(&self.lines).is_empty()
    }
}

enum Output {
    Line(Vec<u8>),
    TooLong,
    Ended,
}

/// Ends the program from another thread.
#[derive(Clone, Default)]
pub struct Handle(Arc<Mutex<Control>>);

#[derive(Default)]
struct Control {
    /// None once the system may give the number to another program.
    running: Option<(u32, SyncSender<Output>)>,
    stopped: bool,
    closed: bool,
}

impl Control {
    fn kill(&self) {
        if let Some((pid, output)) = &self.running {
            kill_all(*pid);
            // Something else can still hold the pipe open.
            output.try_send(Output::Ended).ok();
        }
    }
}

impl Handle {
    /// Ends what runs now. The next request starts the program again.
    pub fn stop(&self) {
        let mut control = locked(&self.0);
        control.stopped = true;
        control.kill();
    }

    /// Ends the program for good.
    pub fn close(&self) {
        let mut control = locked(&self.0);
        control.stopped = true;
        control.closed = true;
        control.kill();
    }

    pub fn is_running(&self) -> bool {
        locked(&self.0).running.is_some()
    }

    #[cfg(test)]
    pub fn pid(&self) -> Option<u32> {
        locked(&self.0).running.as_ref().map(|(pid, _)| *pid)
    }
}

/// The program and everything it started.
#[cfg(unix)]
fn kill_all(pid: u32) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    const SIGKILL: i32 = 9;
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: takes only numbers. The program is the first of its own group, and its number
        // is not used again before `wait`, which happens after this.
        unsafe { kill(-pid, SIGKILL) };
    }
}

#[cfg(windows)]
fn kill_all(pid: u32) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new("taskkill");
    command.args(["/T", "/F", "/PID", &pid.to_string()]);
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command.status().ok();
}

/// Works on one job after the other until `jobs` is closed. Starts the program when it is needed.
pub fn work(
    command: &[String],
    dir: &Path,
    jobs: &Receiver<Job>,
    handle: &Handle,
    log: &Log,
    limits: &Limits,
) {
    let mut program: Option<Program> = None;
    let mut last = Instant::now();
    loop {
        let job = if program.is_some() {
            jobs.recv_timeout(limits.idle.min(LOOK))
        } else {
            jobs.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let job = match job {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => {
                match program.as_ref().map(Program::is_waiting) {
                    Some(Ok(false)) => {
                        log.add("usrfm: it ended by itself");
                        program = None;
                    }
                    Some(Err(problem)) => {
                        log.add(&format!("usrfm: {}", problem.text()));
                        program = None;
                    }
                    _ if last.elapsed() < limits.idle => {}
                    _ => {
                        if let Some(program) = program.take() {
                            log.add("usrfm: ended after a while without work");
                            program.end(GRACE);
                        }
                    }
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        {
            let mut control = locked(&handle.0);
            if control.closed {
                job.answer.try_send(Err(Problem::Stopped)).ok();
                continue;
            }
            control.stopped = false;
        }
        let mut ready = program.as_ref().map_or(Ok(false), Program::is_waiting);
        // One that ended after its last answer is just started again.
        if ready == Ok(false) {
            // The old one goes first.
            drop(program.take());
            ready = Program::start(command, dir, handle, log, limits).map(|new| {
                program = Some(new);
                true
            });
        }
        let mut answer = match (ready, &mut program) {
            (Ok(_), Some(program)) => program.ask(job.method, &job.params, job.limit),
            (Err(problem), _) => Err(problem),
            (Ok(_), None) => continue,
        };
        if matches!(
            answer,
            Err(Problem::Failed(_) | Problem::Hopeless(_) | Problem::Stopped)
        ) {
            program = None;
            if locked(&handle.0).stopped {
                answer = Err(Problem::Stopped);
            }
        }
        if let Err(problem) = &answer {
            log.add(&format!("usrfm: {}", problem.text()));
        }
        job.answer.try_send(answer).ok();
        last = Instant::now();
    }
    // Dropping the program ends it.
}

struct Program {
    child: Child,
    input: Option<Sender<Vec<u8>>>,
    output: Receiver<Output>,
    handle: Handle,
    message: usize,
    count: u64,
}

impl Program {
    fn start(
        command: &[String],
        dir: &Path,
        handle: &Handle,
        log: &Log,
        limits: &Limits,
    ) -> Result<Self, Problem> {
        let (name, args) = command.split_first().expect("checked when it was read");
        let program = program_path(name, dir);
        let mut command = Command::new(&program);
        command
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|error| Problem::Hopeless(start_problem(name, &program, dir, &error)))?;
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        // Room for a few lines. A program that writes more than it was asked for has to wait.
        let (lines, output) = mpsc::sync_channel(4);
        let (input, data) = mpsc::channel::<Vec<u8>>();
        {
            let mut control = locked(&handle.0);
            control.running = Some((child.id(), lines.clone()));
            // Switched off while it started.
            if control.closed || control.stopped {
                control.kill();
            }
        }
        // From here on, dropping it cleans up.
        let mut program = Self {
            child,
            input: Some(input),
            output,
            handle: handle.clone(),
            message: limits.message,
            count: 0,
        };
        let max = limits.message;
        let log = log.clone();
        let threads = [
            spawn("plugin input", move || {
                let Some(mut stdin) = stdin else { return };
                for line in data {
                    if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                        break;
                    }
                }
            }),
            spawn("plugin output", move || {
                if let Some(stdout) = stdout {
                    read_lines(stdout, max, &lines);
                }
            }),
            spawn("plugin log", move || {
                if let Some(stderr) = stderr {
                    read_log(stderr, &log);
                }
            }),
        ];
        if let Some(error) = threads.into_iter().find_map(Result::err) {
            return Err(Problem::Failed(format!("Cannot start: {error}")));
        }
        let version = crate::report::release();
        let hello = json!({ "protocol": PROTOCOL, "usrfm": version });
        let hello = program.ask("hello", &hello, limits.start)?;
        match hello.get("protocol").and_then(Value::as_u64) {
            Some(PROTOCOL) => Ok(program),
            Some(other) => Err(Problem::Hopeless(format!(
                "It speaks version {other} of the protocol, and this usrfm speaks version {PROTOCOL}"
            ))),
            None => Err(Problem::Hopeless(
                "It did not name its protocol version in the answer to “hello”".into(),
            )),
        }
    }

    /// Whether it is ready for a request, or has ended by itself.
    fn is_waiting(&self) -> Result<bool, Problem> {
        match self.output.try_recv() {
            Err(TryRecvError::Empty) => Ok(true),
            Ok(Output::Ended) | Err(TryRecvError::Disconnected) => Ok(false),
            Ok(Output::Line(line)) => Err(Problem::Failed(format!(
                "It wrote something without being asked: {}",
                shorten(&line)
            ))),
            Ok(Output::TooLong) => Err(Problem::Failed(
                "It wrote too much without being asked".into(),
            )),
        }
    }

    fn ask(&mut self, method: &str, params: &Value, limit: Duration) -> Answer {
        self.count += 1;
        let request = json!({ "id": self.count, "method": method, "params": params });
        let mut line = request.to_string().into_bytes();
        line.push(b'\n');
        let end = Instant::now() + limit;
        let failed = |text: String| Err(Problem::Failed(text));
        if self
            .input
            .as_ref()
            .is_none_or(|input| input.send(line).is_err())
        {
            return failed("It does not read its input".into());
        }
        let left = end.saturating_duration_since(Instant::now());
        let line = match self.output.recv_timeout(left) {
            Ok(Output::Line(line)) => line,
            Ok(Output::TooLong) => {
                let size = crate::format::size(self.message as u64);
                return failed(format!("An answer was longer than {size}"));
            }
            Ok(Output::Ended) | Err(RecvTimeoutError::Disconnected) => {
                return failed(self.how_it_ended());
            }
            Err(RecvTimeoutError::Timeout) => {
                let seconds = limit.as_secs_f32();
                return failed(format!("It did not answer “{method}” in {seconds} seconds"));
            }
        };
        #[derive(Deserialize)]
        struct Message {
            id: u64,
            #[serde(default)]
            result: Value,
            error: Option<String>,
        }
        match serde_json::from_slice::<Message>(&line) {
            Err(_) => failed(format!("This is not an answer: {}", shorten(&line))),
            Ok(message) if message.id != self.count => failed(format!(
                "It answered request {} instead of {}",
                message.id, self.count
            )),
            Ok(Message {
                error: Some(error), ..
            }) => Err(Problem::Refused(error.chars().take(500).collect())),
            Ok(message) => Ok(message.result),
        }
    }

    fn how_it_ended(&mut self) -> String {
        // The output closes a moment before the program is gone.
        thread::sleep(Duration::from_millis(100));
        let status = self.reap();
        match status.ok().and_then(|status| status.code()) {
            Some(code) => format!("It ended without an answer (exit code {code})"),
            None => "It ended without an answer".into(),
        }
    }

    /// Ends whatever is left of it and lets the system forget it.
    fn reap(&mut self) -> io::Result<std::process::ExitStatus> {
        {
            let mut control = locked(&self.handle.0);
            if let Some((pid, _)) = control.running.take() {
                kill_all(pid);
            }
        }
        self.child.wait()
    }

    /// Closes its input and gives it a moment to end by itself.
    fn end(mut self, grace: Duration) {
        self.input = None;
        let end = Instant::now() + grace;
        while let Ok(Output::Line(_)) = self
            .output
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {}
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.reap().ok();
    }
}

/// The start of a line, for a message.
fn shorten(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line);
    let clean = |c: char| if c.is_control() { ' ' } else { c };
    let mut short: String = text.trim().chars().take(80).map(clean).collect();
    if text.trim().chars().nth(80).is_some() {
        short.push('…');
    }
    short
}

fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let thread = thread::Builder::new().name(name.into());
    thread.spawn(run).map(drop)
}

/// A path like `./run.sh` means a file of the plugin. Anything else is an installed program.
fn program_path(name: &str, dir: &Path) -> PathBuf {
    if name.contains('/') || (cfg!(windows) && name.contains('\\')) {
        dir.join(name.strip_prefix("./").unwrap_or(name))
    } else {
        name.into()
    }
}

fn start_problem(name: &str, program: &Path, dir: &Path, error: &io::Error) -> String {
    let own = program.starts_with(dir);
    match error.kind() {
        io::ErrorKind::NotFound if own && program.exists() => {
            format!("Cannot start {name}: the program named in its first line is not installed")
        }
        io::ErrorKind::NotFound if own => format!("Cannot start {name}: the file is missing"),
        io::ErrorKind::NotFound => format!("Cannot start {name}: it is not installed"),
        io::ErrorKind::PermissionDenied if own => {
            format!("Cannot start {name}: the file is not marked as a program (chmod +x)")
        }
        _ => format!("Cannot start {name}: {error}"),
    }
}

fn read_lines(output: impl Read, max: usize, lines: &SyncSender<Output>) {
    let mut output = BufReader::new(output);
    loop {
        let mut line = Vec::new();
        let read = output
            .by_ref()
            .take(max as u64 + 1)
            .read_until(b'\n', &mut line);
        let next = match read {
            Ok(0) | Err(_) => Output::Ended,
            Ok(_) if line.ends_with(b"\n") => {
                if line.trim_ascii().is_empty() {
                    continue;
                }
                Output::Line(line)
            }
            Ok(_) if line.len() > max => Output::TooLong,
            // The last line has no end, so it is not complete.
            Ok(_) => Output::Ended,
        };
        let is_last = !matches!(next, Output::Line(_));
        if lines.send(next).is_err() || is_last {
            return;
        }
    }
}

fn read_log(output: impl Read, log: &Log) {
    let mut output = BufReader::new(output);
    loop {
        let mut line = Vec::new();
        let read = output.by_ref().take(LOG_LINE).read_until(b'\n', &mut line);
        match read {
            Ok(0) | Err(_) => return,
            Ok(_) => log.add(&String::from_utf8_lossy(&line)),
        }
    }
}

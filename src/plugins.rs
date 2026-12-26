// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Plugins: programs of other people that add actions, columns and previews. `docs/plugins.md`
//! describes them. All windows share the running programs.

mod columns;
mod manifest;
mod program;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, KeyBinding};
use serde::Deserialize;
use serde_json::Value;
use smol::channel::{self, Receiver, Sender};

pub use columns::{Answer as ColumnAnswer, ColumnInfo, PluginColumn, Values};
pub use manifest::{Action, Found, Plugin};
pub use program::{Answer, Limits, Problem};
use program::{Handle, Job, Log};

use crate::keymap;
use crate::parts;
use crate::paths::Paths;
use crate::settings::Keymap;

/// Rows in one question about a column.
pub const BATCH: usize = 100;
/// A plugin that breaks this often is switched off until usrfm starts again.
const MAX_FAILURES: usize = 3;
/// Older failures do not count.
const FORGIVEN: Duration = Duration::from_secs(10 * 60);
/// Requests of one plugin that wait.
const MAX_WAITING: usize = 50;
/// Folders for the pictures of previews. The newest one is on screen.
const KEPT_FOLDERS: u64 = 4;
/// Left behind by a usrfm that crashed.
const OLD_FOLDER: Duration = Duration::from_secs(24 * 60 * 60);

/// Runs an action of a plugin with its key.
#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = usrfm, no_json)]
pub struct RunPlugin {
    pub plugin: String,
    pub action: String,
}

// What the plugins that are on add

thread_local! {
    // Like the theme: the interface runs on one thread and asks for this everywhere.
    static ACTIVE: RefCell<Rc<Vec<Plugin>>> = RefCell::default();
}

/// The plugins that are on, by name of their folder.
pub fn active() -> Rc<Vec<Plugin>> {
    ACTIVE.with_borrow(Rc::clone)
}

/// The columns of the parts and plugins that are on.
pub fn columns() -> Vec<PluginColumn> {
    let plugins = active();
    let columns = plugins.iter().flat_map(|plugin| &plugin.columns).copied();
    let all = parts::columns().chain(columns);
    all.map(|info| info.column).collect()
}

/// None while the plugin is missing or off.
pub fn column(column: PluginColumn) -> Option<ColumnInfo> {
    let plugins = active();
    let columns = plugins.iter().flat_map(|plugin| &plugin.columns).copied();
    let mut all = parts::columns().chain(columns);
    all.find(|info| info.column == column)
}

/// How the keymap calls an action.
pub fn command_id(plugin: &Plugin, action: &Action) -> String {
    format!("{}/{}", plugin.id, action.id)
}

/// The keys of an action, without those that something else has already.
pub fn keys(keymap: &Keymap, plugin: &Plugin, action: &Action) -> Vec<String> {
    let own = keymap.keys.get(&command_id(plugin, action)).cloned();
    let mut keys = own.unwrap_or_else(|| action.key.iter().cloned().collect());
    keys.retain(|key| keymap::is_free(keymap, key));
    keys
}

/// Adds the keys of the plugins to those of usrfm.
pub fn bind_keys(keymap: &Keymap, cx: &mut App) {
    let mut bindings: Vec<KeyBinding> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    for plugin in active().iter() {
        for action in &plugin.actions {
            for key in keys(keymap, plugin, action) {
                // The first plugin keeps a key that two want.
                if taken.iter().any(|other| keymap::same(other, &key)) {
                    continue;
                }
                let run = RunPlugin {
                    plugin: plugin.id.clone(),
                    action: action.id.clone(),
                };
                bindings.extend(keymap::plugin_bindings(&key, &run, cx));
                taken.push(key);
            }
        }
    }
    cx.bind_keys(bindings);
}

// Answers to actions

/// What an action wants usrfm to do.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wishes {
    pub message: Option<String>,
    pub open: Option<PathBuf>,
    pub select: Vec<PathBuf>,
    pub refresh: bool,
    pub ask: Option<Question>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub text: String,
    /// Already in the text field.
    #[serde(default)]
    pub value: String,
    /// With choices there is no text field.
    #[serde(default)]
    pub choices: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnValues {
    values: Vec<Option<ColumnAnswer>>,
}

/// The answer to `preview`.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub struct PreviewAnswer {
    pub text: Option<String>,
    /// A file extension, for the colors.
    pub language: Option<String>,
    pub markdown: Option<String>,
    pub image: Option<PathBuf>,
}

/// Reads an answer. No answer at all counts as an empty one.
pub fn read_answer<T: for<'a> Deserialize<'a>>(value: Value) -> Result<T, Problem> {
    let value = if value.is_null() {
        Value::Object(Default::default())
    } else {
        value
    };
    serde_json::from_value(value)
        .map_err(|error| Problem::Refused(format!("Its answer does not fit: {error}")))
}

/// The values of `count` rows.
pub fn read_values(value: Value, count: usize) -> Result<Vec<Option<ColumnAnswer>>, Problem> {
    let values = read_answer::<ColumnValues>(value)?.values;
    if values.len() == count {
        return Ok(values);
    }
    Err(Problem::Refused(format!(
        "It sent {} values for {count} files",
        values.len()
    )))
}

/// Paths as they are sent. JSON only has Unicode, and a name that is changed a little would be
/// another file, so the others are not sent at all.
pub fn as_text(path: &Path) -> Option<&str> {
    path.to_str()
}

// The programs

/// What comes first when a plugin is busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Action,
    Preview,
    Column,
}

impl Kind {
    fn method(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::Preview => "preview",
            Self::Column => "column",
        }
    }
}

/// A request that waits for its answer. Dropping `answer` takes it back.
pub struct Request {
    pub id: usize,
    pub answer: Receiver<Answer>,
}

struct Waiting {
    id: usize,
    kind: Kind,
    params: Value,
    answer: Sender<Answer>,
}

/// One plugin that was used.
struct Runner {
    jobs: mpsc::Sender<Job>,
    handle: Handle,
    waiting: Vec<Waiting>,
    /// Id of the request that the program works on.
    working: Option<usize>,
    /// Tells old answers from those of a program that was started after a reload.
    version: usize,
}

#[derive(Default)]
struct Failures {
    times: Vec<Instant>,
    last: Option<String>,
    gave_up: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Off,
    /// Starts when it is needed.
    Ready,
    Running,
    /// Works, but the last time something went wrong.
    Trouble(String),
    /// Off until it is loaded again.
    GaveUp(String),
}

pub enum Event {
    /// Other plugins are on, or they add something else.
    Changed,
    /// A plugin was switched off after too many problems.
    GaveUp(String),
}

pub struct Plugins {
    dir: Option<PathBuf>,
    /// For the pictures of previews. Only of this usrfm.
    pictures: Option<PathBuf>,
    pub found: Vec<Found>,
    /// The plugin folder was read.
    pub is_loaded: bool,
    /// Why the plugin folder cannot be read.
    pub error: Option<String>,
    on: Vec<String>,
    runners: HashMap<String, Runner>,
    failures: HashMap<String, Failures>,
    logs: HashMap<String, Log>,
    log_changed: Sender<()>,
    pub values: Rc<RefCell<Values>>,
    pub limits: Limits,
    count: usize,
    /// Folders made for pictures.
    folders: u64,
    /// Counts up with every read of the folder.
    read: usize,
}

impl EventEmitter<Event> for Plugins {}

struct Shared(Entity<Plugins>);

impl Global for Shared {}

impl Plugins {
    /// The one of this app.
    pub fn of(paths: Option<&Paths>, cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let dir = paths.map(|paths| paths.settings.with_file_name("plugins"));
        let cache = paths.map(|paths| paths.cache.join("plugins"));
        let new = cx.new(|cx| Self::new(dir, cache, cx));
        cx.set_global(Shared(new.clone()));
        new
    }

    fn new(dir: Option<PathBuf>, cache: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        ACTIVE.take();
        cx.on_app_quit(|this, _| {
            this.end_all();
            async {}
        })
        .detach();
        let (log_changed, changes) = channel::bounded(1);
        cx.spawn(async move |this, cx| {
            while changes.recv().await.is_ok() {
                // Programs can write a lot.
                let pause = Duration::from_millis(100);
                cx.background_executor().timer(pause).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        })
        .detach();
        if let Some(cache) = cache.clone() {
            cx.background_spawn(async move { remove_old(&cache) })
                .detach();
        }
        let pictures = cache.map(|cache| cache.join(uuid::Uuid::now_v7().simple().to_string()));
        Self {
            dir,
            pictures,
            found: Vec::new(),
            is_loaded: false,
            error: None,
            on: Vec::new(),
            runners: HashMap::new(),
            failures: HashMap::new(),
            logs: HashMap::new(),
            log_changed,
            values: Rc::default(),
            limits: Limits::default(),
            count: 0,
            folders: 0,
            read: 0,
        }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Reads the plugin folder. What did not change goes on running.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.dir.clone() else { return };
        self.read += 1;
        let read = self.read;
        let found = cx.background_spawn(async move { manifest::find(&dir) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                if this.read != read {
                    return;
                }
                let (found, error) = match found {
                    Ok(found) => (found, None),
                    Err(error) => (
                        Vec::new(),
                        Some(format!("Cannot read the plugin folder: {error}")),
                    ),
                };
                if this.is_loaded && this.found == found && this.error == error {
                    return;
                }
                this.is_loaded = true;
                this.error = error;
                for old in std::mem::replace(&mut this.found, found) {
                    if !this.found.contains(&old) {
                        this.forget(&old.id);
                    }
                }
                this.activate(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Starts over with everything, after a plugin was changed or repaired.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        for found in self.found.clone() {
            self.forget(&found.id);
        }
        self.look(cx);
        cx.notify();
    }

    fn forget(&mut self, id: &str) {
        self.end(id);
        self.failures.remove(id);
        self.logs.remove(id);
        self.values.borrow_mut().forget_plugin(id);
    }

    /// Which plugins the settings switch on.
    pub fn set_on(&mut self, on: &[String], cx: &mut Context<Self>) {
        if self.on == on {
            return;
        }
        let old = std::mem::replace(&mut self.on, on.to_vec());
        // Switching it off and on again is another try.
        for id in old.iter().filter(|id| !on.contains(id)) {
            self.forget(id);
        }
        self.activate(cx);
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        let plugins = self
            .found
            .iter()
            .filter_map(|found| found.plugin.as_ref().ok());
        let active: Vec<_> = plugins
            .filter(|plugin| self.on.contains(&plugin.id))
            .cloned()
            .collect();
        ACTIVE.set(Rc::new(active));
        cx.emit(Event::Changed);
        cx.notify();
    }

    pub fn is_on(&self, id: &str) -> bool {
        self.on.iter().any(|on| on == id)
    }

    /// It is on and did not give up.
    pub fn is_ready(&self, id: &str) -> bool {
        self.is_on(id)
            && !self
                .failures
                .get(id)
                .is_some_and(|failures| failures.gave_up)
    }

    pub fn state(&self, id: &str) -> State {
        if !self.is_on(id) {
            return State::Off;
        }
        let failures = self.failures.get(id);
        match failures.and_then(|failures| Some((failures.gave_up, failures.last.clone()?))) {
            Some((true, text)) => State::GaveUp(text),
            Some((false, text)) => State::Trouble(text),
            None if self.runners.get(id).is_some_and(|r| r.handle.is_running()) => State::Running,
            None => State::Ready,
        }
    }

    pub fn log(&self, id: &str) -> Vec<String> {
        self.logs
            .get(id)
            .map(|log| log.last(50))
            .unwrap_or_default()
    }

    pub fn has_log(&self, id: &str) -> bool {
        self.logs.get(id).is_some_and(|log| !log.is_empty())
    }

    /// Sends a request when the plugin has time for it. None when it cannot be used.
    pub fn ask(
        &mut self,
        id: &str,
        kind: Kind,
        params: Value,
        cx: &mut Context<Self>,
    ) -> Option<Request> {
        if !self.is_ready(id) {
            return None;
        }
        if !self.runners.contains_key(id) {
            self.start(id)?;
        }
        self.count += 1;
        let request = self.count;
        let runner = self.runners.get_mut(id)?;
        runner.waiting.retain(|waiting| !waiting.answer.is_closed());
        if runner.waiting.len() >= MAX_WAITING {
            return None;
        }
        let (send, answer) = channel::bounded(1);
        let place = runner.waiting.partition_point(|other| other.kind <= kind);
        let waiting = Waiting {
            id: request,
            kind,
            params,
            answer: send,
        };
        runner.waiting.insert(place, waiting);
        self.next(id, cx);
        Some(Request {
            id: request,
            answer,
        })
    }

    /// The thread for a plugin. The program itself starts with the first request.
    fn start(&mut self, id: &str) -> Option<()> {
        let plugin = active().iter().find(|plugin| plugin.id == id)?.clone();
        let log = self
            .logs
            .entry(id.into())
            .or_insert_with(|| Log::new(self.log_changed.clone()))
            .clone();
        let (jobs, work) = mpsc::channel();
        let (handle, limits) = (Handle::default(), self.limits);
        let thread = std::thread::Builder::new().name(format!("plugin {id}"));
        let ends = handle.clone();
        thread
            .spawn(move || {
                program::work(&plugin.command, &plugin.dir, &work, &ends, &log, &limits);
            })
            .ok()?;
        self.count += 1;
        let runner = Runner {
            jobs,
            handle,
            waiting: Vec::new(),
            working: None,
            version: self.count,
        };
        self.runners.insert(id.into(), runner);
        Some(())
    }

    /// One request after the other, so a plugin can be a simple loop.
    fn next(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(runner) = self.runners.get_mut(id) else {
            return;
        };
        if runner.working.is_some() {
            return;
        }
        runner.waiting.retain(|waiting| !waiting.answer.is_closed());
        if runner.waiting.is_empty() {
            return;
        }
        let waiting = runner.waiting.remove(0);
        let (send, answer) = channel::bounded(1);
        let job = Job {
            method: waiting.kind.method(),
            params: waiting.params,
            limit: match waiting.kind {
                Kind::Action => self.limits.action,
                Kind::Preview => self.limits.preview,
                Kind::Column => self.limits.columns,
            },
            answer: send,
        };
        runner.working = Some(waiting.id);
        let version = runner.version;
        // When this fails, `answer` is closed, too.
        runner.jobs.send(job).ok();
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let result = answer.recv().await.unwrap_or(Err(Problem::Stopped));
            let known = this.update(cx, |this, cx| this.finish(&id, version, &result, cx));
            if known.is_ok() {
                waiting.answer.try_send(result).ok();
            }
        })
        .detach();
        cx.notify();
    }

    fn finish(&mut self, id: &str, version: usize, result: &Answer, cx: &mut Context<Self>) {
        let current = self.runners.get_mut(id).filter(|r| r.version == version);
        // Switched off or loaded again in the meantime.
        let Some(runner) = current else { return };
        runner.working = None;
        cx.notify();
        let failures = self.failures.entry(id.into()).or_default();
        match result {
            Ok(_) => {
                // It works again.
                failures.last = None;
            }
            Err(Problem::Refused(_) | Problem::Stopped) => {}
            Err(Problem::Failed(text) | Problem::Hopeless(text)) => {
                let now = Instant::now();
                failures.times.retain(|time| now - *time < FORGIVEN);
                failures.times.push(now);
                failures.last = Some(text.clone());
                if matches!(result, Err(Problem::Hopeless(_)))
                    || failures.times.len() >= MAX_FAILURES
                {
                    failures.gave_up = true;
                    let name = self.name(id);
                    let text = format!("The plugin {name} was switched off for now. {text}.");
                    self.end(id);
                    cx.emit(Event::GaveUp(text));
                    return;
                }
            }
        }
        self.next(id, cx);
    }

    /// Notes that an answer did not fit, for the author of the plugin.
    pub fn note(&mut self, id: &str, problem: &Problem) {
        if let Some(log) = self.logs.get(id) {
            log.add(&format!("usrfm: {}", problem.text()));
        }
    }

    pub fn name(&self, id: &str) -> String {
        let found = self.found.iter().find(|found| found.id == id);
        let plugin = found.and_then(|found| found.plugin.as_ref().ok());
        plugin.map_or_else(|| id.into(), |plugin| plugin.name.clone())
    }

    /// Takes a request back, and ends the program if it already works on it.
    pub fn stop(&mut self, id: &str, request: usize) {
        if let Some(runner) = self.runners.get_mut(id) {
            runner.waiting.retain(|waiting| waiting.id != request);
            if runner.working == Some(request) {
                runner.handle.stop();
            }
        }
    }

    fn end(&mut self, id: &str) {
        // Without the sender of its jobs, the thread ends too.
        if let Some(runner) = self.runners.remove(id) {
            runner.handle.close();
        }
    }

    fn end_all(&mut self) {
        for (_, runner) in self.runners.drain() {
            runner.handle.close();
        }
        if let Some(pictures) = &self.pictures {
            fs::remove_dir_all(pictures).ok();
        }
    }

    /// A new folder for the picture of one preview. Must be created.
    pub fn picture_folder(&mut self) -> Option<PictureFolder> {
        let base = self.pictures.clone()?;
        self.folders += 1;
        Some(PictureFolder {
            base,
            number: self.folders,
        })
    }

    #[cfg(test)]
    pub fn pid(&self, id: &str) -> Option<u32> {
        self.runners.get(id)?.handle.pid()
    }
}

pub struct PictureFolder {
    base: PathBuf,
    number: u64,
}

impl PictureFolder {
    /// Also removes the ones of older previews.
    pub fn create(&self) -> std::io::Result<PathBuf> {
        let new = self.base.join(self.number.to_string());
        fs::create_dir_all(&new)?;
        for item in fs::read_dir(&self.base)?.flatten() {
            let name = item.file_name();
            let number = name.to_str().and_then(|name| name.parse::<u64>().ok());
            if number.is_some_and(|number| number + KEPT_FOLDERS < self.number) {
                fs::remove_dir_all(item.path()).ok();
            }
        }
        // Without links, to compare it with the path in the answer.
        new.canonicalize()
    }
}

fn remove_old(cache: &Path) {
    let is_old = |time: SystemTime| time.elapsed().is_ok_and(|age| age > OLD_FOLDER);
    for item in fs::read_dir(cache).into_iter().flatten().flatten() {
        let modified = item.metadata().and_then(|meta| meta.modified());
        if modified.is_ok_and(is_old) {
            fs::remove_dir_all(item.path()).ok();
        }
    }
}

#[cfg(test)]
#[path = "plugins/tests.rs"]
mod tests;

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The dialogs for extracting and compressing, and the progress of both.

mod view;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, Subscription, Task,
    Window, prelude::*,
};

use crate::archive::{
    self, Answer, Choice, Compress, Dictionary, Event, Extract, Job, Level, NewFormat, Progress,
    Question, Report, Secret, Solid, Summary,
};
use crate::explorer::typed_path;
use crate::icon::IconSet;
use crate::input::{Input, InputEvent};

/// Quick jobs end before their dialog would only flash.
const SHOW_AFTER: Duration = Duration::from_millis(300);

pub enum PanelEvent {
    Close,
    /// These files and folders are new.
    Made(Vec<PathBuf>),
    /// Go to this folder.
    Open(PathBuf),
    /// Show a dialog, starting there. The answer goes to `choose_folder`.
    AskFolder(PathBuf),
}

enum Stage {
    Form,
    Working(Progress),
    Asking(Question),
    Done(Report),
    Failed(String),
}

enum Work {
    Extract(ExtractForm),
    Compress(CompressForm),
}

struct ExtractForm {
    archives: Vec<PathBuf>,
    /// False: started at once from the menu, beside each archive.
    has_form: bool,
    own_folder: bool,
    open_after: bool,
    /// None until the archives are read.
    summary: Option<Result<Summary, String>>,
    /// Ends the reading when the dialog closes.
    stop_reading: Arc<AtomicBool>,
}

struct CompressForm {
    paths: Vec<PathBuf>,
    /// It is about one folder.
    is_folder: bool,
    name: Field,
    /// The name that was suggested. It follows the format until the user changes it.
    suggested: String,
    repeat: Field,
    format: NewFormat,
    level: Level,
    dictionary: Dictionary,
    solid: Solid,
    hide_names: bool,
    /// The section with the rare choices is open.
    advanced: bool,
}

pub struct ArchivePanel {
    work: Work,
    icons: Rc<IconSet>,
    stage: Stage,
    /// The open folder, for paths that are typed without one.
    dir: PathBuf,
    folder: Field,
    password: Field,
    show_password: bool,
    /// The answer to a conflict is for all that follow.
    for_all: bool,
    problem: Option<String>,
    /// Quick jobs are never drawn.
    visible: bool,
    stopping: bool,
    job: Option<Job>,
    /// Reads the events of `job`.
    listener: Option<Task<()>>,
    /// Of the part between the title and the buttons.
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for ArchivePanel {}

impl Focusable for ArchivePanel {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for ArchivePanel {
    fn drop(&mut self) {
        if let Work::Extract(form) = &self.work {
            form.stop_reading.store(true, Ordering::Relaxed);
        }
    }
}

impl ArchivePanel {
    /// Extracts at once, beside each archive.
    pub fn extract(
        archives: Vec<PathBuf>,
        own_folder: bool,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::for_archives(archives, false, own_folder, icons, window, cx);
        panel.visible = false;
        panel.start(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SHOW_AFTER).await;
            this.update_in(cx, |this, window, cx| {
                // The question or the result may have shown it already.
                if this.job.is_some() {
                    this.show(window, cx);
                }
            })
            .ok();
        })
        .detach();
        panel
    }

    /// Asks where to extract.
    pub fn ask_extract(
        archives: Vec<PathBuf>,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::for_archives(archives, true, true, icons, window, cx);
        panel.read_summary(cx);
        panel.folder.focus(window, cx);
        panel
    }

    pub fn ask_compress(
        paths: Vec<PathBuf>,
        dir: PathBuf,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let format = NewFormat::Zip;
        let suggested = suggest_name(&paths, &dir, format);
        let name = Field::new(suggested.clone(), "Name", window, cx);
        name.focus(window, cx);
        name.input.update(cx, Input::select_all_text);
        let form = CompressForm {
            is_folder: matches!(paths.as_slice(), [path] if path.is_dir()),
            paths,
            name,
            suggested,
            repeat: Field::secret("Repeat the password", window, cx),
            format,
            level: Level::Normal,
            dictionary: Dictionary::Auto,
            solid: Solid::Blocks(256),
            hide_names: false,
            advanced: false,
        };
        Self::new(Work::Compress(form), dir, icons, window, cx)
    }

    fn for_archives(
        archives: Vec<PathBuf>,
        has_form: bool,
        own_folder: bool,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dir = archives.first().and_then(|path| path.parent());
        let dir = dir.unwrap_or(Path::new("")).to_path_buf();
        let form = ExtractForm {
            archives,
            has_form,
            own_folder,
            open_after: false,
            summary: None,
            stop_reading: Arc::default(),
        };
        Self::new(Work::Extract(form), dir, icons, window, cx)
    }

    fn new(
        work: Work,
        dir: PathBuf,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // A stopped job removes its unfinished files. Give it that moment.
        cx.on_app_quit(|this, _| {
            let events = this.job.take().map(|job| {
                job.cancel();
                job.events.clone()
            });
            async move {
                if let Some(events) = events {
                    while events.recv().await.is_ok() {}
                }
            }
        })
        .detach();
        Self {
            folder: Field::new(dir.to_string_lossy().into_owned(), "Folder", window, cx),
            password: Field::secret("Password", window, cx),
            work,
            icons,
            stage: Stage::Form,
            dir,
            show_password: false,
            for_all: false,
            problem: None,
            visible: true,
            stopping: false,
            job: None,
            listener: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
        }
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            self.visible = true;
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn read_summary(&mut self, cx: &mut Context<Self>) {
        let Work::Extract(form) = &self.work else {
            return;
        };
        let (archives, stop) = (form.archives.clone(), form.stop_reading.clone());
        let summary =
            cx.background_spawn(smol::unblock(move || archive::summary(&archives, &stop)));
        cx.spawn(async move |this, cx| {
            let summary = summary.await;
            this.update(cx, |this, cx| {
                if let Work::Extract(form) = &mut this.work {
                    form.summary = summary;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // Jobs

    /// Enter, or a click on the main button.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.stage {
            Stage::Form => {
                self.start(window, cx);
            }
            Stage::Working(_) => {}
            Stage::Asking(Question::Password { .. }) => match Secret::new(&self.password.raw(cx)) {
                Some(password) => self.answer(Answer::Password(password), window, cx),
                None => self.fail("Enter the password.", cx),
            },
            Stage::Asking(Question::Conflict { .. }) => {
                self.choose(Choice::KeepBoth, window, cx);
            }
            Stage::Asking(Question::Huge { .. }) => self.close(cx),
            Stage::Done(_) | Stage::Failed(_) => cx.emit(PanelEvent::Close),
        }
    }

    fn fail(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.problem = Some(text.into());
        cx.notify();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        self.for_all = false;
        self.stopping = false;
        let job = match &self.work {
            Work::Extract(form) => {
                form.stop_reading.store(true, Ordering::Relaxed);
                Ok(archive::extract(Extract {
                    archives: form.archives.clone(),
                    target: form.has_form.then(|| self.target(cx)),
                    own_folder: form.own_folder,
                    password: Secret::new(&self.password.raw(cx)),
                }))
            }
            Work::Compress(form) => self.compress_request(form, cx).map(archive::compress),
        };
        match job {
            Ok(job) => self.watch(job, window, cx),
            Err(problem) => self.fail(problem, cx),
        }
    }

    fn compress_request(&self, form: &CompressForm, cx: &gpui::App) -> Result<Compress, String> {
        let name = form.name.text(cx);
        let ending = form.format.ending();
        // Some people type the ending too.
        let name = name.strip_suffix(ending).unwrap_or(&name);
        if name.is_empty() {
            return Err("Enter a name.".into());
        }
        let not_allowed: &[char] = if cfg!(windows) {
            &['/', '\\', ':', '*', '?', '"', '<', '>', '|']
        } else {
            &['/']
        };
        if let Some(bad) = name
            .chars()
            .find(|c| not_allowed.contains(c) || c.is_control())
        {
            return Err(format!("A name cannot have {} in it.", bad.escape_debug()));
        }
        let password = self.password.raw(cx);
        if password != form.repeat.raw(cx) {
            return Err("The two passwords are different.".into());
        }
        let password = Secret::new(&password);
        Ok(Compress {
            paths: form.paths.clone(),
            folder: self.target(cx),
            name: format!("{name}{ending}"),
            format: form.format,
            level: form.level,
            dictionary: form.dictionary,
            solid: form.solid,
            hide_names: form.hide_names && password.is_some(),
            password,
        })
    }

    fn target(&self, cx: &gpui::App) -> PathBuf {
        let home = std::env::home_dir();
        typed_path(&self.folder.text(cx), Some(&self.dir), home.as_deref())
    }

    fn watch(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let events = job.events.clone();
        self.job = Some(job);
        self.stage = Stage::Working(Progress::default());
        self.listener = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.on_event(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        if self.visible {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn on_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Progress(progress) => self.stage = Stage::Working(progress),
            Event::Ask(question) => {
                self.show(window, cx);
                if matches!(question, Question::Password { .. }) {
                    self.password = Field::secret("Password", window, cx);
                    self.show_password = false;
                    self.password.focus(window, cx);
                }
                self.stage = Stage::Asking(question);
            }
            Event::Done(report) => self.finish(report, window, cx),
            Event::Failed(text) => {
                self.job = None;
                self.show(window, cx);
                // With a form the user can change something and try again.
                if self.has_form() {
                    self.stage = Stage::Form;
                    self.problem = Some(text);
                } else {
                    self.stage = Stage::Failed(text);
                }
            }
            Event::Cancelled => {
                self.job = None;
                cx.emit(PanelEvent::Close);
            }
        }
        cx.notify();
    }

    fn has_form(&self) -> bool {
        match &self.work {
            Work::Extract(form) => form.has_form,
            Work::Compress(_) => true,
        }
    }

    fn finish(&mut self, report: Report, window: &mut Window, cx: &mut Context<Self>) {
        self.job = None;
        let opened = match &self.work {
            Work::Extract(form) if form.open_after => match report.made.as_slice() {
                [made] if form.own_folder => Some(made.clone()),
                _ => Some(self.target(cx)),
            },
            _ => None,
        };
        let was_opened = opened.is_some();
        if let Some(folder) = opened {
            cx.emit(PanelEvent::Open(folder));
        }
        if !report.made.is_empty() {
            cx.emit(PanelEvent::Made(report.made.clone()));
        }
        // The new files are enough of an answer, unless something was left out.
        if report.notes.is_empty() && (!self.visible || was_opened) {
            cx.emit(PanelEvent::Close);
        } else {
            self.show(window, cx);
            self.stage = Stage::Done(report);
        }
    }

    fn answer(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(job) = &self.job {
            job.answer(answer);
        }
        self.problem = None;
        self.password = Field::secret("Password", window, cx);
        self.show_password = false;
        self.stage = Stage::Working(Progress::default());
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.for_all;
        self.answer(Answer::Conflict { choice, all }, window, cx);
    }

    /// Stops a running job. It closes the dialog itself when it has cleaned up.
    fn close(&mut self, cx: &mut Context<Self>) {
        match &self.job {
            Some(job) => {
                job.cancel();
                self.stopping = true;
                self.stage =
                    Stage::Working(match std::mem::replace(&mut self.stage, Stage::Form) {
                        Stage::Working(progress) => progress,
                        _ => Progress::default(),
                    });
                cx.notify();
            }
            None => cx.emit(PanelEvent::Close),
        }
    }

    // Choices of the forms

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        cx.emit(PanelEvent::AskFolder(PathBuf::from(
            self.folder.input.read(cx).text(),
        )));
    }

    pub fn choose_folder(&mut self, dir: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let text = dir.to_string_lossy().into_owned();
        self.folder = Field::new(text, "Folder", window, cx);
        self.folder.focus(window, cx);
        cx.notify();
    }

    fn choose_format(&mut self, format: NewFormat, window: &mut Window, cx: &mut Context<Self>) {
        let Work::Compress(form) = &mut self.work else {
            return;
        };
        form.format = format;
        if form.name.text(cx) == form.suggested {
            form.suggested = suggest_name(&form.paths, &self.dir, format);
            form.name = Field::new(form.suggested.clone(), "Name", window, cx);
        }
        // Nobody should think that a tar file is encrypted.
        if !format.can_encrypt() {
            form.repeat = Field::secret("Repeat the password", window, cx);
            self.password = Field::secret("Password", window, cx);
        }
        self.problem = None;
        cx.notify();
    }

    fn toggle_password(&mut self, cx: &mut Context<Self>) {
        self.show_password = !self.show_password;
        let masked = !self.show_password;
        let mut inputs = vec![self.password.input.clone()];
        if let Work::Compress(form) = &self.work {
            inputs.push(form.repeat.input.clone());
        }
        for input in inputs {
            input.update(cx, |input, cx| input.set_masked(masked, cx));
        }
        cx.notify();
    }
}

/// A name that is still free, without the ending.
fn suggest_name(paths: &[PathBuf], dir: &Path, format: NewFormat) -> String {
    let base = match paths {
        [path] if path.is_dir() => archive::file_name(path),
        [path] => path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
        _ => dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    let base = if base.is_empty() {
        "Archive".into()
    } else {
        base
    };
    let is_free = |name: &String| {
        let path = dir.join(format!("{name}{}", format.ending()));
        path.symlink_metadata().is_err()
    };
    let numbered = (2..1000).map(|n| archive::numbered(&base, n, true));
    let mut names = std::iter::once(base.clone()).chain(numbered);
    names.find(is_free).unwrap_or(base)
}

struct Field {
    input: Entity<Input>,
    _events: Subscription,
}

impl Field {
    fn new(
        text: String,
        example: &'static str,
        window: &mut Window,
        cx: &mut Context<ArchivePanel>,
    ) -> Self {
        let input = cx.new(|cx| Input::new(text, example, cx));
        let events = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            match event {
                InputEvent::Submit => this.submit(window, cx),
                // Also sent when the focus goes elsewhere, and then the dialog stays.
                InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                    this.close(cx);
                }
                InputEvent::Cancel => {}
            }
        });
        Self {
            input,
            _events: events,
        }
    }

    fn secret(example: &'static str, window: &mut Window, cx: &mut Context<ArchivePanel>) -> Self {
        let field = Self::new(String::new(), example, window, cx);
        field
            .input
            .update(cx, |input, cx| input.set_masked(true, cx));
        field
    }

    fn text(&self, cx: &gpui::App) -> String {
        self.raw(cx).trim().to_string()
    }

    /// With spaces at the ends, which can belong to a password.
    fn raw(&self, cx: &gpui::App) -> String {
        self.input.read(cx).text().to_string()
    }

    fn focus(&self, window: &mut Window, cx: &mut gpui::App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }
}

#[cfg(test)]
#[path = "archive_panel_tests.rs"]
mod tests;

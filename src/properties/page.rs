// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What happens in the properties window. `view.rs` draws it.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::{
    App, ClipboardItem, Context, DismissEvent, Entity, FocusHandle, Focusable, KeyDownEvent,
    Pixels, Point, SharedString, Subscription, Window, prelude::*,
};

use super::checksum::{self, Progress};
use super::content::{self, Content};
use super::count::Count;
use super::facts::{Class, Facts, Names};
use super::permissions::{self, Outcome};
use super::report::{Program, Report, file_stem, save};
use super::{Start, attributes, mount, name_of, system};
use crate::actions::{CopyPath, Refresh};
use crate::apps;
use crate::input::{Input, InputEvent};
use crate::menu::{Item, Menu, tidy};
use crate::path_dialog::{PathDialog, PathDialogEvent, Wanted};
use crate::thumbs::Side;

/// How often numbers that are still growing are drawn.
const TICK: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    General,
    Permissions,
    Content,
    Details,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Permissions => "Permissions",
            Self::Content => "Content",
            Self::Details => "Details",
        }
    }
}

/// Shown at the bottom.
pub struct Note {
    pub text: String,
    pub is_problem: bool,
}

/// What the path dialog is open for.
#[derive(Clone, Copy)]
enum Asked {
    SaveIn,
    Program,
}

pub struct Properties {
    pub start: Start,
    pub report: Report,
    /// Set when nothing could be read.
    pub error: Option<String>,
    pub category: Category,
    pub thumb: Option<PathBuf>,
    /// Counts up, so what an old reading finds is not mixed with a newer one.
    read: usize,
    stop: Arc<AtomicBool>,
    pub count: Option<Arc<Count>>,
    pub is_counting: bool,
    /// The chosen rights, once they were changed.
    pub mode: Option<u32>,
    pub inside: bool,
    /// Asks before everything in a folder is changed.
    pub is_asking: bool,
    pub applying: Option<Arc<Progress>>,
    pub summing: Option<Arc<Progress>>,
    pub sums_error: Option<String>,
    pub compare: Entity<Input>,
    apps: Vec<apps::App>,
    pub menu: Option<(Entity<Menu>, Subscription)>,
    pub path_dialog: Option<(Entity<PathDialog>, Subscription)>,
    pub note: Option<Note>,
    /// The row that was copied last, for a moment.
    pub copied: Option<SharedString>,
    is_ticking: bool,
    /// The title bar was pressed; moving the mouse now moves the window.
    pub moving: Option<Point<Pixels>>,
    pub focus: FocusHandle,
    _compare_events: [Subscription; 2],
}

impl Focusable for Properties {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for Properties {
    fn drop(&mut self) {
        // Changing rights goes on, because half of it would be worse.
        self.stop_reading();
    }
}

impl Properties {
    pub fn new(start: Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let compare = cx.new(|cx| Input::new("", "Paste a checksum to compare", cx).tab_stop());
        let events = [
            cx.subscribe_in(
                &compare,
                window,
                |this, input, event, window, cx| match event {
                    InputEvent::Submit if this.report.sums.is_none() => this.start_sums(cx),
                    InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                        window.focus(&this.focus, cx);
                    }
                    _ => {}
                },
            ),
            cx.observe(&compare, |_, _, cx| cx.notify()),
        ];
        let mut page = Self {
            start,
            report: Report::default(),
            error: None,
            category: Category::General,
            thumb: None,
            read: 0,
            stop: Arc::default(),
            count: None,
            is_counting: false,
            mode: None,
            inside: false,
            is_asking: false,
            applying: None,
            summing: None,
            sums_error: None,
            compare,
            apps: Vec::new(),
            menu: None,
            path_dialog: None,
            note: None,
            copied: None,
            is_ticking: false,
            moving: None,
            focus: cx.focus_handle(),
            _compare_events: events,
        };
        window.focus(&page.focus, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.look_again(cx);
            }
        })
        .detach();
        page.read(cx);
        page.load_apps(cx);
        page
    }

    // Reading

    fn stop_reading(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(count) = &self.count {
            count.cancel();
        }
        if let Some(progress) = &self.summing {
            progress.cancel();
        }
    }

    /// Reads everything again.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        self.stop_reading();
        self.stop = Arc::default();
        self.read += 1;
        self.count = None;
        self.is_counting = false;
        self.summing = None;
        self.sums_error = None;
        let (read, paths) = (self.read, self.start.paths.clone());
        let (stop, is_open_folder) = (self.stop.clone(), self.start.is_open_folder);
        let items = cx.background_spawn(async move { read_all(&paths, is_open_folder, &stop) });
        cx.spawn(async move |this, cx| {
            let items = items.await;
            this.update(cx, |this, cx| {
                if this.read != read {
                    return;
                }
                this.report = Report::default();
                this.mode = None;
                this.is_asking = false;
                this.thumb = None;
                match items {
                    Ok(items) => {
                        this.error = None;
                        this.report.items = items;
                        this.read_more(cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                if !this.categories().contains(&this.category) {
                    this.category = Category::General;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Runs `work` in the background and gives its result to `show`, unless everything was
    /// read again in the meantime.
    fn in_background<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        show: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let read = self.read;
        let work = cx.background_spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                if this.read == read {
                    show(this, result, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The parts that take longer. Each comes on its own, so a slow one holds up no other.
    fn read_more(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.report.items.first().cloned() else {
            return;
        };
        let is_single = self.report.items.len() == 1;
        if !is_single || first.class == Class::Folder {
            self.start_count(cx);
        }
        let same_folder = self
            .report
            .common(|item| item.path.parent().map(PathBuf::from));
        if is_single || same_folder.is_some() {
            let path = first.path.clone();
            self.in_background(
                move || mount::find(&path),
                |this, mount, _| this.report.mount = mount,
                cx,
            );
        }
        if !is_single {
            return;
        }
        let path = first.path.clone();
        self.in_background(
            move || attributes::read(&path),
            |this, attributes, _| this.report.attributes = attributes,
            cx,
        );
        if first.class != Class::File {
            return;
        }
        let (path, extension) = (first.path.clone(), first.extension.clone());
        self.in_background(
            move || content::read(&path, extension.as_deref()),
            |this, content: std::io::Result<Content>, cx| {
                this.report.content = Some(content.map_err(|error| reason(&error)));
                this.find_program(cx);
            },
            cx,
        );
        if let Some(thumbs) = self.start.thumbs.clone() {
            let path = first.path;
            self.in_background(
                move || thumbs.get(&path, Side::Small),
                |this, thumb, _| this.thumb = thumb,
                cx,
            );
        }
    }

    /// Picks up changes when the window comes to the front.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        if self.is_asking || self.applying.is_some() {
            return;
        }
        let (paths, stop) = (self.start.paths.clone(), self.stop.clone());
        let is_open_folder = self.start.is_open_folder;
        self.in_background(
            move || read_all(&paths, is_open_folder, &stop),
            |this, items, cx| {
                let is_same = match &items {
                    Ok(items) => {
                        let old = &this.report.items;
                        let mut pairs = old.iter().zip(items);
                        old.len() == items.len() && pairs.all(|(a, b)| a.is_same_version(b))
                    }
                    Err(error) => this.error.as_ref() == Some(error),
                };
                if !is_same {
                    this.read(cx);
                }
            },
            cx,
        );
    }

    pub fn start_count(&mut self, cx: &mut Context<Self>) {
        let count = Arc::new(Count::default());
        self.count = Some(count.clone());
        self.is_counting = true;
        let paths: Vec<_> = self.report.items.iter().map(|i| i.path.clone()).collect();
        self.in_background(
            move || count.run(&paths),
            |this, (), _| this.is_counting = false,
            cx,
        );
        self.tick(cx);
    }

    pub fn stop_count(&mut self, cx: &mut Context<Self>) {
        if let Some(count) = &self.count {
            count.cancel();
        }
        cx.notify();
    }

    /// Draws the window again and again while numbers grow.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.is_ticking {
            return;
        }
        self.is_ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let go_on = this.update(cx, |this, cx| {
                    this.is_ticking =
                        this.is_counting || this.summing.is_some() || this.applying.is_some();
                    cx.notify();
                    this.is_ticking
                });
                if !go_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    // Navigation

    /// The ones that have something to say about the item.
    pub fn categories(&self) -> Vec<Category> {
        let mut all = vec![Category::General];
        let Some(item) = self.report.single() else {
            return all;
        };
        if item.class != Class::Link && item.unix.is_some() {
            all.push(Category::Permissions);
        }
        if item.class == Class::File {
            all.push(Category::Content);
        }
        all.push(Category::Details);
        all
    }

    pub fn open_category(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        cx.notify();
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let all = self.categories();
        let at = all.iter().position(|c| *c == self.category).unwrap_or(0);
        let next = if back {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        };
        if let Some(category) = next.and_then(|at| all.get(at)) {
            self.open_category(*category, cx);
        }
    }

    pub fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if self.is_asking => self.close_question(window, cx),
            "escape" => window.remove_window(),
            "left" if !self.is_asking => self.step(true, cx),
            "right" if !self.is_asking => self.step(false, cx),
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        self.read(cx);
    }

    /// Opens another window for what a link points to.
    pub fn open_target(&mut self, cx: &mut Context<Self>) {
        let link = self.report.single().and_then(|item| item.link.as_ref());
        if let Some(target) = link.and_then(|link| link.resolved.clone()) {
            let start = Start {
                paths: vec![target],
                is_open_folder: false,
                ..self.start.clone()
            };
            super::open(start, cx);
        }
    }

    // Copying and saving

    fn say(&mut self, text: impl Into<String>, is_problem: bool, cx: &mut Context<Self>) {
        self.note = Some(Note {
            text: text.into(),
            is_problem,
        });
        cx.notify();
    }

    /// `id` is the row that shows a check mark for a moment.
    pub fn copy(&mut self, id: SharedString, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(id.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            this.update(cx, |this, cx| {
                if this.copied.as_ref() == Some(&id) {
                    this.copied = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn copy_path(&mut self, _: &CopyPath, _: &mut Window, cx: &mut Context<Self>) {
        let paths = self.report.items.iter().map(|item| item.path.as_path());
        let text = crate::custom_menu::copy_text(paths);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.say("Path copied", false, cx);
    }

    /// With the numbers as they are now.
    fn json_text(&mut self) -> String {
        self.report.counted = self.count.as_ref().map(|count| count.now());
        // Only maps with other keys than text can fail.
        serde_json::to_string_pretty(&self.report.json()).unwrap_or_default() + "\n"
    }

    pub fn copy_json(&mut self, cx: &mut Context<Self>) {
        let text = self.json_text();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.say("JSON copied", false, cx);
    }

    /// Beside the item. Asks for a folder when that is not possible.
    pub fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = self.report.items.first() else {
            return;
        };
        let dir = first.location().unwrap_or(&first.path).to_path_buf();
        self.save_in(dir, true, window, cx);
    }

    fn save_in(&mut self, dir: PathBuf, ask: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (text, stem) = (self.json_text(), file_stem(&self.report.items));
        let saved = cx.background_spawn(async move { save(&dir, &stem, &text) });
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            this.update_in(cx, |this, window, cx| {
                use std::io::ErrorKind::{NotFound, PermissionDenied, ReadOnlyFilesystem};
                match saved {
                    Ok(path) => this.say(format!("Saved as {}", name_of(&path)), false, cx),
                    Err(error)
                        if ask
                            && matches!(
                                error.kind(),
                                PermissionDenied | ReadOnlyFilesystem | NotFound
                            ) =>
                    {
                        this.ask_path(Asked::SaveIn, window, cx);
                    }
                    Err(error) => this.say(format!("Cannot save: {}", reason(&error)), true, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn ask_path(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = match asked {
            Asked::SaveIn => Wanted {
                title: "Save in another folder",
                button: "Save here",
                files: false,
            },
            Asked::Program => Wanted {
                title: "Choose a program",
                button: "Use this program",
                files: true,
            },
        };
        let start = std::env::home_dir().unwrap_or_else(|| "/".into());
        let (places, hidden) = (self.start.places.clone(), self.start.show_hidden);
        let icons = self.start.icons.clone();
        let dialog = cx.new(|cx| PathDialog::new(wanted, start, places, hidden, icons, window, cx));
        let events = cx.subscribe_in(&dialog, window, move |this, _, event, window, cx| {
            this.path_dialog = None;
            window.focus(&this.focus, cx);
            if let PathDialogEvent::Chosen(path) = event {
                match asked {
                    Asked::SaveIn => this.save_in(path.clone(), false, window, cx),
                    Asked::Program => {
                        let command = vec![path.to_string_lossy().into_owned()];
                        this.choose_program(Some(command), cx);
                    }
                }
            }
            cx.notify();
        });
        self.path_dialog = Some((dialog, events));
        cx.notify();
    }

    // Program

    fn load_apps(&mut self, cx: &mut Context<Self>) {
        let apps = cx.background_spawn(async { apps::installed() });
        cx.spawn(async move |this, cx| {
            let apps = apps.await;
            this.update(cx, |this, cx| {
                this.apps = apps;
                // The command may have a name now.
                if this.report.program.is_some() {
                    this.update_program(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Finds the MIME type and the program of the system for it.
    fn find_program(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.report.single() else {
            return;
        };
        let name = item.name.clone();
        let by_content = self.report.mime_type();
        self.in_background(
            move || {
                let mime = system::mime(&name);
                let wanted = mime.clone().or(by_content);
                (mime, wanted.and_then(|mime| system::default_program(&mime)))
            },
            |this, (mime, program), cx| {
                this.report.mime = mime;
                this.report.program = Some(Program {
                    own: None,
                    system: program,
                });
                this.update_program(cx);
            },
            cx,
        );
    }

    fn update_program(&mut self, cx: &mut Context<Self>) {
        let extension = self.report.single().and_then(|item| item.extension.clone());
        let command = extension.and_then(|e| self.start.programs.get(&e, cx));
        let command = command.filter(|command| !command.is_empty());
        let own = command.map(|command| {
            let app = self.apps.iter().find(|app| app.command == command);
            let name = app.map_or_else(|| name_of(Path::new(&command[0])), |app| app.name.clone());
            (name, command)
        });
        if let Some(program) = &mut self.report.program {
            program.own = own;
        }
    }

    pub fn choose_program(&mut self, command: Option<Vec<String>>, cx: &mut Context<Self>) {
        let Some(extension) = self.report.single().and_then(|item| item.extension.clone()) else {
            return;
        };
        match self.start.programs.clone().set(&extension, command, cx) {
            Ok(()) => self.say("Program changed", false, cx),
            Err(error) => self.say(format!("Cannot save the settings: {error}"), true, cx),
        }
        self.update_program(cx);
    }

    pub fn show_programs(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = self.report.program.as_ref().and_then(|p| p.own.as_ref());
        let used = own.map(|(_, command)| command.clone());
        let this = cx.weak_entity();
        let choose = |command: Option<Vec<String>>| {
            let this = this.clone();
            move |_: &mut Window, cx: &mut App| {
                let command = command.clone();
                this.update(cx, |this, cx| this.choose_program(command, cx))
                    .ok();
            }
        };
        let pick = {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.ask_path(Asked::Program, window, cx))
                    .ok();
            }
        };
        let mut items = vec![
            Item::action("Default program of the system", choose(None)).checked(used.is_none()),
            Item::action("Choose a file…", pick),
            Item::Separator,
        ];
        items.extend(self.apps.iter().map(|app| {
            Item::action(app.name.clone(), choose(Some(app.command.clone())))
                .checked(used.as_ref() == Some(&app.command))
        }));
        let icons = Rc::clone(&self.start.icons);
        let menu = cx.new(|cx| Menu::new(tidy(items), at, icons, window, cx));
        let closed = cx.subscribe(&menu, |this, menu, _: &DismissEvent, cx| {
            if this.menu.as_ref().is_some_and(|(open, _)| *open == menu) {
                this.menu = None;
            }
            cx.notify();
        });
        self.menu = Some((menu, closed));
        cx.notify();
    }

    // Checksums

    pub fn start_sums(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.report.single() else {
            return;
        };
        if item.class != Class::File || self.summing.is_some() {
            return;
        }
        let progress = Arc::<Progress>::default();
        self.summing = Some(progress.clone());
        self.sums_error = None;
        let path = item.path.clone();
        self.report.sums = None;
        self.in_background(
            move || checksum::calculate(&path, &progress),
            |this, sums, _| {
                this.summing = None;
                match sums {
                    Ok(sums) => this.report.sums = sums,
                    Err(error) => this.sums_error = Some(reason(&error)),
                }
            },
            cx,
        );
        self.tick(cx);
        cx.notify();
    }

    // Rights

    pub fn toggle_right(&mut self, bit: u32, cx: &mut Context<Self>) {
        if let Some(old) = self.report.single().and_then(Facts::mode) {
            let mode = self.mode.unwrap_or(old) ^ bit;
            self.mode = Some(mode).filter(|mode| *mode != old);
            cx.notify();
        }
    }

    pub fn reset_rights(&mut self, cx: &mut Context<Self>) {
        self.mode = None;
        self.inside = false;
        cx.notify();
    }

    pub fn apply_rights(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inside {
            self.is_asking = true;
            window.focus(&self.focus, cx);
            cx.notify();
        } else {
            self.apply_now(cx);
        }
    }

    pub fn close_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_asking = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn apply_now(&mut self, cx: &mut Context<Self>) {
        self.is_asking = false;
        let Some(item) = self.report.single() else {
            return;
        };
        let Some(old) = item.mode() else { return };
        if self.applying.is_some() {
            return;
        }
        let mode = self.mode.unwrap_or(old);
        let (path, inside) = (
            item.path.clone(),
            self.inside && item.class == Class::Folder,
        );
        let progress = Arc::<Progress>::default();
        self.applying = Some(progress.clone());
        let work = cx.background_spawn(async move { apply_all(&path, mode, inside, &progress) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.applying = None;
                match result {
                    Ok(outcome) => {
                        this.inside = false;
                        this.say(outcome_text(&outcome, inside), outcome.failed > 0, cx);
                        this.read(cx);
                    }
                    // Keeps what was chosen, so it can be tried again.
                    Err(error) => {
                        this.say(format!("Cannot change the permissions: {error}"), true, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        self.tick(cx);
        cx.notify();
    }
}

fn apply_all(path: &Path, mode: u32, inside: bool, progress: &Progress) -> Result<Outcome, String> {
    let own = || {
        permissions::apply(path, mode).map_err(|error| permissions::reason(&error))?;
        // Some file systems, like the one of USB sticks, ignore the change without an error.
        let now = Facts::read(path, &Names::default()).ok();
        match now.and_then(|facts| facts.mode()) {
            Some(now) if now & 0o777 != mode & 0o777 => {
                Err("this file system does not keep them".to_string())
            }
            _ => Ok(()),
        }
    };
    // Without the right to read and enter it, the content could not be reached afterwards.
    let is_open = mode & 0o500 == 0o500;
    if is_open {
        own()?;
    }
    let outcome = if inside {
        permissions::apply_inside(path, mode, progress)
    } else {
        Outcome::default()
    };
    if !is_open {
        own()?;
    }
    Ok(outcome)
}

fn outcome_text(outcome: &Outcome, inside: bool) -> String {
    if !inside {
        return "Permissions changed".into();
    }
    let changed = crate::format::count(outcome.changed as usize, "item", "items");
    match &outcome.error {
        Some(error) => format!(
            "Changed {changed} inside, {} could not be changed: {error}",
            outcome.failed
        ),
        None => format!("Permissions changed, also for {changed} inside"),
    }
}

/// Leaves out what is gone. An error only when nothing is left.
fn read_all(
    paths: &[PathBuf],
    is_open_folder: bool,
    stop: &AtomicBool,
) -> Result<Vec<Facts>, String> {
    let names = Names::load();
    let mut items = Vec::new();
    let mut problem = None;
    for path in paths {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let real = crate::paths::real(path).ok().filter(|_| is_open_folder);
        match Facts::read(real.as_deref().unwrap_or(path), &names) {
            Ok(facts) => items.push(facts),
            Err(error) => problem = Some(error),
        }
    }
    match problem {
        Some(error) if items.is_empty() => Err(match error.kind() {
            std::io::ErrorKind::NotFound => "This does not exist any more".into(),
            std::io::ErrorKind::PermissionDenied => {
                "You do not have permission to look into this folder".into()
            }
            _ => format!("Cannot read this: {error}"),
        }),
        _ => Ok(items),
    }
}

/// An error in plain words.
fn reason(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied => "you do not have permission".into(),
        std::io::ErrorKind::ReadOnlyFilesystem => "this disk can only be read".into(),
        std::io::ErrorKind::NotFound => "it does not exist any more".into(),
        _ => error.to_string(),
    }
}

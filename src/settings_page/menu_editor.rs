// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The editor for the right-click menu. It shows the files of the menu folder as a tree and
//! writes every change to them at once.

mod view;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    App, Context, DragMoveEvent, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle,
    SharedString, Subscription, prelude::*,
};

use super::fields::{join_command, split_command, split_extensions};
use crate::custom_menu::{BuiltIn, Entry, MAX_DEPTH, Run, ShowFor, parse_entry};
use crate::icon::{Icon, IconSet};
use crate::input::{Input, InputEvent};
use crate::menu_files::{self, Error, Folder, Item, Kind, Problems, Renames, Tree};

pub enum Event {
    /// The files are different now, so the menu has to be read again.
    Changed,
    /// Something did not work. The text says why.
    Failed(String),
}

/// What the menu folder holds, or why it cannot be read.
pub type Files = Result<(Folder, Tree), String>;

/// Reads the menu folder. Call it in the background.
pub fn read(dir: &Path) -> Files {
    let folder = Folder::open(dir).map_err(|error| format!("Cannot open the folder: {error}"))?;
    let tree = folder.tree().map_err(|error| error.to_string())?;
    Ok((folder, tree))
}

/// The entry, submenu or script that is open for editing.
struct Form {
    target: Target,
    name: Entity<Input>,
    command: Entity<Input>,
    extensions: Entity<Input>,
    icon: Option<Icon>,
    /// Kept while the user tries the other kind.
    action: BuiltIn,
    runs_command: bool,
    show_for: ShowFor,
    picking_icon: bool,
    /// Saving was tried, so all problems are shown.
    tried: bool,
    /// Someone else changed the file.
    outdated: Option<&'static str>,
    problem: Option<String>,
    /// To notice changes that are not saved.
    start: Option<(String, Entry)>,
    _subscriptions: Vec<Subscription>,
}

enum Target {
    /// Not saved yet. The path is the folder it will be in.
    NewEntry(PathBuf),
    NewSubmenu(PathBuf),
    Entry {
        path: PathBuf,
        /// The text of the file when it was opened.
        seen: String,
        old: Entry,
    },
    /// A submenu or script. Only its name can be changed.
    Name(Item),
    /// Broken files and links. They can only be opened in another program.
    Locked(Item),
}

impl Target {
    /// None: there is no file yet.
    fn path(&self) -> Option<&Path> {
        match self {
            Self::NewEntry(_) | Self::NewSubmenu(_) => None,
            Self::Entry { path, .. } => Some(path),
            Self::Name(item) | Self::Locked(item) => Some(&item.path),
        }
    }
}

/// An item on its way to another place.
struct Dragged {
    path: PathBuf,
    name: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Before,
    After,
    /// At the end of the submenu.
    Into,
}

/// Controls that keep the focus when their row moves or closes.
struct Handles {
    edit: FocusHandle,
    up: FocusHandle,
    down: FocusHandle,
    remove: FocusHandle,
    /// Of the question before removing.
    cancel: FocusHandle,
    add: FocusHandle,
}

pub struct MenuEditor {
    files: Option<Files>,
    icons: Option<Rc<IconSet>>,
    narrow: bool,
    /// Counts reads and changes, so an old read cannot replace a newer state.
    state: usize,
    /// Submenus that do not show their content.
    closed: BTreeSet<PathBuf>,
    form: Option<Form>,
    /// Waits for the answer whether it should be removed.
    removing: Option<Item>,
    /// Where the dragged item would go: beside or into the item with this path.
    drop: Option<(PathBuf, Side)>,
    /// The row that `handles` belong to.
    row: Option<PathBuf>,
    handles: Handles,
    /// Gets the focus when the page is drawn next.
    focus: Option<FocusHandle>,
    pub scroll: ScrollHandle,
    /// The form, the question or the new row should be visible as a whole.
    reveal: Rc<Cell<bool>>,
}

impl EventEmitter<Event> for MenuEditor {}

/// Name, icon and explanation of a built-in action.
fn about(action: BuiltIn) -> (&'static str, Option<Icon>, &'static str) {
    match action {
        BuiltIn::Open => (
            "Open",
            Some(Icon::Folder),
            "Opens the selected files and folders.",
        ),
        BuiltIn::OpenInNewTab => (
            "Open in new tab",
            Some(Icon::Add),
            "Opens the folder in a new tab.",
        ),
        BuiltIn::OpenInNewWindow => (
            "Open in new window",
            Some(Icon::Window),
            "Opens the folder in a second window.",
        ),
        BuiltIn::OpenInTerminal => (
            "Open in terminal",
            Some(Icon::Terminal),
            "Opens your terminal in the folder.",
        ),
        BuiltIn::Preview => (
            "Preview",
            Some(Icon::Visible),
            "Shows the selected file in large.",
        ),
        BuiltIn::TogglePreviewPane => (
            "Preview pane",
            None,
            "Shows or hides the preview beside the files.",
        ),
        BuiltIn::Cut => (
            "Cut",
            Some(Icon::Cut),
            "Moves the selection when you paste it.",
        ),
        BuiltIn::Copy => (
            "Copy",
            Some(Icon::Copy),
            "Copies the selection when you paste it.",
        ),
        BuiltIn::Paste => (
            "Paste",
            Some(Icon::Paste),
            "Puts copied or cut files into the open folder.",
        ),
        BuiltIn::Rename => ("Rename", Some(Icon::Rename), "Changes the name in place."),
        BuiltIn::Trash => (
            "Move to trash",
            Some(Icon::Trash),
            "Moves the selection to the trash of your system.",
        ),
        BuiltIn::NewFolder => (
            "New folder",
            Some(Icon::Folder),
            "Makes a folder and lets you type its name.",
        ),
        BuiltIn::NewText => (
            "New text file",
            Some(Icon::Text),
            "Makes an empty .txt file.",
        ),
        BuiltIn::NewMarkdown => (
            "New Markdown file",
            Some(Icon::Text),
            "Makes an empty .md file.",
        ),
        BuiltIn::NewDocument => (
            "New document",
            Some(Icon::Documents),
            "Makes an empty OpenDocument text (.odt).",
        ),
        BuiltIn::NewSpreadsheet => (
            "New spreadsheet",
            Some(Icon::Documents),
            "Makes an empty OpenDocument spreadsheet (.ods).",
        ),
        BuiltIn::NewPresentation => (
            "New presentation",
            Some(Icon::Documents),
            "Makes an empty OpenDocument presentation (.odp).",
        ),
        BuiltIn::ExtractHere => (
            "Extract here",
            Some(Icon::Archive),
            "Extracts the selected archives into the folder they are in.",
        ),
        BuiltIn::ExtractToFolder => (
            "Extract to {archive}/",
            Some(Icon::Folder),
            "Extracts each archive into a new folder with its name.",
        ),
        BuiltIn::ExtractTo => (
            "Extract to…",
            None,
            "Asks where the content of the archives should go.",
        ),
        BuiltIn::Compress => (
            "Compress…",
            Some(Icon::Archive),
            "Packs the selection into a new archive. Asks for the format and a password first.",
        ),
        BuiltIn::OpenAsRoot => (
            "Open as root",
            Some(Icon::Lock),
            "Opens the folder in a second window with all rights. The system asks for your password.",
        ),
        BuiltIn::CopyAbsolutePath => (
            "Copy absolute path",
            Some(Icon::Copy),
            "Copies the whole path, one line for each selected file.",
        ),
        BuiltIn::CopyRelativePath => (
            "Copy relative path",
            Some(Icon::Copy),
            "Copies the path as seen from the open folder.",
        ),
        BuiltIn::CopyName => (
            "Copy name",
            Some(Icon::Copy),
            "Copies only the name of the file.",
        ),
        BuiltIn::SelectAll => ("Select all", None, "Selects everything in the open folder."),
        BuiltIn::ToggleHidden => (
            "Show hidden files",
            None,
            "Shows or hides hidden files. Has a check mark while they are shown.",
        ),
        BuiltIn::Refresh => (
            "Refresh",
            Some(Icon::Refresh),
            "Reads the open folder again.",
        ),
        BuiltIn::Send => (
            "Send with Wormhole",
            Some(Icon::Up),
            "Sends the selection to another device.",
        ),
        BuiltIn::Receive => (
            "Receive with Wormhole",
            Some(Icon::Downloads),
            "Receives files from another device.",
        ),
        BuiltIn::Properties => (
            "Properties",
            Some(Icon::Info),
            "Opens a window with everything about the selection or the open folder.",
        ),
        BuiltIn::AddToSidebar => (
            "Add to sidebar",
            Some(Icon::Menu),
            "Adds the folder to the sidebar, below My PC.",
        ),
        BuiltIn::Separator => ("Separator", None, "A line between two groups."),
    }
}

/// File types only have a meaning where files can be selected.
fn can_have_types(show_for: ShowFor) -> bool {
    !matches!(show_for, ShowFor::Folders | ShowFor::Empty)
}

fn has_open_quote(command: &str) -> bool {
    let mut quote = None;
    for char in command.chars() {
        match quote {
            Some(open) if open == char => quote = None,
            None if char == '"' || char == '\'' => quote = Some(char),
            _ => {}
        }
    }
    quote.is_some()
}

fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

fn file_of(item: &Item) -> Option<OsString> {
    item.path.file_name().map(OsStr::to_owned)
}

impl Form {
    fn new(target: Target, cx: &mut Context<MenuEditor>) -> Self {
        let entry = match &target {
            Target::Entry { old, .. } => Some(old.clone()),
            _ => None,
        };
        let name = match &target {
            Target::Entry { old, .. } => old.name.clone(),
            Target::Name(item) => item.name.clone(),
            _ => String::new(),
        };
        let command = match entry.as_ref().map(|entry| &entry.run) {
            Some(Run::Command(command)) => join_command(command),
            _ => String::new(),
        };
        let types = entry.as_ref().map(|entry| entry.extensions.join(", "));
        let hint = match target {
            Target::NewEntry(_) | Target::Entry { .. } => "Like Resize to 50 %",
            _ => "Like Images",
        };
        let mut subscriptions = Vec::new();
        let mut input = |text: String, hint: &'static str| {
            let input = cx.new(|cx| Input::new(text, hint, cx).tab_stop());
            subscriptions.push(cx.observe(&input, |_, _, cx| cx.notify()));
            subscriptions.push(cx.subscribe(&input, |this, _, event, cx| {
                if *event == InputEvent::Submit {
                    this.save(cx);
                }
            }));
            input
        };
        let mut form = Self {
            name: input(name, hint),
            command: input(command, "Like gimp {paths}"),
            extensions: input(types.unwrap_or_default(), "All, or a list like png, jpg"),
            icon: entry.as_ref().and_then(|entry| entry.icon),
            action: match entry.as_ref().map(|entry| &entry.run) {
                Some(Run::BuiltIn(action)) => *action,
                _ => BuiltIn::Open,
            },
            // A command is what most new entries are for.
            runs_command: !matches!(
                entry.as_ref().map(|entry| &entry.run),
                Some(Run::BuiltIn(_))
            ),
            show_for: entry.map_or(ShowFor::Any, |entry| entry.show_for),
            target,
            picking_icon: false,
            tried: false,
            outdated: None,
            problem: None,
            start: None,
            _subscriptions: subscriptions,
        };
        form.start = Some(form.content(cx));
        form
    }

    /// The name as typed, and the entry as it would be saved.
    fn content(&self, cx: &App) -> (String, Entry) {
        let text = |input: &Entity<Input>| input.read(cx).text().trim().to_string();
        let name = text(&self.name);
        let run = if self.runs_command {
            Run::Command(split_command(&text(&self.command)))
        } else {
            Run::BuiltIn(self.action)
        };
        let extensions = if can_have_types(self.show_for) {
            split_extensions(&text(&self.extensions))
        } else {
            Vec::new()
        };
        let entry = Entry {
            name: name.clone(),
            icon: self.icon,
            run,
            show_for: self.show_for,
            extensions,
        };
        (name, entry)
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.start.as_ref() != Some(&self.content(cx))
    }

    fn problems(&self, cx: &App) -> Problems {
        let (name, entry) = self.content(cx);
        match self.target {
            Target::NewEntry(_) | Target::Entry { .. } => {
                let mut problems = menu_files::check(&entry);
                if self.runs_command && has_open_quote(self.command.read(cx).text()) {
                    problems.command = Some("A quotation mark is missing.".into());
                }
                problems
            }
            Target::NewSubmenu(_) | Target::Name(_) => Problems {
                name: menu_files::check_file_name(&name),
                ..Problems::default()
            },
            Target::Locked(_) => Problems::default(),
        }
    }
}

impl MenuEditor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            files: None,
            icons: None,
            narrow: false,
            state: 0,
            closed: BTreeSet::new(),
            form: None,
            removing: None,
            drop: None,
            row: None,
            handles: Handles {
                edit: cx.focus_handle(),
                up: cx.focus_handle(),
                down: cx.focus_handle(),
                remove: cx.focus_handle(),
                cancel: cx.focus_handle(),
                add: cx.focus_handle(),
            },
            focus: None,
            scroll: ScrollHandle::new(),
            reveal: Rc::default(),
        }
    }

    /// Called before every drawing.
    pub fn prepare(&mut self, icons: Rc<IconSet>, narrow: bool) {
        self.icons = Some(icons);
        self.narrow = narrow;
    }

    // Reading

    /// Hand the number to `show`, together with the files.
    pub fn start_reading(&mut self) -> usize {
        self.state += 1;
        self.state
    }

    /// False: there is something newer than `files`, and they are ignored.
    pub fn show(&mut self, read: usize, files: Files, cx: &mut Context<Self>) -> bool {
        if read != self.state {
            return false;
        }
        self.set_files(files, cx);
        true
    }

    fn set_files(&mut self, files: Files, cx: &mut Context<Self>) {
        self.files = Some(files);
        let removing = self.removing.take();
        self.removing = removing.filter(|item| self.find(&item.path) == Some(item));
        self.check_form(cx);
        cx.notify();
    }

    /// Reads the files again, after a change or when something was not as expected.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.state += 1;
        if let Some(Ok((folder, _))) = &self.files {
            let folder = folder.clone();
            let files = folder.tree().map_err(|error| error.to_string());
            self.set_files(files.map(|tree| (folder, tree)), cx);
        }
        cx.emit(Event::Changed);
    }

    fn folder(&self) -> Option<&Folder> {
        Some(&self.files.as_ref()?.as_ref().ok()?.0)
    }

    fn items(&self) -> &[Item] {
        match &self.files {
            Some(Ok((_, tree))) => &tree.items,
            _ => &[],
        }
    }

    fn find(&self, path: &Path) -> Option<&Item> {
        menu_files::find(self.items(), path)
    }

    fn items_in(&self, dir: &Path) -> &[Item] {
        if dir.as_os_str().is_empty() {
            return self.items();
        }
        match self.find(dir).map(|item| &item.kind) {
            Some(Kind::Submenu { items, .. }) => items,
            _ => &[],
        }
    }

    /// Compares the open form with the files, which may have been changed by hand.
    fn check_form(&mut self, cx: &mut Context<Self>) {
        const CHANGED: &str = "This file was changed outside of this page.";
        const GONE: &str = "This file was moved or removed outside of this page.";
        let Some(form) = &self.form else { return };
        let changed = form.is_changed(cx);
        // Without own changes the form can simply follow.
        let mut reopen = None;
        let mut renamed = None;
        let outdated = match &form.target {
            Target::NewEntry(dir) | Target::NewSubmenu(dir) => {
                let is_there = dir.as_os_str().is_empty() || self.find(dir).is_some();
                (!is_there).then_some("The submenu for this was removed outside of this page.")
            }
            Target::Entry { path, seen, .. } => {
                let text = self.folder().map(|folder| folder.text(path));
                match text {
                    Some(Ok(text)) if text == *seen => None,
                    Some(Ok(_)) => {
                        reopen = Some(path.clone());
                        Some(CHANGED)
                    }
                    _ => Some(GONE),
                }
            }
            Target::Name(item) | Target::Locked(item) => match self.find(&item.path) {
                Some(now) if now == item => None,
                // The content of a submenu does not matter for its name.
                Some(now) if now.is_submenu() == item.is_submenu() && now.name == item.name => {
                    renamed = Some(now.clone());
                    None
                }
                Some(_) => {
                    reopen = Some(item.path.clone());
                    Some(CHANGED)
                }
                None => Some(GONE),
            },
        };
        if outdated.is_some() && !changed {
            self.form = None;
            if let Some(path) = reopen {
                self.open(&path, cx);
            }
            return;
        }
        let Some(form) = &mut self.form else { return };
        form.outdated = outdated;
        if let (Some(now), Target::Name(item) | Target::Locked(item)) = (renamed, &mut form.target)
        {
            *item = now;
        }
    }

    // Changing

    /// Shows the files after a change, or why it did not work.
    fn finish(&mut self, result: Result<(), Error>, cx: &mut Context<Self>) {
        self.read_again(cx);
        if let Err(error) = result {
            cx.emit(Event::Failed(error.to_string()));
        }
    }

    fn follow(&mut self, renames: &Renames) {
        let closed = std::mem::take(&mut self.closed);
        self.closed = closed.iter().map(|path| renames.follow(path)).collect();
        self.row = self.row.take().map(|path| renames.follow(&path));
        if let Some(form) = &mut self.form {
            match &mut form.target {
                Target::NewEntry(path) | Target::NewSubmenu(path) | Target::Entry { path, .. } => {
                    *path = renames.follow(path);
                }
                Target::Name(item) | Target::Locked(item) => {
                    item.path = renames.follow(&item.path);
                }
            }
        }
    }

    /// Moves an item before the file `before` in `dir`, or to the end of it.
    fn place(&mut self, path: &Path, dir: &Path, before: Option<&OsStr>, cx: &mut Context<Self>) {
        let (Some(folder), Some(item)) = (self.folder(), self.find(path)) else {
            return;
        };
        let result = folder.place(item, dir, before);
        self.removing = None;
        self.row = Some(path.into());
        let result = result.map(|renames| self.follow(&renames));
        self.finish(result, cx);
    }

    fn is_open(&self, item: &Item) -> bool {
        item.is_submenu() && item.link.is_none() && !self.closed.contains(&item.path)
    }

    /// The place one line up or down: a folder and the file behind it. Goes into open
    /// submenus and out of them again. None: it is at the end already.
    fn next_place(&self, item: &Item, down: bool) -> Option<(PathBuf, Option<OsString>)> {
        let dir = parent(&item.path);
        let items = self.items_in(dir);
        let ix = items.iter().position(|other| other.path == item.path)?;
        let next = if down {
            items.get(ix + 1)
        } else {
            ix.checked_sub(1).and_then(|ix| items.get(ix))
        };
        let Some(next) = next else {
            // Out of this submenu.
            let around = dir.parent()?;
            let outside = self.items_in(around);
            let own = outside.iter().position(|other| other.path == dir)?;
            let behind = outside.get(own + usize::from(down));
            return Some((around.into(), behind.and_then(file_of)));
        };
        let depth = next.path.components().count() + item.height();
        if self.is_open(next) && depth <= MAX_DEPTH {
            let first = self.items_in(&next.path).first().filter(|_| down);
            return Some((next.path.clone(), first.and_then(file_of)));
        }
        let behind = if down { items.get(ix + 2) } else { Some(next) };
        Some((dir.into(), behind.and_then(file_of)))
    }

    fn step(&mut self, path: &Path, down: bool, cx: &mut Context<Self>) {
        let place = self.find(path).and_then(|item| self.next_place(item, down));
        if let Some((dir, before)) = place {
            self.place(path, &dir, before.as_deref(), cx);
            let handles = &self.handles;
            let handle = if down { &handles.down } else { &handles.up };
            self.focus = Some(handle.clone());
        }
    }

    fn dropped(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some((at, side)) = self.drop.take() else {
            return;
        };
        let dir = parent(&at).to_path_buf();
        let (dir, before) = match side {
            Side::Into => (at, None),
            Side::Before => (dir, at.file_name().map(OsStr::to_owned)),
            Side::After => {
                let items = self.items_in(&dir);
                let ix = items.iter().position(|item| item.path == at);
                let next = ix.and_then(|ix| items.get(ix + 1));
                let next = next.and_then(file_of);
                (dir, next)
            }
        };
        self.place(path, &dir, before.as_deref(), cx);
    }

    fn drag_over(
        &mut self,
        path: &Path,
        can_enter: bool,
        event: &DragMoveEvent<Dragged>,
        cx: &mut Context<Self>,
    ) {
        let area = event.bounds;
        let inside = area.contains(&event.event.position);
        let was_here = self.drop.as_ref().is_some_and(|(at, _)| at == path);
        let new = if inside {
            let part = (event.event.position.y - area.top()) / area.size.height;
            let side = match part {
                _ if can_enter && (0.3..0.7).contains(&part) => Side::Into,
                // Below an open submenu is its first line, not the place after it.
                _ if can_enter && part >= 0.7 && !self.closed.contains(path) => Side::Into,
                _ if part < 0.5 => Side::Before,
                _ => Side::After,
            };
            Some((path.to_path_buf(), side))
        } else if was_here {
            None
        } else {
            return;
        };
        if self.drop != new {
            self.drop = new;
            cx.notify();
        }
    }

    fn toggle(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.closed.remove(path) {
            self.closed.insert(path.into());
        }
        cx.notify();
    }

    /// False, with a hint, while the open form has changes that would be lost.
    fn can_leave_form(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(form) = &mut self.form else {
            return true;
        };
        if !form.is_changed(cx) {
            return true;
        }
        form.problem = Some("Save or cancel this first.".into());
        self.reveal.set(true);
        cx.notify();
        false
    }

    fn open_form(&mut self, target: Target, cx: &mut Context<Self>) {
        let form = Form::new(target, cx);
        if !matches!(form.target, Target::Locked(_)) {
            self.focus = Some(form.name.focus_handle(cx));
        }
        self.form = Some(form);
        self.removing = None;
        self.reveal.set(true);
        cx.notify();
    }

    fn open(&mut self, path: &Path, cx: &mut Context<Self>) {
        let (Some(folder), Some(item)) = (self.folder(), self.find(path)) else {
            return;
        };
        let target = match &item.kind {
            Kind::Submenu { .. } => Target::Name(item.clone()),
            Kind::Entry(entry) if matches!(entry.run, Run::Script(_)) => Target::Name(item.clone()),
            Kind::Broken(_) => Target::Locked(item.clone()),
            _ if item.link.is_some() => Target::Locked(item.clone()),
            Kind::Entry(_) => {
                let text = match folder.text(path) {
                    Ok(text) => text,
                    Err(error) => return self.finish(Err(error), cx),
                };
                // Read again, since the text can be newer than the tree.
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                match parse_entry(&file, &text) {
                    Ok(old) => Target::Entry {
                        path: path.into(),
                        seen: text,
                        old,
                    },
                    Err(_) => return self.finish(Err(Error::Changed), cx),
                }
            }
        };
        self.row = Some(path.into());
        self.open_form(target, cx);
    }

    /// Opens the form of a row, or closes it.
    fn edit(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.can_leave_form(cx) {
            return;
        }
        let open = self.form.as_ref().and_then(|form| form.target.path());
        if open == Some(path) {
            return self.close(cx);
        }
        self.open(path, cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.form.take() {
            self.focus = Some(match form.target.path() {
                Some(_) => self.handles.edit.clone(),
                None => self.handles.add.clone(),
            });
        }
        cx.notify();
    }

    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.removing.is_some() {
            return self.keep(cx);
        }
        if self.can_leave_form(cx) {
            self.close(cx);
        }
    }

    fn add(&mut self, target: Target, cx: &mut Context<Self>) {
        if self.can_leave_form(cx) {
            if let Target::NewEntry(dir) | Target::NewSubmenu(dir) = &target {
                self.closed.remove(dir);
            }
            self.open_form(target, cx);
        }
    }

    fn add_separator(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let Some(folder) = self.folder() else { return };
        let result = folder.add_separator(dir).map(|path| {
            // It can be below the visible part, and often has to move up from there.
            self.reveal.set(true);
            self.focus = Some(self.handles.up.clone());
            self.row = Some(path);
        });
        self.closed.remove(dir);
        self.finish(result, cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let (Some(folder), Some(form)) = (self.folder().cloned(), &mut self.form) else {
            return;
        };
        form.tried = true;
        form.problem = None;
        cx.notify();
        let problems = form.problems(cx);
        let wrong = [
            (&problems.name, &form.name),
            (&problems.command, &form.command),
            (&problems.extensions, &form.extensions),
        ];
        if let Some((_, input)) = wrong.into_iter().find(|(problem, _)| problem.is_some()) {
            self.focus = Some(input.focus_handle(cx));
            return;
        }
        if form.outdated.is_some() {
            return;
        }
        let (name, entry) = form.content(cx);
        let result = match &form.target {
            Target::NewEntry(dir) => folder.add_entry(dir, &entry),
            Target::NewSubmenu(dir) => folder.add_submenu(dir, &name),
            Target::Entry { path, seen, old } => {
                let saved = folder.save_entry(path, seen, old, &entry);
                saved.map(|()| path.clone())
            }
            Target::Name(item) if name == item.name => Ok(item.path.clone()),
            Target::Name(item) => {
                let path = item.path.clone();
                folder.rename(item, &name).map(|renames| {
                    self.follow(&renames);
                    renames.follow(&path)
                })
            }
            Target::Locked(_) => return,
        };
        match result {
            Ok(path) => {
                self.form = None;
                self.row = Some(path);
                self.focus = Some(self.handles.edit.clone());
                self.finish(Ok(()), cx);
            }
            Err(error) => {
                // Says itself what was changed, if it can still be found.
                self.read_again(cx);
                match &mut self.form {
                    Some(form) if form.outdated.is_none() => {
                        form.problem = Some(error.to_string());
                    }
                    Some(_) => {}
                    None => cx.emit(Event::Failed(error.to_string())),
                }
            }
        }
    }

    /// Gives up the changes in the form and shows the file as it is now.
    fn load_new_version(&mut self, cx: &mut Context<Self>) {
        let form = self.form.take();
        let path = form.and_then(|form| Some(form.target.path()?.to_path_buf()));
        if let Some(path) = path {
            self.open(&path, cx);
        }
        cx.notify();
    }

    fn ask_to_remove(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.can_leave_form(cx) {
            return;
        }
        self.form = None;
        self.removing = self.find(path).cloned();
        self.reveal.set(true);
        self.row = Some(path.into());
        self.focus = Some(self.handles.cancel.clone());
        cx.notify();
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        self.removing = None;
        self.focus = Some(self.handles.remove.clone());
        cx.notify();
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        let (Some(folder), Some(item)) = (self.folder().cloned(), self.removing.take()) else {
            return;
        };
        self.focus = Some(self.handles.add.clone());
        self.finish(folder.remove(&item), cx);
    }

    fn open_file(&self, path: &Path, cx: &mut Context<Self>) {
        if let Some(folder) = self.folder() {
            cx.open_with_system(&folder.full_path(path));
        }
    }

    fn choose_action(&mut self, action: BuiltIn, cx: &mut Context<Self>) {
        let Some(form) = &mut self.form else { return };
        let (old_name, old_icon, _) = about(form.action);
        let (name, icon, _) = about(action);
        form.action = action;
        // Suggests name and icon, but keeps what the user chose.
        let typed = form.name.read(cx).text().trim().to_string();
        let own_name = !typed.is_empty() && typed != old_name;
        if !own_name {
            form.name.update(cx, |input, cx| input.set_text(name, cx));
        }
        if form.icon.is_none() || (form.icon == old_icon && !own_name) {
            form.icon = icon;
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The user's own categories and folders in the sidebar. `sidebar_files` has the files.

use std::collections::HashSet;

use gpui::{
    AnyElement, App, Div, DragMoveEvent, FontWeight, KeyDownEvent, MouseDownEvent, Stateful,
};

use super::explorer_menu::with;
use super::view::{CLOUDS, DISKS, Dragged, PERSONAL, disk_icon, disk_part};
use super::*;
use crate::custom_menu::shown_name;
use crate::menu::Item as MenuItem;
use crate::settings_page::Category as SettingsCategory;
use crate::sidebar_files::{self as files, Entry as Place, Files, Folder, Item, Target};
use crate::widgets::{action_button, danger_button, tip};
use crate::window::open_window;

/// Before the folder name in the id of a section.
const CATEGORY: &str = "category/";
/// A folder that needs longer than this to answer is shown like a missing one.
const PATIENCE: Duration = Duration::from_secs(3);

/// Whether the folder of an entry can be opened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reach {
    There,
    Missing,
    /// Like a network drive without a connection.
    Silent,
}

#[derive(Debug, Clone, PartialEq)]
enum Editing {
    Entry(PathBuf),
    Category(String),
    /// Not there yet. It comes behind this section.
    NewCategory(Option<String>),
}

/// Something that gets its name in place.
struct Edit {
    what: Editing,
    input: Entity<Input>,
    _events: Subscription,
}

/// Where the dragged thing would go.
#[derive(Debug, Clone, PartialEq)]
enum Spot {
    Beside {
        file: PathBuf,
        after: bool,
    },
    /// At the end of a category, or of the entries without one.
    Into(Option<String>),
    Section {
        id: String,
        after: bool,
    },
}

pub(super) struct DraggedSection(pub(super) String);

struct DraggedItem(PathBuf);

#[derive(Default)]
pub struct OwnSidebar {
    /// None: this system has no folder for settings.
    pub folder: Option<Folder>,
    pub files: Files,
    /// Why the folder cannot be read.
    pub problem: Option<String>,
    /// Counts reads and changes, so an old read cannot replace a newer state.
    state: usize,
    reach: HashMap<PathBuf, Reach>,
    /// Folders that have not answered yet. They are not asked twice.
    asked: HashSet<PathBuf>,
    edit: Option<Edit>,
    /// The category that waits for the answer whether it should be removed.
    removing: Option<(String, FocusHandle)>,
    spot: Option<Spot>,
}

impl OwnSidebar {
    pub fn new(paths: Option<&Paths>) -> Self {
        let root = paths.map(|paths| paths.settings.with_file_name("sidebar"));
        Self {
            folder: root.map(|root| Folder::new(root, std::env::home_dir())),
            ..Self::default()
        }
    }
}

/// The folder of a category from the id of its section.
pub fn category_of(section: &str) -> Option<&str> {
    section.strip_prefix(CATEGORY)
}

/// As in the settings. The number of the folder is left out, since it changes when it moves.
fn collapse_id(section: &str) -> String {
    match category_of(section) {
        Some(dir) => format!("{CATEGORY}{}", shown_name(dir)),
        None => section.into(),
    }
}

fn file_name(item: &Item) -> String {
    item.file_name().into()
}

impl Explorer {
    // Reading

    pub(super) fn load_sidebar(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.own.folder.clone() else {
            return;
        };
        self.own.state += 1;
        let state = self.own.state;
        let loaded = cx.background_spawn(async move { folder.read() });
        cx.spawn(async move |this, cx| {
            let files = loaded.await;
            this.update(cx, |this, cx| {
                if this.own.state == state {
                    this.show_sidebar(files, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_sidebar(&mut self, files: Result<Files, String>, cx: &mut Context<Self>) {
        match files {
            Ok(files) => {
                self.own.files = files;
                self.own.problem = None;
            }
            Err(error) => self.own.problem = Some(error),
        }
        let files = &self.own.files;
        let is_there = |edit: &Edit| match &edit.what {
            Editing::Entry(file) => files.find(file).is_some(),
            Editing::Category(dir) => files.category(dir).is_some(),
            Editing::NewCategory(_) => true,
        };
        self.own.edit = self.own.edit.take().filter(is_there);
        let removing = self.own.removing.take();
        self.own.removing = removing.filter(|(dir, _)| files.category(dir).is_some());
        self.use_servers();
        self.check_places(cx);
        self.follow_sidebar_form(cx);
        cx.notify();
    }

    /// Shows the files after a change, or why it did not work.
    pub fn sidebar_changed<T>(
        &mut self,
        result: Result<T, String>,
        cx: &mut Context<Self>,
    ) -> Option<T> {
        self.own.state += 1;
        if let Some(folder) = &self.own.folder {
            let files = folder.read();
            self.show_sidebar(files, cx);
        }
        result.map_err(|error| self.report(error, cx)).ok()
    }

    /// The folder to change. Says so if there is none.
    pub fn sidebar_folder(&mut self, cx: &mut Context<Self>) -> Option<Folder> {
        if self.own.folder.is_none() {
            let text = "This system has no folder for settings, so the sidebar cannot be changed.";
            self.report(text.into(), cx);
        }
        self.own.folder.clone()
    }

    /// Looks which folders are there. Each has its own thread, since a dead network drive can
    /// block it for a very long time.
    fn check_places(&mut self, cx: &mut Context<Self>) {
        let paths: HashSet<PathBuf> = self
            .own
            .files
            .all()
            .filter_map(|item| item.path().map(Path::to_path_buf))
            .collect();
        self.own.reach.retain(|path, _| paths.contains(path));
        let mut is_waiting = false;
        for path in paths {
            if !self.own.asked.insert(path.clone()) {
                continue;
            }
            is_waiting = true;
            let asked = path.clone();
            let answer = smol::unblock(move || std::fs::metadata(asked));
            cx.spawn(async move |this, cx| {
                let is_there = match answer.await {
                    Ok(data) => data.is_dir(),
                    Err(error) => error.kind() == std::io::ErrorKind::PermissionDenied,
                };
                this.update(cx, |this, cx| {
                    this.own.asked.remove(&path);
                    let reach = if is_there {
                        Reach::There
                    } else {
                        Reach::Missing
                    };
                    if this.own.reach.insert(path, reach) != Some(reach) {
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        if !is_waiting {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            this.update(cx, |this, cx| {
                for path in this.own.asked.clone() {
                    this.own.reach.insert(path, Reach::Silent);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// What is wrong with an entry. None: it can be opened, as far as we know.
    pub fn place_problem(&self, item: &Item) -> Option<String> {
        let path = match &item.entry {
            Ok(_) => item.path()?,
            Err(error) => return Some(format!("{}: {error}", item.file_name())),
        };
        let text = match self.own.reach.get(path)? {
            Reach::There => return None,
            Reach::Missing => "is not there right now. Its drive may not be connected.",
            Reach::Silent => "does not answer. Its drive may not be connected.",
        };
        Some(format!("{} {text}", path.display()))
    }

    /// The icon of an entry, or the one that fits its folder.
    pub fn place_icon(&self, item: &Item) -> Icon {
        let Ok(entry) = &item.entry else {
            return Icon::Info;
        };
        let Target::Folder(path) = &entry.target else {
            let usual = Self::server_icon(item).unwrap_or(Icon::Computer);
            return entry.icon.unwrap_or(usual);
        };
        let folder = self.known_place(path);
        let guessed = path
            .file_name()
            .and_then(|name| Icon::for_folder(&name.to_string_lossy()));
        let disk = self.disks.iter().find(|disk| disk.path == *path);
        entry
            .icon
            .or(folder.map(|place| place.icon))
            .or(disk.map(disk_icon))
            .or(guessed)
            .unwrap_or(Icon::Folder)
    }

    // Sections

    /// Ids of all sections from top to bottom, with the names that sort them.
    fn sorted_sections(&self) -> Vec<(String, String)> {
        // Without a cloud, there is nothing to show or to move.
        let known: &[&str] = match self.clouds.is_empty() {
            true => &[PERSONAL, DISKS],
            false => &[PERSONAL, CLOUDS, DISKS],
        };
        let built_in = files::numbered(&self.settings.sidebar.sections, known);
        let built_in = built_in.into_iter();
        let mut sections: Vec<(String, String)> = built_in
            .map(|name| (shown_name(&name).to_string(), name))
            .collect();
        let categories = self.own.files.categories.iter();
        sections.extend(categories.map(|c| (format!("{CATEGORY}{}", c.dir), c.dir.clone())));
        sections.sort_by_cached_key(|(_, name)| crate::custom_menu::sort_key(name));
        sections
    }

    pub fn sections(&self) -> Vec<String> {
        self.sorted_sections()
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    pub fn is_section_open(&self, id: &str) -> bool {
        let id = collapse_id(id);
        let collapsed = &self.settings.sidebar.collapsed;
        !collapsed.contains(&id)
    }

    pub(super) fn toggle_section(&mut self, id: &str, cx: &mut Context<Self>) {
        let (id, open) = (collapse_id(id), self.is_section_open(id));
        self.change_now(
            |settings| {
                let collapsed = &mut settings.sidebar.collapsed;
                collapsed.retain(|known| *known != id);
                if open {
                    collapsed.push(id.clone());
                }
            },
            cx,
        );
    }

    fn open_section(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.is_section_open(id) {
            self.toggle_section(id, cx);
        }
    }

    /// Puts a section where `target` is.
    pub(super) fn move_section(&mut self, id: &str, target: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.sections().iter().position(|known| known == target) {
            self.place_section(id, ix, cx);
        }
    }

    /// Moves a section. `to` is its place among the others.
    pub fn place_section(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let mut sections = self.sorted_sections();
        let Some(from) = sections.iter().position(|(known, _)| known == id) else {
            return;
        };
        let to = to.min(sections.len() - 1);
        if from == to {
            return;
        }
        let Some(folder) = self.sidebar_folder(cx) else {
            return;
        };
        let section = sections.remove(from);
        sections.insert(to, section);
        let names: Vec<String> = sections.iter().map(|(_, name)| name.clone()).collect();
        let is_folder = |ix: usize| category_of(&sections[ix].0).is_some();
        let result = folder.arrange(&names, to, is_folder);
        let has_categories = (0..sections.len()).any(is_folder);
        if let Ok(new) = &result {
            // The numbers only matter beside categories.
            let built_in = new.iter().enumerate().filter(|(ix, _)| !is_folder(*ix));
            let built_in: Vec<String> = built_in
                .map(|(_, name)| match has_categories {
                    true => name.clone(),
                    false => shown_name(name).into(),
                })
                .collect();
            self.change_now(|settings| settings.sidebar.sections = built_in.clone(), cx);
        }
        self.sidebar_changed(result, cx);
    }

    // Entries

    /// Adds those of `paths` that are folders to the end of the entries below My PC.
    pub(super) fn add_folders(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // A network drive can take long to answer.
            let folders = smol::unblock(move || {
                let folders = paths.into_iter().filter(|path| path.is_dir());
                folders.collect::<Vec<_>>()
            });
            let folders = folders.await;
            this.update(cx, |this, cx| {
                for folder in folders {
                    this.add_to_sidebar(&folder, None, usize::MAX, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Adds a folder to the sidebar. `category` is the folder name of a category; None is the
    /// list below My PC. `index` is the place in there, anything too large is the end.
    /// For everything that is dropped on the sidebar.
    pub fn add_to_sidebar(
        &mut self,
        path: &Path,
        category: Option<&str>,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let disk = self.disks.iter().find(|disk| disk.path == path);
        let place = self.known_place(path);
        let last = path.file_name().unwrap_or(path.as_os_str());
        let name = disk
            .map(|disk| disk.name.clone())
            .or(place.map(|place| place.name.to_string()))
            .unwrap_or_else(|| last.to_string_lossy().into_owned());
        let entry = Place {
            name: name.replace(char::is_control, " "),
            target: Target::Folder(path.into()),
            // Without the disk, nothing tells later that it was one.
            icon: disk.map(disk_icon),
            color: None,
        };
        let items = self.own.files.items_in(category);
        if items.iter().any(|item| item.path() == Some(path)) {
            let text = format!("“{}” is already in this part of the sidebar.", entry.name);
            return self.report(text, cx);
        }
        let before = items.get(index).map(file_name);
        let Some(folder) = self.sidebar_folder(cx) else {
            return;
        };
        let added = folder.add(category, before.as_deref(), &entry);
        if self.sidebar_changed(added, cx).is_some()
            && let Some(dir) = category
        {
            self.open_section(&format!("{CATEGORY}{dir}"), cx);
        }
    }

    pub fn ask_for_place(
        &mut self,
        category: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted = Wanted {
            title: "Add a folder to the sidebar",
            button: "Add",
            files: false,
        };
        let add = move |this: &mut Self, path: PathBuf, _: &mut Window, cx: &mut Context<Self>| {
            this.add_to_sidebar(&path, category.as_deref(), usize::MAX, cx);
        };
        self.ask_path(wanted, None, add, window, cx);
    }

    /// Moves an entry before the file `before` of a category, or to its end. Returns where it
    /// is now.
    pub fn place_entry(
        &mut self,
        file: &Path,
        category: Option<&str>,
        before: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        let folder = self.sidebar_folder(cx)?;
        let item = self.own.files.find(file)?;
        let result = folder.place(item, category, before);
        self.sidebar_changed(result, cx)
    }

    /// The place one line up or down, also in the next category. None: there is none.
    pub fn next_place(&self, item: &Item, down: bool) -> Option<(Option<String>, Option<String>)> {
        let sections = self.sections();
        let categories = sections.iter().filter_map(|id| category_of(id)).map(Some);
        let lists: Vec<Option<&str>> = [None].into_iter().chain(categories).collect();
        let list = lists.iter().position(|dir| *dir == item.category())?;
        let items = self.own.files.items_in(lists[list]);
        let ix = items.iter().position(|other| other.file == item.file)?;
        let own = lists[list].map(String::from);
        if down {
            if ix + 1 < items.len() {
                return Some((own, items.get(ix + 2).map(file_name)));
            }
            let next = *lists.get(list + 1)?;
            let first = self.own.files.items_in(next).first();
            return Some((next.map(String::from), first.map(file_name)));
        }
        match ix.checked_sub(1) {
            Some(above) => Some((own, Some(file_name(&items[above])))),
            None => Some((lists[list.checked_sub(1)?].map(String::from), None)),
        }
    }

    pub fn step_entry(
        &mut self,
        file: &Path,
        down: bool,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        let item = self.own.files.find(file)?;
        let (category, before) = self.next_place(item, down)?;
        self.place_entry(file, category.as_deref(), before.as_deref(), cx)
    }

    pub fn change_entry(
        &mut self,
        item: &Item,
        change: impl FnOnce(&mut Place),
        cx: &mut Context<Self>,
    ) {
        let (Some(folder), Ok(mut entry)) = (self.sidebar_folder(cx), item.entry.clone()) else {
            return;
        };
        change(&mut entry);
        let result = folder.change(item, &entry);
        self.sidebar_changed(result, cx);
    }

    /// Removes only the file of the entry, never what it leads to.
    pub fn remove_entry(&mut self, file: &Path, cx: &mut Context<Self>) {
        let item = self.own.files.find(file).cloned();
        if let (Some(folder), Some(item)) = (self.sidebar_folder(cx), item) {
            let result = folder.remove(&item);
            if self.sidebar_changed(result, cx).is_some() {
                self.forget_server(&item);
            }
        }
    }

    // Categories

    /// Returns the folder of the category, which can have a new name.
    pub fn change_category(
        &mut self,
        dir: &str,
        name: Option<&str>,
        icon: Option<Icon>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let folder = self.sidebar_folder(cx)?;
        let category = self.own.files.category(dir)?.clone();
        let name = name.unwrap_or(&category.name);
        let result = folder.change_category(&category, name, icon);
        let is_open = self.is_section_open(&format!("{CATEGORY}{dir}"));
        let new = self.sidebar_changed(result, cx)?;
        if new != dir && !is_open {
            // It is still closed under its new name.
            self.toggle_section(&format!("{CATEGORY}{dir}"), cx);
            self.toggle_section(&format!("{CATEGORY}{new}"), cx);
        }
        Some(new)
    }

    /// Adds a category behind the section `after`, or at the end.
    pub fn add_category(
        &mut self,
        name: &str,
        icon: Option<Icon>,
        after: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let folder = self.sidebar_folder(cx)?;
        let numbers = self.sorted_sections().into_iter();
        let numbers = numbers.filter_map(|(_, name)| crate::menu_files::number(&name));
        let result = folder.add_category(name, icon, numbers.max().unwrap_or(0));
        let dir = self.sidebar_changed(result, cx)?;
        let sections = self.sections();
        let after = sections.iter().position(|id| Some(id.as_str()) == after);
        if let Some(ix) = after {
            self.place_section(&format!("{CATEGORY}{dir}"), ix + 1, cx);
        }
        Some(())
    }

    /// Asks first if there is something in it.
    fn start_removing(&mut self, dir: &str, window: &mut Window, cx: &mut Context<Self>) {
        let category = self.own.files.category(dir);
        if category.is_some_and(|category| category.items.is_empty()) {
            return self.remove_category(dir, cx);
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.own.removing = Some((dir.into(), focus));
        cx.notify();
    }

    pub fn remove_category(&mut self, dir: &str, cx: &mut Context<Self>) {
        let (Some(folder), Some(category)) =
            (self.sidebar_folder(cx), self.own.files.category(dir))
        else {
            return;
        };
        let result = folder.remove_category(category);
        self.own.removing = None;
        // Another category with this name should not start closed.
        if self.sidebar_changed(result, cx).is_some() {
            self.open_section(&format!("{CATEGORY}{dir}"), cx);
        }
    }

    // Names in place

    fn start_edit(&mut self, what: Editing, window: &mut Window, cx: &mut Context<Self>) {
        let name = match &what {
            Editing::Entry(file) => self.own.files.find(file).map(|item| item.name.clone()),
            Editing::Category(dir) => self.own.files.category(dir).map(|c| c.name.clone()),
            Editing::NewCategory(_) => Some(String::new()),
        };
        let Some(name) = name else { return };
        let input = cx.new(|cx| Input::new(name, "Name of the category", cx));
        input.update(cx, |input, cx| input.select_all_text(cx));
        let events = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            let has_focus = input.focus_handle(cx).is_focused(window);
            match event {
                InputEvent::Submit => {
                    let problem = files::check_name(input.read(cx).text());
                    if problem.is_some() {
                        return input.update(cx, |input, cx| input.set_error(true, cx));
                    }
                    this.finish_edit(cx);
                    window.focus(&this.focus, cx);
                }
                // Escape.
                InputEvent::Cancel if has_focus => {
                    this.own.edit = None;
                    window.focus(&this.focus, cx);
                }
                // A click somewhere else keeps the name.
                InputEvent::Cancel => this.finish_edit(cx),
            }
            cx.notify();
        });
        window.focus(&input.focus_handle(cx), cx);
        self.own.edit = Some(Edit {
            what,
            input,
            _events: events,
        });
        cx.notify();
    }

    fn finish_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.own.edit.take() else {
            return;
        };
        let name = edit.input.read(cx).text().trim().to_string();
        if name.is_empty() {
            return;
        }
        match edit.what {
            Editing::Entry(file) => {
                if let Some(item) = self.own.files.find(&file).cloned()
                    && item.name != name
                {
                    self.change_entry(&item, |entry| entry.name = name, cx);
                }
            }
            Editing::Category(dir) => {
                let category = self.own.files.category(&dir);
                if let Some(icon) = category.filter(|c| c.name != name).map(|c| c.icon) {
                    self.change_category(&dir, Some(&name), icon, cx);
                }
            }
            Editing::NewCategory(after) => {
                self.add_category(&name, None, after.as_deref(), cx);
            }
        }
    }

    fn input_of(&self, what: &Editing) -> Option<Entity<Input>> {
        let edit = self.own.edit.as_ref()?;
        (edit.what == *what).then(|| edit.input.clone())
    }

    // Menus

    /// New things in `category`, or behind the section `after`.
    fn new_items(
        &self,
        category: Option<String>,
        after: Option<String>,
        cx: &mut Context<Self>,
    ) -> MenuItem {
        let this = cx.entity();
        let is_new = |disk: &&Disk| {
            let mut paths = self.own.files.all().filter_map(Item::path);
            !paths.any(|path| path == disk.path)
        };
        let drives = self.disks.iter().filter(is_new).map(|disk| {
            let (path, category) = (disk.path.clone(), category.clone());
            let add = with(&this, move |this, _, cx| {
                this.add_to_sidebar(&path, category.as_deref(), usize::MAX, cx);
            });
            MenuItem::action(disk.name.clone(), add).icon(disk_icon(disk))
        });
        let drives = drives.collect();
        let for_server = category.clone();
        let ask = with(&this, move |this, window, cx| {
            this.ask_for_place(category.clone(), window, cx);
        });
        let server = with(&this, move |this, window, cx| {
            this.add_server(for_server.clone(), window, cx);
        });
        let edit = with(&this, move |this, window, cx| {
            this.start_edit(Editing::NewCategory(after.clone()), window, cx);
        });
        MenuItem::submenu(
            "New",
            vec![
                MenuItem::action("Category", edit),
                MenuItem::action("Folder…", ask),
                MenuItem::submenu("Drive", drives),
                MenuItem::action("Server…", server),
            ],
        )
    }

    fn icon_items(
        &self,
        current: Option<Icon>,
        default: &'static str,
        set: impl Fn(&mut Self, Option<Icon>, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> MenuItem {
        let this = cx.entity();
        let icons = PLACE_ICONS.map(|(icon, name)| (Some(icon), name));
        let items = [(None, default)].into_iter().chain(icons);
        let items = items.map(|(icon, name)| {
            let set = set.clone();
            let run = with(&this, move |this, _, cx| set(this, icon, cx));
            MenuItem::action(name, run)
                .icon(icon)
                .checked(icon == current)
        });
        MenuItem::submenu("Change icon", items.collect())
    }

    /// Right click on the empty part of the sidebar.
    pub(super) fn show_sidebar_menu(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity();
        let has_hidden = !self.settings.sidebar.hidden.is_empty();
        let items = vec![
            self.new_items(None, None, cx),
            MenuItem::Separator,
            MenuItem::action(
                "Show hidden entries",
                with(&this, |this, _, cx| {
                    this.change_now(|settings| settings.sidebar.hidden.clear(), cx);
                }),
            )
            .enabled(has_hidden),
            MenuItem::action(
                "Sidebar settings",
                with(&this, |this, _, cx| {
                    this.settings_view.category = SettingsCategory::Sidebar;
                    this.go(Page::Settings, cx);
                    cx.notify();
                }),
            ),
        ];
        self.show_menu(items, event.position, window, cx);
    }

    /// What the menu of a section title has besides moving and collapsing.
    pub(super) fn own_section_items(&self, id: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let dir = category_of(id).map(String::from);
        let mut items = vec![self.new_items(dir.clone(), Some(id.into()), cx)];
        let Some(category) = dir.and_then(|dir| self.own.files.category(&dir).cloned()) else {
            return items;
        };
        let this = cx.entity();
        let dir = category.dir.clone();
        let rename = with(&this, move |this, window, cx| {
            this.start_edit(Editing::Category(dir.clone()), window, cx);
        });
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("Rename", rename));
        let dir = category.dir.clone();
        let set = move |this: &mut Self, icon, cx: &mut Context<Self>| {
            this.change_category(&dir, None, icon, cx);
        };
        items.push(self.icon_items(category.icon, "No icon", set, cx));
        let dir = category.dir.clone();
        let remove = with(&this, move |this, window, cx| {
            this.start_removing(&dir, window, cx)
        });
        items.push(MenuItem::action("Remove category", remove));
        items
    }

    fn show_entry_items(
        &mut self,
        file: &Path,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let Some(item) = self.own.files.find(file).cloned() else {
            return;
        };
        let this = cx.entity();
        let mut items = Vec::new();
        match &item.entry {
            Ok(entry) => {
                let page = match entry.target.clone() {
                    Target::Folder(path) => Page::Folder(path),
                    Target::Server(server) => Page::Remote(server.start()),
                };
                let other = page.clone();
                let tab = page.clone();
                let open_tab = with(&this, move |this, _, cx| this.open_tab(tab.clone(), cx));
                let open = with(&this, move |this, _, cx| this.go(page.clone(), cx));
                let open_new = with(&this, move |_, _, cx| open_window(Some(other.clone()), cx));
                let own = item.file.clone();
                let rename = with(&this, move |this, window, cx| {
                    this.start_edit(Editing::Entry(own.clone()), window, cx);
                });
                let own = item.clone();
                let set = move |this: &mut Self, icon, cx: &mut Context<Self>| {
                    this.change_entry(&own, |entry| entry.icon = icon, cx);
                };
                items.extend([
                    MenuItem::action("Open", open),
                    MenuItem::action("Open in new tab", open_tab),
                    MenuItem::action("Open in new window", open_new),
                ]);
                if item.server().is_some() {
                    let own = item.clone();
                    let disconnect = with(&this, move |this, _, cx| this.disconnect(&own, cx));
                    let own = item.clone();
                    let edit = with(&this, move |this, window, cx| {
                        this.edit_server(&own, window, cx)
                    });
                    let is_connected = self.is_server_connected(&item);
                    items.extend([
                        MenuItem::action("Disconnect", disconnect).enabled(is_connected),
                        MenuItem::Separator,
                        MenuItem::action("Edit server…", edit),
                    ]);
                } else {
                    items.push(MenuItem::Separator);
                }
                items.extend([
                    MenuItem::action("Rename", rename),
                    self.icon_items(entry.icon, "Automatic", set, cx),
                ]);
            }
            Err(error) => {
                let full = self.own.folder.as_ref().map(|f| f.full_path(&item.file));
                let edit = with(&this, move |_, _, cx| {
                    if let Some(full) = &full {
                        cx.open_with_system(full);
                    }
                });
                items.push(MenuItem::label(error.clone()));
                items.push(MenuItem::action("Open the file of this entry", edit));
            }
        }
        for (name, down) in [("Move up", false), ("Move down", true)] {
            let file = item.file.clone();
            let step = with(&this, move |this, _, cx| this.step_entry(&file, down, cx));
            let can = self.next_place(&item, down).is_some();
            items.push(MenuItem::action(name, step).enabled(can));
        }
        let sections = self.sections();
        let mut targets = Vec::new();
        if !self.own.files.categories.is_empty() {
            let categories = sections.iter().filter_map(|id| category_of(id));
            let categories = categories.filter_map(|dir| self.own.files.category(dir));
            let categories = categories.map(|c| (Some(c.dir.clone()), c.name.clone()));
            let none = (None, "No category".to_string());
            targets.extend([none].into_iter().chain(categories).map(|(dir, name)| {
                let is_here = dir.as_deref() == item.category();
                let file = item.file.clone();
                let place = with(&this, move |this, _, cx| {
                    if !is_here {
                        this.place_entry(&file, dir.as_deref(), None, cx);
                    }
                });
                MenuItem::action(name, place).checked(is_here)
            }));
        }
        items.push(MenuItem::submenu("Move to category", targets));
        items.push(MenuItem::Separator);
        let file = item.file.clone();
        let remove = with(&this, move |this, _, cx| this.remove_entry(&file, cx));
        items.push(MenuItem::action("Remove from sidebar", remove));
        items.push(MenuItem::label(match item.server() {
            Some(_) => "Its files stay, its password is forgotten",
            None => "The folder itself stays",
        }));
        self.show_menu(items, event.position, window, cx);
    }

    // Dragging

    fn spot(&self, cx: &App) -> Option<&Spot> {
        self.own.spot.as_ref().filter(|_| cx.has_active_drag())
    }

    /// Follows the mouse over one part of the sidebar. `spot` gets whether it is in the lower
    /// half.
    fn drag_over<T: 'static>(
        &mut self,
        event: &DragMoveEvent<T>,
        spot: impl Fn(bool) -> Spot,
        cx: &mut Context<Self>,
    ) {
        let (area, at) = (event.bounds, event.event.position);
        let now = if area.contains(&at) {
            Some(spot(at.y > area.center().y))
        } else {
            // Only the part that showed the marker removes it.
            let own = [Some(spot(false)), Some(spot(true))];
            if !own.contains(&self.own.spot) {
                return;
            }
            None
        };
        if self.own.spot != now {
            self.own.spot = now;
            cx.notify();
        }
    }

    fn drop_entry(&mut self, file: &Path, cx: &mut Context<Self>) {
        let (category, before) = match self.own.spot.take() {
            Some(Spot::Into(category)) => (category, None),
            Some(Spot::Beside { file, after }) => {
                let Some(target) = self.own.files.find(&file) else {
                    return;
                };
                let category = target.category().map(String::from);
                let items = self.own.files.items_in(category.as_deref());
                let ix = items.iter().position(|item| item.file == file);
                let before = ix.and_then(|ix| items.get(ix + usize::from(after)));
                let before = before.map(file_name);
                (category, before)
            }
            _ => return cx.notify(),
        };
        self.place_entry(file, category.as_deref(), before.as_deref(), cx);
    }

    fn drop_section(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(Spot::Section { id: target, after }) = self.own.spot.take() {
            let mut others = self.sections();
            others.retain(|known| known != id);
            if let Some(ix) = others.iter().position(|known| *known == target) {
                self.place_section(id, ix + usize::from(after), cx);
            }
        }
        cx.notify();
    }

    // Drawing

    /// My PC and what is below it without a category.
    pub(super) fn top_places(
        &self,
        my_pc: Stateful<Div>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_target = self.spot(cx) == Some(&Spot::Into(None));
        let my_pc = self
            .takes_entries(my_pc, None, cx)
            .when(is_target, |item| item.child(marker(true, 0., theme)));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(1.))
            .child(my_pc)
            .children(self.own_entries(None, theme, cx))
    }

    /// Dragged entries go to the end of `category`.
    fn takes_entries(
        &self,
        part: Stateful<Div>,
        category: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let category = category.map(String::from);
        part.on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<DraggedItem>, _, cx| {
                this.drag_over(event, |_| Spot::Into(category.clone()), cx);
            }),
        )
        .on_drop(cx.listener(|this, dragged: &DraggedItem, _, cx| {
            this.drop_entry(&dragged.0, cx);
        }))
    }

    /// The entries of a category, or those without one.
    pub(super) fn own_entries(
        &self,
        category: Option<&str>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let items = self.own.files.items_in(category);
        if items.is_empty() && category.is_some() {
            let hint = div()
                .id("empty category")
                .h(px(34.))
                .flex_none()
                .px(px(12.))
                .flex()
                .items_center()
                .text_size(px(12.))
                .text_color(theme.muted.alpha(0.7))
                .child("No folders yet");
            return vec![self.takes_entries(hint, category, cx).into_any_element()];
        }
        let row = |item| self.own_entry(item, theme, cx).into_any_element();
        items.iter().map(row).collect()
    }

    fn own_entry(&self, item: &Item, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let page = item.path().map(|path| Page::Folder(path.into()));
        let page = page.or_else(|| self.server_page(item));
        let open = page.as_ref() == Some(&self.page) || self.is_server_open(item);
        let (dot, state) = self.server_state(item, theme).unzip();
        let problem = self.place_problem(item);
        let is_faded = problem.is_some();
        let input = self.input_of(&Editing::Entry(item.file.clone()));
        let entry = item.entry.as_ref().ok();
        let color = entry.and_then(|entry| theme.named(entry.color?));
        let color = color.unwrap_or(if open { theme.accent } else { theme.muted });
        let disk = self
            .disks
            .iter()
            .find(|disk| Some(&*disk.path) == item.path());
        let path = item.path().map(|path| path.display().to_string());
        let note = problem.or(path).or(state).unwrap_or_default();
        let id = SharedString::from(format!("own {}", crate::paths::slashed(&item.file)));
        let name = SharedString::from(item.name.clone());
        let (label, file) = (name.clone(), item.file.clone());
        let marked = match self.spot(cx) {
            Some(Spot::Beside { file, after }) if *file == item.file => Some(*after),
            _ => None,
        };
        let is_editing = input.is_some();
        let line = div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .when(is_faded && !is_editing, |line| line.opacity(0.5))
            .child(self.icons.draw(self.place_icon(item), 18., color))
            .child(match input {
                Some(input) => name_field(input, theme),
                None => div().flex_1().min_w_0().truncate().child(name),
            })
            .children(
                disk.filter(|_| !is_editing)
                    .map(|disk| disk_part(disk, theme)),
            )
            .children(dot.filter(|_| !is_editing));
        div()
            .debug_selector(|| id.to_string())
            .id(id)
            .relative()
            .h(px(34.))
            .flex_none()
            .px(px(12.))
            .rounded(px(8.))
            .map(|row| {
                if open {
                    row.bg(theme.hover)
                } else if item.entry.is_err() {
                    row.text_color(theme.muted)
                } else {
                    row.text_color(theme.muted)
                        .hover(|row| row.bg(theme.raised).text_color(theme.text))
                }
            })
            .child(line)
            .children(marked.map(|after| marker(after, 0., theme)))
            .when(!is_editing, |row| {
                row.tooltip(tip(note))
                    .on_drag(DraggedItem(file.clone()), move |_, at, _, cx| {
                        let name = label.clone();
                        cx.new(|_| Dragged { name, at })
                    })
                    .when_some(page, |row, page| {
                        row.cursor_pointer()
                            .on_mouse_down(MouseButton::Middle, self.tab_click(page.clone(), cx))
                            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
                    })
            })
            .on_mouse_down(MouseButton::Right, {
                let file = file.clone();
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.show_entry_items(&file, event, window, cx);
                })
            })
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedItem>, _, cx| {
                    let beside = |after| Spot::Beside {
                        file: file.clone(),
                        after,
                    };
                    this.drag_over(event, beside, cx);
                }),
            )
            .on_drop(cx.listener(|this, dragged: &DraggedItem, _, cx| {
                this.drop_entry(&dragged.0, cx);
            }))
    }

    /// A section with everything that belongs to it: the place for dragged sections, and what
    /// is asked or typed there.
    pub(super) fn section_frame(
        &self,
        id: &str,
        title: Stateful<Div>,
        list: impl IntoElement,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let marked = match self.spot(cx) {
            Some(Spot::Section { id: at, after }) if at == id => Some(*after),
            _ => None,
        };
        let dir = category_of(id);
        let input = dir.and_then(|dir| self.input_of(&Editing::Category(dir.into())));
        let title = match (input, dir) {
            (Some(input), _) => title_field(input, theme).into_any_element(),
            (None, Some(dir)) => {
                let into = Spot::Into(Some(dir.into()));
                let is_target = self.spot(cx) == Some(&into);
                let title = title.when(is_target, |title| {
                    title.bg(theme.selected).text_color(theme.text)
                });
                self.takes_entries(title, Some(dir), cx).into_any_element()
            }
            (None, None) => title.into_any_element(),
        };
        let target = id.to_string();
        let removing = self.own.removing.as_ref();
        let removing = removing.filter(|(asked, _)| Some(asked.as_str()) == dir);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .child(title)
            .children(removing.map(|(dir, focus)| self.question(dir, focus, theme, cx)))
            .child(list)
            // In the middle of the space between two sections.
            .children(marked.map(|after| marker(after, 8., theme)))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedSection>, _, cx| {
                    let beside = |after| Spot::Section {
                        id: target.clone(),
                        after,
                    };
                    this.drag_over(event, beside, cx);
                }),
            )
            .on_drop(cx.listener(|this, dragged: &DraggedSection, _, cx| {
                this.drop_section(&dragged.0, cx);
            }))
    }

    /// The field for the name of a category that is added behind the section `after`.
    pub(super) fn new_category(&self, after: Option<&str>, theme: Theme) -> Option<Div> {
        let what = Editing::NewCategory(after.map(String::from));
        Some(title_field(self.input_of(&what)?, theme))
    }

    fn question(
        &self,
        dir: &str,
        focus: &FocusHandle,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let category = self.own.files.category(dir);
        let text = category.map(removal_text).unwrap_or_default();
        let own = dir.to_string();
        let keep = action_button("Keep", false, true, theme)
            .track_focus(focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.own.removing = None;
                cx.notify();
            }));
        let remove = danger_button("Remove", theme)
            .on_click(cx.listener(move |this, _, _, cx| this.remove_category(&own, cx)));
        div()
            .id("sidebar question")
            .debug_selector(|| "sidebar question".into())
            .my(px(4.))
            .p(px(12.))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .rounded(px(8.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .line_height(px(17.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.own.removing = None;
                    cx.notify();
                }
            }))
            .child(text)
            .child(div().flex().gap(px(8.)).child(keep).child(remove))
    }

    /// The name and icon of a section. A category only has the icon the user chose.
    pub fn section_label(&self, id: &str) -> (String, Option<Icon>) {
        let category = category_of(id).and_then(|dir| self.own.files.category(dir));
        match category {
            Some(category) => (category.name.clone(), category.icon),
            None => {
                let icon = match id {
                    PERSONAL => Icon::User,
                    CLOUDS => Icon::Cloud,
                    _ => Icon::Disk,
                };
                (super::view::section_name(id), Some(icon))
            }
        }
    }

    pub(super) fn section_problem(&self, id: &str) -> Option<String> {
        let category = self.own.files.category(category_of(id)?)?;
        category.problem.clone()
    }
}

/// Asked before a category is removed.
pub fn removal_text(category: &files::Category) -> String {
    let name = &category.name;
    match category.items.len() {
        0 => format!("Remove the category “{name}”?"),
        1 => format!(
            "Remove the category “{name}” and its entry from the sidebar? The folder itself stays."
        ),
        count => format!(
            "Remove the category “{name}” and its {count} entries from the sidebar? The folders \
             themselves stay."
        ),
    }
}

/// Icons that make sense for a folder, with their names.
pub const PLACE_ICONS: [(Icon, &str); 48] = [
    (Icon::Folder, "Folder"),
    (Icon::Home, "House"),
    (Icon::Desktop, "Desktop"),
    (Icon::Documents, "Documents"),
    (Icon::Text, "Text"),
    (Icon::Pictures, "Pictures"),
    (Icon::Music, "Music"),
    (Icon::Videos, "Videos"),
    (Icon::Downloads, "Downloads"),
    (Icon::Archive, "Archive"),
    (Icon::Code, "Code"),
    (Icon::Terminal, "Terminal"),
    (Icon::Settings, "Gear"),
    (Icon::Lock, "Lock"),
    (Icon::Computer, "Computer"),
    (Icon::Disk, "Disk"),
    (Icon::Usb, "USB drive"),
    (Icon::Cloud, "Cloud"),
    (Icon::Server, "Server"),
    (Icon::User, "Person"),
    (Icon::Star, "Star"),
    (Icon::Heart, "Heart"),
    (Icon::Work, "Work"),
    (Icon::Games, "Games"),
    (Icon::Book, "Book"),
    (Icon::Camera, "Camera"),
    (Icon::Phone, "Phone"),
    (Icon::School, "School"),
    (Icon::Globe, "Globe"),
    (Icon::Key, "Key"),
    (Icon::Calendar, "Calendar"),
    (Icon::Mail, "Mail"),
    (Icon::Chat, "Chat"),
    (Icon::Art, "Art"),
    (Icon::Tools, "Tools"),
    (Icon::Money, "Money"),
    (Icon::Package, "Package"),
    (Icon::Branch, "Git branch"),
    (Icon::Nextcloud, "Nextcloud"),
    (Icon::OwnCloud, "ownCloud"),
    (Icon::Dropbox, "Dropbox"),
    (Icon::GoogleDrive, "Google Drive"),
    (Icon::OneDrive, "OneDrive"),
    (Icon::ICloud, "iCloud"),
    (Icon::BoxCloud, "Box"),
    (Icon::Mega, "MEGA"),
    (Icon::ProtonDrive, "Proton Drive"),
    (Icon::Seafile, "Seafile"),
];

/// The line that shows where something dragged would go.
fn marker(after: bool, distance: f32, theme: Theme) -> Div {
    let line = div()
        .absolute()
        .left(px(4.))
        .right(px(4.))
        .h(px(2.))
        .rounded(px(1.))
        .bg(theme.accent);
    if after {
        line.bottom(px(-1.5 - distance))
    } else {
        line.top(px(-1.5 - distance))
    }
}

fn name_field(input: Entity<Input>, theme: Theme) -> Div {
    div()
        .debug_selector(|| "sidebar name".into())
        .flex_1()
        .min_w_0()
        .h(px(26.))
        .ml(px(-7.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .bg(theme.panel)
        .border_1()
        .border_color(theme.accent)
        .text_color(theme.text)
        .child(input)
}

/// In place of the title of a category.
fn title_field(input: Entity<Input>, theme: Theme) -> Div {
    div()
        .h(px(28.))
        .flex_none()
        .px(px(12.))
        .flex()
        .items_center()
        .text_size(px(12.))
        .font_weight(FontWeight::NORMAL)
        .child(name_field(input, theme))
}

#[cfg(test)]
#[path = "own_sidebar_tests.rs"]
mod tests;

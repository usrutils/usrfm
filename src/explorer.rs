// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The window: toolbar, sidebar, and the open page.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use gpui::{
    Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, MouseButton, MouseMoveEvent,
    NavigationDirection, Pixels, Point, ScrollStrategy, SharedString, Subscription, Task,
    UniformListScrollHandle, Window, div, prelude::*, px,
};

use crate::actions::*;
use crate::archive_panel::ArchivePanel;
use crate::clouds::clouds;
use crate::custom_menu::Node;
use crate::folder_size::folder_size;
use crate::frame::{frame, rounding};
use crate::icon::{Icon, IconSet, Pack, bundled};
use crate::input::{Input, InputEvent};
use crate::keymap::{self, first_key};
use crate::listing::{self, Entry};
use crate::menu::Menu;
use crate::motion::fade_in;
use crate::overrides::Overrides;
use crate::path_dialog::{PathDialog, PathDialogEvent, Wanted};
use crate::paths::Paths;
use crate::places::{Disk, Place, disks, user_folders};
use crate::remote::is_address;
use crate::root;
use crate::settings::{self, Settings, StartPage, View};
use crate::settings_page::{self, Slider};
use crate::state::State;
use crate::theme::{self, SANS, Theme};
use crate::thumbs::Thumbs;
use crate::typing::Typing;
use crate::widgets::starts_move;
use crate::wormhole_panel::WormholePanel;
use server_page::Servers;

/// Binds the keys of the settings. Text fields and menus keep their own keys.
fn bind_keys(keymap: &settings::Keymap, cx: &mut gpui::App) -> Vec<String> {
    let mut fixed = crate::input::keys();
    fixed.extend(crate::menu::keys());
    let problems = keymap::apply(keymap, fixed, cx);
    crate::plugins::bind_keys(keymap, cx);
    problems
}

const RECENT_SHOWN: usize = 6;
/// More rows than any folder has.
const FAR_UP: isize = isize::MIN / 2;
const FAR_DOWN: isize = isize::MAX / 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Computer,
    Folder(PathBuf),
    /// A folder on a server, with its address.
    Remote(PathBuf),
    Settings,
}

pub struct Explorer {
    pub page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    /// Everything in the folder; `shown` holds the indexes that are listed.
    entries: Vec<Entry>,
    shown: Vec<usize>,
    /// How many of `entries` belong to the folder itself. After them come those of folders that
    /// are opened in place.
    top: usize,
    /// How many entries after `top` were found below this folder.
    found: Option<usize>,
    expanded: HashMap<PathBuf, Range<usize>>,
    /// For each of `shown`: inside how many opened folders it is.
    depths: Vec<usize>,
    /// Number of entries that are not shown because they are hidden files.
    hidden: usize,
    facts: HashMap<PathBuf, Fact>,
    /// User names by number.
    owners: HashMap<u32, String>,
    /// How the open folder is shown.
    view: View,
    overrides: Option<Overrides>,
    /// How the open folder is sorted: the column, and whether it is descending.
    order: (settings::Column, bool),
    /// Indexes into `shown`.
    selected: BTreeSet<usize>,
    /// Where the keyboard is, and where a selection with Shift starts.
    cursor: Option<usize>,
    anchor: usize,
    press: Option<Press>,
    /// Selected once the folder is read.
    select_path: Option<PathBuf>,
    /// Like `select_path`, for everything that a job has made.
    select_made: Vec<PathBuf>,
    loading: bool,
    /// Counts up with every read, so a slow old one cannot replace a newer one.
    read: usize,
    error: Option<String>,
    /// The error is about missing permission.
    is_locked: bool,
    pub folders: Vec<Place>,
    /// Found in the background, empty until then.
    pub clouds: Vec<Place>,
    pub disks: Vec<Disk>,
    /// Number of visible entries in the user folders.
    counts: HashMap<PathBuf, usize>,
    /// Content of folders, when the settings ask for it.
    sizes: HashMap<PathBuf, u64>,
    stop_sizes: Arc<AtomicBool>,
    thumbs: Option<Thumbs>,
    pictures: Pictures,
    /// First entry in the strip of the gallery.
    strip: usize,
    list_width: Pixels,
    resizing: Option<Resize>,
    /// Open while the path is edited.
    address: Option<(Entity<Input>, Subscription)>,
    search: Option<Search>,
    tabs: tabs::Tabs,
    typing: Typing,
    typed_misses: bool,
    typing_ends: Option<Task<()>>,
    /// The dialog that asks for a folder or file, and what to do with the answer.
    path_dialog: Option<(Entity<PathDialog>, Subscription)>,
    path_answer: Option<PathAnswer>,
    menu: Option<(Entity<Menu>, Subscription)>,
    menu_nodes: Vec<Node>,
    /// Own categories and folders in the sidebar.
    pub own: OwnSidebar,
    servers: Servers,
    wormhole: Option<(Entity<WormholePanel>, Subscription)>,
    previews: Previews,
    work: Work,
    watch: watch::Watch,
    overview: overview::Overview,
    recent_files: Vec<PathBuf>,
    archive: Option<(Entity<ArchivePanel>, Subscription)>,
    plugins: PluginParts,
    /// The path was just copied.
    copied: bool,
    pub recent: Vec<PathBuf>,
    state: Option<State>,
    pub paths: Option<Paths>,
    /// What the window shows. Differs from `saved` while the settings page has changes.
    pub settings: Settings,
    /// What the settings file holds.
    saved: Settings,
    /// Set while the settings file cannot be read or written.
    pub settings_error: Option<String>,
    problem: Option<String>,
    pub settings_view: settings_page::View,
    pub packs: Vec<Pack>,
    pub icons: Rc<IconSet>,
    pub menu_open: bool,
    /// The click that closes the menu can also hit the button that opens it.
    pub menu_just_closed: bool,
    pub dragging: Option<Slider>,
    pub slider_bounds: [Rc<Cell<Bounds<Pixels>>>; Slider::COUNT],
    /// The title bar was pressed; moving the mouse now moves the window.
    moving: Option<Point<Pixels>>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

impl Explorer {
    pub fn select_when_read(&mut self, path: Option<PathBuf>) {
        self.select_path = path;
    }

    pub fn new(
        start: Option<Page>,
        paths: Option<Paths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (settings, settings_error) = match paths.as_ref().map(|p| settings::load(&p.settings)) {
            Some(Ok(settings)) => (settings, None),
            Some(Err(error)) => (Settings::default(), Some(error)),
            None => (Settings::default(), None),
        };
        theme::choose(&settings.appearance);
        crate::format::choose_sizes(settings.sizes);
        crate::kinds::choose(settings.types.clone());
        // Tests look at the window at once.
        cx.set_reduce_motion(cfg!(test) || !settings.appearance.animations);
        crate::parts::choose(&settings.plugins);
        for problem in bind_keys(&settings.keymap, cx) {
            eprintln!("usrfm: {problem}");
        }
        let packs = bundled();
        let icons = Rc::new(IconSet::new(&packs, &settings.icons));
        let mut explorer = Self {
            page: Page::Computer,
            back: Vec::new(),
            forward: Vec::new(),
            entries: Vec::new(),
            shown: Vec::new(),
            top: 0,
            found: None,
            expanded: HashMap::new(),
            depths: Vec::new(),
            hidden: 0,
            facts: HashMap::new(),
            owners: owners(),
            view: settings.view,
            overrides: None,
            order: Default::default(),
            selected: BTreeSet::new(),
            cursor: None,
            anchor: 0,
            press: None,
            select_path: None,
            select_made: Vec::new(),
            loading: false,
            read: 0,
            error: None,
            is_locked: false,
            folders: user_folders(),
            clouds: Vec::new(),
            disks: Vec::new(),
            counts: HashMap::new(),
            sizes: HashMap::new(),
            stop_sizes: Arc::default(),
            thumbs: None,
            pictures: Pictures::default(),
            strip: 0,
            list_width: px(900.),
            resizing: None,
            address: None,
            search: None,
            tabs: tabs::Tabs::new(),
            typing: Typing::default(),
            typed_misses: false,
            typing_ends: None,
            path_dialog: None,
            path_answer: None,
            menu: None,
            menu_nodes: Vec::new(),
            own: OwnSidebar::new(paths.as_ref()),
            servers: Servers::new(cx),
            wormhole: None,
            previews: Previews::new(cx),
            work: Work::new(window, cx),
            watch: Default::default(),
            overview: Default::default(),
            recent_files: Vec::new(),
            archive: None,
            plugins: PluginParts::new(paths.as_ref(), window, cx),
            copied: false,
            recent: Vec::new(),
            state: None,
            icons: icons.clone(),
            packs,
            paths,
            saved: settings.clone(),
            settings_view: settings_page::View::new(&settings, icons, window, cx),
            settings,
            settings_error,
            problem: None,
            menu_open: false,
            menu_just_closed: false,
            dragging: None,
            slider_bounds: Default::default(),
            moving: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        };
        // Tests decide themselves when something changes.
        if cfg!(not(test)) {
            explorer.start_watching(cx);
        }
        explorer.load_recent();
        explorer.load_places(cx);
        explorer.open_thumbs(cx);
        explorer.load_menu(cx);
        explorer.load_sidebar(cx);
        explorer.switch_plugins(cx);
        explorer.look_for_plugins(cx);
        let start = start.unwrap_or_else(|| explorer.start_page());
        explorer.show(start, cx);
        crate::report::remember(&crate::report::details(&explorer.settings, window, cx));
        window.focus(&explorer.focus, cx);
        window.on_window_should_close(cx, crate::operations::may_close);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        // The focused button of a page is gone when another page opens.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        // Picks up hand edits of the settings file and changed disks.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reload_settings(cx);
                this.load_places(cx);
                this.load_menu(cx);
                this.load_sidebar(cx);
                this.look_for_plugins(cx);
            }
        })
        .detach();
        explorer
    }

    fn start_page(&self) -> Page {
        let start = &self.settings.start;
        let folder = match start.page {
            StartPage::MyPc => None,
            StartPage::LastFolder => self.recent.first(),
            StartPage::Folder => start.folder.as_ref(),
        };
        folder.map_or(Page::Computer, |path| Page::Folder(path.clone()))
    }

    // Navigation

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if page == self.page {
            return;
        }
        self.back.push(self.page.clone());
        self.forward.clear();
        self.show(page, cx);
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.turn_to(page, cx);
        self.read_folder(cx);
    }

    /// Clears what belongs to the old page. The folder still has to be read.
    fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.entries.clear();
        self.shown.clear();
        self.top = 0;
        self.found = None;
        self.search = None;
        self.typing.stop();
        self.expanded.clear();
        self.depths.clear();
        self.hidden = 0;
        self.facts.clear();
        self.selected.clear();
        self.cursor = None;
        self.press = None;
        self.work.leave();
        self.plugins.leave();
        self.strip = 0;
        self.address = None;
        self.error = None;
        self.menu_open = false;
        self.choose_view(cx);
        self.choose_order(cx);
        self.follow_system(cx);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.tabs.stay = false;
        cx.notify();
    }

    fn read_folder(&mut self, cx: &mut Context<Self>) {
        self.read += 1;
        self.forget_pictures();
        self.stop_sizes
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Page::Remote(dir) = self.page.clone() {
            return self.read_remote(dir, cx);
        }
        let Page::Folder(dir) = self.page.clone() else {
            self.loading = false;
            return;
        };
        self.loading = true;
        let read = self.read;
        let result = cx.background_spawn({
            let dir = dir.clone();
            let expanded: Vec<_> = self.expanded.keys().cloned().collect();
            async move {
                let entries = listing::read(&dir)?;
                // Folders that are gone or closed to us are not opened again.
                let inside = expanded
                    .into_iter()
                    .filter_map(|path| Some((listing::read(&path).ok()?, path)));
                Ok::<_, std::io::Error>((entries, inside.collect::<Vec<_>>()))
            }
        });
        cx.spawn(async move |this, cx| {
            let result = result.await;
            this.update(cx, |this, cx| {
                if this.read != read {
                    return;
                }
                this.loading = false;
                let offset = this.held_scroll();
                // The indexes belong to the old entries, so look the paths up again.
                let selected = this.selected_paths();
                let selected: std::collections::HashSet<_> = selected
                    .into_iter()
                    .chain(this.select_path.take())
                    .chain(std::mem::take(&mut this.work.select))
                    .chain(std::mem::take(&mut this.select_made))
                    .collect();
                this.expanded.clear();
                this.found = None;
                this.facts.clear();
                this.is_locked = false;
                match result {
                    Ok((entries, inside)) => {
                        this.top = entries.len();
                        this.entries = entries;
                        for (entries, path) in inside {
                            this.add_children(path, entries);
                        }
                        this.error = None;
                        this.remember(&dir);
                    }
                    Err(error) => {
                        this.entries.clear();
                        this.top = 0;
                        this.is_locked = error.kind() == std::io::ErrorKind::PermissionDenied;
                        this.error = Some(if this.is_locked {
                            "You do not have permission to open this folder".into()
                        } else {
                            format!("Cannot open this folder: {}", reason(&error))
                        });
                    }
                }
                this.selected.clear();
                this.filter();
                let is_selected =
                    |ix: &usize| selected.contains(&this.entries[this.shown[*ix]].path);
                this.selected = (0..this.shown.len()).filter(is_selected).collect();
                this.cursor = this.selected.first().copied();
                this.anchor = this.cursor.unwrap_or(0);
                if let Some(ix) = this.cursor.filter(|_| this.selected.len() == 1) {
                    this.select_only(ix, cx);
                }
                this.scroll_to_cursor();
                if let Some(offset) = offset {
                    this.hold_scroll(offset);
                }
                this.watch_folders(cx);
                this.add_up_folders(false, cx);
                this.read_facts(cx);
                this.search_again(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn go_back(&mut self, _: &GoBack, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.back.pop() {
            self.forward.push(self.page.clone());
            self.show(page, cx);
        }
    }

    fn go_forward(&mut self, _: &GoForward, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.forward.pop() {
            self.back.push(self.page.clone());
            self.show(page, cx);
        }
    }

    fn parent(&self) -> Option<Page> {
        match &self.page {
            Page::Folder(dir) => Some(match dir.parent() {
                Some(parent) => Page::Folder(parent.to_path_buf()),
                None => Page::Computer,
            }),
            Page::Remote(dir) => {
                let around = crate::remote::address::parent(dir);
                Some(around.map_or(Page::Computer, Page::Remote))
            }
            _ => None,
        }
    }

    fn go_up(&mut self, _: &GoUp, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.parent() {
            self.go(page, cx);
        }
    }

    fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        self.folders = user_folders();
        self.forget_plugin_values();
        self.load_places(cx);
        self.load_sidebar(cx);
        self.read_folder(cx);
        cx.notify();
    }

    fn open_selected(&mut self, _: &Open, _: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            // Lets Enter press the focused button on the settings page.
            cx.propagate();
            return;
        };
        if entry.is_dir {
            return self.go(Page::of(entry.path.clone()), cx);
        }
        let is_file =
            |ix: &usize| Some(self.entries.get(*self.shown.get(*ix)?)?).filter(|e| !e.is_dir);
        let files: Vec<_> = self.selected.iter().filter_map(is_file).collect();
        for path in files
            .into_iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>()
        {
            self.open_file(&path, cx);
        }
    }

    fn open_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        if is_address(path) {
            return self.open_from_server(path, cx);
        }
        let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase());
        let program = extension.and_then(|e| self.settings.open.programs.get(&e).cloned());
        match program.as_deref() {
            Some([program, args @ ..]) => {
                let args = crate::apps::with_file(args, path);
                let dir = path.parent().unwrap_or(path);
                if let Err(error) = crate::launch::spawn(program, args, dir) {
                    self.report(format!("Cannot start {program}: {error}"), cx);
                }
            }
            _ => cx.open_with_system(path),
        }
        if self.settings.recent
            && let Some(state) = self.state()
        {
            if let Err(error) = state.add_recent_file(path) {
                eprintln!("usrfm: cannot save a recent file: {error}");
            }
            self.load_recent();
        }
    }

    /// Shows a problem at the bottom of the window for a while.
    pub fn report(&mut self, problem: String, cx: &mut Context<Self>) {
        self.problem = Some(problem.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(8)).await;
            this.update(cx, |this, cx| {
                if this.problem.as_ref() == Some(&problem) {
                    this.problem = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks for a folder or file in a dialog of usrfm.
    pub fn ask_path(
        &mut self,
        wanted: Wanted,
        start: Option<PathBuf>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = start.or_else(|| self.dir()).or_else(std::env::home_dir);
        let places = self
            .folders
            .iter()
            .map(|place| (place.name.clone(), place.path.clone(), place.icon));
        let disks = self
            .disks
            .iter()
            .map(|disk| (disk.name.clone().into(), disk.path.clone(), Icon::Disk));
        let places = places.chain(disks).collect();
        let (icons, hidden) = (self.icons.clone(), self.settings.show_hidden);
        let dialog = cx.new(|cx| {
            let start = start.unwrap_or_else(|| "/".into());
            PathDialog::new(wanted, start, places, hidden, icons, window, cx)
        });
        let before = window.focused(cx);
        let events = cx.subscribe_in(&dialog, window, move |this, _, event, window, cx| {
            this.path_dialog = None;
            let then = this.path_answer.take();
            window.focus(before.as_ref().unwrap_or(&this.focus), cx);
            if let (PathDialogEvent::Chosen(path), Some(then)) = (event, then) {
                then(this, path.clone(), window, cx);
            }
            cx.notify();
        });
        self.path_dialog = Some((dialog, events));
        self.path_answer = Some(Box::new(then));
        cx.notify();
    }

    // Address

    /// The path that belongs to the open page.
    fn address_text(&self) -> Option<PathBuf> {
        match &self.page {
            Page::Computer => None,
            Page::Folder(dir) | Page::Remote(dir) => Some(dir.clone()),
            Page::Settings => Some(self.paths.as_ref()?.settings.clone()),
        }
    }

    fn copy_address(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.address_text() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(
            path.to_string_lossy().into_owned(),
        ));
        self.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn edit_address(&mut self, _: &EditAddress, window: &mut Window, cx: &mut Context<Self>) {
        if self.address.is_some() {
            return;
        }
        // The search has the place of the path.
        self.close_search(window, cx);
        let path = self.address_text().unwrap_or_default();
        let text = path.to_string_lossy().into_owned();
        let input = cx.new(|cx| Input::new(text, "Type or paste a path", cx));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Submit => this.submit_address(window, cx),
            InputEvent::Cancel => this.close_address(window, cx),
        });
        input.update(cx, |input, cx| input.select_all_text(cx));
        window.focus(&input.focus_handle(cx), cx);
        self.address = Some((input, events));
        cx.notify();
    }

    fn close_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.address = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn submit_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((input, _)) = &self.address else {
            return;
        };
        let input = input.clone();
        let old = self.address_text();
        let text = input.read(cx).text().to_string();
        if text.is_empty()
            || old
                .as_ref()
                .is_some_and(|old| old.to_string_lossy() == text)
        {
            return self.close_address(window, cx);
        }
        if self.go_to_address(&text, &input, window, cx) {
            return;
        }
        let base = match &self.page {
            Page::Folder(dir) => Some(dir.clone()),
            _ => std::env::home_dir(),
        };
        let path = typed_path(&text, base.as_deref(), std::env::home_dir().as_deref());
        // A network drive that does not answer must not stop the window.
        let checked = path.clone();
        let is_dir =
            cx.background_spawn(async move { std::fs::metadata(checked).map(|m| m.is_dir()) });
        cx.spawn_in(window, async move |this, cx| {
            let is_dir = is_dir.await;
            this.update_in(cx, |this, window, cx| {
                // Closed or opened again in the meantime.
                if this.address.as_ref().is_none_or(|(open, _)| *open != input) {
                    return;
                }
                let page = match (is_dir, path.parent()) {
                    (Ok(true), _) => Page::Folder(path),
                    (Ok(false), Some(parent)) => {
                        this.select_path = Some(path.clone());
                        Page::Folder(parent.to_path_buf())
                    }
                    _ => return input.update(cx, |input, cx| input.set_error(true, cx)),
                };
                this.close_address(window, cx);
                if this.page == page {
                    this.read_folder(cx);
                }
                this.go(page, cx);
            })
            .ok();
        })
        .detach();
    }

    fn toggle_hidden(&mut self, _: &ToggleHidden, _: &mut Window, cx: &mut Context<Self>) {
        let show = !self.settings.show_hidden;
        self.change_now(|settings| settings.show_hidden = show, cx);
    }

    fn go_to_my_pc(&mut self, _: &GoToMyPc, _: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Computer, cx);
    }

    fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Settings, cx);
    }

    fn save_settings_page(&mut self, _: &SaveSettings, _: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Settings && self.has_unsaved_settings() {
            self.save_settings(cx);
        }
    }

    // Data

    fn open_thumbs(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.paths.as_ref().map(|paths| paths.cache.clone()) else {
            return;
        };
        let opened = cx.background_spawn(async move { Thumbs::open(&dir) });
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            this.update(cx, |this, cx| {
                match opened {
                    Ok(thumbs) => this.thumbs = Some(thumbs),
                    Err(error) => eprintln!("usrfm: no previews: {error}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// One folder after the other, so the disk stays usable. Leaving the folder stops it.
    /// `only_new` skips folders whose size is known.
    fn add_up_folders(&mut self, only_new: bool, cx: &mut Context<Self>) {
        self.stop_sizes
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if !self.settings.folder_sizes {
            return;
        }
        let stop = Arc::<AtomicBool>::default();
        self.stop_sizes = stop.clone();
        let is_folder = |ix: &&usize| {
            let entry = &self.entries[**ix];
            entry.is_dir && !is_address(&entry.path)
        };
        let folders = self.shown.iter().filter(is_folder);
        let folders: Vec<_> = folders
            .map(|&ix| self.entries[ix].path.clone())
            .filter(|path| !only_new || !self.sizes.contains_key(path))
            .collect();
        cx.spawn(async move |this, cx| {
            for path in folders {
                let (dir, stopped) = (path.clone(), stop.clone());
                let size = cx.background_spawn(async move {
                    // A link counts with the folder it points to.
                    let dir = dir.canonicalize().unwrap_or(dir);
                    folder_size(&dir, &stopped)
                });
                let Some(size) = size.await else { return };
                let shown = this.update(cx, |this, cx| {
                    this.sizes.insert(path, size);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                if this.order.0 == settings::Column::Size {
                    this.filter();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn load_places(&mut self, cx: &mut Context<Self>) {
        let folders: Vec<_> = self
            .folders
            .iter()
            .map(|place| place.path.clone())
            .collect();
        let loaded = cx.background_spawn(async move {
            // Tests must not depend on the programs of this computer.
            let clouds = if cfg!(test) { Vec::new() } else { clouds() };
            let count = |path: PathBuf| Some((listing::count(&path)?, path));
            let folders = folders.into_iter();
            let folders = folders.chain(clouds.iter().map(|cloud| cloud.path.clone()));
            let counts: HashMap<_, _> = folders
                .filter_map(count)
                .map(|(count, path)| (path, count))
                .collect();
            let mut disks = disks();
            disks.retain(|disk| clouds.iter().all(|cloud| cloud.path != disk.path));
            (disks, clouds, counts)
        });
        cx.spawn(async move |this, cx| {
            let (disks, clouds, counts) = loaded.await;
            this.update(cx, |this, cx| {
                if this.disks != disks || this.clouds != clouds || this.counts != counts {
                    this.disks = disks;
                    this.clouds = clouds;
                    this.counts = counts;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens the database when it is first needed. Recents are a convenience, so a
    /// broken database only costs the list.
    fn state(&mut self) -> Option<&State> {
        if self.state.is_none() {
            match State::open(&self.paths.as_ref()?.state) {
                Ok(state) => self.state = Some(state),
                Err(error) => eprintln!("usrfm: cannot open the state database: {error}"),
            }
        }
        self.state.as_ref()
    }

    /// Opened when it is needed first.
    fn overrides(&mut self) -> Option<&Overrides> {
        if self.overrides.is_none() {
            let path = &self.paths.as_ref()?.settings;
            match Overrides::open(&path.with_file_name("overrides.db")) {
                Ok(overrides) => self.overrides = Some(overrides),
                Err(error) => eprintln!("usrfm: cannot open overrides.db: {error}"),
            }
        }
        self.overrides.as_ref()
    }

    /// Every folder looks like the settings say again.
    pub fn forget_views(&mut self, cx: &mut Context<Self>) {
        if let Some(Err(error)) = self.overrides().map(Overrides::clear) {
            self.report(format!("Cannot forget the views and orders: {error}"), cx);
        }
        self.choose_view(cx);
        self.choose_order(cx);
    }

    fn load_recent(&mut self) {
        (self.recent, self.recent_files) = Default::default();
        if self.settings.recent
            && let Some(state) = self.state()
        {
            let files = state.recent_files(RECENT_SHOWN).unwrap_or_default();
            self.recent = state.recent(RECENT_SHOWN).unwrap_or_default();
            self.recent_files = files;
        }
    }

    fn remember(&mut self, dir: &Path) {
        if self.settings.recent
            && let Some(state) = self.state()
        {
            if let Err(error) = state.add_recent(dir) {
                eprintln!("usrfm: cannot save a recent folder: {error}");
            }
            self.load_recent();
        }
    }

    pub fn clear_recent(&mut self, cx: &mut Context<Self>) {
        if let Some(state) = self.state()
            && let Err(error) = state.clear_recent()
        {
            eprintln!("usrfm: cannot clear recent folders: {error}");
        }
        self.load_recent();
        cx.notify();
    }

    pub fn has_unsaved_settings(&self) -> bool {
        self.settings != self.saved
    }

    pub fn discard_settings(&mut self, cx: &mut Context<Self>) {
        self.apply_settings(self.saved.clone(), cx);
    }

    /// Changes and saves at once, without saving other changes of the settings page.
    pub fn change_now(&mut self, change: impl Fn(&mut Settings), cx: &mut Context<Self>) {
        self.change_layout(change, cx);
        self.write_settings(self.saved.clone(), cx);
    }

    /// Like `change_now`, but without writing the file: for every step while something is dragged.
    fn change_layout(&mut self, change: impl Fn(&mut Settings), cx: &mut Context<Self>) {
        self.change(&change, cx);
        change(&mut self.saved);
    }

    /// Changes settings in the window. Call `save_settings` to keep them.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let mut settings = self.settings.clone();
        change(&mut settings);
        self.apply_settings(settings, cx);
    }

    fn apply_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.settings, settings);
        if old.icons != self.settings.icons {
            self.icons = Rc::new(IconSet::new(&self.packs, &self.settings.icons));
        }
        if old.keymap != self.settings.keymap {
            let problems = bind_keys(&self.settings.keymap, cx);
            if !problems.is_empty() {
                self.report(problems.join("\n"), cx);
            }
        }
        if old.appearance != self.settings.appearance {
            theme::choose(&self.settings.appearance);
            cx.set_reduce_motion(cfg!(test) || !self.settings.appearance.animations);
        }
        if old.sizes != self.settings.sizes {
            crate::format::choose_sizes(self.settings.sizes);
        }
        if old.types != self.settings.types {
            crate::kinds::choose(self.settings.types.clone());
            self.filter();
        }
        if old.show_hidden != self.settings.show_hidden {
            self.filter();
        }
        let order = |all: &Settings| {
            let columns = &all.columns;
            (columns.sort, columns.descending, all.sort_per_folder)
        };
        if order(&old) != order(&self.settings) {
            self.choose_order(cx);
        }
        if old.folder_sizes != self.settings.folder_sizes
            || old.show_hidden != self.settings.show_hidden
        {
            self.add_up_folders(true, cx);
        }
        if old.columns != self.settings.columns || old.show_hidden != self.settings.show_hidden {
            self.read_facts(cx);
        }
        if (old.view, old.view_per_folder) != (self.settings.view, self.settings.view_per_folder) {
            self.choose_view(cx);
        }
        if old.computer != self.settings.computer {
            self.follow_system(cx);
        }
        if old.plugins != self.settings.plugins {
            self.switch_plugins(cx);
        }
        if old.recent != self.settings.recent {
            self.load_recent();
        }
        self.sync_fields(cx);
        if (&old.keymap, &old.icons) != (&self.settings.keymap, &self.settings.icons) {
            self.sync_keymap(cx);
        }
        cx.notify();
    }

    pub fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.write_settings(self.settings.clone(), cx);
    }

    fn write_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let Some(paths) = &self.paths else { return };
        // `save` refuses to touch a file it cannot parse, so a typo never costs the whole file.
        match settings::save(&paths.settings, &settings) {
            Ok(()) => {
                self.settings_error = None;
                #[cfg(target_os = "linux")]
                self.set_autostart(&settings, cx);
                self.saved = settings;
            }
            Err(error) => self.settings_error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// Only when the switch was changed, so an entry the user edited stays as it is.
    #[cfg(target_os = "linux")]
    fn set_autostart(&mut self, new: &Settings, cx: &mut Context<Self>) {
        let is_on = |all: &Settings| all.start.keep_ready && all.start.at_login;
        // Tests must not change the session of whoever runs them.
        if cfg!(test) || crate::paths::is_portable() || is_on(&self.saved) == is_on(new) {
            return;
        }
        if let Err(error) = crate::autostart::set(is_on(new)) {
            self.report(format!("Cannot change what starts at login: {error}"), cx);
        }
    }

    fn end_resize(&mut self, cx: &mut Context<Self>) {
        if self.resizing.take().is_some() {
            self.write_settings(self.saved.clone(), cx);
        }
    }

    fn reload_settings(&mut self, cx: &mut Context<Self>) {
        let Some(paths) = &self.paths else { return };
        match settings::load(&paths.settings) {
            Ok(settings) => {
                self.settings_error = None;
                // Changes that are not saved yet win over the file.
                if !self.has_unsaved_settings() {
                    self.apply_settings(settings.clone(), cx);
                }
                self.saved = settings;
            }
            Err(error) => self.settings_error = Some(error),
        }
        cx.notify();
    }
}

#[path = "computer.rs"]
mod computer;
#[path = "explorer_archive.rs"]
mod explorer_archive;
#[path = "explorer_menu.rs"]
mod explorer_menu;
#[path = "explorer_plugins.rs"]
pub mod explorer_plugins;
#[path = "explorer_properties.rs"]
mod explorer_properties;
#[path = "file_actions.rs"]
mod file_actions;
#[path = "files.rs"]
mod files;
#[path = "operations_view.rs"]
mod operations_view;
#[path = "overview.rs"]
mod overview;
#[path = "own_sidebar.rs"]
pub mod own_sidebar;
#[path = "preview_view.rs"]
mod preview_view;
#[path = "search.rs"]
mod search;
#[path = "server_actions.rs"]
mod server_actions;
#[path = "server_page.rs"]
mod server_page;
#[path = "tabs.rs"]
mod tabs;
#[path = "tree.rs"]
mod tree;
#[path = "view.rs"]
mod view;
#[path = "watch.rs"]
mod watch;

use explorer_plugins::PluginParts;
use file_actions::{Spot, Work};
pub use files::column_name;
use files::{Pictures, Press, Resize};
use own_sidebar::OwnSidebar;
use preview_view::Previews;
use search::Search;
use tree::{Fact, reason};
pub use view::{svg_image, usrfm_logo};

type PathAnswer = Box<dyn FnOnce(&mut Explorer, PathBuf, &mut Window, &mut Context<Explorer>)>;

/// User names by number, for the owner column.
fn owners() -> HashMap<u32, String> {
    #[cfg(unix)]
    {
        let Ok(users) = sysinfo::Users::new_with_refreshed_list() else {
            return HashMap::new();
        };
        let name = |user: &sysinfo::User| (**user.id(), user.name().to_string());
        users.iter().map(name).collect()
    }
    #[cfg(not(unix))]
    HashMap::new()
}

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        // Known before the layout, so the grid never jumps from one width to another.
        let shadow = if rounding(window) > px(0.) {
            px(26.)
        } else {
            px(0.)
        };
        self.list_width = window.viewport_size().width - shadow - px(view::SIDEBAR + 10.);
        self.focus_after_switch(window, cx);
        if self.page == Page::Settings {
            self.look_for_programs(cx);
        }
        self.prepare_preview(window, cx);
        self.continue_rename(window, cx);
        self.continue_servers(window, cx);
        let page = match self.page {
            Page::Computer => self.computer_page(theme, cx),
            Page::Folder(_) | Page::Remote(_) => {
                let page = self.folder_page(theme, cx);
                self.with_preview_pane(page, theme, cx)
            }
            Page::Settings => self.settings_page(theme, window, cx),
        };
        let content =
            self.with_file_actions(div(), cx)
                .track_focus(&self.focus)
                .on_action(cx.listener(Self::go_back))
                .on_action(cx.listener(Self::go_forward))
                .on_action(cx.listener(Self::go_up))
                .on_action(cx.listener(Self::refresh))
                .on_action(cx.listener(Self::go_to_my_pc))
                .on_action(cx.listener(Self::open_terminal))
                .on_action(cx.listener(Self::copy_path))
                .on_action(cx.listener(Self::copy_relative_path))
                .on_action(cx.listener(Self::show_properties))
                .on_action(cx.listener(Self::show_menu_by_key))
                .on_action(cx.listener(|this, _: &SendWormhole, window, cx| {
                    this.send_files(this.selected_paths(), window, cx);
                }))
                .on_action(cx.listener(|this, _: &ReceiveWormhole, window, cx| {
                    let dir = this.dir().or_else(std::env::home_dir);
                    this.receive_files(dir.unwrap_or_default(), window, cx);
                }))
                .on_action(cx.listener(|this, _: &NewWindow, _, cx| {
                    crate::window::open_window(this.open_folder().map(Page::of), cx);
                }))
                .on_action(cx.listener(Self::new_tab))
                .on_action(cx.listener(Self::close_tab))
                .on_action(cx.listener(Self::reopen_tab))
                .on_action(cx.listener(Self::next_tab))
                .on_action(cx.listener(Self::previous_tab))
                .on_action(cx.listener(Self::edit_address))
                .on_action(cx.listener(Self::open_search))
                .on_key_down(cx.listener(Self::type_to_select))
                // Elsewhere these keys belong to the controls of the page.
                .when(self.open_folder().is_some(), |content| {
                    content
                        .on_action(cx.listener(Self::select_all))
                        .on_action(cx.listener(Self::select_none))
                        .on_action(cx.listener(Self::preview_by_key))
                        .on_action(cx.listener(Self::toggle_preview_pane))
                        .on_action(cx.listener(Self::run_plugin_by_key))
                        .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                            this.move_cursor(0, -1, false, cx)
                        }))
                        .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                            this.move_cursor(0, 1, false, cx)
                        }))
                        .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                            if this.view == View::Details {
                                this.step_out(cx);
                            } else {
                                this.move_cursor(-1, 0, false, cx);
                            }
                        }))
                        .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                            if this.view == View::Details {
                                this.step_in(cx);
                            } else {
                                this.move_cursor(1, 0, false, cx);
                            }
                        }))
                        .on_action(cx.listener(|this, _: &SelectFirst, _, cx| {
                            this.move_cursor(0, FAR_UP, false, cx)
                        }))
                        .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                            this.move_cursor(0, FAR_DOWN, false, cx)
                        }))
                        .on_action(cx.listener(|this, _: &ExtendUp, _, cx| {
                            this.move_cursor(0, -1, true, cx)
                        }))
                        .on_action(cx.listener(|this, _: &ExtendDown, _, cx| {
                            this.move_cursor(0, 1, true, cx)
                        }))
                        .on_action(cx.listener(|this, _: &ExtendLeft, _, cx| {
                            this.move_cursor(-1, 0, true, cx)
                        }))
                        .on_action(cx.listener(|this, _: &ExtendRight, _, cx| {
                            this.move_cursor(1, 0, true, cx)
                        }))
                        .on_action(cx.listener(|this, _: &ExtendFirst, _, cx| {
                            this.move_cursor(0, FAR_UP, true, cx)
                        }))
                        .on_action(cx.listener(|this, _: &ExtendLast, _, cx| {
                            this.move_cursor(0, FAR_DOWN, true, cx)
                        }))
                })
                .on_action(
                    cx.listener(|this, _: &ShowDetails, _, cx| this.set_view(View::Details, cx)),
                )
                .on_action(cx.listener(|this, _: &ShowList, _, cx| this.set_view(View::List, cx)))
                .on_action(cx.listener(|this, _: &ShowGrid, _, cx| this.set_view(View::Grid, cx)))
                .on_action(
                    cx.listener(|this, _: &ShowGallery, _, cx| this.set_view(View::Gallery, cx)),
                )
                .on_action(cx.listener(Self::open_selected))
                .on_action(cx.listener(Self::toggle_hidden))
                .on_action(cx.listener(Self::open_settings))
                .on_action(cx.listener(Self::save_settings_page))
                .when(self.page == Page::Settings, |content| {
                    content.on_key_down(settings_page::move_focus)
                })
                .on_mouse_down(
                    MouseButton::Navigate(NavigationDirection::Back),
                    cx.listener(|this, _, window, cx| this.go_back(&GoBack, window, cx)),
                )
                .on_mouse_down(
                    MouseButton::Navigate(NavigationDirection::Forward),
                    cx.listener(|this, _, window, cx| this.go_forward(&GoForward, window, cx)),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                    if starts_move(&mut this.moving, event) {
                        window.start_window_move();
                    }
                    if this.press.is_some() {
                        if event.dragging() {
                            this.drag_box(event.position, cx);
                        } else {
                            // The button was released outside the window.
                            this.release(false, window, cx);
                        }
                    }
                    this.drag_preview_edge(event, cx);
                    if this.resizing.is_some() {
                        if event.dragging() {
                            this.drag_edge(event.position.x, cx);
                        } else {
                            this.end_resize(cx);
                        }
                    }
                    match this.dragging {
                        Some(slider) if event.dragging() => {
                            this.move_slider(slider, event.position, cx);
                        }
                        // The button was released outside the window.
                        Some(_) => this.end_drag(cx),
                        None => {}
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                        this.release(!event.modifiers.modified(), window, cx);
                        this.end_resize(cx);
                        this.end_preview_drag(cx);
                        this.menu_just_closed = false;
                        this.moving = None;
                        this.end_drag(cx);
                    }),
                )
                .size_full()
                .flex()
                .flex_col()
                .rounded(rounding(window))
                .bg(theme.frame)
                .text_color(theme.text)
                .font_family(SANS)
                .text_size(px(self.settings.appearance.font_size))
                .child(self.title_bar(theme, window, cx))
                .when(root::is_root(), |content| {
                    content.child(root::banner(theme))
                })
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(self.sidebar(theme, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(self.tab_strip(theme, cx))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .mr(px(8.))
                                        .mb(px(8.))
                                        .flex()
                                        .flex_col()
                                        .overflow_hidden()
                                        .rounded(px(10.))
                                        .bg(theme.panel)
                                        .border_1()
                                        .border_color(theme.border)
                                        .when(self.is_page_target(cx), |panel| {
                                            panel.border_color(theme.accent)
                                        })
                                        .child(fade_in(
                                            self.takes_files(div(), Spot::Page, cx)
                                                .flex_1()
                                                .min_h_0()
                                                .flex()
                                                .flex_col()
                                                .child(page),
                                            SharedString::from(format!("page {:?}", self.page)),
                                        ))
                                        .children(self.problem.clone().map(|text| {
                                            div()
                                                .flex_none()
                                                .px(px(20.))
                                                .py(px(12.))
                                                .border_t_1()
                                                .border_color(theme.border)
                                                .child(crate::widgets::problem(text, theme))
                                        }))
                                        .children(self.plugin_strip(theme, cx))
                                        .children(self.changed_files(theme, window, cx))
                                        .children(self.operations_strip(theme, window, cx))
                                        .children(self.status_bar(theme, cx)),
                                ),
                        ),
                )
                .children(self.menu.as_ref().map(|(menu, _)| menu.clone()));
        // Beside the page, so its keys do not reach the files below it.
        let content = div()
            .relative()
            .size_full()
            .child(content)
            .children(self.quick_look(theme, window, cx))
            .children(self.wormhole.as_ref().map(|(panel, _)| panel.clone()))
            .children(self.above_the_files(theme, window, cx))
            .children(self.archive.as_ref().map(|(panel, _)| panel.clone()))
            .children(self.plugins.dialog())
            .children(self.servers.panel())
            .children(self.path_dialog.as_ref().map(|(dialog, _)| dialog.clone()));
        frame(content, theme, window)
    }
}

/// Fills in `$NAME` and `${NAME}`, and `%NAME%` as Windows writes it. Unknown names stay.
fn with_variables(text: &str, percent: bool, get: impl Fn(&str) -> Option<String>) -> String {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let mut full = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(|c| c == '$' || (percent && c == '%')) {
        full.push_str(&rest[..at]);
        rest = &rest[at..];
        let after = &rest[1..];
        let (name, length) = if rest.starts_with('%') {
            let end = after.find('%').unwrap_or(0);
            (&after[..end], end + 2)
        } else if let Some(braced) = after.strip_prefix('{') {
            let end = braced.find('}').unwrap_or(0);
            (&braced[..end], end + 3)
        } else {
            let end = after.find(|c| !is_part(c)).unwrap_or(after.len());
            (&after[..end], end + 1)
        };
        match Some(name).filter(|name| !name.is_empty()).and_then(&get) {
            Some(value) => {
                full.push_str(&value);
                rest = &rest[length..];
            }
            None => {
                full.push_str(&rest[..1]);
                rest = after;
            }
        }
    }
    full + rest
}

/// What was typed into the address bar: `~`, variables, relative paths and quotes around it are
/// fine.
pub fn typed_path(text: &str, base: Option<&Path>, home: Option<&Path>) -> PathBuf {
    let text = text.trim();
    let quoted = |mark: char| text.strip_prefix(mark)?.strip_suffix(mark);
    let text = quoted('"').or_else(|| quoted('\'')).unwrap_or(text);
    let text = with_variables(text, cfg!(windows), |name| std::env::var(name).ok());
    let path = match (text.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(&text),
    };
    let path = base.map_or(path.clone(), |base| base.join(&path));
    // Resolves `..` by name, so the path bar shows a clean path.
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                clean.pop();
            }
            std::path::Component::CurDir => {}
            part => clean.push(part),
        }
    }
    clean
}

#[cfg(test)]
#[path = "explorer_tests.rs"]
mod tests;

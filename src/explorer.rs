// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The window: toolbar, sidebar, and the open page.

use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, FocusHandle, KeyBinding, MouseButton,
    MouseMoveEvent, NavigationDirection, Pixels, ScrollStrategy, SharedString, Stateful,
    UniformListScrollHandle, Window, actions, div, prelude::*, px, relative, uniform_list,
};

use crate::format;
use crate::icon::{Icon, IconSet, Pack, bundled};
use crate::listing::{self, Entry};
use crate::paths::Paths;
use crate::places::{Disk, Place, disks, user_folders};
use crate::settings::{self, Settings};
use crate::settings_page::Slider;
use crate::state::State;
use crate::theme::Theme;

actions!(
    usrfm,
    [
        GoBack,
        GoForward,
        GoUp,
        Refresh,
        SelectNext,
        SelectPrevious,
        SelectFirst,
        SelectLast,
        Open,
        ToggleHidden,
        OpenSettings
    ]
);

pub fn keys() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("alt-left", GoBack, None),
        KeyBinding::new("alt-right", GoForward, None),
        KeyBinding::new("alt-up", GoUp, None),
        KeyBinding::new("backspace", GoUp, None),
        KeyBinding::new("f5", Refresh, None),
        KeyBinding::new("down", SelectNext, None),
        KeyBinding::new("up", SelectPrevious, None),
        KeyBinding::new("home", SelectFirst, None),
        KeyBinding::new("end", SelectLast, None),
        KeyBinding::new("enter", Open, None),
        KeyBinding::new("ctrl-h", ToggleHidden, None),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-,"
            } else {
                "ctrl-,"
            },
            OpenSettings,
            None,
        ),
    ]
}

const RECENT_SHOWN: usize = 6;
const CRUMBS_SHOWN: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Computer,
    Folder(PathBuf),
    Settings,
}

pub struct Explorer {
    pub page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    /// Everything in the folder; `shown` holds the indexes that are listed.
    entries: Vec<Entry>,
    shown: Vec<usize>,
    /// Index into `shown`.
    selected: Option<usize>,
    loading: bool,
    /// Counts up with every read, so a slow old one cannot replace a newer one.
    read: usize,
    error: Option<String>,
    folders: Vec<Place>,
    disks: Vec<Disk>,
    recent: Vec<PathBuf>,
    state: Option<State>,
    pub paths: Option<Paths>,
    pub settings: Settings,
    /// Set while the settings file cannot be read or written.
    pub settings_error: Option<String>,
    pub packs: Vec<Pack>,
    pub icons: IconSet,
    pub menu_open: bool,
    /// The click that closes the menu can also hit the button that opens it.
    pub menu_just_closed: bool,
    pub dragging: Option<Slider>,
    pub slider_bounds: [Rc<Cell<Bounds<Pixels>>>; 3],
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

impl Explorer {
    pub fn new(
        start: Page,
        paths: Option<Paths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (settings, settings_error) = match paths.as_ref().map(|p| settings::load(&p.settings)) {
            Some(Ok(settings)) => (settings, None),
            Some(Err(error)) => (Settings::default(), Some(error)),
            None => (Settings::default(), None),
        };
        let packs = bundled();
        let mut explorer = Self {
            page: Page::Computer,
            back: Vec::new(),
            forward: Vec::new(),
            entries: Vec::new(),
            shown: Vec::new(),
            selected: None,
            loading: false,
            read: 0,
            error: None,
            folders: user_folders(),
            disks: Vec::new(),
            recent: Vec::new(),
            state: None,
            icons: IconSet::new(&packs, &settings.icons),
            packs,
            paths,
            settings,
            settings_error,
            menu_open: false,
            menu_just_closed: false,
            dragging: None,
            slider_bounds: Default::default(),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        };
        explorer.load_recent();
        explorer.load_disks(cx);
        explorer.show(start, cx);
        window.focus(&explorer.focus, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        // Picks up hand edits of the settings file and changed disks.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reload_settings(cx);
                this.load_disks(cx);
            }
        })
        .detach();
        explorer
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
        self.page = page;
        self.entries.clear();
        self.shown.clear();
        self.selected = None;
        self.error = None;
        self.menu_open = false;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.read_folder(cx);
        cx.notify();
    }

    fn read_folder(&mut self, cx: &mut Context<Self>) {
        self.read += 1;
        let Page::Folder(dir) = self.page.clone() else {
            self.loading = false;
            return;
        };
        self.loading = true;
        let read = self.read;
        let result = cx.background_spawn({
            let dir = dir.clone();
            async move { listing::read(&dir) }
        });
        cx.spawn(async move |this, cx| {
            let result = result.await;
            this.update(cx, |this, cx| {
                if this.read != read {
                    return;
                }
                this.loading = false;
                let selected = this.selected_entry().map(|entry| entry.path.clone());
                match result {
                    Ok(entries) => {
                        this.entries = entries;
                        this.error = None;
                        this.remember(&dir);
                    }
                    Err(error) => {
                        this.entries.clear();
                        this.error = Some(format!("Cannot open this folder: {error}"));
                    }
                }
                this.filter(selected.as_deref());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Applies the hidden files setting and keeps `selected` if it is still listed.
    fn filter(&mut self, selected: Option<&Path>) {
        let hidden = self.settings.show_hidden;
        self.shown = (0..self.entries.len())
            .filter(|&ix| hidden || !self.entries[ix].is_hidden)
            .collect();
        self.selected = selected.and_then(|path| {
            self.shown
                .iter()
                .position(|&ix| self.entries[ix].path == path)
        });
    }

    fn selected_entry(&self) -> Option<&Entry> {
        self.entries.get(*self.shown.get(self.selected?)?)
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
        self.load_disks(cx);
        self.read_folder(cx);
        cx.notify();
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.shown.is_empty() {
            return;
        }
        let ix = ix.min(self.shown.len() - 1);
        self.selected = Some(ix);
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.select(self.selected.map_or(0, |ix| ix + 1), cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.select(self.selected.map_or(0, |ix| ix.saturating_sub(1)), cx);
    }

    fn select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.select(0, cx);
    }

    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        self.select(usize::MAX, cx);
    }

    fn open_selected(&mut self, _: &Open, _: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let path = entry.path.clone();
        if entry.is_dir {
            self.go(Page::Folder(path), cx);
        } else {
            cx.open_with_system(&path);
        }
    }

    fn toggle_hidden(&mut self, _: &ToggleHidden, _: &mut Window, cx: &mut Context<Self>) {
        self.change(|settings| settings.show_hidden = !settings.show_hidden, cx);
        self.save_settings(cx);
    }

    fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Settings, cx);
    }

    // Data

    fn load_disks(&mut self, cx: &mut Context<Self>) {
        let disks = cx.background_spawn(async { disks() });
        cx.spawn(async move |this, cx| {
            let disks = disks.await;
            this.update(cx, |this, cx| {
                if this.disks != disks {
                    this.disks = disks;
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

    fn load_recent(&mut self) {
        self.recent = Vec::new();
        if self.settings.recent
            && let Some(state) = self.state()
        {
            self.recent = state.recent(RECENT_SHOWN).unwrap_or_default();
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

    /// Changes settings in the window. Call `save_settings` to keep them.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let mut settings = self.settings.clone();
        change(&mut settings);
        self.apply_settings(settings, cx);
    }

    fn apply_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.settings, settings);
        if old.icons != self.settings.icons {
            self.icons = IconSet::new(&self.packs, &self.settings.icons);
        }
        if old.show_hidden != self.settings.show_hidden {
            let selected = self.selected_entry().map(|entry| entry.path.clone());
            self.filter(selected.as_deref());
        }
        if old.recent != self.settings.recent {
            self.load_recent();
        }
        cx.notify();
    }

    pub fn save_settings(&mut self, cx: &mut Context<Self>) {
        let Some(paths) = &self.paths else { return };
        // `save` refuses to touch a file it cannot parse, so a typo never costs the whole file.
        self.settings_error = settings::save(&paths.settings, &self.settings)
            .err()
            .map(|error| error.to_string());
        cx.notify();
    }

    fn reload_settings(&mut self, cx: &mut Context<Self>) {
        let Some(paths) = &self.paths else { return };
        match settings::load(&paths.settings) {
            Ok(settings) => {
                self.settings_error = None;
                self.apply_settings(settings, cx);
            }
            Err(error) => self.settings_error = Some(error),
        }
        cx.notify();
    }

    // Drawing

    fn toolbar_button(
        &self,
        id: &'static str,
        icon: Icon,
        enabled: bool,
        theme: Theme,
    ) -> Stateful<Div> {
        let color = if enabled { theme.text } else { theme.track };
        div()
            .id(id)
            .debug_selector(|| id.into())
            .size(px(32.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .when(enabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(theme.hover))
            })
            .child(self.icons.draw(icon, 18., color))
    }

    fn toolbar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let hidden = self.settings.show_hidden;
        let eye = if hidden { Icon::Visible } else { Icon::Hidden };
        div()
            .h(px(48.))
            .flex_none()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(2.))
            .border_b_1()
            .border_color(theme.border)
            .child(
                self.toolbar_button("back", Icon::Back, !self.back.is_empty(), theme)
                    .on_click(cx.listener(|this, _, window, cx| this.go_back(&GoBack, window, cx))),
            )
            .child(
                self.toolbar_button("forward", Icon::Forward, !self.forward.is_empty(), theme)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.go_forward(&GoForward, window, cx);
                    })),
            )
            .child(
                self.toolbar_button("up", Icon::Up, self.parent().is_some(), theme)
                    .on_click(cx.listener(|this, _, window, cx| this.go_up(&GoUp, window, cx))),
            )
            .child(self.path_bar(theme, cx))
            .child(
                self.toolbar_button("hidden", eye, true, theme)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_hidden(&ToggleHidden, window, cx);
                    })),
            )
            .child(
                self.toolbar_button("refresh", Icon::Refresh, true, theme)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.refresh(&Refresh, window, cx);
                    })),
            )
            .child(
                self.toolbar_button("settings", Icon::Settings, true, theme)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_settings(&OpenSettings, window, cx);
                    })),
            )
    }

    fn path_bar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, crumbs) = match &self.page {
            Page::Computer => (Icon::Computer, vec![("My PC".into(), Page::Computer)]),
            Page::Settings => (Icon::Settings, vec![("Settings".into(), Page::Settings)]),
            Page::Folder(dir) => (Icon::Folder, crumbs(dir, std::env::home_dir().as_deref())),
        };
        let skipped = crumbs.len().saturating_sub(CRUMBS_SHOWN);
        let last = crumbs.len() - 1;
        let mut bar = div()
            .mx(px(6.))
            .px(px(8.))
            .h(px(32.))
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .rounded(px(6.))
            .bg(theme.sidebar)
            .child(self.icons.draw(icon, 16., theme.muted).mr(px(4.)));
        if skipped > 0 {
            bar = bar.child(div().px(px(4.)).text_color(theme.muted).child("…"));
        }
        for (ix, (name, page)) in crumbs.into_iter().enumerate().skip(skipped) {
            if ix > 0 {
                bar = bar.child(self.icons.draw(Icon::Chevron, 12., theme.muted));
            }
            bar = bar.child(
                div()
                    .id(("crumb", ix))
                    .px(px(6.))
                    .py(px(2.))
                    .max_w(px(220.))
                    .rounded(px(4.))
                    .truncate()
                    .text_color(if ix == last { theme.text } else { theme.muted })
                    .cursor_pointer()
                    .hover(|crumb| crumb.bg(theme.hover).text_color(theme.text))
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
            );
        }
        bar
    }

    fn sidebar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = |text: &'static str| {
            div()
                .px(px(10.))
                .pt(px(16.))
                .pb(px(4.))
                .text_xs()
                .text_color(theme.muted)
                .child(text)
        };
        let mut bar = div()
            .id("sidebar")
            .w(px(216.))
            .h_full()
            .flex_none()
            .p(px(8.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(self.sidebar_item("My PC".into(), Icon::Computer, Page::Computer, theme, cx))
            .child(heading("Folders"));
        for place in &self.folders {
            let page = Page::Folder(place.path.clone());
            bar = bar.child(self.sidebar_item(place.name.into(), place.icon, page, theme, cx));
        }
        bar = bar.child(heading("Devices"));
        for disk in &self.disks {
            let page = Page::Folder(disk.path.clone());
            bar = bar.child(
                self.sidebar_item(disk.name.clone().into(), disk_icon(disk), page, theme, cx)
                    .h(px(42.))
                    .child(
                        div()
                            .absolute()
                            .left(px(38.))
                            .right(px(10.))
                            .bottom(px(6.))
                            .child(usage_bar(disk, 3., theme)),
                    ),
            );
        }
        bar
    }

    fn sidebar_item(
        &self,
        name: SharedString,
        icon: Icon,
        page: Page,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = self.page == page;
        let color = if open { theme.accent } else { theme.muted };
        div()
            .id(SharedString::from(format!("side {name} {page:?}")))
            .debug_selector(|| format!("side {name}"))
            .relative()
            .h(px(32.))
            .flex_none()
            .px(px(10.))
            .flex()
            .gap(px(10.))
            .rounded(px(6.))
            .cursor_pointer()
            .map(|item| {
                if open {
                    item.bg(theme.selected)
                } else {
                    item.hover(|item| item.bg(theme.hover))
                }
            })
            .child(
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(self.icons.draw(icon, 18., color)),
            )
            .child(
                div()
                    .h(px(32.))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .child(div().w_full().truncate().child(name)),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
    }

    fn folder_page(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        if let Some(error) = &self.error {
            return message(error.clone(), theme.danger);
        }
        if self.shown.is_empty() {
            let hidden = self.entries.len();
            return match (self.loading, hidden) {
                (true, _) => div().flex_1().into_any_element(),
                (_, 0) => message("This folder is empty.".into(), theme.muted),
                (_, n) => message(
                    format!("Only hidden: {}.", format::count(n, "item", "items")),
                    theme.muted,
                ),
            };
        }
        let list = uniform_list(
            "files",
            self.shown.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range.map(|ix| this.row(ix, theme, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                columns("Name", "Size", "Modified")
                    .h(px(32.))
                    .mx(px(8.))
                    .px(px(10.))
                    .text_xs()
                    .text_color(theme.muted),
            )
            .child(list)
            .into_any_element()
    }

    fn row(&self, ix: usize, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entry = &self.entries[self.shown[ix]];
        let selected = self.selected == Some(ix);
        let (icon, color) = if entry.is_dir {
            (Icon::Folder, theme.accent)
        } else {
            (Icon::for_file(Path::new(&entry.name)), theme.muted)
        };
        let name = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(self.icons.draw(icon, self.icons.size, color))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(entry.is_hidden, |name| name.text_color(theme.muted))
                    .child(entry.name.to_string_lossy().into_owned()),
            );
        // The outer element leaves room beside the rounded highlight.
        div().w_full().px(px(8.)).child(
            columns(
                name,
                div()
                    .text_color(theme.muted)
                    .child(entry.size.map(format::size).unwrap_or_default()),
                div()
                    .text_color(theme.muted)
                    .child(entry.modified.map(format::date).unwrap_or_default()),
            )
            .id(ix)
            .debug_selector(|| format!("row {ix}"))
            .h(px((self.icons.size + 14.).max(32.)))
            .px(px(10.))
            .rounded(px(6.))
            .map(|row| {
                if selected {
                    row.bg(theme.selected)
                } else {
                    row.hover(|row| row.bg(theme.hover))
                }
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.select(ix, cx);
                if event.click_count() == 2 {
                    this.open_selected(&Open, window, cx);
                }
            })),
        )
    }

    fn computer_page(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let grid = || div().flex().flex_wrap().gap(px(12.));
        let mut devices = grid();
        for disk in &self.disks {
            devices = devices.child(self.disk_card(disk, theme, cx));
        }
        let mut folders = grid();
        for place in &self.folders {
            let page = Page::Folder(place.path.clone());
            folders = folders.child(
                card(format!("folder {}", place.name), theme)
                    .w(px(168.))
                    .h(px(48.))
                    .items_center()
                    .child(self.icons.draw(place.icon, 22., theme.accent))
                    .child(div().min_w_0().truncate().child(place.name))
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
            );
        }
        let mut recent = div().flex().flex_col();
        for path in &self.recent {
            let page = Page::Folder(path.clone());
            let name = path.file_name().unwrap_or(path.as_os_str());
            recent = recent.child(
                div()
                    .id(SharedString::from(format!("recent {}", path.display())))
                    .h(px(34.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.hover))
                    .child(self.icons.draw(Icon::Folder, 18., theme.accent))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(260.))
                            .truncate()
                            .child(name.to_string_lossy().into_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.muted)
                            .child(path.to_string_lossy().into_owned()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
            );
        }
        page_body("computer")
            .child(section("Devices and drives", devices))
            .child(section("Folders", folders))
            .when(!self.recent.is_empty(), |page| {
                page.child(section("Recent folders", recent))
            })
            .into_any_element()
    }

    fn disk_card(&self, disk: &Disk, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let page = Page::Folder(disk.path.clone());
        let free = format!(
            "{} free of {}",
            format::size(disk.free),
            format::size(disk.total)
        );
        card(format!("disk {}", disk.path.display()), theme)
            .w(px(272.))
            .child(self.icons.draw(disk_icon(disk), 32., theme.text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().truncate().child(disk.name.clone()))
                    .child(usage_bar(disk, 6., theme))
                    .child(div().text_xs().text_color(theme.muted).child(free))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .truncate()
                            .child(disk.path.to_string_lossy().into_owned()),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
    }

    fn status_bar(&self, theme: Theme) -> Option<impl IntoElement + use<>> {
        let Page::Folder(dir) = &self.page else {
            return None;
        };
        let folders = self
            .shown
            .iter()
            .filter(|&&ix| self.entries[ix].is_dir)
            .count();
        let mut left = format!(
            "{}, {}",
            format::count(folders, "folder", "folders"),
            format::count(self.shown.len() - folders, "file", "files"),
        );
        let hidden = self.entries.len() - self.shown.len();
        if hidden > 0 {
            left += &format!(", {hidden} hidden");
        }
        // The disk with the longest matching path is the one that holds the folder.
        let free = self
            .disks
            .iter()
            .filter(|disk| dir.starts_with(&disk.path))
            .max_by_key(|disk| disk.path.as_os_str().len())
            .map(|disk| format!("{} free", format::size(disk.free)));
        Some(
            div()
                .h(px(28.))
                .flex_none()
                .px(px(18.))
                .flex()
                .items_center()
                .justify_between()
                .border_t_1()
                .border_color(theme.border)
                .text_xs()
                .text_color(theme.muted)
                .child(if self.loading { String::new() } else { left })
                .children(free),
        )
    }
}

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let page = match self.page {
            Page::Computer => self.computer_page(theme, cx),
            Page::Folder(_) => self.folder_page(theme, cx),
            Page::Settings => self.settings_page(theme, cx),
        };
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::go_up))
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(Self::toggle_hidden))
            .on_action(cx.listener(Self::open_settings))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.go_back(&GoBack, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| this.go_forward(&GoForward, window, cx)),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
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
                cx.listener(|this, _, _, cx| {
                    this.menu_just_closed = false;
                    this.end_drag(cx);
                }),
            )
            .size_full()
            .flex()
            .bg(theme.background)
            .text_color(theme.text)
            .text_sm()
            .child(self.sidebar(theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.toolbar(theme, cx))
                    .child(page)
                    .children(self.status_bar(theme)),
            )
    }
}

/// Path parts from the home folder, or from the root when outside of it.
fn crumbs(dir: &Path, home: Option<&Path>) -> Vec<(SharedString, Page)> {
    let mut crumbs = Vec::new();
    for path in dir.ancestors() {
        let is_home = home == Some(path);
        let name = if is_home {
            "Home".into()
        } else {
            let name = path.file_name().unwrap_or(path.as_os_str());
            SharedString::from(name.to_string_lossy().into_owned())
        };
        crumbs.push((name, Page::Folder(path.to_path_buf())));
        if is_home {
            break;
        }
    }
    crumbs.reverse();
    crumbs
}

fn disk_icon(disk: &Disk) -> Icon {
    if disk.removable {
        Icon::Usb
    } else {
        Icon::Disk
    }
}

fn usage_bar(disk: &Disk, height: f32, theme: Theme) -> impl IntoElement + use<> {
    let color = if disk.fill() > 0.9 {
        theme.danger
    } else {
        theme.accent
    };
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(theme.track)
        .child(
            div()
                .h_full()
                .w(relative(disk.fill()))
                .rounded_full()
                .bg(color),
        )
}

fn columns(name: impl IntoElement, size: impl IntoElement, modified: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(div().flex_1().min_w_0().child(name))
        .child(div().w(px(80.)).flex_none().text_right().child(size))
        .child(div().w(px(136.)).flex_none().child(modified))
}

fn card(id: String, theme: Theme) -> Stateful<Div> {
    div()
        .debug_selector(|| id.clone())
        .id(SharedString::from(id))
        .p(px(12.))
        .flex()
        .gap(px(12.))
        .rounded(px(8.))
        .bg(theme.sidebar)
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .hover(|card| card.bg(theme.hover))
}

fn message(text: String, color: gpui::Rgba) -> AnyElement {
    div()
        .flex_1()
        .p(px(24.))
        .flex()
        .justify_center()
        .text_color(color)
        .child(text)
        .into_any_element()
}

pub fn page_body(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(28.))
}

pub fn section(title: &'static str, content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .text_base()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(content)
}

#[cfg(test)]
#[path = "explorer_tests.rs"]
mod tests;

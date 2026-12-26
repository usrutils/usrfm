// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The dialog that asks for a folder or a file.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, ScrollStrategy, SharedString, Stateful, Subscription, UniformListScrollHandle,
    Window, black, div, prelude::*, px, uniform_list,
};

use crate::frame::rounding;
use crate::icon::{Icon, IconSet};
use crate::input::{Input, InputEvent};
use crate::listing::{self, Entry};
use crate::motion::drop_in;
use crate::theme::{MONO, SANS, Theme};
use crate::typing::{Typing, typed};
use crate::widgets::{button, heading, problem};

const WIDTH: f32 = 720.;
const HEIGHT: f32 = 500.;
const PLACES: f32 = 170.;

/// What the dialog asks for.
#[derive(Debug, Clone, Copy)]
pub struct Wanted {
    pub title: &'static str,
    /// Text of the button that ends the dialog.
    pub button: &'static str,
    /// Asks for a file instead of a folder.
    pub files: bool,
}

pub enum PathDialogEvent {
    Chosen(PathBuf),
    Closed,
}

type Place = (SharedString, PathBuf, Icon);

pub struct PathDialog {
    wanted: Wanted,
    dir: PathBuf,
    entries: Vec<Entry>,
    selected: Option<usize>,
    places: Vec<Place>,
    show_hidden: bool,
    icons: Rc<IconSet>,
    address: Entity<Input>,
    /// Open while a new folder gets its name.
    new_folder: Option<(Entity<Input>, Subscription)>,
    error: Option<String>,
    typing: Typing,
    /// Counts up, so a slow old folder cannot replace a newer one.
    read: usize,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _events: Subscription,
}

impl EventEmitter<PathDialogEvent> for PathDialog {}

impl Focusable for PathDialog {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PathDialog {
    pub fn new(
        wanted: Wanted,
        start: PathBuf,
        places: Vec<Place>,
        show_hidden: bool,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| Input::new("", "Type or paste a path", cx));
        let events = cx.subscribe_in(
            &address,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Submit => this.go_to_address(window, cx),
                InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                    this.reset_address(cx);
                    window.focus(&this.focus, cx);
                }
                InputEvent::Cancel => this.reset_address(cx),
            },
        );
        let mut dialog = Self {
            wanted,
            dir: PathBuf::new(),
            entries: Vec::new(),
            selected: None,
            places,
            show_hidden,
            icons,
            address,
            new_folder: None,
            error: None,
            typing: Typing::default(),
            read: 0,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            _events: events,
        };
        window.focus(&dialog.focus, cx);
        dialog.go(start, None, cx);
        dialog
    }

    /// Opens a folder and selects `select` in it. An unreadable folder leaves the old one open.
    fn go(&mut self, dir: PathBuf, select: Option<PathBuf>, cx: &mut Context<Self>) {
        self.read += 1;
        self.error = None;
        let (read, is_first) = (self.read, self.dir.as_os_str().is_empty());
        if is_first {
            self.dir = dir.clone();
        }
        let (files, hidden) = (self.wanted.files, self.show_hidden);
        let entries = cx.background_spawn({
            let dir = dir.clone();
            async move {
                let mut entries = listing::read(&dir)?;
                entries.retain(|entry| (files || entry.is_dir) && (hidden || !entry.is_hidden));
                Ok::<_, std::io::Error>(entries)
            }
        });
        cx.spawn(async move |this, cx| {
            let entries = entries.await;
            this.update(cx, |this, cx| {
                if this.read != read {
                    return;
                }
                match entries {
                    Ok(entries) => {
                        this.dir = dir;
                        this.entries = entries;
                        this.typing.stop();
                        this.new_folder = None;
                        let is_wanted = |entry: &Entry| Some(&entry.path) == select.as_ref();
                        this.selected = this.entries.iter().position(is_wanted);
                        let row = this.selected.unwrap_or(0);
                        this.scroll.scroll_to_item(row, ScrollStrategy::Center);
                    }
                    Err(error) => {
                        this.error = Some(match error.kind() {
                            std::io::ErrorKind::PermissionDenied => {
                                "You do not have permission to open this folder.".into()
                            }
                            std::io::ErrorKind::NotFound => "This folder does not exist.".into(),
                            _ => format!("Cannot open this folder: {error}"),
                        });
                    }
                }
                this.reset_address(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reset_address(&mut self, cx: &mut Context<Self>) {
        let text = self.dir.to_string_lossy().into_owned();
        self.address.update(cx, |input, cx| {
            if input.text() != text {
                input.set_text(text, cx);
            }
        });
    }

    fn go_to_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.address.read(cx).text().trim().to_string();
        let home = std::env::home_dir();
        let path = crate::explorer::typed_path(&text, Some(&self.dir), home.as_deref());
        window.focus(&self.focus, cx);
        // A file is shown in its folder.
        match path.parent() {
            Some(parent) if path.is_file() => self.go(parent.into(), Some(path.clone()), cx),
            _ => self.go(path, None, cx),
        }
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.dir.parent() {
            self.go(parent.into(), Some(self.dir.clone()), cx);
        }
    }

    /// What the button would answer.
    fn answer(&self) -> Option<PathBuf> {
        let selected = self.selected.and_then(|ix| self.entries.get(ix));
        match selected {
            Some(entry) if entry.is_dir != self.wanted.files => Some(entry.path.clone()),
            _ if self.wanted.files => None,
            _ => Some(self.dir.clone()),
        }
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.answer() {
            cx.emit(PathDialogEvent::Chosen(path));
        }
    }

    /// Enter and double click: go into a folder, or take a file.
    fn open_selected(&mut self, cx: &mut Context<Self>) {
        match self.selected.and_then(|ix| self.entries.get(ix)) {
            Some(entry) if entry.is_dir => self.go(entry.path.clone(), None, cx),
            _ => self.choose(cx),
        }
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = Some(ix);
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The text fields have their own keys, and Enter presses a focused button.
        let is_text = |input: &Entity<Input>| input.focus_handle(cx).is_focused(window);
        let is_typing =
            is_text(&self.address) || self.new_folder.iter().any(|(input, _)| is_text(input));
        let is_button = !self.focus.is_focused(window) && event.keystroke.key == "enter";
        if is_typing || is_button {
            return;
        }
        let last = self.entries.len().checked_sub(1);
        match (event.keystroke.key.as_str(), last) {
            ("escape", _) => cx.emit(PathDialogEvent::Closed),
            ("enter", _) if event.keystroke.modifiers.secondary(cx) => self.choose(cx),
            ("enter", _) => self.open_selected(cx),
            ("backspace" | "left", _) => self.go_up(cx),
            ("right", _) => {
                let selected = self.selected.and_then(|ix| self.entries.get(ix));
                if let Some(entry) = selected.filter(|entry| entry.is_dir) {
                    self.go(entry.path.clone(), None, cx);
                }
            }
            ("down", Some(last)) => {
                self.select(self.selected.map_or(0, |ix| (ix + 1).min(last)), cx);
            }
            ("up", Some(last)) => {
                self.select(self.selected.map_or(last, |ix| ix.saturating_sub(1)), cx);
            }
            ("home", Some(_)) => self.select(0, cx),
            ("end", Some(last)) => self.select(last, cx),
            _ => {
                let Some(text) = typed(&event.keystroke) else {
                    return;
                };
                let names: Vec<_> = self
                    .entries
                    .iter()
                    .map(|entry| entry.name.to_string_lossy())
                    .collect();
                let names = names.iter().map(|name| &**name);
                let found = self.typing.add(text, Instant::now(), self.selected, names);
                if let Some(ix) = found {
                    self.select(ix, cx);
                }
            }
        }
        cx.stop_propagation();
    }

    fn start_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| Input::new("New folder", "Name", cx));
        input.update(cx, |input, cx| input.select_all_text(cx));
        let events = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            match event {
                InputEvent::Submit => this.make_folder(window, cx),
                InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                    this.new_folder = None;
                    window.focus(&this.focus, cx);
                }
                InputEvent::Cancel => {}
            }
            cx.notify();
        });
        window.focus(&input.focus_handle(cx), cx);
        self.new_folder = Some((input, events));
        cx.notify();
    }

    fn make_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((input, _)) = &self.new_folder else {
            return;
        };
        let name = input.read(cx).text().trim().to_string();
        let is_name = Path::new(&name).file_name() == Some(name.as_ref());
        if !is_name || name.contains(['/', '\\']) {
            self.error = Some("Enter a name without slashes.".into());
            return cx.notify();
        }
        let path = self.dir.join(name);
        match std::fs::create_dir(&path) {
            Ok(()) => {
                window.focus(&self.focus, cx);
                self.go(self.dir.clone(), Some(path), cx);
            }
            Err(error) => {
                self.error = Some(match error.kind() {
                    std::io::ErrorKind::AlreadyExists => "This name is taken.".into(),
                    std::io::ErrorKind::PermissionDenied => {
                        "You do not have permission to create a folder here.".into()
                    }
                    _ => format!("Cannot create the folder: {error}"),
                });
                cx.notify();
            }
        }
    }

    // Drawing

    fn row(&self, ix: usize, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = &self.entries[ix];
        let icon = if entry.is_dir {
            Icon::Folder
        } else {
            Icon::for_file(&entry.path)
        };
        let is_selected = self.selected == Some(ix);
        div()
            .id(("path", ix))
            .debug_selector(|| format!("path {ix}"))
            .h(px(32.))
            .mx(px(8.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(is_selected, |row| row.bg(theme.selected))
            .when(!is_selected, |row| row.hover(|row| row.bg(theme.hover)))
            .child(self.icons.draw(icon, 18., theme.of_icon(icon)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(entry.name.to_string_lossy().into_owned()),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.select(ix, cx);
                if event.click_count() == 2 {
                    this.open_selected(cx);
                }
            }))
    }

    fn places(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        // The longest matching place is the one we are in.
        let current = self
            .places
            .iter()
            .filter(|(_, path, _)| self.dir.starts_with(path))
            .max_by_key(|(_, path, _)| path.as_os_str().len())
            .map(|(_, path, _)| path);
        div()
            .id("dialog places")
            .w(px(PLACES))
            .flex_none()
            .p(px(8.))
            .overflow_y_scroll()
            .border_r_1()
            .border_color(theme.border)
            .children(self.places.iter().enumerate().map(|(ix, place)| {
                let (name, path, icon) = place.clone();
                let is_current = current == Some(&path);
                div()
                    .id(("place", ix))
                    .debug_selector(|| format!("dialog place {ix}"))
                    .h(px(32.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if is_current { theme.text } else { theme.muted })
                    .when(is_current, |place| place.bg(theme.hover))
                    .hover(|place| place.bg(theme.hover))
                    .child(self.icons.draw(
                        icon,
                        16.,
                        if is_current {
                            theme.accent
                        } else {
                            theme.muted
                        },
                    ))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        this.go(path.clone(), None, cx);
                    }))
            }))
    }

    fn top(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let is_editing = self.address.focus_handle(cx).is_focused(window);
        let up = self.dir.parent().is_some();
        div()
            .flex_none()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .border_b_1()
            .border_color(theme.border)
            .child(heading(self.wanted.title))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("dialog up")
                            .debug_selector(|| "dialog up".into())
                            .size(px(34.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .when(up, |button| {
                                button
                                    .cursor_pointer()
                                    .hover(|button| button.bg(theme.hover))
                                    .on_click(cx.listener(|this, _, _, cx| this.go_up(cx)))
                            })
                            .child(self.icons.draw(
                                Icon::Up,
                                17.,
                                if up { theme.text } else { theme.track },
                            )),
                    )
                    .child(
                        field(&self.address, is_editing, theme)
                            .debug_selector(|| "field dialog address".into())
                            .flex_1(),
                    ),
            )
    }

    fn bottom(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let bar = div()
            .flex_none()
            .p(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(theme.border);
        if let Some((input, _)) = &self.new_folder {
            let is_editing = input.focus_handle(cx).is_focused(window);
            return bar
                .child(field(input, is_editing, theme).flex_1())
                .child(
                    button("Back", theme).on_click(cx.listener(|this, _, window, cx| {
                        this.new_folder = None;
                        this.error = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    })),
                )
                .child(
                    crate::widgets::action_button("Create", true, true, theme)
                        .on_click(cx.listener(|this, _, window, cx| this.make_folder(window, cx))),
                );
        }
        let answer = self.answer();
        // Says which folder it is, since a selected one wins over the open one.
        let name = answer.as_ref().map(|path| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            name.to_string_lossy().into_owned()
        });
        let choose = crate::widgets::action_button(self.wanted.button, true, name.is_some(), theme);
        bar.child(
            button("New folder", theme)
                .on_click(cx.listener(|this, _, window, cx| this.start_new_folder(window, cx))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .px(px(8.))
                .flex()
                .justify_end()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .children(name),
                ),
        )
        .child(
            button("Cancel", theme)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(PathDialogEvent::Closed))),
        )
        .child(choose.when(answer.is_some(), |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.choose(cx)))
        }))
    }
}

fn field(input: &Entity<Input>, is_editing: bool, theme: Theme) -> Div {
    div()
        .h(px(34.))
        .min_w_0()
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(theme.panel)
        .border_1()
        .border_color(if is_editing {
            theme.accent
        } else {
            theme.border
        })
        .font_family(MONO)
        .child(div().flex_1().min_w_0().child(input.clone()))
}

impl Render for PathDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let room = window.viewport_size();
        let list = if self.entries.is_empty() {
            let text = if self.wanted.files {
                "Nothing in here"
            } else {
                "No folders in here"
            };
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted)
                .child(text)
                .into_any_element()
        } else {
            uniform_list(
                "paths",
                self.entries.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range.map(|ix| this.row(ix, theme, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .py(px(8.))
            .into_any_element()
        };
        let error = self.error.clone();
        div()
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .items_center()
            .justify_center()
            .rounded(rounding(window))
            .bg(black().opacity(0.55))
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(13.))
            .child(drop_in(
                div()
                    .debug_selector(|| "path dialog".into())
                    .w(px(WIDTH).min(room.width - px(48.)))
                    .h(px(HEIGHT).min(room.height - px(48.)))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(12.))
                    .bg(theme.raised)
                    .shadow_lg()
                    .child(self.top(theme, window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .child(self.places(theme, cx))
                            .child(div().flex_1().min_w_0().flex().flex_col().child(list)),
                    )
                    .children(
                        error.map(|text| div().px(px(16.)).pb(px(10.)).child(problem(text, theme))),
                    )
                    .child(self.bottom(theme, window, cx)),
                10.,
                "path dialog in",
            ))
    }
}

#[cfg(test)]
#[path = "path_dialog_tests.rs"]
mod tests;

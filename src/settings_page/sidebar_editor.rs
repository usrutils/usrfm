// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The user's own categories and folders on the sidebar page. Every change is written to their
//! files at once. `own_sidebar` does the same with menus in the sidebar itself.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, KeyDownEvent, MouseButton, RenderOnce, ScrollHandle, SharedString, Stateful,
    Subscription, Window, canvas, div, point, prelude::*, px,
};

use crate::explorer::own_sidebar::{PLACE_ICONS, category_of, removal_text};
use crate::explorer::{Explorer, Page};
use crate::icon::Icon;
use crate::input::{Cancel, Input, InputEvent};
use crate::path_dialog::Wanted;
use crate::sidebar_files::{self as files, Category, Entry, Item, Target};
use crate::theme::{COLORS, MONO, Theme};
use crate::widgets::{
    action_button, button, danger_button, heading, keyboard, mono, problem, setting_row,
    settings_panel, tip, window_glyph,
};

const CROSS: &str = "M2 2L10 10M10 2L2 10";
const PLUS: &str = "M6 1.5V10.5M1.5 6H10.5";
const PENCIL: &str = "M1.8 10.2L2.4 7.6L8.2 1.8L10.2 3.8L4.4 9.6Z";
const TOOLS: &str = "own row";

/// What the form changes, as it was when the form was opened.
#[derive(Clone)]
enum Subject {
    NewCategory,
    Category(Category),
    Entry(Item),
}

impl Subject {
    /// Of the row it belongs to.
    fn id(&self) -> String {
        match self {
            Self::NewCategory => String::new(),
            Self::Category(category) => category_id(category),
            Self::Entry(item) => entry_id(&item.file),
        }
    }
}

struct Form {
    subject: Subject,
    name: Entity<Input>,
    path: Entity<Input>,
    icon: Option<Icon>,
    color: Option<&'static str>,
    picking_icon: bool,
    /// Beside the name, the path, and below everything.
    problems: [Option<String>; 3],
    _events: Vec<Subscription>,
}

/// Controls that keep the focus when their row moves or closes.
struct Handles {
    up: FocusHandle,
    down: FocusHandle,
    edit: FocusHandle,
    keep: FocusHandle,
}

pub struct State {
    form: Option<Form>,
    /// The row that waits for the answer whether it should be removed.
    removing: Option<String>,
    /// The row that `handles` belong to.
    row: Option<String>,
    handles: Handles,
    pub scroll: ScrollHandle,
    /// The form was just opened and should be visible as a whole.
    reveal: Rc<Cell<bool>>,
}

impl State {
    pub fn new(cx: &mut App) -> Self {
        Self {
            form: None,
            removing: None,
            row: None,
            handles: Handles {
                up: cx.focus_handle(),
                down: cx.focus_handle(),
                edit: cx.focus_handle(),
                keep: cx.focus_handle(),
            },
            scroll: ScrollHandle::new(),
            reveal: Rc::default(),
        }
    }
}

fn category_id(category: &Category) -> String {
    format!("category/{}", category.dir)
}

fn entry_id(file: &Path) -> String {
    format!("entry {}", crate::paths::slashed(file))
}

fn is_changed(form: &Form, cx: &App) -> bool {
    let name = form.name.read(cx).text().trim();
    let path = form.path.read(cx).text().trim();
    match &form.subject {
        Subject::NewCategory => !name.is_empty() || form.icon.is_some(),
        Subject::Category(category) => name != category.name || form.icon != category.icon,
        Subject::Entry(item) => {
            let Ok(entry) = &item.entry else { return false };
            (name, form.icon, form.color) != (&*entry.name, entry.icon, entry.color)
                || path != shown_path(entry)
        }
    }
}

fn shown_path(entry: &Entry) -> String {
    let Target::Folder(path) = &entry.target else {
        return String::new();
    };
    let home = std::env::home_dir();
    files::short_path(path, home.as_deref()).unwrap_or_else(|_| path.display().to_string())
}

impl Explorer {
    // The form

    fn open_sidebar_form(&mut self, subject: Subject, window: &mut Window, cx: &mut Context<Self>) {
        // Servers have a form of their own.
        if let Subject::Entry(item) = &subject
            && item.server().is_some()
        {
            return self.edit_server(item, window, cx);
        }
        let open = &self.settings_view.sidebar.form;
        if open.as_ref().is_some_and(|form| is_changed(form, cx)) {
            return self.form_problem("Save or cancel this first.", cx);
        }
        // Another click on the open one closes it.
        let is_open = |form: &Form| form.subject.id() == subject.id();
        if open.as_ref().is_some_and(is_open) {
            return self.close_sidebar_form(window, cx);
        }
        let entry = match &subject {
            Subject::Entry(item) => item.entry.as_ref().ok().cloned(),
            _ => None,
        };
        let (name, icon) = match &subject {
            Subject::NewCategory => (String::new(), None),
            Subject::Category(category) => (category.name.clone(), category.icon),
            Subject::Entry(item) => (
                item.name.clone(),
                entry.as_ref().and_then(|entry| entry.icon),
            ),
        };
        let mut events = Vec::new();
        let mut input = |text: String, hint: &'static str| {
            let input = cx.new(|cx| Input::new(text, hint, cx).tab_stop());
            events.push(cx.observe(&input, |_, _, cx| cx.notify()));
            events.push(
                cx.subscribe_in(&input, window, |this, _, event, window, cx| {
                    if *event == InputEvent::Submit {
                        this.save_sidebar_form(window, cx);
                    }
                }),
            );
            input
        };
        let name = input(name, "Like Projects");
        let path = input(
            entry.as_ref().map(shown_path).unwrap_or_default(),
            "~/Projects",
        );
        window.focus(&name.focus_handle(cx), cx);
        let state = &mut self.settings_view.sidebar;
        state.removing = None;
        state.row = Some(subject.id());
        state.reveal.set(true);
        state.form = Some(Form {
            subject,
            name,
            path,
            icon,
            color: entry.and_then(|entry| entry.color),
            picking_icon: false,
            problems: [None, None, None],
            _events: events,
        });
        cx.notify();
    }

    fn form_problem(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.settings_view.sidebar.form {
            form.problems[2] = Some(text.into());
            cx.notify();
        }
    }

    fn close_sidebar_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.settings_view.sidebar;
        state.form = None;
        window.focus(&state.handles.edit, cx);
        cx.notify();
    }

    fn save_sidebar_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.sidebar_folder(cx) else {
            return;
        };
        let Some(form) = &mut self.settings_view.sidebar.form else {
            return;
        };
        cx.notify();
        let name = form.name.read(cx).text().trim().to_string();
        form.problems = [files::check_name(&name), None, None];
        let (icon, color) = (form.icon, form.color);
        let subject = form.subject.clone();
        let mut entry = None;
        if let Subject::Entry(_) = &subject {
            let home = std::env::home_dir();
            match files::full_path(form.path.read(cx).text().trim(), home.as_deref()) {
                Ok(path) => {
                    entry = Some(Entry {
                        name: name.clone(),
                        target: Target::Folder(path),
                        icon,
                        color,
                    });
                }
                Err(error) => form.problems[1] = Some(error),
            }
        }
        let wrong = form.problems.iter().position(Option::is_some);
        if let Some(ix) = wrong {
            let input = if ix == 0 { &form.name } else { &form.path };
            return window.focus(&input.focus_handle(cx), cx);
        }
        let changed = is_changed(form, cx);
        let form = self.settings_view.sidebar.form.take();
        match (&subject, entry) {
            _ if !changed && !matches!(subject, Subject::NewCategory) => {}
            (Subject::NewCategory, _) => {
                if self.add_category(&name, icon, None, cx).is_none() {
                    self.settings_view.sidebar.form = form;
                    return;
                }
            }
            (Subject::Category(category), _) => {
                let Some(dir) = self.change_category(&category.dir, Some(&name), icon, cx) else {
                    self.settings_view.sidebar.form = form;
                    self.follow_sidebar_form(cx);
                    return;
                };
                self.settings_view.sidebar.row = Some(format!("category/{dir}"));
            }
            (Subject::Entry(item), Some(entry)) => {
                let result = folder.change(item, &entry);
                if self.sidebar_changed(result, cx).is_none() {
                    // What was typed stays, and belongs to the file as it is now.
                    self.settings_view.sidebar.form = form;
                    self.follow_sidebar_form(cx);
                    return;
                }
            }
            (Subject::Entry(_), None) => {}
        }
        window.focus(&self.settings_view.sidebar.handles.edit, cx);
    }

    /// Compares the open form with the files, which may have been moved or changed by hand.
    pub fn follow_sidebar_form(&mut self, cx: &mut Context<Self>) {
        const CHANGED: &str =
            "This was changed outside of this page. Save replaces that, Cancel keeps it.";
        let own = &self.own.files;
        let state = &mut self.settings_view.sidebar;
        let is_there = |id: &String| {
            own.categories.iter().any(|c| category_id(c) == *id)
                || own.all().any(|item| entry_id(&item.file) == *id)
        };
        state.removing = state.removing.take().filter(is_there);
        let Some(form) = &mut state.form else { return };
        let was_changed = is_changed(form, cx);
        let (now, is_same) = match &form.subject {
            Subject::NewCategory => return,
            Subject::Entry(item) => {
                // It can also have another number now.
                let moved = |other: &&Item| other.entry == item.entry;
                let now = own.find(&item.file).or_else(|| own.all().find(moved));
                let is_same = now.is_some_and(|now| now.entry == item.entry);
                (now.cloned().map(Subject::Entry), is_same)
            }
            Subject::Category(category) => {
                let moved = |other: &&Category| other.name == category.name;
                let mut all = own.categories.iter();
                let now = own.category(&category.dir).or_else(|| all.find(moved));
                let is_same =
                    now.is_some_and(|c| (&c.name, c.icon) == (&category.name, category.icon));
                (now.cloned().map(Subject::Category), is_same)
            }
        };
        let can_edit = !matches!(&now, Some(Subject::Entry(item)) if item.entry.is_err());
        match now {
            Some(now) if can_edit && (is_same || was_changed) => {
                form.subject = now;
                if !is_same {
                    form.problems[2] = Some(CHANGED.into());
                }
            }
            _ => state.form = None,
        }
        cx.notify();
    }

    fn browse_for_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.settings_view.sidebar.form else {
            return;
        };
        let home = std::env::home_dir();
        let start = files::full_path(form.path.read(cx).text().trim(), home.as_deref()).ok();
        let input = form.path.clone();
        let wanted = Wanted {
            title: "Choose a folder",
            button: "Choose",
            files: false,
        };
        let set = move |_: &mut Self, path: PathBuf, _: &mut Window, cx: &mut Context<Self>| {
            let home = std::env::home_dir();
            let text = files::short_path(&path, home.as_deref());
            let text = text.unwrap_or_else(|_| path.display().to_string());
            input.update(cx, |input, cx| input.set_text(text, cx));
        };
        self.ask_path(wanted, start.or(home.clone()), set, window, cx);
    }

    // Moving and removing

    fn step_own(&mut self, item: &Path, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.step_entry(item, down, cx) {
            self.keep_focus(entry_id(&file), down, window, cx);
        }
    }

    fn step_category(
        &mut self,
        category: &Category,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = category_id(category);
        let Some(ix) = self.sections().iter().position(|known| *known == id) else {
            return;
        };
        let to = if down { ix + 1 } else { ix.saturating_sub(1) };
        self.place_section(&id, to, cx);
        // Its number is part of the id, so look it up at its new place.
        if let Some(id) = self.sections().get(to) {
            self.keep_focus(id.clone(), down, window, cx);
        }
    }

    fn keep_focus(&mut self, row: String, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.settings_view.sidebar;
        state.row = Some(row);
        let handles = &state.handles;
        window.focus(if down { &handles.down } else { &handles.up }, cx);
    }

    fn open_sidebar_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.sidebar_folder(cx) else {
            return;
        };
        match folder.create() {
            Ok(()) => self.go(Page::Folder(folder.full_path(Path::new(""))), cx),
            Err(error) => self.report(format!("Cannot create the folder: {error}"), cx),
        }
    }

    // Drawing

    /// A square button at the end of a row.
    fn own_tool(
        &self,
        name: &str,
        id: &str,
        handle: Option<&FocusHandle>,
        glyph: AnyElement,
        theme: Theme,
    ) -> Stateful<Div> {
        let own = self.settings_view.sidebar.row.as_deref() == Some(id);
        let id = SharedString::from(format!("{name} {id}"));
        let ring = BoxShadow::new(px(0.), px(0.), theme.text.into()).spread_radius(px(2.));
        div()
            .debug_selector(|| id.to_string())
            .id(id)
            .size(px(26.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            // Quiet until the mouse is on the row.
            .opacity(0.7)
            .group_hover(TOOLS, |button| button.opacity(1.))
            .cursor_pointer()
            .hover(|button| button.bg(theme.track))
            .when_some(handle.filter(|_| own), |button, handle| {
                button.track_focus(handle)
            })
            .tab_index(0)
            .focus_visible(|button| button.opacity(1.).bg(theme.raised).shadow(vec![ring]))
            .child(glyph)
    }

    /// Pencil and cross.
    fn edit_tools(&self, subject: Subject, theme: Theme, cx: &mut Context<Self>) -> Div {
        let id = subject.id();
        let handles = &self.settings_view.sidebar.handles;
        let can_edit = !matches!(&subject, Subject::Entry(item) if item.entry.is_err());
        let glyph = |path, size| {
            window_glyph(path, theme.muted)
                .size(px(size))
                .into_any_element()
        };
        let edit = self
            .own_tool("edit", &id, Some(&handles.edit), glyph(PENCIL, 13.), theme)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_sidebar_form(subject.clone(), window, cx);
            }));
        let remove = self
            .own_tool("remove", &id, None, glyph(CROSS, 10.), theme)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                let state = &mut this.settings_view.sidebar;
                state.form = None;
                state.removing = Some(id.clone());
                window.focus(&state.handles.keep, cx);
                cx.notify();
            }));
        div()
            .flex()
            .flex_none()
            .when(!can_edit, |tools| tools.child(div().size(px(26.))))
            .when(can_edit, |tools| tools.child(edit))
            .child(remove)
    }

    fn own_arrow(
        &self,
        id: &str,
        down: bool,
        enabled: bool,
        step: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let state = &self.settings_view.sidebar;
        let (name, handle) = if down {
            ("down", &state.handles.down)
        } else {
            ("up", &state.handles.up)
        };
        let is_own = state.row.as_deref() == Some(id);
        self.arrow(format!("{name} {id}"), down, enabled, theme)
            .when(is_own, |button| button.track_focus(handle))
            .when(enabled, |button| {
                button.on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    step(this, down, window, cx);
                }))
            })
    }

    /// The question before something is removed, in place of its row.
    fn removal(
        &self,
        text: String,
        remove: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keep = action_button("Keep", false, true, theme)
            .track_focus(&self.settings_view.sidebar.handles.keep)
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_view.sidebar.removing = None;
                cx.notify();
            }));
        let remove = danger_button("Remove", theme).on_click(cx.listener(move |this, _, _, cx| {
            this.settings_view.sidebar.removing = None;
            remove(this, cx);
        }));
        div()
            .id("own question")
            .debug_selector(|| "own question".into())
            .px(px(16.))
            .py(px(10.))
            .flex()
            .when(narrow, |question| question.flex_col())
            .when(!narrow, |question| question.items_center())
            .gap(px(12.))
            .line_height(px(19.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.settings_view.sidebar.removing = None;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .min_w_0()
                    .when(!narrow, |line| line.flex_1())
                    .child(text),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(keep)
                    .child(remove),
            )
            .into_any_element()
    }

    pub(super) fn own_header(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hint = "Add folders and sort them into categories. Everything on this page is saved \
                    at once.";
        let category = keyboard(button("Add category", theme), theme).on_click(cx.listener(
            |this, _, window, cx| this.open_sidebar_form(Subject::NewCategory, window, cx),
        ));
        let folder = keyboard(button("Add folder", theme), theme)
            .on_click(cx.listener(|this, _, window, cx| this.ask_for_place(None, window, cx)));
        let server = keyboard(button("Add server", theme), theme)
            .on_click(cx.listener(|this, _, window, cx| this.add_server(None, window, cx)));
        let header = div()
            .flex()
            .when(narrow, |header| header.flex_col())
            .when(!narrow, |header| header.items_center())
            .gap(px(if narrow { 10. } else { 24. }))
            .child(
                div()
                    .when(!narrow, |hint| hint.flex_1().min_w_0())
                    .line_height(px(19.))
                    .text_color(theme.muted)
                    .child(hint),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(folder)
                    .child(server)
                    .child(category),
            );
        let form = self.settings_view.sidebar.form.as_ref();
        let form = form.filter(|form| matches!(form.subject, Subject::NewCategory));
        let form =
            form.map(|form| settings_panel(vec![self.own_form(form, narrow, theme, cx)], theme));
        let wrong = self.own.problem.clone();
        let limit = self.own.files.too_many;
        let limit = limit.then(|| "The sidebar only shows the first 200 entries.".to_string());
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(header)
            .children(
                wrong
                    .into_iter()
                    .chain(limit)
                    .map(|text| problem(text, theme)),
            )
            .children(form)
            .into_any_element()
    }

    /// The line with the folder of the files.
    pub(super) fn own_footer(&self, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let folder = self.own.folder.as_ref()?.full_path(Path::new(""));
        let path = mono(folder.display().to_string()).truncate();
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(3.))
            .text_size(px(12.))
            .text_color(theme.muted)
            .child("Own categories are folders and own entries are files, so you can also edit them by hand.")
            .child(path);
        let open = keyboard(button("Open folder", theme), theme)
            .on_click(cx.listener(|this, _, _, cx| this.open_sidebar_folder(cx)));
        let footer = div().flex().items_center().gap(px(24.)).px(px(16.));
        Some(footer.child(text).child(open).into_any_element())
    }

    /// The entries that are in no category. None if there are none.
    pub(super) fn top_panel(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.own.files.items.is_empty() {
            return None;
        }
        let title = setting_row().child(heading("Below My PC").flex_1());
        let mut rows = vec![title.into_any_element()];
        rows.extend(self.own_rows(None, narrow, theme, cx));
        Some(settings_panel(rows, theme).into_any_element())
    }

    /// `can_go` is whether it can move up and down.
    pub(super) fn category_panel(
        &self,
        section: &str,
        can_go: [bool; 2],
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let category = self.own.files.category(category_of(section)?)?;
        let state = &self.settings_view.sidebar;
        let subject = Subject::Category(category.clone());
        let id = subject.id();
        let mut rows = Vec::new();
        if state.removing.as_ref() == Some(&id) {
            let dir = category.dir.clone();
            let remove = move |this: &mut Self, cx: &mut Context<Self>| {
                this.remove_category(&dir, cx);
            };
            rows.push(self.removal(removal_text(category), remove, narrow, theme, cx));
        } else {
            let arrow = |down: bool, cx: &mut Context<Self>| {
                let category = category.clone();
                let step =
                    move |this: &mut Self, down, window: &mut Window, cx: &mut Context<Self>| {
                        this.step_category(&category, down, window, cx);
                    };
                self.own_arrow(&id, down, can_go[usize::from(down)], step, theme, cx)
            };
            let arrows = [arrow(false, cx), arrow(true, cx)];
            let icon = category.icon;
            let title = div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(12.))
                .children(icon.map(|icon| {
                    let icon = self.icons.draw(icon, 18., theme.muted);
                    div()
                        .w(px(30.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .child(icon)
                }))
                .child(heading(category.name.clone()).min_w_0().truncate());
            let row = setting_row().group(TOOLS).gap(px(12.)).child(title).child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .children(arrows)
                    .child(self.edit_tools(subject, theme, cx)),
            );
            rows.push(row.into_any_element());
        }
        rows.extend(self.form_of(&id, narrow, theme, cx));
        if let Some(text) = &category.problem {
            let text = problem(text.clone(), theme).px(px(16.)).py(px(10.));
            rows.push(text.into_any_element());
        }
        rows.extend(self.own_rows(Some(&category.dir), narrow, theme, cx));
        rows.push(self.add_line(&category.dir, theme, cx));
        Some(settings_panel(rows, theme).into_any_element())
    }

    fn add_line(&self, dir: &str, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("add folder {dir}"));
        let dir = dir.to_string();
        let link = div()
            .debug_selector(|| id.to_string())
            .id(id)
            .h(px(26.))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            // In line with the icons and names above.
            .gap(px(18.))
            .rounded(px(6.))
            .bg(theme.raised)
            .text_color(theme.muted)
            .cursor_pointer()
            .hover(|link| link.bg(theme.hover).text_color(theme.text))
            .child(window_glyph(PLUS, theme.muted).size(px(10.)))
            .child("Add folder")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask_for_place(Some(dir.clone()), window, cx);
            }));
        div()
            .px(px(16.))
            .py(px(7.))
            .flex()
            .child(keyboard(link, theme))
            .into_any_element()
    }

    fn own_rows(
        &self,
        category: Option<&str>,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for item in self.own.files.items_in(category) {
            let id = entry_id(&item.file);
            if self.settings_view.sidebar.removing.as_ref() == Some(&id) {
                let stays = match item.server() {
                    Some(_) => "Its files stay, and its password is forgotten.",
                    None => "The folder itself stays.",
                };
                let text = format!("Remove “{}” from the sidebar? {stays}", item.name);
                let file = item.file.clone();
                let remove = move |this: &mut Self, cx: &mut Context<Self>| {
                    this.remove_entry(&file, cx);
                };
                rows.push(self.removal(text, remove, narrow, theme, cx));
                continue;
            }
            rows.push(self.own_row(item, narrow, theme, cx).into_any_element());
            rows.extend(self.form_of(&id, narrow, theme, cx));
        }
        rows
    }

    fn own_row(
        &self,
        item: &Item,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = entry_id(&item.file);
        let is_broken = item.entry.is_err();
        let wrong = self.place_problem(item);
        let is_faded = wrong.is_some();
        let subject = Subject::Entry(item.clone());
        let arrow = |down: bool, cx: &mut Context<Self>| {
            let file = item.file.clone();
            let step = move |this: &mut Self, down, window: &mut Window, cx: &mut Context<Self>| {
                this.step_own(&file, down, window, cx);
            };
            let enabled = self.next_place(item, down).is_some();
            self.own_arrow(&id, down, enabled, step, theme, cx)
        };
        let arrows = [arrow(false, cx), arrow(true, cx)];
        let entry = item.entry.as_ref().ok();
        let color = entry.and_then(|entry| theme.named(entry.color?));
        let path = item.path().map(|path| path.display().to_string());
        let path = path.or_else(|| item.server().map(crate::server_files::url));
        let note = match (&wrong, path) {
            (Some(wrong), _) if is_broken => wrong.clone(),
            (_, path) => path.unwrap_or_default(),
        };
        let small = div()
            .min_w_0()
            .truncate()
            .text_size(px(12.))
            .text_color(if is_broken { theme.danger } else { theme.muted })
            .when(!is_broken, |note| note.font_family(MONO))
            .child(note);
        let name = div()
            .min_w_0()
            .truncate()
            .when(is_faded, |name| name.text_color(theme.muted))
            .child(item.name.clone());
        let texts = if narrow {
            let texts = div().flex_1().min_w_0().flex().flex_col().gap(px(1.));
            texts
                .child(name)
                .when(is_broken, |texts| texts.child(small))
        } else {
            let texts = div().flex_1().min_w_0().flex().items_center().gap(px(12.));
            texts
                .child(name.w(px(150.)).flex_none())
                .child(small.flex_1())
        };
        let away = (is_faded && !is_broken && !narrow).then(|| {
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child("Not there now")
        });
        let icon = self
            .icons
            .draw(self.place_icon(item), 18., color.unwrap_or(theme.muted));
        div()
            .debug_selector(|| id.clone())
            .id(SharedString::from(id.clone()))
            .group(TOOLS)
            .min_h(px(46.))
            .px(px(16.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .w(px(30.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .when(is_faded, |icon| icon.opacity(0.5))
                    .child(icon),
            )
            .child(texts)
            .children(away)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .children(arrows)
                    .child(self.edit_tools(subject.clone(), theme, cx)),
            )
            .when_some(wrong, |row, wrong| row.tooltip(tip(wrong)))
            .when(!is_broken, |row| {
                row.cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_sidebar_form(subject.clone(), window, cx);
                    }))
            })
    }

    fn form_of(
        &self,
        id: &str,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let form = self.settings_view.sidebar.form.as_ref()?;
        (form.subject.id() == id).then(|| self.own_form(form, narrow, theme, cx))
    }

    fn own_form(
        &self,
        form: &Form,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let [name_problem, path_problem, other_problem] = &form.problems;
        let wrong = |text: &Option<String>| {
            text.clone().map(|text| {
                let text = problem(text, theme).text_size(px(12.)).line_height(px(17.));
                text.into_any_element()
            })
        };
        // The name of a part is beside it, or above it when there is little room.
        let part = |title: &'static str, rows: Vec<AnyElement>| {
            let title = div()
                .font_weight(FontWeight::BOLD)
                .when(!narrow, |title| title.w(px(84.)).flex_none().pt(px(8.)))
                .child(title);
            let rows = div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .when(!narrow, |rows| rows.flex_1())
                .children(rows);
            div()
                .flex()
                .when(narrow, |part| part.flex_col())
                .gap(px(if narrow { 7. } else { 12. }))
                .child(title)
                .child(rows)
        };
        let name = TextField {
            id: "field own name",
            input: form.name.clone(),
            is_wrong: name_problem.is_some(),
            is_path: false,
        };
        let line = div()
            .flex()
            .gap(px(8.))
            .child(self.own_icon_button(form, theme, cx))
            .child(name);
        let mut rows = vec![line.into_any_element()];
        rows.extend(wrong(name_problem));
        if form.picking_icon {
            rows.push(self.own_icon_picker(form, theme, cx).into_any_element());
        }
        let mut parts = vec![part("Name", rows)];
        let is_entry = matches!(form.subject, Subject::Entry(_));
        if is_entry {
            let path = TextField {
                id: "field own path",
                input: form.path.clone(),
                is_wrong: path_problem.is_some(),
                is_path: true,
            };
            let browse = action_button("Browse", false, true, theme)
                .h(px(34.))
                .on_click(cx.listener(|this, _, window, cx| this.browse_for_form(window, cx)));
            let line = div().flex().gap(px(8.)).child(path).child(browse);
            let mut rows = vec![line.into_any_element()];
            rows.extend(wrong(path_problem));
            parts.push(part("Folder", rows));
            let colors = self.own_colors(form, theme, cx).into_any_element();
            parts.push(part("Color", vec![colors]));
        }
        let (save, enabled) = match form.subject {
            Subject::NewCategory => ("Add", true),
            _ => ("Save entry", is_changed(form, cx)),
        };
        let save = if is_entry || save == "Add" {
            save
        } else {
            "Save category"
        };
        let save = action_button(save, true, enabled, theme)
            .debug_selector(|| "own save".into())
            .when(enabled, |button| {
                button
                    .on_click(cx.listener(|this, _, window, cx| this.save_sidebar_form(window, cx)))
            });
        let cancel = action_button("Cancel", false, true, theme)
            .debug_selector(|| "own cancel".into())
            .on_click(cx.listener(|this, _, window, cx| this.close_sidebar_form(window, cx)));
        div()
            .id("own form")
            .debug_selector(|| "own form".into())
            .relative()
            .child(self.reveal_form(cx))
            .m(px(8.))
            .p(px(16.))
            .rounded(px(10.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(16.))
            // The field also reports this when it loses the focus, so it is caught before.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_sidebar_form(window, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_sidebar_form(window, cx);
                }
            }))
            .children(parts)
            .children(wrong(other_problem))
            .child(div().flex().gap(px(8.)).child(save).child(cancel))
            .into_any_element()
    }

    /// Scrolls as little as needed to show the whole form, once.
    fn reveal_form(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = &self.settings_view.sidebar;
        let (reveal, scroll) = (state.reveal.clone(), state.scroll.clone());
        let this = cx.weak_entity();
        canvas(
            move |area, _, cx| {
                if !reveal.replace(false) {
                    return;
                }
                let (view, offset) = (scroll.bounds(), scroll.offset());
                let below = area.bottom() + px(20.) - view.bottom();
                // The row above the form stays visible.
                let room = area.top() - px(64.) - view.top();
                let by = below.min(room);
                if by > px(0.) {
                    scroll.set_offset(point(offset.x, offset.y - by));
                    cx.defer(move |cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .top_0()
        .left_0()
    }

    fn own_icon_button(&self, form: &Form, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let icon = form.icon.or(match &form.subject {
            Subject::Entry(item) => Some(self.place_icon(item)),
            _ => None,
        });
        let border = if form.picking_icon {
            theme.accent
        } else {
            theme.track
        };
        let color = form.color.and_then(|color| theme.named(color));
        let color = color.unwrap_or(theme.text);
        let button = div()
            .id("own icon")
            .debug_selector(|| "own icon".into())
            .h(px(34.))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .hover(|button| button.bg(theme.hover))
            .map(|button| match icon {
                Some(icon) => button.child(self.icons.draw(icon, 16., color)),
                None => button.child(div().text_color(theme.muted).child("No icon")),
            })
            .child(self.icons.draw_rotated(Icon::Chevron, 10., theme.muted, 1))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(form) = &mut this.settings_view.sidebar.form {
                    form.picking_icon = !form.picking_icon;
                    cx.notify();
                }
            }));
        keyboard(button, theme)
    }

    fn own_icon_picker(&self, form: &Form, theme: Theme, cx: &mut Context<Self>) -> Div {
        let none = match form.subject {
            Subject::Entry(_) => "Automatic",
            _ => "No icon",
        };
        let choices = PLACE_ICONS.map(|(icon, name)| (Some(icon), name));
        let choices = [(None, none)].into_iter().chain(choices);
        let choices = choices.map(|(icon, name)| {
            let chosen = form.icon == icon;
            let choice = div()
                .id(name)
                .debug_selector(|| format!("own icon {name}"))
                .h(px(32.))
                .min_w(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .bg(if chosen { theme.selected } else { theme.raised })
                .when(!chosen, |choice| {
                    choice.hover(|choice| choice.bg(theme.track))
                })
                .map(|choice| match icon {
                    Some(icon) => choice
                        .tooltip(tip(name))
                        .child(self.icons.draw(icon, 16., theme.text)),
                    None => choice.px(px(10.)).text_size(px(12.)).child(name),
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(form) = &mut this.settings_view.sidebar.form {
                        form.icon = icon;
                        cx.notify();
                    }
                }));
            keyboard(choice, theme)
        });
        div()
            .p(px(8.))
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .rounded(px(8.))
            .bg(theme.raised)
            .children(choices)
    }

    fn own_colors(&self, form: &Form, theme: Theme, cx: &mut Context<Self>) -> Div {
        let choices = [None].into_iter().chain(COLORS.map(Some)).map(|name| {
            let chosen = form.color == name;
            let color = name.and_then(|name| theme.named(name));
            let dot = div()
                .size(px(16.))
                .rounded_full()
                .bg(color.unwrap_or(theme.muted));
            let label = name.unwrap_or("none");
            let choice = div()
                .id(SharedString::from(format!("own color {label}")))
                .debug_selector(|| format!("own color {label}"))
                .size(px(30.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.panel)
                .border_2()
                .border_color(if chosen { theme.text } else { theme.panel })
                .cursor_pointer()
                .hover(|choice| choice.bg(theme.track))
                .tooltip(tip(match name {
                    Some(name) => format!("{}{}", name[..1].to_uppercase(), &name[1..]),
                    None => "Like the others".into(),
                }))
                .child(dot)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(form) = &mut this.settings_view.sidebar.form {
                        form.color = name;
                        cx.notify();
                    }
                }));
            keyboard(choice, theme)
        });
        div().flex().flex_wrap().gap(px(4.)).children(choices)
    }
}

/// An own element, since only drawing knows where the focus is.
#[derive(IntoElement)]
struct TextField {
    id: &'static str,
    input: Entity<Input>,
    is_wrong: bool,
    is_path: bool,
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(window);
        let focus = self.input.focus_handle(cx);
        let border = match (self.is_wrong, focus.is_focused(window)) {
            (true, _) => theme.danger,
            (false, true) => theme.accent,
            (false, false) => theme.track,
        };
        let id = self.id;
        div()
            .id(id)
            .debug_selector(|| id.into())
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.prevent_default();
                window.focus(&focus, cx);
            })
            .flex_1()
            .min_w_0()
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(border)
            .when(self.is_path, |field| {
                field.font_family(MONO).text_size(px(12.))
            })
            .cursor_text()
            .child(self.input)
    }
}

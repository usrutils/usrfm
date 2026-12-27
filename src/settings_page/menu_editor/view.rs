// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How the menu editor looks.

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, BoxShadow, Context, Div, DragMoveEvent, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Render, SharedString, Stateful, Window, canvas, div, point, prelude::*, px,
};

use super::super::fields::join_command;
use super::{Dragged, Form, MenuEditor, Side, Target, about, can_have_types};
use crate::custom_menu::{BuiltIn, MAX_DEPTH, MAX_ENTRIES, Run, ShowFor};
use crate::icon::Icon;
use crate::input::{Cancel, Input};
use crate::menu_files::{Item, Kind, Problems};
use crate::parts;
use crate::theme::{MONO, Theme};
use crate::widgets::{
    action_button, button, keyboard, mono, problem, segment, segments, window_glyph,
};

const CROSS: &str = "M2 2L10 10M10 2L2 10";
const PLUS: &str = "M6 1.5V10.5M1.5 6H10.5";
const PENCIL: &str = "M1.8 10.2L2.4 7.6L8.2 1.8L10.2 3.8L4.4 9.6Z";
/// The rows, for the buttons in them.
const TOOLS: &str = "menu row";
/// How far each level is moved to the right.
const INDENT: f32 = 22.;
const ROW: f32 = 36.;
/// Height of a separator. Enough for its buttons.
const LINE: f32 = 28.;

/// Name and explanation of the choices for when an entry shows.
fn about_place(show_for: ShowFor) -> (&'static str, &'static str) {
    match show_for {
        ShowFor::Any => ("Always", "On files, folders and empty space."),
        ShowFor::Selection => ("Selection", "When any file or folder is selected."),
        ShowFor::Files => ("Files", "When only files are selected."),
        ShowFor::Folders => (
            "Folders",
            "When only folders are selected, and on empty space for the open folder.",
        ),
        ShowFor::Empty => ("Empty space", "When nothing is selected."),
    }
}

const PLACES: [ShowFor; 5] = [
    ShowFor::Any,
    ShowFor::Selection,
    ShowFor::Files,
    ShowFor::Folders,
    ShowFor::Empty,
];

const PLACEHOLDERS: [(&str, &str); 3] = [
    ("{path}", "The first selected file or folder"),
    ("{paths}", "Everything selected, one after the other"),
    ("{dir}", "The open folder"),
];

fn count(number: usize, one: &str, many: &str) -> String {
    match number {
        1 => format!("1 {one}"),
        _ => format!("{number} {many}"),
    }
}

/// The label below the mouse.
struct DragLabel(SharedString);

impl Render for DragLabel {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div()
            .px(px(12.))
            .py(px(7.))
            .rounded(px(8.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.accent)
            .text_color(theme.text)
            .text_size(px(13.))
            .child(self.0.clone())
    }
}

/// Like `keyboard`, for a button in a row. The color of the row can change, so only the
/// focused button has a background.
fn in_row(button: Stateful<Div>, theme: Theme) -> Stateful<Div> {
    let ring = BoxShadow::new(px(0.), px(0.), theme.text.into()).spread_radius(px(2.));
    button
        .tab_index(0)
        .focus_visible(|button| button.opacity(1.).bg(theme.raised).shadow(vec![ring]))
        .cursor_pointer()
        .hover(|button| button.bg(theme.track))
}

impl MenuEditor {
    fn draw(&self, icon: Icon, size: f32, color: gpui::Rgba, turns: u8) -> Option<AnyElement> {
        let icons = self.icons.as_ref()?;
        Some(icons.draw_rotated(icon, size, color, turns))
    }

    /// A small square button at the end of a row.
    fn tool(
        &self,
        name: &str,
        path: &Path,
        handle: &FocusHandle,
        enabled: bool,
        theme: Theme,
    ) -> Stateful<Div> {
        let id = format!("{name} {}", path.display());
        let own = self.row.as_deref() == Some(path);
        div()
            .debug_selector(|| id.clone())
            .id(SharedString::from(id))
            .size(px(26.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            // Quiet until the mouse is on the row.
            .opacity(0.6)
            .group_hover(TOOLS, |button| button.opacity(1.))
            .when(own, |button| button.track_focus(handle))
            .when(enabled, |button| in_row(button, theme))
    }

    fn tools(&self, item: &Item, theme: Theme, cx: &mut Context<Self>) -> Div {
        let path = &item.path;
        let arrow = |down: bool, cx: &mut Context<Self>| {
            let enabled = self.next_place(item, down).is_some();
            let color = if enabled { theme.muted } else { theme.track };
            let (name, handle) = if down {
                ("move down", &self.handles.down)
            } else {
                ("move up", &self.handles.up)
            };
            let path = path.clone();
            self.tool(name, &path, handle, enabled, theme)
                .children(self.draw(Icon::Up, 13., color, if down { 2 } else { 0 }))
                .when(enabled, |button| {
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.step(&path, down, cx);
                    }))
                })
        };
        let (up, down) = (arrow(false, cx), arrow(true, cx));
        let edit = if item.is_separator() {
            // In line with the other rows.
            div().size(px(26.)).flex_none().into_any_element()
        } else {
            let path = path.clone();
            self.tool("edit", &path, &self.handles.edit, true, theme)
                .child(window_glyph(PENCIL, theme.muted).size(px(13.)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.edit(&path, cx);
                }))
                .into_any_element()
        };
        let remove = {
            let path = path.clone();
            self.tool("remove", &path, &self.handles.remove, true, theme)
                .child(window_glyph(CROSS, theme.muted).size(px(10.)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ask_to_remove(&path, cx);
                }))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(up)
            .child(down)
            .child(edit)
            .child(remove)
    }

    /// What an item does, and when it shows.
    fn notes(&self, item: &Item) -> (String, String) {
        if let Some(target) = &item.link {
            return (format!("Link to {}", target.display()), String::new());
        }
        let entry = match &item.kind {
            Kind::Submenu { .. } => {
                let (entries, _) = item.count();
                let text = match entries {
                    0 => "Empty, so the menu does not show it".into(),
                    _ => count(entries, "entry", "entries"),
                };
                return (text, String::new());
            }
            Kind::Broken(error) => return (error.clone(), String::new()),
            Kind::Entry(entry) => entry,
        };
        let what = match &entry.run {
            Run::Command(command) => join_command(command),
            Run::Script(_) => "Script".into(),
            Run::BuiltIn(action) if !parts::has_entry(*action) => "Switched off in Plugins".into(),
            Run::BuiltIn(action) => {
                let (name, ..) = about(*action);
                if name == entry.name {
                    String::new()
                } else {
                    name.into()
                }
            }
        };
        let when = if entry.extensions.is_empty() {
            about_place(entry.show_for).0.into()
        } else {
            entry.extensions.join(", ")
        };
        (what, when)
    }

    fn row(&self, item: &Item, depth: usize, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.removing.as_ref() == Some(item) {
            return self.question(item, depth, theme, cx).into_any_element();
        }
        let path = item.path.clone();
        let left = px(12. + depth as f32 * INDENT);
        let is_editing = self
            .form
            .as_ref()
            .is_some_and(|form| form.target.path() == Some(&path));
        let is_broken = matches!(item.kind, Kind::Broken(_));
        let can_enter = item.is_submenu() && item.link.is_none();
        let (what, when) = self.notes(item);
        let is_command = item.link.is_none()
            && matches!(&item.kind, Kind::Entry(entry) if matches!(entry.run, Run::Command(_)));

        let small = |text: String| {
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(if is_broken { theme.danger } else { theme.muted })
                .child(text)
        };
        let has_what = !what.is_empty();
        let what = small(what).when(is_command, |what| what.font_family(MONO));
        let content = if item.is_separator() {
            let when = (when != about_place(ShowFor::Any).0).then(|| small(when));
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().flex_1().h(px(1.)).bg(theme.track))
                .children(when)
        } else {
            let icon = match &item.kind {
                Kind::Submenu { .. } if can_enter => {
                    let turns = u8::from(self.is_open(item));
                    let chevron = self.draw(Icon::Chevron, 12., theme.muted, turns);
                    let id = format!("toggle {}", crate::paths::slashed(&path));
                    let path = path.clone();
                    let button = div()
                        .debug_selector(|| id.clone())
                        .id(SharedString::from(id))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .children(chevron)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle(&path, cx);
                        }));
                    Some(in_row(button, theme).into_any_element())
                }
                // Its content is somewhere else.
                Kind::Submenu { .. } => self.draw(Icon::Folder, 16., theme.muted, 0),
                Kind::Entry(entry) => entry
                    .icon
                    .and_then(|icon| self.draw(icon, 16., theme.muted, 0)),
                Kind::Broken(_) => Some(
                    div()
                        .text_color(theme.danger)
                        .font_weight(FontWeight::BOLD)
                        .child("!")
                        .into_any_element(),
                ),
            };
            let name = div().min_w_0().truncate().child(item.name.clone());
            let texts = if self.narrow {
                let when = (!when.is_empty()).then(|| small(when).flex_none().max_w(px(76.)));
                let what = has_what.then_some(what);
                let notes = div().flex().gap(px(10.)).children(what).children(when);
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(name)
                    .child(notes)
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    // The notes of all levels start at the same place.
                    .child(name.w(px(214.) - left).flex_none())
                    .child(what.flex_1())
                    .when(!when.is_empty(), |texts| {
                        texts.child(small(when).w(px(96.)).flex_none())
                    })
            };
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .w(px(20.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .children(icon),
                )
                .child(texts)
        };
        let side = self
            .drop
            .as_ref()
            .filter(|(at, _)| cx.has_active_drag() && *at == path)
            .map(|(_, side)| *side);
        let height = match (item.is_separator(), self.narrow) {
            (true, _) => LINE,
            (false, true) => 48.,
            (false, false) => ROW,
        };
        let dragged = Dragged {
            path: path.clone(),
            name: if item.is_separator() {
                "Separator".into()
            } else {
                item.name.clone().into()
            },
        };
        let id = format!("item {}", crate::paths::slashed(&path));
        div()
            .debug_selector(|| id.clone())
            .id(SharedString::from(id))
            .group(TOOLS)
            .relative()
            .h(px(height))
            .flex_none()
            .pl(left)
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(7.))
            .map(|row| match side {
                Some(Side::Into) => row.bg(theme.selected),
                _ if is_editing => row.bg(theme.hover),
                _ => row.hover(|row| row.bg(theme.hover)),
            })
            .when(!item.is_separator(), |row| {
                row.cursor_pointer().on_click({
                    let path = path.clone();
                    cx.listener(move |this, _, _, cx| {
                        if can_enter {
                            this.toggle(&path, cx);
                        } else {
                            this.edit(&path, cx);
                        }
                    })
                })
            })
            .on_drag(dragged, |dragged, _, _, cx| {
                let name = dragged.name.clone();
                cx.new(|_| DragLabel(name))
            })
            .on_drag_move(cx.listener({
                let path = path.clone();
                move |this, event: &DragMoveEvent<Dragged>, _, cx| {
                    this.drag_over(&path, can_enter, event, cx);
                }
            }))
            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                this.dropped(&dragged.path, cx);
            }))
            .when(
                self.row.as_ref() == Some(&path) && self.form.is_none() && self.removing.is_none(),
                |row| row.child(self.revealer(cx)),
            )
            .child(content)
            .child(self.tools(item, theme, cx))
            .children(side.filter(|side| *side != Side::Into).map(|side| {
                div()
                    .absolute()
                    .left(left)
                    .right(px(8.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(theme.accent)
                    .map(|line| match side {
                        Side::Before => line.top(px(-1.)),
                        _ => line.bottom(px(-1.)),
                    })
            }))
            .into_any_element()
    }

    /// Asks before an item is removed, in its place.
    fn question(
        &self,
        item: &Item,
        depth: usize,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = format!("“{}”", item.name);
        let (entries, others) = item.count();
        let text = if item.link.is_some() {
            format!("Remove the link {name}? What it points to stays.")
        } else if item.is_separator() {
            "Remove this line?".into()
        } else if item.is_submenu() {
            let mut parts = Vec::new();
            if entries > 0 {
                parts.push(count(entries, "entry", "entries"));
            }
            if others > 0 {
                parts.push(count(others, "other file", "other files"));
            }
            let submenu = format!("Remove the submenu {name}");
            match parts.as_slice() {
                [] => format!("{submenu}?"),
                parts => format!(
                    "{submenu} with {}? This cannot be undone.",
                    parts.join(" and ")
                ),
            }
        } else {
            format!("Remove {name}? This cannot be undone.")
        };
        let cancel = action_button("Keep", false, true, theme)
            .track_focus(&self.handles.cancel)
            .h(px(28.))
            .on_click(cx.listener(|this, _, _, cx| this.keep(cx)));
        let remove = div()
            .id("Remove")
            .debug_selector(|| "button Remove".into())
            .h(px(28.))
            .px(px(14.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(8.))
            .bg(theme.danger)
            .text_color(theme.panel)
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .hover(|button| button.bg(theme.danger.alpha(0.85)))
            .child("Remove")
            .on_click(cx.listener(|this, _, _, cx| this.remove(cx)));
        let remove = keyboard(remove, theme);
        div()
            .id("question")
            .debug_selector(|| "question".into())
            .relative()
            .min_h(px(44.))
            .flex_none()
            .pl(px(18. + depth as f32 * INDENT))
            .pr(px(8.))
            .py(px(8.))
            .flex()
            .when(self.narrow, |question| question.flex_col())
            .when(!self.narrow, |question| question.items_center())
            .gap(px(12.))
            .rounded(px(10.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.keep(cx);
                }
            }))
            .child(self.revealer(cx))
            .child(
                div()
                    .min_w_0()
                    .when(!self.narrow, |line| line.flex_1())
                    .child(text),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(cancel)
                    .child(remove),
            )
    }

    /// The buttons that add something to the end of a submenu.
    fn add_line(&self, dir: &Path, depth: usize, theme: Theme, cx: &mut Context<Self>) -> Div {
        let link = |name: &'static str, cx: &mut Context<Self>| {
            let id = format!("add {name} {}", dir.display());
            let dir = dir.to_path_buf();
            let link = div()
                .debug_selector(|| id.clone())
                .id(SharedString::from(id))
                .h(px(24.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .rounded(px(6.))
                .bg(theme.raised)
                .cursor_pointer()
                .hover(|link| link.bg(theme.hover).text_color(theme.text))
                .child(window_glyph(PLUS, theme.muted).size(px(9.)))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| match name {
                    "Entry" => this.add(Target::NewEntry(dir.clone()), cx),
                    "Submenu" => this.add(Target::NewSubmenu(dir.clone()), cx),
                    _ => this.add_separator(&dir, cx),
                }));
            keyboard(link, theme)
        };
        let has_room = dir.components().count() < MAX_DEPTH;
        div()
            .h(px(32.))
            .flex_none()
            // The plus is below the icons.
            .pl(px(12. + depth as f32 * INDENT - 2.))
            .flex()
            .items_center()
            .gap(px(2.))
            .text_size(px(12.))
            .text_color(theme.muted)
            .child(link("Entry", cx))
            .when(has_room, |line| line.child(link("Submenu", cx)))
            .child(link("Separator", cx))
    }

    fn level(
        &self,
        dir: &Path,
        items: &[Item],
        depth: usize,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for item in items {
            rows.push(self.row(item, depth, theme, cx));
            if let Some(form) = &self.form
                && form.target.path() == Some(&item.path)
            {
                rows.push(self.form(form, theme, window, cx));
            }
            if let Kind::Submenu { items, .. } = &item.kind
                && self.is_open(item)
            {
                rows.extend(self.level(&item.path, items, depth + 1, theme, window, cx));
                rows.push(
                    self.add_line(&item.path, depth + 1, theme, cx)
                        .into_any_element(),
                );
            }
        }
        if let Some(form) = &self.form
            && let Target::NewEntry(new) | Target::NewSubmenu(new) = &form.target
            && new == dir
        {
            rows.push(self.form(form, theme, window, cx));
        }
        rows
    }

    /// False: its file or folder is gone, so no row leads to it.
    fn has_place(&self, form: &Form) -> bool {
        match &form.target {
            Target::NewEntry(dir) | Target::NewSubmenu(dir) => {
                dir.as_os_str().is_empty() || self.find(dir).is_some()
            }
            Target::Entry { path, .. } => self.find(path).is_some(),
            Target::Name(item) | Target::Locked(item) => self.find(&item.path).is_some(),
        }
    }

    fn text_field(
        &self,
        id: &'static str,
        input: &Entity<Input>,
        is_wrong: bool,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focus = input.focus_handle(cx);
        let border = match (is_wrong, focus.is_focused(window)) {
            (true, _) => theme.danger,
            (false, true) => theme.accent,
            (false, false) => theme.track,
        };
        div()
            .id(id)
            .debug_selector(|| id.into())
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
            })
            .h(px(34.))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(border)
            .cursor_text()
            .child(input.clone())
    }

    fn form(
        &self,
        form: &Form,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_entry = matches!(form.target, Target::NewEntry(_) | Target::Entry { .. });
        let problems = form.problems(cx);
        // Not before the user had a chance to type something.
        let shown = |problem: &Option<String>, input: &Entity<Input>| {
            let input = input.read(cx);
            let typed = !input.text().is_empty() && !input.focus_handle(cx).is_focused(window);
            problem.clone().filter(|_| form.tried || typed)
        };
        let name_problem = shown(&problems.name, &form.name);
        let command_problem = shown(&problems.command, &form.command);
        let types_problem = shown(&problems.extensions, &form.extensions);
        let small = |text: String| {
            div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(theme.muted)
                .child(text)
        };
        let wrong = |text: String| problem(text, theme).text_size(px(12.)).line_height(px(17.));
        let narrow = self.narrow;
        // The name of a part is beside it, or above it when there is little room.
        let part = |title: &'static str, rows: Vec<AnyElement>| {
            let title = div()
                .font_weight(FontWeight::BOLD)
                .when(!narrow, |title| title.w(px(112.)).flex_none().pt(px(8.)))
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
                .gap(px(7.))
                .child(title)
                .child(rows)
        };

        let mut parts: Vec<Div> = Vec::new();
        if let Some(text) = form.outdated {
            let can_load = form.target.path().is_some_and(|p| self.find(p).is_some());
            let load = action_button("Load the new version", false, true, theme)
                .on_click(cx.listener(|this, _, _, cx| this.load_new_version(cx)));
            parts.push(
                div()
                    .debug_selector(|| "outdated".into())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .child(wrong(format!("{text} Nothing was overwritten.")).text_size(px(13.)))
                    .when(can_load, |line| line.child(load)),
            );
        }
        if let Target::Locked(item) = &form.target {
            let text = match (&item.link, &item.kind) {
                (Some(target), _) => {
                    format!("This is a link to {}. Edit it there.", target.display())
                }
                (None, Kind::Broken(error)) => {
                    format!("The menu cannot use this file: {error}")
                }
                _ => String::new(),
            };
            parts.push(div().child(text));
        } else {
            let field = self.text_field(
                "field menu name",
                &form.name,
                name_problem.is_some(),
                theme,
                window,
                cx,
            );
            let line = div()
                .flex()
                .gap(px(8.))
                .when(is_entry, |line| {
                    line.child(self.icon_button(form, theme, cx))
                })
                .child(field.flex_1().min_w_0());
            let mut rows = vec![line.into_any_element()];
            rows.extend(name_problem.map(|text| wrong(text).into_any_element()));
            if form.picking_icon {
                rows.push(self.icon_picker(form, theme, cx).into_any_element());
            }
            parts.push(part("Name", rows));
        }
        if let Target::Name(item) = &form.target
            && !item.is_submenu()
        {
            let text = "A script. It gets the selected files as arguments. Open the file to \
                        change what it does.";
            parts.push(small(text.into()));
        }
        if is_entry {
            let kinds = [("Built-in action", false), ("Run a command", true)];
            let kinds = segments(theme).children(kinds.map(|(name, runs)| {
                segment(name, form.runs_command == runs, theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let Some(form) = &mut this.form else { return };
                        form.runs_command = runs;
                        let action = form.action;
                        if !runs {
                            this.choose_action(action, cx);
                        }
                        cx.notify();
                    },
                ))
            }));
            let mut rows = vec![div().flex().child(kinds).into_any_element()];
            if form.runs_command {
                let field = self
                    .text_field(
                        "field menu command",
                        &form.command,
                        command_problem.is_some(),
                        theme,
                        window,
                        cx,
                    )
                    .font_family(MONO)
                    .text_size(px(12.));
                let words = PLACEHOLDERS.map(|(word, meaning)| {
                    div()
                        .flex()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.muted)
                        .child(mono(word).w(px(60.)).flex_none().text_color(theme.text))
                        .child(div().flex_1().min_w_0().child(meaning))
                });
                rows.push(field.into_any_element());
                rows.extend(command_problem.map(|text| wrong(text).into_any_element()));
                let words = div().flex().flex_col().gap(px(2.)).children(words);
                rows.push(words.into_any_element());
            } else {
                rows.push(self.actions(form, theme, cx).into_any_element());
                rows.push(small(about(form.action).2.into()).into_any_element());
            }
            parts.push(part("What it does", rows));

            let places = PLACES.map(|place| {
                let (name, _) = about_place(place);
                segment(name, form.show_for == place, theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(form) = &mut this.form {
                            form.show_for = place;
                            cx.notify();
                        }
                    },
                ))
            });
            let places = segments(theme).flex_wrap().children(places);
            let places = div().flex().child(places.flex_shrink(1.).min_w_0());
            let note = small(about_place(form.show_for).1.into());
            let rows = vec![places.into_any_element(), note.into_any_element()];
            parts.push(part("When it shows", rows));
            if can_have_types(form.show_for) {
                let field = self.text_field(
                    "field menu types",
                    &form.extensions,
                    types_problem.is_some(),
                    theme,
                    window,
                    cx,
                );
                let mut rows = vec![field.into_any_element()];
                rows.extend(types_problem.map(|text| wrong(text).into_any_element()));
                let note = "With a list, it only shows when all selected files have one of these \
                            types.";
                rows.push(small(note.into()).into_any_element());
                parts.push(part("File types", rows));
            }
        }
        parts.push(self.form_buttons(form, theme, cx));

        div()
            .id("menu form")
            .debug_selector(|| "menu form".into())
            .relative()
            .flex_none()
            .mx(px(6.))
            .my(px(6.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .rounded(px(10.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .cursor_default()
            // The field also reports this when it loses the focus, so it is caught before.
            .capture_action(cx.listener(|this, _: &Cancel, _, cx| this.escape(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.escape(cx);
                }
            }))
            .child(self.revealer(cx))
            .children(parts)
            .into_any_element()
    }

    /// Scrolls as little as needed to show the whole element around it, once.
    fn revealer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let reveal = self.reveal.clone();
        let scroll = self.scroll.clone();
        let this = cx.weak_entity();
        canvas(
            move |area, _, cx| {
                if !reveal.replace(false) {
                    return;
                }
                let (view, offset) = (scroll.bounds(), scroll.offset());
                let below = area.bottom() + px(20.) - view.bottom();
                let room = area.top() - px(56.) - view.top();
                let by = if room < px(0.) {
                    room
                } else {
                    below.min(room).max(px(0.))
                };
                if by != px(0.) {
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

    fn icon_button(&self, form: &Form, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let icon = form
            .icon
            .and_then(|icon| self.draw(icon, 16., theme.text, 0));
        let none = icon.is_none();
        let border = if form.picking_icon {
            theme.accent
        } else {
            theme.track
        };
        let button = div()
            .id("menu icon")
            .debug_selector(|| "menu icon".into())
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
            .children(icon)
            .when(none, |button| {
                button.child(div().text_color(theme.muted).child("No icon"))
            })
            .children(self.draw(Icon::Chevron, 10., theme.muted, 1))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(form) = &mut this.form {
                    form.picking_icon = !form.picking_icon;
                    cx.notify();
                }
            }));
        keyboard(button, theme)
    }

    fn icon_picker(&self, form: &Form, theme: Theme, cx: &mut Context<Self>) -> Div {
        let choices = std::iter::once(None).chain(Icon::ALL.iter().copied().map(Some));
        let choices = choices.map(|icon| {
            let chosen = form.icon == icon;
            let name = icon.map_or("none", Icon::name);
            let choice = div()
                .id(("menu icon", icon.map_or(0, |icon| icon as usize + 1)))
                .debug_selector(|| format!("menu icon {name}"))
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
                    Some(icon) => choice.children(self.draw(icon, 16., theme.text, 0)),
                    None => choice.px(px(8.)).text_size(px(12.)).child("No icon"),
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(form) = &mut this.form {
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

    fn actions(&self, form: &Form, theme: Theme, cx: &mut Context<Self>) -> Div {
        let actions = BuiltIn::ALL.iter().copied();
        let actions = actions
            .filter(|action| *action != BuiltIn::Separator)
            .filter(|action| parts::has_entry(*action) || *action == form.action);
        let chips = actions.map(|action| {
            let (name, ..) = about(action);
            let chosen = form.action == action;
            let chip = div()
                .id(name)
                .debug_selector(|| format!("action {}", action.name()))
                .h(px(28.))
                .px(px(10.))
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .bg(if chosen { theme.selected } else { theme.hover })
                .when(!chosen, |chip| chip.hover(|chip| chip.bg(theme.track)))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_action(action, cx)));
            keyboard(chip, theme)
        });
        div().flex().flex_wrap().gap(px(6.)).children(chips)
    }

    fn form_buttons(&self, form: &Form, theme: Theme, cx: &mut Context<Self>) -> Div {
        let (name, close) = match &form.target {
            Target::NewEntry(_) => ("Add entry", "Cancel"),
            Target::NewSubmenu(_) => ("Add submenu", "Cancel"),
            Target::Entry { .. } => ("Save entry", "Cancel"),
            Target::Name(_) => ("Save name", "Cancel"),
            Target::Locked(_) => ("", "Close"),
        };
        let wrong = form.tried && form.problems(cx) != Problems::default();
        let is_new = form.target.path().is_none();
        let enabled = (is_new || form.is_changed(cx)) && form.outdated.is_none() && !wrong;
        let save = (!name.is_empty()).then(|| {
            action_button(name, true, enabled, theme)
                .debug_selector(|| "menu save".into())
                .when(enabled, |button| {
                    button.on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                })
        });
        let cancel = action_button(close, false, true, theme)
            .debug_selector(|| "menu cancel".into())
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)));
        let is_folder =
            matches!(&form.target, Target::Name(item) if item.is_submenu() && item.link.is_none());
        let file = form.target.path().filter(|_| !is_folder).map(|path| {
            let path = path.to_path_buf();
            action_button("Open file", false, true, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.open_file(&path, cx)))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(form.problem.clone().map(|text| problem(text, theme)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .children(save)
                    .child(cancel)
                    .child(div().flex_1())
                    .children(file),
            )
    }
}

impl Render for MenuEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(handle) = self.focus.take() {
            window.focus(&handle, cx);
        }
        let theme = Theme::of(window);
        let page = div().flex().flex_col().gap(px(14.));
        let tree = match &self.files {
            None => return page,
            Some(Err(error)) => return page.child(problem(error.clone(), theme)),
            Some(Ok((_, tree))) => tree,
        };
        let root = Path::new("");
        let mut rows = self.level(root, &tree.items, 0, theme, window, cx);
        if let Some(form) = self.form.as_ref().filter(|form| !self.has_place(form)) {
            rows.push(self.form(form, theme, window, cx));
        }
        let is_empty = rows.is_empty();
        let narrow = self.narrow;
        let adder = |name: &'static str| {
            let button = button(name, theme).when(narrow, |button| button.px(px(10.)));
            keyboard(button, theme)
        };
        let buttons = div()
            .flex()
            .when(narrow, |buttons| buttons.w_full().flex_wrap())
            .when(!narrow, |buttons| buttons.flex_none())
            .gap(px(8.))
            .child(
                adder("Add entry")
                    .track_focus(&self.handles.add)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.add(Target::NewEntry(PathBuf::new()), cx);
                    })),
            )
            .child(adder("Add submenu").on_click(cx.listener(|this, _, _, cx| {
                this.add(Target::NewSubmenu(PathBuf::new()), cx);
            })))
            .child(
                adder("Add separator").on_click(cx.listener(|this, _, _, cx| {
                    this.add_separator(Path::new(""), cx);
                })),
            );
        let hint = "Click an entry to change it, drag it to move it.";
        let list = div()
            .p(px(6.))
            .flex()
            .flex_none()
            .flex_col()
            .rounded(px(12.))
            .bg(theme.raised)
            .children(rows)
            .when(is_empty, |list| {
                list.child(
                    div()
                        .px(px(10.))
                        .py(px(14.))
                        .text_color(theme.muted)
                        .child("The menu is empty."),
                )
            })
            .child(self.add_line(root, 0, theme, cx));
        let limit = format!("The menu only shows the first {MAX_ENTRIES} entries.");
        let header = div()
            .flex()
            .when(narrow, |header| header.flex_col())
            .when(!narrow, |header| header.items_center())
            .gap(px(if narrow { 10. } else { 24. }))
            .child(
                div()
                    .when(!narrow, |hint| hint.flex_1().min_w_0())
                    .text_color(theme.muted)
                    .child(hint),
            )
            .child(buttons);
        page.child(header)
            .children(tree.too_many.then(|| problem(limit, theme)))
            .child(list)
    }
}

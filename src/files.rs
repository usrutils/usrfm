// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The open folder: its four views, columns, and selecting with mouse and keyboard.

use std::ops::Range;

use gpui::{
    AnyElement, Div, FontWeight, MouseDownEvent, ObjectFit, Point, ScrollEvent, SharedString,
    Stateful, StyledImage, img, point, retain_all, uniform_list,
};

use super::view::{Dragged, moved};
use super::*;
use crate::format;
use crate::icon::Icon;
use crate::parts::{self, Part};
use crate::settings::{COLUMN_WIDTH, Column, View};
use crate::theme::MONO;
use crate::thumbs::{Side, can_preview};
use crate::widgets::{chevron, mono, ring, window_glyph};

/// Room beside the rounded highlight of a row.
const MARGIN: f32 = 8.;
/// The arrow of a folder, and how far each level inside is moved.
const ARROW: f32 = 20.;
const INDENT: f32 = 20.;
const GRID_CELL: f32 = 148.;
const LIST_CELL: f32 = 250.;
const STRIP_CELL: f32 = 104.;
/// Pictures made at the same time.
const WORKERS: usize = 4;
/// Older requests are dropped, since their cells have scrolled away.
const QUEUE: usize = 200;

/// The mouse button is down in the file list.
pub(super) struct Press {
    /// In the list's content, so it moves along when the list scrolls.
    start: Point<Pixels>,
    end: Point<Pixels>,
    /// What stays selected while the box changes.
    base: BTreeSet<usize>,
    /// The mouse has moved far enough to draw a box.
    is_box: bool,
}

/// A column edge is being dragged.
pub(super) struct Resize {
    column: usize,
    from: Pixels,
    widths: Vec<f32>,
}

#[derive(Default)]
pub(super) struct Pictures {
    /// None while the picture is being made, Some(None) when there is none.
    done: HashMap<(PathBuf, Side), Option<Option<PathBuf>>>,
    queue: Vec<(PathBuf, Side)>,
    working: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Cells {
    pub(super) columns: usize,
    width: f32,
    height: f32,
}

impl Pictures {
    /// The file has changed.
    pub(super) fn forget(&mut self, path: &Path) {
        self.done.retain(|(known, _), _| known != path);
    }
}

impl Cells {
    /// The cells that a box in the content touches.
    fn touched(self, a: Point<Pixels>, b: Point<Pixels>, count: usize) -> Vec<usize> {
        let span = |a: Pixels, b: Pixels, size: f32, offset: f32, count: usize| -> Range<usize> {
            let first = ((f32::from(a.min(b)) - offset) / size).floor().max(0.);
            let last = ((f32::from(a.max(b)) - offset) / size).floor();
            if last < 0. {
                return 0..0;
            }
            first as usize..(last as usize + 1).min(count)
        };
        let columns = span(a.x, b.x, self.width, MARGIN, self.columns);
        let rows = span(a.y, b.y, self.height, 0., count.div_ceil(self.columns));
        rows.flat_map(|row| {
            columns
                .clone()
                .map(move |column| row * self.columns + column)
        })
        .filter(|&ix| ix < count)
        .collect()
    }
}

impl Explorer {
    pub(super) fn cells(&self) -> Cells {
        let row = self
            .settings
            .appearance
            .row_height
            .max(self.icons.size + 14.);
        let width = f32::from(self.list_width) - 2. * MARGIN;
        let grid = |target: f32, height: f32| {
            let columns = (width / target).floor().max(1.);
            Cells {
                columns: columns as usize,
                width: width / columns,
                height,
            }
        };
        match self.view {
            View::Details => grid(width.max(1.), row),
            View::List => grid(LIST_CELL, row),
            View::Grid | View::Gallery => grid(GRID_CELL, GRID_CELL + 20.),
        }
    }

    // Selecting

    /// Applies the hidden files setting and the order, and keeps what is still listed selected.
    pub(super) fn filter(&mut self) {
        let selected: Vec<PathBuf> = self.selected_paths();
        let cursor = self.selected_entry().map(|entry| entry.path.clone());
        let hidden = self.settings.show_hidden;
        let mut shown = Vec::new();
        let mut depths = Vec::new();
        self.hidden = 0;
        let first = match self.found {
            Some(found) => self.sorted_entries(self.top..self.top + found, hidden),
            None => {
                let mut rows = self.sorted_entries(0..self.top, hidden);
                if let Some(search) = self.search.as_ref().filter(|s| !s.query.is_empty()) {
                    let name = |ix: usize| self.entries[ix].name.to_string_lossy().to_lowercase();
                    rows.retain(|&ix| search.query.rank(&name(ix)).is_some());
                }
                rows
            }
        };
        let mut open = vec![(first, 0)];
        // The next rows are at the end of the last list.
        while let Some((rows, depth)) = open.last_mut() {
            let depth = *depth;
            let Some(ix) = rows.pop() else {
                open.pop();
                continue;
            };
            shown.push(ix);
            depths.push(depth);
            let inside = self.expanded.get(&self.entries[ix].path);
            if self.view == View::Details
                && let Some(inside) = inside.cloned()
            {
                open.push((self.sorted_entries(inside, hidden), depth + 1));
            }
        }
        self.depths = depths;
        self.shown = shown;
        let place = |path: &PathBuf| {
            self.shown
                .iter()
                .position(|&ix| self.entries[ix].path == *path)
        };
        let new: BTreeSet<usize> = if selected.len() > 1 {
            let paths: std::collections::HashSet<_> = selected.iter().collect();
            (0..self.shown.len())
                .filter(|&ix| paths.contains(&self.entries[self.shown[ix]].path))
                .collect()
        } else {
            selected.iter().filter_map(place).collect()
        };
        self.cursor = cursor.as_ref().and_then(place);
        self.anchor = self.cursor.unwrap_or(0);
        self.selected = new;
        self.press = None;
    }

    /// Entries of one folder in the chosen order, the first one last.
    fn sorted_entries(&mut self, range: Range<usize>, hidden: bool) -> Vec<usize> {
        let count = range.len();
        let mut rows: Vec<usize> = range
            .filter(|&ix| hidden || !self.entries[ix].is_hidden)
            .collect();
        self.hidden += count - rows.len();
        let (sort, descending) = self.order;
        let fact = |entry: &Entry| self.facts.get(&entry.path).copied().unwrap_or_default();
        // The entries are already sorted by name, and this sort keeps that order for equals.
        rows.sort_by(|&ix_a, &ix_b| {
            let (a, b) = (&self.entries[ix_a], &self.entries[ix_b]);
            let text = |entry: &Entry| self.fact(entry, sort);
            let order = match sort {
                Column::Name => ix_a.cmp(&ix_b),
                Column::Size => self.size_of(a).cmp(&self.size_of(b)),
                Column::Modified => a.modified.cmp(&b.modified),
                Column::Created => a.created.cmp(&b.created),
                Column::Opened => a.opened.cmp(&b.opened),
                Column::Items => fact(a).items.cmp(&fact(b).items),
                Column::Dimensions => {
                    let area = |entry| fact(entry).pixels.map(|(w, h)| u64::from(w) * u64::from(h));
                    area(a).cmp(&area(b))
                }
                Column::Kind
                | Column::Extension
                | Column::Owner
                | Column::Permissions
                | Column::Target => text(a).cmp(&text(b)),
                Column::Plugin(column) => self.compare_by_plugin(column, a, b),
            };
            let order = if descending { order.reverse() } else { order };
            b.is_dir.cmp(&a.is_dir).then(order)
        });
        rows.reverse();
        rows
    }

    pub(super) fn selected_entry(&self) -> Option<&Entry> {
        let cursor = self.cursor.filter(|ix| self.selected.contains(ix));
        let ix = cursor.or_else(|| self.selected.first().copied())?;
        self.entries.get(*self.shown.get(ix)?)
    }

    pub(super) fn selected_paths(&self) -> Vec<PathBuf> {
        let entry = |ix: &usize| self.entries.get(*self.shown.get(*ix)?);
        let entries = self.selected.iter().filter_map(entry);
        entries.map(|entry| entry.path.clone()).collect()
    }

    pub(super) fn scroll_to_cursor(&mut self) {
        let Some(ix) = self.cursor else { return };
        if self.view == View::Gallery {
            let visible = self.strip_length();
            if ix < self.strip {
                self.strip = ix;
            } else if ix >= self.strip + visible {
                self.strip = ix + 1 - visible;
            }
        } else {
            let row = ix / self.cells().columns;
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn select_only(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = BTreeSet::from([ix]);
        self.anchor = ix;
        self.cursor = Some(ix);
        self.scroll_to_cursor();
        cx.notify();
    }

    fn extend_to(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = (self.anchor.min(ix)..=self.anchor.max(ix)).collect();
        self.cursor = Some(ix);
        self.scroll_to_cursor();
        cx.notify();
    }

    pub(super) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = (0..self.shown.len()).collect();
        cx.notify();
    }

    pub(super) fn select_none(
        &mut self,
        _: &SelectNone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.stop_drag(window, cx) {
            return;
        }
        // Escape first leaves the search, then clears the selection.
        if self.search.is_some() {
            return self.close_search(window, cx);
        }
        self.selected.clear();
        cx.notify();
    }

    /// Moves by cells: `down` counts rows, `right` counts cells.
    pub(super) fn move_cursor(
        &mut self,
        right: isize,
        down: isize,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        if self.shown.is_empty() {
            return;
        }
        let columns = match self.view {
            View::Gallery => 1,
            _ => self.cells().columns,
        };
        let last = self.shown.len() - 1;
        let Some(cursor) = self.cursor.filter(|&ix| ix <= last) else {
            return self.select_only(0, cx);
        };
        let new = cursor as isize + right + down.saturating_mul(columns as isize);
        // Up and down stay in their column instead of jumping to the first or last cell.
        let leaves = new < 0 || new > last as isize;
        let is_jump = down.unsigned_abs() > last;
        let new = if leaves && down != 0 && columns > 1 && !is_jump {
            cursor
        } else {
            new.clamp(0, last as isize) as usize
        };
        if extend {
            self.extend_to(new, cx);
        } else {
            self.select_only(new, cx);
        }
    }

    /// From window coordinates to the content of the list.
    fn to_content(&self, at: Point<Pixels>) -> Point<Pixels> {
        let list = &self.scroll.0.borrow().base_handle;
        at - list.bounds().origin - list.offset()
    }

    /// Where a menu for the keyboard opens, in window coordinates.
    pub(super) fn cursor_position(&self) -> Point<Pixels> {
        let list = self.scroll.0.borrow().base_handle.clone();
        let origin = list.bounds().origin;
        let cells = self.cells();
        let inside = |ix: &usize| self.view != View::Gallery && self.selected.contains(ix);
        match self.cursor.filter(inside) {
            Some(ix) => {
                let x = (ix % cells.columns) as f32 * cells.width + 48.;
                let y = (ix / cells.columns + 1) as f32 * cells.height;
                origin + list.offset() + point(px(x), px(y))
            }
            None => origin + point(px(48.), px(24.)),
        }
    }

    pub(super) fn cell_at(&self, at: Point<Pixels>) -> Option<usize> {
        let at = self.to_content(at);
        if f32::from(at.y) < 0. {
            return None;
        }
        let touched = self.cells().touched(at, at, self.shown.len());
        touched.first().copied()
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_grabbed() {
            return window.focus(&self.focus, cx);
        }
        let ix = self.cell_at(event.position);
        self.press_cell(ix, event, window, cx);
        // A double click has opened something else.
        if event.click_count > 1 && ix.is_some() {
            return;
        }
        let start = self.to_content(event.position);
        let keeps = event.modifiers.secondary(cx) || event.modifiers.shift;
        self.press = Some(Press {
            start,
            end: start,
            base: if keeps {
                self.selected.clone()
            } else {
                BTreeSet::new()
            },
            is_box: false,
        });
    }

    pub(super) fn press_cell(
        &mut self,
        ix: Option<usize>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let (toggle, extend) = (event.modifiers.secondary(cx), event.modifiers.shift);
        match ix {
            Some(ix) if toggle => {
                if !self.selected.remove(&ix) {
                    self.selected.insert(ix);
                }
                self.anchor = ix;
                self.cursor = Some(ix);
            }
            Some(ix) if extend => self.extend_to(ix, cx),
            Some(ix) => {
                self.select_only(ix, cx);
                if event.click_count == 2 {
                    self.open_selected(&Open, window, cx);
                }
            }
            None if toggle || extend => {}
            None => self.selected.clear(),
        }
        cx.notify();
    }

    /// The button is up. With single click opening, a click without a box opens the entry.
    pub(super) fn release(&mut self, plain: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.end_grab(plain, window, cx) {
            return;
        }
        let Some(press) = self.press.take() else {
            return;
        };
        if self.settings.open.single_click && plain && !press.is_box && self.selected.len() == 1 {
            self.open_selected(&Open, window, cx);
        }
        cx.notify();
    }

    pub(super) fn drag_box(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let end = self.to_content(at);
        let Some(press) = &mut self.press else { return };
        press.end = end;
        let moved = end - press.start;
        if !press.is_box {
            if moved.x.abs().max(moved.y.abs()) < px(5.) {
                return;
            }
            press.is_box = true;
            self.scroll_with_box(cx);
        }
        self.update_box(cx);
    }

    fn update_box(&mut self, cx: &mut Context<Self>) {
        let cells = self.cells();
        let Some(press) = &self.press else { return };
        let touched = cells.touched(press.start, press.end, self.shown.len());
        self.cursor = touched.last().copied().or(self.cursor);
        self.selected = press.base.iter().copied().chain(touched).collect();
        cx.notify();
    }

    /// Scrolls while the mouse is held above or below the list.
    fn scroll_with_box(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let goes_on = this.update(cx, |this, cx| {
                    let handle = this.scroll.0.borrow().base_handle.clone();
                    let Some(press) = &mut this.press else {
                        return false;
                    };
                    let y = press.end.y + handle.offset().y;
                    let height = handle.bounds().size.height;
                    let beyond = if y < px(0.) {
                        y
                    } else {
                        (y - height).max(px(0.))
                    };
                    if beyond != px(0.) {
                        let old = handle.offset();
                        let speed = (beyond / 4.).clamp(px(-30.), px(30.));
                        let new = (old.y - speed).clamp(-handle.max_offset().y.abs(), px(0.));
                        handle.set_offset(point(old.x, new));
                        press.end.y += old.y - new;
                        this.update_box(cx);
                    }
                    true
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn press_right(
        &mut self,
        ix: Option<usize>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ix {
            Some(ix) if self.selected.contains(&ix) => self.cursor = Some(ix),
            Some(ix) => self.select_only(ix, cx),
            None => self.selected.clear(),
        }
        self.show_entry_menu(at, window, cx);
    }

    // Views

    pub(super) fn folder_page(&mut self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.folder_content(theme, cx))
            .into_any_element()
    }

    fn folder_content(&mut self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        if let Some(error) = &self.error {
            let icon = if self.is_locked {
                Icon::Lock
            } else {
                Icon::Folder
            };
            let message = self.message(icon, error.clone(), theme.text, theme, cx);
            if matches!(self.page, Page::Remote(_)) {
                return message
                    .children(self.server_help(theme, cx))
                    .into_any_element();
            }
            if !self.is_locked || !crate::root::is_possible() {
                return message.into_any_element();
            }
            let open = crate::widgets::button("Open as root", theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(dir) = this.dir() {
                        this.open_as_root(&dir, theme.dark, cx);
                    }
                },
            ));
            return message.child(open).into_any_element();
        }
        if self.shown.is_empty() {
            let text = match (self.loading, self.hidden) {
                (true, _) => match self.connecting() {
                    Some(text) => text,
                    None => return div().flex_1().into_any_element(),
                },
                _ if self.search.as_ref().is_some_and(|search| search.running) => {
                    "Searching".into()
                }
                _ if self
                    .search
                    .as_ref()
                    .is_some_and(|search| !search.query.is_empty()) =>
                {
                    "No name fits your search".into()
                }
                (_, 0) => "Nothing in here".into(),
                (_, n) => format!("Only {}", format::count(n, "hidden item", "hidden items")),
            };
            return self
                .message(Icon::Folder, text, theme.muted, theme, cx)
                .into_any_element();
        }
        let page = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // Decoded pictures are dropped when the folder is closed or read again.
            .image_cache(retain_all(("pictures", self.read)));
        match self.view {
            View::Gallery => page.child(self.gallery(theme, cx)),
            View::Details => page
                .child(self.header(theme, cx))
                .child(self.list(theme, cx)),
            View::List | View::Grid => page.pt(px(8.)).child(self.list(theme, cx)),
        }
        .into_any_element()
    }

    fn list(&mut self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let columns = self.cells().columns;
        let rows = self.shown.len().div_ceil(columns);
        let list = uniform_list(
            "files",
            rows,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                this.ask_for_columns(range.start * columns..range.end * columns, cx);
                let draw = |row: usize, this: &mut Self, cx: &mut Context<Self>| {
                    let cells = row * columns..((row + 1) * columns).min(this.shown.len());
                    div()
                        .w_full()
                        .px(px(MARGIN))
                        .flex()
                        .children(cells.map(|ix| this.cell(ix, theme, cx)).collect::<Vec<_>>())
                };
                range.map(|row| draw(row, this, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .id("list area")
            .debug_selector(|| "list area".into())
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_entry_in_tab(this.cell_at(event.position), cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let ix = this.cell_at(event.position);
                    this.press_right(ix, event.position, window, cx);
                }),
            )
            .child(list)
            .children(self.selection_box(theme))
    }

    fn selection_box(&self, theme: Theme) -> Option<impl IntoElement + use<>> {
        let press = self.press.as_ref().filter(|press| press.is_box)?;
        let offset = self.scroll.0.borrow().base_handle.offset();
        let (a, b) = (press.start + offset, press.end + offset);
        Some(
            div()
                .absolute()
                .left(a.x.min(b.x))
                .top(a.y.min(b.y))
                .w((a.x - b.x).abs())
                .h((a.y - b.y).abs())
                .bg(gpui::Rgba {
                    a: 0.16,
                    ..theme.accent
                })
                .border_1()
                .border_color(theme.accent),
        )
    }

    fn cell(&mut self, ix: usize, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let cells = self.cells();
        match self.view {
            View::Details => self.row(ix, cells, theme, cx).into_any_element(),
            View::List => self
                .highlight(ix, theme, cx)
                .w(px(cells.width))
                .h(px(cells.height))
                .px(px(12.))
                .items_center()
                .child(self.name(ix, theme, None, cx))
                .into_any_element(),
            View::Grid | View::Gallery => self.grid_cell(ix, cells, theme, cx).into_any_element(),
        }
    }

    /// The box around an entry, with its hover and selected colors.
    fn highlight(&self, ix: usize, theme: Theme, cx: &gpui::App) -> Stateful<Div> {
        let selected = self.selected.contains(&ix);
        let path = &self.entries[self.shown[ix]].path;
        let cut = self.work.operations.read(cx).cut_files();
        let dragging = self.press.as_ref().is_some_and(|press| press.is_box);
        let in_rows = self.view != View::Gallery && self.cells().columns == 1;
        let joins = |other: Option<usize>| {
            in_rows && selected && other.is_some_and(|other| self.selected.contains(&other))
        };
        div()
            .id(("entry", ix))
            .debug_selector(|| format!("row {ix}"))
            .flex()
            .flex_none()
            // Selected rows that touch look like one block.
            .rounded_t(px(if joins(ix.checked_sub(1)) { 0. } else { 8. }))
            .rounded_b(px(if joins(ix.checked_add(1)) { 0. } else { 8. }))
            .when(selected, |cell| cell.bg(theme.selected))
            .when(cut.is_some_and(|cut| cut.contains(path)), |cell| {
                cell.opacity(0.45)
            })
            .when(self.is_drop_target(path, cx), |cell| {
                // Above the content, so nothing moves.
                let frame = div().absolute().inset_0().rounded(px(8.));
                cell.relative()
                    .bg(theme.hover)
                    .child(frame.border_1().border_color(theme.accent))
            })
            .when(!selected && !dragging, |cell| {
                cell.hover(|cell| cell.bg(theme.raised))
            })
    }

    fn name(
        &self,
        ix: usize,
        theme: Theme,
        arrow: Option<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let entry = &self.entries[self.shown[ix]];
        let icon = self.icons.for_entry(Path::new(&entry.name), entry.is_dir);
        let field = self.rename_field(&entry.path, theme);
        let is_open = field.is_some();
        let grip = div()
            .h_full()
            .min_w_0()
            .flex()
            .items_center()
            .when(is_open, |grip| grip.flex_1())
            .child(self.icons.draw_entry(&icon, 20., theme.of_icon(icon.icon)))
            // The text in the field starts where the name did.
            .children(field.map(|field| field.ml(px(4.))))
            .when(!is_open, |grip| {
                grip.child(
                    div()
                        .ml(px(12.))
                        .min_w_0()
                        .truncate()
                        .when(entry.is_hidden, |name| name.text_color(theme.muted))
                        .child(entry.name.to_string_lossy().into_owned()),
                )
            });
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .children(arrow)
            .child(self.grip(ix, grip, cx))
    }

    pub(super) fn size_of(&self, entry: &Entry) -> Option<u64> {
        entry.size.or_else(|| {
            let counts = entry.is_dir && self.settings.folder_sizes;
            counts.then(|| self.sizes.get(&entry.path).copied())?
        })
    }

    pub(super) fn fact(&self, entry: &Entry, column: Column) -> String {
        match column {
            Column::Name => String::new(),
            Column::Size => match self.size_of(entry) {
                Some(size) => format::file_size(size),
                None if entry.is_dir && self.settings.folder_sizes => "…".into(),
                None => String::new(),
            },
            Column::Kind => crate::kinds::kind(Path::new(&entry.name), entry.is_dir),
            Column::Extension => {
                let extension = Path::new(&entry.name).extension().filter(|_| !entry.is_dir);
                let extension = extension.map(|extension| extension.to_string_lossy());
                extension.unwrap_or_default().to_lowercase()
            }
            Column::Modified => entry.modified.map(format::date).unwrap_or_default(),
            Column::Created => entry.created.map(format::date).unwrap_or_default(),
            Column::Opened => entry.opened.map(format::date).unwrap_or_default(),
            Column::Items => {
                let items = self.facts.get(&entry.path).and_then(|fact| fact.items);
                items.map(|items| items.to_string()).unwrap_or_default()
            }
            Column::Dimensions => {
                let pixels = self.facts.get(&entry.path).and_then(|fact| fact.pixels);
                pixels
                    .map(|(w, h)| format!("{w} × {h}"))
                    .unwrap_or_default()
            }
            Column::Owner => entry.owner.map_or_else(String::new, |id| {
                self.owners
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| id.to_string())
            }),
            Column::Permissions => entry.mode.map(format::permissions).unwrap_or_default(),
            Column::Target => {
                let target = entry.target.as_ref();
                target
                    .map(|target| target.display().to_string())
                    .unwrap_or_default()
            }
            Column::Plugin(column) => self.plugin_value(column, entry),
        }
    }

    /// The arrow that opens a folder in place, or room as wide as the arrow.
    fn folder_arrow(&self, ix: usize, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = &self.entries[self.shown[ix]];
        let arrow = div()
            .id("arrow")
            .debug_selector(|| format!("arrow {ix}"))
            .flex_none()
            .w(px(ARROW))
            .h_full()
            .ml(px(self.depth(ix) as f32 * INDENT))
            .flex()
            .items_center()
            .justify_center();
        if !entry.is_dir {
            return arrow;
        }
        let path = entry.path.clone();
        arrow
            .rounded(px(6.))
            .cursor_pointer()
            .group("arrow")
            .hover(|arrow| arrow.bg(theme.hover))
            .child(chevron("turn", self.is_expanded(&path), 11., theme.muted))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    // The row must not take this as a click that selects or opens.
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.toggle_folder(path.clone(), cx);
                }),
            )
    }

    fn row(
        &self,
        ix: usize,
        cells: Cells,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entry = &self.entries[self.shown[ix]];
        let selected = self.selected.contains(&ix);
        let columns = &self.settings.columns;
        self.highlight(ix, theme, cx)
            .w_full()
            .h(px(cells.height))
            .px(px(12.))
            .items_center()
            .children(
                columns
                    .visible()
                    .into_iter()
                    .enumerate()
                    .map(|(place, column)| {
                        if column == Column::Name {
                            return self
                                .name(ix, theme, Some(self.folder_arrow(ix, theme, cx)), cx)
                                .h_full()
                                // The arrow sticks out to the left, so the icons stay close to the edge.
                                .ml(px(if place == 0 { -8. } else { 4. }))
                                .into_any_element();
                        }
                        mono(self.fact(entry, column))
                            .w(px(columns.width(column)))
                            .flex_none()
                            .when(place > 0, |cell| cell.pl(px(16.)))
                            .truncate()
                            .when(is_number(column), |cell| cell.text_right().pr(px(16.)))
                            .text_size(px(12.))
                            .text_color(if selected { theme.text } else { theme.muted })
                            .into_any_element()
                    }),
            )
    }

    // Columns

    fn header(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let columns = &self.settings.columns;
        let mut header = div()
            .id("header")
            .h(px(40.))
            .flex_none()
            .px(px(MARGIN + 12.))
            .mb(px(6.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .text_color(theme.muted)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.show_column_menu(None, event.position, window, cx);
                }),
            );
        for (ix, column) in columns.visible().into_iter().enumerate() {
            let is_name = column == Column::Name;
            let title = self
                .column_title(column, theme, cx)
                .when(ix > 0 && !is_name, |title| title.pl(px(16.)))
                // Above the names, not above the arrows.
                .when(is_name, |title| {
                    title.pl(px(if ix == 0 { 16. } else { 28. }))
                })
                .when(is_number(column), |title| title.pr(px(16.)));
            header = header.child(
                div()
                    .relative()
                    .h_full()
                    .map(|cell| {
                        if is_name {
                            cell.flex_1().min_w_0()
                        } else {
                            cell.w(px(columns.width(column))).flex_none()
                        }
                    })
                    .child(title)
                    .when(ix > 0, |cell| cell.child(self.column_edge(ix, theme, cx))),
            );
        }
        header
    }

    /// Click: sort. Drag: change the order.
    fn column_title(&self, column: Column, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let (sort, descending) = self.order;
        let sorted = sort == column;
        let name = SharedString::from(column_name(column));
        div()
            .id(column_name(column))
            .debug_selector(|| format!("column {name}"))
            .h_full()
            .flex()
            .items_center()
            .gap(px(6.))
            .when(is_number(column), |title| title.justify_end())
            .cursor_pointer()
            .hover(|title| title.text_color(theme.text))
            .when(sorted, |title| title.text_color(theme.text))
            .child(div().truncate().child(name.clone()))
            .when(sorted, |title| {
                let arrow = if descending {
                    "M2.5 4.5L6 8L9.5 4.5"
                } else {
                    "M2.5 7.5L6 4L9.5 7.5"
                };
                title.child(window_glyph(arrow, theme.accent).size(px(10.)).flex_none())
            })
            .on_click(cx.listener(move |this, _, _, cx| this.sort_by(column, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_column_menu(Some(column), event.position, window, cx);
                }),
            )
            .on_drag(DraggedColumn(column), move |_, at, _, cx| {
                let name = name.clone();
                cx.new(|_| Dragged { name, at })
            })
            .drag_over::<DraggedColumn>(move |title, _, _, _| {
                title.bg(theme.selected).text_color(theme.text)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedColumn, _, cx| {
                this.move_column(dragged.0, column, cx);
            }))
    }

    /// The line between a column and the one before it.
    fn column_edge(&self, ix: usize, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let shown = self.settings.columns.visible();
        let column = shown[ix];
        // The name takes the room that is left, so a double click means its neighbor.
        let sized = if column == Column::Name {
            shown[ix - 1]
        } else {
            column
        };
        div()
            .id(("edge", ix))
            .debug_selector(|| format!("edge {}", column_name(column)))
            .group("edge")
            .absolute()
            .left(px(-5.))
            .top_0()
            .h_full()
            .w(px(11.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .child(
                div()
                    .w(px(1.))
                    .h(px(16.))
                    .bg(theme.track)
                    .group_hover("edge", |line| line.w(px(3.)).h(px(24.)).bg(theme.accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        return this.reset_width(sized, cx);
                    }
                    let columns = &this.settings.columns;
                    this.resizing = Some(Resize {
                        column: ix,
                        from: event.position.x,
                        widths: columns
                            .visible()
                            .iter()
                            .map(|&c| columns.width(c))
                            .collect(),
                    });
                }),
            )
    }

    pub(super) fn move_column(&mut self, column: Column, to: Column, cx: &mut Context<Self>) {
        let shown = moved(self.settings.columns.shown.clone(), &column, &to);
        self.change_now(|settings| settings.columns.shown = shown.clone(), cx);
    }

    /// Sorts by a column, the other way round if it is already sorted by it.
    pub(super) fn sort_by(&mut self, column: Column, cx: &mut Context<Self>) {
        let (sort, descending) = self.order;
        self.set_order((column, sort == column && !descending), cx);
    }

    /// Sorts the open folder, and the others too if the settings say so.
    pub(super) fn set_order(&mut self, order: (Column, bool), cx: &mut Context<Self>) {
        let columns = &self.settings.columns;
        match (&self.page, self.settings.sort_per_folder) {
            (Page::Folder(dir), true) => {
                let dir = dir.clone();
                let own = (order != (columns.sort, columns.descending)).then_some(order);
                if let Some(overrides) = self.overrides()
                    && let Err(error) = overrides.set_order(&dir, own)
                {
                    self.report(format!("Cannot remember the order: {error}"), cx);
                }
            }
            (Page::Folder(_), false) => self.change_now(
                |settings| {
                    settings.columns.sort = order.0;
                    settings.columns.descending = order.1;
                },
                cx,
            ),
            _ => return,
        }
        self.use_order(order, cx);
    }

    fn use_order(&mut self, order: (Column, bool), cx: &mut Context<Self>) {
        if self.order == order {
            return;
        }
        self.order = order;
        self.filter();
        self.read_facts(cx);
        cx.notify();
    }

    /// The order of the open folder, from the settings and what was chosen for this folder.
    pub(super) fn choose_order(&mut self, cx: &mut Context<Self>) {
        let columns = &self.settings.columns;
        let mut order = (columns.sort, columns.descending);
        if self.settings.sort_per_folder
            && let Page::Folder(dir) = self.page.clone()
            && let Some(own) = self.overrides().and_then(|overrides| overrides.order(&dir))
        {
            order = own;
        }
        self.use_order(order, cx);
    }

    pub(super) fn reset_width(&mut self, column: Column, cx: &mut Context<Self>) {
        self.change_now(
            |settings| {
                settings.columns.widths.remove(&column);
            },
            cx,
        );
    }

    /// The edge follows the mouse: one neighbor gives what the other takes. The name takes the
    /// room that is left, so next to it only the other column changes.
    pub(super) fn drag_edge(&mut self, at: Pixels, cx: &mut Context<Self>) {
        let Some(resize) = &self.resizing else { return };
        let mut widths = resize.widths.clone();
        let shown = self.settings.columns.visible();
        // A plugin was switched off meanwhile.
        if shown.len() != widths.len() {
            return;
        }
        let (left, right) = (resize.column - 1, resize.column);
        let (min, max) = COLUMN_WIDTH;
        let mut moved = f32::from(at - resize.from);
        if shown[left] != Column::Name {
            moved = moved.clamp(min - widths[left], max - widths[left]);
        }
        if shown[right] != Column::Name {
            moved = moved.clamp(widths[right] - max, widths[right] - min);
        }
        widths[left] += moved;
        widths[right] -= moved;
        self.change_layout(
            |settings| {
                let sized = shown.iter().copied().zip(widths.clone());
                let sized = sized.filter(|(column, _)| *column != Column::Name);
                settings.columns.widths.extend(sized);
            },
            cx,
        );
    }

    // Grid and gallery

    fn picture(&mut self, path: &Path, side: Side, cx: &mut Context<Self>) -> Option<PathBuf> {
        if self.thumbs.is_none() || is_address(path) || !can_preview(path) {
            return None;
        }
        let key = (path.to_path_buf(), side);
        if let Some(known) = self.pictures.done.get(&key) {
            return known.clone().flatten();
        }
        self.pictures.done.insert(key.clone(), None);
        self.pictures.queue.push(key);
        if self.pictures.queue.len() > QUEUE {
            let old = self.pictures.queue.remove(0);
            self.pictures.done.remove(&old);
        }
        self.make_pictures(cx);
        None
    }

    fn make_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(thumbs) = self.thumbs.clone() else {
            return;
        };
        while self.pictures.working < WORKERS
            && let Some(key) = self.pictures.queue.pop()
        {
            self.pictures.working += 1;
            let (read, thumbs, wanted) = (self.read, thumbs.clone(), key.clone());
            let made = cx.background_spawn(async move { thumbs.get(&wanted.0, wanted.1) });
            cx.spawn(async move |this, cx| {
                let made = made.await;
                this.update(cx, |this, cx| {
                    this.pictures.working -= 1;
                    if this.read == read {
                        this.pictures.done.insert(key, Some(made));
                        cx.notify();
                    }
                    this.make_pictures(cx);
                })
                .ok();
            })
            .detach();
        }
    }

    pub(super) fn forget_pictures(&mut self) {
        self.pictures.done.clear();
        self.pictures.queue.clear();
    }

    /// The picture, or the icon of the file while there is none.
    fn image(
        &mut self,
        ix: usize,
        side: Side,
        icon_size: f32,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let entry = &self.entries[self.shown[ix]];
        let icon = self.icons.for_entry(Path::new(&entry.name), entry.is_dir);
        let path = entry.path.clone();
        let picture = (!entry.is_dir)
            .then(|| self.picture(&path, side, cx))
            .flatten();
        let holder = div().flex().items_center().justify_center();
        match picture {
            Some(picture) => holder.child(
                img(picture)
                    .max_w_full()
                    .max_h_full()
                    .rounded(px(4.))
                    .object_fit(ObjectFit::Contain),
            ),
            None => holder.child(
                self.icons
                    .draw_entry(&icon, icon_size, theme.of_icon(icon.icon)),
            ),
        }
    }

    fn grid_cell(
        &mut self,
        ix: usize,
        cells: Cells,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let image = self.image(ix, Side::Small, 52., theme, cx);
        let entry = &self.entries[self.shown[ix]];
        let field = self.rename_field(&entry.path, theme);
        let is_open = field.is_some();
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(image.w_full().h(px(104.)).flex_none())
            .children(field.map(|field| field.w_full().flex_none()));
        let content = content.when(!is_open, |content| {
            content.child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .line_clamp(2)
                    .when(entry.is_hidden, |name| name.text_color(theme.muted))
                    .child(entry.name.to_string_lossy().into_owned()),
            )
        });
        self.highlight(ix, theme, cx)
            .w(px(cells.width))
            .h(px(cells.height))
            .p(px(10.))
            .child(self.grip(ix, content, cx))
    }

    fn strip_length(&self) -> usize {
        ((f32::from(self.list_width) - 2. * MARGIN) / STRIP_CELL)
            .floor()
            .max(1.) as usize
    }

    fn gallery(&mut self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.shown.len();
        let visible = self.strip_length();
        self.strip = self.strip.min(count.saturating_sub(visible));
        let current = self.cursor.filter(|&ix| ix < count).unwrap_or(0);
        let picture = self.image(current, Side::Large, 128., theme, cx);
        let entry = &self.entries[self.shown[current]];
        let mut facts = vec![crate::kinds::kind(Path::new(&entry.name), entry.is_dir)];
        facts.extend(self.size_of(entry).map(format::file_size));
        facts.extend(entry.modified.map(format::date));
        let title = div()
            .flex_none()
            .px(px(24.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(match self.rename_field(&entry.path, theme) {
                Some(field) => field.w(px(360.)).max_w_full(),
                None => div()
                    .max_w_full()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child(entry.name.to_string_lossy().into_owned()),
            })
            .child(
                mono(facts.join("   "))
                    .text_size(px(12.))
                    .text_color(theme.muted),
            );
        let mut strip = div()
            .id("strip")
            .h(px(STRIP_CELL))
            .flex_none()
            .px(px(MARGIN))
            .flex()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(px(20.));
                let steps = if delta.y + delta.x < px(0.) { 1 } else { -1 };
                let last = this.shown.len().saturating_sub(visible);
                this.strip = this.strip.saturating_add_signed(steps).min(last);
                cx.notify();
            }));
        for ix in self.strip..(self.strip + visible).min(count) {
            let image = self.image(ix, Side::Small, 32., theme, cx);
            strip = strip.child(
                self.highlight(ix, theme, cx)
                    .size(px(STRIP_CELL - 12.))
                    .mx(px(6.))
                    .p(px(8.))
                    .child(self.grip(ix, image.size_full(), cx))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            if this.is_grabbed() {
                                return window.focus(&this.focus, cx);
                            }
                            this.press_cell(Some(ix), event, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| this.open_entry_in_tab(Some(ix), cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.press_right(Some(ix), event.position, window, cx);
                        }),
                    ),
            );
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                picture
                    .id("preview")
                    .flex_1()
                    .min_h_0()
                    .p(px(24.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.press_cell(Some(current), event, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| {
                            this.open_entry_in_tab(Some(current), cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.press_right(Some(current), event.position, window, cx);
                        }),
                    ),
            )
            .child(title)
            .child(strip)
    }

    fn message(
        &self,
        icon: Icon,
        text: String,
        color: gpui::Rgba,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id("message")
            .flex_1()
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .text_color(color)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.press_right(None, event.position, window, cx);
                }),
            )
            .child(self.icons.draw(icon, 48., theme.muted))
            .child(text)
    }

    // Below the files

    pub(super) fn status_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let dir = &self.open_folder()?;
        let on_server = is_address(dir);
        // The disk with the longest matching path is the one that holds the folder.
        let disk = self
            .disks
            .iter()
            .filter(|disk| dir.starts_with(&disk.path))
            .max_by_key(|disk| disk.path.as_os_str().len());
        let disk = disk.map(|disk| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .child(ring(disk.fill(), 14., theme))
                .child(format!("{} free", format::size(disk.free)))
        });
        Some(
            div()
                .h(px(38.))
                .flex_none()
                .pl(px(20.))
                .pr(px(8.))
                .flex()
                .items_center()
                .gap(px(20.))
                .border_t_1()
                .border_color(theme.border)
                .font_family(MONO)
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(div().flex_1().min_w_0().truncate().child(self.summary()))
                .children(disk)
                .children(self.server_note(theme))
                .child(self.view_switch(theme, cx))
                .when(!on_server && parts::is_on(Part::Previews), |bar| {
                    bar.child(self.pane_button(theme, cx))
                }),
        )
    }

    fn summary(&self) -> String {
        let typed = self.typing.text();
        if !typed.is_empty() {
            return if self.typed_misses {
                format!("No name with “{typed}”")
            } else {
                format!("Going to “{typed}”")
            };
        }
        if self.loading {
            return String::new();
        }
        // Nobody knows what is in there.
        if self.error.is_some() && matches!(self.page, Page::Remote(_)) {
            return String::new();
        }
        if !self.selected.is_empty() {
            let entries = self
                .selected
                .iter()
                .filter_map(|&ix| self.entries.get(*self.shown.get(ix)?));
            let sizes: Option<Vec<u64>> = entries.map(|entry| self.size_of(entry)).collect();
            let size = sizes.map(|sizes| format!(", {}", format::file_size(sizes.iter().sum())));
            return format!(
                "{} selected{}",
                self.selected.len(),
                size.unwrap_or_default()
            );
        }
        let is_folder = |ix: &&usize| self.entries[**ix].is_dir;
        let folders = self.shown.iter().filter(is_folder).count();
        let hidden = self.hidden;
        let mut text = format!(
            "{}, {}",
            format::count(folders, "folder", "folders"),
            format::count(self.shown.len() - folders, "file", "files"),
        );
        if hidden > 0 {
            text += &format!(", {hidden} hidden");
        }
        text += &self.left_out();
        text
    }

    fn view_switch(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let views = [
            (View::Details, "M1 2.5H11M1 6H11M1 9.5H11"),
            (
                View::List,
                "M1 2.5H5M7 2.5H11M1 6H5M7 6H11M1 9.5H5M7 9.5H11",
            ),
            (
                View::Grid,
                "M1.5 1.5H4.5V4.5H1.5ZM7.5 1.5H10.5V4.5H7.5ZM1.5 7.5H4.5V10.5H1.5ZM7.5 7.5H10.5V10.5H7.5Z",
            ),
            (
                View::Gallery,
                "M1.5 1.5H10.5V7H1.5ZM1 10H3.5M4.8 10H7.2M8.5 10H11",
            ),
        ];
        div()
            .flex()
            .flex_none()
            .gap(px(2.))
            .children(views.map(|(view, glyph)| {
                let open = self.view == view;
                let color = if open { theme.accent } else { theme.muted };
                div()
                    .id(view_name(view))
                    .debug_selector(|| format!("view {}", view_name(view)))
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(open, |button| button.bg(theme.raised))
                    .hover(|button| button.bg(theme.hover))
                    .child(window_glyph(glyph, color).size(px(14.)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_view(view, cx)))
            }))
    }

    /// Changes how the open folder is shown, and the others too if the settings say so.
    pub(super) fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        match (&self.page, self.settings.view_per_folder) {
            (Page::Folder(dir) | Page::Remote(dir), true) => {
                let dir = dir.clone();
                let own = (view != self.settings.view).then_some(view);
                if let Some(overrides) = self.overrides()
                    && let Err(error) = overrides.set_view(&dir, own)
                {
                    self.report(format!("Cannot remember the view: {error}"), cx);
                }
            }
            (Page::Folder(_) | Page::Remote(_), false) => {
                self.change_now(|settings| settings.view = view, cx)
            }
            _ => return,
        }
        self.use_view(view, cx);
    }

    fn use_view(&mut self, view: View, cx: &mut Context<Self>) {
        if self.view == view {
            return;
        }
        // Folders are only opened in place in the details view, so the rows can change.
        self.view = view;
        self.filter();
        self.read_facts(cx);
        self.scroll_to_cursor();
        cx.notify();
    }

    /// The view of the open folder, from the settings and what was chosen for this folder.
    pub(super) fn choose_view(&mut self, cx: &mut Context<Self>) {
        let mut view = self.settings.view;
        if self.settings.view_per_folder
            && let Some(dir) = self.open_folder()
            && let Some(own) = self.overrides().and_then(|overrides| overrides.view(&dir))
        {
            view = own;
        }
        self.use_view(view, cx);
    }
}

/// Columns that are aligned to the right.
fn is_number(column: Column) -> bool {
    match column {
        Column::Plugin(column) => crate::plugins::column(column).is_some_and(|info| info.is_right),
        column => matches!(column, Column::Size | Column::Items | Column::Dimensions),
    }
}

struct DraggedColumn(Column);

pub(super) fn view_name(view: View) -> &'static str {
    match view {
        View::Details => "Details",
        View::List => "List",
        View::Grid => "Grid",
        View::Gallery => "Gallery",
    }
}

pub fn column_name(column: Column) -> &'static str {
    match column {
        Column::Name => "Name",
        Column::Size => "Size",
        Column::Kind => "Type",
        Column::Modified => "Modified",
        Column::Created => "Created",
        Column::Extension => "Extension",
        Column::Opened => "Last opened",
        Column::Items => "Items",
        Column::Dimensions => "Dimensions",
        Column::Owner => "Owner",
        Column::Permissions => "Permissions",
        Column::Target => "Link target",
        Column::Plugin(column) => {
            crate::plugins::column(column).map_or(column.key(), |info| info.title)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_touches_cells() {
        let cells = Cells {
            columns: 3,
            width: 100.,
            height: 50.,
        };
        let touched = |a: (f32, f32), b: (f32, f32)| {
            cells.touched(point(px(a.0), px(a.1)), point(px(b.0), px(b.1)), 8)
        };
        assert_eq!(touched((20., 10.), (20., 10.)), [0]);
        // Any corner can be the start.
        assert_eq!(touched((150., 60.), (20., 10.)), [0, 1, 3, 4]);
        // The last row has two cells.
        assert_eq!(touched((20., 110.), (900., 400.)), [6, 7]);
        assert_eq!(touched((20., 160.), (90., 400.)), [0_usize; 0]);
        assert_eq!(touched((20., -40.), (90., -10.)), [0_usize; 0]);
    }
}

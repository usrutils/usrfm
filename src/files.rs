// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The open folder: its four views, columns, and selecting with mouse and keyboard.

use std::ops::Range;

use gpui::{
    AnyElement, Div, FontWeight, MouseDownEvent, ObjectFit, Point, ScrollEvent, Stateful,
    StyledImage, img, point, retain_all, uniform_list,
};

use super::*;
use crate::format;
use crate::icon::Icon;
use crate::settings::{COLUMN_WIDTH, Column, View};
use crate::theme::MONO;
use crate::thumbs::{Side, can_preview};
use crate::widgets::{meter, mono, window_glyph};

/// Room beside the rounded highlight of a row.
const MARGIN: f32 = 8.;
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
        match self.settings.view {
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
        let mut shown: Vec<usize> = (0..self.entries.len())
            .filter(|&ix| hidden || !self.entries[ix].is_hidden)
            .collect();
        let columns = &self.settings.columns;
        // The entries are already sorted by name, and this sort keeps that order for equals.
        shown.sort_by(|&ix_a, &ix_b| {
            let (a, b) = (&self.entries[ix_a], &self.entries[ix_b]);
            let order = match columns.sort {
                Column::Name => ix_a.cmp(&ix_b),
                Column::Size => self.size_of(a).cmp(&self.size_of(b)),
                Column::Kind => format::kind(Path::new(&a.name), a.is_dir)
                    .cmp(&format::kind(Path::new(&b.name), b.is_dir)),
                Column::Modified => a.modified.cmp(&b.modified),
                Column::Created => a.created.cmp(&b.created),
            };
            let order = if columns.descending {
                order.reverse()
            } else {
                order
            };
            b.is_dir.cmp(&a.is_dir).then(order)
        });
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

    fn scroll_to_cursor(&mut self) {
        let Some(ix) = self.cursor else { return };
        if self.settings.view == View::Gallery {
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

    pub(super) fn select_none(&mut self, _: &SelectNone, _: &mut Window, cx: &mut Context<Self>) {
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
        let columns = match self.settings.view {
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
        let inside = |ix: &usize| self.settings.view != View::Gallery && self.selected.contains(ix);
        match self.cursor.filter(inside) {
            Some(ix) => {
                let x = (ix % cells.columns) as f32 * cells.width + 48.;
                let y = (ix / cells.columns + 1) as f32 * cells.height;
                origin + list.offset() + point(px(x), px(y))
            }
            None => origin + point(px(48.), px(24.)),
        }
    }

    fn cell_at(&self, at: Point<Pixels>) -> Option<usize> {
        let at = self.to_content(at);
        if f32::from(at.y) < 0. {
            return None;
        }
        let touched = self.cells().touched(at, at, self.shown.len());
        touched.first().copied()
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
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

    fn press_cell(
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
        if let Some(error) = &self.error {
            return self.message(Icon::Hidden, error.clone(), theme.danger, theme, cx);
        }
        if self.shown.is_empty() {
            let text = match (self.loading, self.entries.len()) {
                (true, _) => return div().flex_1().into_any_element(),
                (_, 0) => "Nothing in here".into(),
                (_, n) => format!("Only {}", format::count(n, "hidden item", "hidden items")),
            };
            return self.message(Icon::Folder, text, theme.muted, theme, cx);
        }
        let page = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // Decoded pictures are dropped when the folder is closed or read again.
            .image_cache(retain_all(("pictures", self.read)));
        match self.settings.view {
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
        match self.settings.view {
            View::Details => self.row(ix, cells, theme).into_any_element(),
            View::List => self
                .highlight(ix, theme)
                .w(px(cells.width))
                .h(px(cells.height))
                .px(px(12.))
                .items_center()
                .child(self.name(ix, theme))
                .into_any_element(),
            View::Grid | View::Gallery => self.grid_cell(ix, cells, theme, cx).into_any_element(),
        }
    }

    /// The box around an entry, with its hover and selected colors.
    fn highlight(&self, ix: usize, theme: Theme) -> Stateful<Div> {
        let selected = self.selected.contains(&ix);
        let dragging = self.press.as_ref().is_some_and(|press| press.is_box);
        div()
            .id(("entry", ix))
            .debug_selector(|| format!("row {ix}"))
            .flex()
            .flex_none()
            .rounded(px(8.))
            .when(selected, |cell| cell.bg(theme.selected))
            .when(!selected && !dragging, |cell| {
                cell.hover(|cell| cell.bg(theme.raised))
            })
    }

    fn icon_of(&self, entry: &Entry) -> Icon {
        if entry.is_dir {
            Icon::Folder
        } else {
            Icon::for_file(Path::new(&entry.name))
        }
    }

    fn name(&self, ix: usize, theme: Theme) -> Div {
        let entry = &self.entries[self.shown[ix]];
        let icon = self.icon_of(entry);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(self.icons.draw(icon, 20., theme.of_icon(icon)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(entry.is_hidden, |name| name.text_color(theme.muted))
                    .child(entry.name.to_string_lossy().into_owned()),
            )
    }

    pub(super) fn size_of(&self, entry: &Entry) -> Option<u64> {
        entry.size.or_else(|| {
            let counts = entry.is_dir && self.settings.folder_sizes;
            counts.then(|| self.sizes.get(&entry.path).copied())?
        })
    }

    fn fact(&self, entry: &Entry, column: Column) -> String {
        match column {
            Column::Name => String::new(),
            Column::Size => match self.size_of(entry) {
                Some(size) => format::size(size),
                None if entry.is_dir && self.settings.folder_sizes => "…".into(),
                None => String::new(),
            },
            Column::Kind => format::kind(Path::new(&entry.name), entry.is_dir),
            Column::Modified => entry.modified.map(format::date).unwrap_or_default(),
            Column::Created => entry.created.map(format::date).unwrap_or_default(),
        }
    }

    fn row(&self, ix: usize, cells: Cells, theme: Theme) -> impl IntoElement + use<> {
        let entry = &self.entries[self.shown[ix]];
        let selected = self.selected.contains(&ix);
        let columns = &self.settings.columns;
        self.highlight(ix, theme)
            .w_full()
            .h(px(cells.height))
            .px(px(12.))
            .items_center()
            .child(self.name(ix, theme))
            .children(columns.shown.iter().map(|&column| {
                mono(self.fact(entry, column))
                    .w(px(columns.width(column)))
                    .flex_none()
                    .pl(px(16.))
                    .truncate()
                    .when(column == Column::Size, |cell| cell.text_right())
                    .text_size(px(12.))
                    .text_color(if selected { theme.text } else { theme.muted })
            }))
    }

    // Columns

    fn header(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let columns = &self.settings.columns;
        let title = |column: Column, cx: &mut Context<Self>| {
            let sorted = columns.sort == column;
            div()
                .id(column_name(column))
                .debug_selector(|| format!("column {}", column_name(column)))
                .h_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .when(column == Column::Size, |title| title.justify_end())
                .cursor_pointer()
                .hover(|title| title.text_color(theme.text))
                .when(sorted, |title| title.text_color(theme.text))
                .child(div().truncate().child(column_name(column)))
                .when(sorted, |title| {
                    let arrow = if columns.descending {
                        "M2.5 4.5L6 8L9.5 4.5"
                    } else {
                        "M2.5 7.5L6 4L9.5 7.5"
                    };
                    title.child(window_glyph(arrow, theme.accent).size(px(10.)).flex_none())
                })
                .on_click(cx.listener(move |this, _, _, cx| this.sort_by(column, cx)))
        };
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
                    this.show_column_menu(event.position, window, cx);
                }),
            )
            .child(title(Column::Name, cx).flex_1().min_w_0());
        for (ix, &column) in columns.shown.iter().enumerate() {
            let edge = div()
                .id(("edge", ix))
                .debug_selector(|| format!("edge {}", column_name(column)))
                .group("edge")
                .absolute()
                .left(px(-1.))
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
                            return this.reset_width(column, cx);
                        }
                        let columns = &this.settings.columns;
                        this.resizing = Some(Resize {
                            column: ix,
                            from: event.position.x,
                            widths: columns.shown.iter().map(|&c| columns.width(c)).collect(),
                        });
                    }),
                );
            header = header.child(
                div()
                    .relative()
                    .w(px(columns.width(column)))
                    .h_full()
                    .flex_none()
                    .child(title(column, cx).pl(px(16.)))
                    .child(edge),
            );
        }
        header
    }

    pub(super) fn sort_by(&mut self, column: Column, cx: &mut Context<Self>) {
        let old = &self.settings.columns;
        let descending = old.sort == column && !old.descending;
        self.change_now(
            |settings| {
                settings.columns.sort = column;
                settings.columns.descending = descending;
            },
            cx,
        );
    }

    pub(super) fn reset_width(&mut self, column: Column, cx: &mut Context<Self>) {
        self.change_now(
            |settings| {
                settings.columns.widths.remove(&column);
            },
            cx,
        );
    }

    /// The edge follows the mouse: the column on its right gives what its left neighbor takes.
    pub(super) fn drag_edge(&mut self, at: Pixels, cx: &mut Context<Self>) {
        let Some(resize) = &self.resizing else { return };
        let mut widths = resize.widths.clone();
        let ix = resize.column;
        let (min, max) = COLUMN_WIDTH;
        let mut moved = f32::from(at - resize.from);
        moved = moved.clamp(widths[ix] - max, widths[ix] - min);
        if ix > 0 {
            moved = moved.clamp(min - widths[ix - 1], max - widths[ix - 1]);
            widths[ix - 1] += moved;
        }
        widths[ix] -= moved;
        self.change_layout(
            |settings| {
                let columns = &mut settings.columns;
                columns.widths = columns.shown.iter().copied().zip(widths.clone()).collect();
            },
            cx,
        );
    }

    // Grid and gallery

    fn picture(&mut self, path: &Path, side: Side, cx: &mut Context<Self>) -> Option<PathBuf> {
        if self.thumbs.is_none() || !can_preview(path) {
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
        let (icon, path) = (self.icon_of(entry), entry.path.clone());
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
            None => holder.child(self.icons.draw(icon, icon_size, theme.of_icon(icon))),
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
        self.highlight(ix, theme)
            .w(px(cells.width))
            .h(px(cells.height))
            .p(px(10.))
            .flex_col()
            .gap(px(8.))
            .child(image.w_full().h(px(104.)).flex_none())
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .line_clamp(2)
                    .when(entry.is_hidden, |name| name.text_color(theme.muted))
                    .child(entry.name.to_string_lossy().into_owned()),
            )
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
        let mut facts = vec![format::kind(Path::new(&entry.name), entry.is_dir)];
        facts.extend(self.size_of(entry).map(format::size));
        facts.extend(entry.modified.map(format::date));
        let title = div()
            .flex_none()
            .px(px(24.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child(entry.name.to_string_lossy().into_owned()),
            )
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
                self.highlight(ix, theme)
                    .size(px(STRIP_CELL - 12.))
                    .mx(px(6.))
                    .p(px(8.))
                    .child(image.size_full())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.press_cell(Some(ix), event, window, cx);
                        }),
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
    ) -> AnyElement {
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
            .child(self.icons.draw(icon, 48., theme.track))
            .child(text)
            .into_any_element()
    }

    // Below the files

    pub(super) fn status_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Page::Folder(dir) = &self.page else {
            return None;
        };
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
                .gap(px(12.))
                .child(div().w(px(96.)).child(meter(disk.fill(), 12, 6., theme)))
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
                .child(self.view_switch(theme, cx)),
        )
    }

    fn summary(&self) -> String {
        if self.loading {
            return String::new();
        }
        if !self.selected.is_empty() {
            let entries = self
                .selected
                .iter()
                .filter_map(|&ix| self.entries.get(*self.shown.get(ix)?));
            let sizes: Option<Vec<u64>> = entries.map(|entry| self.size_of(entry)).collect();
            let size = sizes.map(|sizes| format!(", {}", format::size(sizes.iter().sum())));
            return format!(
                "{} selected{}",
                self.selected.len(),
                size.unwrap_or_default()
            );
        }
        let is_folder = |ix: &&usize| self.entries[**ix].is_dir;
        let folders = self.shown.iter().filter(is_folder).count();
        let hidden = self.entries.len() - self.shown.len();
        let mut text = format!(
            "{}, {}",
            format::count(folders, "folder", "folders"),
            format::count(self.shown.len() - folders, "file", "files"),
        );
        if hidden > 0 {
            text += &format!(", {hidden} hidden");
        }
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
                let open = self.settings.view == view;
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

    pub(super) fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.change_now(|settings| settings.view = view, cx);
        self.scroll_to_cursor();
    }
}

pub(super) fn view_name(view: View) -> &'static str {
    match view {
        View::Details => "Details",
        View::List => "List",
        View::Grid => "Grid",
        View::Gallery => "Gallery",
    }
}

pub(super) fn column_name(column: Column) -> &'static str {
    match column {
        Column::Name => "Name",
        Column::Size => "Size",
        Column::Kind => "Type",
        Column::Modified => "Modified",
        Column::Created => "Created",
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

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The preview pane beside the files, and the large preview that Space opens.

use std::ops::Range;

use gpui::{
    Animation, AnimationExt, AnyElement, Div, FontStyle, FontWeight, HighlightStyle, KeyDownEvent,
    ListAlignment, ListHorizontalSizingBehavior, ListState, MouseDownEvent, ObjectFit, Stateful,
    StyledImage, StyledText, Task, black, img, list, pulsating_between, relative, retain_all,
    uniform_list,
};

use super::*;
use crate::format;
use crate::highlight::Spans;
use crate::icon::Icon;
use crate::markdown::{Block, Rich};
use crate::motion::spring;
use crate::parts::{self, Part};
use crate::preview::{Body, Event, Loaded, Request};
use crate::settings::{PREVIEW_WIDTH, Preview};
use crate::theme::MONO;
use crate::widgets::{button, mono, tip, window_glyph};

/// The files keep at least a width between these. The pane is hidden when it does not fit
/// beside them.
const MIN_FILES: (f32, f32) = (340., 560.);
/// In the details view, for the name and the space around the columns.
const NAME: f32 = 240.;
/// Files read at the same time. A large picture must not hold up the next preview.
const WORKERS: usize = 2;
/// Height of a line of code.
const LINE: f32 = 19.;
const ROW: f32 = 30.;

/// Both can be open at the same time, so each has its own scroll position.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Pane,
    Look,
}

pub(super) struct Previews {
    focus: FocusHandle,
    /// None: the large preview is closed. Some(false): it is fading out.
    pub(super) look: Option<bool>,
    /// Counts up when the large preview opens, so an old timer cannot close a new one.
    looks: usize,
    /// Width of the pane, when it is shown.
    pane: Option<f32>,
    /// Where the mouse was when it took the edge of the pane, and the width at that moment.
    drag: Option<(Pixels, f32)>,
    request: Option<Request>,
    /// Counts up with every request.
    version: usize,
    /// The version that was started last.
    started: usize,
    working: usize,
    listener: Option<Task<()>>,
    loaded: Option<Loaded>,
    colors: Vec<Spans>,
    code: [UniformListScrollHandle; 2],
    blocks: [ListState; 2],
}

impl Previews {
    pub(super) fn new(cx: &mut Context<Explorer>) -> Self {
        Self {
            focus: cx.focus_handle(),
            look: None,
            looks: 0,
            pane: None,
            drag: None,
            request: None,
            version: 0,
            started: 0,
            working: 0,
            listener: None,
            loaded: None,
            colors: Vec::new(),
            code: Default::default(),
            blocks: [(); 2].map(|()| ListState::new(0, ListAlignment::Top, px(200.))),
        }
    }

    #[cfg(test)]
    pub(super) fn loaded(&self) -> Option<&Loaded> {
        self.loaded.as_ref()
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Loaded(loaded) => {
                if let Body::Markdown(blocks) = &loaded.body {
                    self.blocks.iter().for_each(|list| list.reset(blocks.len()));
                }
                self.loaded = Some(loaded);
            }
            Event::Colors(spans) => self.colors.extend(spans),
        }
    }
}

impl Explorer {
    // Data

    /// Before each frame: decides if the pane fits, and starts to read what is missing.
    pub(super) fn prepare_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_folder = matches!(self.page, Page::Folder(_));
        let is_on = parts::is_on(Part::Previews);
        let wants_pane = is_folder && is_on && self.settings.preview.pane;
        self.previews.pane = self.pane_room().filter(|_| wants_pane).map(|room| {
            let width = self.settings.preview.width;
            width.min(room)
        });
        self.list_width -= px(self.previews.pane.unwrap_or(0.));

        let entry = self.selected_entry().filter(|_| is_folder);
        if entry.is_none() && self.previews.look == Some(true) {
            cx.defer_in(window, Self::close_look);
        }
        let in_pane = self.previews.pane.is_some() && self.selected.len() == 1;
        let entry = entry.filter(|_| in_pane || self.previews.look.is_some());
        let request = entry.map(|entry| Request {
            path: entry.path.clone(),
            is_dir: entry.is_dir,
            show_hidden: self.settings.show_hidden,
            size: entry.size,
            modified: entry.modified,
            has_thumbs: self.thumbs.is_some(),
        });
        let previews = &mut self.previews;
        if previews.request == request {
            return;
        }
        previews.request = request;
        previews.version += 1;
        // Without a listener the reading stops.
        previews.listener = None;
        previews.loaded = None;
        previews.colors = Vec::new();
        previews.code = Default::default();
        self.load_preview(cx);
    }

    /// The most the pane can have, or None when the window is too narrow for it. `list_width`
    /// must be the width of files and pane together.
    fn pane_room(&self) -> Option<f32> {
        let room = f32::from(self.list_width) - self.min_files();
        (room >= PREVIEW_WIDTH.0).then_some(room)
    }

    /// Enough to read the names beside the other columns.
    fn min_files(&self) -> f32 {
        let (min, max) = MIN_FILES;
        if self.view != View::Details {
            return min;
        }
        let columns = &self.settings.columns;
        let others = columns.visible();
        let others = others.iter().filter(|c| **c != settings::Column::Name);
        let widths: f32 = others.map(|column| columns.width(*column)).sum();
        (widths + NAME).clamp(min, max)
    }

    fn load_preview(&mut self, cx: &mut Context<Self>) {
        let previews = &mut self.previews;
        let version = previews.version;
        if previews.working >= WORKERS || previews.started == version {
            return;
        }
        let Some(request) = previews.request.clone() else {
            return;
        };
        previews.started = version;
        previews.working += 1;
        let (sender, events) = smol::channel::unbounded();
        let reading = self.read_preview(request, sender, cx);
        self.previews.listener = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let shown = this.update(cx, |this, cx| {
                    this.previews.on_event(event);
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        }));
        cx.spawn(async move |this, cx| {
            reading.await;
            this.update(cx, |this, cx| {
                this.previews.working -= 1;
                // Something else may have been selected in the meantime.
                this.load_preview(cx);
            })
            .ok();
        })
        .detach();
    }

    // Pane

    pub(super) fn has_preview_pane(&self) -> bool {
        self.previews.pane.is_some()
    }

    pub(super) fn toggle_preview_pane(
        &mut self,
        _: &TogglePreviewPane,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.page, Page::Remote(_)) || !parts::is_on(Part::Previews) {
            return;
        }
        if !self.has_preview_pane() && self.pane_room().is_none() {
            let key = first_key(&self.settings.keymap, "preview");
            let hint = key.map(|key| format!(" {key} shows a large preview."));
            let text = "The window is too narrow for the preview pane.";
            return self.report(text.to_string() + &hint.unwrap_or_default(), cx);
        }
        let show = !self.has_preview_pane();
        self.change_now(|settings| settings.preview.pane = show, cx);
    }

    /// Next to the buttons that change the view.
    pub(super) fn pane_button(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let open = self.has_preview_pane();
        let color = if open { theme.accent } else { theme.muted };
        let key = first_key(&self.settings.keymap, "preview-pane");
        let key = key.map(|key| format!("  {key}")).unwrap_or_default();
        div()
            .id("preview pane button")
            .debug_selector(|| "preview pane button".into())
            // Closer to the views than to the other parts of the bar, but not one of them.
            .ml(px(-12.))
            .size(px(28.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .when(open, |button| button.bg(theme.raised))
            .hover(|button| button.bg(theme.hover))
            .child(window_glyph("M1.5 2H10.5V10H1.5ZM7.2 2V10", color).size(px(14.)))
            .tooltip(tip(format!("Preview pane{key}")))
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_preview_pane(&TogglePreviewPane, window, cx);
            }))
    }

    /// The files, and the pane beside them when it is shown.
    pub(super) fn with_preview_pane(
        &mut self,
        files: AnyElement,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(width) = self.previews.pane else {
            return files;
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(files),
            )
            .child(self.pane(width, theme, cx))
            .into_any_element()
    }

    fn pane(&self, width: f32, theme: Theme, cx: &mut Context<Self>) -> Div {
        let (body, name, facts) = match self.selected_entry() {
            Some(entry) if self.selected.len() == 1 => {
                let mut facts = self.entry_facts(entry);
                let loaded = self.previews.loaded.iter();
                facts.extend(loaded.flat_map(|loaded| loaded.facts.clone()));
                let body = self.preview_body(Place::Pane, entry, theme, cx);
                (body, shown_name(entry), facts)
            }
            _ => self.pane_summary(theme),
        };
        let facts = facts.into_iter().map(|(name, value)| {
            div()
                .flex()
                .gap(px(12.))
                .child(
                    div()
                        .w(px(84.))
                        .flex_none()
                        .text_color(theme.muted)
                        .child(name),
                )
                .child(mono(value).flex_1().min_w_0())
        });
        div()
            .debug_selector(|| "preview pane".into())
            .relative()
            .w(px(width))
            .flex_none()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(theme.border)
            .child(body)
            .child(
                div()
                    .id("preview facts")
                    .flex_none()
                    .max_h(relative(0.6))
                    .overflow_y_scroll()
                    .px(px(20.))
                    .py(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .child(
                        div()
                            .pb(px(5.))
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(3)
                            .child(name),
                    )
                    .children(facts),
            )
            .child(self.pane_edge(theme, cx))
    }

    /// For several entries, or for the open folder when nothing is selected.
    fn pane_summary(&self, theme: Theme) -> (AnyElement, String, Vec<(&'static str, String)>) {
        let nothing = self.selected.is_empty();
        let rows: Vec<usize> = if nothing {
            self.shown.clone()
        } else {
            let row = |ix: &usize| self.shown.get(*ix).copied();
            self.selected.iter().filter_map(row).collect()
        };
        let entries = || rows.iter().filter_map(|&ix| self.entries.get(ix));
        let folders = entries().filter(|entry| entry.is_dir).count();
        let sizes = entries().filter_map(|entry| self.size_of(entry));
        let (known, total) = sizes.fold((0, 0), |(n, sum), size| (n + 1, sum + size));
        let mut facts = Vec::new();
        for (name, count) in [
            ("Folders", folders),
            ("Files", rows.len() - folders),
            ("Hidden", if nothing { self.hidden } else { 0 }),
        ] {
            if count > 0 {
                facts.push((name, count.to_string()));
            }
        }
        if known > 0 {
            // Folders only have a size when the settings ask for it.
            let name = if known == rows.len() {
                "Total size"
            } else {
                "File size"
            };
            facts.push((name, format::file_size(total)));
        }
        let name = match &self.page {
            Page::Folder(dir) if nothing => {
                let name = dir.file_name().unwrap_or(dir.as_os_str());
                name.to_string_lossy().into_owned()
            }
            _ => format!("{} selected", self.selected.len()),
        };
        let icon = if nothing { Icon::Folder } else { Icon::Copy };
        let color = if nothing { theme.accent } else { theme.muted };
        let body = centered()
            .child(self.icons.draw(icon, 72., color))
            .into_any_element();
        (body, name, facts)
    }

    fn entry_facts(&self, entry: &Entry) -> Vec<(&'static str, String)> {
        let mut facts = vec![(
            "Type",
            crate::kinds::kind(Path::new(&entry.name), entry.is_dir),
        )];
        let size = self.size_of(entry).map(format::file_size);
        facts.extend(size.map(|size| ("Size", size)));
        facts.extend(entry.modified.map(|time| ("Modified", format::date(time))));
        facts.extend(entry.created.map(|time| ("Created", format::date(time))));
        let target = entry.target.as_ref();
        facts.extend(target.map(|target| ("Link target", target.display().to_string())));
        facts
    }

    /// Drag: change the width. Double click: the usual width.
    fn pane_edge(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let dragging = self.previews.drag.is_some();
        div()
            .id("preview edge")
            .debug_selector(|| "preview edge".into())
            .group("preview edge")
            .absolute()
            .left(px(-6.))
            .top_0()
            .h_full()
            .w(px(11.))
            .flex()
            .justify_center()
            .cursor_col_resize()
            .child(
                div()
                    .h_full()
                    .w(px(3.))
                    .when(dragging, |line| line.bg(theme.accent))
                    .group_hover("preview edge", |line| line.bg(theme.accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        let width = Preview::default().width;
                        return this.change_now(|settings| settings.preview.width = width, cx);
                    }
                    let width = this.previews.pane;
                    this.previews.drag = width.map(|width| (event.position.x, width));
                }),
            )
    }

    pub(super) fn drag_preview_edge(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((from, width)) = self.previews.drag else {
            return;
        };
        if !event.dragging() {
            // The button was released outside the window.
            return self.end_preview_drag(cx);
        }
        let both = f32::from(self.list_width) + self.previews.pane.unwrap_or(0.);
        let (min, max) = PREVIEW_WIDTH;
        let max = max.min(both - self.min_files()).max(min);
        let width = (width + f32::from(from - event.position.x)).clamp(min, max);
        self.change_layout(|settings| settings.preview.width = width.round(), cx);
    }

    pub(super) fn end_preview_drag(&mut self, cx: &mut Context<Self>) {
        if self.previews.drag.take().is_some() {
            self.write_settings(self.saved.clone(), cx);
        }
    }

    // Large preview

    /// Space also types spaces and presses buttons, so it only previews while the files have
    /// the focus.
    pub(super) fn preview_by_key(
        &mut self,
        _: &QuickLook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A space can belong to a name that is being typed.
        if self.focus.is_focused(window) && !self.typing.is_going_on(Instant::now()) {
            self.open_look(window, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn open_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown.is_empty()
            || matches!(self.page, Page::Remote(_))
            || !parts::is_on(Part::Previews)
        {
            return;
        }
        if self.selected_entry().is_none() {
            let cursor = self.cursor.filter(|&ix| ix < self.shown.len());
            self.select_only(cursor.unwrap_or(0), cx);
        }
        self.previews.look = Some(true);
        self.previews.looks += 1;
        window.focus(&self.previews.focus, cx);
        cx.notify();
    }

    /// At once and in every window, when previews are switched off.
    pub(super) fn drop_look(&mut self) -> bool {
        self.previews.look.take().is_some()
    }

    fn close_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previews.look != Some(true) {
            return;
        }
        window.focus(&self.focus, cx);
        cx.notify();
        if cx.reduce_motion() {
            self.previews.look = None;
            return;
        }
        self.previews.look = Some(false);
        let looks = self.previews.looks;
        cx.spawn(async move |this, cx| {
            let fade = Duration::from_millis(240);
            cx.background_executor().timer(fade).await;
            this.update(cx, |this, cx| {
                if this.previews.looks == looks {
                    this.previews.look = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Goes to the next or previous entry, only among the selected ones when there are several.
    fn step_look(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.selected.len() < 2 {
            let step = if forward { 1 } else { -1 };
            let last = self.shown.len().saturating_sub(1);
            let ix = self.cursor.unwrap_or(0).saturating_add_signed(step);
            return self.select_only(ix.min(last), cx);
        }
        let first = self.selected.first().copied();
        let cursor = self.cursor.filter(|ix| self.selected.contains(ix));
        let Some(cursor) = cursor.or(first) else {
            return;
        };
        let next = if forward {
            self.selected.range(cursor + 1..).next()
        } else {
            self.selected.range(..cursor).next_back()
        };
        self.cursor = Some(next.copied().unwrap_or(cursor));
        self.scroll_to_cursor();
        cx.notify();
    }

    /// Opens the file in its program, or goes into the folder.
    fn open_previewed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let (path, is_dir) = (entry.path.clone(), entry.is_dir);
        self.close_look(window, cx);
        if is_dir {
            self.go(Page::Folder(path), cx);
        } else {
            self.open_file(&path, cx);
        }
    }

    /// Keys that always work here, whatever the keymap says.
    fn look_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() {
            return;
        }
        match key {
            "space" | "escape" => self.close_look(window, cx),
            "enter" => self.open_previewed(window, cx),
            "up" | "left" => self.step_look(false, cx),
            "down" | "right" => self.step_look(true, cx),
            "pageup" => self.scroll_look(-1., cx),
            "pagedown" => self.scroll_look(1., cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Scrolls the text by almost a page.
    fn scroll_look(&mut self, pages: f32, cx: &mut Context<Self>) {
        let place = Place::Look as usize;
        if let Some(Loaded {
            body: Body::Markdown(_),
            ..
        }) = &self.previews.loaded
        {
            let list = &self.previews.blocks[place];
            list.scroll_by(list.viewport_bounds().size.height * 0.9 * pages);
        } else {
            let list = self.previews.code[place].0.borrow().base_handle.clone();
            let mut offset = list.offset();
            let end = -list.max_offset().y.abs();
            offset.y -= list.bounds().size.height * 0.9 * pages;
            offset.y = offset.y.clamp(end, px(0.));
            list.set_offset(offset);
        }
        cx.notify();
    }

    pub(super) fn quick_look(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let open = self.previews.look?;
        let entry = self.selected_entry()?;
        let part = if open { 1. } else { 0. };
        let card = div()
            .debug_selector(|| "quick look".into())
            .w_full()
            .max_w(px(1040.))
            .h_full()
            .max_h(px(860.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(12.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.look_header(entry, theme, cx))
            .child(self.preview_body(Place::Look, entry, theme, cx))
            .with_spring("quick look card", spring(part).from(0.), |card, part| {
                card.relative().top(px((1. - part) * 14.))
            });
        let look = div()
            .absolute()
            .inset_0()
            // Nothing below reacts to the mouse.
            .when(open, |look| look.occlude())
            .track_focus(&self.previews.focus)
            .on_key_down(cx.listener(Self::look_key))
            .on_action(cx.listener(|this, _: &QuickLook, window, cx| this.close_look(window, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.open_previewed(window, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.step_look(false, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.step_look(false, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.step_look(true, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.step_look(true, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_look(window, cx)),
            )
            .p(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(rounding(window))
            .bg(black().opacity(0.55))
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(13.))
            .child(card)
            .with_spring("quick look", spring(part).from(0.), |look, part| {
                look.opacity(part.clamp(0., 1.))
            });
        Some(look)
    }

    fn look_header(&self, entry: &Entry, theme: Theme, cx: &mut Context<Self>) -> Div {
        let mut facts = vec![crate::kinds::kind(Path::new(&entry.name), entry.is_dir)];
        facts.extend(self.size_of(entry).map(format::file_size));
        facts.extend(entry.modified.map(format::date));
        let loaded = self.previews.loaded.iter();
        let facts_read = loaded.flat_map(|loaded| &loaded.facts);
        facts.extend(facts_read.map(|(name, value)| match *name {
            "Lines" | "Items" if value == "1" => format!("1 {}", &name.to_lowercase()[..4]),
            "Lines" | "Items" => format!("{value} {}", name.to_lowercase()),
            _ => value.clone(),
        }));
        let place = (self.selected.len() > 1).then(|| {
            let before = self.selected.range(..self.cursor.unwrap_or(0)).count();
            mono(format!("{} of {}", before + 1, self.selected.len()))
                .flex_none()
                .text_size(px(12.))
                .text_color(theme.muted)
        });
        let glyph = |id: &'static str, path: &str| {
            div()
                .id(id)
                .debug_selector(|| id.into())
                .size(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|button| button.bg(theme.hover))
                .child(window_glyph(path, theme.text))
        };
        let icon = self.icons.for_entry(Path::new(&entry.name), entry.is_dir);
        div()
            .flex_none()
            .h(px(60.))
            .pl(px(20.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(theme.border)
            .child(self.icons.draw_entry(&icon, 22., theme.of_icon(icon.icon)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mx(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(shown_name(entry)),
                    )
                    .child(
                        mono(facts.join("   "))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme.muted),
                    ),
            )
            .children(place)
            .child(
                glyph("previous entry", "M7.5 2.5L4 6L7.5 9.5")
                    .tooltip(tip("Previous  ←"))
                    .on_click(cx.listener(|this, _, _, cx| this.step_look(false, cx))),
            )
            .child(
                glyph("next entry", "M4.5 2.5L8 6L4.5 9.5")
                    .tooltip(tip("Next  →"))
                    .on_click(cx.listener(|this, _, _, cx| this.step_look(true, cx))),
            )
            .child(
                button("Open", theme)
                    .mx(px(6.))
                    .on_click(cx.listener(|this, _, window, cx| this.open_previewed(window, cx))),
            )
            .child(
                glyph("close quick look", "M2 2L10 10M10 2L2 10")
                    .tooltip(tip("Close  Esc"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_look(window, cx))),
            )
    }

    // Content

    fn preview_body(
        &self,
        place: Place,
        entry: &Entry,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let version = self.previews.version;
        let body = match self.previews.loaded.as_ref().map(|loaded| &loaded.body) {
            // Only large pictures take long enough to see this.
            None => self.waiting(place, entry, theme),
            Some(Body::None) => self.large_icon(place, entry, None, theme),
            Some(Body::Note(note)) => self.large_icon(place, entry, Some((*note).into()), theme),
            Some(Body::Message(text)) => self.large_icon(place, entry, Some(text.clone()), theme),
            Some(Body::Picture(picture)) => centered()
                .p(px(if place == Place::Pane { 16. } else { 20. }))
                // The decoded picture is dropped with the next preview.
                .image_cache(retain_all(("preview pictures", version)))
                .child(
                    img(picture.clone())
                        .max_w_full()
                        .max_h_full()
                        .rounded(px(4.))
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element(),
            Some(Body::Text { lines, longest }) => {
                self.code_body(place, lines.len(), *longest, theme, cx)
            }
            Some(Body::Markdown(_)) => self.markdown_body(place, theme, cx),
            Some(Body::Folder(names)) => self.folder_body(place, names.len(), theme, cx),
        };
        let id = format!("preview {version} {}", self.previews.loaded.is_some());
        let holder = div().flex_1().min_h_0().w_full().flex().flex_col();
        fade_in(holder.child(body), SharedString::from(id)).into_any_element()
    }

    fn waiting(&self, place: Place, entry: &Entry, theme: Theme) -> AnyElement {
        // Starts invisible, so quick previews do not flash.
        let pulse = Animation::new(Duration::from_millis(1600))
            .repeat()
            .with_easing(pulsating_between(0., 0.7));
        let icon = div().child(self.entry_icon(place, entry, theme));
        centered()
            .child(icon.with_animation("waiting", pulse, |icon, part| icon.opacity(part)))
            .into_any_element()
    }

    fn entry_icon(&self, place: Place, entry: &Entry, theme: Theme) -> AnyElement {
        let icon = self.icons.for_entry(Path::new(&entry.name), entry.is_dir);
        let size = if place == Place::Pane { 72. } else { 128. };
        self.icons.draw_entry(&icon, size, theme.of_icon(icon.icon))
    }

    fn large_icon(
        &self,
        place: Place,
        entry: &Entry,
        note: Option<SharedString>,
        theme: Theme,
    ) -> AnyElement {
        centered()
            .p(px(20.))
            .flex_col()
            .gap(px(18.))
            .child(self.entry_icon(place, entry, theme))
            .children(note.map(|note| div().text_center().text_color(theme.muted).child(note)))
            .into_any_element()
    }

    fn code_body(
        &self,
        place: Place,
        count: usize,
        longest: usize,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scroll = self.previews.code[place as usize].clone();
        let handle = scroll.clone();
        // Room for the largest number. Every sign of the font has the same width.
        let numbers = count.to_string().len().max(2) as f32 * 7.3 + 28.;
        uniform_list(
            ("preview code", place as usize),
            count,
            cx.processor(move |this, range: Range<usize>, _, _| {
                // The numbers stay when the text scrolls sideways.
                let moved = -handle.0.borrow().base_handle.offset().x;
                let row = |ix| this.code_line(ix, numbers, moved, theme);
                range.map(row).collect::<Vec<_>>()
            }),
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(Some(longest))
        .track_scroll(&scroll)
        .flex_1()
        .min_h_0()
        .py(px(10.))
        .font_family(MONO)
        .text_size(px(12.))
        .into_any_element()
    }

    fn code_line(&self, ix: usize, numbers: f32, moved: Pixels, theme: Theme) -> Div {
        let text = match self.previews.loaded.as_ref().map(|loaded| &loaded.body) {
            Some(Body::Text { lines, .. }) => lines.get(ix).cloned().unwrap_or_default(),
            _ => SharedString::default(),
        };
        let spans = self.previews.colors.get(ix).into_iter().flatten();
        let colors = spans.map(|(range, token)| {
            let color = theme.of_code(*token);
            (range.clone(), HighlightStyle::color(color.into()))
        });
        div()
            .relative()
            .h(px(LINE))
            .line_height(px(LINE))
            .pl(px(numbers))
            .pr(px(20.))
            .whitespace_nowrap()
            .child(StyledText::new(text).with_highlights(colors.collect::<Vec<_>>()))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(moved)
                    .h_full()
                    .w(px(numbers - 8.))
                    .pr(px(8.))
                    .bg(theme.panel)
                    .text_right()
                    .text_color(theme.muted.alpha(0.7))
                    .child((ix + 1).to_string()),
            )
    }

    fn folder_body(
        &self,
        place: Place,
        count: usize,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        uniform_list(
            ("preview folder", place as usize),
            count,
            cx.processor(move |this, range: Range<usize>, _, _| {
                let names = match this.previews.loaded.as_ref().map(|loaded| &loaded.body) {
                    Some(Body::Folder(names)) => names.get(range).unwrap_or_default(),
                    _ => &[],
                };
                let row = |(name, is_dir): &(SharedString, bool)| {
                    let icon = this.icons.for_entry(Path::new(name.as_ref()), *is_dir);
                    let color = theme.of_icon(icon.icon);
                    div()
                        .w_full()
                        .h(px(ROW))
                        .px(px(20.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(this.icons.draw_entry(&icon, 18., color))
                        .child(div().min_w_0().truncate().child(name.clone()))
                };
                names.iter().map(row).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.previews.code[place as usize])
        .flex_1()
        .min_h_0()
        .py(px(10.))
        .into_any_element()
    }

    fn markdown_body(&self, place: Place, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let state = self.previews.blocks[place as usize].clone();
        let padding = if place == Place::Pane { 20. } else { 36. };
        let draw = cx.processor(move |this, ix: usize, _, _| {
            let block = match this.previews.loaded.as_ref().map(|loaded| &loaded.body) {
                Some(Body::Markdown(blocks)) => blocks.get(ix),
                _ => None,
            };
            // Lines that are too long are hard to read.
            let block = block.map(|block| draw_block(block, theme).w_full().max_w(px(760.)));
            div()
                .w_full()
                .px(px(padding))
                .when(ix == 0, |row| row.pt(px(12.)))
                .flex()
                .justify_center()
                .children(block)
                .into_any_element()
        });
        list(state, draw).flex_1().min_h_0().into_any_element()
    }
}

fn shown_name(entry: &Entry) -> String {
    entry.name.to_string_lossy().into_owned()
}

fn centered() -> Div {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
}

fn draw_block(block: &Block, theme: Theme) -> Div {
    let row = div().py(px(7.)).line_height(relative(1.55));
    match block {
        Block::Heading(level, text) => row
            .pt(px(16.))
            .text_size(px([24., 19., 16., 14.][(level - 1).min(3)]))
            .line_height(relative(1.3))
            .font_weight(FontWeight::BOLD)
            .child(draw_rich(text, theme)),
        Block::Paragraph(text) => row.child(draw_rich(text, theme)),
        Block::Item {
            depth,
            marker,
            text,
        } => row
            .py(px(3.))
            .pl(px(*depth as f32 * 20.))
            .flex()
            .gap(px(10.))
            .child(
                div()
                    .min_w(px(14.))
                    .flex_none()
                    .text_color(theme.muted)
                    .child(marker.clone()),
            )
            .child(div().flex_1().min_w_0().child(draw_rich(text, theme))),
        Block::Quote(text) => row.child(
            div()
                .pl(px(14.))
                .border_l_2()
                .border_color(theme.track)
                .text_color(theme.muted)
                .child(draw_rich(text, theme)),
        ),
        Block::Code(text) => row.child(crate::widgets::code_block(text.clone(), theme)),
        Block::Line => row.child(div().my(px(8.)).h(px(1.)).bg(theme.border)),
    }
}

fn draw_rich(rich: &Rich, theme: Theme) -> StyledText {
    let style = |(range, style): &(Range<usize>, crate::markdown::Style)| {
        let shown = HighlightStyle {
            color: style
                .link
                .then(|| theme.of_code(crate::highlight::Token::Name).into()),
            font_weight: style.bold.then_some(FontWeight::BOLD),
            font_style: style.italic.then_some(FontStyle::Italic),
            background_color: style.code.then(|| theme.hover.into()),
            ..Default::default()
        };
        (range.clone(), shown)
    };
    let code = rich.styles.iter().filter(|(_, style)| style.code);
    let code = code.map(|(range, _)| (range.clone(), SharedString::from(MONO)));
    StyledText::new(rich.text.clone())
        .with_highlights(rich.styles.iter().map(style).collect::<Vec<_>>())
        .with_font_family_overrides(code.collect::<Vec<_>>())
}

#[cfg(test)]
#[path = "preview_view_tests.rs"]
mod tests;

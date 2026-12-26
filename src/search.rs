// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The search bar of a folder, and jumping to a name by typing.

use gpui::{AnimationExt, AnyElement, KeyDownEvent, relative};

use super::*;
use crate::finder::{Finder, Found, Query, SHOWN};
use crate::format;
use crate::icon::Icon;
use crate::motion::spring;
use crate::theme::MONO;
use crate::typing;
use crate::widgets::{no_drag, segment, segments, window_glyph};

/// Narrower windows leave out the number of results.
const COUNT_ROOM: f32 = 900.;

pub(super) struct Search {
    pub(super) input: Entity<Input>,
    _events: Subscription,
    pub(super) query: Query,
    /// Also looks into the folders below.
    pub(super) deep: bool,
    finder: Option<Arc<Finder>>,
    /// Looks through the names. Dropping it stops that.
    task: Option<Task<()>>,
    pub(super) running: bool,
    /// All results, also those that are not listed.
    pub(super) total: usize,
}

impl Explorer {
    pub(super) fn open_search(
        &mut self,
        _: &StartSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_folder().is_none() {
            return;
        }
        if let Some(search) = &self.search {
            // Pressed again: write a new search.
            search
                .input
                .update(cx, |input, cx| input.select_all_text(cx));
            return window.focus(&search.input.focus_handle(cx), cx);
        }
        let input = cx.new(|cx| Input::new("", "Search", cx));
        let events = cx.subscribe_in(
            &input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Submit => {
                    if this.selected.is_empty() && !this.shown.is_empty() {
                        this.select_only(0, cx);
                    }
                    this.open_selected(&Open, window, cx);
                }
                // Also sent when the list gets the focus, and then the results stay.
                InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                    this.close_search(window, cx);
                }
                InputEvent::Cancel => {}
            },
        );
        cx.observe(&input, |this, _, cx| this.search_changed(cx))
            .detach();
        window.focus(&input.focus_handle(cx), cx);
        self.search = Some(Search {
            input,
            _events: events,
            query: Query::default(),
            deep: false,
            finder: None,
            task: None,
            running: false,
            total: 0,
        });
        cx.notify();
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.take().is_none() {
            return;
        }
        window.focus(&self.focus, cx);
        // What was found below this folder is not part of it.
        self.replace_found(None, cx);
        self.scroll_to_cursor();
        cx.notify();
    }

    /// The input also tells about a moved cursor, so look whether the words changed.
    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else {
            return;
        };
        let query = Query::new(search.input.read(cx).text());
        if query == search.query {
            return;
        }
        search.query = query;
        self.run_search(cx);
        self.select_best(cx);
    }

    pub(super) fn search_below(&mut self, deep: bool, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.deep = deep;
            search.finder = None;
            self.run_search(cx);
            self.select_best(cx);
        }
    }

    /// After the folder was read again. The names below it may have changed too.
    pub(super) fn search_again(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.finder = None;
            self.run_search(cx);
        }
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        let (hidden, dir) = (self.settings.show_hidden, self.open_folder());
        let Some((search, dir)) = self.search.as_mut().zip(dir) else {
            return;
        };
        search.task = None;
        search.running = false;
        if !search.deep || search.query.is_empty() {
            self.replace_found(None, cx);
            return;
        }
        let finder = search
            .finder
            .get_or_insert_with(|| Arc::new(Finder::new(&dir)))
            .clone();
        let query = search.query.clone();
        search.running = true;
        search.task = Some(cx.spawn(async move |this, cx| {
            let mut last = None;
            loop {
                // Asked first, so nothing that is read during the search is missed.
                let is_done = finder.is_done();
                let (finder, query) = (finder.clone(), query.clone());
                let found = cx
                    .background_spawn(async move { finder.find(&query, hidden) })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if let Some(search) = &mut this.search {
                        search.running = !is_done;
                        search.total = found.total;
                    }
                    if last.as_ref() != Some(&found) {
                        let is_first = last.is_none();
                        this.replace_found(Some(found.entries.clone()), cx);
                        if is_first {
                            this.select_best(cx);
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() || is_done {
                    return;
                }
                last = Some::<Found>(found);
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
            }
        }));
    }

    /// Lists other results and keeps what is selected.
    fn replace_found(&mut self, found: Option<Vec<Entry>>, cx: &mut Context<Self>) {
        let selected = self.selected_paths();
        self.selected.clear();
        self.cursor = None;
        if self.found.is_some() || found.is_some() {
            self.entries.truncate(self.top);
            self.expanded.clear();
            self.found = found.as_ref().map(Vec::len);
            self.entries.extend(found.into_iter().flatten());
        }
        self.filter();
        let selected: std::collections::HashSet<_> = selected.into_iter().collect();
        self.selected = (0..self.shown.len())
            .filter(|&ix| selected.contains(&self.entries[self.shown[ix]].path))
            .collect();
        self.cursor = self.selected.first().copied();
        self.anchor = self.cursor.unwrap_or(0);
        self.read_facts(cx);
        cx.notify();
    }

    /// Selects the result that fits best, so Enter opens it.
    fn select_best(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        let rank = |ix: usize| {
            let path = &self.entries[self.shown[ix]].path;
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            search.query.rank(&name)
        };
        let best = (0..self.shown.len())
            .filter_map(|ix| Some((rank(ix)?, ix)))
            .min();
        match best {
            Some((_, ix)) => self.select_only(ix, cx),
            None => self.selected.clear(),
        }
    }

    /// Letters that are no shortcut jump to a name.
    pub(super) fn type_to_select(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_list = self.open_folder().is_some() && self.focus.is_focused(window);
        let Some(text) = typing::typed(&event.keystroke).filter(|_| is_list) else {
            return;
        };
        let now = Instant::now();
        // A space only belongs to a word that is being typed.
        if text == " " && !self.typing.is_going_on(now) {
            return;
        }
        let names: Vec<_> = self
            .shown
            .iter()
            .filter_map(|&ix| self.entries[ix].path.file_name())
            .map(|name| name.to_string_lossy())
            .collect();
        let names = names.iter().map(|name| &**name);
        let current = self.cursor.filter(|ix| self.selected.contains(ix));
        let found = self.typing.add(text, now, current, names);
        self.typed_misses = found.is_none();
        if let Some(ix) = found {
            self.select_only(ix, cx);
        }
        cx.stop_propagation();
        cx.notify();
        self.typing_ends = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(typing::BREAK).await;
            this.update(cx, |this, cx| {
                this.typing.stop();
                cx.notify();
            })
            .ok();
        }));
    }

    /// Takes the place of the path and the buttons in the title bar.
    pub(super) fn search_bar(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let search = self.search.as_ref()?;
        let count = if search.query.is_empty() {
            String::new()
        } else if search.running {
            format!("{} so far", search.total)
        } else if search.deep && search.total > SHOWN {
            format!("first {SHOWN} of {}", search.total)
        } else {
            format::count(self.shown.len(), "result", "results")
        };
        let has_room = window.viewport_size().width >= px(COUNT_ROOM);
        let places = [("This folder", false), ("Subfolders too", true)];
        let places = segments(theme).children(places.map(|(name, deep)| {
            segment(name, search.deep == deep, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.search_below(deep, cx)))
        }));
        let input = search.input.clone();
        let field = no_drag(div().id("search field"))
            .debug_selector(|| "search bar".into())
            .h(px(40.))
            .w_full()
            .pl(px(14.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(9.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.accent)
            .cursor_text()
            .on_click(move |_, window, cx| window.focus(&input.focus_handle(cx), cx))
            .child(self.icons.draw(Icon::Search, 16., theme.muted))
            .child(div().flex_1().min_w_0().child(search.input.clone()))
            .when(has_room, |field| {
                field.child(
                    div()
                        .flex_none()
                        .font_family(MONO)
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .child(count),
                )
            })
            // Looking through a whole server would take very long.
            .when(self.dir().is_some(), |field| {
                field.child(places.cursor_default())
            })
            .child(
                div()
                    .id("close search")
                    .debug_selector(|| "close search".into())
                    .size(px(30.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|button| button.bg(theme.hover))
                    .child(window_glyph(
                        "M1.5 1.5L10.5 10.5M10.5 1.5L1.5 10.5",
                        theme.muted,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_search(window, cx);
                    })),
            );
        // Grows from the search button to the left.
        let field = div().flex_1().min_w_0().flex().justify_end().child(
            div().flex_none().child(field).with_spring(
                "search opens",
                spring(1.).from(0.4),
                |field, part| {
                    field
                        .w(relative(part.clamp(0., 1.)))
                        .opacity(((part - 0.4) / 0.6).clamp(0., 1.))
                },
            ),
        );
        Some(field.into_any_element())
    }
}

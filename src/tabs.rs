// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Tabs. The open tab lives in the fields of the `Explorer`, the others wait here.

use gpui::{AnimationExt, Div, FontWeight, ScrollHandle, Stateful};

use super::file_actions::Spot;
use super::view::{Dragged, moved};
use super::*;
use crate::motion::spring;
use crate::widgets::{tip, window_glyph};

const HEIGHT: f32 = 40.;
const CROSS: &str = "M1.5 1.5L10.5 10.5M10.5 1.5L1.5 10.5";
const PLUS: &str = "M6 1V11M1 6H11";
/// How many closed tabs can come back.
const CLOSED_KEPT: usize = 20;

pub(super) struct Tabs {
    /// The one at `active` is out of date, except for its id.
    all: Vec<Tab>,
    active: usize,
    /// Where each one was, the last one closed at the end.
    closed: Vec<(usize, Tab)>,
    next: usize,
    /// How many tabs were opened from the open one, so the next one comes after them.
    opened: usize,
    /// The folder is only read again, so the list stays where it is.
    pub(super) stay: bool,
    scroll: ScrollHandle,
}

struct Tab {
    id: usize,
    page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    /// Selected when the folder has to be read first.
    select: Vec<PathBuf>,
    list: Option<List>,
}

/// What a tab shows until its folder is read again.
struct List {
    entries: Vec<Entry>,
    shown: Vec<usize>,
    top: usize,
    expanded: HashMap<PathBuf, Range<usize>>,
    depths: Vec<usize>,
    facts: HashMap<PathBuf, Fact>,
    selected: BTreeSet<usize>,
    cursor: Option<usize>,
    anchor: usize,
    strip: usize,
    offset: gpui::Point<Pixels>,
}

impl Tab {
    fn new(id: usize, page: Page) -> Self {
        Self {
            id,
            page,
            back: Vec::new(),
            forward: Vec::new(),
            select: Vec::new(),
            list: None,
        }
    }
}

impl Tabs {
    pub(super) fn new() -> Self {
        Self {
            all: vec![Tab::new(0, Page::Computer)],
            active: 0,
            closed: Vec::new(),
            next: 1,
            opened: 0,
            stay: false,
            scroll: ScrollHandle::new(),
        }
    }

    fn position(&self, id: usize) -> Option<usize> {
        self.all.iter().position(|tab| tab.id == id)
    }
}

struct DraggedTab(usize);

impl Explorer {
    /// Takes the open tab out of the window. Another one has to be shown right after.
    fn put_away(&mut self) {
        let id = self.tabs.all[self.tabs.active].id;
        // The results of a search are not kept, and neither is a folder that was not read.
        let is_whole = self.open_folder().is_some()
            && !self.loading
            && self.error.is_none()
            && self.search.is_none()
            && self.found.is_none();
        let tab = Tab {
            id,
            select: self.selected_paths(),
            list: is_whole.then(|| List {
                entries: std::mem::take(&mut self.entries),
                shown: std::mem::take(&mut self.shown),
                top: self.top,
                expanded: std::mem::take(&mut self.expanded),
                depths: std::mem::take(&mut self.depths),
                facts: std::mem::take(&mut self.facts),
                selected: std::mem::take(&mut self.selected),
                cursor: self.cursor,
                anchor: self.anchor,
                strip: self.strip,
                offset: self.scroll.0.borrow().base_handle.offset(),
            }),
            page: self.page.clone(),
            back: std::mem::take(&mut self.back),
            forward: std::mem::take(&mut self.forward),
        };
        let active = self.tabs.active;
        self.tabs.all[active] = tab;
    }

    /// Shows the tab at `active`.
    fn take_out(&mut self, cx: &mut Context<Self>) {
        let active = self.tabs.active;
        let id = self.tabs.all[active].id;
        let empty = Tab::new(id, Page::Computer);
        let tab = std::mem::replace(&mut self.tabs.all[active], empty);
        self.tabs.opened = 0;
        self.tabs.scroll.scroll_to_item(active);
        self.back = tab.back;
        self.forward = tab.forward;
        self.select_path = None;
        self.turn_to(tab.page, cx);
        let Some(list) = tab.list else {
            self.select_made = tab.select;
            return self.read_folder(cx);
        };
        self.entries = list.entries;
        self.shown = list.shown;
        self.top = list.top;
        self.expanded = list.expanded;
        self.depths = list.depths;
        self.facts = list.facts;
        self.selected = list.selected;
        // The settings can be others by now.
        self.filter();
        self.cursor = list.cursor.filter(|ix| *ix < self.shown.len());
        self.anchor = list.anchor.min(self.shown.len().saturating_sub(1));
        self.strip = list.strip;
        self.hold_scroll(list.offset);
        self.read_folder(cx);
        self.tabs.stay = true;
    }

    /// Where the list is, if it should stay there while the folder is read again.
    pub(super) fn held_scroll(&mut self) -> Option<gpui::Point<Pixels>> {
        let stay = std::mem::take(&mut self.tabs.stay);
        stay.then(|| self.scroll.0.borrow().base_handle.offset())
    }

    pub(super) fn hold_scroll(&mut self, offset: gpui::Point<Pixels>) {
        let mut scroll = self.scroll.0.borrow_mut();
        scroll.deferred_scroll_to_item = None;
        scroll.base_handle.set_offset(offset);
    }

    fn switch_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix == self.tabs.active || ix >= self.tabs.all.len() {
            return;
        }
        self.put_away();
        self.tabs.active = ix;
        self.take_out(cx);
    }

    /// Opens a tab where the settings want it: in front, or behind the open one.
    pub(super) fn open_tab(&mut self, page: Page, cx: &mut Context<Self>) {
        self.add_tab(page, self.settings.open.tabs_in_front, cx);
    }

    fn add_tab(&mut self, page: Page, in_front: bool, cx: &mut Context<Self>) {
        let tab = Tab::new(self.tabs.next, page);
        self.tabs.next += 1;
        self.tabs.opened += 1;
        let ix = (self.tabs.active + self.tabs.opened).min(self.tabs.all.len());
        self.tabs.all.insert(ix, tab);
        if in_front {
            self.switch_tab(ix, cx);
        }
        cx.notify();
    }

    pub(super) fn new_tab(&mut self, _: &NewTab, _: &mut Window, cx: &mut Context<Self>) {
        let page = match &self.page {
            Page::Settings => self.start_page(),
            page => page.clone(),
        };
        self.add_tab(page, true, cx);
    }

    pub(super) fn close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.all.len() > 1 {
            return self.close_tab_at(self.tabs.active, cx);
        }
        if crate::operations::may_close(window, cx) {
            window.remove_window();
        }
    }

    fn close_tab_at(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.tabs.all.len() < 2 || ix >= self.tabs.all.len() {
            return;
        }
        let is_open = ix == self.tabs.active;
        if is_open {
            self.put_away();
        }
        let mut tab = self.tabs.all.remove(ix);
        // Only the way back is kept, not the whole folder.
        tab.list = None;
        self.tabs.closed.push((ix, tab));
        if self.tabs.closed.len() > CLOSED_KEPT {
            self.tabs.closed.remove(0);
        }
        if is_open {
            self.tabs.active = ix.min(self.tabs.all.len() - 1);
            self.take_out(cx);
        } else {
            if ix < self.tabs.active {
                self.tabs.active -= 1;
            }
            self.tabs.opened = 0;
        }
        cx.notify();
    }

    fn close_other_tabs(&mut self, id: usize, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.tabs.all.iter().map(|tab| tab.id).collect();
        if let Some(ix) = self.tabs.position(id) {
            self.switch_tab(ix, cx);
        }
        for other in ids.into_iter().filter(|other| *other != id) {
            if let Some(ix) = self.tabs.position(other) {
                self.close_tab_at(ix, cx);
            }
        }
    }

    pub(super) fn reopen_tab(&mut self, _: &ReopenTab, _: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, tab)) = self.tabs.closed.pop() else {
            return;
        };
        let ix = ix.min(self.tabs.all.len());
        self.put_away();
        self.tabs.all.insert(ix, tab);
        self.tabs.active = ix;
        self.take_out(cx);
    }

    pub(super) fn next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.switch_tab((self.tabs.active + 1) % self.tabs.all.len(), cx);
    }

    pub(super) fn previous_tab(&mut self, _: &PreviousTab, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs.all.len();
        self.switch_tab((self.tabs.active + count - 1) % count, cx);
    }

    fn move_tab(&mut self, id: usize, target: usize, cx: &mut Context<Self>) {
        let open = self.tabs.all[self.tabs.active].id;
        let ids = self.tabs.all.iter().map(|tab| tab.id).collect();
        let order = moved(ids, &id, &target);
        let place = |tab: &Tab| order.iter().position(|id| *id == tab.id);
        self.tabs.all.sort_by_key(place);
        self.tabs.active = self.tabs.position(open).unwrap_or(0);
        cx.notify();
    }

    /// A middle click on something that leads to `page`.
    pub(super) fn tab_click(
        &self,
        page: Page,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.open_tab(page.clone(), cx);
        })
    }

    /// A middle click on an entry of the list. Only folders open in a tab.
    pub(super) fn open_entry_in_tab(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        let entry = ix.and_then(|ix| self.entries.get(*self.shown.get(ix)?));
        if let Some(entry) = entry.filter(|entry| entry.is_dir) {
            self.open_tab(Page::of(entry.path.clone()), cx);
        }
    }

    // Drawing

    /// Has no height while there is only one tab.
    pub(super) fn tab_strip(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_shown = self.tabs.all.len() > 1;
        let height = if is_shown { HEIGHT } else { 0. };
        div()
            .flex_none()
            .overflow_hidden()
            .pr(px(8.))
            .when(is_shown, |strip| {
                let pages: Vec<_> = (0..self.tabs.all.len())
                    .map(|ix| self.tab_page(ix))
                    .collect();
                let names: Vec<_> = pages.iter().map(|page| self.tab_name(page)).collect();
                let tabs: Vec<_> = (0..pages.len())
                    .map(|ix| {
                        let same = (0..pages.len()).any(|other| {
                            names[other].0 == names[ix].0 && pages[other] != pages[ix]
                        });
                        let (name, around) = names[ix].clone();
                        let around = around.filter(|_| same);
                        self.tab(ix, pages[ix], name, around, theme, cx)
                    })
                    .collect();
                strip.child(
                    div()
                        .h(px(HEIGHT - 6.))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .id("tabs")
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_shrink(1.)
                                .gap(px(4.))
                                .overflow_x_scroll()
                                .track_scroll(&self.tabs.scroll)
                                .children(tabs),
                        )
                        .child(
                            div()
                                .id("new tab")
                                .debug_selector(|| "new tab".into())
                                .size(px(30.))
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .rounded(px(8.))
                                .cursor_pointer()
                                .hover(|button| button.bg(theme.hover))
                                .child(window_glyph(PLUS, theme.muted).size(px(11.)))
                                .tooltip(tip("New tab"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.new_tab(&NewTab, window, cx);
                                })),
                        ),
                )
            })
            .with_spring("tab strip", spring(height), |strip, height| {
                strip.h(px(height.max(0.)))
            })
    }

    fn tab_page(&self, ix: usize) -> &Page {
        if ix == self.tabs.active {
            &self.page
        } else {
            &self.tabs.all[ix].page
        }
    }

    #[cfg(test)]
    pub(super) fn tab_pages(&self) -> (Vec<Page>, usize) {
        let pages = (0..self.tabs.all.len()).map(|ix| self.tab_page(ix).clone());
        (pages.collect(), self.tabs.active)
    }

    /// The name, and that of the folder around it.
    fn tab_name(&self, page: &Page) -> (SharedString, Option<SharedString>) {
        let mut crumbs = self.crumbs_of(page).into_iter().rev().map(|(name, _)| name);
        (crumbs.next().unwrap_or_default(), crumbs.next())
    }

    fn tab(
        &self,
        ix: usize,
        page: &Page,
        name: SharedString,
        around: Option<SharedString>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = self.tabs.all[ix].id;
        let is_open = ix == self.tabs.active;
        let place = |path: &PathBuf| self.folders.iter().find(|place| place.path == *path);
        let (icon, note) = match page {
            Page::Computer => (Icon::Computer, None),
            Page::Settings => (Icon::Settings, None),
            Page::Folder(path) => (place(path).map_or(Icon::Folder, |p| p.icon), Some(path)),
            Page::Remote(path) => (Icon::Folder, Some(path)),
        };
        let color = if is_open { theme.accent } else { theme.muted };
        let taker = match page {
            Page::Folder(path) | Page::Remote(path) => {
                let is_target = !is_open && self.is_drop_target(path, cx);
                self.takes_files(div(), Spot::Folder(path.clone()), cx)
                    .when(is_target, |tab| tab.bg(theme.selected))
            }
            _ => div(),
        };
        let group = SharedString::from(format!("tab {id}"));
        let label = name.clone();
        let cross = div()
            .id("close tab")
            .debug_selector(|| format!("close tab {ix}"))
            .size(px(20.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .hover(|cross| cross.bg(theme.track))
            .when(!is_open, |cross| {
                cross
                    .invisible()
                    .group_hover(group.clone(), |cross| cross.visible())
            })
            .child(window_glyph(CROSS, theme.muted).size(px(9.)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(ix) = this.tabs.position(id) {
                    this.close_tab_at(ix, cx);
                }
            }));
        taker
            .id(group.clone())
            .group(group)
            .debug_selector(|| format!("tab {ix}"))
            .h_full()
            .w(px(200.))
            .min_w(px(110.))
            .flex_shrink(1.)
            .pl(px(11.))
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(9.))
            .cursor_pointer()
            .map(|tab| {
                if is_open {
                    tab.bg(theme.hover).font_weight(FontWeight::MEDIUM)
                } else {
                    tab.text_color(theme.muted)
                        .hover(|tab| tab.bg(theme.raised).text_color(theme.text))
                }
            })
            .child(self.icons.draw(icon, 15., color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(6.))
                    .child(div().min_w_0().truncate().child(name))
                    .children(around.map(|around| {
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_color(theme.muted)
                            .child(around)
                    })),
            )
            .child(cross)
            .when_some(note, |tab, path| {
                tab.tooltip(tip(path.to_string_lossy().into_owned()))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(ix) = this.tabs.position(id) {
                    this.switch_tab(ix, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(ix) = this.tabs.position(id) {
                        this.close_tab_at(ix, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_tab_menu(id, event.position, window, cx);
                }),
            )
            .on_drag(DraggedTab(id), move |_, at, _, cx| {
                let name = label.clone();
                cx.new(|_| Dragged { name, at })
            })
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(theme.selected))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.move_tab(dragged.0, id, cx);
            }))
    }

    fn show_tab_menu(
        &mut self,
        id: usize,
        at: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use super::explorer_menu::with;
        use crate::menu::Item;
        let Some(ix) = self.tabs.position(id) else {
            return;
        };
        let this = cx.entity();
        let page = self.tab_page(ix).clone();
        let copy = page.clone();
        let duplicate = with(&this, move |this, _, cx| {
            this.add_tab(copy.clone(), true, cx)
        });
        let to_window = with(&this, move |this, _, cx| {
            crate::window::open_window(Some(page.clone()), cx);
            if let Some(ix) = this.tabs.position(id) {
                this.close_tab_at(ix, cx);
            }
        });
        let close = with(&this, move |this, _, cx| {
            if let Some(ix) = this.tabs.position(id) {
                this.close_tab_at(ix, cx);
            }
        });
        let others = with(&this, move |this, _, cx| this.close_other_tabs(id, cx));
        let reopen = with(&this, |this, window, cx| {
            this.reopen_tab(&ReopenTab, window, cx)
        });
        let items = vec![
            Item::action("Duplicate tab", duplicate),
            Item::action("Move to new window", to_window),
            Item::Separator,
            Item::action("Close tab", close),
            Item::action("Close other tabs", others),
            Item::action("Reopen closed tab", reopen).enabled(!self.tabs.closed.is_empty()),
        ];
        self.show_menu(items, at, window, cx);
    }
}

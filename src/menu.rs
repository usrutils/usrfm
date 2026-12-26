// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The popup menu with submenus.
//!
//! The owner keeps an `Option<Entity<Menu>>`, renders it as a child and drops it on
//! `DismissEvent`.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, DismissEvent, DispatchPhase, Entity, EventEmitter, FocusHandle,
    Focusable, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, NoAction,
    Pixels, Point, Rgba, ScrollEvent, ScrollHandle, SharedString, Size, Task, TextRun, Window,
    actions, anchored, canvas, deferred, div, font, point, prelude::*, px, size,
};

use crate::icon::{DEFAULT_SIZE, Icon, IconSet};
use crate::motion::drop_in;
use crate::theme::{MONO, SANS, Theme};
use crate::widgets::mono;

actions!(
    menu,
    [
        SelectNext,
        SelectPrevious,
        SelectFirst,
        SelectLast,
        OpenSubmenu,
        CloseSubmenu,
        Confirm,
        Cancel
    ]
);

/// Bind these after the global keys: for the same key, the binding added last wins.
pub fn keys() -> Vec<KeyBinding> {
    let context = Some("Menu");
    vec![
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("up", SelectPrevious, context),
        KeyBinding::new("home", SelectFirst, context),
        KeyBinding::new("end", SelectLast, context),
        KeyBinding::new("right", OpenSubmenu, context),
        KeyBinding::new("left", CloseSubmenu, context),
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("escape", Cancel, context),
        // Changing the folder under an open menu would leave it with the wrong files.
        KeyBinding::new("backspace", NoAction {}, context),
        KeyBinding::new("alt-left", NoAction {}, context),
        KeyBinding::new("alt-right", NoAction {}, context),
        KeyBinding::new("alt-up", NoAction {}, context),
    ]
}

const MIN_WIDTH: f32 = 220.;
const MAX_WIDTH: f32 = 360.;
const ITEM: f32 = 32.;
const LABEL: f32 = 28.;
const SEPARATOR: f32 = 11.;
/// Between the outside of a panel and its items: padding and border.
const EDGE: f32 = PADDING + 1.;
const PADDING: f32 = 6.;
const ITEM_PADDING: f32 = 10.;
const GAP: f32 = 10.;
const ICON: f32 = 18.;
const CHEVRON: f32 = 12.;
/// Space between the name and what is on the right.
const KEYS_GAP: f32 = 24.;
/// Submenus lie a little over their parent.
const OVERLAP: f32 = 3.;
/// Kept free at the window edges.
const MARGIN: f32 = 8.;

const OPEN_DELAY: Duration = Duration::from_millis(150);
/// How long the mouse may rest on other items on its way into a submenu.
const AIM_DELAY: Duration = Duration::from_millis(300);

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub enum Item {
    Separator,
    /// Muted text that cannot be clicked.
    Label(SharedString),
    Action {
        name: SharedString,
        icon: Option<Icon>,
        /// The shortcut as shown on the right.
        keys: Option<SharedString>,
        checked: bool,
        enabled: bool,
        run: Run,
    },
    Submenu {
        name: SharedString,
        icon: Option<Icon>,
        items: Vec<Item>,
    },
}

/// Names can come from files, and text of one line must not hold line breaks.
fn one_line(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if text.contains(['\n', '\r']) {
        text.replace(['\n', '\r'], " ").into()
    } else {
        text
    }
}

impl Item {
    pub fn label(text: impl Into<SharedString>) -> Self {
        Self::Label(one_line(text))
    }

    pub fn action(
        name: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self::Action {
            name: one_line(name),
            icon: None,
            keys: None,
            checked: false,
            enabled: true,
            run: Rc::new(run),
        }
    }

    pub fn submenu(name: impl Into<SharedString>, items: Vec<Item>) -> Self {
        Self::Submenu {
            name: one_line(name),
            icon: None,
            items,
        }
    }

    pub fn icon(mut self, new: impl Into<Option<Icon>>) -> Self {
        if let Self::Action { icon, .. } | Self::Submenu { icon, .. } = &mut self {
            *icon = new.into();
        }
        self
    }

    pub fn keys(mut self, new: impl Into<SharedString>) -> Self {
        if let Self::Action { keys, .. } = &mut self {
            *keys = Some(one_line(new));
        }
        self
    }

    pub fn checked(mut self, new: bool) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = new;
        }
        self
    }

    pub fn enabled(mut self, new: bool) -> Self {
        if let Self::Action { enabled, .. } = &mut self {
            *enabled = new;
        }
        self
    }

    fn name(&self) -> &str {
        match self {
            Self::Separator => "",
            Self::Label(name) | Self::Action { name, .. } | Self::Submenu { name, .. } => name,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Self::Separator => SEPARATOR,
            Self::Label(_) => LABEL,
            _ => ITEM,
        }
    }

    fn selectable(&self) -> bool {
        match self {
            Self::Separator | Self::Label(_) => false,
            Self::Action { enabled, .. } => *enabled,
            Self::Submenu { items, .. } => !items.is_empty(),
        }
    }

    fn has_icon(&self) -> bool {
        match self {
            Self::Separator | Self::Label(_) => false,
            Self::Action { icon, checked, .. } => icon.is_some() || *checked,
            Self::Submenu { icon, .. } => icon.is_some(),
        }
    }
}

/// Removes separators at the start and the end, and all but one in a row.
pub fn tidy(items: Vec<Item>) -> Vec<Item> {
    let mut tidy: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        let after_separator = matches!(tidy.last(), None | Some(Item::Separator));
        if !(after_separator && matches!(item, Item::Separator)) {
            tidy.push(item);
        }
    }
    if matches!(tidy.last(), Some(Item::Separator)) {
        tidy.pop();
    }
    tidy
}

/// One open panel.
struct Level {
    /// The item in the level above that this panel belongs to.
    parent: usize,
    selected: Option<usize>,
    /// Size with all items, before it is limited by the window.
    full: Size<Pixels>,
    /// Where it was last drawn.
    area: Bounds<Pixels>,
    icons: bool,
    scroll: ScrollHandle,
}

impl Level {
    fn new(items: &[Item], parent: usize, window: &Window) -> Self {
        let icons = items.iter().any(Item::has_icon);
        Self {
            parent,
            selected: None,
            full: measure(items, icons, window),
            area: Bounds::default(),
            icons,
            scroll: ScrollHandle::new(),
        }
    }
}

pub struct Menu {
    items: Vec<Item>,
    at: Point<Pixels>,
    icons: Rc<IconSet>,
    /// The first is the menu itself, the others are open submenus.
    levels: Vec<Level>,
    /// The level that keys act on.
    active: usize,
    /// Where the mouse last was on the item of the open submenu.
    aim: Point<Pixels>,
    opening: Option<Task<()>>,
    switching: Option<Task<()>>,
    closed: bool,
    focus: FocusHandle,
    /// Gets the focus back at the end.
    previous_focus: Option<FocusHandle>,
}

impl EventEmitter<DismissEvent> for Menu {}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Menu {
    /// `at` is in window coordinates. Takes the focus until the menu closes.
    pub fn new(
        items: Vec<Item>,
        at: Point<Pixels>,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // Later, because the click that opens the menu also gives the focus to what it hit.
        cx.defer_in(window, |this, window, cx| {
            if !this.closed {
                this.previous_focus = window.focused(cx);
                window.focus(&this.focus, cx);
            }
        });
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.dismiss(window, cx);
            }
        })
        .detach();
        Self {
            levels: vec![Level::new(&items, 0, window)],
            items,
            at,
            icons,
            active: 0,
            aim: at,
            opening: None,
            switching: None,
            closed: false,
            focus,
            previous_focus: None,
        }
    }

    fn items(&self, depth: usize) -> &[Item] {
        let mut items = self.items.as_slice();
        for level in &self.levels[1..=depth] {
            if let Item::Submenu { items: inner, .. } = &items[level.parent] {
                items = inner;
            }
        }
        items
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        self.opening = None;
        self.switching = None;
        if self.focus.is_focused(window)
            && let Some(focus) = &self.previous_focus
        {
            window.focus(focus, cx);
        }
        cx.emit(DismissEvent);
    }

    /// Runs an action or opens a submenu.
    fn activate(&mut self, depth: usize, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match &self.items(depth)[ix] {
            Item::Action { enabled, run, .. } if *enabled && !self.closed => {
                let run = run.clone();
                self.dismiss(window, cx);
                window.defer(cx, move |window, cx| run(window, cx));
            }
            Item::Submenu { .. } => self.open(depth, ix, window, cx),
            _ => {}
        }
    }

    fn is_open(&self, depth: usize, ix: usize) -> bool {
        self.levels
            .get(depth + 1)
            .is_some_and(|child| child.parent == ix)
    }

    fn open(&mut self, depth: usize, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.opening = None;
        self.switching = None;
        self.active = depth;
        self.levels[depth].selected = Some(ix);
        if self.is_open(depth, ix) {
            return;
        }
        self.close_after(depth);
        if let Item::Submenu { items, .. } = &self.items(depth)[ix]
            && !items.is_empty()
        {
            let level = Level::new(items, ix, window);
            self.levels.push(level);
        }
        cx.notify();
    }

    fn close_after(&mut self, depth: usize) {
        self.levels.truncate(depth + 1);
        self.active = self.active.min(depth);
    }

    // Mouse

    fn hover(
        &mut self,
        depth: usize,
        ix: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Reaching a submenu settles which item it belongs to.
        if depth > 0 {
            self.levels[depth - 1].selected = Some(self.levels[depth].parent);
        }
        self.switching = None;
        if self.is_open(depth, ix) {
            self.aim = at;
            self.levels[depth].selected = Some(ix);
            self.levels[depth + 1].selected = None;
            self.close_after(depth + 1);
            self.active = depth;
            cx.notify();
        } else if let Some(child) = self.levels.get(depth + 1)
            && heads_for(child.area, self.aim, at)
        {
            self.switching = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(AIM_DELAY).await;
                this.update_in(cx, |this, window, cx| this.point_at(depth, ix, window, cx))
                    .ok();
            }));
        } else {
            self.point_at(depth, ix, window, cx);
        }
    }

    fn point_at(&mut self, depth: usize, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if depth >= self.levels.len() {
            return;
        }
        let item = &self.items(depth)[ix];
        let submenu = matches!(item, Item::Submenu { .. });
        let selected = item.selectable().then_some(ix);
        let unchanged = self.levels[depth].selected == selected
            && self.active == depth
            && self.levels.len() == depth + 1;
        if unchanged && (!submenu || self.opening.is_some()) {
            return;
        }
        self.close_after(depth);
        self.active = depth;
        self.levels[depth].selected = selected;
        self.opening = (submenu && selected.is_some()).then(|| {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(OPEN_DELAY).await;
                this.update_in(cx, |this, window, cx| {
                    if this.levels.len() == depth + 1 && this.levels[depth].selected == Some(ix) {
                        this.aim = window.mouse_position();
                        this.open(depth, ix, window, cx);
                    }
                })
                .ok();
            })
        });
        cx.notify();
    }

    /// The mouse left a panel. An open submenu stays, and its item stays marked.
    fn leave(&mut self, depth: usize, cx: &mut Context<Self>) {
        if self.levels.len() == depth + 1 {
            self.opening = None;
            self.levels[depth].selected = None;
            cx.notify();
        }
    }

    // Keyboard

    fn select(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        let Some(ix) = ix else { return };
        self.opening = None;
        self.switching = None;
        self.close_after(self.active);
        let level = &mut self.levels[self.active];
        level.selected = Some(ix);
        level.scroll.scroll_to_item(ix);
        cx.notify();
    }

    /// The first item from `start` on that fits, going around the end.
    fn find(&self, start: usize, backwards: bool, fits: impl Fn(&Item) -> bool) -> Option<usize> {
        let items = self.items(self.active);
        let count = items.len();
        (0..count)
            .map(|step| {
                let step = if backwards { count - step } else { step };
                (start + step) % count
            })
            .find(|&ix| items[ix].selectable() && fits(&items[ix]))
    }

    fn after_selected(&self) -> usize {
        self.levels[self.active].selected.map_or(0, |ix| ix + 1)
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.select(self.find(self.after_selected(), false, |_| true), cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.items(self.active).len();
        let start = self.levels[self.active].selected.unwrap_or(0) + count;
        self.select(self.find(start.saturating_sub(1), true, |_| true), cx);
    }

    fn select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.select(self.find(0, false, |_| true), cx);
    }

    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.items(self.active).len().saturating_sub(1);
        self.select(self.find(last, true, |_| true), cx);
    }

    fn open_submenu(&mut self, _: &OpenSubmenu, window: &mut Window, cx: &mut Context<Self>) {
        let depth = self.active;
        let Some(ix) = self.levels[depth].selected else {
            return;
        };
        if matches!(self.items(depth)[ix], Item::Submenu { .. }) {
            self.open(depth, ix, window, cx);
            self.active = depth + 1;
            self.select(self.find(0, false, |_| true), cx);
        }
    }

    fn close_submenu(&mut self, _: &CloseSubmenu, _: &mut Window, cx: &mut Context<Self>) {
        if self.levels.len() > 1 {
            self.opening = None;
            self.switching = None;
            self.close_after(self.levels.len() - 2);
            self.active = self.levels.len() - 1;
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.levels[self.active].selected else {
            return;
        };
        match self.items(self.active)[ix] {
            Item::Submenu { .. } => self.open_submenu(&OpenSubmenu, window, cx),
            _ => self.activate(self.active, ix, window, cx),
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.levels.len() > 1 {
            self.close_submenu(&CloseSubmenu, window, cx);
        } else {
            self.dismiss(window, cx);
        }
    }

    fn type_letter(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let typed = keystroke.key_char.as_ref().unwrap_or(&keystroke.key);
        let typed = typed.to_lowercase();
        if typed.chars().count() != 1 || typed.trim().is_empty() {
            return;
        }
        cx.stop_propagation();
        let starts = |item: &Item| item.name().to_lowercase().starts_with(&typed);
        self.select(self.find(self.after_selected(), false, starts), cx);
    }

    // Drawing

    /// Sets the place of every panel. The window may have changed since the last time.
    fn arrange(&mut self, window: &Window) {
        let inset = window.client_inset().unwrap_or_default() + px(MARGIN);
        let visible = Bounds::new(Point::default(), window.viewport_size()).inset(inset);
        for depth in 0..self.levels.len() {
            let full = self.levels[depth].full;
            let size = size(
                full.width.min(visible.size.width),
                full.height.min(visible.size.height),
            );
            let origin = match depth.checked_sub(1) {
                None => beside_point(self.at, size, visible),
                Some(above) => {
                    let parent = self.levels[depth].parent;
                    let rows = &self.items(above)[..parent];
                    let level = &self.levels[above];
                    let row = level.area.top()
                        + level.scroll.offset().y
                        + px(rows.iter().map(Item::height).sum());
                    beside_panel(level.area, row, size, visible)
                }
            };
            self.levels[depth].area = Bounds::new(origin, size);
        }
    }

    fn panel(&self, depth: usize, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let level = &self.levels[depth];
        let items = self.items(depth).iter().enumerate();
        let rows = items.map(|(ix, item)| self.row(depth, ix, item, theme, cx));
        let rows: Vec<_> = rows.collect();
        div()
            .id(("menu", depth))
            .occlude()
            .flex_none()
            .w(level.area.size.width)
            .h(level.area.size.height)
            .p(px(PADDING))
            .flex()
            .flex_col()
            .rounded(px(10.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .on_hover(cx.listener(move |this, inside, window, cx| {
                let area = this.levels.get(depth).map(|level| level.area);
                if *inside {
                    this.switching = None;
                // A pressed key also ends the hover, with the mouse still there.
                } else if area.is_some_and(|area| !area.contains(&window.mouse_position())) {
                    this.leave(depth, cx);
                }
            }))
            .on_scroll(cx.listener(move |this, _, _, cx| {
                // The submenu would lose its item.
                if this.levels.len() > depth + 1 {
                    this.close_after(depth);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("items")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&level.scroll)
                    .children(rows),
            )
    }

    fn row(
        &self,
        depth: usize,
        ix: usize,
        item: &Item,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let level = &self.levels[depth];
        let (icon, keys, checked) = match item {
            Item::Separator => {
                return div()
                    .h(px(SEPARATOR))
                    .flex_none()
                    .py(px((SEPARATOR - 1.) / 2.))
                    .child(div().h(px(1.)).bg(theme.border))
                    .into_any_element();
            }
            Item::Label(text) => {
                return div()
                    .h(px(LABEL))
                    .flex_none()
                    .px(px(ITEM_PADDING))
                    .flex()
                    .items_center()
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(div().min_w_0().truncate().child(text.clone()))
                    .into_any_element();
            }
            Item::Action {
                icon,
                keys,
                checked,
                ..
            } => (*icon, keys.clone(), *checked),
            Item::Submenu { icon, .. } => (*icon, None, false),
        };
        let name = SharedString::from(item.name().to_string());
        let enabled = item.selectable();
        let selected = level.selected == Some(ix);
        let faded = |color: Rgba| Rgba {
            a: if enabled { 1. } else { 0.65 },
            ..color
        };
        let (icon, color) = if checked {
            (Some(Icon::Check), theme.accent)
        } else {
            (icon, theme.muted)
        };
        div()
            .id(("item", ix))
            .debug_selector(|| format!("menu {name}"))
            .h(px(ITEM))
            .flex_none()
            .px(px(ITEM_PADDING))
            .flex()
            .items_center()
            .rounded(px(7.))
            .text_color(faded(if enabled { theme.text } else { theme.muted }))
            .when(selected, |row| row.bg(theme.hover))
            .when(level.icons, |row| {
                let icon = icon.map(|icon| self.icon(icon, 16., faded(color)));
                row.child(
                    div()
                        .w(px(ICON))
                        .mr(px(GAP))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .children(icon),
                )
            })
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(keys.map(|keys| {
                mono(keys)
                    .flex_none()
                    .pl(px(KEYS_GAP))
                    .text_size(px(12.))
                    .text_color(faded(theme.muted))
            }))
            .when(matches!(item, Item::Submenu { .. }), |row| {
                let chevron = self.icon(Icon::Chevron, CHEVRON, faded(theme.muted));
                row.child(div().flex_none().pl(px(KEYS_GAP)).child(chevron))
            })
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    this.hover(depth, ix, event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.activate(depth, ix, window, cx)))
            .into_any_element()
    }

    /// Always `size` large, since the columns do not grow with the icon size setting.
    fn icon(&self, icon: Icon, size: f32, color: Rgba) -> gpui::AnyElement {
        let size = size * DEFAULT_SIZE / self.icons.size;
        self.icons.draw(icon, size, color)
    }

    fn mouse_outside(&self, at: Point<Pixels>) -> bool {
        !self.closed && !self.levels.iter().any(|level| level.area.contains(&at))
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.arrange(window);
        let theme = Theme::of(window);
        let panels: Vec<_> = (0..self.levels.len())
            .map(|depth| {
                anchored()
                    .position(self.levels[depth].area.origin)
                    .child(drop_in(
                        div().child(self.panel(depth, theme, cx)),
                        5.,
                        ("menu in", depth),
                    ))
            })
            .collect();
        let menu = cx.entity();
        deferred(
            div()
                .absolute()
                .key_context("Menu")
                .track_focus(&self.focus)
                .on_action(cx.listener(Self::select_next))
                .on_action(cx.listener(Self::select_previous))
                .on_action(cx.listener(Self::select_first))
                .on_action(cx.listener(Self::select_last))
                .on_action(cx.listener(Self::open_submenu))
                .on_action(cx.listener(Self::close_submenu))
                .on_action(cx.listener(Self::confirm))
                .on_action(cx.listener(Self::cancel))
                .on_key_down(cx.listener(Self::type_letter))
                .font_family(SANS)
                .text_size(px(13.))
                .text_color(theme.text)
                .child(canvas(
                    |_, _, _| {},
                    move |_, _, window, _| catch_outside(menu, window),
                ))
                .children(panels),
        )
        .with_priority(2)
    }
}

/// A click outside only closes the menu. A right click also goes to what is below, so it
/// can open the menu there.
fn catch_outside(menu: Entity<Menu>, window: &mut Window) {
    window.on_mouse_event({
        let menu = menu.clone();
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && menu.read(cx).mouse_outside(event.position) {
                menu.update(cx, |menu, cx| menu.dismiss(window, cx));
                if event.button != MouseButton::Right {
                    cx.stop_propagation();
                }
            }
        }
    });
    window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && menu.read(cx).mouse_outside(event.position) {
            cx.stop_propagation();
        }
    });
}

fn measure(items: &[Item], icons: bool, window: &Window) -> Size<Pixels> {
    let text_width = |text: &str, family: &'static str, size: f32| {
        let run = TextRun {
            len: text.len(),
            font: font(family),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = SharedString::from(text.to_string());
        let line = window
            .text_system()
            .shape_line(text, px(size), &[run], None);
        line.width.as_f32()
    };
    let icons = if icons { ICON + GAP } else { 0. };
    let width = |item: &Item| match item {
        Item::Separator => 0.,
        Item::Label(text) => text_width(text, SANS, 12.),
        Item::Action { name, keys, .. } => {
            let keys = keys
                .as_ref()
                .map_or(0., |keys| KEYS_GAP + text_width(keys, MONO, 12.));
            icons + text_width(name, SANS, 13.) + keys
        }
        Item::Submenu { name, .. } => icons + text_width(name, SANS, 13.) + KEYS_GAP + CHEVRON,
    };
    let content = items.iter().map(width).fold(0., f32::max);
    // One pixel more, so rounding never cuts the longest name.
    let width = content.ceil() + 1. + 2. * (EDGE + ITEM_PADDING);
    let height: f32 = items.iter().map(Item::height).sum();
    size(
        px(width.clamp(MIN_WIDTH, MAX_WIDTH)),
        px(height + 2. * EDGE),
    )
}

/// With a corner at the mouse if there is room, otherwise at the window edge.
fn beside_point(at: Point<Pixels>, size: Size<Pixels>, visible: Bounds<Pixels>) -> Point<Pixels> {
    let along = |at: Pixels, length: Pixels, start: Pixels, end: Pixels| {
        let place = if at + length <= end {
            at
        } else if at - length >= start {
            at.min(end) - length
        } else {
            end - length
        };
        place.max(start)
    };
    point(
        along(at.x, size.width, visible.left(), visible.right()),
        along(at.y, size.height, visible.top(), visible.bottom()),
    )
}

/// `row` is how far down the item of the submenu starts, without the edge of the panel, so
/// the first item of the submenu is level with it.
fn beside_panel(
    panel: Bounds<Pixels>,
    row: Pixels,
    size: Size<Pixels>,
    visible: Bounds<Pixels>,
) -> Point<Pixels> {
    let right = panel.right() - px(OVERLAP);
    let left = panel.left() - size.width + px(OVERLAP);
    let more_room_right = visible.right() - panel.right() >= panel.left() - visible.left();
    let x = if right + size.width <= visible.right() {
        right
    } else if left >= visible.left() {
        left
    } else if more_room_right {
        visible.right() - size.width
    } else {
        visible.left()
    };
    let y = row.min(visible.bottom() - size.height).max(visible.top());
    point(x, y)
}

/// Whether the mouse is on its way from `start` into `area`: inside the triangle between
/// `start` and the near side of `area`.
fn heads_for(area: Bounds<Pixels>, start: Point<Pixels>, now: Point<Pixels>) -> bool {
    let to_right = area.center().x > start.x;
    // Starts a bit behind, since the first steps of the mouse are never exact.
    let slack = px(if to_right { -10. } else { 10. });
    let start = point(start.x + slack, start.y);
    let near = if to_right { area.left() } else { area.right() };
    if near == start.x {
        return false;
    }
    let part = (now.x - start.x) / (near - start.x);
    let top = start.y + (area.top() - start.y) * part;
    let bottom = start.y + (area.bottom() - start.y) * part;
    part > 0. && part <= 1. && now.y >= top && now.y <= bottom
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;

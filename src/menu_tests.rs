// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::cell::RefCell;

use gpui::{Modifiers, Subscription, TestAppContext, VisualTestContext};

use super::*;
use crate::icon::bundled;
use crate::settings::IconSettings;

type Log = Rc<RefCell<Vec<&'static str>>>;

/// An owner that has the global keys and opens the menu with a right click.
struct Owner {
    menu: Option<Entity<Menu>>,
    watch: Option<Subscription>,
    items: Vec<Item>,
    log: Log,
    focus: FocusHandle,
}

impl Owner {
    fn open(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let icons = Rc::new(IconSet::new(&bundled(), &IconSettings::default()));
        let items = self.items.clone();
        let menu = cx.new(|cx| Menu::new(items, at, icons, window, cx));
        self.watch = Some(cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        }));
        self.menu = Some(menu);
        cx.notify();
    }
}

impl Render for Owner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = |text| {
            let log = self.log.clone();
            move || log.borrow_mut().push(text)
        };
        let (down, back, click) = (log("global down"), log("global up"), log("below"));
        div()
            .id("owner")
            .size_full()
            .track_focus(&self.focus)
            .on_action(move |_: &crate::actions::SelectDown, _, _| down())
            .on_action(move |_: &crate::actions::GoUp, _, _| back())
            .on_click(move |_, _, _| click())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open(event.position, window, cx);
                }),
            )
            .children(self.menu.clone())
    }
}

fn open(at: (f32, f32), cx: &mut TestAppContext) -> (Entity<Owner>, Log, &mut VisualTestContext) {
    let log = Log::default();
    let action = |name: &'static str| {
        let log = log.clone();
        Item::action(name, move |_, _| log.borrow_mut().push(name))
    };
    let items = vec![
        Item::label("Selection"),
        action("Open").icon(Icon::Folder).keys("Enter"),
        action("Off").enabled(false),
        Item::Separator,
        Item::submenu(
            "More",
            vec![
                action("Inner off").enabled(false),
                action("Inner"),
                Item::submenu("Deep", vec![action("Deepest")]),
            ],
        ),
        action("Other"),
        action("Hidden files").checked(true),
    ];
    cx.update(|cx| {
        cx.bind_keys(crate::keymap::bindings(&Default::default(), cx).0);
        cx.bind_keys(keys());
    });
    let (owner, cx) = cx.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Owner {
            menu: None,
            watch: None,
            items,
            log: log.clone(),
            focus,
        }
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    right_click(at, cx);
    (owner, log, cx)
}

fn right_click(at: (f32, f32), cx: &mut VisualTestContext) {
    let at = point(px(at.0), px(at.1));
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

fn center(name: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
    let bounds = cx.debug_bounds(name);
    bounds
        .unwrap_or_else(|| panic!("{name} is not drawn"))
        .center()
}

fn click(name: &'static str, cx: &mut VisualTestContext) {
    let at = center(name, cx);
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

fn move_to(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
}

fn wait(time: Duration, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

fn is_open(owner: &Entity<Owner>, cx: &mut VisualTestContext) -> bool {
    owner.read_with(cx, |owner, _| owner.menu.is_some())
}

/// The names of the marked items, one per open level.
fn marked(owner: &Entity<Owner>, cx: &mut VisualTestContext) -> Vec<String> {
    let menu = owner.read_with(cx, |owner, _| owner.menu.clone().expect("the menu is open"));
    menu.read_with(cx, |menu, _| {
        let name = |(depth, level): (usize, &Level)| match level.selected {
            Some(ix) => menu.items(depth)[ix].name().to_string(),
            None => "-".into(),
        };
        menu.levels.iter().enumerate().map(name).collect()
    })
}

#[gpui::test]
fn click_runs_and_closes(cx: &mut TestAppContext) {
    let (owner, log, cx) = open((100., 100.), cx);
    click("menu Open", cx);
    assert_eq!(*log.borrow(), ["Open"]);
    assert!(!is_open(&owner, cx));
    // The owner has the focus again.
    cx.simulate_keystrokes("down");
    assert_eq!(*log.borrow(), ["Open", "global down"]);
}

#[gpui::test]
fn disabled_items_do_nothing(cx: &mut TestAppContext) {
    let (owner, log, cx) = open((100., 100.), cx);
    click("menu Off", cx);
    assert!(is_open(&owner, cx) && log.borrow().is_empty());
}

#[gpui::test]
fn submenu_opens_by_click(cx: &mut TestAppContext) {
    let (owner, log, cx) = open((100., 100.), cx);
    assert!(cx.debug_bounds("menu Inner").is_none());
    click("menu More", cx);
    let parent = cx.debug_bounds("menu More").unwrap();
    let first = cx.debug_bounds("menu Inner off").unwrap();
    assert_eq!(first.top(), parent.top());
    assert!(first.left() > parent.right());
    click("menu Inner", cx);
    assert_eq!(*log.borrow(), ["Inner"]);
    assert!(!is_open(&owner, cx));
}

#[gpui::test]
fn submenu_opens_by_hover_after_a_moment(cx: &mut TestAppContext) {
    let (owner, _, cx) = open((100., 100.), cx);
    let more = center("menu More", cx);
    move_to(more, cx);
    wait(OPEN_DELAY / 2, cx);
    assert_eq!(marked(&owner, cx), ["More"]);
    wait(OPEN_DELAY, cx);
    assert_eq!(marked(&owner, cx), ["More", "-"]);

    // On the way into the submenu the mouse crosses another item.
    let deep = center("menu Deep", cx);
    let other = cx.debug_bounds("menu Other").unwrap();
    let on_the_way = point(px(270.), other.top() + px(2.));
    assert!(on_the_way.x > more.x && other.contains(&on_the_way));
    move_to(on_the_way, cx);
    assert_eq!(marked(&owner, cx), ["More", "-"]);
    move_to(deep, cx);
    wait(AIM_DELAY * 2, cx);
    assert_eq!(marked(&owner, cx), ["More", "Deep", "-"]);

    // Straight down is no way into the submenu.
    move_to(more, cx);
    let other = center("menu Other", cx);
    move_to(other, cx);
    assert_eq!(marked(&owner, cx), ["Other"]);
}

#[gpui::test]
fn resting_on_another_item_closes_the_submenu(cx: &mut TestAppContext) {
    let (owner, _, cx) = open((100., 100.), cx);
    click("menu More", cx);
    let more = center("menu More", cx);
    move_to(more, cx);
    let other = cx.debug_bounds("menu Other").unwrap();
    move_to(point(px(270.), other.top() + px(2.)), cx);
    assert_eq!(marked(&owner, cx), ["More", "-"]);
    wait(AIM_DELAY * 2, cx);
    assert_eq!(marked(&owner, cx), ["Other"]);
}

#[gpui::test]
fn keyboard_walks_and_skips(cx: &mut TestAppContext) {
    let (owner, log, cx) = open((100., 100.), cx);
    let mut press = |keys: &str| {
        cx.simulate_keystrokes(keys);
        marked(&owner, cx)
    };
    assert_eq!(press("down"), ["Open"]);
    assert_eq!(press("down"), ["More"]);
    assert_eq!(press("up up"), ["Hidden files"]);
    assert_eq!(press("down"), ["Open"]);
    assert_eq!(press("end"), ["Hidden files"]);
    assert_eq!(press("home"), ["Open"]);
    assert_eq!(press("right"), ["Open"]);
    assert_eq!(press("o"), ["Other"]);
    assert_eq!(press("o"), ["Open"]);
    assert_eq!(press("m"), ["More"]);
    assert_eq!(press("right"), ["More", "Inner"]);
    assert_eq!(press("down enter"), ["More", "Deep", "Deepest"]);
    assert_eq!(press("left"), ["More", "Deep"]);
    assert_eq!(press("backspace"), ["More", "Deep"]);
    assert_eq!(press("escape"), ["More"]);
    assert_eq!(press("enter"), ["More", "Inner"]);
    cx.simulate_keystrokes("enter");
    assert!(!is_open(&owner, cx));
    // None of the global keys got through.
    assert_eq!(*log.borrow(), ["Inner"]);
}

#[gpui::test]
fn escape_closes(cx: &mut TestAppContext) {
    let (owner, log, cx) = open((100., 100.), cx);
    cx.simulate_keystrokes("escape");
    assert!(!is_open(&owner, cx) && log.borrow().is_empty());
}

#[gpui::test]
fn clicks_outside_close(cx: &mut TestAppContext) {
    let (owner, log, cx) = open((100., 100.), cx);
    cx.simulate_click(point(px(700.), px(500.)), Modifiers::default());
    assert!(!is_open(&owner, cx));
    assert!(log.borrow().is_empty(), "the click only closes the menu");

    // A right click elsewhere opens the menu there.
    right_click((100., 100.), cx);
    right_click((500., 300.), cx);
    assert!(is_open(&owner, cx));
    assert!(cx.debug_bounds("menu Open").unwrap().left() > px(500.));
}

#[gpui::test]
fn losing_the_window_closes(cx: &mut TestAppContext) {
    let (owner, _, cx) = open((100., 100.), cx);
    assert!(is_open(&owner, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(is_open(&owner, cx));
    cx.deactivate_window();
    assert!(!is_open(&owner, cx));
}

#[gpui::test]
fn stays_inside_the_window(cx: &mut TestAppContext) {
    let (_, _, cx) = open((795., 595.), cx);
    click("menu More", cx);
    click("menu Deep", cx);
    let window = Bounds::new(Point::default(), size(px(800.), px(600.)));
    let names = [
        "menu Open",
        "menu Hidden files",
        "menu Inner off",
        "menu Deepest",
    ];
    for name in names {
        let item = cx.debug_bounds(name).unwrap();
        assert!(item.intersect(&window) == item, "{name} at {item:?}");
    }
    // No room on the right, so the submenu is on the left.
    let more = cx.debug_bounds("menu More").unwrap();
    assert!(cx.debug_bounds("menu Inner").unwrap().right() < more.left());
}

#[gpui::test]
fn tall_menus_scroll(cx: &mut TestAppContext) {
    let (owner, _, cx) = open((100., 100.), cx);
    cx.simulate_resize(size(px(800.), px(140.)));
    cx.run_until_parked();
    let last = cx.debug_bounds("menu Hidden files").unwrap();
    assert!(last.bottom() > px(140.));
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    assert_eq!(marked(&owner, cx), ["Hidden files"]);
    assert!(cx.debug_bounds("menu Hidden files").unwrap().bottom() < px(140.));
}

#[test]
fn submenus_stay_visible_without_room() {
    let visible = Bounds::new(point(px(8.), px(8.)), size(px(400.), px(300.)));
    let panel = Bounds::new(point(px(20.), px(20.)), size(px(360.), px(200.)));
    // Neither side has room: the submenu covers its parent, but stays visible.
    let at = beside_panel(panel, px(250.), size(px(360.), px(100.)), visible);
    assert_eq!(at, point(px(48.), px(208.)));
}

#[test]
fn separators_only_stand_between_items() {
    let label = |text: &'static str| Item::label(text);
    let line = || Item::Separator;
    let items = tidy(vec![
        line(),
        label("a"),
        line(),
        line(),
        label("b"),
        line(),
        line(),
    ]);
    let names: Vec<_> = items.iter().map(Item::name).collect();
    assert_eq!(names, ["a", "", "b"]);
    assert!(tidy(vec![line(), line()]).is_empty());
}

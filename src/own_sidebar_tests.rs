// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The own part of the sidebar and its settings page in a test window.

use std::fs;

use gpui::{
    Modifiers, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext, point, size,
};

use super::*;

/// The settings folder and some folders to add, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("usrfm-own-{}", uuid::Uuid::now_v7()));
        for name in ["one", "two", "three"] {
            fs::create_dir_all(root.join("places").join(name)).unwrap();
        }
        let dir = Self(root);
        for (name, target) in files {
            let path = dir.place(target).display().to_string();
            dir.add(name, &format!("path = '{path}'\n"));
        }
        dir
    }

    fn place(&self, name: &str) -> PathBuf {
        self.0.join("places").join(name)
    }

    fn sidebar(&self) -> PathBuf {
        self.0.join("config/sidebar")
    }

    fn add(&self, name: &str, text: &str) {
        let path = self.sidebar().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn settings(&self) -> Settings {
        settings::load(&self.0.join("config/settings.toml")).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open<'a>(
    dir: &Dir,
    page: Page,
    cx: &'a mut TestAppContext,
) -> (Entity<Explorer>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let paths = Paths {
        settings: dir.0.join("config/settings.toml"),
        context_menu: dir.0.join("config/context-menu"),
        state: dir.0.join("state/state.db"),
        cache: dir.0.join("cache"),
    };
    let (view, cx) =
        cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
    // Room for everything, since only visible rows can be clicked.
    cx.simulate_resize(size(px(1200.), px(1600.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    view.update(cx, |this, cx| {
        this.folders.clear();
        this.disks.clear();
        cx.notify();
    });
    cx.run_until_parked();
    (view, cx)
}

fn at(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"))
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let place = at(cx, name).center();
    cx.simulate_click(place, Modifiers::default());
    cx.run_until_parked();
}

fn right_click(cx: &mut VisualTestContext, place: gpui::Point<Pixels>) {
    cx.simulate_mouse_down(place, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(place, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

fn drag(cx: &mut VisualTestContext, from: &'static str, to: gpui::Point<Pixels>) {
    let start = at(cx, from).center();
    let none = Modifiers::default();
    cx.simulate_event(MouseDownEvent {
        position: start,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    let left = Some(MouseButton::Left);
    cx.simulate_mouse_move(start + point(px(4.), px(4.)), left, none);
    cx.simulate_mouse_move(to, left, none);
    cx.simulate_mouse_move(to + point(px(1.), px(0.)), left, none);
    cx.run_until_parked();
    cx.simulate_event(MouseUpEvent {
        position: to,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.run_until_parked();
}

/// Down and up again, as buttons need it.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.simulate_keystrokes(key);
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

/// Everything as `name` for a section and `- name` for an entry.
fn shown(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let list = |category: Option<&str>| {
            let items = this.own.files.items_in(category).iter();
            items.map(|item| format!("- {}", item.name)).collect()
        };
        let mut lines: Vec<String> = list(None);
        for id in this.sections() {
            let own = category_of(&id).map(|dir| list(Some(dir)));
            lines.push(match category_of(&id) {
                Some(_) => this.section_label(&id).0,
                None => id,
            });
            lines.extend(own.into_iter().flatten());
        }
        lines
    })
}

/// Waits for threads outside of the test scheduler.
fn wait(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..400 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it did not happen");
}

#[gpui::test]
fn adds_a_category_and_a_folder_by_menu(cx: &mut TestAppContext) {
    let dir = Dir::new(&[]);
    let (view, cx) = open(&dir, Page::Folder(dir.place("")), cx);
    // Nothing is written before it is needed.
    assert!(!dir.sidebar().exists());
    let empty = point(px(60.), px(1500.));
    right_click(cx, empty);
    cx.simulate_keystrokes("down right enter");
    cx.run_until_parked();
    cx.simulate_input("Work");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), ["personal", "disks", "Work"]);

    // Escape gives up, and so does an empty name.
    right_click(cx, empty);
    cx.simulate_keystrokes("down right enter");
    cx.run_until_parked();
    cx.simulate_input("Nope");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(shown(&view, cx).len(), 3);

    // The folder dialog starts in the open folder.
    let title = at(cx, "section category/210-Work").center();
    right_click(cx, title);
    assert!(cx.debug_bounds("menu Rename").is_some() && cx.debug_bounds("menu Collapse").is_some());
    cx.simulate_keystrokes("n right down enter");
    cx.run_until_parked();
    wait(cx, |cx| cx.debug_bounds("path 1").is_some());
    click(cx, "path 1");
    click(cx, "button Add");
    assert_eq!(shown(&view, cx)[2..], ["Work", "- three"]);
    click(cx, "own 210-Work/10-three.toml");
    let page = view.read_with(cx, |this, _| this.page.clone());
    assert_eq!(page, Page::Folder(dir.place("three")));
}

#[gpui::test]
fn renames_in_place(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "one"), ("300-W/1-b.toml", "two")]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    let row = at(cx, "own 1-a.toml").center();
    right_click(cx, row);
    click(cx, "menu Rename");
    cx.simulate_input("New name");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown(&view, cx)[0], "- New name");
    assert!(cx.debug_bounds("sidebar name").is_none());

    // A click somewhere else keeps the name. A closed category stays closed.
    click(cx, "section category/300-W");
    let title = at(cx, "section category/300-W").center();
    right_click(cx, title);
    click(cx, "menu Rename");
    cx.simulate_input("Other");
    click(cx, "side My PC");
    wait(cx, |cx| {
        cx.debug_bounds("section category/300-Other").is_some()
    });
    assert_eq!(dir.settings().sidebar.collapsed, ["category/Other"]);
}

#[gpui::test]
fn drags_entries_and_sections(cx: &mut TestAppContext) {
    let dir = Dir::new(&[
        ("1-a.toml", "one"),
        ("300-W/1-b.toml", "two"),
        ("300-W/2-c.toml", "three"),
    ]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    // Between b and c, then before b.
    let c = at(cx, "own 300-W/2-c.toml");
    drag(cx, "own 1-a.toml", point(c.center().x, c.top() + px(5.)));
    assert_eq!(
        shown(&view, cx),
        ["personal", "disks", "W", "- b", "- a", "- c"]
    );
    // On My PC: out of the category.
    let my_pc = at(cx, "side My PC").center();
    let files = view.read_with(cx, |this, _| this.own.files.categories[0].items.clone());
    assert_eq!(files[0].file, Path::new("300-W/1-b.toml"));
    drag(cx, "own 300-W/1-b.toml", my_pc);
    assert_eq!(
        shown(&view, cx),
        ["- b", "personal", "disks", "W", "- a", "- c"]
    );
    // On the title of the category: to its end.
    let title = at(cx, "section category/300-W").center();
    drag(cx, "own 1-b.toml", title);
    assert_eq!(shown(&view, cx)[2..], ["W", "- a", "- c", "- b"]);

    // The category between the built-in sections.
    let disks = at(cx, "section disks");
    let above = point(disks.center().x, disks.top() + px(3.));
    drag(cx, "section category/300-W", above);
    let order = shown(&view, cx);
    assert_eq!(
        [&order[0], &order[1], &order[5]],
        ["personal", "W", "disks"]
    );
    // And the disks to the top. Only the settings change for this.
    let personal = at(cx, "section personal");
    let above = point(personal.center().x, personal.top() + px(3.));
    drag(cx, "section disks", above);
    assert_eq!(shown(&view, cx)[..3], ["disks", "personal", "W"]);
    assert_eq!(dir.settings().sidebar.sections.len(), 2);
}

#[gpui::test]
fn asks_before_a_full_category_is_removed(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("300-W/1-b.toml", "two")]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    let remove = |cx: &mut VisualTestContext| {
        let title = at(cx, "section category/300-W").center();
        right_click(cx, title);
        click(cx, "menu Remove category");
    };
    remove(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar question").is_none() && shown(&view, cx).len() == 4);
    remove(cx);
    click(cx, "button Remove");
    assert_eq!(shown(&view, cx), ["personal", "disks"]);
    assert!(dir.place("two").is_dir());
}

#[gpui::test]
fn shows_what_cannot_be_opened(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "one"), ("2-gone.toml", "gone")]);
    dir.add(
        "3-server.toml",
        "name = \"Server\"\nurl = \"gopher://host\"\n",
    );
    let (view, cx) = open(&dir, Page::Computer, cx);
    let problems = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let all = this.own.files.all();
            all.map(|item| this.place_problem(item)).collect::<Vec<_>>()
        })
    };
    wait(cx, |cx| problems(cx).iter().flatten().count() == 2);
    assert_eq!(problems(cx)[0], None);
    // A click on the unknown one does nothing, and it can still be removed by hand.
    click(cx, "own 3-server.toml");
    assert_eq!(
        view.read_with(cx, |this, _| this.page.clone()),
        Page::Computer
    );
    assert!(dir.sidebar().join("3-server.toml").exists());

    // The drive is back.
    fs::create_dir_all(dir.place("gone")).unwrap();
    view.update(cx, |this, cx| this.load_sidebar(cx));
    wait(cx, |cx| problems(cx).iter().flatten().count() == 1);
}

#[gpui::test]
fn a_silent_drive_is_asked_once_and_faded(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "one")]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    wait(cx, |cx| {
        view.read_with(cx, |this, _| this.own.asked.is_empty())
    });
    let path = dir.place("one");
    // As if the thread of an earlier look still waits.
    view.update(cx, |this, cx| {
        this.own.reach.clear();
        this.own.asked.insert(path.clone());
        this.load_sidebar(cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.own.reach.is_empty()));
    // Another folder starts the clock.
    dir.add("2-b.toml", &crate::testing::whole("path = \"/\"\n"));
    view.update(cx, |this, cx| this.load_sidebar(cx));
    cx.run_until_parked();
    cx.executor().advance_clock(PATIENCE);
    cx.run_until_parked();
    let reach = view.read_with(cx, |this, _| this.own.reach.get(&path).copied());
    assert_eq!(reach, Some(Reach::Silent));
}

#[gpui::test]
fn adds_at_an_index_and_only_once(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("300-W/1-b.toml", "two"), ("300-W/2-c.toml", "three")]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    let one = dir.place("one");
    view.update(cx, |this, cx| {
        this.add_to_sidebar(&one, Some("300-W"), 1, cx);
        this.add_to_sidebar(&one, Some("300-W"), 0, cx);
        assert!(this.problem.is_some());
        this.add_to_sidebar(&one, None, 7, cx);
    });
    assert_eq!(
        shown(&view, cx),
        ["- one", "personal", "disks", "W", "- b", "- one", "- c"]
    );
}

#[gpui::test]
fn edits_everything_on_the_settings_page(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "one"), ("300-W/1-b.toml", "two")]);
    let (view, cx) = open(&dir, Page::Settings, cx);
    click(cx, "category Sidebar");
    click(cx, "button Add category");
    click(cx, "own save");
    // It needs a name.
    assert!(cx.debug_bounds("own form").is_some());
    cx.simulate_input("New");
    click(cx, "own icon");
    click(cx, "own icon Music");
    click(cx, "own save");
    assert_eq!(shown(&view, cx)[5..], ["New"]);
    let text = fs::read_to_string(dir.sidebar().join("310-New/category.toml")).unwrap();
    assert_eq!(text, "icon = \"music\"\n");

    // Up and down goes through the categories and keeps the focus.
    click(cx, "down entry 1-a.toml");
    assert_eq!(shown(&view, cx)[..4], ["personal", "disks", "W", "- a"]);
    press(cx, "enter");
    press(cx, "enter");
    assert_eq!(shown(&view, cx)[2..], ["W", "- b", "New", "- a"]);
    click(cx, "up category/310-New");
    assert_eq!(shown(&view, cx)[2..], ["New", "- a", "W", "- b"]);

    click(cx, "edit entry 300-W/1-b.toml");
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-a"));
    cx.simulate_input("Better");
    click(cx, "own color blue");
    click(cx, "field own path");
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-a"));
    cx.simulate_input("nope");
    click(cx, "own save");
    assert!(cx.debug_bounds("own form").is_some());
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-a"));
    cx.simulate_input("~");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let text = fs::read_to_string(dir.sidebar().join("300-W/1-b.toml")).unwrap();
    assert_eq!(text, "path = \"~\"\nname = \"Better\"\ncolor = \"blue\"\n");

    click(cx, "remove entry 300-W/1-b.toml");
    click(cx, "button Keep");
    click(cx, "remove entry 300-W/1-b.toml");
    click(cx, "button Remove");
    assert_eq!(shown(&view, cx).last().unwrap(), "W");
    // Nothing of this waits for the Save button.
    assert!(!view.read_with(cx, |this, _| this.has_unsaved_settings()));
}

#[gpui::test]
fn hand_edits_reach_an_open_form(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "one")]);
    let (view, cx) = open(&dir, Page::Settings, cx);
    click(cx, "category Sidebar");
    click(cx, "entry 1-a.toml");
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-a"));
    cx.simulate_input("Mine");
    dir.add(
        "1-a.toml",
        &crate::testing::whole("name = \"By hand\"\npath = \"/\"\n"),
    );
    // The first try only says that there is something new.
    click(cx, "own save");
    assert!(cx.debug_bounds("own form").is_some());
    assert_eq!(shown(&view, cx)[0], "- By hand");
    click(cx, "own save");
    assert_eq!(shown(&view, cx)[0], "- Mine");

    click(cx, "entry 1-a.toml");
    fs::remove_file(dir.sidebar().join("1-a.toml")).unwrap();
    view.update(cx, |this, cx| this.load_sidebar(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("own form").is_none());
    assert_eq!(shown(&view, cx), ["personal", "disks"]);
}

#[gpui::test]
fn fits_into_a_narrow_window(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("300-W/1-b.toml", "two")]);
    let (_, cx) = open(&dir, Page::Settings, cx);
    cx.simulate_resize(size(px(640.), px(1600.)));
    cx.run_until_parked();
    click(cx, "category Sidebar");
    click(cx, "entry 300-W/1-b.toml");
    for name in [
        "own save",
        "own color yellow",
        "remove entry 300-W/1-b.toml",
        "button Browse",
    ] {
        assert!(at(cx, name).right() < px(632.), "{name} is cut off");
    }

    // The form scrolls into view.
    click(cx, "own cancel");
    cx.simulate_resize(size(px(640.), px(760.)));
    cx.run_until_parked();
    click(cx, "entry 300-W/1-b.toml");
    let (row, save) = (at(cx, "entry 300-W/1-b.toml"), at(cx, "own save"));
    assert!(row.top() > px(170.) && save.bottom() < px(690.));
}

#[gpui::test]
fn offers_only_new_drives(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "one")]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    view.update(cx, |this, cx| {
        let disk = |name: &str, path| Disk {
            name: name.into(),
            path,
            total: 2,
            free: 1,
            removable: true,
        };
        this.disks = vec![disk("One", dir.place("one")), disk("Two", dir.place("two"))];
        cx.notify();
    });
    cx.run_until_parked();
    right_click(cx, point(px(60.), px(1500.)));
    click(cx, "menu New");
    click(cx, "menu Drive");
    assert!(cx.debug_bounds("menu One").is_none());
    click(cx, "menu Two");
    assert_eq!(shown(&view, cx), ["- a", "- Two", "personal", "disks"]);
    let text = fs::read_to_string(dir.sidebar().join("10-two.toml")).unwrap();
    assert!(text.contains("icon = \"usb\""));
}

#[gpui::test]
fn moves_and_removes_by_menu(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "one"), ("300-W/1-b.toml", "two")]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    let title = at(cx, "section category/300-W").center();
    right_click(cx, title);
    click(cx, "menu Move up");
    assert_eq!(shown(&view, cx), ["- a", "personal", "W", "- b", "disks"]);
    let row = at(cx, "own 1-a.toml").center();
    right_click(cx, row);
    click(cx, "menu Move to category");
    click(cx, "menu W");
    assert_eq!(shown(&view, cx), ["personal", "W", "- b", "- a", "disks"]);
    let file = view.read_with(cx, |this, _| {
        this.own.files.categories[0].items[1].file.clone()
    });
    let name: &'static str = format!("own {}", crate::testing::slashes(file)).leak();
    let row = at(cx, name).center();
    right_click(cx, row);
    click(cx, "menu Remove from sidebar");
    assert_eq!(shown(&view, cx), ["personal", "W", "- b", "disks"]);
    assert!(dir.place("one").is_dir());
}

#[gpui::test]
fn adds_folders_from_the_file_menu(cx: &mut TestAppContext) {
    let dir = Dir::new(&[]);
    fs::write(dir.place("file"), "").unwrap();
    let (view, cx) = open(&dir, Page::Folder(dir.place("")), cx);
    wait(cx, |cx| cx.debug_bounds("row 0").is_some());
    let row = at(cx, "row 0").center();
    right_click(cx, row);
    click(cx, "menu Add to sidebar");
    wait(cx, |cx| shown(&view, cx).len() == 3);
    assert_eq!(shown(&view, cx)[0], "- one");
    // Files are left out.
    let paths = vec![dir.place("file"), dir.place("two")];
    view.update(cx, |this, cx| this.add_folders(paths, cx));
    wait(cx, |cx| shown(&view, cx).len() == 4);
    assert_eq!(shown(&view, cx)[1], "- two");
}

#[gpui::test]
fn clouds_have_a_section_when_there_are_any(cx: &mut TestAppContext) {
    let dir = Dir::new(&[("1-a.toml", "two")]);
    let (view, cx) = open(&dir, Page::Computer, cx);
    assert!(cx.debug_bounds("section clouds").is_none());
    let path = dir.place("one");
    view.update(cx, |this, cx| {
        this.clouds = vec![crate::places::Place {
            name: "Nextcloud".into(),
            path: path.clone(),
            icon: Icon::Nextcloud,
        }];
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), ["- a", "personal", "clouds", "disks"]);
    assert!(cx.debug_bounds("folder Nextcloud").is_some());
    click(cx, "side Nextcloud");
    view.read_with(cx, |this, _| {
        assert!(this.page == Page::Folder(path.clone()))
    });

    // In the sidebar by hand, it keeps its name and logo.
    view.update(cx, |this, cx| this.add_to_sidebar(&path, None, 9, cx));
    cx.run_until_parked();
    assert_eq!(shown(&view, cx)[1], "- Nextcloud");
    let icon = view.read_with(cx, |this, _| this.place_icon(&this.own.files.items[1]));
    assert_eq!(icon, Icon::Nextcloud);

    // The order of the sections is kept.
    view.update(cx, |this, cx| this.move_section("clouds", "personal", cx));
    cx.run_until_parked();
    assert_eq!(shown(&view, cx)[2..], ["clouds", "personal", "disks"]);
}

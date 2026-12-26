// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Clicks and keys in a test window.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

use super::view::crumbs;
use super::*;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("usrfm-ui-{}-{count}", std::process::id()));
        fs::create_dir_all(root.join("files/sub/deep")).unwrap();
        fs::write(root.join("files/a.txt"), "a").unwrap();
        fs::write(root.join("files/.secret"), "s").unwrap();
        Self(root)
    }

    fn page(&self, path: &str) -> Page {
        Page::Folder(self.0.join("files").join(path))
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open<'a>(
    files: &Files,
    page: Page,
    cx: &'a mut TestAppContext,
) -> (Entity<Explorer>, &'a mut VisualTestContext) {
    // Reading real folders happens outside the test scheduler.
    cx.executor().allow_parking();
    cx.update(|cx| {
        cx.bind_keys(keys());
        cx.bind_keys(crate::input::keys());
        cx.bind_keys(crate::menu::keys());
    });
    let paths = Paths {
        settings: files.0.join("config/settings.toml"),
        context_menu: files.0.join("config/context-menu"),
        state: files.0.join("state/state.db"),
        cache: files.0.join("cache"),
    };
    let (view, cx) =
        cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn names(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let name = |&ix: &usize| this.entries[ix].name.to_string_lossy().into_owned();
        this.shown.iter().map(name).collect()
    })
}

fn page(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> Page {
    view.read_with(cx, |this, _| this.page.clone())
}

#[gpui::test]
fn walks_through_folders(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), files.page("sub"));
    assert_eq!(names(&view, cx), ["deep"]);

    click(cx, "back");
    assert_eq!(page(&view, cx), files.page(""));
    click(cx, "forward");
    assert_eq!(page(&view, cx), files.page("sub"));
    cx.simulate_keystrokes("alt-up");
    cx.run_until_parked();
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
}

#[gpui::test]
fn click_selects_and_hidden_files_toggle(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    click(cx, "row 1");
    let selected = |view: &Entity<Explorer>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.selected_entry().map(|e| e.name.clone()))
    };
    assert_eq!(selected(&view, cx), Some("a.txt".into()));

    click(cx, "hidden");
    assert_eq!(names(&view, cx), ["sub", ".secret", "a.txt"]);
    // The same file stays selected at its new place.
    assert_eq!(selected(&view, cx), Some("a.txt".into()));
    let saved = settings::load(&files.0.join("config/settings.toml")).unwrap();
    assert!(saved.show_hidden);
}

#[gpui::test]
fn missing_folder_shows_an_error(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page("nope"), cx);
    view.read_with(cx, |this, _| {
        assert!(this.error.is_some() && this.recent.is_empty());
    });
}

#[gpui::test]
fn changes_icon_settings_with_the_mouse(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Computer, cx);
    let saved = || {
        settings::load(&files.0.join("config/settings.toml"))
            .unwrap()
            .icons
    };
    click(cx, "settings");
    assert_eq!(page(&view, cx), Page::Settings);

    // Bold Phosphor has no thickness or fill, duotone has a fill.
    assert!(cx.debug_bounds("Thickness").is_none() && cx.debug_bounds("Fill strength").is_none());
    click(cx, "button Duotone");
    assert_eq!(saved().style, "Duotone");
    assert!(cx.debug_bounds("Fill strength").is_some());

    // The button opens and closes the menu.
    click(cx, "pack menu");
    assert!(cx.debug_bounds("pack lucide").is_some());
    click(cx, "pack menu");
    assert!(!view.read_with(cx, |this, _| this.menu_open));
    click(cx, "pack menu");
    click(cx, "pack lucide");
    assert_eq!(saved().pack, "lucide");

    // Drag to the far end, past the edge of the track.
    let track = cx
        .debug_bounds("Thickness")
        .expect("lucide is drawn with lines");
    let none = Modifiers::default();
    cx.simulate_mouse_down(track.center(), MouseButton::Left, none);
    let end = point(track.right() + px(40.), track.center().y);
    cx.simulate_mouse_move(end, Some(MouseButton::Left), none);
    cx.simulate_mouse_up(end, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(saved().thickness, Some(settings::THICKNESS.1));
    click(cx, "button Reset to original");
    assert_eq!(saved().thickness, None);
}

#[gpui::test]
fn remembers_recent_folders_only_when_allowed(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page("sub"), cx);
    let recent = |view: &Entity<Explorer>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.recent.len())
    };
    assert_eq!(recent(&view, cx), 1);
    click(cx, "settings");
    click(cx, "button Clear");
    assert_eq!(recent(&view, cx), 0);
    click(cx, "recent");
    click(cx, "back");
    assert_eq!(recent(&view, cx), 0);
}

#[gpui::test]
fn broken_settings_file_is_not_overwritten(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.0.join("config/settings.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "show_hidden = tru").unwrap();
    let (view, cx) = open(&files, files.page(""), cx);
    click(cx, "hidden");
    assert!(view.read_with(cx, |this, _| this.settings_error.is_some()));
    assert_eq!(fs::read_to_string(&path).unwrap(), "show_hidden = tru");
}

#[test]
fn path_bar_starts_at_home() {
    let names = |dir: &str| -> Vec<String> {
        let crumbs = crumbs(Path::new(dir), Some(Path::new("/home/me")));
        crumbs
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect()
    };
    assert_eq!(names("/home/me/a/b"), ["Home", "a", "b"]);
    assert_eq!(names("/etc/ssh"), ["/", "etc", "ssh"]);
    assert_eq!(names("/"), ["/"]);
}

fn many(count: usize) -> Files {
    let files = Files::new();
    for ix in 0..count {
        fs::write(
            files.0.join(format!("files/b{ix:03}.txt")),
            vec![0; count - ix],
        )
        .unwrap();
    }
    files
}

fn selected(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> Vec<usize> {
    view.read_with(cx, |this, _| this.selected.iter().copied().collect())
}

fn drag(cx: &mut VisualTestContext, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
    let none = Modifiers::default();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    let middle = point((from.x + to.x) / 2., (from.y + to.y) / 2.);
    cx.simulate_mouse_move(middle, Some(MouseButton::Left), none);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), none);
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
}

fn saved(files: &Files) -> Settings {
    settings::load(&files.0.join("config/settings.toml")).unwrap()
}

#[gpui::test]
fn selects_with_a_box_and_modifiers(cx: &mut TestAppContext) {
    let files = many(6);
    let (view, cx) = open(&files, files.page(""), cx);
    let row = |cx: &mut VisualTestContext, name| cx.debug_bounds(name).unwrap();
    let last = row(cx, "row 7");
    let start = point(last.right() - px(30.), last.bottom() + px(30.));
    let end = row(cx, "row 5").center();
    drag(cx, start, end);
    assert_eq!(selected(&view, cx), [5, 6, 7]);

    let first = row(cx, "row 0").center();
    let control = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(first, control);
    assert_eq!(selected(&view, cx), [0, 5, 6, 7]);
    let second = row(cx, "row 2").center();
    cx.simulate_click(second, Modifiers::shift());
    assert_eq!(selected(&view, cx), [0, 1, 2]);
    cx.simulate_keystrokes("shift-down");
    assert_eq!(selected(&view, cx), [0, 1, 2, 3]);
    // The free space below the rows clears the selection.
    cx.simulate_click(start, Modifiers::default());
    assert_eq!(selected(&view, cx), [0_usize; 0]);
    cx.simulate_keystrokes("ctrl-a");
    assert_eq!(selected(&view, cx).len(), 8);
}

#[gpui::test]
fn columns_change_size_and_order(cx: &mut TestAppContext) {
    let files = many(3);
    let (view, cx) = open(&files, files.page(""), cx);
    let width = |cx: &mut VisualTestContext| {
        let edges = ["edge Size", "edge Modified"].map(|n| cx.debug_bounds(n).unwrap().center().x);
        edges[1] - edges[0]
    };
    let before = width(cx);
    let edge = cx.debug_bounds("edge Modified").unwrap().center();
    drag(cx, edge, point(edge.x + px(40.), edge.y));
    assert_eq!(width(cx), before + px(40.));
    assert!(!saved(&files).columns.widths.is_empty());

    click(cx, "column Size");
    assert_eq!(
        names(&view, cx),
        ["sub", "a.txt", "b002.txt", "b001.txt", "b000.txt"]
    );
    click(cx, "column Size");
    assert_eq!(names(&view, cx)[1], "b000.txt");
    assert!(saved(&files).columns.descending);
}

#[gpui::test]
fn address_opens_folders_and_files(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    let editing = |view: &Entity<Explorer>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.address.is_some())
    };
    click(cx, "address");
    assert!(editing(&view, cx));
    cx.simulate_input("nope");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        editing(&view, cx),
        "a missing path stays open for correcting"
    );
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("sub/deep");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), files.page("sub/deep"));

    cx.simulate_keystrokes("ctrl-l");
    cx.simulate_input(&files.0.join("files/a.txt").to_string_lossy());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), files.page(""));
    assert_eq!(selected(&view, cx), [1]);

    click(cx, "copy path");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.unwrap(), files.0.join("files").to_string_lossy());
    click(cx, "settings");
    click(cx, "copy path");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert!(copied.unwrap().ends_with("settings.toml"));
}

#[gpui::test]
fn sidebar_sections_collapse_and_move(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Computer, cx);
    click(cx, "section personal");
    assert_eq!(saved(&files).sidebar.collapsed, ["personal"]);
    click(cx, "section personal");
    assert!(saved(&files).sidebar.collapsed.is_empty());
    view.update(cx, |this, cx| this.move_section("disks", "personal", cx));
    assert_eq!(saved(&files).sidebar.sections, ["disks", "personal"]);
}

#[gpui::test]
fn views_show_the_same_files(cx: &mut TestAppContext) {
    let files = many(40);
    let (view, cx) = open(&files, files.page(""), cx);
    for name in ["view List", "view Grid", "view Gallery", "view Details"] {
        click(cx, name);
        cx.simulate_keystrokes("home right right");
        cx.run_until_parked();
        assert_eq!(selected(&view, cx), [2], "{name}");
        assert!(cx.debug_bounds("row 2").is_some(), "{name}");
    }
    assert_eq!(saved(&files).view, View::Details);
    click(cx, "view Grid");
    let columns = view.read_with(cx, |this, _| this.cells().columns);
    assert!(columns > 2);
    cx.simulate_keystrokes("home down");
    assert_eq!(selected(&view, cx), [columns]);
}

#[gpui::test]
fn right_click_opens_the_menu(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    let row = cx.debug_bounds("row 1").unwrap().center();
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), [1]);
    assert!(view.read_with(cx, |this, _| this.menu.is_some()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |this, _| this.menu.is_none()));
    // The standard entries are there as files to change.
    assert!(
        files
            .0
            .join("config/context-menu")
            .read_dir()
            .unwrap()
            .count()
            > 5
    );
}

#[gpui::test]
fn adds_up_folders_when_asked(cx: &mut TestAppContext) {
    let files = Files::new();
    fs::write(files.0.join("files/sub/big"), vec![0; 5000]).unwrap();
    let (view, cx) = open(&files, files.page(""), cx);
    assert!(view.read_with(cx, |this, _| this.sizes.is_empty()));
    view.update(cx, |this, cx| {
        this.change_now(|s| s.folder_sizes = true, cx)
    });
    cx.run_until_parked();
    let size = view.read_with(cx, |this, _| this.size_of(&this.entries[this.shown[0]]));
    assert_eq!(size, Some(5000));
}

#[test]
fn typed_paths() {
    let path = |text| typed_path(text, Some(Path::new("/a/b")), Some(Path::new("/home/me")));
    assert_eq!(path("~/x"), Path::new("/home/me/x"));
    assert_eq!(path("~"), Path::new("/home/me"));
    assert_eq!(path("../c/./d"), Path::new("/a/c/d"));
    assert_eq!(path(" \"/etc/my file\" "), Path::new("/etc/my file"));
    assert_eq!(path("~other"), Path::new("/a/b/~other"));
}

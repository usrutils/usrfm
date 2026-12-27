// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Clicks and keys in a test window.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

use super::view::crumbs;
use super::*;
use crate::settings::Column;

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

fn icons(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> settings::IconSettings {
    view.read_with(cx, |this, _| this.settings.icons.clone())
}

fn unsaved(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |this, _| this.has_unsaved_settings())
}

#[gpui::test]
fn changes_icon_settings_with_the_mouse(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.0.join("config/settings.toml");
    let (view, cx) = open(&files, Page::Computer, cx);
    click(cx, "settings");
    assert_eq!(page(&view, cx), Page::Settings);
    click(cx, "category Icons");

    // Bold Phosphor has no thickness or fill, duotone has a fill.
    assert!(cx.debug_bounds("Thickness").is_none() && cx.debug_bounds("Fill strength").is_none());
    click(cx, "button Duotone");
    assert_eq!(icons(&view, cx).style, "Duotone");
    assert!(cx.debug_bounds("Fill strength").is_some());

    // The button opens and closes the menu.
    click(cx, "pack menu");
    assert!(cx.debug_bounds("pack hugeicons").is_some());
    click(cx, "pack menu");
    assert!(!view.read_with(cx, |this, _| this.menu_open));
    click(cx, "pack menu");
    click(cx, "pack hugeicons");
    assert!(cx.debug_bounds("pack hugeicons").is_none());
    assert_eq!(icons(&view, cx).pack, "hugeicons");

    // Drag to the far end, past the edge of the track.
    let track = cx
        .debug_bounds("Thickness")
        .expect("Hugeicons is drawn with lines");
    let none = Modifiers::default();
    cx.simulate_mouse_down(track.center(), MouseButton::Left, none);
    let end = point(track.right() + px(40.), track.center().y);
    cx.simulate_mouse_move(end, Some(MouseButton::Left), none);
    cx.simulate_mouse_up(end, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(icons(&view, cx).thickness, Some(settings::THICKNESS.1));

    // Nothing is written before Save.
    assert!(unsaved(&view, cx) && !path.exists());
    click(cx, "button Save");
    assert!(!unsaved(&view, cx));
    assert_eq!(settings::load(&path).unwrap().icons, icons(&view, cx));

    click(cx, "button Reset to original");
    assert_eq!(icons(&view, cx).thickness, None);
    assert!(settings::load(&path).unwrap().icons.thickness.is_some());
}

#[gpui::test]
fn discard_goes_back_to_the_file(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.0.join("config/settings.toml");
    let (view, cx) = open(&files, Page::Settings, cx);
    // Both buttons are off without changes.
    click(cx, "button Save");
    assert!(!path.exists());

    click(cx, "category Icons");
    click(cx, "button Thin");
    click(cx, "category Files");
    click(cx, "folder sizes");
    click(cx, "show hidden");
    assert!(view.read_with(cx, |this, _| this.settings.folder_sizes));
    click(cx, "button Discard");
    assert!(!unsaved(&view, cx) && !path.exists());
    assert_eq!(
        view.read_with(cx, |this, _| this.settings.clone()),
        Settings::default()
    );
}

#[gpui::test]
fn settings_work_with_the_keyboard(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.0.join("config/settings.toml");
    let save = if cfg!(target_os = "macos") {
        "cmd-s"
    } else {
        "ctrl-s"
    };
    let (view, cx) = open(&files, Page::Settings, cx);
    click(cx, "category Icons");
    // A click on the slider also focuses it.
    click(cx, "Size");
    let size = icons(&view, cx).size;
    cx.simulate_keystrokes("right right left");
    assert_eq!(icons(&view, cx).size, size + 1.);
    assert!(!path.exists());
    cx.simulate_keystrokes(save);
    assert_eq!(settings::load(&path).unwrap().icons.size, size + 1.);

    // The focused slider is gone on another page, but keys still work there.
    click(cx, "side My PC");
    cx.simulate_keystrokes("alt-left");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), Page::Settings);

    // The third stop is the third category.
    cx.simulate_keystrokes("tab tab tab");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("show hidden").is_some());
}

fn shown_settings(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> Settings {
    view.read_with(cx, |this, _| this.settings.clone())
}

#[gpui::test]
fn text_fields_change_the_settings_while_typing(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    let accent = |cx: &mut VisualTestContext| shown_settings(&view, cx).appearance.accent;
    click(cx, "field accent");
    cx.simulate_input("#0D7dd4");
    assert_eq!(accent(cx).as_deref(), Some("#0d7dd4"));
    // Half a color changes nothing.
    cx.simulate_keystrokes("backspace");
    assert_eq!(accent(cx).as_deref(), Some("#0d7dd4"));
    // A click on a color also changes the text, so typing goes on from there.
    click(cx, "accent Violet");
    click(cx, "field accent");
    cx.simulate_keystrokes("end backspace");
    cx.simulate_input("4");
    assert_eq!(accent(cx).as_deref(), Some("#8b61e4"));
    click(cx, "button Discard");
    assert_eq!(accent(cx), None);

    click(cx, "category Opening files");
    click(cx, "field terminal");
    cx.simulate_input("foot -e");
    assert_eq!(shown_settings(&view, cx).open.terminal, ["foot", "-e"]);
    click(cx, "button Discard");
    click(cx, "field terminal");
    cx.simulate_input("kitty");
    assert_eq!(shown_settings(&view, cx).open.terminal, ["kitty"]);
}

#[gpui::test]
fn adds_and_removes_programs(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    let programs = |cx: &mut VisualTestContext| {
        let programs = shown_settings(&view, cx).open.programs;
        programs.into_keys().collect::<Vec<_>>()
    };
    click(cx, "category Opening files");
    click(cx, "field extensions");
    cx.simulate_input("png, .JPG");
    click(cx, "button Add");
    assert!(programs(cx).is_empty());
    click(cx, "program new");
    // The second entry of the list, after "Choose a file…".
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    click(cx, "field program");
    cx.simulate_input("gimp");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(programs(cx), ["jpg", "png"]);
    click(cx, "remove jpg");
    assert_eq!(programs(cx), ["png"]);
}

#[gpui::test]
fn hides_and_moves_parts_of_the_sidebar(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    let place = |name: &'static str| Place {
        name: name.into(),
        path: PathBuf::from(format!("/{name}")),
        icon: crate::icon::Icon::Folder,
    };
    view.update(cx, |this, _| {
        this.folders = ["a", "b", "c"].map(place).into()
    });
    click(cx, "category Sidebar");
    click(cx, "down /a");
    click(cx, "down /a");
    // It is last now, so the button is off.
    click(cx, "down /a");
    click(cx, "up /c");
    click(cx, "down personal");
    click(cx, "show /b");
    let sidebar = shown_settings(&view, cx).sidebar;
    assert_eq!(sidebar.order[..3], ["/c", "/b", "/a"].map(PathBuf::from));
    assert_eq!(sidebar.sections, ["disks", "personal"]);
    assert_eq!(sidebar.hidden, ["/b"]);
    click(cx, "show /b");
    assert!(shown_settings(&view, cx).sidebar.hidden.is_empty());
}

#[gpui::test]
fn an_own_pack_starts_without_an_error(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    click(cx, "category Icons");
    click(cx, "pack menu");
    click(cx, "pack custom");
    assert_eq!(icons(&view, cx).pack, "custom");
    assert!(cx.debug_bounds("button Choose folder…").is_some());
    click(cx, "category Start");
    assert!(cx.debug_bounds("button Choose folder…").is_none());
    click(cx, "choice Chosen folder");
    assert!(cx.debug_bounds("button Choose folder…").is_some());
}

#[gpui::test]
fn copies_the_path_and_creates_the_menu_folder(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    click(cx, "category Settings file");
    click(cx, "button Copy");
    assert!(cx.debug_bounds("button Copied").is_some());
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let path = files.0.join("config/settings.toml");
    assert_eq!(copied, Some(path.display().to_string()));

    let menu = files.0.join("config/context-menu");
    click(cx, "category Right-click menu");
    // The whole menu is above the button.
    cx.simulate_resize(gpui::size(px(1200.), px(2400.)));
    cx.run_until_parked();
    click(cx, "button Open folder");
    assert!(menu.is_dir());
    assert_eq!(page(&view, cx), Page::Folder(menu));
}

#[gpui::test]
fn narrow_page_has_the_categories_on_top(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_view, cx) = open(&files, Page::Settings, cx);
    for (width, on_top) in [(720., true), (1180., false)] {
        cx.simulate_resize(gpui::size(px(width), px(600.)));
        cx.run_until_parked();
        let categories = cx.debug_bounds("category Icons").unwrap();
        let preview = cx.debug_bounds("preview").unwrap();
        assert_eq!(categories.right() > preview.left(), on_top);
        assert!(!on_top || categories.bottom() < preview.top());
        assert!(preview.right() < px(width));
    }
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
    click(cx, "category Files");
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

    click(cx, "settings");
    assert!(cx.debug_bounds("settings error").is_some());
    click(cx, "category Icons");
    click(cx, "button Thin");
    click(cx, "button Save");
    assert!(unsaved(&view, cx));
    assert_eq!(fs::read_to_string(&path).unwrap(), "show_hidden = tru");

    // Works once the typo is gone.
    fs::write(&path, "show_hidden = true").unwrap();
    click(cx, "button Save");
    assert!(cx.debug_bounds("settings error").is_none());
    assert_eq!(settings::load(&path).unwrap().icons.style, "Thin");
}

#[test]
fn path_bar_starts_at_home() {
    let home = Some((Path::new("/home/me"), "Home"));
    let names_from = |dir: &str, home| -> Vec<String> {
        let crumbs = crumbs(Path::new(dir), home);
        crumbs
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect()
    };
    let names = |dir: &str| names_from(dir, home);
    assert_eq!(names("/home/me/a/b"), ["Home", "a", "b"]);
    assert_eq!(names_from("/home/me/a", None), ["/", "home", "me", "a"]);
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
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-a"));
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
    // Only this folder is in another order.
    assert!(!saved(&files).columns.descending);
    assert_eq!(
        view.read_with(cx, |this, _| this.order),
        (Column::Size, true)
    );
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
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-a"));
    cx.simulate_input("sub/deep");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), files.page("sub/deep"));

    cx.simulate_keystrokes(&crate::testing::keys("ctrl-l"));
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
        // Right opens folders in the details view.
        let keys = if name == "view Details" {
            "home down down"
        } else {
            "home right right"
        };
        cx.simulate_keystrokes(keys);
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

#[test]
fn typed_variables() {
    let get = |name: &str| match name {
        "APPDATA" => Some(r"C:\Users\me\AppData\Roaming".to_string()),
        "HOME" => Some("/home/me".to_string()),
        _ => None,
    };
    let windows = |text| with_variables(text, true, get);
    assert_eq!(
        windows(r"%APPDATA%\usrfm"),
        r"C:\Users\me\AppData\Roaming\usrfm"
    );
    assert_eq!(windows("%NOTHING%/100%"), "%NOTHING%/100%");
    assert_eq!(windows("50%%APPDATA"), "50%%APPDATA");
    let linux = |text| with_variables(text, false, get);
    assert_eq!(linux("$HOME/a"), "/home/me/a");
    assert_eq!(linux("/x/${HOME}y$HOME"), "/x//home/mey/home/me");
    assert_eq!(linux("%HOME%/ü$"), "%HOME%/ü$");
    assert_eq!(linux("$Recycle.Bin/${HOME"), "$Recycle.Bin/${HOME");
}

#[test]
fn narrow_windows_show_fewer_folders() {
    let fit = view::crumbs_that_fit;
    assert_eq!(fit(&[1, 4, 4, 4, 4, 4, 4], 900.), 5);
    assert_eq!(fit(&[1, 4, 4, 4], 900.), 4);
    assert_eq!(fit(&[4, 4, 4], 110.), 2);
    // The open folder stays, however long its name is.
    assert_eq!(fit(&[4, 80], 60.), 1);
    assert_eq!(fit(&[4], -50.), 1);
}

#[gpui::test]
fn changes_from_outside_keep_the_selection(cx: &mut TestAppContext) {
    let files = Files::new();
    let dir = files.0.join("files");
    let (view, cx) = open(&files, files.page(""), cx);
    let read = |cx: &mut VisualTestContext| {
        view.update(cx, |this, cx| this.read_quietly(cx).unwrap().detach());
        cx.run_until_parked();
    };
    click(cx, "row 1");
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
    let before = view.read_with(cx, |this, _| this.read);
    // Only looked at: nothing happens.
    fs::read(dir.join("a.txt")).unwrap();
    read(cx);
    assert_eq!(view.read_with(cx, |this, _| this.read), before);

    view.update(cx, |this, cx| this.toggle_folder(dir.join("sub"), cx));
    cx.run_until_parked();
    fs::write(dir.join("a-new.txt"), "").unwrap();
    fs::write(dir.join("sub/inside.txt"), "").unwrap();
    read(cx);
    assert_eq!(
        names(&view, cx),
        ["sub", "deep", "inside.txt", "a-new.txt", "a.txt"]
    );
    let chosen = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.selected_paths());
    assert_eq!(chosen(cx), [dir.join("a.txt")]);
    assert_eq!(view.read_with(cx, |this, _| this.cursor), Some(4));

    fs::remove_file(dir.join("a.txt")).unwrap();
    read(cx);
    assert!(chosen(cx).is_empty());
    assert_eq!(view.read_with(cx, |this, _| this.cursor), None);

    fs::remove_dir_all(&dir).unwrap();
    read(cx);
    assert!(view.read_with(cx, |this, _| this.error.is_some()));
}

#[gpui::test]
fn received_file_shows_up(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page("sub"), cx);
    cx.dispatch_action(ReceiveWormhole);
    cx.run_until_parked();
    let Page::Folder(dir) = files.page("sub") else {
        unreachable!()
    };
    let path = dir.join("received.txt");
    std::fs::write(&path, "").unwrap();
    view.update(cx, |this, cx| {
        let (panel, _) = this.wormhole.as_ref().unwrap();
        let event = crate::wormhole_panel::PanelEvent::Received(path.clone());
        panel.update(cx, |_, cx| cx.emit(event));
    });
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |this, _| this.selected_paths()), [path]);
}

#[gpui::test]
fn wormhole_dialog_keeps_the_keys(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page("sub"), cx);
    // The servers are not chosen yet, so nothing is sent.
    click(cx, "row 0");
    cx.dispatch_action(SendWormhole);
    cx.run_until_parked();
    assert!(view.read_with(cx, |this, _| this.wormhole.is_some()));
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), files.page("sub"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |this, _| this.wormhole.is_none()));
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), files.page(""));
}

#[gpui::test]
fn folders_open_in_place(cx: &mut TestAppContext) {
    let files = Files::new();
    fs::write(files.0.join("files/sub/.dot"), "").unwrap();
    fs::write(files.0.join("files/sub/deep/z.txt"), "").unwrap();
    let (view, cx) = open(&files, files.page(""), cx);
    click(cx, "arrow 0");
    assert_eq!(names(&view, cx), ["sub", "deep", "a.txt"]);
    // The arrow neither selects nor leaves the folder.
    assert_eq!(selected(&view, cx), Vec::<usize>::new());
    assert_eq!(page(&view, cx), files.page(""));
    click(cx, "arrow 1");
    assert_eq!(names(&view, cx), ["sub", "deep", "z.txt", "a.txt"]);
    let depths = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.depths.clone());
    assert_eq!(depths(cx), [0, 1, 2, 0]);

    // Reading the folder again keeps them open and finds new files.
    fs::write(files.0.join("files/sub/deep/new.txt"), "").unwrap();
    cx.simulate_keystrokes("f5");
    cx.run_until_parked();
    assert_eq!(
        names(&view, cx),
        ["sub", "deep", "new.txt", "z.txt", "a.txt"]
    );
    click(cx, "hidden");
    assert_eq!(depths(cx).len(), 7);
    click(cx, "hidden");

    // Other views only show the folder itself.
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-2"));
    cx.run_until_parked();
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-1"));
    cx.run_until_parked();
    assert_eq!(names(&view, cx).len(), 5);
    click(cx, "arrow 0");
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
}

#[gpui::test]
fn arrow_keys_walk_through_opened_folders(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    cx.simulate_keystrokes("down right");
    cx.run_until_parked();
    assert_eq!(names(&view, cx), ["sub", "deep", "a.txt"]);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), [1]);
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), [0]);
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
}

#[gpui::test]
fn columns_move_and_show_facts(cx: &mut TestAppContext) {
    use crate::settings::Column;
    let files = Files::new();
    image::RgbImage::new(4, 3)
        .save(files.0.join("files/b.png"))
        .unwrap();
    let (view, cx) = open(&files, files.page(""), cx);
    view.update(cx, |this, cx| {
        this.move_column(Column::Name, Column::Size, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        saved(&files).columns.shown,
        [Column::Size, Column::Name, Column::Modified]
    );
    let left = |cx: &mut VisualTestContext, name| cx.debug_bounds(name).unwrap().left();
    assert!(left(cx, "column Size") < left(cx, "column Name"));
    // Right of the size is the name, so only the size changes.
    let edge = cx.debug_bounds("edge Name").unwrap().center();
    drag(cx, edge, point(edge.x + px(30.), edge.y));
    assert_eq!(saved(&files).columns.width(Column::Size), 126.);
    assert_eq!(saved(&files).columns.width(Column::Modified), 152.);

    let all: Vec<_> = Column::available().collect();
    view.update(cx, |this, cx| {
        this.change_now(|settings| settings.columns.shown = all.clone(), cx);
    });
    cx.run_until_parked();
    let fact = |path: &str, column: Column, cx: &mut VisualTestContext| {
        let path = files.0.join("files").join(path);
        view.read_with(cx, |this, _| {
            let entry = this
                .entries
                .iter()
                .find(|entry| entry.path == path)
                .unwrap();
            this.fact(entry, column)
        })
    };
    assert_eq!(fact("b.png", Column::Dimensions, cx), "4 × 3");
    assert_eq!(fact("b.png", Column::Extension, cx), "png");
    assert_eq!(fact("sub", Column::Items, cx), "1");
    assert_eq!(fact("a.txt", Column::Items, cx), "");
}

#[gpui::test]
fn each_folder_keeps_its_view(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    let shown = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.view);
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-3"));
    cx.run_until_parked();
    assert_eq!(shown(cx), View::Grid);
    view.update(cx, |this, cx| this.go(files.page("sub"), cx));
    cx.run_until_parked();
    assert_eq!(shown(cx), View::Details);
    click(cx, "back");
    assert_eq!(shown(cx), View::Grid);

    view.update(cx, |this, cx| {
        this.change_now(|settings| settings.view_per_folder = false, cx);
    });
    assert_eq!(shown(cx), View::Details);
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-2"));
    cx.run_until_parked();
    assert_eq!(saved(&files).view, View::List);
    click(cx, "forward");
    assert_eq!(shown(cx), View::List);
}

#[gpui::test]
fn each_folder_keeps_its_order(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    let order = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.order);
    let (by_name, by_size) = ((Column::Name, false), (Column::Size, true));
    click(cx, "column Size");
    click(cx, "column Size");
    assert_eq!(order(cx), by_size);
    view.update(cx, |this, cx| this.go(files.page("sub"), cx));
    cx.run_until_parked();
    assert_eq!(order(cx), by_name);
    click(cx, "back");
    assert_eq!(order(cx), by_size);

    view.update(cx, |this, cx| {
        this.change_now(|settings| settings.sort_per_folder = false, cx);
    });
    assert_eq!(order(cx), by_name);
    click(cx, "column Modified");
    assert_eq!(saved(&files).columns.sort, Column::Modified);
    click(cx, "forward");
    assert_eq!(order(cx), (Column::Modified, false));
}

#[gpui::test]
fn single_icons_can_be_changed(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    click(cx, "category Icons");
    click(cx, "icon home");
    assert!(cx.debug_bounds("icon choices").is_some());
    let single = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.settings.icons.single.clone())
    };
    view.update(cx, |this, cx| {
        this.change(
            |settings| {
                let single = &mut settings.icons.single;
                single.insert("home".into(), "lucide:home".into());
            },
            cx,
        );
    });
    view.update(cx, |this, cx| this.save_settings(cx));
    cx.run_until_parked();
    assert_eq!(saved(&files).icons.single, single(cx));
    click(cx, "button Reset all icons");
    view.update(cx, |this, cx| this.save_settings(cx));
    cx.run_until_parked();
    assert!(saved(&files).icons.single.is_empty());
}

#[gpui::test]
fn my_pc_shows_pinned_folders(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Computer, cx);
    assert!(cx.debug_bounds("overview").is_some());
    assert!(cx.debug_bounds("pinned sub").is_none());
    let sub = files.0.join("files/sub");
    view.update(cx, |this, cx| this.add_to_sidebar(&sub, None, 0, cx));
    cx.run_until_parked();
    click(cx, "pinned sub");
    assert_eq!(view.read_with(cx, |this, _| this.dir()), Some(sub));
}

#[gpui::test]
fn sections_of_my_pc_can_be_hidden(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Computer, cx);
    click(cx, "hide personal");
    assert_eq!(saved(&files).computer.hidden, ["personal"]);
    assert!(cx.debug_bounds("hide personal").is_none());
    view.update(cx, |this, cx| {
        for id in view::PARTS.into_iter().filter(|id| *id != "personal") {
            this.show_part(id, false, cx);
        }
    });
    cx.run_until_parked();
    click(cx, "button Show everything");
    assert!(saved(&files).computer.hidden.is_empty());
}

#[gpui::test]
fn typing_jumps_to_a_name(cx: &mut TestAppContext) {
    let files = Files::new();
    for name in ["nano", "nemo", "notes"] {
        fs::write(files.0.join("files").join(name), "").unwrap();
    }
    let (view, cx) = open(&files, files.page(""), cx);
    assert_eq!(names(&view, cx), ["sub", "a.txt", "nano", "nemo", "notes"]);
    cx.simulate_keystrokes("down n e m");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), [3]);
    // After a break a new word starts.
    cx.executor().advance_clock(crate::typing::BREAK * 2);
    cx.run_until_parked();
    assert!(view.read_with(cx, |this, _| this.typing.text().is_empty()));
}

#[gpui::test]
fn space_belongs_to_the_name_while_typing(cx: &mut TestAppContext) {
    let files = Files::new();
    for name in ["my cat", "my dog"] {
        fs::write(files.0.join("files").join(name), "").unwrap();
    }
    let (view, cx) = open(&files, files.page(""), cx);
    let has_look = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        view.read_with(cx, |this, _| this.previews.look.is_some())
    };
    cx.simulate_keystrokes("m y space d");
    assert!(!has_look(cx));
    assert_eq!(selected(&view, cx), [3]);
    cx.executor().advance_clock(crate::typing::BREAK * 2);
    cx.simulate_keystrokes("space");
    assert!(has_look(cx));
}

#[gpui::test]
fn search_filters_and_looks_into_subfolders(cx: &mut TestAppContext) {
    let files = Files::new();
    fs::write(files.0.join("files/sub/deep/a-deep.txt"), "").unwrap();
    let (view, cx) = open(&files, files.page(""), cx);
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-f"));
    cx.run_until_parked();
    cx.simulate_input("TXT");
    cx.run_until_parked();
    assert_eq!(names(&view, cx), ["a.txt"]);
    assert_eq!(selected(&view, cx), [0]);

    click(cx, "choice Subfolders too");
    // The names are read by threads of their own.
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        if names(&view, cx).len() == 2 {
            break;
        }
    }
    let mut found = names(&view, cx);
    found.sort();
    let deep = Path::new("sub").join("deep").join("a-deep.txt");
    assert_eq!(found, ["a.txt", deep.to_str().unwrap()]);

    // The bar has the place of the path and the buttons.
    assert!(cx.debug_bounds("address").is_none());
    let bar = cx.debug_bounds("search bar").unwrap();
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    assert!(bar.left() >= sidebar.right() && bar.bottom() <= sidebar.top());
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-l"));
    cx.run_until_parked();
    assert!(cx.debug_bounds("search bar").is_none());
    assert!(cx.debug_bounds("address").is_some());
    cx.simulate_keystrokes(&crate::testing::keys("escape ctrl-f"));
    cx.run_until_parked();

    // Escape shows the whole folder again and keeps the keyboard in the list.
    click(cx, "close search");
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
    assert!(view.read_with(cx, |this, _| this.search.is_none() && this.found.is_none()));
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-f"));
    cx.simulate_input("sub");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(page(&view, cx), files.page("sub"));
    assert!(view.read_with(cx, |this, _| this.search.is_none()));
}

#[gpui::test]
fn escape_leaves_the_search(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-f"));
    cx.simulate_input("nothing like this");
    cx.run_until_parked();
    assert!(names(&view, cx).is_empty());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
    // Typing goes to the list again.
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), [1]);
}

#[gpui::test]
fn about_page_has_links(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    view.update(cx, |this, cx| {
        this.settings_view.category = settings_page::Category::About;
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "link GitHub");
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/usrutils/usrfm")
    );
}

#[gpui::test]
fn file_types_get_own_names(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, Page::Settings, cx);
    view.update(cx, |this, cx| {
        this.settings_view.category = settings_page::Category::Files;
        cx.notify();
    });
    // High enough to show the whole page.
    cx.simulate_resize(gpui::size(px(1200.), px(1800.)));
    cx.run_until_parked();
    click(cx, "field type extensions");
    cx.simulate_input("xyz, .ABC");
    click(cx, "field type name");
    cx.simulate_input("My notes");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let names = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.settings.types.names.clone())
    };
    assert_eq!(names(cx)["abc"], "My notes");
    click(cx, "remove type abc");
    assert_eq!(names(cx).into_keys().collect::<Vec<_>>(), ["xyz"]);
}

/// The pages of all tabs, and which one is open.
fn tabs(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> (Vec<Page>, usize) {
    view.read_with(cx, |this, _| this.tab_pages())
}

fn middle_click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_mouse_down(bounds.center(), MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(bounds.center(), MouseButton::Middle, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn a_middle_click_opens_and_closes_tabs(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    assert!(cx.debug_bounds("tab 0").is_none());
    // Files do not open in a tab, and folders open behind the open one.
    middle_click(cx, "row 1");
    assert_eq!(tabs(&view, cx).0.len(), 1);
    middle_click(cx, "row 0");
    middle_click(cx, "up");
    let above = Page::Folder(files.0.clone());
    let all = vec![files.page(""), files.page("sub"), above.clone()];
    assert_eq!(tabs(&view, cx), (all, 0));
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);

    click(cx, "tab 1");
    assert_eq!(page(&view, cx), files.page("sub"));
    assert_eq!(names(&view, cx), ["deep"]);
    middle_click(cx, "tab 0");
    assert_eq!(tabs(&view, cx), (vec![files.page("sub"), above.clone()], 0));
    click(cx, "close tab 0");
    assert_eq!(tabs(&view, cx), (vec![above], 0));
    assert!(cx.debug_bounds("tab 0").is_none());
}

#[gpui::test]
fn every_tab_keeps_its_place(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-up down down");
    let selected = |view: &Entity<Explorer>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| (this.selected_paths(), this.back.len()))
    };
    let before = selected(&view, cx);
    assert_eq!(before.1, 2);

    cx.simulate_keystrokes(&crate::testing::keys("ctrl-t"));
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), (vec![], 0));
    cx.simulate_keystrokes(&crate::testing::keys("alt-home ctrl-shift-tab"));
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), before);
    // What changed in the meantime is there, and the selection is still the same file.
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-tab"));
    cx.run_until_parked();
    assert_eq!(page(&view, cx), Page::Computer);
    fs::write(files.0.join("files/Z.txt"), "").unwrap();
    fs::write(files.0.join("files/0.txt"), "").unwrap();
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-tab"));
    cx.run_until_parked();
    assert_eq!(names(&view, cx), ["sub", "0.txt", "a.txt", "Z.txt"]);
    assert_eq!(selected(&view, cx), before);

    // A closed tab comes back at its place, with its history.
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-w"));
    cx.run_until_parked();
    assert_eq!(tabs(&view, cx), (vec![Page::Computer], 0));
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-shift-t"));
    cx.run_until_parked();
    assert_eq!(tabs(&view, cx), (vec![files.page(""), Page::Computer], 0));
    assert_eq!(selected(&view, cx), before);
}

#[gpui::test]
fn tabs_can_be_dragged(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, files.page(""), cx);
    middle_click(cx, "row 0");
    let from = cx.debug_bounds("tab 0").unwrap().center();
    let to = cx.debug_bounds("tab 1").unwrap().center();
    let none = Modifiers::default();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(20.), px(0.)), Some(MouseButton::Left), none);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), none);
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(
        tabs(&view, cx),
        (vec![files.page("sub"), files.page("")], 1)
    );
    assert_eq!(names(&view, cx), ["sub", "a.txt"]);
}

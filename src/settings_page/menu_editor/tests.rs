// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Clicks and keys in the menu editor.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

use super::*;
use crate::explorer::{Explorer, Page};
use crate::paths::Paths;

/// A config folder with a small menu, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("usrfm-editor-{}-{count}", std::process::id());
        let files = Self(std::env::temp_dir().join(name));
        fs::create_dir_all(files.0.join("files")).unwrap();
        files.add(
            "10-a.toml",
            "# Mine\nname = \"First\"\ncommand = [\"true\"]\n",
        );
        files.add("20-b.toml", "name = \"Second\"\naction = \"refresh\"\n");
        files.add(
            "30-Sub/10-c.toml",
            "name = \"Third\"\naction = \"refresh\"\n",
        );
        // Newer than usrfm, so no standard entries are added.
        files.add(".version", "999");
        files
    }

    fn add(&self, name: &str, text: &str) {
        let path = self.menu(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn menu(&self, name: &str) -> PathBuf {
        self.0.join("config/context-menu").join(name)
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.menu(name)).unwrap()
    }

    fn names(&self, dir: &str) -> Vec<String> {
        let read = fs::read_dir(self.menu(dir)).unwrap();
        let mut names: Vec<_> = read
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != ".version")
            .collect();
        names.sort();
        names
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

type Test<'a> = (Entity<Explorer>, &'a mut VisualTestContext);

/// Opens the editor in a window that shows all of it.
fn open<'a>(files: &Files, cx: &'a mut TestAppContext) -> Test<'a> {
    cx.executor().allow_parking();
    let paths = Paths {
        settings: files.0.join("config/settings.toml"),
        context_menu: files.menu(""),
        state: files.0.join("state.db"),
        cache: files.0.join("cache"),
    };
    let page = Page::Settings;
    let (view, cx) =
        cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
    cx.simulate_resize(size(px(1240.), px(1600.)));
    cx.run_until_parked();
    click(cx, "category Right-click menu");
    (view, cx)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn is_drawn(cx: &mut VisualTestContext, name: &'static str) -> bool {
    cx.debug_bounds(name).is_some()
}

fn retype(cx: &mut VisualTestContext, field: &'static str, text: &str) {
    click(cx, field);
    let all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    cx.simulate_keystrokes(all);
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// Like coming back from another window.
fn reload(view: &Entity<Explorer>, cx: &mut VisualTestContext) {
    view.update(cx, |this, cx| this.load_menu(cx));
    cx.run_until_parked();
}

/// Presses and releases a key, like a button needs it.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui::test]
fn adds_an_entry_that_the_menu_shows(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(cx, "button Add entry");
    // Nothing is written while something is missing.
    click(cx, "menu save");
    assert_eq!(files.names("").len(), 3);
    // The empty name got the focus.
    cx.simulate_input("Resize");
    retype(cx, "field menu command", "magick --all={paths}");
    click(cx, "menu save");
    assert_eq!(files.names("").len(), 3);
    retype(cx, "field menu command", "magick \"a b\" {paths}");
    click(cx, "menu icon");
    click(cx, "menu icon pictures");
    click(cx, "choice Files");
    retype(cx, "field menu types", "png, .JPG");
    click(cx, "menu save");
    assert!(!is_drawn(cx, "menu form"));
    assert_eq!(
        files.text("40-resize.toml"),
        "name = \"Resize\"\ncommand = [\"magick\", \"a b\", \"{paths}\"]\nicon = \"pictures\"\n\
         show_for = \"files\"\nextensions = [\"png\", \"jpg\"]\n"
    );
    assert!(is_drawn(cx, "item 40-resize.toml"));
    // The settings have nothing to save.
    assert!(!view.read_with(cx, |this, _| this.has_unsaved_settings()));

    // The real menu, in a folder without a selection.
    click(cx, "button Add entry");
    click(cx, "choice Built-in action");
    click(cx, "action copy-name");
    click(cx, "menu save");
    assert!(
        files
            .text("50-copy-name.toml")
            .contains("name = \"Copy name\"\naction = \"copy-name\"\nicon = \"copy\"")
    );
    let folder = Page::Folder(files.0.join("files"));
    view.update(cx, |this, cx| this.go(folder, cx));
    cx.run_until_parked();
    let at = point(px(700.), px(700.));
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    assert!(is_drawn(cx, "menu Copy name") && is_drawn(cx, "menu First"));
    assert!(!is_drawn(cx, "menu Resize"));
}

#[gpui::test]
fn edits_an_entry_and_keeps_its_comments(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = open(&files, cx);
    click(cx, "item 10-a.toml");
    retype(cx, "field menu name", "Changed");
    // Another row does not throw the change away.
    click(cx, "item 20-b.toml");
    cx.simulate_keystrokes("enter");
    assert!(files.text("10-a.toml").contains("First"));
    click(cx, "field menu name");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        files.text("10-a.toml"),
        "# Mine\nname = \"Changed\"\ncommand = [\"true\"]\n"
    );
    assert!(!is_drawn(cx, "menu form"));
    // Escape closes a form without changes.
    click(cx, "edit 20-b.toml");
    assert!(is_drawn(cx, "menu form"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_drawn(cx, "menu form"));
}

#[gpui::test]
fn moves_with_buttons_through_submenus(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = open(&files, cx);
    click(cx, "move down 10-a.toml");
    assert_eq!(files.names(""), ["20-b.toml", "25-a.toml", "30-Sub"]);
    click(cx, "move down 25-a.toml");
    assert_eq!(files.names("30-Sub"), ["05-a.toml", "10-c.toml"]);
    // The button keeps the focus, so the keyboard goes on.
    press(cx, "enter");
    assert_eq!(files.names("30-Sub"), ["10-c.toml", "20-a.toml"]);
    press(cx, "enter");
    assert_eq!(files.names(""), ["20-b.toml", "30-Sub", "40-a.toml"]);
    // A closed submenu is skipped.
    click(cx, "item 30-Sub");
    assert!(!is_drawn(cx, "item 30-Sub/10-c.toml"));
    click(cx, "toggle 30-Sub");
    assert!(is_drawn(cx, "item 30-Sub/10-c.toml"));
    press(cx, "enter");
    assert!(!is_drawn(cx, "item 30-Sub/10-c.toml"));
    click(cx, "move up 40-a.toml");
    assert_eq!(files.names(""), ["20-b.toml", "25-a.toml", "30-Sub"]);
}

#[gpui::test]
fn drags_into_a_submenu(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = open(&files, cx);
    let mut drag = |from: &'static str, to: &'static str, part: f32| {
        let none = Modifiers::default();
        let start = cx.debug_bounds(from).unwrap().center();
        let area = cx.debug_bounds(to).unwrap();
        let end = point(area.center().x, area.top() + area.size.height * part);
        cx.simulate_mouse_down(start, MouseButton::Left, none);
        cx.simulate_mouse_move(start + point(px(9.), px(9.)), Some(MouseButton::Left), none);
        cx.simulate_mouse_move(end, Some(MouseButton::Left), none);
        cx.simulate_mouse_up(end, MouseButton::Left, none);
        cx.run_until_parked();
    };
    drag("item 10-a.toml", "item 30-Sub", 0.5);
    assert_eq!(files.names("30-Sub"), ["10-c.toml", "20-a.toml"]);
    drag("item 30-Sub/10-c.toml", "item 20-b.toml", 0.1);
    assert_eq!(files.names(""), ["10-c.toml", "20-b.toml", "30-Sub"]);
    // Not into itself.
    drag("item 30-Sub", "item 30-Sub/20-a.toml", 0.9);
    assert_eq!(files.names("30-Sub"), ["20-a.toml"]);
}

#[gpui::test]
fn asks_before_removing(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = open(&files, cx);
    click(cx, "remove 30-Sub");
    assert!(is_drawn(cx, "question"));
    // Keep has the focus, so Enter is safe.
    press(cx, "enter");
    assert!(!is_drawn(cx, "question") && files.menu("30-Sub").exists());
    click(cx, "remove 30-Sub");
    click(cx, "button Remove");
    assert_eq!(files.names(""), ["10-a.toml", "20-b.toml"]);
    assert!(!is_drawn(cx, "item 30-Sub"));
}

#[gpui::test]
fn adds_and_renames_submenus(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = open(&files, cx);
    click(cx, "button Add submenu");
    cx.simulate_input("a/b");
    click(cx, "menu save");
    assert_eq!(files.names("").len(), 3);
    retype(cx, "field menu name", "Images");
    click(cx, "menu save");
    assert!(files.menu("40-Images").is_dir());
    click(cx, "add Separator 40-Images");
    click(cx, "add Entry 40-Images");
    cx.simulate_input("X");
    retype(cx, "field menu command", "x");
    // The submenu gets another name while the form is open.
    click(cx, "menu save");
    assert_eq!(files.names("40-Images"), ["10-separator.toml", "20-x.toml"]);
    click(cx, "edit 40-Images");
    retype(cx, "field menu name", "Pictures");
    click(cx, "menu save");
    assert_eq!(files.names("40-Pictures").len(), 2);
}

#[gpui::test]
fn hand_edits_win_over_an_open_form(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(cx, "item 10-a.toml");
    // Without changes in the form it just shows the new state.
    files.add("10-a.toml", "name = \"By hand\"\ncommand = [\"true\"]\n");
    reload(&view, cx);
    let name = |cx: &mut VisualTestContext| {
        let editor = view.read_with(cx, |this, _| this.settings_view.menu.clone());
        editor.read_with(cx, |editor, cx| {
            let form = editor.form.as_ref().unwrap();
            form.name.read(cx).text().to_string()
        })
    };
    assert_eq!(name(cx), "By hand");

    retype(cx, "field menu name", "Mine");
    let second = "name = \"Again\"\ncommand = [\"true\"]\n";
    files.add("10-a.toml", second);
    // Also without a reload in between.
    click(cx, "menu save");
    assert_eq!(files.text("10-a.toml"), second);
    assert!(is_drawn(cx, "outdated"));
    assert_eq!(name(cx), "Mine");
    click(cx, "button Load the new version");
    assert_eq!(name(cx), "Again");
    retype(cx, "field menu name", "Mine");
    click(cx, "menu save");
    assert!(files.text("10-a.toml").contains("Mine"));

    // A file that is gone is not created again.
    click(cx, "item 10-a.toml");
    retype(cx, "field menu name", "Other");
    fs::remove_file(files.menu("10-a.toml")).unwrap();
    reload(&view, cx);
    click(cx, "menu save");
    assert!(!files.menu("10-a.toml").exists());
}

#[gpui::test]
fn a_new_separator_is_visible_and_ready_to_move(cx: &mut TestAppContext) {
    let files = Files::new();
    for ix in 40..60 {
        files.add(&format!("{ix}-more.toml"), "action = \"refresh\"\n");
    }
    let (_, cx) = open(&files, cx);
    cx.simulate_resize(size(px(1000.), px(600.)));
    cx.run_until_parked();
    click(cx, "button Add separator");
    let line = cx.debug_bounds("item 60-separator.toml").unwrap();
    assert!(line.bottom() < px(540.), "{line:?}");
    press(cx, "enter");
    assert!(files.names("").contains(&"58-separator.toml".to_string()));
}

#[gpui::test]
fn broken_files_can_be_removed(cx: &mut TestAppContext) {
    let files = Files::new();
    files.add("5-bad.toml", "comand = [");
    let (_, cx) = open(&files, cx);
    click(cx, "item 5-bad.toml");
    assert!(is_drawn(cx, "button Open file") && !is_drawn(cx, "menu save"));
    click(cx, "remove 5-bad.toml");
    click(cx, "button Remove");
    assert_eq!(files.names("").len(), 3);
}

#[gpui::test]
fn everything_is_reachable_with_tab(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    // From the last button of the first row to the first of the second.
    click(cx, "remove 10-a.toml");
    press(cx, "escape");
    assert!(!is_drawn(cx, "question"));
    // Up and down of the next row, then its form.
    cx.simulate_keystrokes("tab tab tab");
    press(cx, "enter");
    let editor = view.read_with(cx, |this, _| this.settings_view.menu.clone());
    let path = editor.read_with(cx, |editor, _| {
        let form = editor.form.as_ref().expect("the form is open");
        form.target.path().unwrap().to_path_buf()
    });
    assert_eq!(path, Path::new("20-b.toml"));
    // Backwards from the name is the icon.
    cx.simulate_keystrokes("shift-tab");
    press(cx, "enter");
    assert!(is_drawn(cx, "menu icon folder"));
}

#[gpui::test]
fn works_in_a_narrow_window(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = open(&files, cx);
    cx.simulate_resize(size(px(640.), px(700.)));
    cx.run_until_parked();
    click(cx, "item 10-a.toml");
    for name in [
        "field menu name",
        "choice Empty space",
        "menu save",
        "remove 10-a.toml",
    ] {
        let bounds = cx.debug_bounds(name).unwrap();
        assert!(bounds.right() < px(632.), "{name} is cut off");
    }
}

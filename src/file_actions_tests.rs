// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Copy, move, rename and the rest with mouse and keys in a test window.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use gpui::{
    ClipboardItem, FileDropEvent, ModifiersChangedEvent, TestAppContext, VisualTestContext, point,
};

use super::*;
use crate::file_ops::Choice;
use crate::trash_bin;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("usrfm-actions-{}-{count}", std::process::id());
        let files = Self(std::env::temp_dir().join(name));
        fs::create_dir_all(files.path("sub/deep")).unwrap();
        for name in ["a.txt", "b.txt", "sub/s.txt"] {
            files.write(name, name);
        }
        files
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.join("files").join(path)
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.path(path), text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn list(&self, path: &str) -> Vec<String> {
        let entries = fs::read_dir(self.path(path)).unwrap();
        let name = |entry: std::io::Result<fs::DirEntry>| entry.unwrap().file_name();
        let mut names: Vec<_> = entries
            .map(|entry| name(entry).to_string_lossy().into_owned())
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

type View = Entity<Explorer>;

fn open<'a>(files: &Files, cx: &'a mut TestAppContext) -> (View, &'a mut VisualTestContext) {
    // Real files are changed outside the test scheduler.
    cx.executor().allow_parking();
    let paths = Paths {
        settings: files.0.join("config/settings.toml"),
        context_menu: files.0.join("config/context-menu"),
        state: files.0.join("state/state.db"),
        cache: files.0.join("cache"),
    };
    let page = Page::Folder(files.0.join("files"));
    let (view, cx) =
        cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
    cx.run_until_parked();
    (view, cx)
}

/// Until every operation is done or has a question.
fn wait(view: &View, cx: &mut VisualTestContext) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        let busy = view.read_with(cx, |this, cx| {
            let running = &this.work.operations.read(cx).running;
            running.iter().any(|one| one.conflict.is_none())
        });
        if !busy {
            return cx.run_until_parked();
        }
        assert!(start.elapsed().as_secs() < 20, "still running");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn keys(view: &View, cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(&crate::testing::keys(keys));
    wait(view, cx);
}

fn center(cx: &mut VisualTestContext, name: &'static str) -> Point<Pixels> {
    let bounds = cx.debug_bounds(name);
    bounds
        .unwrap_or_else(|| panic!("{name} is not drawn"))
        .center()
}

fn click(view: &View, cx: &mut VisualTestContext, name: &'static str) {
    let place = center(cx, name);
    cx.simulate_click(place, Modifiers::default());
    wait(view, cx);
}

fn names(view: &View, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let name = |&ix: &usize| this.entries[ix].name.to_string_lossy().into_owned();
        this.shown.iter().map(name).collect()
    })
}

/// Names of the selected files.
fn selected(view: &View, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        this.selected_paths().iter().map(|p| name_of(p)).collect()
    })
}

fn message(view: &View, cx: &mut VisualTestContext) -> String {
    let problem = view.read_with(cx, |this, _| this.problem.clone());
    problem.map(|text| text.to_string()).unwrap_or_default()
}

fn label(view: &View, cx: &mut VisualTestContext) -> (Option<String>, bool) {
    view.read_with(cx, |this, _| {
        let drag = this.work.drag.as_ref().expect("nothing is dragged");
        (drag.target.as_deref().map(name_of), drag.copy)
    })
}

const LEFT: Option<MouseButton> = Some(MouseButton::Left);

/// Drags without letting go.
fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>, modifiers: Modifiers) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(from + point(px(6.), px(2.)), LEFT, modifiers);
    cx.simulate_mouse_move(to, LEFT, modifiers);
    cx.simulate_mouse_move(to + point(px(1.), px(0.)), LEFT, modifiers);
}

fn drop_at(view: &View, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    wait(view, cx);
}

#[gpui::test]
fn copies_and_pastes(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    keys(&view, cx, "ctrl-v");
    assert_eq!(
        message(&view, cx),
        "There are no files or pictures to paste"
    );
    click(&view, cx, "row 1");
    keys(&view, cx, "ctrl-c ctrl-v");
    assert_eq!(names(&view, cx), ["sub", "a (2).txt", "a.txt", "b.txt"]);
    assert_eq!(selected(&view, cx), ["a (2).txt"]);
    // A copy can be pasted again, in another folder.
    view.update(cx, |this, cx| this.go(Page::Folder(files.path("sub")), cx));
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.list("sub"), ["a.txt", "deep", "s.txt"]);
    assert_eq!(selected(&view, cx), ["a.txt"]);

    keys(&view, cx, "ctrl-z");
    assert_eq!(files.list("sub"), ["deep", "s.txt"]);
    assert_eq!(names(&view, cx), ["deep", "s.txt"]);
    keys(&view, cx, "ctrl-z");
    assert_eq!(files.list(""), ["a.txt", "b.txt", "sub"]);
    keys(&view, cx, "ctrl-z");
    assert_eq!(message(&view, cx), "There is nothing to undo");
}

#[gpui::test]
fn cut_moves_once(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 1");
    keys(&view, cx, "ctrl-x");
    let cut = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, cx| this.work.operations.read(cx).cut_files())
    };
    assert!(cut(cx).unwrap().contains(&files.path("a.txt")));
    assert!(files.path("a.txt").exists());
    view.update(cx, |this, cx| this.go(Page::Folder(files.path("sub")), cx));
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.list(""), ["b.txt", "sub"]);
    assert_eq!(files.read("sub/a.txt"), "a.txt");
    assert!(cut(cx).is_none());
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.list("sub").len(), 3);
    keys(&view, cx, "ctrl-z");
    assert_eq!(files.list(""), ["a.txt", "b.txt", "sub"]);
}

#[gpui::test]
fn undo_takes_back_a_cut_first(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    let cut = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, cx| this.work.operations.read(cx).cut_files())
    };
    click(&view, cx, "row 1");
    keys(&view, cx, "ctrl-c");
    keys(&view, cx, "ctrl-v");
    let copied = files.list("");
    assert_eq!(copied.len(), 4);
    click(&view, cx, "row 1");
    keys(&view, cx, "ctrl-x");
    assert!(cut(cx).is_some());
    keys(&view, cx, "ctrl-z");
    // Only the cut is gone, and pasting does nothing.
    assert!(cut(cx).is_none());
    assert_eq!(files.list(""), copied);
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.list(""), copied);
    keys(&view, cx, "ctrl-z");
    assert_eq!(files.list("").len(), 3);
}

#[gpui::test]
fn the_clipboard_of_others(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    let write = |text: String, cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
    };
    click(&view, cx, "row 1");
    keys(&view, cx, "ctrl-x");
    // Something newer: the cut files stay.
    write("some text".into(), cx);
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.list("").len(), 3);
    assert!(view.read_with(cx, |this, cx| !this.can_paste(cx)));
    let path = crate::testing::slashes(files.path("sub/s.txt"));
    write(format!("file:///{}", path.trim_start_matches('/')), cx);
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.list(""), ["a.txt", "b.txt", "s.txt", "sub"]);
    assert!(files.path("sub/s.txt").exists());
}

#[gpui::test]
fn pastes_pictures(cx: &mut TestAppContext) {
    use gpui::{ClipboardEntry, ClipboardString, Image, ImageFormat};
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    let copy = |bytes: &[u8], name: Option<&str>, cx: &mut VisualTestContext| {
        let image = Image::from_bytes(ImageFormat::Png, bytes.to_vec());
        let mut entries = vec![ClipboardEntry::Image(image)];
        // The way the clipboard of Linux gives the name.
        entries.extend(name.map(|name| {
            let entry = ClipboardString::new(String::new()).with_json_metadata(name);
            ClipboardEntry::String(entry)
        }));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem { entries }));
    };
    copy(b"one", Some("Screenshot_1.png"), cx);
    assert!(view.read_with(cx, |this, cx| this.can_paste(cx)));
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.read("Screenshot_1.png"), "one");
    assert_eq!(selected(&view, cx), ["Screenshot_1.png"]);
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.read("Screenshot_1 (2).png"), "one");
    keys(&view, cx, "ctrl-z");
    assert!(!files.path("Screenshot_1 (2).png").exists());

    // The format counts, and a name cannot lead somewhere else.
    copy(b"two", Some("photo.v2.JPG"), cx);
    keys(&view, cx, "ctrl-v");
    assert_eq!(files.read("photo.v2.png"), "two");
    for name in [
        None,
        Some("../x.png"),
        Some(".hidden.png"),
        Some("a/b"),
        Some(""),
    ] {
        copy(b"three", name, cx);
        keys(&view, cx, "ctrl-v");
        assert_eq!(files.read("Picture.png"), "three", "{name:?}");
        keys(&view, cx, "ctrl-z");
        assert!(!files.path("Picture.png").exists());
    }
}

#[gpui::test]
fn asks_before_replacing(cx: &mut TestAppContext) {
    let files = Files::new();
    files.write("sub/a.txt", "old");
    files.write("sub/b.txt", "old");
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 1");
    keys(&view, cx, "shift-down ctrl-x");
    view.update(cx, |this, cx| this.go(Page::Folder(files.path("sub")), cx));
    keys(&view, cx, "ctrl-v");
    assert!(cx.debug_bounds("operations dialog").is_some());
    assert_eq!(files.read("sub/a.txt"), "old");
    // Keys do not reach the files below.
    keys(&view, cx, "delete backspace enter");
    assert!(cx.debug_bounds("operations dialog").is_some());
    assert_eq!(files.read("sub/a.txt"), "old");
    click(&view, cx, "button Replace");
    assert_eq!(files.read("sub/a.txt"), "a.txt");
    assert_eq!(files.read("sub/b.txt"), "old");
    click(&view, cx, "button Keep both");
    assert!(cx.debug_bounds("operations dialog").is_none());
    assert_eq!(files.read("sub/b (2).txt"), "b.txt");
    assert_eq!(files.list(""), ["sub"]);
    assert_eq!(selected(&view, cx), ["a.txt", "b (2).txt"]);

    // The replaced file is gone, and undo says so.
    keys(&view, cx, "ctrl-z");
    assert_eq!(
        message(&view, cx),
        "One replaced file cannot be brought back"
    );
    assert_eq!(files.list(""), ["a.txt", "b.txt", "sub"]);
}

#[gpui::test]
fn escape_stops_at_a_conflict(cx: &mut TestAppContext) {
    let files = Files::new();
    files.write("sub/a.txt", "old");
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 1");
    keys(&view, cx, "ctrl-c");
    view.update(cx, |this, cx| this.go(Page::Folder(files.path("sub")), cx));
    keys(&view, cx, "ctrl-v");
    keys(&view, cx, "escape");
    assert!(cx.debug_bounds("operations dialog").is_none());
    assert_eq!(files.read("sub/a.txt"), "old");
    assert_eq!(files.list("sub"), ["a.txt", "deep", "s.txt"]);
    // The files have the keys again.
    keys(&view, cx, "backspace");
    assert_eq!(names(&view, cx), ["sub", "a.txt", "b.txt"]);
}

#[gpui::test]
fn renames_in_place(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 1");
    keys(&view, cx, "f2");
    assert!(cx.debug_bounds("rename field").is_some());
    // Only the part before the dot is replaced. The name exists, so the field stays.
    cx.simulate_input("b");
    keys(&view, cx, "enter");
    assert!(cx.debug_bounds("rename problem").is_some());
    assert_eq!(
        (files.read("a.txt"), files.read("b.txt")),
        ("a.txt".into(), "b.txt".into())
    );
    cx.simulate_input("/");
    keys(&view, cx, "enter");
    assert!(cx.debug_bounds("rename problem").is_some());
    keys(&view, cx, "backspace");
    cx.simulate_input("c");
    keys(&view, cx, "enter");
    assert_eq!(files.list(""), ["b.txt", "bc.txt", "sub"]);
    assert_eq!(selected(&view, cx), ["bc.txt"]);
    keys(&view, cx, "ctrl-z");
    assert_eq!(files.list(""), ["a.txt", "b.txt", "sub"]);

    // Escape keeps the name.
    keys(&view, cx, "f2");
    cx.simulate_input("x");
    keys(&view, cx, "escape");
    assert!(cx.debug_bounds("rename field").is_none());
    assert_eq!(files.list(""), ["a.txt", "b.txt", "sub"]);
}

#[gpui::test]
fn a_click_elsewhere_ends_renaming(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    cx.update(|window, _| window.activate_window());
    click(&view, cx, "row 1");
    keys(&view, cx, "f2");
    cx.simulate_input("new");
    click(&view, cx, "row 2");
    assert_eq!(files.list(""), ["b.txt", "new.txt", "sub"]);
    // With a name that cannot be, the old one stays.
    click(&view, cx, "row 1");
    keys(&view, cx, "f2");
    cx.simulate_input("new");
    click(&view, cx, "row 0");
    assert!(cx.debug_bounds("rename field").is_none());
    assert_eq!(files.list(""), ["b.txt", "new.txt", "sub"]);
}

#[gpui::test]
fn text_fields_keep_their_keys(cx: &mut TestAppContext) {
    let files = Files::new();
    fs::create_dir_all(files.0.join("config")).unwrap();
    fs::write(
        files.0.join("config/settings.toml"),
        "[keymap]\npreset = \"vim\"\n",
    )
    .unwrap();
    let (view, cx) = open(&files, cx);
    keys(&view, cx, "ctrl-c");
    click(&view, cx, "row 1");
    keys(&view, cx, "r");
    assert!(cx.debug_bounds("rename field").is_some());
    // These are commands in this preset.
    cx.simulate_input("xpurddyyjk");
    keys(&view, cx, "ctrl-a ctrl-x");
    assert!(view.read_with(cx, |this, cx| !this.can_paste(cx)));
    keys(&view, cx, "ctrl-v ctrl-z f2 left delete");
    cx.simulate_input("t");
    keys(&view, cx, "enter");
    assert_eq!(files.list(""), ["b.txt", "sub", "xpurddyyjk.txt"]);

    keys(&view, cx, "y y p");
    assert_eq!(files.list("").len(), 4);
    keys(&view, cx, "d d");
    assert_eq!(files.list("").len(), 3);
    keys(&view, cx, "u");
    assert_eq!(files.list("").len(), 4);
}

#[gpui::test]
fn trash_and_undo(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 1");
    keys(&view, cx, "delete");
    assert_eq!(files.list(""), ["b.txt", "sub"]);
    // The next file is selected.
    assert_eq!(selected(&view, cx), ["b.txt"]);
    keys(&view, cx, "ctrl-z");
    assert_eq!(files.read("a.txt"), "a.txt");
    assert_eq!(selected(&view, cx), ["a.txt"]);

    // Without a trash, nothing happens to the file.
    trash_bin::fail_with(&files.path("a.txt"));
    keys(&view, cx, "delete");
    assert_eq!(files.read("a.txt"), "a.txt");
    let id = view.read_with(cx, |this, cx| {
        let outcomes = &this.work.operations.read(cx).outcomes;
        assert_eq!(outcomes[0].problems[0].text, "this disk has no trash");
        outcomes[0].id
    });
    assert!(cx.debug_bounds("operations").is_some());
    view.update(cx, |this, cx| {
        this.work
            .operations
            .update(cx, |all, cx| all.dismiss(id, cx));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("operations").is_none());
}

#[gpui::test]
fn lists_several_problems(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    for name in ["a.txt", "b.txt"] {
        trash_bin::fail_with(&files.path(name));
    }
    keys(&view, cx, "ctrl-a delete");
    assert_eq!(files.list(""), ["a.txt", "b.txt"]);
    click(&view, cx, "button Show");
    assert!(cx.debug_bounds("problems").is_some());
    keys(&view, cx, "escape");
    assert!(cx.debug_bounds("problems").is_none() && cx.debug_bounds("operations").is_none());
}

#[gpui::test]
fn makes_new_files(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    keys(&view, cx, "ctrl-shift-n");
    assert!(files.path("New folder").is_dir());
    cx.simulate_input("mine");
    keys(&view, cx, "enter");
    assert!(files.path("mine").is_dir());
    assert_eq!(selected(&view, cx), ["mine"]);
    let dir = files.path("");
    for action in [
        BuiltIn::NewText,
        BuiltIn::NewMarkdown,
        BuiltIn::NewDocument,
        BuiltIn::NewSpreadsheet,
        BuiltIn::NewPresentation,
        BuiltIn::NewText,
    ] {
        view.update_in(cx, |this, window, cx| {
            this.run_file_action(action, &[], &dir, window, cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("rename field").is_some());
        keys(&view, cx, "escape");
    }
    assert_eq!(
        files.list(""),
        [
            "New Markdown file.md",
            "New document.odt",
            "New presentation.odp",
            "New spreadsheet.ods",
            "New text file (2).txt",
            "New text file.txt",
            "a.txt",
            "b.txt",
            "mine",
            "sub",
        ]
    );
    // Undo in reverse, and it never takes what was changed.
    keys(&view, cx, "ctrl-z");
    assert!(!files.path("New text file (2).txt").exists());
    files.write("New presentation.odp", "work");
    keys(&view, cx, "ctrl-z");
    assert_eq!(files.read("New presentation.odp"), "work");
}

#[test]
fn templates_are_proper_documents() {
    for (action, kind) in [
        (BuiltIn::NewDocument, "text"),
        (BuiltIn::NewSpreadsheet, "spreadsheet"),
        (BuiltIn::NewPresentation, "presentation"),
    ] {
        let bytes = new_file(action).unwrap().1.unwrap();
        let mime = format!("application/vnd.oasis.opendocument.{kind}");
        // The first part of the zip: not compressed, no extra fields, only this text.
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        assert_eq!(&bytes[8..10], [0, 0]);
        assert_eq!(&bytes[26..38], b"\x08\x00\x00\x00mimetype");
        assert_eq!(&bytes[38..38 + mime.len()], mime.as_bytes());
        assert_eq!(&bytes[38 + mime.len()..][..4], b"PK\x03\x04");
    }
}

#[gpui::test]
fn dragging_selected_files_moves_them(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    let (row, folder) = (center(cx, "grip 1"), center(cx, "row 0"));
    // Not selected yet: this draws the box.
    drag(cx, row, folder, Modifiers::default());
    assert!(view.read_with(cx, |this, _| this.work.drag.is_none()));
    drop_at(&view, cx, folder);
    assert_eq!(files.list("").len(), 3);

    click(&view, cx, "row 1");
    keys(&view, cx, "shift-down");
    drag(cx, row, folder, Modifiers::default());
    assert_eq!(label(&view, cx), (Some("sub".into()), false));
    cx.run_until_parked();
    assert!(cx.debug_bounds("drag label").is_some());
    drop_at(&view, cx, folder);
    assert_eq!(files.list(""), ["sub"]);
    assert_eq!(files.list("sub"), ["a.txt", "b.txt", "deep", "s.txt"]);
    keys(&view, cx, "ctrl-z");
    assert_eq!(files.list(""), ["a.txt", "b.txt", "sub"]);
}

#[gpui::test]
fn control_copies_while_dragging(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 1");
    let (row, folder) = (center(cx, "grip 1"), center(cx, "row 0"));
    drag(cx, row, folder, Modifiers::default());
    assert_eq!(label(&view, cx), (Some("sub".into()), false));
    // The key can change without moving the mouse.
    cx.simulate_event(ModifiersChangedEvent {
        modifiers: crate::testing::copying(),
        capslock: Default::default(),
    });
    assert_eq!(label(&view, cx), (Some("sub".into()), true));
    drop_at(&view, cx, folder);
    assert_eq!(files.list("").len(), 3);
    assert_eq!(files.read("sub/a.txt"), "a.txt");
}

#[gpui::test]
fn dropping_where_it_makes_no_sense_does_nothing(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 1");
    let (row, below) = (center(cx, "grip 1"), center(cx, "row 2"));
    // The same folder.
    drag(cx, row, below, Modifiers::default());
    assert_eq!(label(&view, cx), (None, false));
    drop_at(&view, cx, below);
    assert_eq!(files.list("").len(), 3);
    // Escape in the middle.
    let folder = center(cx, "row 0");
    drag(cx, row, folder, Modifiers::default());
    keys(&view, cx, "escape");
    drop_at(&view, cx, folder);
    assert_eq!(files.list("").len(), 3);
    // A folder onto itself, and into a folder inside it.
    click(&view, cx, "arrow 0");
    click(&view, cx, "row 0");
    let (from, inside) = (center(cx, "grip 0"), center(cx, "row 1"));
    drag(cx, from, inside, Modifiers::default());
    assert_eq!(label(&view, cx).0, None);
    assert!(view.read_with(cx, |this, _| {
        this.work.drag.as_ref().unwrap().problem.is_some()
    }));
    drop_at(&view, cx, inside);
    assert_eq!(files.list("sub"), ["deep", "s.txt"]);
}

#[gpui::test]
fn a_folder_dropped_on_the_sidebar_stays_there(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(&view, cx, "row 0");
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    let below = point(sidebar.center().x, sidebar.bottom() - px(20.));
    let row = center(cx, "grip 0");
    drag(cx, row, below, Modifiers::default());
    assert!(view.read_with(cx, |this, _| this.work.drag.as_ref().unwrap().pins));
    drop_at(&view, cx, below);
    let entries = || fs::read_dir(files.0.join("config/sidebar")).map_or(0, Iterator::count);
    for _ in 0..200 {
        cx.run_until_parked();
        if entries() == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(entries(), 1);
    assert!(names(&view, cx).contains(&"sub".into()));
    // A file has no place there.
    click(&view, cx, "row 1");
    let file = center(cx, "grip 1");
    drag(cx, file, below, Modifiers::default());
    assert!(!view.read_with(cx, |this, _| this.work.drag.as_ref().unwrap().pins));
    drop_at(&view, cx, below);
}

#[gpui::test]
fn drops_into_opened_folders_and_the_path(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    click(&view, cx, "arrow 0");
    assert_eq!(names(&view, cx), ["sub", "deep", "s.txt", "a.txt", "b.txt"]);
    click(&view, cx, "row 3");
    let (from, to) = (center(cx, "grip 3"), center(cx, "row 2"));
    drag(cx, from, to, Modifiers::default());
    // Next to a file means into its folder.
    assert_eq!(label(&view, cx), (Some("sub".into()), false));
    drop_at(&view, cx, to);
    assert_eq!(files.list("sub"), ["a.txt", "deep", "s.txt"]);
    assert_eq!(selected(&view, cx), ["a.txt"]);

    view.update(cx, |this, cx| this.go(Page::Folder(files.path("sub")), cx));
    cx.run_until_parked();
    click(&view, cx, "row 1");
    let open = super::super::view::crumbs(&files.path("sub"), None).len();
    let parent = format!("crumb {}", open - 2);
    let (from, to) = (center(cx, "grip 1"), center(cx, parent.leak()));
    drag(cx, from, to, Modifiers::default());
    assert_eq!(label(&view, cx), (Some("files".into()), false));
    drop_at(&view, cx, to);
    assert_eq!(files.list(""), ["a.txt", "b.txt", "sub"]);
}

#[gpui::test]
fn a_press_on_a_selected_file_is_still_a_click(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    keys(&view, cx, "ctrl-a");
    assert_eq!(selected(&view, cx).len(), 3);
    let grip = center(cx, "grip 1");
    cx.simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
    assert_eq!(selected(&view, cx).len(), 3);
    cx.simulate_mouse_up(grip, MouseButton::Left, Modifiers::default());
    assert_eq!(selected(&view, cx), ["a.txt"]);
    // Ctrl takes it out of the selection.
    cx.simulate_click(grip, crate::testing::adding());
    assert!(selected(&view, cx).is_empty());
}

#[gpui::test]
fn files_from_other_programs_are_copied(cx: &mut TestAppContext) {
    let files = Files::new();
    fs::write(files.0.join("other.txt"), "other").unwrap();
    let (view, cx) = open(&files, cx);
    let at = center(cx, "row 0");
    let paths = gpui::ExternalPaths([files.0.join("other.txt")].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths,
    });
    cx.simulate_event(FileDropEvent::Pending { position: at });
    assert_eq!(label(&view, cx), (Some("sub".into()), true));
    cx.simulate_event(FileDropEvent::Submit { position: at });
    wait(&view, cx);
    assert_eq!(files.read("sub/other.txt"), "other");
    assert!(files.0.join("other.txt").exists());
}

#[gpui::test]
fn the_list_goes_on_when_a_drag_leaves(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, cx);
    let at = center(cx, "row 0");
    let paths = gpui::ExternalPaths([files.0.join("other.txt")].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths,
    });
    cx.simulate_event(FileDropEvent::Pending { position: at });
    assert!(view.read_with(cx, |this, cx| this.is_in_use(cx)));
    cx.simulate_event(FileDropEvent::Exited);
    assert!(!view.read_with(cx, |this, cx| this.is_in_use(cx)));
}

#[gpui::test]
fn control_moves_what_comes_from_other_programs(cx: &mut TestAppContext) {
    let files = Files::new();
    fs::write(files.0.join("other.txt"), "other").unwrap();
    let (view, cx) = open(&files, cx);
    let at = center(cx, "row 0");
    let paths = gpui::ExternalPaths([files.0.join("other.txt")].into_iter().collect());
    let hold = |cx: &mut VisualTestContext, modifiers| {
        cx.simulate_event(ModifiersChangedEvent {
            modifiers,
            capslock: Default::default(),
        });
    };
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths,
    });
    hold(cx, crate::testing::copying());
    assert_eq!(label(&view, cx), (Some("sub".into()), false));
    hold(cx, Modifiers::default());
    assert_eq!(label(&view, cx), (Some("sub".into()), true));
    // The key still counts after the mouse has moved.
    hold(cx, crate::testing::copying());
    cx.simulate_event(FileDropEvent::Pending { position: at });
    assert_eq!(label(&view, cx), (Some("sub".into()), false));
    cx.simulate_event(FileDropEvent::Submit { position: at });
    wait(&view, cx);
    assert_eq!(files.read("sub/other.txt"), "other");
    assert!(!files.0.join("other.txt").exists());
}

#[gpui::test]
fn the_last_window_asks_before_it_stops_the_work(cx: &mut TestAppContext) {
    let files = Files::new();
    files.write("sub/a.txt", "old");
    let (view, cx) = open(&files, cx);
    let may_close = |cx: &mut VisualTestContext| cx.update(crate::operations::may_close);
    assert!(may_close(cx));
    let (from, to) = (files.path("a.txt"), files.path("sub"));
    view.update_in(cx, |this, window, cx| {
        let id = window.window_handle().window_id();
        this.work.operations.update(cx, |all, cx| {
            all.transfer(Kind::Copy, vec![from], &to, id, cx);
        });
    });
    wait(&view, cx);
    assert!(!may_close(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("button Keep open").is_some());
    click(&view, cx, "button Keep open");
    // The question from before is still there.
    assert!(cx.debug_bounds("button Skip").is_some());
    let id = view.read_with(cx, |this, cx| this.work.operations.read(cx).running[0].id);
    view.update(cx, |this, cx| {
        let operations = this.work.operations.clone();
        operations.update(cx, |all, cx| all.answer(id, Choice::Skip, false, cx));
    });
    wait(&view, cx);
    assert!(may_close(cx));
    assert_eq!(files.read("sub/a.txt"), "old");
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The previews in a test window.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Modifiers, TestAppContext, VisualTestContext, point, size};

use super::*;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("usrfm-look-{}-{count}", std::process::id()));
        fs::create_dir_all(root.join("files/sub/deep")).unwrap();
        for (name, text) in [("a.rs", "fn a() {}\n"), ("b.md", "# B"), ("c.txt", "c")] {
            fs::write(root.join("files").join(name), text).unwrap();
        }
        Self(root)
    }

    fn settings(&self) -> Settings {
        settings::load(&self.0.join("config/settings.toml")).unwrap()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open<'a>(
    files: &Files,
    width: f32,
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
    let page = Page::Folder(files.0.join("files"));
    let (view, cx) =
        cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
    cx.simulate_resize(size(px(width), px(700.)));
    cx.run_until_parked();
    (view, cx)
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(&crate::testing::keys(keys));
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("quick look").is_some()
}

fn selected(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |this, _| this.selected_entry().map(shown_name))
}

fn body(view: &Entity<Explorer>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |this, _| {
        match this.previews.loaded.as_ref().map(|loaded| &loaded.body) {
            Some(Body::Text { lines, .. }) => lines.join("\n"),
            Some(other) => format!("{other:?}").chars().take(8).collect(),
            None => "nothing".into(),
        }
    })
}

#[gpui::test]
fn space_opens_and_closes(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    keys(cx, "down down");
    assert_eq!((is_open(cx), body(&view, cx).as_str()), (false, "nothing"));
    keys(cx, "space");
    assert!(is_open(cx));
    assert_eq!(selected(&view, cx).as_deref(), Some("a.rs"));
    assert_eq!(body(&view, cx), "fn a() {}");
    view.read_with(cx, |this, _| assert_eq!(this.previews.colors.len(), 1));

    keys(cx, "down");
    assert!(is_open(cx) && body(&view, cx) == "Markdown");
    keys(cx, "right right right");
    assert_eq!(selected(&view, cx).as_deref(), Some("c.txt"));
    assert_eq!(body(&view, cx), "c");
    keys(cx, "pagedown pageup up up up up up");
    assert_eq!(selected(&view, cx).as_deref(), Some("sub"));
    assert_eq!(body(&view, cx), "Folder([");

    keys(cx, "space");
    assert!(!is_open(cx) && body(&view, cx) == "nothing");
    // The files have the keyboard again.
    keys(cx, "down space escape");
    assert!(!is_open(cx));
    // Escape closed the preview and did not reach the selection.
    assert_eq!(selected(&view, cx).as_deref(), Some("a.rs"));
}

#[gpui::test]
fn enter_goes_into_a_folder(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    // Nothing is selected, so it starts with the first entry.
    keys(cx, "space enter");
    assert!(!is_open(cx));
    let page = view.read_with(cx, |this, _| this.page.clone());
    assert_eq!(page, Page::Folder(files.0.join("files/sub")));
}

#[gpui::test]
fn goes_through_the_selected_entries(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    keys(cx, "down down shift-down space up");
    assert_eq!(selected(&view, cx).as_deref(), Some("a.rs"));
    keys(cx, "up");
    assert_eq!(selected(&view, cx).as_deref(), Some("a.rs"));
    keys(cx, "down down down");
    assert_eq!(selected(&view, cx).as_deref(), Some("b.md"));
    view.read_with(cx, |this, _| assert_eq!(this.selected.len(), 2));
}

#[gpui::test]
fn space_types_in_text_fields(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    keys(cx, "down ctrl-l");
    cx.simulate_input(" x y");
    cx.run_until_parked();
    assert!(!is_open(cx));
    let text = view.read_with(cx, |this, cx| {
        let (input, _) = this.address.as_ref().unwrap();
        input.read(cx).text().to_string()
    });
    assert_eq!(text, " x y");
}

#[gpui::test]
fn space_presses_buttons_of_the_settings(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    view.update(cx, |this, cx| this.go(Page::Settings, cx));
    cx.run_until_parked();
    let first = view.read_with(cx, |this, _| this.settings_view.category);
    keys(cx, "tab tab tab space");
    // Buttons react when the key is released.
    let keystroke = gpui::Keystroke::parse("space").unwrap();
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    assert!(!is_open(cx));
    view.read_with(cx, |this, _| {
        assert!(this.settings_view.category != first);
    });
}

#[gpui::test]
fn the_mouse_works_too(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    keys(cx, "down down space");
    click(cx, "next entry");
    assert_eq!(selected(&view, cx).as_deref(), Some("b.md"));
    click(cx, "previous entry");
    assert_eq!(selected(&view, cx).as_deref(), Some("a.rs"));
    click(cx, "quick look");
    assert!(is_open(cx));
    click(cx, "close quick look");
    assert!(!is_open(cx));
    keys(cx, "space");
    // Beside the preview.
    cx.simulate_click(point(px(6.), px(300.)), Modifiers::default());
    cx.run_until_parked();
    assert!(!is_open(cx));
}

#[gpui::test]
fn the_pane_is_remembered(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    click(cx, "preview pane button");
    assert!(cx.debug_bounds("preview pane").is_some());
    assert!(files.settings().preview.pane);
    assert_eq!(body(&view, cx), "nothing");
    keys(cx, "down down");
    assert_eq!(body(&view, cx), "fn a() {}");
    // The files keep the keyboard, and both previews can be open.
    keys(cx, "space down space down");
    assert_eq!(body(&view, cx), "c");
    keys(cx, "shift-up");
    assert_eq!(body(&view, cx), "nothing");

    let edge = cx.debug_bounds("preview edge").unwrap().center();
    let to = edge - point(px(80.), px(0.));
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(files.settings().preview.width, 320.);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(files.settings().preview.width, 400.);
    let pane = cx.debug_bounds("preview pane").unwrap();
    assert_eq!(pane.size.width, px(400.));

    keys(cx, "ctrl-shift-p");
    assert!(cx.debug_bounds("preview pane").is_none());
    assert!(!files.settings().preview.pane);
}

#[gpui::test]
fn the_pane_hides_in_a_narrow_window(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    keys(cx, "ctrl-shift-p");
    cx.simulate_resize(size(px(640.), px(500.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("preview pane").is_none());
    // The key says why nothing happens and keeps the setting.
    keys(cx, "ctrl-shift-p");
    view.read_with(cx, |this, _| {
        assert!(this.problem.as_ref().unwrap().contains("too narrow"));
    });
    assert!(files.settings().preview.pane);
    keys(cx, "down space");
    assert!(is_open(cx));
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("preview pane").is_some());
}

#[gpui::test]
fn closes_when_the_file_is_gone(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    keys(cx, "down end space");
    assert_eq!(body(&view, cx), "c");
    fs::remove_file(files.0.join("files/c.txt")).unwrap();
    view.update(cx, |this, cx| this.read_folder(cx));
    cx.run_until_parked();
    assert!(!is_open(cx));
    view.update_in(cx, |this, window, _| {
        assert!(this.focus.is_focused(window) && this.previews.working == 0);
    });
}

#[gpui::test]
fn a_changed_file_is_read_again(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open(&files, 1200., cx);
    keys(cx, "down end space");
    fs::write(files.0.join("files/c.txt"), "longer").unwrap();
    view.update(cx, |this, cx| this.read_folder(cx));
    cx.run_until_parked();
    assert_eq!(body(&view, cx), "longer");
}

/// Every color of the code has enough contrast.
#[test]
fn code_is_readable() {
    let light = |color: gpui::Rgba| {
        let part = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
    };
    for dark in [true, false] {
        let theme = Theme::plain(dark);
        use crate::highlight::Token::*;
        for token in [Comment, Text, Number, Keyword, Name, Type] {
            let (a, b) = (light(theme.of_code(token)), light(theme.panel));
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(contrast >= 4.5, "{token:?} {dark}: {contrast}");
        }
    }
}

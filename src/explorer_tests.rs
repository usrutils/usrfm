// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Clicks and keys in a test window.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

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
    cx.update(|cx| cx.bind_keys(keys()));
    let paths = Paths {
        settings: files.0.join("config/settings.toml"),
        state: files.0.join("state/state.db"),
    };
    let (view, cx) = cx.add_window_view(|window, cx| Explorer::new(page, Some(paths), window, cx));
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

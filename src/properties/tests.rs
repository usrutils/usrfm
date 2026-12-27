// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The window with real files in temporary folders.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use serde_json::Value;

use super::facts::Class;
use super::page::Category;
use super::report::save;
use super::*;
use crate::icon::bundled;
use crate::settings::IconSettings;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("usrfm-properties-{}-{count}", std::process::id());
        let root = crate::paths::real(&std::env::temp_dir())
            .unwrap()
            .join(name);
        fs::create_dir_all(root.join("files/sub/deep")).unwrap();
        let files = Self(root);
        files.write("a.txt", b"one\ntwo\n");
        files.write("empty.txt", b"");
        files.write("sub/b", &[7; 3000]);
        files.write("sub/deep/c", &[7; 200]);
        files
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join("files").join(name)
    }

    fn write(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, content).unwrap();
        path
    }

    fn start(&self, names: &[&str]) -> Start {
        Start {
            paths: names.iter().map(|name| self.path(name)).collect(),
            is_open_folder: false,
            icons: Rc::new(IconSet::new(&bundled(), &IconSettings::default())),
            thumbs: None,
            places: Vec::new(),
            show_hidden: false,
            font_size: 13.,
            programs: Programs {
                explorer: WeakEntity::new_invalid(),
                file: Some(self.0.join("settings.toml")),
            },
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open_start(
    start: Start,
    cx: &mut TestAppContext,
) -> (Entity<Properties>, &mut VisualTestContext) {
    // Reading real files happens outside the test scheduler.
    cx.executor().allow_parking();
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        cx.bind_keys(crate::input::keys());
        cx.bind_keys(crate::menu::keys());
    });
    let (view, cx) = cx.add_window_view(|window, cx| Properties::new(start, window, cx));
    cx.run_until_parked();
    (view, cx)
}

fn open_files<'a>(
    files: &Files,
    names: &[&str],
    cx: &'a mut TestAppContext,
) -> (Entity<Properties>, &'a mut VisualTestContext) {
    open_start(files.start(names), cx)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn clipboard(cx: &VisualTestContext) -> String {
    cx.read_from_clipboard().unwrap().text().unwrap()
}

fn json(cx: &mut VisualTestContext) -> Value {
    click(cx, "button Copy JSON");
    serde_json::from_str(&clipboard(cx)).unwrap()
}

fn note(view: &Entity<Properties>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |this, _| this.note.as_ref().unwrap().text.clone())
}

#[gpui::test]
fn shows_and_exports_a_file(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open_files(&files, &["a.txt"], cx);
    click(cx, "row Full path");
    assert_eq!(clipboard(cx), files.path("a.txt").to_str().unwrap());
    click(cx, "row Size");
    assert_eq!(clipboard(cx), "8");

    let all = json(cx);
    assert_eq!(all["name"], "a.txt");
    assert_eq!(all["kind"], "file");
    assert_eq!(all["size_bytes"], 8);
    assert_eq!(all["text"]["lines"], 2);
    assert_eq!(all["signature"]["fits_name"], true);
    assert_eq!(all["is_hidden"], false);
    let modified: jiff::Timestamp = all["modified"].as_str().unwrap().parse().unwrap();
    assert!(modified.as_second() > 1_700_000_000);
    assert!(all.get("checksums").is_none() && all.get("item_count").is_none());

    // Never replaces a file.
    click(cx, "button Export JSON");
    assert_eq!(note(&view, cx), "Saved as a.txt.properties.json");
    click(cx, "button Export JSON");
    assert_eq!(note(&view, cx), "Saved as a.txt (2).properties.json");
    let text = fs::read_to_string(files.path("a.txt.properties.json")).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["name"],
        "a.txt"
    );
}

#[gpui::test]
fn names_can_be_strange_or_long(cx: &mut TestAppContext) {
    let files = Files::new();
    // Windows has fewer characters for names.
    let name = if cfg!(windows) {
        "Größe 日本 🦀 x.TXT"
    } else {
        "Größe 日本 🦀\n\"x\".TXT"
    };
    files.write(name, "ä".as_bytes());
    let (_, cx) = open_files(&files, &[name], cx);
    let all = json(cx);
    assert_eq!(all["name"], name);
    assert_eq!(all["extension"], "txt");
    assert_eq!(all["text"]["encoding"], "UTF-8");
    click(cx, "button Export JSON");
    assert!(files.path(&format!("{name}.properties.json")).is_file());

    let long = "ä".repeat(120);
    files.write(&long, b"x");
    let facts = super::facts::Facts::read(&files.path(&long), &Default::default()).unwrap();
    let stem = super::report::file_stem(&[facts]);
    assert!(stem.len() <= 200 && long.starts_with(&stem));
    assert!(save(&files.path(""), &stem, "{}").is_ok());
}

#[gpui::test]
fn empty_file_has_nothing_to_complain_about(cx: &mut TestAppContext) {
    let files = Files::new();
    files.write("empty.png", b"");
    let (view, cx) = open_files(&files, &["empty.png"], cx);
    click(cx, "choice Content");
    assert!(cx.debug_bounds("mismatch").is_none());
    click(cx, "button Calculate");
    let all = json(cx);
    assert_eq!(all["size_bytes"], 0);
    assert_eq!(all["signature"]["is_empty"], true);
    assert_eq!(all["checksums"]["md5"], "d41d8cd98f00b204e9800998ecf8427e");
    view.read_with(cx, |this, _| assert!(this.summing.is_none()));
}

#[gpui::test]
fn warns_about_a_wrong_name_and_reads_pictures(cx: &mut TestAppContext) {
    let files = Files::new();
    // A PNG image with the name of another type.
    let image = image::RgbaImage::new(3, 2);
    let path = files.path("photo.jpg");
    image
        .save_with_format(&path, image::ImageFormat::Png)
        .unwrap();
    let (_, cx) = open_files(&files, &["photo.jpg"], cx);
    assert!(cx.debug_bounds("card Image").is_some());
    click(cx, "choice Content");
    assert!(cx.debug_bounds("mismatch").is_some());
    click(cx, "first bytes");
    assert!(clipboard(cx).starts_with("89504e470d0a1a0a"));
    let all = json(cx);
    assert_eq!(all["signature"]["type"], "PNG image");
    assert_eq!(all["signature"]["fits_name"], false);
    assert_eq!(
        (&all["image"]["width"], &all["image"]["height"]),
        (&3.into(), &2.into())
    );
    assert_eq!(all["image"]["color"], "RGB with transparency");
}

#[gpui::test]
fn compares_checksums(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open_files(&files, &["a.txt"], cx);
    click(cx, "choice Content");
    click(cx, "field compare");
    cx.simulate_input("not a sum");
    // Enter calculates first.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let md5 = view.read_with(cx, |this, _| this.report.sums.clone().unwrap().md5);
    click(cx, "row MD5");
    assert_eq!(clipboard(cx), md5);
    let field = view.read_with(cx, |this, _| this.compare.clone());
    field.update(cx, |field, cx| field.set_text(md5, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("comparison").is_some());
    assert_eq!(json(cx)["checksums"]["sha256"].as_str().unwrap().len(), 64);

    // Another content makes the old sums wrong.
    files.write("a.txt", b"something else");
    cx.dispatch_action(crate::actions::Refresh);
    cx.run_until_parked();
    assert!(json(cx).get("checksums").is_none());
}

#[gpui::test]
fn counts_a_folder(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = open_files(&files, &["sub"], cx);
    let all = json(cx);
    assert_eq!(all["contents"]["files"], 2);
    assert_eq!(all["contents"]["folders"], 1);
    assert_eq!(all["contents"]["size_bytes"], 3200);
    assert_eq!(all["contents"]["is_complete"], true);
    // The size of the folder entry itself means nothing to people.
    assert!(all.get("size_bytes").is_none());
    assert!(all["disk"]["mount_point"].is_string());
    assert!(cx.debug_bounds("choice Content").is_none());
}

#[gpui::test]
fn says_what_is_common(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open_files(&files, &["a.txt", "empty.txt", "sub", "gone"], cx);
    let all = json(cx);
    assert_eq!(all["item_count"], 3);
    assert_eq!(all["items"][2]["name"], "sub");
    assert_eq!(all["contents"]["size_bytes"], 3208);
    assert_eq!(
        (&all["contents"]["files"], &all["contents"]["folders"]),
        (&4.into(), &2.into())
    );
    assert_eq!(
        all["common"]["location"],
        files.0.join("files").to_str().unwrap()
    );
    let different = all["common"]["different"].as_array().unwrap();
    assert!(different.contains(&"type".into()) && !different.contains(&"location".into()));
    click(cx, "button Export JSON");
    assert_eq!(note(&view, cx), "Saved as 3 items.properties.json");
}

#[gpui::test]
fn missing_and_vanished_files(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open_files(&files, &["a.txt"], cx);
    fs::remove_file(files.path("a.txt")).unwrap();
    click(cx, "choice Content");
    click(cx, "button Calculate");
    let error = view.read_with(cx, |this, _| this.sums_error.clone());
    assert_eq!(error.unwrap(), "it does not exist any more");
    cx.dispatch_action(crate::actions::Refresh);
    cx.run_until_parked();
    assert!(cx.debug_bounds("error").is_some());
    files.write("a.txt", b"back");
    click(cx, "button Try again");
    assert!(cx.debug_bounds("error").is_none());
}

#[gpui::test]
fn keys_change_the_category_and_close_the_window(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open_files(&files, &["a.txt"], cx);
    let category = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.category);
    cx.simulate_keystrokes("left right right right right");
    assert_eq!(category(cx), Category::Details);
    cx.simulate_keystrokes("left");
    assert_eq!(category(cx), Category::Content);
    // Escape leaves the field first.
    click(cx, "field compare");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
fn chooses_a_program(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = open_files(&files, &["a.txt"], cx);
    let command = vec!["/usr/bin/my-editor".to_string(), "-n".to_string()];
    view.update(cx, |this, cx| {
        this.choose_program(Some(command.clone()), cx)
    });
    let saved = || {
        settings::load(&files.0.join("settings.toml"))
            .unwrap()
            .open
            .programs
    };
    assert_eq!(saved()["txt"], command);
    let all = json(cx);
    assert_eq!(all["opens_with"]["program"], "my-editor");
    assert_eq!(all["opens_with"]["is_system_default"], false);

    click(cx, "program");
    view.read_with(cx, |this, _| assert!(this.menu.is_some()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.menu.is_none()));
    view.update(cx, |this, cx| this.choose_program(None, cx));
    assert!(saved().is_empty());
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
    }

    fn set(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[gpui::test]
    fn describes_links_and_not_their_targets(cx: &mut TestAppContext) {
        let files = Files::new();
        symlink("a.txt", files.path("good")).unwrap();
        symlink("nowhere", files.path("bad")).unwrap();
        let (view, cx) = open_files(&files, &["bad"], cx);
        let all = json(cx);
        assert_eq!(
            (&all["kind"], &all["type"]),
            (&"link".into(), &"Broken link".into())
        );
        assert_eq!(all["link"]["target"], "nowhere");
        assert_eq!(all["link"]["target_exists"], false);
        assert!(cx.debug_bounds("choice Permissions").is_none());
        assert!(cx.debug_bounds("button Properties of the target").is_none());

        view.update(cx, |this, cx| {
            this.start.paths = vec![files.path("good")];
            this.read(cx);
        });
        cx.run_until_parked();
        assert_eq!(json(cx)["link"]["target_exists"], true);
        click(cx, "button Properties of the target");
        assert_eq!(cx.windows().len(), 2);
    }

    #[gpui::test]
    fn open_folder_is_never_a_link(cx: &mut TestAppContext) {
        let files = Files::new();
        symlink("sub", files.path("link")).unwrap();
        let mut start = files.start(&["link"]);
        start.is_open_folder = true;
        let (view, cx) = open_start(start, cx);
        view.read_with(cx, |this, _| {
            let item = this.report.single().unwrap();
            assert_eq!((item.class, &*item.name), (Class::Folder, "sub"));
        });
    }

    #[gpui::test]
    fn pipes_are_not_opened(cx: &mut TestAppContext) {
        let files = Files::new();
        let made = std::process::Command::new("mkfifo")
            .arg(files.path("pipe"))
            .status();
        assert!(made.unwrap().success());
        // Would wait forever.
        let (_, cx) = open_files(&files, &["pipe"], cx);
        let all = json(cx);
        assert_eq!(
            (&all["kind"], &all["type"]),
            (&"special".into(), &"Pipe".into())
        );
        assert!(all.get("signature").is_none());
    }

    #[gpui::test]
    fn files_without_permission(cx: &mut TestAppContext) {
        let files = Files::new();
        set(&files.path("a.txt"), 0);
        if fs::read(files.path("a.txt")).is_ok() {
            return; // Root can read everything.
        }
        let (view, cx) = open_files(&files, &["a.txt"], cx);
        assert_eq!(json(cx)["content_error"], "you do not have permission");
        click(cx, "choice Content");
        click(cx, "button Calculate");
        view.read_with(cx, |this, _| {
            assert_eq!(
                this.sums_error.as_deref(),
                Some("you do not have permission")
            );
        });

        // The folder cannot be written, so the window asks for another one.
        set(&files.path(""), 0o500);
        click(cx, "button Export JSON");
        assert!(cx.debug_bounds("path dialog").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("path dialog").is_none());
        assert_eq!(cx.windows().len(), 1);
        set(&files.path(""), 0o755);
    }

    #[gpui::test]
    fn changes_permissions_of_a_file(cx: &mut TestAppContext) {
        let files = Files::new();
        let path = files.path("a.txt");
        set(&path, 0o4644);
        let (view, cx) = open_files(&files, &["a.txt"], cx);
        click(cx, "choice Permissions");
        click(cx, "right 20");
        click(cx, "right 4");
        assert_eq!(mode(&path), 0o4644, "nothing happens before Apply");
        // Two clicks on the same box change nothing.
        click(cx, "right 1");
        click(cx, "right 1");
        click(cx, "button Reset");
        view.read_with(cx, |this, _| assert_eq!(this.mode, None));
        click(cx, "right 20");
        click(cx, "button Apply");
        assert_eq!(mode(&path) & 0o777, 0o664);
        assert_eq!(note(&view, cx), "Permissions changed");
        assert_eq!(json(cx)["permissions"]["text"], "rwSrw-r--");

        fs::remove_file(&path).unwrap();
        click(cx, "right 20");
        click(cx, "button Apply");
        assert!(note(&view, cx).contains("does not exist any more"));
    }

    #[gpui::test]
    fn asks_before_changing_everything_inside(cx: &mut TestAppContext) {
        let files = Files::new();
        symlink(files.path("a.txt"), files.path("sub/link")).unwrap();
        for (name, mode) in [("a.txt", 0o644), ("sub", 0o755), ("sub/deep", 0o755)] {
            set(&files.path(name), mode);
        }
        set(&files.path("sub/b"), 0o755);
        let (view, cx) = open_files(&files, &["sub"], cx);
        click(cx, "choice Permissions");
        click(cx, "right 40");
        click(cx, "right 4");
        click(cx, "inside");
        click(cx, "button Apply");
        assert!(cx.debug_bounds("question").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("question").is_none());
        assert_eq!(mode(&files.path("sub/deep")), 0o755);

        click(cx, "button Apply");
        click(cx, "button Change all");
        assert_eq!(
            note(&view, cx),
            "Permissions changed, also for 3 items inside"
        );
        assert_eq!(mode(&files.path("sub")), 0o711);
        assert_eq!(mode(&files.path("sub/deep")), 0o711);
        assert_eq!(mode(&files.path("sub/b")), 0o711);
        assert_eq!(mode(&files.path("a.txt")), 0o644, "links are left out");
    }
}

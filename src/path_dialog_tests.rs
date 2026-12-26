// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::cell::RefCell;
use std::fs;

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::icon::bundled;

type Answers = Rc<RefCell<Vec<Option<PathBuf>>>>;

/// home/{a, b/inner}, home/file.txt and home/.hidden
fn open(
    files: bool,
    cx: &mut TestAppContext,
) -> (PathBuf, Entity<PathDialog>, Answers, &mut VisualTestContext) {
    let root = std::env::temp_dir().join(format!("usrfm-dialog-{}", uuid::Uuid::now_v7()));
    for dir in ["a", "b/inner", ".hidden"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join("file.txt"), "").unwrap();
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        cx.bind_keys(crate::input::keys());
    });
    let start = root.clone();
    let (dialog, cx) = cx.add_window_view(|window, cx| {
        let icons = Rc::new(IconSet::new(&bundled(), &Default::default()));
        let wanted = Wanted {
            title: "Choose",
            button: "Take it",
            files,
        };
        let places = vec![("Start".into(), start.clone(), Icon::Home)];
        PathDialog::new(wanted, start, places, false, icons, window, cx)
    });
    let answers = Answers::default();
    cx.update(|_, cx| {
        let answers = answers.clone();
        cx.subscribe(&dialog, move |_, event, _| {
            answers.borrow_mut().push(match event {
                PathDialogEvent::Chosen(path) => Some(path.clone()),
                PathDialogEvent::Closed => None,
            });
        })
        .detach();
    });
    cx.run_until_parked();
    (root, dialog, answers, cx)
}

fn names(dialog: &Entity<PathDialog>, cx: &mut VisualTestContext) -> Vec<String> {
    dialog.read_with(cx, |dialog, _| {
        let name = |entry: &Entry| entry.name.to_string_lossy().into_owned();
        dialog.entries.iter().map(name).collect()
    })
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

#[gpui::test]
fn answers_with_the_open_or_the_selected_folder(cx: &mut TestAppContext) {
    let (root, dialog, answers, cx) = open(false, cx);
    assert_eq!(names(&dialog, cx), ["a", "b"]);
    click(cx, "button Take it");
    click(cx, "path 0");
    click(cx, "button Take it");
    // Typing a name selects it, Enter goes inside, Backspace comes back.
    keys(cx, "b");
    click(cx, "path 1");
    keys(cx, "enter");
    assert_eq!(names(&dialog, cx), ["inner"]);
    click(cx, "button Take it");
    keys(cx, "backspace");
    assert_eq!(dialog.read_with(cx, |dialog, _| dialog.selected), Some(1));
    keys(cx, "escape");
    assert_eq!(
        *answers.borrow(),
        [
            Some(root.clone()),
            Some(root.join("a")),
            Some(root.join("b")),
            None
        ]
    );
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn chooses_files(cx: &mut TestAppContext) {
    let (root, dialog, answers, cx) = open(true, cx);
    assert_eq!(names(&dialog, cx), ["a", "b", "file.txt"]);
    // A folder is no answer.
    keys(cx, "down");
    click(cx, "button Take it");
    assert!(answers.borrow().is_empty());
    keys(cx, "end enter");
    assert_eq!(*answers.borrow(), [Some(root.join("file.txt"))]);
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn makes_folders_and_takes_typed_paths(cx: &mut TestAppContext) {
    let (root, dialog, answers, cx) = open(false, cx);
    click(cx, "button New folder");
    cx.simulate_input("a");
    keys(cx, "enter");
    assert!(dialog.read_with(cx, |dialog, _| dialog.error.is_some()));
    cx.simulate_input("bc");
    click(cx, "button Create");
    assert!(root.join("abc").is_dir());
    click(cx, "button Take it");
    assert_eq!(*answers.borrow(), [Some(root.join("abc"))]);

    click(cx, "field dialog address");
    dialog.update(cx, |dialog, cx| {
        dialog
            .address
            .update(cx, |input, cx| input.select_all_text(cx));
    });
    cx.simulate_input("b/inner");
    keys(cx, "enter");
    assert_eq!(
        dialog.read_with(cx, |dialog, _| dialog.dir.clone()),
        root.join("b/inner")
    );
    // A wrong path says so and stays where it was.
    click(cx, "field dialog address");
    cx.simulate_input("nothing");
    keys(cx, "enter");
    dialog.read_with(cx, |dialog, _| {
        assert!(dialog.error.is_some());
        assert_eq!(dialog.dir, root.join("b/inner"));
    });
    fs::remove_dir_all(root).unwrap();
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The dialogs with real archives in temporary folders, and from the menu to the file list.

use std::fs;
use std::sync::atomic::AtomicUsize;

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::archive::{Facts, fake};
use crate::explorer::{Explorer, Page};
use crate::icon::bundled;
use crate::paths::Paths;
use crate::settings::IconSettings;

struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("usrfm-archive-ui-{id}-{count}"));
        fs::create_dir_all(root.join("files/photos/empty")).unwrap();
        fs::write(root.join("files/photos/a.txt"), "a").unwrap();
        fs::write(root.join("files/b.txt"), "b").unwrap();
        Self(root)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join("files").join(name)
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(self.0.join("files")).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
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

type Seen = Rc<std::cell::RefCell<Vec<String>>>;
type Opened<'a> = (Entity<ArchivePanel>, Seen, &'a mut VisualTestContext);

fn open(
    cx: &mut TestAppContext,
    make: impl FnOnce(Rc<IconSet>, &mut Window, &mut Context<ArchivePanel>) -> ArchivePanel,
) -> Opened<'_> {
    cx.executor().allow_parking();
    cx.update(|cx| cx.bind_keys(crate::input::keys()));
    let (panel, cx) = cx.add_window_view(|window, cx| {
        let icons = Rc::new(IconSet::new(&bundled(), &IconSettings::default()));
        make(icons, window, cx)
    });
    let seen = Seen::default();
    cx.update(|_, cx| {
        let seen = seen.clone();
        cx.subscribe(&panel, move |_, event, _| {
            seen.borrow_mut().push(match event {
                PanelEvent::Close => "close".into(),
                PanelEvent::Made(paths) => format!("made {}", archive::file_name(&paths[0])),
                PanelEvent::Open(path) => format!("open {}", archive::file_name(path)),
                PanelEvent::AskFolder(path) => format!("ask {}", archive::file_name(path)),
            });
        })
        .detach();
    });
    cx.run_until_parked();
    (panel, seen, cx)
}

/// The jobs run in real threads.
#[track_caller]
fn wait(cx: &mut VisualTestContext, mut is_done: impl FnMut(&mut VisualTestContext) -> bool) {
    for _ in 0..2000 {
        cx.run_until_parked();
        if is_done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("this takes too long");
}

#[track_caller]
fn wait_for_end(panel: &Entity<ArchivePanel>, cx: &mut VisualTestContext) {
    wait(cx, |cx| panel.read_with(cx, |panel, _| panel.job.is_none()));
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn compresses_with_a_password_and_extracts_again(cx: &mut TestAppContext) {
    let files = Files::new();
    let (paths, dir) = (vec![files.path("photos")], files.path(""));
    let (panel, seen, cx) = open(cx, |icons, window, cx| {
        ArchivePanel::ask_compress(paths, dir, icons, window, cx)
    });
    // The name is selected, so typing replaces it.
    cx.simulate_input("my photos");
    click(cx, "choice 7z");
    click(cx, "advanced");
    click(cx, "field password");
    cx.simulate_input("secret ");
    assert!(cx.debug_bounds("field repeat").is_some());
    click(cx, "button Compress");
    let problem = panel.read_with(cx, |panel, _| panel.problem.clone());
    assert_eq!(problem.unwrap(), "The two passwords are different.");
    click(cx, "field repeat");
    cx.simulate_input("secret ");
    click(cx, "hide names");
    click(cx, "field repeat");
    cx.simulate_keystrokes("enter");
    wait_for_end(&panel, cx);
    assert_eq!(*seen.borrow(), ["made my photos.7z"]);
    click(cx, "button Done");
    assert_eq!(files.names(), ["b.txt", "my photos.7z", "photos"]);

    fs::remove_dir_all(files.path("photos")).unwrap();
    let archives = vec![files.path("my photos.7z")];
    let (panel, seen, cx) = open(cx, |icons, window, cx| {
        ArchivePanel::ask_extract(archives, icons, window, cx)
    });
    wait(cx, |cx| {
        panel.read_with(cx, |panel, _| match &panel.work {
            Work::Extract(form) => form.summary.is_some(),
            Work::Compress(_) => false,
        })
    });
    // It says that it is encrypted before it starts. A wrong password is asked for again.
    click(cx, "field password");
    cx.simulate_input("secret");
    click(cx, "open after");
    click(cx, "button Extract");
    let is_asking = |panel: &ArchivePanel| {
        matches!(
            panel.stage,
            Stage::Asking(Question::Password { wrong: true, .. })
        )
    };
    wait(cx, |cx| panel.read_with(cx, |panel, _| is_asking(panel)));
    // The field has the focus and is empty again.
    cx.simulate_input("secret ");
    cx.simulate_keystrokes("enter");
    wait_for_end(&panel, cx);
    assert_eq!(
        *seen.borrow(),
        ["open my photos", "made my photos", "close"]
    );
    assert!(files.path("my photos/photos/empty").is_dir());
}

#[gpui::test]
fn names_follow_the_format_and_are_checked(cx: &mut TestAppContext) {
    let files = Files::new();
    fs::write(files.path("photos.zip"), "").unwrap();
    let (paths, dir) = (vec![files.path("photos")], files.path(""));
    let (panel, _, cx) = open(cx, |icons, window, cx| {
        ArchivePanel::ask_compress(paths, dir, icons, window, cx)
    });
    let name = |cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, cx| match &panel.work {
            Work::Compress(form) => form.name.text(cx),
            Work::Extract(_) => String::new(),
        })
    };
    assert_eq!(name(cx), "photos (2)");
    click(cx, "choice tar.zst");
    assert_eq!(name(cx), "photos");
    click(cx, "advanced");
    assert!(cx.debug_bounds("field password").is_none());
    click(cx, "choice zip");
    assert!(cx.debug_bounds("field password").is_some());

    let set_name = |text: &str, cx: &mut VisualTestContext| {
        click(cx, "field name");
        let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
        cx.simulate_keystrokes(if secondary.platform {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        cx.simulate_input(text);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    set_name("../a", cx);
    assert!(panel.read_with(cx, |panel, _| panel.problem.is_some()
        && panel.job.is_none()));
    // The ending is not doubled, and what is there stays.
    set_name("photos.zip", cx);
    wait_for_end(&panel, cx);
    let problem = panel.read_with(cx, |panel, _| panel.problem.clone());
    assert_eq!(
        problem.unwrap(),
        "photos.zip exists already. Choose another name."
    );
    assert_eq!(files.names(), ["b.txt", "photos", "photos.zip"]);
}

#[gpui::test]
fn asks_about_conflicts(cx: &mut TestAppContext) {
    let files = Files::new();
    let archives = vec![files.path("a.zip")];
    let (panel, seen, cx) = open(cx, |icons, window, cx| {
        ArchivePanel::ask_extract(archives, icons, window, cx)
    });
    let (job, events, answers) = fake();
    panel.update_in(cx, |panel, window, cx| panel.watch(job, window, cx));
    let facts = Facts {
        size: 5,
        modified: None,
    };
    let question = |can_replace| {
        Event::Ask(Question::Conflict {
            name: "a.txt".into(),
            folder: "files".into(),
            old: facts.clone(),
            new: facts.clone(),
            can_replace,
        })
    };
    events.try_send(question(false)).unwrap();
    cx.run_until_parked();
    assert!(cx.debug_bounds("button Replace").is_none());
    click(cx, "button Skip");
    events.try_send(question(true)).unwrap();
    cx.run_until_parked();
    click(cx, "for all");
    click(cx, "button Replace");
    let conflict = |choice, all| Answer::Conflict { choice, all };
    assert_eq!(answers.try_recv(), Ok(conflict(Choice::Skip, false)));
    assert_eq!(answers.try_recv(), Ok(conflict(Choice::Replace, true)));

    let huge = Question::Huge {
        archive: "a.zip".into(),
        packed: 10,
        size: 1 << 40,
        is_total: true,
    };
    events.try_send(Event::Ask(huge.clone())).unwrap();
    cx.run_until_parked();
    click(cx, "button Extract anyway");
    assert_eq!(answers.try_recv(), Ok(Answer::GoOn));

    // Enter does the safe thing.
    events.try_send(Event::Ask(huge)).unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(answers.is_closed());
    assert_eq!(
        *seen.borrow(),
        [""; 0],
        "it waits until everything is removed"
    );
    events.try_send(Event::Cancelled).unwrap();
    cx.run_until_parked();
    assert_eq!(*seen.borrow(), ["close"]);
}

#[gpui::test]
fn hidden_passwords_are_not_copied(cx: &mut TestAppContext) {
    let files = Files::new();
    let (paths, dir) = (vec![files.path("photos")], files.path(""));
    let (panel, _, cx) = open(cx, |icons, window, cx| {
        ArchivePanel::ask_compress(paths, dir, icons, window, cx)
    });
    click(cx, "advanced");
    click(cx, "field password");
    cx.simulate_input("sécret");
    // The cursor is behind the second dot.
    cx.simulate_keystrokes("home right right backspace");
    let text = |cx: &mut VisualTestContext| panel.read_with(cx, |p, cx| p.password.raw(cx));
    assert_eq!(text(cx), "scret");
    let mac = cx.update(|_, cx| Modifiers::secondary_key(cx)).platform;
    let keys = |keys: &str| {
        if mac {
            keys.replace("ctrl", "cmd")
        } else {
            keys.into()
        }
    };
    let copied = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    };
    cx.simulate_keystrokes(&keys("ctrl-a ctrl-c ctrl-x"));
    assert_eq!((copied(cx), text(cx).as_str()), (None, "scret"));
    click(cx, "show password");
    click(cx, "field password");
    cx.simulate_keystrokes(&keys("ctrl-a ctrl-c"));
    assert_eq!(copied(cx).as_deref(), Some("scret"));
}

#[gpui::test]
fn tab_stays_in_the_dialog(cx: &mut TestAppContext) {
    let files = Files::new();
    let (paths, dir) = (vec![files.path("photos")], files.path(""));
    let (panel, _, cx) = open(cx, |icons, window, cx| {
        ArchivePanel::ask_compress(paths, dir, icons, window, cx)
    });
    let mut folder_had_it = false;
    for _ in 0..30 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let panel = panel.read(cx);
            assert!(panel.focus.contains_focused(window, cx));
            folder_had_it |= panel.folder.input.focus_handle(cx).is_focused(window);
        });
    }
    assert!(folder_had_it);
}

// In the window

fn explorer<'a>(
    files: &Files,
    cx: &'a mut TestAppContext,
) -> (Entity<Explorer>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let paths = Paths {
        settings: files.0.join("config/settings.toml"),
        context_menu: files.0.join("config/context-menu"),
        state: files.0.join("state/state.db"),
        cache: files.0.join("cache"),
    };
    let page = Page::Folder(files.path(""));
    let (view, cx) =
        cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
    cx.run_until_parked();
    (view, cx)
}

#[gpui::test]
fn extracts_from_the_menu_and_selects_the_result(cx: &mut TestAppContext) {
    let files = Files::new();
    let packed = {
        let request = Compress {
            paths: vec![files.path("photos"), files.path("b.txt")],
            folder: files.path(""),
            name: "x.zip".into(),
            format: NewFormat::Zip,
            level: Level::Fast,
            dictionary: Dictionary::Auto,
            solid: Solid::Off,
            password: None,
            hide_names: false,
        };
        let job = archive::compress(request);
        while job.events.recv_blocking().is_ok() {}
        files.path("x.zip")
    };
    fs::remove_dir_all(files.path("photos")).unwrap();
    fs::remove_file(files.path("b.txt")).unwrap();
    let (view, cx) = explorer(&files, cx);
    let run = |own_folder, cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.extract_files(std::slice::from_ref(&packed), own_folder, window, cx);
        });
        let is_done = |view: &Explorer| !view.has_archive_dialog();
        wait(cx, |cx| view.read_with(cx, |view, _| is_done(view)));
    };
    run(false, cx);
    wait(cx, |cx| {
        view.read_with(cx, |view, _| view.selected_names() == ["photos", "b.txt"])
    });
    run(true, cx);
    wait(cx, |cx| {
        view.read_with(cx, |view, _| view.selected_names() == ["x"])
    });
    assert_eq!(files.names(), ["b.txt", "photos", "x", "x.zip"]);

    // Now everything is there already, so it asks, and Escape leaves it all as it is.
    view.update_in(cx, |view, window, cx| {
        view.extract_files(std::slice::from_ref(&packed), false, window, cx);
    });
    wait(cx, |cx| cx.debug_bounds("button Keep both").is_some());
    cx.simulate_keystrokes("escape");
    wait(cx, |cx| {
        view.read_with(cx, |view, _| !view.has_archive_dialog())
    });
    assert_eq!(files.names(), ["b.txt", "photos", "x", "x.zip"]);
}

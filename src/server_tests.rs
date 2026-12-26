// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Servers in a test window: the form, the sidebar, folders, questions and opened files. All
//! servers run in this process.

use std::fs;

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};

use super::*;
use crate::file_ops::Choice;
use crate::remote::test_servers::{Folder, FtpServer, Line, PASSWORD, SshServer, USER};
use crate::remote::{Kind, secrets, server::Server};
use crate::settings::View as Look;

/// The files of a server, and beside them those of this computer.
struct Place {
    /// `home` is on the server, `here` on this computer.
    folder: Folder,
    config: Folder,
    line: Line,
    kind: Kind,
}

impl Place {
    fn new(kind: Kind) -> Self {
        let folder = Folder::new();
        for (name, content) in [
            ("home/docs/deep/x.txt", "x"),
            ("home/docs/y.txt", "yy"),
            ("home/a.txt", "one"),
            ("home/b.txt", "two"),
            ("home/.hidden", ""),
            ("here/local.txt", "local"),
        ] {
            folder.write(name, content);
        }
        let port = match kind {
            Kind::Sftp => SshServer::new(&folder.0).start(),
            _ => FtpServer::new(&folder.0).start(),
        };
        Self {
            folder,
            config: Folder::new(),
            line: Line::to(port),
            kind,
        }
    }

    fn key(&self) -> String {
        format!(
            "{}://{USER}@127.0.0.1:{}",
            self.kind.scheme(),
            self.line.port
        )
    }

    fn at(&self, path: &str) -> PathBuf {
        PathBuf::from(format!("{}{path}", self.key()))
    }

    /// An entry in the sidebar.
    fn save(&self) {
        let text = format!(
            "name = \"Box\"\nurl = \"{}\"\nsign-in = \"password\"\n",
            self.key()
        );
        self.config.write("config/sidebar/1-box.toml", text);
    }

    /// Signs in without the window.
    fn sign_in(&self) {
        let secret = || secrets::Secret::new(PASSWORD);
        let address = self.at("/home");
        if let Err(Error::UnknownKey(key)) = pool::answer(&address, secret(), false) {
            crate::remote::host_keys::accept(&key).unwrap();
            pool::answer(&address, secret(), false).unwrap().unwrap();
        }
    }

    fn open<'a>(
        &self,
        page: Page,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Explorer>, &'a mut VisualTestContext) {
        cx.executor().allow_parking();
        let config = |path: &str| self.config.0.join(path);
        let paths = Paths {
            settings: config("config/settings.toml"),
            context_menu: config("config/context-menu"),
            state: config("state/state.db"),
            cache: config("cache"),
        };
        let (view, cx) =
            cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
        cx.simulate_resize(size(px(1200.), px(1000.)));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (view, cx)
    }
}

type View = Entity<Explorer>;

/// Servers answer outside of the test scheduler.
fn wait(cx: &mut VisualTestContext, what: &str, is_done: impl Fn(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if is_done(cx) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "no end: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for(cx: &mut VisualTestContext, name: &'static str) {
    wait(cx, name, |cx| cx.debug_bounds(name).is_some());
}

fn names(view: &View, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let shown = this.shown.iter();
        let name = |&ix: &usize| this.entries[ix].name.to_string_lossy().into_owned();
        shown.map(name).collect()
    })
}

/// Until the folder shows these names.
fn wait_names(view: &View, cx: &mut VisualTestContext, wanted: &[&str]) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        let loading = view.read_with(cx, |this, _| this.loading);
        if !loading && names(view, cx) == wanted {
            return;
        }
        if start.elapsed() > Duration::from_secs(15) {
            let error = view.read_with(cx, |this, _| this.error.clone());
            panic!("{:?} {error:?}, not {wanted:?}", names(view, cx));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let place = cx.debug_bounds(name);
    let place = place.unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(place.center(), Modifiers::default());
    cx.run_until_parked();
}

fn right_click(cx: &mut VisualTestContext, name: &'static str) {
    let place = cx.debug_bounds(name).unwrap().center();
    cx.simulate_mouse_down(place, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(place, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

/// Writes into a field of the form.
fn fill(cx: &mut VisualTestContext, field: &'static str, text: &str) {
    click(cx, field);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn select(view: &View, cx: &mut VisualTestContext, name: &str) {
    let ix = names(view, cx)
        .iter()
        .position(|known| known == name)
        .unwrap();
    view.update(cx, |this, cx| this.select_only(ix, cx));
    cx.run_until_parked();
}

fn page(view: &View, cx: &mut VisualTestContext) -> Page {
    view.read_with(cx, |this, _| this.page.clone())
}

fn dispatch(view: &View, cx: &mut VisualTestContext, action: impl gpui::Action) {
    let focus = view.read_with(cx, |this, _| this.focus.clone());
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn running(view: &View, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |this, cx| this.work.operations.read(cx).running.len())
}

fn problem(view: &View, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |this, _| this.problem.clone())
}

const HOME: [&str; 3] = ["docs", "a.txt", "b.txt"];

#[gpui::test]
fn a_server_is_added_with_the_form(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    let (view, cx) = place.open(Page::Computer, cx);
    cx.update(|window, cx| view.update(cx, |this, cx| this.add_server(None, window, cx)));
    wait_for(cx, "server form");
    // Nothing is filled in, so it stays open and says what is missing.
    click(cx, "button Add");
    assert!(cx.debug_bounds("server problem").is_some());
    fill(cx, "server field Host", "127.0.0.1");
    assert!(cx.debug_bounds("server problem").is_none());
    let port: &'static str = place.line.port.to_string().leak();
    fill(cx, "server field Port", port);
    fill(cx, "server field User", USER);
    fill(cx, "server field Secret", "wrong password");
    fill(cx, "server field Name", "Box");
    click(cx, "server icon Music");

    // The key is shown before the password goes anywhere.
    click(cx, "button Test connection");
    wait_for(cx, "server key");
    click(cx, "button Trust this key");
    wait_for(cx, "server problem");
    fill(cx, "server field Secret", PASSWORD);
    click(cx, "button Test connection");
    wait(cx, "the test", |cx| {
        cx.debug_bounds("server test").is_some() && cx.debug_bounds("server problem").is_none()
    });
    click(cx, "button Add");
    wait_names(&view, cx, &HOME);
    assert_eq!(page(&view, cx), Page::Remote(place.at("/home")));
    assert!(cx.debug_bounds("server state Connected").is_some());

    let file = place.config.0.join("config/sidebar");
    let files = fs::read_dir(file).unwrap().flatten();
    let texts: Vec<_> = files
        .map(|file| fs::read_to_string(file.path()).unwrap())
        .collect();
    assert_eq!(texts.len(), 1);
    assert!(
        texts[0].contains(&format!("url = \"{}\"", place.key())),
        "{}",
        texts[0]
    );
    assert!(texts[0].contains("name = \"Box\"") && texts[0].contains("icon = \"music\""));
    assert!(!texts[0].contains("password\"\n") || !texts[0].contains(PASSWORD));
    wait(cx, "the password store", |_| {
        secrets::load(&place.key()) == Ok(Some(secrets::Secret::new(PASSWORD)))
    });

    // The entry can be changed and removed. Then its password is gone too.
    let item = view.read_with(cx, |this, _| this.own.files.all().next().unwrap().clone());
    let row: &'static str = format!("own {}", item.file.display()).leak();
    right_click(cx, row);
    click(cx, "menu Edit server…");
    wait_for(cx, "server form");
    click(cx, "button Cancel");
    let item = view.read_with(cx, |this, _| this.own.files.all().next().unwrap().clone());
    cx.update(|window, cx| view.update(cx, |this, cx| this.edit_server(&item, window, cx)));
    wait_for(cx, "server form");
    fill(cx, "server field Name", "Other");
    click(cx, "button Save");
    let item = view.read_with(cx, |this, _| this.own.files.all().next().unwrap().clone());
    assert_eq!(item.name, "Other");
    assert_eq!(item.server().unwrap().key(), place.key());
    // For another user the old password is of no use any more.
    cx.update(|window, cx| view.update(cx, |this, cx| this.edit_server(&item, window, cx)));
    wait_for(cx, "server form");
    fill(cx, "server field User", "nobody");
    fill(cx, "server field Secret", "nothing");
    click(cx, "button Save");
    let key = place.key().replace(USER, "nobody");
    wait(cx, "the new password", |_| {
        secrets::load(&key) == Ok(Some(secrets::Secret::new("nothing")))
    });
    wait(cx, "forgetting", |_| {
        secrets::load(&place.key()) == Ok(None)
    });
    let item = view.read_with(cx, |this, _| this.own.files.all().next().unwrap().clone());
    view.update(cx, |this, cx| this.remove_entry(&item.file, cx));
    wait(cx, "forgetting", |_| secrets::load(&key) == Ok(None));
}

#[gpui::test]
fn asks_for_the_key_and_then_the_password(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    place.save();
    let (view, cx) = place.open(Page::Computer, cx);
    wait_for(cx, "own 1-box.toml");
    click(cx, "own 1-box.toml");
    wait_for(cx, "server key");
    // Not now: the page says why it is empty, and asks again when wanted.
    click(cx, "button Cancel");
    assert!(cx.debug_bounds("server question").is_none());
    click(cx, "button Look at the key");
    wait_for(cx, "server key");
    click(cx, "button Trust this key");
    wait(cx, "the password question", |cx| {
        cx.debug_bounds("server question").is_some() && cx.debug_bounds("server key").is_none()
    });
    cx.simulate_input("wrong");
    cx.simulate_keystrokes("enter");
    wait_for(cx, "server problem");
    cx.simulate_input(PASSWORD);
    cx.simulate_keystrokes("enter");
    wait_names(&view, cx, &HOME);
    assert!(cx.debug_bounds("server question").is_none());
    assert_eq!(page(&view, cx), Page::Remote(place.at("/home")));
    // The keys belong to the files again.
    cx.simulate_keystrokes("down");
    assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 1);
}

#[gpui::test]
fn walks_through_folders(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    place.sign_in();
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    assert!(cx.debug_bounds("server note").is_some());
    assert!(cx.debug_bounds("preview pane button").is_none());
    select(&view, cx, "docs");
    dispatch(&view, cx, Open);
    wait_names(&view, cx, &["deep", "y.txt"]);
    dispatch(&view, cx, GoUp);
    wait_names(&view, cx, &HOME);
    dispatch(&view, cx, GoBack);
    wait_names(&view, cx, &["deep", "y.txt"]);
    dispatch(&view, cx, GoForward);
    wait_names(&view, cx, &HOME);
    dispatch(&view, cx, GoUp);
    wait_names(&view, cx, &["here", "home"]);
    dispatch(&view, cx, GoUp);
    assert_eq!(page(&view, cx), Page::Computer);

    // A typed address, also of a file, and one that is wrong.
    for (text, wanted) in [
        (format!("{}/home/docs", place.key()), "/home/docs"),
        (format!("{}/home/a.txt", place.key()), "/home"),
        ("docs".into(), "/home/docs"),
    ] {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.edit_address(&EditAddress, window, cx);
                let (input, _) = this.address.as_ref().unwrap();
                input.update(cx, |input, cx| input.set_text(text.clone(), cx));
                this.submit_address(window, cx);
            });
        });
        let wanted = Page::Remote(place.at(wanted));
        wait(cx, &text, |cx| page(&view, cx) == wanted);
        wait(cx, &text, |cx| view.read_with(cx, |this, _| !this.loading));
    }
    view.update(cx, |this, cx| {
        this.go(Page::Remote(place.at("/nothing")), cx)
    });
    wait_for(cx, "server help");
    let error = view.read_with(cx, |this, _| this.error.clone());
    assert_eq!(error.unwrap(), "Cannot open this folder: it does not exist");
}

#[gpui::test]
fn views_search_and_open_folders_in_place(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Ftp);
    place.sign_in();
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    for look in [Look::List, Look::Grid, Look::Gallery, Look::Details] {
        view.update(cx, |this, cx| this.set_view(look, cx));
        cx.run_until_parked();
        assert_eq!(names(&view, cx), HOME);
    }
    view.update(cx, |this, cx| {
        this.toggle_folder(place.at("/home/docs"), cx);
    });
    wait_names(&view, cx, &["docs", "deep", "y.txt", "a.txt", "b.txt"]);
    dispatch(&view, cx, Refresh);
    wait_names(&view, cx, &["docs", "deep", "y.txt", "a.txt", "b.txt"]);
    dispatch(&view, cx, ToggleHidden);
    assert!(names(&view, cx).contains(&".hidden".to_string()));
    dispatch(&view, cx, StartSearch);
    cx.simulate_input("b.t");
    wait_names(&view, cx, &["b.txt"]);
    assert!(cx.debug_bounds("choice Subfolders too").is_none());
    // Nothing that needs a local file does anything strange.
    dispatch(&view, cx, QuickLook);
    dispatch(&view, cx, ShowProperties);
    dispatch(&view, cx, OpenTerminal);
    dispatch(&view, cx, TogglePreviewPane);
    dispatch(&view, cx, SendWormhole);
    assert_eq!(problem(&view, cx), None);
    assert!(view.read_with(cx, |this, _| this.wormhole.is_none()));
}

#[gpui::test]
fn names_new_things_and_renames(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    place.sign_in();
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    dispatch(&view, cx, NewFolder);
    wait_for(cx, "rename field");
    cx.simulate_input("ä new");
    cx.simulate_keystrokes("enter");
    wait_names(&view, cx, &["docs", "ä new", "a.txt", "b.txt"]);
    assert!(place.folder.0.join("home/ä new").is_dir());

    select(&view, cx, "a.txt");
    dispatch(&view, cx, RenameFile);
    cx.simulate_input("b");
    assert!(cx.debug_bounds("rename problem").is_some());
    cx.simulate_input("c");
    cx.simulate_keystrokes("enter");
    wait_names(&view, cx, &["docs", "ä new", "b.txt", "bc.txt"]);
    // Someone else has made this file, and the list does not know it yet.
    place.folder.write("home/taken.txt", "keep");
    select(&view, cx, "bc.txt");
    dispatch(&view, cx, RenameFile);
    cx.simulate_input("taken");
    cx.simulate_keystrokes("enter");
    wait_for(cx, "rename problem");
    assert_eq!(place.folder.read("home/taken.txt"), "keep");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    dispatch(&view, cx, Undo);
    assert_eq!(
        problem(&view, cx).unwrap(),
        "Changes on a server cannot be undone"
    );
}

#[gpui::test]
fn copies_and_moves_with_the_clipboard(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Ftp);
    place.sign_in();
    let here = place.folder.0.join("here");
    let (view, cx) = place.open(Page::Folder(here.clone()), cx);
    wait_names(&view, cx, &["local.txt"]);
    select(&view, cx, "local.txt");
    dispatch(&view, cx, CopyFiles);
    view.update(cx, |this, cx| this.go(Page::Remote(place.at("/home")), cx));
    wait_names(&view, cx, &HOME);
    dispatch(&view, cx, PasteFiles);
    wait_names(&view, cx, &["docs", "a.txt", "b.txt", "local.txt"]);
    assert_eq!(place.folder.read("home/local.txt"), "local");

    // Cut there, paste here.
    view.update(cx, |this, cx| {
        this.select_only(0, cx);
    });
    dispatch(&view, cx, CutFiles);
    view.update(cx, |this, cx| this.go(Page::Folder(here), cx));
    wait_names(&view, cx, &["local.txt"]);
    dispatch(&view, cx, PasteFiles);
    wait_names(&view, cx, &["docs", "local.txt"]);
    assert_eq!(place.folder.read("here/docs/deep/x.txt"), "x");
    wait(cx, "the move", |cx| running(&view, cx) == 0);
    assert!(!place.folder.has("home/docs"));

    // The same name: nothing is replaced without a question.
    select(&view, cx, "local.txt");
    dispatch(&view, cx, CopyFiles);
    view.update(cx, |this, cx| this.go(Page::Remote(place.at("/home")), cx));
    wait_names(&view, cx, &["a.txt", "b.txt", "local.txt"]);
    dispatch(&view, cx, PasteFiles);
    wait_for(cx, "operations dialog");
    click(cx, "button Keep both");
    wait_names(&view, cx, &["a.txt", "b.txt", "local (2).txt", "local.txt"]);
}

#[gpui::test]
fn dragging_between_computers_copies(cx: &mut TestAppContext) {
    let home = PathBuf::from("/home/me/a");
    let one = PathBuf::from("sftp://me@one/a");
    let other = PathBuf::from("sftp://me@two/b");
    assert!(leaves_home(&home, &one) && leaves_home(&one, &home) && leaves_home(&one, &other));
    assert!(!leaves_home(&one, Path::new("sftp://me@one/b/c")));
    assert!(!leaves_home(&home, Path::new("/mnt")));
    let place = Place::new(Kind::Sftp);
    place.sign_in();
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    select(&view, cx, "a.txt");
    let from = cx.debug_bounds("grip 1").unwrap().center();
    let to = cx.debug_bounds("grip 0").unwrap().center();
    let (left, none) = (Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + gpui::point(px(6.), px(0.)), left, none);
    cx.simulate_mouse_move(to, left, none);
    cx.simulate_mouse_move(to + gpui::point(px(1.), px(0.)), left, none);
    cx.run_until_parked();
    assert!(cx.debug_bounds("drag label").is_some());
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    // On the same server it is a move.
    wait_names(&view, cx, &["docs", "b.txt"]);
    assert!(place.folder.has("home/docs/a.txt"));
}

#[gpui::test]
fn deletes_only_after_the_question(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    place.sign_in();
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    select(&view, cx, "docs");
    dispatch(&view, cx, MoveToTrash);
    wait_for(cx, "server question");
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("server question").is_none());
    dispatch(&view, cx, MoveToTrash);
    // The button only works when it is known how much it is.
    wait(cx, "counting", |cx| {
        if cx.debug_bounds("button Delete").is_some() {
            click(cx, "button Delete");
        }
        cx.debug_bounds("server question").is_none()
    });
    wait_names(&view, cx, &["a.txt", "b.txt"]);
    assert!(!place.folder.has("home/docs"));
}

#[gpui::test]
fn a_lost_server_can_be_tried_again(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    place.save();
    place.sign_in();
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    place.line.cut(true);
    dispatch(&view, cx, Refresh);
    wait_for(cx, "button Try again");
    let error = view.read_with(cx, |this, _| this.error.clone());
    assert_eq!(error.unwrap(), "127.0.0.1 cannot be reached");
    place.line.cut(false);
    click(cx, "button Try again");
    wait_names(&view, cx, &HOME);
    assert!(cx.debug_bounds("server help").is_none());
}

fn files(view: &View, cx: &mut VisualTestContext) -> Entity<OpenedFiles> {
    view.read_with(cx, |this, _| this.servers.files.clone())
}

#[gpui::test]
fn a_changed_file_is_offered_and_uploaded(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    place.sign_in();
    // Opening starts this program instead of a real one.
    place.config.write(
        "config/settings.toml",
        "[open.programs]\ntxt = [\"true\", \"{path}\"]\n",
    );
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    select(&view, cx, "a.txt");
    dispatch(&view, cx, Open);
    let all = files(&view, cx);
    let copies = |cx: &mut VisualTestContext| all.read_with(cx, |all, _| all.files.len());
    wait(cx, "the copy", |cx| copies(cx) == 1);
    let copy = all.read_with(cx, |all, _| all.files[0].file.path.clone());
    assert_eq!(fs::read_to_string(&copy).unwrap(), "one");
    assert!(cx.debug_bounds("changed files").is_none());

    let look = |cx: &mut VisualTestContext| {
        all.update(cx, |all, cx| all.look(cx));
        cx.run_until_parked();
    };
    fs::write(&copy, "changed here").unwrap();
    look(cx);
    // Never by itself.
    assert!(cx.debug_bounds("changed files").is_some());
    assert_eq!(place.folder.read("home/a.txt"), "one");
    // Opening it again does not lose the change.
    dispatch(&view, cx, Open);
    std::thread::sleep(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(
        (copies(cx), fs::read_to_string(&copy).unwrap().len()),
        (1, 12)
    );

    let quiet = |cx: &mut VisualTestContext| {
        wait(cx, "the upload", |cx| {
            all.read_with(cx, |all, _| {
                all.files.iter().all(|file| file.upload.is_none())
            })
        });
    };
    click(cx, "button Upload changes");
    quiet(cx);
    assert_eq!(place.folder.read("home/a.txt"), "changed here");
    assert!(cx.debug_bounds("changed files").is_none());

    // Not now, until the next time it is saved.
    fs::write(&copy, "second").unwrap();
    look(cx);
    click(cx, "button Not now");
    look(cx);
    assert!(cx.debug_bounds("changed files").is_none());
    fs::write(&copy, "third one").unwrap();
    look(cx);
    // Someone else was faster: a question, and skipping keeps the offer.
    place.folder.write("home/a.txt", "from someone else");
    click(cx, "button Upload changes");
    wait_for(cx, "operations dialog");
    click(cx, "button Skip");
    quiet(cx);
    assert!(cx.debug_bounds("changed files").is_some());
    click(cx, "button Upload changes");
    wait_for(cx, "operations dialog");
    let operations = view.read_with(cx, |this, _| this.work.operations.clone());
    let id = operations.read_with(cx, |all, _| all.running[0].id);
    operations.update(cx, |all, cx| all.answer(id, Choice::Replace, false, cx));
    quiet(cx);
    assert_eq!(place.folder.read("home/a.txt"), "third one");
}

#[gpui::test]
fn the_menu_has_only_what_works_there(cx: &mut TestAppContext) {
    let place = Place::new(Kind::Sftp);
    place.sign_in();
    let (view, cx) = place.open(Page::Remote(place.at("/home")), cx);
    wait_names(&view, cx, &HOME);
    right_click(cx, "row 1");
    assert!(cx.debug_bounds("menu Delete…").is_some());
    assert!(cx.debug_bounds("menu Open").is_some());
    for name in [
        "menu Move to trash",
        "menu Open in terminal",
        "menu Properties",
    ] {
        assert!(cx.debug_bounds(name).is_none(), "{name}");
    }
    click(cx, "menu Delete…");
    wait_for(cx, "server question");
}

#[test]
fn addresses_carry_no_password() {
    let server = Server {
        host: "host".into(),
        user: "me".into(),
        ..Server::default()
    };
    assert_eq!(server.start(), Path::new("sftp://me@host/~"));
    assert!(
        matches!(pool::complete("sftp://me:hunter2@host/"), Some(Err(text)) if !text.contains("hunter2"))
    );
    assert!(pool::complete("/home/me").is_none());
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Plugins in a test window. The programs are written for a Unix shell.
#![cfg(unix)]

use std::fs;

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::plugins::State;
use crate::settings_page::Category;

struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("usrfm-plug-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(root.join("files/sub")).unwrap();
        for name in ["a.txt", "b.txt", "c.bin"] {
            fs::write(root.join("files").join(name), name).unwrap();
        }
        // Not text, so usrfm has no preview.
        fs::write(root.join("files/c.bin"), [0, 159, 146, 150, 0, 1]).unwrap();
        Self(root)
    }

    /// A plugin whose program is a loop in the shell with these answers, switched on.
    fn plugin(&self, id: &str, manifest: &str, answers: &str) {
        let dir = self.0.join("config/plugins").join(id);
        fs::create_dir_all(&dir).unwrap();
        let start = format!("name = \"The {id}\"\ncommand = [\"sh\", \"main.sh\"]\n");
        fs::write(dir.join("plugin.toml"), start + manifest).unwrap();
        let script = format!(
            r#"n=0
echo start >> starts
while read -r line; do
  n=$((n+1))
  echo "$line" >> asked
  case "$line" in
    *'"method":"hello"'*) echo "{{\"id\":$n,\"result\":{{\"protocol\":1}}}}" ;;
    {answers}
  esac
done
"#
        );
        fs::write(dir.join("main.sh"), script).unwrap();
        let path = self.0.join("config/settings.toml");
        let mut settings = settings::load(&path).unwrap();
        settings.plugins.on.push(id.into());
        settings::save(&path, &settings).unwrap();
    }

    fn settings(&self, change: impl FnOnce(&mut Settings)) {
        let path = self.0.join("config/settings.toml");
        let mut settings = settings::load(&path).unwrap();
        change(&mut settings);
        settings::save(&path, &settings).unwrap();
    }

    fn asked(&self, id: &str) -> Vec<serde_json::Value> {
        let path = self.0.join("config/plugins").join(id).join("asked");
        let text = fs::read_to_string(path).unwrap_or_default();
        let lines = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok());
        lines
            .filter(|line: &serde_json::Value| line["method"] != "hello")
            .map(|line| line["params"].clone())
            .collect()
    }

    fn starts(&self, id: &str) -> usize {
        let path = self.0.join("config/plugins").join(id).join("starts");
        fs::read_to_string(path).unwrap_or_default().lines().count()
    }

    fn open<'a>(
        &self,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Explorer>, &'a mut VisualTestContext) {
        cx.executor().allow_parking();
        let paths = Paths {
            settings: self.0.join("config/settings.toml"),
            context_menu: self.0.join("config/context-menu"),
            state: self.0.join("state/state.db"),
            cache: self.0.join("cache"),
        };
        let page = Page::Folder(self.0.join("files"));
        let (view, cx) =
            cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
        cx.run_until_parked();
        (view, cx)
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Lets the programs work until something is true.
#[track_caller]
fn wait(
    view: &Entity<Explorer>,
    cx: &mut VisualTestContext,
    mut is_done: impl FnMut(&Explorer, &gpui::App) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        cx.run_until_parked();
        if view.read_with(cx, &mut is_done) {
            return;
        }
        cx.executor().advance_clock(Duration::from_millis(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("this did not happen");
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn switch_part(view: &Entity<Explorer>, cx: &mut VisualTestContext, id: &str, on: bool) {
    let info = parts::PARTS.iter().find(|info| info.id == id).unwrap();
    view.update(cx, |this, cx| {
        this.change_now(|all| parts::switch(info, on, &mut all.plugins), cx)
    });
    cx.run_until_parked();
}

fn text(this: &Explorer, column: PluginColumn, name: &str) -> String {
    let entry = this.entries.iter().find(|entry| entry.name == name);
    this.plugin_value(column, entry.unwrap())
}

/// Always the same three values for three or four files.
const COLUMN: &str = "[[columns]]\nid = \"a\"\ntitle = \"A\"\n";

#[gpui::test]
fn a_column_is_filled_and_sorted(cx: &mut TestAppContext) {
    let files = Files::new();
    let sort = format!("{COLUMN}sort = \"number\"");
    let answer = r#"*) echo "{\"id\":$n,\"result\":{\"values\":[null,\"10\",\"9\",{\"text\":\"x\",\"sort\":-1}]}}" ;;"#;
    files.plugin("one", &sort, answer);
    let column = PluginColumn::new("one/a");
    files.settings(|s| s.columns.shown.push(Column::Plugin(column)));
    let (view, cx) = files.open(cx);
    wait(&view, cx, |this, _| text(this, column, "a.txt") == "10");
    view.read_with(cx, |this, _| {
        assert_eq!(text(this, column, "sub"), "");
        assert_eq!(text(this, column, "c.bin"), "x");
    });
    click(cx, "column A");
    wait(&view, cx, |this, _| this.plugins.asking.is_empty());
    let names = |this: &Explorer| {
        let name = |&ix: &usize| this.entries[ix].name.to_string_lossy().into_owned();
        this.shown.iter().map(name).collect::<Vec<_>>()
    };
    view.read_with(cx, |this, _| {
        assert_eq!(names(this), ["sub", "c.bin", "b.txt", "a.txt"]);
    });
    // Known values are not asked again when the folder is read again.
    view.update(cx, |this, cx| this.read_folder(cx));
    wait(&view, cx, |this, _| {
        !this.loading && this.plugins.asking.is_empty()
    });
    assert_eq!(files.asked("one").len(), 1);
    // The user can ask for it.
    cx.simulate_keystrokes("f5");
    wait(&view, cx, |this, _| {
        !this.loading && this.plugins.asking.is_empty() && files.asked("one").len() == 2
    });
    // The plugin is switched off, and the settings keep its column.
    view.update(cx, |this, cx| {
        this.change_now(|settings| settings.plugins.on.clear(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("column A").is_none());
    let saved = settings::load(&files.0.join("config/settings.toml")).unwrap();
    assert!(saved.columns.shown.contains(&Column::Plugin(column)));
}

#[gpui::test]
fn asks_for_the_screen_first(cx: &mut TestAppContext) {
    let files = Files::new();
    for ix in 0..3000 {
        fs::write(files.0.join("files").join(format!("f{ix:04}")), "").unwrap();
    }
    // The answer does not matter here, only what is asked.
    files.plugin(
        "one",
        COLUMN,
        r#"*) echo "{\"id\":$n,\"error\":\"no\"}" ;;"#,
    );
    let column = PluginColumn::new("one/a");
    files.settings(|s| s.columns.shown.push(Column::Plugin(column)));
    let (view, cx) = files.open(cx);
    wait(&view, cx, |this, _| {
        this.plugins.asking.is_empty() && !files.asked("one").is_empty()
    });
    let count = |files: &Files| {
        let asked = files.asked("one");
        let paths = asked
            .iter()
            .map(|one| one["paths"].as_array().unwrap().len());
        paths.sum::<usize>()
    };
    let on_screen = view.read_with(cx, |this, _| this.plugins.on_screen.len());
    assert_eq!(count(&files), on_screen);
    assert!(on_screen < 100);
    // Sorting needs all of them.
    click(cx, "column A");
    wait(&view, cx, |this, _| {
        this.plugins.asking.is_empty() && !this.plugins.complete.is_empty()
    });
    assert_eq!(count(&files), 3004);
    view.read_with(cx, |this, cx| {
        // Errors in answers do not switch it off.
        assert!(this.plugins.host.read(cx).is_ready("one"));
    });
}

#[gpui::test]
fn leaving_takes_questions_back(cx: &mut TestAppContext) {
    let files = Files::new();
    files.plugin(
        "one",
        COLUMN,
        "*) sleep 0.3; echo \"{\\\"id\\\":$n,\\\"error\\\":\\\"no\\\"}\" ;;",
    );
    let column = PluginColumn::new("one/a");
    files.settings(|s| s.columns.shown.push(Column::Plugin(column)));
    let (view, cx) = files.open(cx);
    for ix in 0..20 {
        let dir = files.0.join(format!("many/{ix}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("file"), "").unwrap();
        view.update(cx, |this, cx| this.go(Page::Folder(dir), cx));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
    }
    let last = files.0.join("many/19/file");
    let last = last.to_str().unwrap();
    wait(&view, cx, |this, _| {
        let asked = files.asked("one");
        this.plugins.asking.is_empty() && asked.iter().any(|one| one["paths"][0] == last)
    });
    // The first one was already sent, and one more can have been.
    assert!(
        files.asked("one").len() <= 4,
        "{}",
        files.asked("one").len()
    );
}

#[gpui::test]
fn gives_up_after_a_few_crashes(cx: &mut TestAppContext) {
    let files = Files::new();
    files.plugin("one", COLUMN, "*) echo oh no >&2; exit 1 ;;");
    let column = PluginColumn::new("one/a");
    files.settings(|s| s.columns.shown.push(Column::Plugin(column)));
    let (view, cx) = files.open(cx);
    for _ in 0..6 {
        wait(&view, cx, |this, _| {
            !this.loading && this.plugins.asking.is_empty()
        });
        cx.simulate_keystrokes("f5");
    }
    wait(&view, cx, |this, cx| {
        matches!(this.plugins.host.read(cx).state("one"), State::GaveUp(_))
    });
    assert_eq!(files.starts("one"), 3);
    view.read_with(cx, |this, _| {
        let problem = this.problem.as_ref().unwrap();
        assert!(
            problem.contains("The one was switched off for now"),
            "{problem}"
        );
        assert!(problem.contains("exit code 1"), "{problem}");
    });
    // Its log is on the settings page, and loading it again is another try.
    view.update(cx, |this, cx| {
        this.settings_view.category = Category::Plugins;
        this.go(Page::Settings, cx);
    });
    cx.run_until_parked();
    click(cx, "log one");
    view.read_with(cx, |this, cx| {
        let log = this.plugins.host.read(cx).log("one");
        assert!(log.contains(&"oh no".to_string()), "{log:?}");
    });
    click(cx, "button Reload");
    view.read_with(cx, |this, cx| {
        assert_eq!(this.plugins.host.read(cx).state("one"), State::Ready);
    });
}

const ACTION: &str = "[[actions]]\nid = \"go\"\nname = \"Go\"\nshow_for = \"files\"\n\
                      key = \"ctrl-alt-g\"\n";

#[gpui::test]
fn an_action_asks_and_selects(cx: &mut TestAppContext) {
    let files = Files::new();
    let answers = r#"
    *'"answer":"new"'*) d=${line#*\"dir\":\"}; d=${d%%\"*}; echo x > "$d/new"
      echo "{\"id\":$n,\"result\":{\"select\":[\"new\"],\"message\":\"Made it\"}}" ;;
    *) echo "{\"id\":$n,\"result\":{\"ask\":{\"text\":\"Name?\",\"value\":\"name\"}}}" ;;"#;
    files.plugin("one", ACTION, answers);
    let (view, cx) = files.open(cx);
    // Only for files.
    click(cx, "row 0");
    cx.simulate_keystrokes("ctrl-alt-g");
    view.read_with(cx, |this, _| assert!(this.problem.is_some()));
    click(cx, "row 1");
    cx.simulate_keystrokes("ctrl-alt-g");
    wait(&view, cx, |this, _| this.plugins.question.is_some());
    cx.simulate_input("new");
    cx.simulate_keystrokes("enter");
    wait(&view, cx, |_, _| files.asked("one").len() == 2);
    wait(&view, cx, |this, _| {
        this.selected_entry()
            .is_some_and(|entry| entry.name == "new")
    });
    view.read_with(cx, |this, _| {
        assert!(this.plugins.question.is_none() && this.plugins.running.is_empty());
        assert_eq!(this.plugins.note.as_ref().unwrap(), "Made it");
    });
    let asked = files.asked("one");
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1]["paths"], asked[0]["paths"]);
    assert!(
        asked[0]["paths"][0]
            .as_str()
            .unwrap()
            .ends_with("files/a.txt")
    );
    // Escape sends nothing.
    cx.simulate_keystrokes("ctrl-alt-g");
    wait(&view, cx, |this, _| this.plugins.question.is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.plugins.question.is_none()));
    assert_eq!(files.asked("one").len(), 3);
}

#[gpui::test]
fn many_actions_go_into_a_submenu(cx: &mut TestAppContext) {
    let files = Files::new();
    let action =
        |id| format!("[[actions]]\nid = \"{id}\"\nname = \"{id}\"\nshow_for = \"files\"\n");
    files.plugin("one", &(action("a") + &action("b") + &action("c")), "");
    files.plugin("two", &action("d"), "");
    let (view, cx) = files.open(cx);
    let shapes = |view: &Entity<Explorer>, cx: &mut VisualTestContext| {
        let mut items = vec![Item::Separator, Item::label("last")];
        view.update(cx, |this, cx| this.add_plugin_items(&mut items, cx));
        let shape = |item: &Item| match item {
            Item::Separator => "-".to_string(),
            Item::Label(name) => format!("({name})"),
            Item::Action { name, .. } => name.to_string(),
            Item::Submenu { name, items, .. } => format!("{name} {}", items.len()),
        };
        items.iter().map(shape).collect::<Vec<_>>()
    };
    // Nothing fits a folder.
    click(cx, "row 0");
    assert_eq!(shapes(&view, cx), ["-", "(last)"]);
    // Four actions, and the names of both plugins.
    click(cx, "row 1");
    assert_eq!(shapes(&view, cx), ["-", "Plugins 6", "-", "(last)"]);
    view.update(cx, |this, cx| {
        this.change_now(|settings| settings.plugins.on = vec!["one".into()], cx)
    });
    cx.run_until_parked();
    assert_eq!(shapes(&view, cx), ["-", "a", "b", "c", "-", "(last)"]);
}

#[gpui::test]
fn choices_and_stopping(cx: &mut TestAppContext) {
    let files = Files::new();
    let answers = r#"
    *'"answer":"B"'*) sleep 1000 ;;
    *) echo "{\"id\":$n,\"result\":{\"ask\":{\"text\":\"Which?\",\"choices\":[\"A\",\"B\"]}}}" ;;"#;
    files.plugin("one", ACTION, answers);
    let (view, cx) = files.open(cx);
    click(cx, "row 1");
    cx.simulate_keystrokes("ctrl-alt-g");
    wait(&view, cx, |this, _| this.plugins.question.is_some());
    cx.simulate_keystrokes("down enter");
    wait(&view, cx, |this, _| {
        this.plugins.running.iter().any(|one| one.is_long)
    });
    let pid = view.read_with(cx, |this, cx| this.plugins.host.read(cx).pid("one"));
    assert!(pid.is_some());
    click(cx, "button Stop");
    wait(&view, cx, |this, cx| {
        this.plugins.running.is_empty() && this.plugins.host.read(cx).pid("one").is_none()
    });
    view.read_with(cx, |this, cx| {
        // The user did this, so it is no failure.
        assert_eq!(this.plugins.host.read(cx).state("one"), State::Ready);
        assert!(this.problem.is_none());
    });
}

#[gpui::test]
fn keys_and_names_that_cannot_be_used(cx: &mut TestAppContext) {
    let files = Files::new();
    let taken = "[[actions]]\nid = \"go\"\nname = \"Go\"\nkey = \"f5\"\n";
    files.plugin("one", taken, r#"*) echo "{\"id\":$n}" ;;"#);
    let odd = std::os::unix::ffi::OsStringExt::from_vec(b"odd\xff.txt".to_vec());
    let odd: std::ffi::OsString = odd;
    if fs::write(files.0.join("files").join(&odd), "").is_err() {
        // macOS has no such names.
        return;
    }
    let (view, cx) = files.open(cx);
    cx.simulate_keystrokes("f5");
    cx.run_until_parked();
    assert_eq!(files.starts("one"), 0);
    view.update_in(cx, |this, window, cx| {
        let ix = this
            .shown
            .iter()
            .position(|&ix| this.entries[ix].name == odd);
        this.select_only(ix.unwrap(), cx);
        let run = RunPlugin {
            plugin: "one".into(),
            action: "go".into(),
        };
        this.run_plugin_by_key(&run, window, cx);
        assert!(this.problem.as_ref().unwrap().contains("not valid Unicode"));
    });
}

#[gpui::test]
fn previews(cx: &mut TestAppContext) {
    let files = Files::new();
    let bin = "[[previews]]\nextensions = [\"bin\", \"txt\"]\n";
    let markdown = r##"*) echo "{\"id\":$n,\"result\":{\"markdown\":\"# Hi\"}}" ;;"##;
    files.plugin("one", bin, markdown);
    let (view, cx) = files.open(cx);
    let body = |this: &Explorer, check: fn(&Body) -> bool| {
        this.previews_loaded()
            .is_some_and(|loaded| check(&loaded.body))
    };
    // usrfm can show this itself.
    click(cx, "row 1");
    cx.simulate_keystrokes("space");
    wait(&view, cx, |this, _| {
        body(this, |b| matches!(b, Body::Text { .. }))
    });
    assert_eq!(files.starts("one"), 0);
    cx.simulate_keystrokes("down down");
    wait(&view, cx, |this, _| {
        body(this, |b| matches!(b, Body::Markdown(_)))
    });
    assert!(
        files.asked("one")[0]["path"]
            .as_str()
            .unwrap()
            .ends_with("c.bin")
    );
}

#[gpui::test]
fn previews_that_replace(cx: &mut TestAppContext) {
    let files = Files::new();
    let replace = "[[previews]]\nextensions = [\"txt\"]\nreplace = true\n";
    let answers = r#"
    *a.txt*) echo "{\"id\":$n,\"result\":{\"text\":\"mine\",\"language\":\"rs\"}}" ;;
    *) echo "{\"id\":$n,\"result\":{\"image\":\"/etc/passwd\"}}" ;;"#;
    files.plugin("one", replace, answers);
    let (view, cx) = files.open(cx);
    let first_line = |this: &Explorer| match &this.previews_loaded()?.body {
        Body::Text { lines, .. } => lines.first().cloned(),
        _ => None,
    };
    click(cx, "row 1");
    cx.simulate_keystrokes("space");
    wait(&view, cx, |this, _| {
        first_line(this).is_some_and(|line| line == "mine")
    });
    // A bad answer: the one of usrfm is shown instead.
    cx.simulate_keystrokes("down");
    wait(&view, cx, |this, _| {
        first_line(this).is_some_and(|line| line == "b.txt")
    });
}

#[test]
fn reads_preview_answers() {
    let dir = Files::new();
    let folder = dir.0.canonicalize().unwrap();
    let read = |answer| read_plugin_preview(answer, &folder);
    image::RgbImage::new(4, 3)
        .save(folder.join("a.png"))
        .unwrap();
    let (loaded, _) = read(json!({"image": "a.png"})).unwrap();
    assert_eq!(loaded.body, Body::Picture(folder.join("a.png")));
    assert!(read(json!({"image": "b.png"})).is_err());
    assert!(read(json!({"image": "/etc/passwd"})).is_err());
    assert!(read(json!({"image": "a.png", "text": "a"})).is_err());
    assert!(read(json!("text")).is_err());
    assert_eq!(read(json!({"text": ""})).unwrap().0.body, Body::None);
    assert_eq!(read(json!(null)).unwrap().0.body, Body::None);
}

#[gpui::test]
fn wormhole_can_be_switched_off(cx: &mut TestAppContext) {
    let files = Files::new();
    files.settings(|settings| settings.wormhole.relay = Some("tcp://example.org:1".into()));
    let (view, cx) = files.open(cx);
    click(cx, "row 1");
    let entries = |view: &Entity<Explorer>, cx: &mut VisualTestContext| {
        let nodes = custom_menu::standard();
        let state = custom_menu::State::default();
        view.read_with(cx, |_, _| {
            let nothing = Rc::new(|_, _: &mut Window, _: &mut gpui::App| {});
            let problem = Rc::new(|_, _: &mut Window, _: &mut gpui::App| {});
            let items = custom_menu::items(&nodes, &[], Path::new("/"), &state, nothing, problem);
            items.len()
        })
    };
    let all = entries(&view, cx);
    // The servers are not agreed to yet, so the dialog asks first and connects to nothing.
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-shift-s"));
    assert!(cx.debug_bounds("wormhole panel").is_some());
    switch_part(&view, cx, "wormhole", false);
    assert!(cx.debug_bounds("wormhole panel").is_none());
    view.read_with(cx, |this, _| assert!(this.wormhole.is_none()));
    view.update_in(cx, |this, window, _| assert!(this.focus.is_focused(window)));
    assert!(entries(&view, cx) < all);
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-shift-s"));
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-shift-r"));
    view.read_with(cx, |this, _| assert!(this.wormhole.is_none()));
    let saved = settings::load(&files.0.join("config/settings.toml")).unwrap();
    assert_eq!(saved.plugins.off, ["wormhole"]);
    assert_eq!(saved.wormhole.relay.as_deref(), Some("tcp://example.org:1"));
    switch_part(&view, cx, "wormhole", true);
    assert_eq!(entries(&view, cx), all);
    cx.simulate_keystrokes(&crate::testing::keys("ctrl-shift-s"));
    assert!(cx.debug_bounds("wormhole panel").is_some());
}

#[gpui::test]
fn previews_can_be_switched_off(cx: &mut TestAppContext) {
    let files = Files::new();
    files.settings(|settings| settings.preview.pane = true);
    let (view, cx) = files.open(cx);
    click(cx, "row 1");
    assert!(cx.debug_bounds("preview pane").is_some());
    cx.simulate_keystrokes("space");
    view.read_with(cx, |this, _| assert!(this.previews_loaded().is_some()));
    switch_part(&view, cx, "previews", false);
    assert!(cx.debug_bounds("preview pane").is_none());
    assert!(cx.debug_bounds("preview pane button").is_none());
    view.update_in(cx, |this, window, _| {
        assert!(this.focus.is_focused(window) && this.previews_loaded().is_none());
    });
    cx.simulate_keystrokes("space");
    cx.simulate_keystrokes("down");
    view.read_with(cx, |this, _| assert!(this.previews_loaded().is_none()));
    // The pane was shown before, so it comes back.
    switch_part(&view, cx, "previews", true);
    assert!(cx.debug_bounds("preview pane").is_some());
}

#[gpui::test]
fn the_git_column_is_off_at_first(cx: &mut TestAppContext) {
    let files = Files::new();
    let git = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        command.arg("-C").arg(files.0.join("files")).args(args);
        command.output().is_ok_and(|output| output.status.success())
    };
    // Without Git on this computer there is nothing to test.
    if !git(&["init", "-q"]) {
        return;
    }
    let column = PluginColumn::new("usrfm/git");
    files.settings(|settings| settings.columns.shown.push(Column::Plugin(column)));
    let (view, cx) = files.open(cx);
    assert!(cx.debug_bounds("column Git").is_none());
    switch_part(&view, cx, "git-status", true);
    assert!(cx.debug_bounds("column Git").is_some());
    wait(&view, cx, |this, _| text(this, column, "a.txt") == "New");
    // Nothing of a file changes here, only what Git knows.
    assert!(git(&["add", "a.txt"]));
    view.update(cx, |this, cx| this.read_folder(cx));
    wait(&view, cx, |this, _| text(this, column, "a.txt") == "Staged");
    switch_part(&view, cx, "git-status", false);
    assert!(cx.debug_bounds("column Git").is_none());
    view.read_with(cx, |this, _| assert_eq!(text(this, column, "a.txt"), ""));
}

#[gpui::test]
fn the_page_switches_plugins(cx: &mut TestAppContext) {
    let files = Files::new();
    let (view, cx) = files.open(cx);
    let show = |view: &Entity<Explorer>, cx: &mut VisualTestContext| {
        view.update(cx, |this, cx| {
            this.settings_view.category = Category::Plugins;
            this.go(Page::Settings, cx);
        });
        cx.run_until_parked();
    };
    show(&view, cx);
    assert!(cx.debug_bounds("no plugins").is_some());
    click(cx, "switch part wormhole");
    let is_on = || parts::is_on(Part::Wormhole);
    assert!(!is_on());
    click(cx, "switch part wormhole");
    assert!(is_on());
    // A column that is switched on is shown.
    click(cx, "switch part git-status");
    let git = Column::Plugin(PluginColumn::new("usrfm/git"));
    view.read_with(cx, |this, _| {
        assert!(this.settings.columns.visible().contains(&git))
    });
    click(cx, "switch part git-status");
    view.read_with(cx, |this, _| {
        assert!(!this.settings.columns.visible().contains(&git))
    });
    files.plugin("one", ACTION, "");
    // Copied there while usrfm runs, so it is off.
    files.settings(|settings| settings.plugins.on.clear());
    click(cx, "button Reload");
    wait(&view, cx, |this, cx| {
        this.plugins.host.read(cx).found.len() == 1
    });
    cx.run_until_parked();
    let is_on = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, cx| this.plugins.host.read(cx).is_on("one"))
    };
    assert!(!is_on(cx) && plugins::active().is_empty());
    click(cx, "switch plugin one");
    assert!(is_on(cx) && plugins::active().len() == 1);
    let saved = settings::load(&files.0.join("config/settings.toml")).unwrap();
    assert_eq!(saved.plugins.on, ["one"]);
    click(cx, "switch plugin one");
    assert!(!is_on(cx) && plugins::active().is_empty());
}

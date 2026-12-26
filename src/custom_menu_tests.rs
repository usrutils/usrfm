// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("usrfm-menu-{}-{count}", process::id()));
        fs::create_dir_all(root.join("open/sub")).unwrap();
        fs::create_dir_all(root.join("menu")).unwrap();
        for name in ["a.png", "b.JPG", "c.txt"] {
            fs::write(root.join("open").join(name), "").unwrap();
        }
        Self(root)
    }

    fn menu(&self) -> PathBuf {
        self.0.join("menu")
    }

    fn add(&self, name: &str, text: &str) {
        let path = self.menu().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// The menu as text for the selected files.
    fn shown(&self, nodes: &[Node], selected: &[&str]) -> Vec<String> {
        let dir = self.0.join("open");
        let paths: Vec<_> = selected.iter().map(|name| dir.join(name)).collect();
        let state = State {
            on_server: false,
            has_folders: false,
            has_files: false,
            can_open_as_root: true,
            hidden_shown: true,
            pane_shown: false,
            keys: vec![(BuiltIn::Open, "Enter".into())],
            off: vec![BuiltIn::Paste],
        };
        let items = items(
            nodes,
            &paths,
            &dir,
            &state,
            Rc::new(|_, _, _| {}),
            Rc::new(|_, _, _| {}),
        );
        let mut lines = Vec::new();
        write_items(&items, "", &mut lines);
        lines
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_items(items: &[Item], before: &str, lines: &mut Vec<String>) {
    for item in items {
        match item {
            Item::Separator => lines.push(format!("{before}--")),
            Item::Label(name) => lines.push(format!("{before}{name}")),
            Item::Action {
                name,
                keys,
                checked,
                enabled,
                ..
            } => {
                let keys = keys.as_ref().map_or(String::new(), |k| format!(" [{k}]"));
                let check = if *checked { " *" } else { "" };
                let off = if *enabled { "" } else { " (off)" };
                lines.push(format!("{before}{name}{keys}{check}{off}"));
            }
            Item::Submenu { name, items, .. } => {
                write_items(items, &format!("{before}{name}/"), lines);
            }
        }
    }
}

fn error(text: &str) -> String {
    match parse("x.toml", text) {
        Node::Broken(error) => error,
        node => panic!("{node:?} is not broken"),
    }
}

#[test]
fn standard_menu_fits_the_selection() {
    let files = Files::new();
    let nodes = standard();
    assert_eq!(
        files.shown(&nodes, &["a.png", "sub"]),
        [
            "Open [Enter]",
            "Preview",
            "Open in terminal",
            "Open as root",
            "--",
            "Cut",
            "Copy",
            "--",
            "Copy absolute path",
            "Copy relative path",
            "Copy name",
            "Compress…",
            "Send with Wormhole",
            "--",
            "Rename",
            "Move to trash",
            "--",
            "Properties",
        ]
    );
    assert_eq!(files.shown(&nodes, &["sub"])[2], "Open in new tab");
    assert_eq!(files.shown(&nodes, &["sub"])[3], "Open in new window");
    assert_eq!(files.shown(&nodes, &["sub"])[6], "Add to sidebar");
    assert_eq!(
        files.shown(&nodes, &[]),
        [
            "New/Folder",
            "New/--",
            "New/Text file",
            "New/Markdown file",
            "New/Document",
            "New/Spreadsheet",
            "New/Presentation",
            "--",
            "Open in new tab",
            "Open in new window",
            "Open in terminal",
            "Open as root",
            "Add to sidebar",
            "--",
            "Paste (off)",
            "--",
            "Copy absolute path",
            "Receive with Wormhole",
            "--",
            "Select all",
            "Show hidden files *",
            "Preview pane",
            "Refresh",
            "--",
            "Properties",
        ]
    );
}

#[test]
fn archives_have_a_submenu() {
    let files = Files::new();
    for name in ["my.photos.tar.gz", "b.ZIP"] {
        fs::write(files.0.join("open").join(name), "").unwrap();
    }
    let extract = |selected: &[&str]| {
        let mut shown = files.shown(&standard(), selected);
        shown.retain(|line| line.starts_with("Extract"));
        shown
    };
    assert_eq!(
        extract(&["my.photos.tar.gz"]),
        [
            "Extract/Extract here",
            "Extract/Extract to my.photos/",
            "Extract/Extract to…"
        ]
    );
    let several = extract(&["my.photos.tar.gz", "b.ZIP"]);
    assert_eq!(several[1], "Extract/Extract each into its own folder");
    assert!(extract(&["b.ZIP", "a.png"]).is_empty());
    assert!(extract(&["sub"]).is_empty());
}

#[test]
fn old_folders_get_new_entries_once() {
    let files = Files::new();
    let dir = files.0.join("config/context-menu");
    // As an older usrfm left it, with one entry deleted and one changed.
    write_defaults(&dir).unwrap();
    fs::write(dir.join(VERSION_FILE), "3").unwrap();
    fs::remove_dir_all(dir.join("52-Extract")).unwrap();
    fs::remove_file(dir.join("54-compress.toml")).unwrap();
    fs::remove_file(dir.join("20-open-in-terminal.toml")).unwrap();
    fs::write(
        dir.join("10-open.toml"),
        "name = \"Mine\"\naction = \"open\"",
    )
    .unwrap();
    let shown = files.shown(&load_or_standard(&dir), &["a.png"]);
    let has = |name: &str| shown.iter().any(|line| line.starts_with(name));
    assert!(
        has("Compress…") && has("Mine") && !has("Open in terminal"),
        "{shown:?}"
    );
    assert!(dir.join("52-Extract/30-extract-to.toml").exists());

    fs::remove_dir_all(dir.join("52-Extract")).unwrap();
    load_or_standard(&dir);
    assert!(!dir.join("52-Extract").exists());
}

#[test]
fn defaults_are_written_once() {
    let files = Files::new();
    let dir = files.0.join("config/context-menu");
    assert_eq!(load(&dir), []);
    assert_eq!(load_or_standard(&dir), standard());
    let siblings = fs::read_dir(dir.parent().unwrap()).unwrap().count();
    assert_eq!(siblings, 1, "the temporary folder is gone");

    // Deleted files stay deleted, also the last one.
    fs::remove_file(dir.join("10-open.toml")).unwrap();
    let mut rest = standard();
    rest.retain(|node| !matches!(node, Node::Entry(entry) if entry.name == "Open"));
    assert_eq!(rest.len() + 1, standard().len());
    assert_eq!(load_or_standard(&dir), rest);
    for file in fs::read_dir(&dir).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else if path.file_name().unwrap() != VERSION_FILE {
            fs::remove_file(path).unwrap();
        }
    }
    assert_eq!(load_or_standard(&dir), []);
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(load_or_standard(&dir), standard());
}

#[test]
fn older_folders_get_the_new_entries_once() {
    let files = Files::new();
    let dir = files.menu();
    files.add("10-open.toml", "action = \"open\"\nname = \"Mine\"");
    files.add("32-cut.toml", "action = \"cut\"\nname = \"Mine too\"");
    let shown = |nodes: &[Node]| files.shown(nodes, &["a.png"]);
    let nodes = load_or_standard(&dir);
    assert_eq!(
        shown(&nodes),
        [
            "Mine [Enter]",
            "Preview",
            "Open as root",
            "Mine too",
            "Copy",
            "--",
            "Compress…",
            "Rename",
            "Move to trash",
            "--",
            "Properties"
        ]
    );
    assert!(dir.join("05-New/10-folder.toml").is_file());
    fs::remove_file(dir.join("34-copy.toml")).unwrap();
    fs::remove_dir_all(dir.join("05-New")).unwrap();
    assert_eq!(
        shown(&load_or_standard(&dir)),
        [
            "Mine [Enter]",
            "Preview",
            "Open as root",
            "Mine too",
            "--",
            "Compress…",
            "Rename",
            "Move to trash",
            "--",
            "Properties"
        ]
    );
    assert!(!dir.join("05-New").exists());
}

#[test]
fn standard_menu_works_without_a_folder() {
    let files = Files::new();
    // A file is in the way, so the folder can be neither made nor read.
    let dir = files.0.join("open/a.png/context-menu");
    assert!(write_defaults(&dir).is_err());
    assert_eq!(load_or_standard(&dir), standard());
}

#[test]
fn folders_are_submenus_sorted_by_number() {
    let files = Files::new();
    let command = r#"command = ["true"]"#;
    files.add("10 later.toml", command);
    files.add("5-first.toml", command);
    files.add("plain.toml", command);
    files.add("7-Images/10-resize 1.5.toml", command);
    files.add("8-Empty/readme.md", "not an entry");
    files.add(
        "9-Text only/a.toml",
        "command = [\"true\"]\nextensions = [\"txt\"]",
    );
    files.add(".hidden.toml", command);
    files.add("2026.toml", command);
    assert_eq!(
        files.shown(&load(&files.menu()), &["a.png"]),
        ["first", "Images/resize 1.5", "later", "2026", "plain"]
    );
}

#[test]
fn filters_by_kind_and_extension() {
    let files = Files::new();
    let add = |name: &str, more: &str| {
        files.add(
            &format!("{name}.toml"),
            &format!("command = [\"true\"]\n{more}"),
        );
    };
    add("any", "");
    add("empty", "show_for = \"empty\"");
    add("files", "show_for = \"files\"");
    add("folders", "show_for = \"folders\"");
    add("images", "extensions = [\"png\", \".Jpg\"]");
    add("selection", "show_for = \"selection\"");
    let nodes = load(&files.menu());
    assert_eq!(files.shown(&nodes, &[]), ["any", "empty", "folders"]);
    assert_eq!(
        files.shown(&nodes, &["sub"]),
        ["any", "folders", "selection"]
    );
    assert_eq!(files.shown(&nodes, &["sub", "a.png"]), ["any", "selection"]);
    let images = ["any", "files", "images", "selection"];
    assert_eq!(files.shown(&nodes, &["a.png", "b.JPG"]), images);
    let mixed = ["any", "files", "selection"];
    assert_eq!(files.shown(&nodes, &["a.png", "c.txt"]), mixed);
}

#[test]
fn broken_files_say_what_is_wrong() {
    assert!(error("comand = []").starts_with("x.toml: unknown field `comand`"));
    assert!(error("command = [").starts_with("x.toml: "));
    assert_eq!(error("command = []"), "x.toml: the command is empty");
    assert_eq!(
        error("name = \"x\""),
        "x.toml: has no command and no action"
    );
    assert_eq!(error("action = \"fly\""), "x.toml: unknown action “fly”");
    assert!(error("action = \"open\"\nicon = \"x\"").ends_with("unknown icon “x”"));
    assert!(error("action = \"open\"\nshow_for = \"x\"").contains("unknown variant `x`"));
    assert!(error("action = \"open\"\ncommand = [\"a\"]").contains("both"));
    assert!(error(r#"command = ["a", "--files={paths}"]"#).contains("argument of its own"));
    assert!(error(r#"command = ["{paths}"]"#).contains("not a program"));

    let files = Files::new();
    files.add("a.toml", "command = []");
    files.add("b.toml", "command = [\"true\"]");
    let shown = files.shown(&load(&files.menu()), &["a.png"]);
    assert_eq!(shown, ["a.toml: the command is empty (off)", "b"]);
}

#[test]
fn limits_depth_and_number() {
    let files = Files::new();
    let command = r#"command = ["true"]"#;
    files.add("1/2/3/4/5/shown.toml", command);
    files.add("1/2/3/4/5/6/not shown.toml", command);
    let nodes = load(&files.menu());
    assert_eq!(files.shown(&nodes, &[]), ["1/2/3/4/5/shown"]);

    for ix in 0..MAX_ENTRIES + 5 {
        files.add(&format!("many {ix}.toml"), command);
    }
    let shown = files.shown(&load(&files.menu()), &[]);
    assert!(shown.len() <= MAX_ENTRIES + 1);
    assert!(shown.last().unwrap().starts_with("Only the first 200"));
}

#[cfg(unix)]
#[test]
fn scripts_are_entries_and_link_loops_end() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let files = Files::new();
    files.add("10-make it.sh", "#!/bin/sh\n");
    files.add("not executable.sh", "#!/bin/sh\n");
    let script = files.menu().join("10-make it.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    files.add("Sub/a.toml", r#"command = ["true"]"#);
    symlink(files.menu(), files.menu().join("Sub/loop")).unwrap();
    let nodes = load(&files.menu());
    assert_eq!(files.shown(&nodes, &[]), ["make it", "Sub/a"]);

    let call = script_call(&script, &["/a b".into(), "/-c".into()]);
    assert_eq!(call, [script.as_os_str(), "/a b".as_ref(), "/-c".as_ref()]);
}

#[test]
fn placeholders_keep_odd_names_whole() {
    let fill = |command: &[&str], paths: &[&str]| {
        let command: Vec<_> = command.iter().map(|arg| arg.to_string()).collect();
        let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
        fill_in(&command, &paths, Path::new("/my dir"))
    };
    let odd = ["/my dir/{dir} \"$x\"", "/my dir/-rf"];
    assert_eq!(
        fill(&["run", "{paths}", "--to={dir}/{path}", "{x}{"], &odd),
        [
            "run",
            odd[0],
            odd[1],
            "--to=/my dir//my dir/{dir} \"$x\"",
            "{x}{"
        ]
    );
}

#[cfg(unix)]
#[gpui::test]
fn runs_commands_in_the_open_folder(cx: &mut gpui::TestAppContext) {
    let files = Files::new();
    files.add(
        "run.toml",
        r#"command = ["touch", "made here", "{path} copy"]"#,
    );
    files.add("wrong.toml", r#"command = ["usrfm-no-such-program"]"#);
    let dir = files.0.join("open");
    let errors = Rc::new(std::cell::RefCell::new(Vec::new()));
    let items = items(
        &load(&files.menu()),
        &[dir.join("a.png")],
        &dir,
        &State::default(),
        Rc::new(|_, _, _| {}),
        Rc::new({
            let errors = errors.clone();
            move |error, _, _| errors.borrow_mut().push(error)
        }),
    );
    let cx = cx.add_empty_window();
    for item in &items {
        let Item::Action { run, .. } = item else {
            panic!("not an action");
        };
        cx.update(|window, cx| run(window, cx));
    }
    let errors = errors.borrow();
    assert!(errors.len() == 1 && errors[0].starts_with("Cannot start usrfm-no-such-program: "));
    let made = || dir.join("made here").exists() && dir.join("a.png copy").exists();
    for _ in 0..200 {
        if made() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("the command did not run");
}

#[cfg(unix)]
#[test]
fn finds_relative_paths() {
    let relative = |path: &str, base: &str| {
        let path = relative_path(Path::new(path), Path::new(base));
        path.into_os_string().into_string().unwrap()
    };
    assert_eq!(relative("/a/b/c.txt", "/a/b"), "c.txt");
    assert_eq!(relative("/a/x/c.txt", "/a/b/d"), "../../x/c.txt");
    assert_eq!(relative("/a", "/a/b"), "..");
    assert_eq!(relative("/a/b", "/a/b"), ".");
    assert_eq!(relative("/a", "/"), "a");
    assert_eq!(relative("/ab/c", "/a"), "../ab/c");
    assert_eq!(relative("/a/c", "/a/b/../d"), "/a/c");
}

#[cfg(windows)]
#[test]
fn other_drives_stay_absolute() {
    let relative = |path: &str, base: &str| relative_path(Path::new(path), Path::new(base));
    assert_eq!(relative(r"D:\a", r"C:\a"), Path::new(r"D:\a"));
    assert_eq!(relative(r"C:\a\b", r"C:\c"), Path::new(r"..\a\b"));
}

#[test]
fn copies_one_path_per_line() {
    assert_eq!(copy_text(["/a b", "/c"]), "/a b\n/c");
    assert_eq!(copy_text(Vec::<PathBuf>::new()), "");
}

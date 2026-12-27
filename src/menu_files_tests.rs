// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::icon::Icon;

/// A folder with the menu and one beside it, removed at the end.
struct Files {
    root: PathBuf,
    folder: Folder,
}

impl Files {
    fn new(files: &[(&str, &str)]) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("usrfm-menu-files-{}-{count}", std::process::id());
        let root = std::env::temp_dir().join(name);
        fs::create_dir_all(root.join("menu")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        let folder = Folder::open(&root.join("menu")).unwrap();
        let files_ = Self { root, folder };
        for (name, text) in files {
            files_.add(name, text);
        }
        files_
    }

    fn add(&self, name: &str, text: &str) {
        let path = self.root.join("menu").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.root.join("menu").join(name)).unwrap()
    }

    /// All paths in the order of the menu.
    fn paths(&self) -> Vec<String> {
        fn add(items: &[Item], paths: &mut Vec<String>) {
            for item in items {
                paths.push(item.path.to_string_lossy().replace('\\', "/"));
                if let Kind::Submenu { items, .. } = &item.kind {
                    add(items, paths);
                }
            }
        }
        let mut paths = Vec::new();
        add(&self.folder.tree().unwrap().items, &mut paths);
        paths
    }

    fn item(&self, path: &str) -> Item {
        let tree = self.folder.tree().unwrap();
        find(&tree.items, Path::new(path)).unwrap().clone()
    }

    fn place(&self, path: &str, dir: &str, before: Option<&str>) -> Result<Renames, Error> {
        let before = before.map(OsStr::new);
        self.folder.place(&self.item(path), Path::new(dir), before)
    }

    /// Nothing but the menu may be left in a folder after a change.
    fn assert_clean(&self) {
        for file in fs::read_dir(self.root.join("menu")).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            assert!(!name.starts_with('.'), "{name} is left over");
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const RUN: &str = "command = [\"true\"]\n";

fn entry(name: &str, command: &[&str]) -> Entry {
    Entry {
        name: name.into(),
        icon: None,
        run: Run::Command(command.iter().map(|part| part.to_string()).collect()),
        show_for: ShowFor::Any,
        extensions: Vec::new(),
    }
}

#[test]
fn reads_the_menu_as_a_tree() {
    let files = Files::new(&[
        ("20-b.toml", RUN),
        ("10-Images/10-x.toml", RUN),
        ("10-Images/readme.md", ""),
        ("10-Images/20-separator.toml", SEPARATOR),
        ("5-broken.toml", "name = \"x\""),
        ("Empty/notes.txt", ""),
        (".git/config", ""),
        ("todo.txt", ""),
    ]);
    let expected = [
        "5-broken.toml",
        "10-Images",
        "10-Images/10-x.toml",
        "10-Images/20-separator.toml",
        "20-b.toml",
        "Empty",
    ];
    assert_eq!(files.paths(), expected);
    assert_eq!(files.item("10-Images").name, "Images");
    assert_eq!(files.item("10-Images").count(), (1, 1));
    assert_eq!(files.item("Empty").count(), (0, 1));
    assert!(files.item("10-Images/20-separator.toml").is_separator());
    let broken = files.item("5-broken.toml").kind;
    assert_eq!(broken, Kind::Broken("has no command and no action".into()));
}

#[test]
fn says_when_the_menu_is_cut_off() {
    let files = Files::new(&[]);
    for ix in 0..MAX_ENTRIES {
        files.add(&format!("{ix}-a.toml"), RUN);
    }
    assert!(!files.folder.tree().unwrap().too_many);
    files.add("more.toml", RUN);
    let tree = files.folder.tree().unwrap();
    assert!(tree.too_many && tree.items.len() == MAX_ENTRIES + 1);
}

// Order

fn sorted(names: &[&str], moved: usize, taken: &[&str]) -> Vec<String> {
    let names: Vec<_> = names.iter().map(|name| name.to_string()).collect();
    let taken = taken.iter().map(|name| name.to_string()).collect();
    sorted_names(&names, moved, &taken).unwrap()
}

#[test]
fn changes_as_few_numbers_as_possible() {
    let same = ["10-a", "20-b", "c"];
    assert_eq!(sorted(&same, 1, &[]), same);
    // A gap, the start, and the end.
    let gap = sorted(&["10-a", "30-c", "20-b"], 1, &[]);
    assert_eq!(gap, ["10-a", "15-c", "20-b"]);
    let start = sorted(&["30-c", "10-a", "20-b"], 0, &[]);
    assert_eq!(start, ["05-c", "10-a", "20-b"]);
    let end = sorted(&["20-b", "30-c", "10-a"], 2, &[]);
    assert_eq!(end, ["20-b", "30-c", "40-a"]);
    // No gap: the names decide, or the ones behind move on.
    assert_eq!(
        sorted(&["10-a", "30-b", "11-c"], 1, &[]),
        ["10-a", "10-b", "11-c"]
    );
    assert_eq!(
        sorted(&["10-b", "30-a", "11-a", "50-d"], 1, &[]),
        ["10-b", "11-a", "21-a", "50-d"],
    );
}

#[test]
fn keeps_the_style_of_the_numbers() {
    let new = sorted(&["001 a", "009 c", "002 b"], 1, &[]);
    assert_eq!(new, ["001 a", "001 c", "002 b"]);
    assert_eq!(with_number("7-x", 12), "12-x");
    assert_eq!(with_number("2026.toml", 5), "5-2026.toml");
}

#[test]
fn files_without_a_number_get_one_only_when_needed() {
    // The last one stays behind all numbers.
    let first = sorted(&["c", "10-a", "b"], 0, &[]);
    assert_eq!(first, ["5-c", "10-a", "b"]);
    let last = sorted(&["a", "b", "10-x"], 2, &[]);
    assert_eq!(last, ["10-a", "20-b", "30-x"]);
    assert_eq!(sorted(&["b", "a"], 0, &[]), ["10-b", "a"]);
}

#[test]
fn does_not_take_the_name_of_an_ignored_file() {
    let new = sorted(&["10-a", "x", "20-b"], 1, &["15-x"]);
    assert!(new[1] != "15-x" && new[0] == "10-a", "{new:?}");
}

#[test]
fn any_order_is_possible() {
    // A simple generator, always the same numbers.
    let mut state = 7_u64;
    let mut random = |below: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as usize % below
    };
    let numbers = [
        "",
        "0-",
        "1-",
        "2 ",
        "02-",
        "10-",
        "11-",
        "12-",
        "18446744073709551615-",
        "99999999999999999999999-",
    ];
    for _ in 0..3000 {
        let mut names: Vec<String> = Vec::new();
        for _ in 0..1 + random(7) {
            let name = format!(
                "{}{}",
                numbers[random(numbers.len())],
                ["a", "b", "c"][random(3)]
            );
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.sort_by_key(|name| sort_key(name));
        let name = names.remove(random(names.len()));
        let to = random(names.len() + 1);
        names.insert(to, name);
        let taken: HashSet<_> = ["1-a", "10-b", "5-c"].map(String::from).into();
        let taken = taken
            .into_iter()
            .filter(|name| !names.contains(name))
            .collect();
        let new = sorted_names(&names, to, &taken).unwrap();
        assert!(
            new.is_sorted_by_key(|name| sort_key(name)),
            "{names:?} {new:?}"
        );
        for (old, new) in names.iter().zip(&new) {
            assert_eq!(shown_name(old), shown_name(new));
            assert!(!taken.contains(new));
        }
    }
}

#[test]
fn moves_within_into_and_out_of_submenus() {
    let files = Files::new(&[
        ("10-a.toml", RUN),
        ("20-b.toml", RUN),
        ("30-Sub/10-c.toml", RUN),
        ("30-Sub/20-d.toml", RUN),
    ]);
    let renames = files.place("20-b.toml", "", Some("10-a.toml")).unwrap();
    assert_eq!(
        renames.follow(Path::new("20-b.toml")),
        Path::new("05-b.toml")
    );
    assert_eq!(
        renames.follow(Path::new("10-a.toml")),
        Path::new("10-a.toml")
    );
    files
        .place("10-a.toml", "30-Sub", Some("20-d.toml"))
        .unwrap();
    files.place("30-Sub/20-d.toml", "", None).unwrap();
    let expected = [
        "05-b.toml",
        "30-Sub",
        "30-Sub/10-c.toml",
        "30-Sub/15-a.toml",
        "40-d.toml",
    ];
    assert_eq!(files.paths(), expected);
    files.assert_clean();
    // Before itself is where it is.
    let nothing = files.place("40-d.toml", "", Some("40-d.toml")).unwrap();
    assert!(nothing.0.is_empty());
}

#[test]
fn a_file_can_leave_a_folder_that_gets_a_new_number() {
    let files = Files::new(&[
        ("1-a.toml", RUN),
        ("2-Sub/1-z.toml", RUN),
        ("2-Sub/2-y.toml", RUN),
    ]);
    let renames = files.place("2-Sub/1-z.toml", "", Some("2-Sub")).unwrap();
    let new = |path: &str| {
        renames
            .follow(Path::new(path))
            .to_string_lossy()
            .replace('\\', "/")
    };
    assert_eq!(
        files.paths(),
        [
            new("1-a.toml"),
            new("2-Sub/1-z.toml"),
            new("2-Sub"),
            new("2-Sub/2-y.toml")
        ]
    );
    files.assert_clean();
}

#[test]
fn equal_names_do_not_overwrite_each_other() {
    let files = Files::new(&[
        ("10-separator.toml", "# one\naction = \"separator\""),
        ("11-separator.toml", "# two\naction = \"separator\""),
        ("12-separator.toml", "# three\naction = \"separator\""),
        ("Sub/11-separator.toml", "# four\naction = \"separator\""),
    ]);
    files
        .place("12-separator.toml", "", Some("10-separator.toml"))
        .unwrap();
    files
        .place("Sub/11-separator.toml", "", Some("11-separator.toml"))
        .unwrap();
    let paths = files.paths();
    let words: Vec<_> = paths[..4]
        .iter()
        .map(|path| files.text(path).lines().next().unwrap().to_string())
        .collect();
    assert_eq!(words, ["# three", "# one", "# four", "# two"], "{paths:?}");
    files.assert_clean();
}

#[test]
fn a_failed_move_changes_nothing() {
    let files = Files::new(&[("1-a", ""), ("2-b", ""), ("3-c", "")]);
    let path = |name: &str| PathBuf::from(name);
    // The last one is in the way.
    let renames = [(path("1-a"), path("2-b")), (path("2-b"), path("3-c"))];
    assert!(rename_all(&files.folder.root, &renames).is_err());
    let circle = [(path("1-a"), path("2-b")), (path("2-b"), path("1-a"))];
    let names = || {
        let read = fs::read_dir(&files.folder.root).unwrap();
        let mut names: Vec<_> = read.map(|file| file.unwrap().file_name()).collect();
        names.sort();
        names
    };
    assert_eq!(names(), ["1-a", "2-b", "3-c"]);
    files.add("1-a", "was a");
    rename_all(&files.folder.root, &circle).unwrap();
    assert_eq!(files.text("2-b"), "was a");
    assert_eq!(names(), ["1-a", "2-b", "3-c"]);
}

#[test]
fn submenus_have_a_limit() {
    let files = Files::new(&[("1/2/3/4/5/a.toml", RUN), ("x/y/a.toml", RUN)]);
    let deep = Path::new("1/2/3/4/5");
    assert!(matches!(
        files.folder.add_submenu(deep, "6"),
        Err(Error::TooDeep)
    ));
    assert!(matches!(
        files.place("x", "1/2/3/4", None),
        Err(Error::TooDeep)
    ));
    assert!(matches!(
        files.place("x", "x/y", None),
        Err(Error::Other(_))
    ));
    files.place("x", "1/2/3", None).unwrap();
    files.add("1/2/3/4/5/6/a.toml", RUN);
    assert!(matches!(files.item("1/2/3/4/5/6").kind, Kind::Broken(_)));
}

// Names

#[test]
fn renames_submenus_at_their_place() {
    let files = Files::new(&[
        ("10-a.toml", RUN),
        ("20 Images/a.toml", RUN),
        ("Audio/a.toml", RUN),
        ("Video/a.toml", RUN),
    ]);
    let rename = |path: &str, name: &str| files.folder.rename(&files.item(path), name);
    // Windows has no colon in names.
    let new = if cfg!(windows) {
        "Bilder, groß"
    } else {
        "Bilder: groß"
    };
    rename("20 Images", &format!(" {new} ")).unwrap();
    assert!(files.paths().contains(&format!("20 {new}")));
    // Sorted by name, so it needs a number to stay before the next one.
    rename("Audio", "Zebra").unwrap();
    rename("Video", "7 zip").unwrap();
    let names: Vec<_> = files
        .folder
        .tree()
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.name)
        .collect();
    assert_eq!(names[2..], ["Zebra", "7 zip"]);
    let video = files
        .paths()
        .into_iter()
        .find(|path| path.ends_with("7 zip"))
        .unwrap();
    for wrong in ["", "  ", "a/b", "a\nb", &"x".repeat(201)] {
        assert!(rename(&video, wrong).is_err(), "{wrong}");
    }
    rename(&video, ".net").unwrap();
    assert_eq!(files.folder.tree().unwrap().items[3].name, ".net");
}

#[cfg(unix)]
fn make_executable(files: &Files, name: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = files.root.join("menu").join(name);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn scripts_keep_their_type_and_content() {
    let files = Files::new(&[
        ("10-make it.sh", "#!/bin/sh\n"),
        ("20-plain", "#!/bin/sh\n"),
    ]);
    make_executable(&files, "10-make it.sh");
    make_executable(&files, "20-plain");
    files
        .folder
        .rename(&files.item("10-make it.sh"), "do it")
        .unwrap();
    assert_eq!(files.text("10-do it.sh"), "#!/bin/sh\n");
    assert_eq!(files.item("10-do it.sh").name, "do it");
    // These would no longer be scripts with this name.
    for wrong in ["a.toml", "a.py"] {
        assert!(files.folder.rename(&files.item("20-plain"), wrong).is_err());
    }
    files.place("20-plain", "", Some("10-do it.sh")).unwrap();
    assert_eq!(files.paths(), ["05-plain", "10-do it.sh"]);
}

#[test]
fn new_files_come_after_the_numbered_ones() {
    let files = Files::new(&[
        ("85-a.toml", RUN),
        ("own.toml", RUN),
        ("100-resize-to-50.md", ""),
    ]);
    let root = Path::new("");
    let new = files
        .folder
        .add_entry(root, &entry("Resize to 50 %", &["magick", "{paths}"]))
        .unwrap();
    assert_eq!(new, Path::new("110-resize-to-50.toml"));
    assert_eq!(
        files.text("110-resize-to-50.toml"),
        "name = \"Resize to 50 %\"\ncommand = [\"magick\", \"{paths}\"]\n"
    );
    let sub = files.folder.add_submenu(root, "Images").unwrap();
    assert_eq!(sub, Path::new("120-Images"));
    let line = files.folder.add_separator(&sub).unwrap();
    assert_eq!(line, sub.join("10-separator.toml"));
    assert!(files.item("120-Images/10-separator.toml").is_separator());
    assert_eq!(files.paths().last().unwrap(), "own.toml");
    files.assert_clean();
    assert!(
        files
            .folder
            .add_entry(Path::new("nope"), &entry("a", &["b"]))
            .is_err()
    );
    assert_eq!(
        (slug("%"), slug("Größe ändern…")),
        ("entry".into(), "größe-ändern".into())
    );
}

// Editing

#[test]
fn editing_keeps_comments_and_other_text() {
    let old = "# Mine.\n# Second line.\nname = 'Resize' # why\n\n# The program.\ncommand = [\n  \"magick\", # tool\n  \"{paths}\",\n]\n# Only pictures.\nextensions = [\"png\"] # more?\nicon = \"pictures\"\n# end\n";
    let files = Files::new(&[("10-a.toml", old)]);
    let path = Path::new("10-a.toml");
    let before = parse_entry("10-a.toml", old).unwrap();
    // Without a change the file stays as it is.
    files
        .folder
        .save_entry(path, old, &before, &before)
        .unwrap();
    assert_eq!(files.text("10-a.toml"), old);

    let mut after = before.clone();
    after.name = "Smaller".into();
    after.show_for = ShowFor::Files;
    after.extensions.clear();
    after.run = Run::Command(vec!["gm".into(), "{paths}".into(), "x".into()]);
    files.folder.save_entry(path, old, &before, &after).unwrap();
    let new = files.text("10-a.toml");
    assert!(new.starts_with("# Mine.\n# Second line.\nname = \"Smaller\" # why\n\n# The program.\ncommand = [\n  \"gm\", # tool\n"), "{new}");
    assert!(
        new.contains("# Only pictures.\n# more?\nicon = \"pictures\"\n")
            && new.ends_with("# end\n"),
        "{new}"
    );
    assert_eq!(parse_entry("10-a.toml", &new).unwrap(), after);

    // An action in place of the command.
    let mut action = after.clone();
    action.run = Run::BuiltIn(BuiltIn::Refresh);
    action.icon = Some(Icon::Refresh);
    files
        .folder
        .save_entry(path, &new, &after, &action)
        .unwrap();
    let new = files.text("10-a.toml");
    assert!(
        new.contains("# The program.\naction = \"refresh\"\n") && !new.contains("command"),
        "{new}"
    );
    files.assert_clean();
}

#[test]
fn header_comments_survive_when_the_first_key_goes() {
    let old = "# About this file.\nshow_for = \"files\"\naction = \"open\"\n";
    let before = parse_entry("x.toml", old).unwrap();
    let mut after = before.clone();
    after.show_for = ShowFor::Any;
    let new = write_entry("x.toml", old, Some(&before), &after).unwrap();
    assert_eq!(new, "# About this file.\naction = \"open\"\n");
    // The name of the file stays the name until the user changes it.
    assert!(!new.contains("name"));
    after.name = "Go".into();
    let new = write_entry("x.toml", old, Some(&before), &after).unwrap();
    assert!(new.contains("name = \"Go\"\n"), "{new}");
}

#[test]
fn hand_edits_are_never_overwritten() {
    let files = Files::new(&[("10-a.toml", RUN), ("20-Sub/b.toml", RUN)]);
    let path = Path::new("10-a.toml");
    let seen = files.folder.text(path).unwrap();
    let old = parse_entry("10-a.toml", &seen).unwrap();
    let new = entry("New", &["x"]);
    let (item, sub) = (files.item("10-a.toml"), files.item("20-Sub"));
    files.add("10-a.toml", "command = [\"by hand\"]\n");
    files.add("20-Sub/c.toml", RUN);
    assert!(matches!(
        files.folder.save_entry(path, &seen, &old, &new),
        Err(Error::Changed)
    ));
    assert!(matches!(files.folder.remove(&item), Err(Error::Changed)));
    assert!(matches!(
        files.folder.place(&item, Path::new("20-Sub"), None),
        Err(Error::Changed)
    ));
    assert!(matches!(files.folder.remove(&sub), Err(Error::Changed)));
    assert_eq!(files.text("10-a.toml"), "command = [\"by hand\"]\n");
    fs::remove_file(files.root.join("menu/10-a.toml")).unwrap();
    assert!(matches!(
        files.folder.save_entry(path, &seen, &old, &new),
        Err(Error::Changed)
    ));
    // The place behind which it should go is gone.
    assert!(files.place("20-Sub/b.toml", "", Some("10-a.toml")).is_err());
}

#[test]
fn removes_a_submenu_with_everything_in_it() {
    let files = Files::new(&[
        ("10-a.toml", RUN),
        ("20-Sub/x/b.toml", RUN),
        ("20-Sub/readme", ""),
    ]);
    assert_eq!(files.item("20-Sub").count(), (1, 1));
    files.folder.remove(&files.item("20-Sub")).unwrap();
    files.folder.remove(&files.item("10-a.toml")).unwrap();
    assert!(files.paths().is_empty());
}

#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    use std::os::unix::fs::symlink;

    let files = Files::new(&[("10-Sub/a.toml", RUN)]);
    let outside = files.root.join("outside");
    fs::write(outside.join("b.toml"), RUN).unwrap();
    let menu = files.root.join("menu");
    symlink(&outside, menu.join("20-Linked")).unwrap();
    symlink(outside.join("b.toml"), menu.join("30-linked.toml")).unwrap();
    symlink(&outside, menu.join("10-Sub/inner")).unwrap();
    symlink("nowhere", menu.join("40-gone.toml")).unwrap();

    let linked = files.item("20-Linked");
    assert_eq!(linked.link.as_deref(), Some(&*outside));
    assert_eq!(linked.count(), (0, 0));
    assert!(matches!(files.item("40-gone.toml").kind, Kind::Broken(_)));

    // Nothing is written through them.
    let inside = Path::new("20-Linked");
    let new = entry("x", &["y"]);
    assert!(matches!(
        files.folder.add_entry(inside, &new),
        Err(Error::Link)
    ));
    assert!(matches!(
        files.folder.add_submenu(inside, "x"),
        Err(Error::Link)
    ));
    assert!(matches!(
        files.folder.text(Path::new("30-linked.toml")),
        Err(Error::Link)
    ));
    assert!(matches!(
        files.folder.text(&inside.join("b.toml")),
        Err(Error::Link)
    ));
    assert!(matches!(
        files.folder.text(Path::new("../outside/b.toml")),
        Err(Error::Link)
    ));
    assert!(matches!(
        files.place("10-Sub", "20-Linked", None),
        Err(Error::Link)
    ));

    // The links themselves can be renamed, moved and removed.
    files.folder.rename(&linked, "Other").unwrap();
    files.place("20-Other", "10-Sub", None).unwrap();
    files.folder.remove(&files.item("30-linked.toml")).unwrap();
    files.folder.remove(&files.item("40-gone.toml")).unwrap();
    files.folder.remove(&files.item("10-Sub")).unwrap();
    assert!(files.paths().is_empty());
    assert_eq!(fs::read_to_string(outside.join("b.toml")).unwrap(), RUN);
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn saving_keeps_the_rights_of_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let files = Files::new(&[("a.toml", RUN)]);
    let path = files.root.join("menu/a.toml");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let old = parse_entry("a.toml", RUN).unwrap();
    files
        .folder
        .save_entry(Path::new("a.toml"), RUN, &old, &entry("b", &["c"]))
        .unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

// Checks

#[test]
fn problems_name_the_field() {
    assert_eq!(check(&entry("a", &["b", "{paths}"])), Problems::default());
    let bad = check(&entry(" ", &[]));
    assert!(bad.name.is_some() && bad.command.is_some() && bad.extensions.is_none());
    for command in [&["{paths}"][..], &["a", "-x={paths}"], &[""]] {
        assert!(check(&entry("a", command)).command.is_some());
        // The menu agrees.
        assert!(write_entry("a.toml", "", None, &entry("a", command)).is_err());
    }
    let mut tar = entry("a", &["b"]);
    tar.extensions = vec!["tar.gz".into()];
    assert!(check(&tar).extensions.unwrap().contains("“gz”"));
}

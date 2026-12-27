// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use super::*;
use crate::testing::{slashes, whole};

/// The folder of a sidebar, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("usrfm-sidebar-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(&root).unwrap();
        let dir = Self(root);
        for (name, text) in files {
            dir.add(name, text);
        }
        dir
    }

    fn sidebar(&self) -> PathBuf {
        self.0.join("sidebar")
    }

    fn add(&self, name: &str, text: &str) {
        let path = self.sidebar().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, whole(text)).unwrap();
    }

    fn folder(&self) -> Folder {
        Folder::new(self.sidebar(), Some(whole("/home/me").into()))
    }

    fn read(&self) -> Files {
        self.folder().read().unwrap()
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.sidebar().join(name)).unwrap()
    }

    fn names(&self, dir: &str) -> Vec<String> {
        let list = fs::read_dir(self.sidebar().join(dir)).unwrap();
        let mut names: Vec<_> = list
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(name: &str, path: &str) -> Entry {
    Entry {
        name: name.into(),
        target: Target::Folder(whole(path).into()),
        icon: None,
        color: None,
    }
}

fn names(items: &[Item]) -> Vec<&str> {
    items.iter().map(|item| item.name.as_str()).collect()
}

fn error(text: &str) -> String {
    parse("x.toml", &whole(text), Some(Path::new(&whole("/home/me")))).unwrap_err()
}

#[test]
fn reads_entries_and_categories_in_order() {
    let dir = Dir::new(&[
        ("20-b.toml", "path = \"/b\""),
        ("5-a.toml", "path = \"~/a\"\nname = \"First\""),
        ("notes.txt", "not an entry"),
        (".hidden.toml", "path = \"/x\""),
        (
            "10-Work/10-x.toml",
            "path = \"/x\"\nicon = \"code\"\ncolor = \"blue\"",
        ),
        ("9-Empty/category.toml", "name = \"A/B\"\nicon = \"music\""),
    ]);
    let files = dir.read();
    assert_eq!(names(&files.items), ["First", "b"]);
    assert_eq!(files.items[0].path(), Some(Path::new(&whole("/home/me/a"))));
    let [empty, work] = &files.categories[..] else {
        panic!("{:?}", files.categories);
    };
    assert_eq!((&*empty.name, empty.icon), ("A/B", Some(Icon::Music)));
    assert!(empty.items.is_empty() && empty.problem.is_none());
    let inside = work.items[0].entry.as_ref().unwrap();
    assert_eq!(
        (inside.icon, inside.color),
        (Some(Icon::Code), Some("blue"))
    );
    assert_eq!(work.items[0].category(), Some("10-Work"));
}

#[test]
fn a_missing_folder_is_empty() {
    let dir = Dir::new(&[]);
    assert_eq!(dir.read(), Files::default());
    assert!(!dir.sidebar().exists());
}

#[test]
fn says_what_is_wrong() {
    assert!(error("name = \"x\"").contains("no path"));
    assert!(error("path = \"$HOME/x\"").contains("whole path"));
    assert!(error("path = \"~other/x\"").contains("whole path"));
    assert!(error("path = \"/x\"\nicon = \"nope\"").contains("nope"));
    assert!(error("path = \"/x\"\ncolor = \"#fff\"").contains("#fff"));
    assert!(error("path = \"/x\"\npth = 1").contains("pth"));
    // Kinds of a newer usrfm stay as they are and keep their name.
    let dir = Dir::new(&[
        ("1-a.toml", "name = \"Server\"\nurl = \"gopher://host\""),
        ("2-my-box.toml", "= broken"),
        ("3-Bad/category.toml", "icon = \"nope\""),
    ]);
    let files = dir.read();
    assert_eq!(names(&files.items), ["Server", "my-box"]);
    assert!(files.items.iter().all(|item| item.entry.is_err()));
    assert!(
        files.categories[0]
            .problem
            .as_ref()
            .unwrap()
            .contains("nope")
    );
}

#[test]
fn adds_entries_at_any_place() {
    let dir = Dir::new(&[]);
    let folder = dir.folder();
    folder
        .add(None, None, &entry("One", "/home/me/one"))
        .unwrap();
    folder.add(None, None, &entry("Two", "/two")).unwrap();
    let file = folder
        .add(None, Some("10-one.toml"), &entry("Zero", "/zero"))
        .unwrap();
    assert_eq!(names(&dir.read().items), ["Zero", "One", "Two"]);
    assert!(dir.read().find(&file).is_some());
    let text = dir.text("10-one.toml");
    // Windows writes the other slash, and it can be doubled.
    let path = text.replace("\\\\", "/").replace('\\', "/");
    assert!(text.starts_with("# ") && path.contains("~/one"), "{text}");
    // The same name again gets another file.
    folder.add(None, None, &entry("One", "/other")).unwrap();
    assert_eq!(dir.read().items.len(), 4);
}

#[test]
fn moves_entries_between_categories() {
    let dir = Dir::new(&[
        ("10-a.toml", "path = \"/a\""),
        ("20-W/10-x.toml", "path = \"/x\""),
        ("20-W/11-y.toml", "path = \"/y\""),
        ("20-W/readme.md", ""),
    ]);
    let folder = dir.folder();
    let item = dir.read().items[0].clone();
    // There is no number between 10 and 11, so the others move too.
    let new = folder
        .place(&item, Some("20-W"), Some("11-y.toml"))
        .unwrap();
    let files = dir.read();
    assert!(files.items.is_empty());
    assert_eq!(names(&files.categories[0].items), ["x", "a", "y"]);
    assert!(files.find(&new).is_some());
    let item = files.categories[0].items[2].clone();
    folder.place(&item, None, None).unwrap();
    assert_eq!(names(&dir.read().items), ["y"]);
    // What the user saw is gone.
    assert_eq!(folder.place(&item, None, None).unwrap_err(), CHANGED);
}

#[test]
fn keeps_comments_and_hand_edits() {
    let text = "# mine\nname = \"A\" # why\npath = \"~/a/\"\nicon = \"code\"\n";
    let dir = Dir::new(&[("1-a.toml", text)]);
    let folder = dir.folder();
    let item = dir.read().items[0].clone();
    let mut new = item.entry.clone().unwrap();
    new.name = "B".into();
    new.icon = None;
    folder.change(&item, &new).unwrap();
    assert_eq!(
        dir.text("1-a.toml"),
        "# mine\nname = \"B\" # why\npath = \"~/a/\"\n"
    );

    let item = dir.read().items[0].clone();
    dir.add("1-a.toml", "path = \"/by/hand\"");
    assert_eq!(folder.change(&item, &new).unwrap_err(), CHANGED);
    assert_eq!(folder.remove(&item).unwrap_err(), CHANGED);
    assert_eq!(dir.text("1-a.toml"), whole("path = \"/by/hand\""));
}

#[test]
fn adds_renames_and_removes_categories() {
    let dir = Dir::new(&[]);
    let folder = dir.folder();
    assert_eq!(folder.add_category("Work", None, 200).unwrap(), "210-Work");
    let slash = folder.add_category("A/B", Some(Icon::Music), 200).unwrap();
    assert_eq!(slash, "220-a-b");
    let files = dir.read();
    assert_eq!(files.categories[1].name, "A/B");
    folder
        .add(Some("210-Work"), None, &entry("x", "/x"))
        .unwrap();

    let work = dir.read().categories[0].clone();
    assert_eq!(
        folder.change_category(&work, "7 zip", None).unwrap(),
        "210-7 zip"
    );
    let work = dir.read().categories[0].clone();
    assert_eq!((&*work.name, work.items.len()), ("7 zip", 1));
    // A name that no folder can have goes into the file.
    folder
        .change_category(&work, "x/y", Some(Icon::Code))
        .unwrap();
    let work = dir.read().categories[0].clone();
    assert_eq!((&*work.name, work.icon), ("x/y", Some(Icon::Code)));
    folder.change_category(&work, "z", None).unwrap();
    assert_eq!(dir.text("210-7 zip/category.toml"), "name = \"z\"\n");

    // Something of the user is in there.
    dir.add("210-7 zip/letter.odt", "dear");
    let work = dir.read().categories[0].clone();
    assert!(folder.remove_category(&work).is_err());
    assert_eq!(dir.names("210-7 zip").len(), 3);
    fs::remove_file(dir.sidebar().join("210-7 zip/letter.odt")).unwrap();
    folder.remove_category(&work).unwrap();
    assert_eq!(dir.names(""), ["220-a-b"]);
}

#[test]
fn built_in_sections_have_a_place_between_categories() {
    let known = ["personal", "disks"];
    let order = |names: &[&str]| {
        let names: Vec<String> = names.iter().map(|&name| name.into()).collect();
        numbered(&names, &known)
    };
    assert_eq!(order(&[]), ["100-personal", "200-disks"]);
    assert_eq!(order(&["disks", "personal"]), ["100-disks", "200-personal"]);
    assert_eq!(order(&["150-disks", "nope"]), ["150-disks", "200-personal"]);
    assert_eq!(
        order(&["90-disks", "30-personal"]),
        ["30-personal", "90-disks"]
    );

    let dir = Dir::new(&[("210-W/10-x.toml", "path = \"/x\"")]);
    let built_in = order(&[]);
    // The category goes to the top, then the disks above it.
    let names = ["210-W".into(), built_in[0].clone(), built_in[1].clone()];
    let new = dir.folder().arrange(&names, 0, |ix| ix == 0).unwrap();
    assert_eq!(new, ["050-W", "100-personal", "200-disks"]);
    assert_eq!(dir.names(""), ["050-W"]);
    let names = [new[2].clone(), new[0].clone(), new[1].clone()];
    let new = dir.folder().arrange(&names, 0, |ix| ix == 1).unwrap();
    assert_eq!(new, ["025-disks", "050-W", "100-personal"]);
    assert_eq!(dir.names(""), ["050-W"]);
}

#[cfg(unix)]
#[test]
fn never_changes_what_is_behind_a_link() {
    let dir = Dir::new(&[("30-own.toml", "path = \"/own\"")]);
    let outside = dir.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("1-a.toml"), "path = \"/a\"").unwrap();
    std::os::unix::fs::symlink(&outside, dir.sidebar().join("10-L")).unwrap();
    std::os::unix::fs::symlink(outside.join("1-a.toml"), dir.sidebar().join("20-f.toml")).unwrap();
    let folder = dir.folder();
    let files = dir.read();
    assert_eq!(names(&files.categories[0].items), ["a"]);
    let inside = &files.categories[0].items[0];
    assert!(folder.remove(inside).is_err());
    assert!(folder.place(&files.items[1], Some("10-L"), None).is_err());
    assert!(folder.change(&files.items[0], &entry("x", "/x")).is_err());
    folder.remove(&files.items[0]).unwrap();
    folder.remove_category(&files.categories[0]).unwrap();
    assert_eq!(dir.names(""), ["30-own.toml"]);
    assert_eq!(
        fs::read_to_string(outside.join("1-a.toml")).unwrap(),
        "path = \"/a\""
    );
}

#[test]
fn paths_are_short_and_full() {
    let home = whole("/home/me");
    let home = Some(Path::new(&home));
    let short = |path: &str| slashes(short_path(Path::new(path), home).unwrap());
    for (text, path) in [("~", "/home/me"), ("~/a b", "/home/me/a b"), ("/x", "/x")] {
        let (text, path) = (whole(text), whole(path));
        assert_eq!(full_path(&text, home).unwrap(), Path::new(&path));
        assert_eq!(short(&path), text);
    }
    assert_eq!(short(&whole("/home/mean")), whole("/home/mean"));
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use super::super::custom::tests::{Dir, svg};
use super::*;

fn index(name: &str, inherits: &str, folders: &[(&str, &str)]) -> String {
    let names: Vec<_> = folders.iter().map(|(name, _)| *name).collect();
    let mut text = format!(
        "# comment\n[Icon Theme]\nName={name}\nName[de]=Anders\nInherits={inherits}\nDirectories={},\n",
        names.join(",")
    );
    for (name, keys) in folders {
        text += &format!("\n[{name}]\n{}\n", keys.replace(' ', "\n"));
    }
    text
}

const PLACES: &str = "Context=Places Type=Fixed";

#[test]
fn takes_the_best_size_and_inherits() {
    let dir = Dir::new();
    let (small, large) = (format!("Size=22 {PLACES}"), format!("Size=48 {PLACES}"));
    let main = [
        ("22/places", small.as_str()),
        ("48/places", large.as_str()),
        ("48@2/places", "Size=48 Scale=2 Context=Places Type=Fixed"),
        (
            "any/actions",
            "Size=16 MinSize=8 MaxSize=512 Context=Actions Type=Scalable",
        ),
        ("../outside", large.as_str()),
    ];
    dir.write(
        "main/index.theme",
        &index("Main", "gone,base,hicolor", &main),
    )
    .write("main/22/places/folder.svg", &svg(1, "#000"))
    .write("main/48/places/folder.svg", &svg(2, "#000"))
    .write("main/48@2/places/folder.svg", &svg(3, "#000"))
    .write("main/any/actions/go-up-symbolic.svg", &svg(4, "#000"))
    .write("outside/user-home.svg", &svg(5, "#000"))
    // A loop, and a theme in another root.
    .write(
        "base/index.theme",
        &index("Base", "main,far", &[("p", "Size=32")]),
    )
    .write("base/p/user-home.svg", &svg(6, "#000"))
    .write("base/p/folder.svg", &svg(7, "#000"))
    .write(
        "root/far/index.theme",
        &index("Far", "", &[("m", "Size=64 Context=MimeTypes")]),
    )
    .write("root/far/m/text-x-rust.svg", &svg(8, "#000"))
    .write("root/far/m/text-x-makefile.svg", &svg(9, "#000"))
    .write(
        "root/hicolor/index.theme",
        &index("Hicolor", "", &[("d", "Size=48 Context=Devices")]),
    )
    .write("root/hicolor/d/computer.svg", &svg(10, "#000"))
    .write("root/hicolor/d/text-x-rust.svg", &svg(11, "#000"));
    let pack = read_with(&dir.0.join("main"), &[dir.0.join("root")]).unwrap();
    assert_eq!((pack.info.name.as_str(), pack.info.format), ("Main", LINUX));
    let is = |text: &Arc<str>, width| assert_eq!(**text, svg(width, "#000"));
    is(&pack.icons[&Icon::Folder], 2);
    is(&pack.icons[&Icon::Up], 4);
    is(&pack.icons[&Icon::Home], 6);
    is(&pack.icons[&Icon::Computer], 10);
    is(&pack.extensions["rs"], 8);
    is(&pack.names["Makefile"], 9);
    assert_eq!(pack.icons.len(), 4);
}

#[test]
fn measures_sizes_like_the_specification() {
    let theme = |keys: &str| {
        let keys = keys
            .split(' ')
            .map(|key| key.split_once('=').unwrap())
            .collect();
        folder(Path::new("/t"), "a", &keys).map(|folder| folder.distance(48))
    };
    assert_eq!(theme("Size=48 Type=Fixed"), Some(0));
    assert_eq!(theme("Size=32 Type=Fixed"), Some(16));
    assert_eq!(theme("Size=46"), Some(0));
    assert_eq!(theme("Size=44 Threshold=1"), Some(3));
    assert_eq!(
        theme("Size=128 MinSize=8 MaxSize=512 Type=Scalable"),
        Some(0)
    );
    assert_eq!(theme("Size=x"), None);
    assert_eq!(theme("Size=99999999999999999999"), None);
    assert_eq!(theme("Size=48 Context=Emotes"), None);
}

#[cfg(unix)]
#[test]
fn links_may_only_lead_to_themes() {
    use std::os::unix::fs::symlink;
    let dir = Dir::new();
    let places = [("p", "Size=48 Context=Places")];
    dir.write("a/index.theme", &index("A", "", &places))
        .write("b/index.theme", &index("B", "", &places))
        .write("a/p/blue.svg", &svg(1, "#000"))
        .write("b/p/folder.svg", &svg(2, "#000"))
        .write("secret.svg", &svg(9, "#000"));
    symlink("blue.svg", dir.0.join("a/p/folder-music.svg")).unwrap();
    symlink("../../b/p/folder.svg", dir.0.join("a/p/folder.svg")).unwrap();
    symlink("../../secret.svg", dir.0.join("a/p/user-home.svg")).unwrap();
    symlink("gone.svg", dir.0.join("a/p/user-desktop.svg")).unwrap();
    let pack = read_with(&dir.0.join("a"), &[]).unwrap();
    assert_eq!(&*pack.icons[&Icon::Folder], svg(2, "#000"));
    assert_eq!(&*pack.icons[&Icon::Music], svg(1, "#000"));
    assert_eq!(pack.icons.len(), 2);
    assert!(pack.info.problems[0].contains("outside of the icon themes"));
}

#[test]
fn lists_installed_themes() {
    let dir = Dir::new();
    let places = [("p", "Size=48 Context=Places")];
    let visible = index("zebra", "", &places);
    dir.write("one/zebra/index.theme", &visible)
        .write("one/zebra/p/folder.svg", "")
        .write(
            "one/arrows/index.theme",
            "[Icon Theme]\nName=Arrows\nInherits=zebra\n",
        )
        .write("one/arrows/cursors/left_ptr", "")
        .write("one/hicolor/index.theme", &visible)
        .write("one/hicolor/p/a.svg", "")
        .write("one/file.svg", "")
        .write("two/zebra/index.theme", &index("Other zebra", "", &places))
        .write("two/zebra/p/a.svg", "")
        .write("two/ant/index.theme", &index("Ant", "", &places))
        .write("two/ant/p/a.svg", "")
        .write(
            "two/hidden/index.theme",
            &visible.replace("Name=zebra", "Hidden=true"),
        )
        .write("two/hidden/p/a.svg", "");
    let roots = [dir.0.join("one"), dir.0.join("gone"), dir.0.join("two")];
    let expected = [
        ("Ant".to_string(), dir.0.join("two/ant")),
        ("zebra".to_string(), dir.0.join("one/zebra")),
    ];
    assert_eq!(themes_in(&roots), expected);
    assert!(
        read(&dir.0.join("one/arrows"))
            .unwrap_err()
            .contains("without icons")
    );
}

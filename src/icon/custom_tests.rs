// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::sync::atomic::{AtomicUsize, Ordering};

use super::super::{CUSTOM, IconSet, bundled};
use super::*;
use crate::settings::IconSettings;

/// A folder for a test, removed at the end.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("usrfm-pack-{}-{count}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    pub fn write(&self, path: &str, text: &str) -> &Self {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self
    }

    fn read(&self) -> Loaded {
        read(&self.0, "").unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The width tells the test icons apart.
pub fn svg(width: u32, color: &str) -> String {
    format!(
        "<svg viewBox=\"0 0 24 24\"><rect width=\"{width}\" height=\"9\" fill=\"{color}\"/></svg>"
    )
}

fn settings(path: &Path) -> IconSettings {
    IconSettings {
        pack: CUSTOM.into(),
        style: String::new(),
        custom: Some(path.into()),
        ..Default::default()
    }
}

#[test]
fn reads_a_folder_of_svg_files() {
    let dir = Dir::new();
    assert!(read(&dir.0, "").unwrap_err().contains("No known icons"));
    dir.write("house.svg", &svg(3, "#000"))
        .write("folder.svg", "not a drawing")
        .write("eye.svg", "<svg><g></svg>")
        .write("copy.svg", &" ".repeat(MAX_SVG as usize + 1));
    let pack = dir.read();
    assert_eq!(&*pack.icons[&Icon::Home], svg(3, "#000"));
    let info = &pack.info;
    assert_eq!((info.format, info.found, info.own), (FOLDER, 1, 0));
    assert_eq!(info.missing.len(), Icon::ALL.len() - 1);
    assert!(info.missing.contains(&"folder") && !info.missing.contains(&"home"));
    let problems = info.problems.join("\n");
    assert!(problems.contains("folder.svg cannot be used: it is not an SVG file."));
    assert!(problems.contains("copy.svg cannot be used: it is larger than 256 kB."));
    assert!(problems.contains("The icon “visible” is broken"));

    // The rest comes from Phosphor.
    let icons = IconSet::new(&bundled(), &settings(&dir.0));
    assert_eq!(icons.error, None);
    assert_eq!(icons.drawings.len(), Icon::ALL.len());
    assert!(icons.drawings[&Icon::Home].svg().contains("<path"));
}

#[test]
fn reports_what_is_no_pack() {
    let dir = Dir::new();
    dir.write("notes.txt", "hi").write("bad.json", "{}");
    assert!(
        check_pack(&dir.0.join("nope"))
            .unwrap_err()
            .contains("does not exist")
    );
    assert!(
        check_pack(&dir.0.join("notes.txt"))
            .unwrap_err()
            .contains("not an icon pack")
    );
    assert!(
        check_pack(&dir.0.join("bad.json"))
            .unwrap_err()
            .contains("not an Iconify set")
    );
    let icons = IconSet::new(&bundled(), &settings(&dir.0));
    assert!(icons.error.is_some());
    assert_eq!(icons.drawings.len(), Icon::ALL.len());
}

const TOML: &str = r#"
name = "Berries"
author = "Mia"
license = "CC0-1.0"
url = "https://example.org"

[[styles]]
name = "Line"
folder = "line"

[[styles]]
name = "Filled"
folder = "filled"

[icons]
folder = "basket.svg"

[extensions]
rs = "crab.svg"
"TAR.GZ" = "box.svg"

[names]
node_modules = "box.svg"
Dockerfile = "crab.svg"
"#;

#[test]
fn reads_pack_toml() {
    let dir = Dir::new();
    dir.write("pack.toml", TOML)
        .write("line/basket.svg", &svg(1, "#000"))
        .write("filled/basket.svg", &svg(2, "#000"))
        .write("filled/home.svg", &svg(3, "#000"))
        .write("crab.svg", &svg(4, "red"))
        .write("box.svg", &svg(5, "#000"));
    // The folder is listed. The archive and the package are found because box is a known name.
    let info = check_pack(&dir.0).unwrap();
    assert_eq!(info.problems, Vec::<String>::new());
    assert_eq!(info.name, "Berries");
    assert_eq!(info.author.as_deref(), Some("Mia"));
    assert_eq!(info.license.as_deref(), Some("CC0-1.0"));
    assert_eq!(info.url.as_deref(), Some("https://example.org"));
    assert_eq!((info.format, info.found, info.own), (PACK_TOML, 3, 4));
    assert_eq!(
        (info.styles, info.style),
        (vec!["Line".into(), "Filled".into()], "Line".into())
    );
    // The main file works as well as the folder.
    assert_eq!(check_pack(&dir.0.join("pack.toml")).unwrap().found, 3);

    let filled = read(&dir.0, "Filled").unwrap();
    assert_eq!(&*filled.icons[&Icon::Folder], svg(2, "#000"));
    assert_eq!(&*filled.icons[&Icon::Home], svg(3, "#000"));

    let icons = IconSet::new(&bundled(), &settings(&dir.0));
    let own = |name: &str, is_dir| icons.for_entry(Path::new(name), is_dir).own;
    assert!(own("main.rs", false).unwrap().has_own_colors());
    assert!(own("MAIN.RS", false).is_some());
    assert!(!own("backup.v2.tar.gz", false).unwrap().has_own_colors());
    assert!(own("node_modules", true).is_some());
    assert!(own("Dockerfile", false).is_some());
    for (name, is_dir) in [
        ("a.gz", false),
        (".rs", false),
        ("src.rs", true),
        ("", false),
    ] {
        assert!(own(name, is_dir).is_none(), "{name}");
    }
    assert_eq!(
        icons.for_entry(Path::new("main.rs"), false).icon,
        Icon::Code
    );
    assert_eq!(
        icons.for_entry(Path::new("node_modules"), true).icon,
        Icon::Folder
    );
}

#[test]
fn mistakes_in_pack_toml_do_not_stop_the_rest() {
    let dir = Dir::new();
    dir.write("inside/folder.svg", &svg(1, "#000"))
        .write("home.svg", &svg(2, "#000"))
        .write("secret.svg", &svg(9, "#000"))
        .write(
            "inside/pack.toml",
            "nmae = \"x\"\nname = 3\nurl = \"javascript:x\"\ncolors = \"pink\"\n\
             [[styles]]\nname = \"Up\"\nfolder = \"..\"\n[[styles]]\nname = \"Gone\"\nfolder = \"gone\"\n\
             [icons]\nhome = \"../home.svg\"\nmusic = \"gone.svg\"\npictures = 4\nbanana = \"folder.svg\"\n\
             [extensions]\ntxt = \"pack.toml\"\nmd = \"folder.svg\"\nrs = \"/etc/passwd.svg\"\n",
        );
    let pack = read(&dir.0.join("inside"), "").unwrap();
    assert_eq!((pack.info.found, pack.info.own), (1, 1));
    assert_eq!(pack.info.name, "inside");
    assert_eq!(pack.info.url, None);
    let problems = pack.info.problems.join("\n");
    for part in [
        "“nmae” is not known",
        "“name” must be text",
        "“url” must start with https://",
        "“colors” must be",
        "[[styles]] .. is outside of the pack",
        "[[styles]] The folder gone is missing",
        "../home.svg is outside of the pack",
        "gone.svg is missing",
        "[icons] pictures: the file must be text",
        "“banana” is not an icon of usrfm",
        "pack.toml is not an SVG or PNG file",
        "/etc/passwd.svg is outside of the pack",
    ] {
        assert!(problems.contains(part), "{part} is not in:\n{problems}");
    }

    dir.write("inside/pack.toml", "name = ");
    assert!(
        check_pack(&dir.0.join("inside"))
            .unwrap_err()
            .contains("has a mistake")
    );
}

#[cfg(unix)]
#[test]
fn links_cannot_leave_the_pack() {
    use std::os::unix::fs::symlink;
    let dir = Dir::new();
    dir.write("secret.svg", &svg(9, "#000"))
        .write("pack/folder.svg", &svg(1, "#000"));
    symlink("folder.svg", dir.0.join("pack/file.svg")).unwrap();
    symlink("../secret.svg", dir.0.join("pack/home.svg")).unwrap();
    let pack = read(&dir.0.join("pack"), "").unwrap();
    assert!(pack.icons.contains_key(&Icon::File) && !pack.icons.contains_key(&Icon::Home));
    assert_eq!(pack.info.problems, ["home.svg is outside of the pack."]);
}

#[test]
fn colors_come_from_the_user_then_the_pack() {
    let dir = Dir::new();
    dir.write("folder.svg", &svg(1, "red"))
        .write("home.svg", &svg(1, "#000"));
    let own = |colors| {
        let settings = IconSettings {
            colors,
            ..settings(&dir.0)
        };
        let icons = IconSet::new(&bundled(), &settings);
        [Icon::Folder, Icon::Home, Icon::Music].map(|icon| icons.drawings[&icon].has_own_colors())
    };
    assert_eq!(own(IconColors::Auto), [true, false, false]);
    assert_eq!(own(IconColors::Theme), [false, false, false]);
    assert_eq!(own(IconColors::Original), [true, true, false]);
    for (colors, expected) in [("theme", None), ("original", Some(()))] {
        dir.write("pack.toml", &format!("colors = \"{colors}\""));
        let pack = Drawing::new(&svg(1, "red"), dir.read().colors.unwrap()).unwrap();
        assert_eq!(pack.has_own_colors(), expected.is_some());
    }
}

#[test]
fn thickness_and_fill_work_for_own_packs() {
    let dir = Dir::new();
    dir.write(
        "folder.svg",
        "<svg viewBox=\"0 0 24 24\"><path d=\"M2 2h9v9z\" opacity=\".2\"/>\
         <path d=\"M2 2h9\" stroke=\"#000\" stroke-width=\"2\"/></svg>",
    );
    let mut settings = settings(&dir.0);
    let icons = IconSet::new(&bundled(), &settings);
    assert_eq!((icons.thickness, icons.fill), (Some(2.), Some(0.2)));
    settings.thickness = Some(1.25);
    settings.fill = Some(0.5);
    let icons = IconSet::new(&bundled(), &settings);
    let svg = icons.drawings[&Icon::Folder].svg();
    assert!(
        svg.contains("stroke-width=\"1.25\"") && svg.contains("0.5"),
        "{svg}"
    );
}

/// Enough icons for a style, all with the same body.
fn iconify_icons(name: impl Fn(&str) -> String) -> String {
    let names = [
        "archive",
        "arrow-left",
        "check",
        "copy",
        "desktop",
        "download",
        "file",
        "folder",
        "home",
        "list",
        "music",
        "image",
        "usb",
    ];
    let icon = |icon: &&str| {
        format!(
            "\"{}\": {{\"body\": \"<path d='M0 0h9v9z'/>\"}}",
            name(icon)
        )
    };
    names.iter().map(icon).collect::<Vec<_>>().join(",")
}

#[test]
fn reads_iconify_sets() {
    let dir = Dir::new();
    let icons = [
        iconify_icons(|name| name.into()),
        iconify_icons(|name| format!("{name}-fill")),
    ];
    let json = format!(
        r#"{{"prefix": "demo", "width": 24, "height": 24, "lastModified": 1, "categories": {{"a": ["b"]}},
        "icons": {{{}, "eye": {{"body": "<path fill='currentColor' d='M0 0h9v9z'/>", "width": 32, "left": 2}}}},
        "aliases": {{
            "arrow-right": {{"parent": "arrow-left", "hFlip": true}},
            "arrow-up": {{"parent": "arrow-right", "rotate": 3}},
            "caret-right": {{"parent": "caret-left"}}, "caret-left": {{"parent": "caret-right"}},
            "gear": {{"parent": "nope"}}
        }}}}"#,
        icons.join(",")
    );
    dir.write("icons.json", &json).write(
        "info.json",
        r#"{"name": "Demo Icons", "author": {"name": "Ann", "url": "https://example.org"},
           "license": {"title": "MIT License", "spdx": "MIT"}}"#,
    );
    let pack = dir.read();
    let info = &pack.info;
    assert_eq!((info.format, info.name.as_str()), (ICONIFY, "Demo Icons"));
    assert_eq!(
        (info.author.as_deref(), info.license.as_deref()),
        (Some("Ann"), Some("MIT"))
    );
    assert_eq!(info.styles, ["Regular", "Filled"]);
    assert_eq!(info.problems, Vec::<String>::new());
    assert!(info.missing.contains(&"settings") && info.missing.contains(&"chevron"));
    assert!(pack.icons[&Icon::Folder].contains("viewBox=\"0 0 24 24\""));
    assert!(pack.icons[&Icon::Visible].contains("viewBox=\"2 0 32 24\""));
    let right = &pack.icons[&Icon::Forward];
    assert!(
        right.contains("transform=\"translate(24 -0) scale(-1 1)\""),
        "{right}"
    );
    let up = &pack.icons[&Icon::Up];
    assert!(
        up.contains("transform=\"rotate(-90 12 12) translate(24 -0) scale(-1 1)\""),
        "{up}"
    );
    assert_eq!(
        read(&dir.0.join("icons.json"), "Filled")
            .unwrap()
            .info
            .style,
        "Filled"
    );
}

#[test]
fn iconify_sets_can_name_their_styles() {
    let dir = Dir::new();
    let icons = [
        iconify_icons(|name| format!("outline-{name}-1")),
        iconify_icons(|name| format!("solid-{name}-1")),
    ];
    dir.write(
        "set.json",
        &format!(
            r#"{{"prefix": "demo", "info": {{"name": "D", "author": "Ann", "license": "MIT"}},
            "prefixes": {{"outline": "Fine lines"}}, "icons": {{{}}}}}"#,
            icons.join(",")
        ),
    );
    let info = check_pack(&dir.0.join("set.json")).unwrap();
    assert_eq!(info.styles, ["Fine lines", "Solid"]);
    assert_eq!((info.author.as_deref(), info.found), (Some("Ann"), 16));
}

/// Times and results for the themes of this PC, or for the packs in `USRFM_PACKS`:
/// `cargo test real_themes -- --ignored --nocapture`
#[test]
#[ignore = "depends on the installed themes"]
fn real_themes() {
    let packs = bundled();
    let start = Instant::now();
    let themes = match std::env::var_os("USRFM_PACKS") {
        Some(paths) => std::env::split_paths(&paths)
            .map(|path| (path.display().to_string(), path))
            .collect(),
        None => super::super::installed_themes(),
    };
    println!("{} themes found in {:?}", themes.len(), start.elapsed());
    for (name, path) in themes {
        let start = Instant::now();
        let info = check_pack(&path);
        let read = start.elapsed();
        let start = Instant::now();
        let icons = IconSet::new(&packs, &settings(&path));
        let made = start.elapsed();
        let own = |icon: &Icon| icons.drawings[icon].has_own_colors();
        let colorful: Vec<_> = Icon::ALL
            .iter()
            .filter(|i| own(i))
            .map(|i| i.name())
            .collect();
        println!(
            "\n{name}: read {read:?}, read and made {made:?}\n{info:#?}\ncolorful: {colorful:?}"
        );
        let start = Instant::now();
        let count = icons
            .extensions
            .keys()
            .filter(|e| {
                icons
                    .for_entry(Path::new(&format!("a.{e}")), false)
                    .own
                    .is_some()
            })
            .count();
        println!("{count} extensions drawn in {:?}", start.elapsed());
    }
}

#[test]
fn single_icons_get_other_drawings() {
    let dir = Dir::new();
    dir.write(
        "mine.SVG",
        r#"<svg viewBox="0 0 8 8"><path d="M1 1H7V7Z"/></svg>"#,
    );
    let packs = bundled();
    let mut settings = IconSettings::default();
    let before = IconSet::new(&packs, &settings);
    let mut set = |name: &str, source: &str| {
        settings.single.insert(name.into(), source.into());
    };
    set("home", "folder");
    set("folder", "home");
    set("disk", "lucide:usb");
    set("music", dir.0.join("mine.SVG").to_str().unwrap());
    set("videos", "/no/such/file.svg");
    set("nonsense", "home");
    set("trash", "nowhere:trash");
    let after = IconSet::new(&packs, &settings);
    let svg = |set: &IconSet, icon| set.drawings[&icon].svg().to_string();
    // They change places.
    assert_eq!(svg(&after, Icon::Home), svg(&before, Icon::Folder));
    assert_eq!(svg(&after, Icon::Folder), svg(&before, Icon::Home));
    let lucide = packs.iter().find(|pack| pack.id == "lucide").unwrap();
    assert_eq!(svg(&after, Icon::Disk), lucide.style("Bold").icons["usb"]);
    assert_ne!(svg(&after, Icon::Music), svg(&before, Icon::Music));
    // Broken ones stay as they were, and say why.
    for icon in [Icon::Videos, Icon::Trash] {
        assert_eq!(svg(&after, icon), svg(&before, icon));
    }
    assert_eq!(after.single_problems.len(), 3);
}

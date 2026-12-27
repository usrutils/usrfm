// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::process::Command;
use std::sync::atomic::AtomicUsize;

use super::names::{inside, link_stays_inside, unpacked_name};
use super::*;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("usrfm-archive-{id}-{count}"));
        fs::create_dir_all(root.join("out")).unwrap();
        Self(root)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// A folder with everything that is hard to pack.
    fn tree(&self) -> PathBuf {
        let tree = self.path("Fotos ä 日本");
        let long = "a long folder name that repeats itself ".repeat(4);
        // Windows cannot have a space at the end.
        let long = if cfg!(windows) {
            long.trim_end()
        } else {
            &long
        };
        fs::create_dir_all(tree.join("empty folder")).unwrap();
        fs::create_dir_all(tree.join(long)).unwrap();
        fs::write(tree.join("empty.txt"), "").unwrap();
        fs::write(tree.join("grüße 🦀.txt"), "hello\n").unwrap();
        fs::write(tree.join(long).join("deep.txt"), "deep").unwrap();
        fs::write(tree.join("-rf"), "looks like an option").unwrap();
        let mixed: Vec<u8> = (0..3_000_000u32)
            .map(|n| (n.wrapping_mul(2_654_435_761) >> (n % 24)) as u8)
            .collect();
        fs::write(tree.join("mixed.bin"), mixed).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let script = tree.join("run.sh");
            fs::write(&script, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o750)).unwrap();
            symlink("empty.txt", tree.join("link")).unwrap();
            symlink("empty folder", tree.join("link to folder")).unwrap();
            symlink("../empty.txt", tree.join(long).join("link up")).unwrap();
        }
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
        for name in ["grüße 🦀.txt", "empty folder"] {
            let file = crate::paths::open_for_dates(&tree.join(name)).unwrap();
            file.set_modified(old).unwrap();
        }
        tree
    }

    fn names(&self, dir: &str) -> Vec<String> {
        let entries = fs::read_dir(self.path(dir)).unwrap();
        let mut names: Vec<_> = entries
            .map(|e| composed(e.unwrap().file_name().to_str().unwrap()))
            .collect();
        names.sort();
        names
    }

    fn extract(&self, archive: &str) -> Extract {
        Extract {
            archives: vec![self.path(archive)],
            target: Some(self.path("out")),
            own_folder: false,
            password: None,
        }
    }

    fn compress(&self, paths: Vec<PathBuf>, format: NewFormat) -> Compress {
        Compress {
            paths,
            folder: self.0.clone(),
            name: format!("new{}", format.ending()),
            format,
            level: Level::Fast,
            dictionary: Dictionary::Auto,
            solid: Solid::Blocks(16),
            password: None,
            hide_names: false,
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Waits for the end of a job, and answers its questions in this order.
fn wait(job: &Job, answers: Vec<Answer>) -> (Event, Vec<Question>) {
    let mut answers = answers.into_iter();
    let mut asked = Vec::new();
    loop {
        match job.events.recv_blocking().unwrap() {
            Event::Progress(progress) => assert!((0. ..=1.).contains(&progress.part)),
            Event::Ask(question) => {
                asked.push(question);
                match answers.next() {
                    Some(answer) => job.answer(answer),
                    None => job.cancel(),
                }
            }
            end => return (end, asked),
        }
    }
}

fn done(job: &Job, answers: Vec<Answer>) -> Report {
    match wait(job, answers) {
        (Event::Done(report), _) => report,
        end => panic!("{end:?}"),
    }
}

/// Some programs on a Mac write ä as two characters. The Mac sees the same name in both.
fn composed(name: &str) -> String {
    name.replace("a\u{308}", "ä").replace("u\u{308}", "ü")
}

type Tree = BTreeMap<PathBuf, (Vec<u8>, u32, u64)>;

/// Everything about a folder that must survive.
fn read_tree(root: &Path) -> Tree {
    let mut tree = Tree::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let data = fs::symlink_metadata(&path).unwrap();
            let content = if data.is_dir() {
                open.push(path.clone());
                b"folder".to_vec()
            } else if data.is_symlink() {
                fs::read_link(&path)
                    .unwrap()
                    .into_os_string()
                    .into_encoded_bytes()
            } else {
                fs::read(&path).unwrap()
            };
            let time = data.modified().unwrap();
            let time = time
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs();
            let facts = if data.is_symlink() {
                (0, 0)
            } else {
                (read::permissions(&data).unwrap_or(0) & 0o777, time)
            };
            let name = path.strip_prefix(root).unwrap();
            let name = name
                .to_str()
                .map_or(name.into(), |name| composed(name).into());
            tree.insert(name, (content, facts.0, facts.1));
        }
    }
    tree
}

fn is_installed(tool: &str) -> bool {
    let found = Command::new(tool).arg("--help").output().is_ok();
    if !found {
        eprintln!("{tool} is not installed, so it is not tested");
    }
    found
}

#[cfg(unix)]
fn is_p7zip() -> bool {
    let output = Command::new("7z").output().unwrap();
    String::from_utf8_lossy(&output.stdout).contains("p7zip")
}

/// Where a program is. Homebrew has its own folders.
#[cfg(unix)]
fn place_of(tool: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let mut found = std::env::split_paths(&path).map(|dir| dir.join(tool));
    found.find(|file| file.is_file())
}

fn run_tool(tool: &str, args: &[&str], dir: &Path) -> bool {
    let output = Command::new(tool)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    if !output.status.success() {
        eprintln!(
            "{tool} {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!("{}", String::from_utf8_lossy(&output.stdout));
    }
    output.status.success()
}

fn secret() -> Option<Secret> {
    Secret::new("pass wörd")
}

#[test]
fn names_stay_inside() {
    let ok = |name: &str, clean: &str| {
        assert_eq!(
            inside(name.as_bytes(), true),
            Some(clean.into()),
            "{name:?}"
        );
    };
    ok("a/b.txt", "a/b.txt");
    ok("./a//b/", "a/b");
    ok("a\\b", "a/b");
    ok("./", "");
    // Windows has no names with a dot at the end.
    ok(
        "a/..b/c..",
        if cfg!(windows) {
            "a/..b/c"
        } else {
            "a/..b/c.."
        },
    );
    for name in [
        "../a",
        "a/../../b",
        "a/..",
        "/etc/passwd",
        "\\\\server\\a",
        "C:\\a",
        "c:/a",
        "..\\a",
        "a\\..\\..\\b",
        "a\0b",
        "..",
    ] {
        assert_eq!(inside(name.as_bytes(), true), None, "{name:?}");
    }
    #[cfg(unix)]
    assert_eq!(inside(b"a\\x2db", false), Some("a\\x2db".into()));
}

#[test]
fn links_stay_inside() {
    let check = |links: &[(&str, &str)]| {
        let target = |path: &Path| {
            let found = links.iter().find(|(name, _)| Path::new(name) == path);
            found.map(|(_, target)| Path::new(*target))
        };
        links
            .iter()
            .map(|(name, _)| link_stays_inside(Path::new(name), target))
            .collect::<Vec<_>>()
    };
    assert_eq!(check(&[("a/b", "../c"), ("d", ".")]), [true, true]);
    assert_eq!(
        check(&[("a", ".."), ("b/c", "../../d"), ("e", "/etc")]),
        [false; 3]
    );
    // Each looks harmless alone.
    assert_eq!(check(&[("s/d", ".."), ("e", "s/d/../x")]), [true, false]);
    assert_eq!(check(&[("a", "b"), ("b", "a")]), [true, true]);
}

#[test]
fn names_are_shown_and_numbered() {
    assert_eq!(shown("a\u{202e}gpj.exe\n"), "a\u{fffd}gpj.exe\u{fffd}");
    assert!(shown(&"x".repeat(5000)).chars().count() < 200);
    assert_eq!(stem("photos.TAR.gz"), "photos");
    assert_eq!(stem("a.b.zip"), "a.b");
    assert_eq!(stem(".zip"), ".zip");
    assert_eq!(numbered("a.tar.gz", 2, false), "a (2).tar.gz");
    assert_eq!(numbered("v1.2", 3, true), "v1.2 (3)");
    assert_eq!(numbered(".profile", 2, false), ".profile (2)");
    assert_eq!(unpacked_name("log.txt.gz"), "log.txt");
    assert_eq!(unpacked_name("odd"), "odd.unpacked");
    assert_eq!(format!("{:?}", secret()), "Some(Secret)");
}

#[test]
fn packs_and_unpacks_everything() {
    for format in NewFormat::ALL {
        for password in [None, secret()] {
            if password.is_some() && !format.can_encrypt() {
                continue;
            }
            let files = Files::new();
            let tree = files.tree();
            let request = Compress {
                password: password.clone(),
                hide_names: true,
                ..files.compress(vec![tree.clone()], format)
            };
            let report = done(&compress(request), Vec::new());
            assert_eq!(report.notes, [""; 0], "{format:?}");
            let name = format!("new{}", format.ending());
            assert_eq!(report.made, [files.path(&name)]);

            let request = Extract {
                password: password.clone(),
                ..files.extract(&name)
            };
            let report = done(&extract(request), Vec::new());
            assert_eq!(report.notes, [""; 0], "{format:?}");
            let made = files.path("out/Fotos ä 日本");
            assert_eq!(report.made, std::slice::from_ref(&made));
            assert!(read_tree(&tree) == read_tree(&made), "{format:?}");
            assert_eq!(files.names("out"), ["Fotos ä 日本"]);

            let looked = summary(&[files.path(&name)], &AtomicBool::new(false));
            let looked = looked.unwrap().unwrap();
            assert_eq!(looked.encrypted, password.is_some(), "{format:?}");
            if !looked.hidden {
                assert!(looked.size > 3_000_000 && looked.files >= 5 && looked.folders == 3);
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn other_programs_read_our_archives() {
    // Tools, arguments before the archive, formats, and whether a password works.
    let password = "-ppass wörd";
    let tools: &[(&str, &[&str], &[&str])] = &[
        // It is careful with links upwards, also in its own archives.
        ("7z", &["x", password, "-y", "-snld"], &["zip", "7z"]),
        ("unzip", &["-q", "-P", "pass wörd"], &["zip"]),
        ("tar", &["-xf"], &["tar.gz", "tar.xz", "tar.zst"]),
        (
            "bsdtar",
            &["-xf"],
            &["zip", "7z", "tar.gz", "tar.xz", "tar.zst"],
        ),
    ];
    for (tool, args, formats) in tools {
        // The old p7zip, still common on a Mac, does not know the switch.
        if !is_installed(tool) || *tool == "7z" && is_p7zip() {
            continue;
        }
        for format in NewFormat::ALL {
            if !formats.contains(&format.name()) {
                continue;
            }
            // Info-ZIP does not know AES.
            let passwords = if *tool == "7z" {
                vec![None, secret()]
            } else {
                vec![None]
            };
            for password in passwords {
                let files = Files::new();
                let tree = files.tree();
                let request = Compress {
                    password: password.clone(),
                    hide_names: true,
                    dictionary: Dictionary::Bits(24),
                    ..files.compress(vec![tree.clone()], format)
                };
                done(&compress(request), Vec::new());
                let archive = files.path(&format!("new{}", format.ending()));
                let mut args = args.to_vec();
                args.push(archive.to_str().unwrap());
                let what = format!("{tool} {format:?} {password:?}");
                assert!(run_tool(tool, &args, &files.path("out")), "{what}");
                let (mut ours, mut theirs) =
                    (read_tree(&tree), read_tree(&files.path("out/Fotos ä 日本")));
                if *tool == "bsdtar" || *tool == "unzip" {
                    // The time of folders changes while they unpack.
                    ours.values_mut()
                        .chain(theirs.values_mut())
                        .for_each(|e| e.2 = 0);
                }
                for (name, facts) in &ours {
                    assert!(theirs.get(name) == Some(facts), "{what}: {name:?}");
                }
                assert_eq!(ours.len(), theirs.len(), "{what}");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn we_read_archives_of_other_programs() {
    let calls: &[(&str, &[&str])] = &[
        ("7z", &["a", "a.zip"]),
        ("7z", &["a", "-snl", "a.7z"]),
        ("7z", &["a", "-snl", "-ppass wörd", "-mhe=on", "hidden.7z"]),
        ("7z", &["a", "-snl", "-ppass wörd", "locked.7z"]),
        // 7-Zip only takes ASCII here.
        ("7z", &["a", "-ppass word", "-mem=AES256", "aes.zip"]),
        ("7z", &["a", "-ppass word", "-mem=ZipCrypto", "old.zip"]),
        ("7z", &["a", "-mm=Deflate64", "d64.zip"]),
        ("7z", &["a", "-m0=PPMd", "ppmd.7z"]),
        ("7z", &["a", "-mm=BZip2", "bz.zip"]),
        ("tar", &["-cf", "a.tar"]),
        ("tar", &["--format=pax", "-czf", "a.tar.gz"]),
        ("tar", &["-cJf", "a.tar.xz"]),
        ("tar", &["--zstd", "-cf", "a.tar.zst"]),
        ("tar", &["-cjf", "a.tar.bz2"]),
        ("bsdtar", &["--format=zip", "-cf", "b.zip"]),
        ("bsdtar", &["--format=7zip", "-cf", "b.7z"]),
        ("bsdtar", &["--format=pax", "-cf", "b.tar"]),
    ];
    for (tool, args) in calls {
        if !is_installed(tool) {
            continue;
        }
        let files = Files::new();
        let tree = files.tree();
        let mut args = args.to_vec();
        let archive = args
            .iter()
            .rfind(|arg| arg.contains('.'))
            .unwrap()
            .to_string();
        args.push("Fotos ä 日本");
        assert!(run_tool(tool, &args, &files.0), "{archive}");
        let job = extract(files.extract(&archive));
        let password = args
            .iter()
            .find_map(|arg| Secret::new(arg.strip_prefix("-p")?));
        let answers = match password {
            Some(password) => {
                let wrong = Secret::new("nope").unwrap();
                vec![Answer::Password(wrong), Answer::Password(password)]
            }
            None => Vec::new(),
        };
        let expected = answers.len();
        let (end, asked) = wait(&job, answers);
        assert!(matches!(end, Event::Done(_)), "{archive}: {end:?}");
        let wrong: Vec<_> = asked
            .iter()
            .map(|q| matches!(q, Question::Password { wrong: true, .. }))
            .collect();
        assert_eq!(wrong, [false, true][..expected], "{archive}");
        let (mut ours, mut theirs) = (read_tree(&tree), read_tree(&files.path("out/Fotos ä 日本")));
        // 7z follows links in zip files without -snl.
        if archive.ends_with(".zip") || archive.starts_with("ppmd") {
            let is_link = |name: &PathBuf| name.to_str().unwrap().contains("link");
            ours.retain(|name, _| !is_link(name));
            theirs.retain(|name, _| !is_link(name));
        }
        for (name, facts) in &ours {
            assert!(theirs.get(name) == Some(facts), "{archive}: {name:?}");
        }
        assert_eq!(ours.len(), theirs.len(), "{archive}");
    }
}

// Attacks

/// A tar file with exactly these names, which the crate would refuse to write.
fn bad_tar(entries: &[(&str, tar::EntryType, &str, u32)]) -> Vec<u8> {
    let mut data = Vec::new();
    for (name, kind, content, mode) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(*kind);
        header.set_mode(*mode);
        let is_file = *kind == tar::EntryType::Regular;
        let size = if is_file { content.len() } else { 0 };
        header.set_size(size as u64);
        header.set_mtime(1);
        let bytes = header.as_mut_bytes();
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        if !is_file {
            bytes[157..157 + content.len()].copy_from_slice(content.as_bytes());
        }
        header.set_cksum();
        data.extend_from_slice(header.as_bytes());
        if is_file {
            data.extend_from_slice(content.as_bytes());
            data.resize(data.len().next_multiple_of(512), 0);
        }
    }
    data.resize(data.len() + 1024, 0);
    data
}

#[cfg(unix)]
#[test]
fn attacks_with_tar_stay_inside() {
    use std::os::unix::fs::PermissionsExt;
    use tar::EntryType as T;

    let files = Files::new();
    let absolute = files.path("absolute.txt");
    let outside = files.0.to_str().unwrap().to_string();
    let data = bad_tar(&[
        ("../up.txt", T::Regular, "bad", 0o644),
        ("a/../../up.txt", T::Regular, "bad", 0o644),
        (absolute.to_str().unwrap(), T::Regular, "bad", 0o644),
        // A link out, and files written through it.
        ("out link", T::Symlink, &outside, 0o777),
        ("out link/through.txt", T::Regular, "bad", 0o644),
        ("up link", T::Symlink, "..", 0o777),
        ("up link/through.txt", T::Regular, "bad", 0o644),
        // Links that only lead out together.
        ("s/d", T::Symlink, "..", 0o777),
        ("chain", T::Symlink, "s/d/../../x", 0o777),
        ("passwd", T::Link, "/etc/passwd", 0o644),
        ("up", T::Link, "../up.txt", 0o644),
        ("later", T::Link, "not there", 0o644),
        ("device", T::Char, "", 0o666),
        ("pipe", T::Fifo, "", 0o666),
        ("root", T::Regular, "good", 0o6777),
        ("same", T::Link, "root", 0o644),
        ("good link", T::Symlink, "root", 0o777),
        // A link in the place of a file, and a folder in the place of a link.
        ("root/below", T::Regular, "bad", 0o644),
        ("good", T::Symlink, "root", 0o777),
        ("good/file", T::Regular, "fine", 0o644),
    ]);
    fs::write(files.path("bad.tar"), data).unwrap();
    let report = done(&extract(files.extract("bad.tar")), Vec::new());

    assert_eq!(files.names(""), ["bad.tar", "out"]);
    let made = files.names("out");
    assert_eq!(
        made,
        [
            "good",
            "good link",
            "out link",
            "root",
            "s",
            "same",
            "up link"
        ]
    );
    // The names of the bad links became plain folders.
    for name in ["out link", "up link", "good"] {
        assert!(
            fs::symlink_metadata(files.path("out").join(name))
                .unwrap()
                .is_dir()
        );
    }
    let mode = |name: &str| {
        fs::metadata(files.path("out").join(name))
            .unwrap()
            .permissions()
    };
    assert_eq!(mode("root").mode() & 0o7000, 0, "no setuid");
    assert_eq!(fs::read(files.path("out/same")).unwrap(), b"good");
    let notes = report.notes.join("\n");
    for text in [
        "../up.txt, a/../../up.txt",
        "it would be saved outside",
        "passwd, up,",
        "device, pipe",
        "later: left out, the file it belongs to",
        "root/below",
    ] {
        assert!(notes.contains(text), "{text} is not in\n{notes}");
    }
}

fn write_zip(path: &Path, entries: &[(&str, &str, u32)]) {
    let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
    for (name, content, mode) in entries {
        let options = zip::write::SimpleFileOptions::default();
        if mode & 0o170_000 == 0o120_000 {
            archive.add_symlink(*name, *content, options).unwrap();
        } else {
            let options = options.unix_permissions(*mode);
            archive.start_file(*name, options).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
    }
    archive.finish().unwrap();
}

#[cfg(unix)]
#[test]
fn attacks_with_zip_stay_inside() {
    let files = Files::new();
    write_zip(
        &files.path("bad.zip"),
        &[
            ("../up.txt", "bad", 0o644),
            ("..\\up2.txt", "bad", 0o644),
            ("C:\\up3.txt", "bad", 0o644),
            ("/up4.txt", "bad", 0o644),
            ("folder\\file.txt", "good", 0o644),
            ("link", "/etc", 0o120_777),
            ("link2", "..", 0o120_777),
        ],
    );
    let report = done(&extract(files.extract("bad.zip")), Vec::new());
    assert_eq!(files.names(""), ["bad.zip", "out"]);
    assert_eq!(files.names("out"), ["folder"]);
    assert_eq!(
        fs::read(files.path("out/folder/file.txt")).unwrap(),
        b"good"
    );
    let notes = report.notes.join("\n");
    assert!(notes.contains("and 1 more: left out, it would"), "{notes}");
    assert!(notes.contains("link, link2: left out, the link"), "{notes}");
}

#[cfg(unix)]
#[test]
fn links_of_the_target_are_not_followed() {
    let files = Files::new();
    fs::create_dir(files.path("private")).unwrap();
    std::os::unix::fs::symlink(files.path("private"), files.path("out/a")).unwrap();
    write_zip(&files.path("x.zip"), &[("a/b.txt", "new", 0o644)]);
    let keep = Answer::Conflict {
        choice: Choice::KeepBoth,
        all: false,
    };
    done(&extract(files.extract("x.zip")), vec![keep]);
    assert_eq!(files.names("private"), [""; 0]);
    assert_eq!(files.names("out"), ["a", "a (2)"]);
}

#[test]
fn bombs_are_asked_about_first() {
    let files = Files::new();
    let mut archive = zip::ZipWriter::new(File::create(files.path("bomb.zip")).unwrap());
    let zeros = vec![0; 1024 * 1024];
    archive
        .start_file("zeros", zip::write::SimpleFileOptions::default())
        .unwrap();
    for _ in 0..1100 {
        archive.write_all(&zeros).unwrap();
    }
    archive.finish().unwrap();
    let (end, asked) = wait(&extract(files.extract("bomb.zip")), Vec::new());
    assert_eq!(end, Event::Cancelled);
    assert!(matches!(
        &asked[..],
        [Question::Huge { is_total: true, .. }]
    ));
    assert_eq!(files.names("out"), [""; 0]);
}

// Never overwriting, never leaving a mess

#[test]
fn asks_about_conflicts_and_merges_folders() {
    let answer = |choice, all| Answer::Conflict { choice, all };
    let start = || {
        let files = Files::new();
        write_zip(
            &files.path("x.zip"),
            &[
                ("a.txt", "new", 0o644),
                ("b.txt", "new", 0o644),
                ("dir/c.txt", "new", 0o644),
                ("dir/d.txt", "new", 0o644),
            ],
        );
        fs::create_dir(files.path("out/dir")).unwrap();
        for name in ["a.txt", "b.txt", "dir/c.txt", "dir/own.txt"] {
            fs::write(files.path("out").join(name), "old").unwrap();
        }
        files
    };
    let read = |files: &Files, name: &str| fs::read_to_string(files.path("out").join(name));

    let files = start();
    let answers = vec![
        answer(Choice::Replace, false),
        answer(Choice::KeepBoth, true),
    ];
    let report = done(&extract(files.extract("x.zip")), answers);
    assert_eq!(read(&files, "a.txt").unwrap(), "new");
    assert_eq!(read(&files, "b.txt").unwrap(), "old");
    assert_eq!(read(&files, "b (2).txt").unwrap(), "new");
    assert_eq!(
        files.names("out/dir"),
        ["c (2).txt", "c.txt", "d.txt", "own.txt"]
    );
    assert_eq!(report.made.len(), 3);
    assert_eq!(files.names("out"), ["a.txt", "b (2).txt", "b.txt", "dir"]);

    let files = start();
    let report = done(
        &extract(files.extract("x.zip")),
        vec![answer(Choice::Skip, true)],
    );
    assert_eq!(files.names("out/dir"), ["c.txt", "d.txt", "own.txt"]);
    assert_eq!(read(&files, "a.txt").unwrap(), "old");
    assert_eq!(report.notes, ["a.txt, b.txt, c.txt: kept the existing one"]);

    // Cancelled at the second question: the first answer did nothing either.
    let files = start();
    let before = read_tree(&files.path("out"));
    let (end, asked) = wait(
        &extract(files.extract("x.zip")),
        vec![answer(Choice::Replace, false)],
    );
    assert_eq!((end, asked.len()), (Event::Cancelled, 2));
    assert!(before == read_tree(&files.path("out")));

    // An own folder never touches the one that is there.
    let files = start();
    fs::create_dir(files.path("out/x")).unwrap();
    let request = Extract {
        own_folder: true,
        ..files.extract("x.zip")
    };
    let report = done(&extract(request), Vec::new());
    assert_eq!(report.made, [files.path("out/x (2)")]);
}

#[test]
fn damaged_archives_leave_nothing_behind() {
    for format in NewFormat::ALL {
        let files = Files::new();
        let tree = files.tree();
        done(&compress(files.compress(vec![tree], format)), Vec::new());
        let name = format!("new{}", format.ending());
        let data = fs::read(files.path(&name)).unwrap();

        fs::write(files.path(&name), &data[..data.len() / 2]).unwrap();
        let mut request = files.extract(&name);
        request.target = Some(files.path("out/not/there yet"));
        let (end, _) = wait(&extract(request), Vec::new());
        assert!(matches!(end, Event::Failed(_)), "{format:?}: {end:?}");
        assert_eq!(files.names("out"), [""; 0], "{format:?}");

        let mut data = data;
        let middle = data.len() / 2;
        data[middle..middle + 64]
            .iter_mut()
            .for_each(|byte| *byte ^= 0x55);
        fs::write(files.path(&name), &data).unwrap();
        let (end, _) = wait(&extract(files.extract(&name)), Vec::new());
        assert!(matches!(end, Event::Failed(_)), "{format:?}: {end:?}");
        assert_eq!(files.names("out"), [""; 0], "{format:?}");
    }
    let files = Files::new();
    fs::write(files.path("text.zip"), "not a zip file").unwrap();
    fs::write(files.path("text.txt"), "text").unwrap();
    for name in ["text.zip", "text.txt", "missing.zip"] {
        let (end, _) = wait(&extract(files.extract(name)), Vec::new());
        assert!(matches!(end, Event::Failed(_)), "{name}");
    }
}

#[test]
fn cancelled_jobs_leave_nothing_behind() {
    for format in NewFormat::ALL {
        let files = Files::new();
        let tree = files.tree();
        let job = compress(files.compress(vec![tree.clone()], format));
        job.cancel();
        assert_eq!(wait(&job, Vec::new()).0, Event::Cancelled);
        assert_eq!(files.names(""), ["Fotos ä 日本", "out"], "{format:?}");

        done(&compress(files.compress(vec![tree], format)), Vec::new());
        let job = extract(files.extract(&format!("new{}", format.ending())));
        job.cancel();
        assert_eq!(wait(&job, Vec::new()).0, Event::Cancelled);
        assert_eq!(files.names("out"), [""; 0], "{format:?}");
    }
}

#[test]
fn single_files_and_several_archives() {
    let files = Files::new();
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(b"one\n").unwrap();
    // Two parts after each other are one file.
    let mut data = packed.finish().unwrap();
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(b"two\n").unwrap();
    data.extend(packed.finish().unwrap());
    fs::write(files.path("log.txt.gz"), data).unwrap();
    // Zeros are no empty tar file.
    let zeros = zstd::encode_all(&[0; 4096][..], 1).unwrap();
    fs::write(files.path("zeros.zst"), &zeros).unwrap();
    assert_eq!(
        detect(&files.path("zeros.zst")).unwrap(),
        Format::Single(Packing::Zstd)
    );
    fs::write(files.path("empty.tar.zst"), &zeros).unwrap();
    assert_eq!(
        detect(&files.path("empty.tar.zst")).unwrap(),
        Format::Tar(Packing::Zstd)
    );
    write_zip(&files.path("a.zip"), &[("x", "1", 0o644)]);
    fs::write(files.path("broken.7z"), "7z").unwrap();
    let request = Extract {
        archives: ["log.txt.gz", "broken.7z", "a.zip"]
            .iter()
            .map(|name| files.path(name))
            .collect(),
        target: None,
        own_folder: true,
        password: None,
    };
    let report = done(&extract(request), Vec::new());
    assert_eq!(
        fs::read(files.path("log.txt/log.txt")).unwrap(),
        b"one\ntwo\n"
    );
    assert_eq!(fs::read(files.path("a/x")).unwrap(), b"1");
    assert_eq!(report.made.len(), 2);
    assert!(report.notes[0].contains("broken.7z"));
}

#[cfg(unix)]
#[test]
fn compressing_leaves_out_what_is_no_file() {
    let files = Files::new();
    fs::create_dir(files.path("in")).unwrap();
    fs::write(files.path("in/a"), "a").unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(files.path("in/socket")).unwrap();
    // The names of an existing archive and of two equal files.
    fs::create_dir(files.path("other")).unwrap();
    fs::write(files.path("other/a"), "b").unwrap();
    let paths = vec![files.path("in"), files.path("in/a"), files.path("other/a")];
    let report = done(&compress(files.compress(paths, NewFormat::Zip)), Vec::new());
    assert!(report.notes[0].starts_with("in/socket: left out"));
    done(&extract(files.extract("new.zip")), Vec::new());
    assert_eq!(files.names("out"), ["a", "a (2)", "in"]);

    let again = files.compress(vec![files.path("in")], NewFormat::Zip);
    let (end, _) = wait(&compress(again), Vec::new());
    assert!(matches!(end, Event::Failed(text) if text.contains("exists already")));
}

// RAR

/// The smallest possible RAR 4 archive with one file that is not packed.
fn rar(name: &str, content: &[u8]) -> Vec<u8> {
    let crc = |data: &[u8]| {
        let mut crc = !0u32;
        for byte in data {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
            }
        }
        !crc
    };
    let block = |body: &[u8]| {
        let mut block = (crc(body) as u16).to_le_bytes().to_vec();
        block.extend_from_slice(body);
        block
    };
    let mut data = b"Rar!\x1a\x07\x00".to_vec();
    data.extend(block(&[0x73, 0, 0, 13, 0, 0, 0, 0, 0, 0, 0]));
    let size = (content.len() as u32).to_le_bytes();
    let mut head = vec![0x74, 0, 0x80];
    head.extend((32 + name.len() as u16).to_le_bytes());
    head.extend(size);
    head.extend(size);
    head.push(3);
    head.extend(crc(content).to_le_bytes());
    head.extend(0x5000_0000u32.to_le_bytes());
    head.extend([20, 0x30]);
    head.extend((name.len() as u16).to_le_bytes());
    head.extend(0o100_644u32.to_le_bytes());
    head.extend(name.as_bytes());
    data.extend(block(&head));
    data.extend(content);
    data.extend(block(&[0x7b, 0, 0x40, 7, 0]));
    data
}

#[test]
fn reads_rar_with_an_installed_program() {
    if !is_installed("7z") && !is_installed("unrar") {
        return;
    }
    let files = Files::new();
    fs::write(files.path("a b.rar"), rar("in rar.txt", b"content")).unwrap();
    let looked = summary(&[files.path("a b.rar")], &AtomicBool::new(false));
    assert_eq!(looked.unwrap().unwrap().files, 1);
    let report = done(&extract(files.extract("a b.rar")), Vec::new());
    assert_eq!(report.notes, [""; 0]);
    assert_eq!(fs::read(files.path("out/in rar.txt")).unwrap(), b"content");

    fs::write(files.path("bad.rar"), rar("../up.txt", b"bad")).unwrap();
    wait(&extract(files.extract("bad.rar")), Vec::new());
    assert!(!files.path("up.txt").exists());
}

#[cfg(unix)]
#[test]
fn both_programs_work_and_get_passwords_in_a_pipe() {
    let files = Files::new();
    fs::write(files.path("a.rar"), rar("in rar.txt", b"content")).unwrap();
    let (_job, mut link) = channels();
    for (is_7z, tool) in [(true, "7z"), (false, "unrar")] {
        let Some(place) = place_of(tool) else {
            continue;
        };
        let program = program::test_program(is_7z, place.as_os_str(), &files.path("a.rar"));
        let out = files.path(if is_7z { "one" } else { "two" });
        fs::create_dir(&out).unwrap();
        program
            .extract(&out, secret().as_ref(), &mut link, |_, _, _| {})
            .unwrap();
        assert_eq!(
            fs::read(out.join("in rar.txt")).unwrap(),
            b"content",
            "{tool}"
        );
    }
    if let Some(place) = place_of("7z") {
        // The same way with an encrypted file, since nothing free writes encrypted RAR files.
        let tree = files.tree();
        let request = Compress {
            password: secret(),
            ..files.compress(vec![tree], NewFormat::SevenZip)
        };
        done(&compress(request), Vec::new());
        let program = program::test_program(true, place.as_os_str(), &files.path("new.7z"));
        let mut extract = |password: Option<Secret>| {
            program.extract(
                &files.path("out"),
                password.as_ref(),
                &mut link,
                |_, _, _| {},
            )
        };
        assert!(matches!(extract(None), Err(Stop::Password(false))));
        assert!(matches!(
            extract(Secret::new("no")),
            Err(Stop::Password(true))
        ));
        extract(secret()).unwrap();
        assert_eq!(files.names("out"), ["Fotos ä 日本"]);
    }
}

/// Slow, so run it by hand: 200 MB in every format, and a stream that never seems to end.
#[test]
#[ignore = "slow"]
fn big_files() {
    let files = Files::new();
    let mut state = 1u64;
    let mut data = Vec::with_capacity(200_000_000);
    while data.len() < 200_000_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let word = (state >> 40) as u32;
        // Half noise, half text.
        data.extend(word.to_le_bytes());
        data.extend(b"text");
    }
    fs::write(files.path("big.bin"), &data).unwrap();
    for format in NewFormat::ALL {
        let start = Instant::now();
        let request = Compress {
            level: Level::Normal,
            ..files.compress(vec![files.path("big.bin")], format)
        };
        let packed = done(&compress(request), Vec::new()).bytes;
        let middle = Instant::now();
        let request = Extract {
            own_folder: true,
            ..files.extract(&format!("new{}", format.ending()))
        };
        let made = done(&extract(request), Vec::new()).made;
        eprintln!(
            "{format:?}: {packed} bytes, packed in {:?}, unpacked in {:?}",
            middle - start,
            middle.elapsed()
        );
        assert!(fs::read(made[0].join("big.bin")).unwrap() == data);
        fs::remove_dir_all(&made[0]).unwrap();
    }
    let mut packer = zstd::Encoder::new(File::create(files.path("b.zst")).unwrap(), 3).unwrap();
    let zeros = vec![0; 1024 * 1024];
    for _ in 0..1200 {
        packer.write_all(&zeros).unwrap();
    }
    packer.finish().unwrap();
    let (end, asked) = wait(&extract(files.extract("b.zst")), Vec::new());
    assert_eq!(end, Event::Cancelled);
    assert!(matches!(
        &asked[..],
        [Question::Huge {
            is_total: false,
            ..
        }]
    ));
    assert_eq!(files.names("out"), [""; 0]);
}

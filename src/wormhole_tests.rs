// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Names, files and archives, without a network.

use std::sync::atomic::{AtomicUsize, Ordering};

use smol::io::AsyncWriteExt;

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("usrfm-wormhole-{}-{count}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn package(paths: &[PathBuf]) -> Package {
    match Package::new(paths, &|| false) {
        Ok(package) => package,
        Err(Stop::Failed(text)) => panic!("{text}"),
        Err(Stop::Cancelled) => panic!("cancelled"),
    }
}

#[test]
fn cleans_names_from_the_other_side() {
    for (name, clean) in [
        ("photo.jpg", "photo.jpg"),
        ("../../.ssh/authorized_keys", "authorized_keys"),
        ("/etc/passwd", "passwd"),
        ("C:\\Windows\\system32\\evil.dll", "evil.dll"),
        ("..", "Received file"),
        ("", "Received file"),
        ("folder/", "Received file"),
        (" a . ", "a"),
        ("a\0b\nc.txt", "abc.txt"),
        ("file:stream?.txt", "file_stream_.txt"),
        // Would be shown as "photoexe.jpg".
        ("photo\u{202e}gpj.exe", "photogpj.exe"),
        ("NUL", "_NUL"),
        ("com1.txt", "_com1.txt"),
        ("con .log", "_con .log"),
        ("com10.txt", "com10.txt"),
        ("🙈.tar.gz", "🙈.tar.gz"),
    ] {
        assert_eq!(clean_name(name), clean, "{name:?}");
    }
    let long = clean_name(&format!("{}.jpeg", "ä".repeat(300)));
    assert!(long.len() <= MAX_NAME && long.ends_with("ä.jpeg"), "{long}");
    assert!(clean_name(&format!("a.{}", "b".repeat(400))).len() <= MAX_NAME);
}

#[test]
fn numbers_come_before_the_extension() {
    assert_eq!(numbered("a.txt", 1), "a.txt");
    assert_eq!(numbered("a.txt", 2), "a (2).txt");
    assert_eq!(numbered("a.tar.gz", 3), "a (3).tar.gz");
    assert_eq!(numbered(".bashrc", 2), ".bashrc (2)");
    assert_eq!(numbered("README", 2), "README (2)");
}

#[test]
fn never_overwrites_and_removes_unfinished_files() {
    let dir = Folder::new();
    fs::write(dir.0.join("a.txt"), "mine").unwrap();
    fs::write(dir.0.join("a.txt.part"), "also mine").unwrap();
    let (part, file) = Part::new(&dir.0, "a.txt").unwrap();
    drop(file);
    fs::write(&part.0, "new").unwrap();
    let path = part.finish(&dir.0, "a.txt").unwrap();
    assert_eq!(path, dir.0.join("a (2).txt"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    assert_eq!(fs::read_to_string(dir.0.join("a.txt")).unwrap(), "mine");
    assert_eq!(dir.names(), ["a (2).txt", "a.txt", "a.txt.part"]);

    drop(Part::new(&dir.0, "b.txt").unwrap());
    assert_eq!(dir.names().len(), 3);
}

#[cfg(unix)]
#[test]
fn does_not_write_through_a_link() {
    let (dir, other) = (Folder::new(), Folder::new());
    let target = other.0.join("target");
    std::os::unix::fs::symlink(&target, dir.0.join("a.txt")).unwrap();
    std::os::unix::fs::symlink(&target, dir.0.join("a.txt.part")).unwrap();
    let (part, _) = Part::new(&dir.0, "a.txt").unwrap();
    let path = part.finish(&dir.0, "a.txt").unwrap();
    assert_eq!(path, dir.0.join("a (2).txt"));
    assert!(!target.exists());
}

#[test]
fn stops_when_more_arrives_than_announced() {
    smol::block_on(async {
        let mut writer = Limited {
            file: Vec::new(),
            left: 5,
        };
        writer.write_all(b"1234").await.unwrap();
        assert!(writer.write_all(b"56").await.is_err());
        assert_eq!(writer.file, b"1234");
    });
}

#[test]
fn a_single_file_is_sent_as_it_is() {
    let dir = Folder::new();
    let path = dir.0.join("a.txt");
    fs::write(&path, "hello").unwrap();
    let package = package(std::slice::from_ref(&path));
    assert_eq!(
        package.offer,
        Offer {
            name: "a.txt".into(),
            size: 5,
            is_archive: false
        }
    );
    let mut sent = Vec::new();
    package.into_reader().read_to_end(&mut sent).unwrap();
    assert_eq!(sent, b"hello");
}

#[test]
fn a_file_that_shrinks_is_an_error() {
    let dir = Folder::new();
    let path = dir.0.join("a.txt");
    fs::write(&path, "hello").unwrap();
    let package = package(std::slice::from_ref(&path));
    fs::write(&path, "h").unwrap();
    let error = package.into_reader().read_to_end(&mut Vec::new());
    assert!(error.unwrap_err().to_string().contains("changed"));
}

#[test]
fn folders_become_an_archive_of_the_announced_size() {
    let dir = Folder::new();
    let root = dir.0.join("docs");
    let long = "long name ".repeat(15).trim_end().to_string();
    fs::create_dir_all(root.join("sub/empty")).unwrap();
    fs::write(root.join("a.txt"), "x".repeat(513)).unwrap();
    fs::write(root.join("sub").join(&long), "deep").unwrap();
    fs::write(root.join("sub/none"), "").unwrap();
    // A link to a parent must not be walked, or this never ends.
    #[cfg(unix)]
    std::os::unix::fs::symlink("..", root.join("sub/up")).unwrap();

    let package = package(&[root]);
    assert_eq!(package.offer.name, "docs.tar");
    let size = package.offer.size;
    let mut sent = Vec::new();
    package.into_reader().read_to_end(&mut sent).unwrap();
    assert_eq!(sent.len() as u64, size);

    let mut found = Vec::new();
    for entry in tar::Archive::new(&sent[..]).entries().unwrap() {
        let mut entry = entry.unwrap();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        let path = entry.path().unwrap().to_string_lossy().replace('\\', "/");
        assert!(path.starts_with("docs"), "{path}");
        found.push((path.trim_end_matches('/').to_string(), text.len()));
    }
    let mut expected = vec![
        ("docs".to_string(), 0),
        ("docs/a.txt".into(), 513),
        ("docs/sub".into(), 0),
        ("docs/sub/empty".into(), 0),
        (format!("docs/sub/{long}"), 4),
        ("docs/sub/none".into(), 0),
    ];
    if cfg!(unix) {
        expected.push(("docs/sub/up".into(), 0));
    }
    assert_eq!(found, expected);
}

#[test]
fn several_files_with_the_same_name_all_arrive() {
    let dir = Folder::new();
    for sub in ["one", "two"] {
        fs::create_dir_all(dir.0.join(sub)).unwrap();
        fs::write(dir.0.join(sub).join("a.txt"), sub).unwrap();
    }
    let package = package(&[dir.0.join("one/a.txt"), dir.0.join("two/a.txt")]);
    assert_eq!(package.offer.name, "one.tar");
    let names: Vec<_> = package.items.iter().map(|item| item.name.clone()).collect();
    assert_eq!(names, [Some("a.txt".into()), Some("a (2).txt".into())]);
}

#[test]
fn reads_codes_and_links() {
    let public = settings::Wormhole::default();
    let own = settings::Wormhole {
        mailbox: Some("example.org:4000".into()),
        ..Default::default()
    };
    let code = |text: &str| parse_code(text, &public).map(|code| code.to_string());
    let expected = Ok("7-crossover-clockwork".to_string());
    assert_eq!(code(" 7-crossover-clockwork\n"), expected);
    assert_eq!(code("7 crossover clockwork"), expected);
    assert_eq!(code("wormhole receive 7-crossover-clockwork"), expected);
    assert_eq!(code("wormhole-transfer:7-crossover-clockwork"), expected);
    assert!(code("").is_err() && code("hello").is_err());

    // The link we make is the link we read.
    let ours = Servers::new(&own).unwrap();
    let uri = ours.uri(expected.clone().unwrap().parse().unwrap());
    assert_eq!(
        parse_code(&uri, &own).map(|code| code.to_string()),
        expected
    );
    let error = parse_code(&uri, &public).unwrap_err();
    assert!(error.contains("example.org"), "{error}");
    let plain = Servers::new(&public).unwrap();
    assert_eq!(
        plain.uri("7-crossover-clockwork".parse().unwrap()),
        "wormhole-transfer:7-crossover-clockwork"
    );
}

#[test]
fn checks_server_addresses() {
    for text in [
        "example.org:4000",
        "ws://example.org:4000",
        "ws://example.org:4000/",
        "ws://example.org:4000/v1",
    ] {
        assert_eq!(mailbox_url(text).unwrap(), "ws://example.org:4000/v1");
    }
    for text in ["", "wss://example.org/v1", "http://example.org", "a b"] {
        assert!(mailbox_url(text).is_err(), "{text}");
    }
    let relay = relay_url("tcp:example.org:4001");
    assert!(relay.is_ok() && relay == relay_url("tcp://example.org:4001"));
    assert!(relay_url("example.org").is_err() && relay_url("").is_err());
}

#[test]
fn a_folder_that_does_not_exist_is_refused() {
    let dir = Folder::new();
    let missing = dir.0.join("missing");
    assert!(Part::new(&missing, "a").is_err());
    assert!(check_space(&dir.0, 1).is_ok());
    if free_space(&dir.0).is_some() {
        assert!(check_space(&dir.0, u64::MAX).is_err());
    }
}

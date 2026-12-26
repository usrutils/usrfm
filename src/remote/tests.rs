// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::secrets::Secret;
use super::test_servers::*;
use super::*;

fn right() -> Secret {
    Secret::new(PASSWORD)
}

fn sftp_at(port: u16) -> Server {
    Server {
        kind: Kind::Sftp,
        host: "127.0.0.1".into(),
        port: Some(port),
        user: USER.into(),
        sign_in: SignIn::Password,
        ..Server::default()
    }
}

fn ftp_at(port: u16) -> Server {
    Server {
        kind: Kind::Ftp,
        ..sftp_at(port)
    }
}

fn s3_at(port: u16) -> Server {
    Server {
        kind: Kind::S3,
        host: "127.0.0.1".into(),
        port: Some(port),
        user: BUCKET.into(),
        endpoint: format!("http://127.0.0.1:{port}"),
        region: "eu-test-1".into(),
        access_key: ACCESS_KEY.into(),
        path_style: true,
        ..Server::default()
    }
}

/// Trusts the key of a test server like a user who has said yes.
fn trust(server: &Server) {
    match pool::connect(server, Some(&right())) {
        Err(Error::UnknownKey(key)) => host_keys::accept(&key).unwrap(),
        other => panic!("{:?}", other.err()),
    }
}

fn fail(result: Result<std::sync::Arc<dyn Source>>) -> Error {
    result.err().expect("this should fail")
}

fn names(listing: &Listing) -> Vec<&str> {
    let mut names: Vec<_> = listing
        .items
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    names.sort_unstable();
    names
}

fn go_on(_: u64) -> bool {
    true
}

/// Everything a source has to do, the same for all kinds.
fn check_source(source: &dyn Source, dir: &str) {
    let path = |name: &str| format!("{}/{name}", dir.trim_end_matches('/'));
    assert_eq!(source.look(&path("new.txt")), Ok(None));
    let content = "Grüße 🌍\r\nline\n".repeat(100_000);
    let size = content.len() as u64;
    let mut seen = 0;
    let mut step = |bytes| {
        seen += bytes;
        true
    };
    source
        .write(&path("new.txt"), &mut content.as_bytes(), size, &mut step)
        .unwrap();
    assert_eq!(seen, size);
    let item = source.look(&path("new.txt")).unwrap().unwrap();
    assert_eq!((item.name.as_str(), item.size), ("new.txt", size));
    assert!(!item.is_dir && item.modified.is_some());

    let mut read = Vec::new();
    source
        .read(&path("new.txt"), &mut read, &mut go_on)
        .unwrap();
    assert!(read == content.as_bytes());

    // Stopped after the first part.
    let mut part = Vec::new();
    let stopped = source.read(&path("new.txt"), &mut part, &mut |bytes| bytes == 0);
    assert_eq!(stopped, Err(Error::Stopped));
    let nothing = source.read(&path("nothing"), &mut part, &mut go_on);
    assert_eq!(nothing, Err(Error::NotFound));

    let strange = "ä b's \"q\" & #1 %20 日本 +;=.txt";
    source
        .rename(&path("new.txt"), &path(strange), &mut go_on)
        .unwrap();
    assert_eq!(source.look(&path("new.txt")), Ok(None));
    let listing = source.list(dir).unwrap();
    assert!(names(&listing).contains(&strange), "{:?}", names(&listing));
    let mut read = Vec::new();
    source.read(&path(strange), &mut read, &mut go_on).unwrap();
    assert_eq!(read.len() as u64, size);

    source
        .write(&path("other"), &mut &b"new"[..], 3, &mut go_on)
        .unwrap();
    source.replace(&path("other"), &path(strange)).unwrap();
    assert_eq!(source.look(&path(strange)).unwrap().unwrap().size, 3);
    assert_eq!(source.look(&path("other")), Ok(None));

    source.make_folder(&path("my folder")).unwrap();
    let folder = source.look(&path("my folder")).unwrap().unwrap();
    assert!(folder.is_dir);
    assert_eq!(source.list(&path("my folder")).unwrap().items, []);
    source
        .write(&path("my folder/in"), &mut &b""[..], 0, &mut go_on)
        .unwrap();
    source
        .rename(&path("my folder"), &path("moved"), &mut go_on)
        .unwrap();
    assert_eq!(names(&source.list(&path("moved")).unwrap()), ["in"]);
    source.remove(&path("moved/in"), false).unwrap();
    source.remove(&path("moved"), true).unwrap();
    assert_eq!(source.look(&path("moved")), Ok(None));
    source.remove(&path(strange), false).unwrap();
    assert_eq!(source.look(&path(strange)), Ok(None));
    assert_eq!(source.list(&path("nowhere")).err(), Some(Error::NotFound));
}

#[test]
fn sftp_does_everything() {
    for knows_posix_rename in [true, false] {
        let folder = Folder::new();
        folder.write("home/a.txt", "a");
        let mut server = SshServer::new(&folder.0);
        server.knows_posix_rename = knows_posix_rename;
        let server = sftp_at(server.start());
        trust(&server);
        let source = pool::connect(&server, Some(&right())).unwrap();
        assert_eq!(source.home().as_deref(), Ok("/home"));
        check_source(source.as_ref(), "/home");
        check_source(source.as_ref(), "/");
        assert_eq!(folder.names("home"), ["a.txt"]);
    }
}

#[test]
fn ftp_does_everything() {
    for has_facts in [true, false] {
        let folder = Folder::new();
        folder.write("home/a.txt", "a");
        let mut server = FtpServer::new(&folder.0);
        server.has_facts = has_facts;
        let source = pool::connect(&ftp_at(server.start()), Some(&right())).unwrap();
        assert_eq!(source.home().as_deref(), Ok("/home"));
        check_source(source.as_ref(), "/home");
        check_source(source.as_ref(), "/");
        assert_eq!(folder.names("home"), ["a.txt"]);
    }
}

#[test]
fn ftp_with_tls_checks_the_certificate() {
    let folder = Folder::new();
    folder.write("home/a.txt", "a");
    let mut server = FtpServer::new(&folder.0);
    server.has_tls = true;
    let commands = server.commands.clone();
    let port = server.start();
    let mut server = Server {
        kind: Kind::Ftps,
        host: "localhost".into(),
        ..sftp_at(port)
    };
    let source = pool::connect(&server, Some(&right())).unwrap();
    check_source(source.as_ref(), "/home");
    let sent = commands.lock().unwrap().clone();
    // The password is only sent when everything is encrypted.
    let at = |name: &str| sent.iter().position(|command| command == name);
    assert!(at("AUTH") < at("USER"));

    // The certificate is for `localhost` only.
    commands.lock().unwrap().clear();
    server.host = "127.0.0.1".into();
    let error = fail(pool::connect(&server, Some(&right()))).to_string();
    assert_eq!(
        error,
        "the certificate of the server is not valid: it belongs to another name"
    );
    assert!(!commands.lock().unwrap().contains(&"PASS".into()));

    // Without encryption on the server nothing is sent at all.
    let plain = FtpServer::new(&folder.0);
    let commands = plain.commands.clone();
    server.port = Some(plain.start());
    let error = fail(pool::connect(&server, Some(&right()))).to_string();
    assert_eq!(error, "this server offers no encryption (TLS)");
    assert!(!commands.lock().unwrap().contains(&"USER".into()));
}

#[test]
fn s3_does_everything() {
    let storage = S3Server::default();
    storage.put("a.txt", "a");
    storage.put("dir/b.txt", "b");
    storage.put("dir/deep/c.txt", "c");
    let port = storage.start();
    let source = pool::connect(&s3_at(port), Some(&right())).unwrap();
    assert_eq!(names(&source.list("/").unwrap()), ["a.txt", "dir"]);
    assert_eq!(names(&source.list("/dir").unwrap()), ["b.txt", "deep"]);
    assert!(source.look("/dir/deep").unwrap().unwrap().is_dir);
    assert_eq!(source.look("/di"), Ok(None));
    check_source(source.as_ref(), "/");
    check_source(source.as_ref(), "/dir");
    // More than one page.
    storage.page.store(3, Ordering::Relaxed);
    for number in 0..20 {
        storage.put(&format!("many/{number:02}"), "x");
    }
    assert_eq!(source.list("/many").unwrap().items.len(), 20);
    source.rename("/many", "/more", &mut go_on).unwrap();
    assert_eq!(source.list("/more").unwrap().items.len(), 20);
    assert_eq!(source.list("/many").err(), Some(Error::NotFound));

    let mut wrong = s3_at(port);
    wrong.access_key = "other".into();
    let secret = Wanted {
        what: SecretKind::SecretKey,
        was_wrong: true,
    };
    let error = fail(pool::connect(&wrong, Some(&right())));
    assert_eq!(error, Error::Secret(secret));
    wrong = s3_at(port);
    wrong.user = "nobody".into();
    let error = fail(pool::connect(&wrong, Some(&right())));
    assert_eq!(error.to_string(), "there is no bucket with this name");
}

#[test]
fn large_files_go_to_s3_in_parts() {
    let storage = S3Server::default();
    let source = pool::connect(&s3_at(storage.start()), Some(&right())).unwrap();
    let content: Vec<u8> = (0..20_000_000_u32)
        .map(|n| n.to_le_bytes()[0] ^ 7)
        .collect();
    let size = content.len() as u64;
    let mut seen = 0;
    let mut step = |bytes| {
        seen += bytes;
        true
    };
    source
        .write("/big", &mut content.as_slice(), size, &mut step)
        .unwrap();
    assert_eq!(seen, size);
    assert!(storage.files.lock().unwrap()["big"] == content);
    let stopped = source.write("/two", &mut content.as_slice(), size, &mut |bytes| {
        bytes == 0
    });
    assert_eq!(stopped, Err(Error::Stopped));
    assert_eq!(storage.keys(), ["big"]);
    assert_eq!(storage.aborted.load(Ordering::Relaxed), 1);
}

#[test]
fn ssh_keys_are_checked() {
    let folder = Folder::new();
    let first = SshServer::new(&folder.0);
    let mut second = first.clone();
    let line = Line::to(first.start());
    let server = sftp_at(line.port);

    let Error::UnknownKey(key) = fail(pool::connect(&server, Some(&right()))) else {
        panic!("the key is new");
    };
    assert!(key.fingerprint.starts_with("SHA256:"));
    assert_eq!(key.kind, "ssh-ed25519");
    host_keys::accept(&key).unwrap();
    assert!(pool::connect(&server, Some(&right())).is_ok());

    // The same address, but another key.
    second.host_key = new_key();
    let other = Line::to(second.start());
    let changed = HostKey {
        port: other.port,
        ..*key
    };
    host_keys::accept(&changed).unwrap();
    let error = fail(pool::connect(&sftp_at(other.port), Some(&right())));
    let Error::ChangedKey(key) = error else {
        panic!("{error}");
    };
    assert!(key.known_in.is_some());
}

#[test]
fn known_hosts_are_read_like_openssh_does() {
    use russh::keys::PublicKey;
    let folder = Folder::new();
    let key = |key: &russh::keys::PrivateKey| key.public_key().to_openssh().unwrap();
    let (known, other, revoked) = (key(&new_key()), key(&new_key()), key(&new_key()));
    let file = folder.write(
        "known_hosts",
        format!(
            "# {other}\nexample.org,10.0.0.1 {known}\n[example.org]:2222 {other}\n\
             @revoked * {revoked}\n"
        ),
    );
    let files = [file, folder.0.join("missing")];
    let check = |host, port, key: &str| {
        host_keys::check_in(&files, host, port, &PublicKey::from_openssh(key).unwrap())
    };
    assert_eq!(check("example.org", 22, &known), Ok(()));
    assert_eq!(check("10.0.0.1", 22, &known), Ok(()));
    assert_eq!(check("example.org", 2222, &other), Ok(()));
    assert!(matches!(
        check("example.org", 22, &other),
        Err(Error::ChangedKey(_))
    ));
    assert!(matches!(
        check("example.com", 22, &known),
        Err(Error::UnknownKey(_))
    ));
    assert!(matches!(
        check("example.com", 22, &revoked),
        Err(Error::ChangedKey(_))
    ));
}

#[test]
fn signs_in_with_a_password_or_a_key_file() {
    let folder = Folder::new();
    let files = Folder::new();
    let key = new_key();
    let mut ssh = SshServer::new(&folder.0);
    ssh.accepted_key = Some(key.public_key().to_openssh().unwrap());
    let mut server = sftp_at(ssh.start());
    trust(&server);
    let secret = |what, was_wrong| Error::Secret(Wanted { what, was_wrong });
    let error = |server: &Server, secret: Option<&str>| {
        let secret = secret.map(Secret::new);
        fail(pool::connect(server, secret.as_ref()))
    };
    assert_eq!(error(&server, None), secret(SecretKind::Password, false));
    let wrong = error(&server, Some("hunter2"));
    assert_eq!(wrong, secret(SecretKind::Password, true));
    assert!(!format!("{wrong} {wrong:?}").contains("hunter2"));

    let path = files.0.join("key");
    write_key(&key, &path);
    server.sign_in = SignIn::KeyFile(path.clone());
    assert!(pool::connect(&server, None).is_ok());
    write_key(&new_key(), &path);
    let text = error(&server, None).to_string();
    assert_eq!(text, "the server does not accept this key");
    std::fs::write(&path, "no key").unwrap();
    let text = error(&server, None).to_string();
    assert_eq!(text, "the key file is not a private key");
    server.sign_in = SignIn::KeyFile(files.0.join("gone"));
    let text = error(&server, None).to_string();
    assert!(text.starts_with("the key file cannot be read"), "{text}");
}

#[test]
fn answers_the_question_for_a_password() {
    let folder = Folder::new();
    let mut ssh = SshServer::new(&folder.0);
    ssh.asks_questions = true;
    let server = sftp_at(ssh.start());
    trust(&server);
    assert!(pool::connect(&server, Some(&right())).is_ok());
    let wrong = fail(pool::connect(&server, Some(&Secret::new("wrong"))));
    assert_eq!(wrong.to_string(), "the user name or password is wrong");
}

#[test]
fn an_encrypted_key_needs_its_passphrase() {
    // Made with ssh-keygen in a temporary folder for this test.
    let files = Folder::new();
    let path = files.0.join("key");
    let made = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "open it", "-C", "test", "-f"])
        .arg(&path)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        return;
    }
    let public = std::fs::read_to_string(path.with_extension("pub")).unwrap();
    let public = public.trim().trim_end_matches(" test").to_string();
    let mut ssh = SshServer::new(&files.0);
    ssh.accepted_key = Some(public);
    let mut server = sftp_at(ssh.start());
    trust(&server);
    server.sign_in = SignIn::KeyFile(path);
    let secret = |was_wrong| {
        Error::Secret(Wanted {
            what: SecretKind::Passphrase,
            was_wrong,
        })
    };
    assert_eq!(fail(pool::connect(&server, None)), secret(false));
    let wrong = Secret::new("no");
    assert_eq!(fail(pool::connect(&server, Some(&wrong))), secret(true));
    assert!(pool::connect(&server, Some(&Secret::new("open it"))).is_ok());
}

#[test]
fn hostile_names_are_left_out() {
    let bad: [&[u8]; 9] = [
        b"..",
        b".",
        b"",
        b"../../escape",
        b"/etc/passwd",
        b"a\nb",
        b"\x1b[31m",
        b"\xff\xfe",
        "txt.\u{202e}exe".as_bytes(),
    ];
    let folder = Folder::new();
    folder.write("home/fine", "");
    let mut ssh = SshServer::new(&folder.0);
    ssh.extra_names = bad.iter().map(|name| name.to_vec()).collect();
    let server = sftp_at(ssh.start());
    trust(&server);
    let source = pool::connect(&server, Some(&right())).unwrap();
    let listing = source.list("/home").unwrap();
    assert_eq!(names(&listing), ["fine"]);
    // The crate itself drops `.` and `..`.
    assert_eq!(listing.left_out, bad.len() - 2);

    let mut ftp = FtpServer::new(&folder.0);
    ftp.extra_lines = vec![
        "type=dir;size=0; ..".into(),
        "type=file;size=1; ../../escape".into(),
        "type=file;size=1; /etc/passwd".into(),
        "nonsense".into(),
    ];
    let source = pool::connect(&ftp_at(ftp.start()), Some(&right())).unwrap();
    let listing = source.list("/home").unwrap();
    assert_eq!((names(&listing), listing.left_out), (vec!["fine"], 2));
    let two = source.remove("/home/fine\r\nDELE /home/other", false);
    assert!(two.is_err());

    let storage = S3Server::default();
    storage.put("fine", "");
    storage.put("../up", "");
    storage.put("//double", "");
    let source = pool::connect(&s3_at(storage.start()), Some(&right())).unwrap();
    let listing = source.list("/").unwrap();
    assert_eq!((names(&listing), listing.left_out), (vec!["fine"], 2));
}

#[test]
fn names_for_this_computer() {
    for name in ["a", "ä ö.txt", ".hidden", "a..b", "~", "-rf"] {
        assert_eq!(local_name_problem(name), None, "{name}");
    }
    for name in ["", ".", "..", "a/b", "/", "a\0", "a\n", "\u{202e}a"] {
        assert!(local_name_problem(name).is_some(), "{name:?}");
    }
    assert!(local_name_problem(&"x".repeat(300)).is_some());
}

#[test]
fn a_silent_server_can_be_stopped() {
    let folder = Folder::new();
    folder.write("home/big", vec![7; 3_000_000]);
    let line = Line::to(SshServer::new(&folder.0).start());
    let server = sftp_at(line.port);
    trust(&server);
    let source = pool::connect(&server, Some(&right())).unwrap();
    let start = Instant::now();
    let mut read = Vec::new();
    let stopped = source.read("/home/big", &mut read, &mut |bytes| {
        if bytes > 0 {
            line.silence(true);
        }
        start.elapsed() < Duration::from_secs(1)
    });
    assert_eq!(stopped, Err(Error::Stopped));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_lost_connection_is_made_again() {
    let folder = Folder::new();
    folder.write("home/a", "a");
    let storage = S3Server::default();
    storage.put("home/a", "a");
    let ssh = Line::to(SshServer::new(&folder.0).start());
    let ftp = Line::to(FtpServer::new(&folder.0).start());
    let s3 = Line::to(storage.start());
    trust(&sftp_at(ssh.port));
    let all = [
        (&ssh, sftp_at(ssh.port)),
        (&ftp, ftp_at(ftp.port)),
        (&s3, s3_at(s3.port)),
    ];
    for (line, server) in all {
        let dir = address::join_path(&server.key(), "/home");
        if server.kind == Kind::S3 {
            // Typed addresses do not know the storage, so this one is in the sidebar.
            pool::set_saved_for_test(server.clone());
        }
        assert!(!pool::is_connected(&dir));
        pool::answer(&dir, right(), false).unwrap().unwrap();
        assert!(pool::is_connected(&dir));
        assert_eq!(names(&pool::list(&dir).unwrap().1), ["a"]);
        line.cut(true);
        std::thread::sleep(Duration::from_millis(100));
        let gone = pool::list(&dir).err();
        assert!(matches!(gone, Some(Error::Offline(_))), "{gone:?}");
        line.cut(false);
        assert_eq!(names(&pool::list(&dir).unwrap().1), ["a"]);
    }
    let nobody = ftp_at(1);
    let error = fail(pool::connect(&nobody, Some(&right())));
    let text = "no server answers at this address and port";
    assert_eq!(error, Error::Offline(text.into()));
}

#[test]
fn many_files_in_one_folder() {
    let folder = Folder::new();
    for number in 0..10_000 {
        folder.write(&format!("home/{number}"), "");
    }
    let server = sftp_at(SshServer::new(&folder.0).start());
    trust(&server);
    let source = pool::connect(&server, Some(&right())).unwrap();
    assert_eq!(source.list("/home").unwrap().items.len(), 10_000);
    let source = pool::connect(&ftp_at(FtpServer::new(&folder.0).start()), Some(&right()));
    assert_eq!(source.unwrap().list("/home").unwrap().items.len(), 10_000);
}

#[test]
fn links_on_the_server() {
    let folder = Folder::new();
    folder.write("home/dir/file", "12345");
    std::os::unix::fs::symlink("dir", folder.0.join("home/to dir")).unwrap();
    std::os::unix::fs::symlink("dir/file", folder.0.join("home/to file")).unwrap();
    std::os::unix::fs::symlink("gone", folder.0.join("home/to nothing")).unwrap();
    let server = sftp_at(SshServer::new(&folder.0).start());
    trust(&server);
    let sftp = pool::connect(&server, Some(&right())).unwrap();
    let ftp = pool::connect(&ftp_at(FtpServer::new(&folder.0).start()), Some(&right())).unwrap();
    for source in [&sftp, &ftp] {
        let listing = source.list("/home").unwrap();
        let find = |name: &str| listing.items.iter().find(|item| item.name == name).unwrap();
        assert!(find("to dir").is_dir && find("to dir").is_link);
        assert!(!find("to file").is_dir && find("to file").is_link);
        assert!(!find("to nothing").is_dir);
        assert!(!find("dir").is_link);
    }
    assert_eq!(sftp.look("/home/to file").unwrap().unwrap().size, 5);
}

#[test]
fn passwords_come_from_the_store() {
    let folder = Folder::new();
    folder.write("home/a", "a");
    let server = ftp_at(FtpServer::new(&folder.0).start());
    let dir = server.start();
    let needed = |was_wrong| {
        Some(Error::Secret(Wanted {
            what: SecretKind::Password,
            was_wrong,
        }))
    };
    assert_eq!(pool::list(&dir).err(), needed(false));
    assert_eq!(
        pool::answer(&dir, Secret::new("no"), true).err(),
        needed(true)
    );
    assert_eq!(secrets::load(&server.key()), Ok(None));
    pool::answer(&dir, right(), true).unwrap().unwrap();
    assert_eq!(secrets::load(&server.key()), Ok(Some(right())));
    // Like after a new start.
    pool::use_secret(&server.key(), None);
    pool::drop_connection(&dir);
    let (real, listing) = pool::list(&dir).unwrap();
    assert_eq!(names(&listing), ["a"]);
    assert_eq!(real, address::join_path(&server.key(), "/home"));
}

#[test]
fn addresses() {
    let read = |text: &str| address::parse(text).unwrap().map(|address| address.full());
    let same = |text: &str, full: &str| assert_eq!(read(text).unwrap().to_str(), Some(full));
    same("sftp://me@Host/a//b/", "sftp://me@host/a/b");
    same("SFTP://me@host:22", "sftp://me@host/");
    same("ftp://a@b.c@host:2121/x y", "ftp://a@b.c@host:2121/x y");
    same("sftp://[::1]:2222/ä", "sftp://[::1]:2222/ä");
    assert_eq!(address::parse("/home/me"), None);
    assert_eq!(address::parse("https://example.org"), None);
    for bad in [
        "sftp://",
        "sftp://me@/a",
        "sftp://host/../etc",
        "sftp://ho st/",
        "sftp://host:99999/",
        "sftp://host:x/",
    ] {
        assert!(read(bad).is_err(), "{bad}");
    }
    let error = read("sftp://me:hunter2@host/").unwrap_err();
    assert!(!error.contains("hunter2"));

    let deep = Path::new("sftp://me@host/a/b");
    assert!(is_address(deep) && !is_address(Path::new("/sftp://x")));
    let up = address::parent(deep).unwrap();
    assert_eq!(up.to_str(), Some("sftp://me@host/a"));
    let top = address::parent(&up).unwrap();
    assert_eq!(top.to_str(), Some("sftp://me@host/"));
    assert_eq!(address::parent(&top), None);
    assert_eq!(address::child(&top, "a").to_str(), Some("sftp://me@host/a"));
    let crumbs = address::crumbs(deep, "Work".into());
    let crumbs: Vec<_> = crumbs
        .iter()
        .map(|(name, path)| (name.as_str(), path.clone()))
        .collect();
    assert_eq!(
        crumbs,
        [
            ("Work", PathBuf::from("sftp://me@host/")),
            ("a", PathBuf::from("sftp://me@host/a")),
            ("b", PathBuf::from("sftp://me@host/a/b")),
        ]
    );
}

#[test]
fn reads_the_simple_part_of_the_ssh_config() {
    let text = "User nobody\nHost *\n  User star\n# c\nHost work w\n  HostName = 10.1.2.3\n\
                \tUser \"me\"\n  Port 2222\n  IdentityFile /keys/%h\n  IdentityFile /keys/work\n\
                Match host work\n  User other\n";
    let host = ssh_config::find(text, "Work");
    assert_eq!(host.host.as_deref(), Some("10.1.2.3"));
    assert_eq!((host.user.as_deref(), host.port), (Some("me"), Some(2222)));
    assert_eq!(host.key_file, Some("/keys/work".into()));
    assert_eq!(ssh_config::find(text, "else"), ssh_config::Host::default());
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::os::unix::fs::{PermissionsExt, symlink};

use super::super::secrets::Secret;
use super::super::test_servers::*;
use super::super::{Kind as ServerKind, Server, SignIn, host_keys};
use super::*;

/// A signed-in server with a real folder behind it.
struct Remote {
    folder: Folder,
    line: Line,
    /// Of the folder `/home`.
    home: PathBuf,
}

fn sign_in(server: &Server) -> PathBuf {
    let address = address::join_path(&server.key(), "/home");
    let secret = || Secret::new(PASSWORD);
    if let Err(Error::UnknownKey(key)) = pool::answer(&address, secret(), false) {
        host_keys::accept(&key).unwrap();
        pool::answer(&address, secret(), false).unwrap().unwrap();
    }
    address
}

impl Remote {
    fn new(kind: ServerKind) -> Self {
        Self::with(kind, &[])
    }

    fn with(kind: ServerKind, extra_names: &[&[u8]]) -> Self {
        let folder = Folder::new();
        fs::create_dir(folder.0.join("home")).unwrap();
        let port = if kind == ServerKind::Sftp {
            let mut server = SshServer::new(&folder.0);
            server.extra_names = extra_names.iter().map(|name| name.to_vec()).collect();
            server.start()
        } else {
            FtpServer::new(&folder.0).start()
        };
        let line = Line::to(port);
        let home = sign_in(&Server {
            kind,
            host: "127.0.0.1".into(),
            port: Some(line.port),
            user: USER.into(),
            sign_in: SignIn::Password,
            ..Server::default()
        });
        Self { folder, line, home }
    }

    fn at(&self, name: &str) -> PathBuf {
        address::child(&self.home, name)
    }

    fn names(&self) -> Vec<String> {
        self.folder.names("home")
    }
}

/// Runs a task and answers its questions in order. Returns the report and the questions.
fn run(task: Task, answers: &[(Choice, bool)]) -> (Report, Vec<Conflict>) {
    let handle = start(task).unwrap();
    let mut answers = answers.iter();
    let mut asked = Vec::new();
    loop {
        match handle.events.recv_blocking().unwrap() {
            Event::Progress(_) => {}
            Event::Conflict(conflict) => {
                asked.push(conflict);
                let (choice, all) = *answers.next().expect("a question too many");
                handle.answer(choice, all);
            }
            Event::Done(report) => return (report, asked),
        }
    }
}

fn into(kind: Kind, from: &[PathBuf], dir: &Path) -> Task {
    let item = |from: &PathBuf| {
        let name = from.file_name().unwrap();
        let to = if is_address(dir) {
            address::child(dir, name.to_str().unwrap())
        } else {
            dir.join(name)
        };
        file_ops::Item {
            from: from.clone(),
            to,
        }
    };
    Task::Transfer(kind, from.iter().map(item).collect())
}

fn fine(task: Task) -> Report {
    let (report, asked) = run(task, &[]);
    assert_eq!(report.problems, []);
    assert!(asked.is_empty() && !report.cancelled);
    report
}

fn tree(folder: &Folder) {
    folder.write("tree/a.txt", "a");
    folder.write("tree/ä b/c.txt", "c".repeat(300_000));
    fs::create_dir(folder.0.join("tree/empty")).unwrap();
}

#[test]
fn folders_go_there_and_back() {
    for kind in [ServerKind::Sftp, ServerKind::Ftp] {
        let remote = Remote::new(kind);
        let here = Folder::new();
        tree(&here);
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let report = fine(into(Kind::Copy, &[here.0.join("tree")], &remote.home));
        assert_eq!(report.results, [remote.at("tree")]);
        assert_eq!(remote.folder.names("home/tree"), ["a.txt", "empty", "ä b"]);
        assert!(remote.folder.read("home/tree/ä b/c.txt").len() == 300_000);
        assert!(here.has("tree/a.txt"));

        let on_server = fs::File::open(remote.folder.0.join("home/tree/a.txt")).unwrap();
        on_server.set_modified(time).unwrap();
        fs::create_dir(here.0.join("back")).unwrap();
        fine(into(Kind::Copy, &[remote.at("tree")], &here.0.join("back")));
        assert_eq!(here.names("back/tree"), ["a.txt", "empty", "ä b"]);
        assert_eq!(here.read("back/tree/a.txt"), "a");
        let copy = here.0.join("back/tree/a.txt");
        assert_eq!(fs::metadata(copy).unwrap().modified().unwrap(), time);
        assert!(remote.folder.has("home/tree/a.txt"));
    }
}

#[test]
fn moves_remove_only_what_was_copied() {
    let remote = Remote::new(ServerKind::Sftp);
    let here = Folder::new();
    tree(&here);
    symlink("a.txt", here.0.join("tree/link")).unwrap();
    let (report, _) = run(into(Kind::Move, &[here.0.join("tree")], &remote.home), &[]);
    assert_eq!(report.problems.len(), 1, "{:?}", report.problems);
    // The link did not go along, so it and the folder around it stay.
    assert_eq!(here.names("tree"), ["link"]);
    assert_eq!(remote.folder.names("home/tree"), ["a.txt", "empty", "ä b"]);

    fs::remove_dir_all(here.0.join("tree")).unwrap();
    fine(into(Kind::Move, &[remote.at("tree")], &here.0));
    assert_eq!(here.names("tree"), ["a.txt", "empty", "ä b"]);
    assert_eq!(remote.names(), [""; 0]);
}

#[test]
fn on_one_server_things_only_get_a_new_path() {
    for kind in [ServerKind::Sftp, ServerKind::Ftp] {
        let remote = Remote::new(kind);
        remote.folder.write("home/a/one", "1");
        remote.folder.write("home/b/two", "2");
        fine(into(Kind::Move, &[remote.at("a")], &remote.at("b")));
        assert_eq!(remote.folder.names("home/b"), ["a", "two"]);
        // Folders with the same name become one, and the files in them are asked about.
        remote.folder.write("home/a/one", "new");
        remote.folder.write("home/a/three", "3");
        let task = into(Kind::Move, &[remote.at("a")], &remote.at("b"));
        let (report, asked) = run(task, &[(Choice::Replace, false), (Choice::KeepBoth, false)]);
        assert_eq!((report.problems.len(), asked.len()), (0, 2));
        assert_eq!(remote.folder.names("home/b/a"), ["one", "one (2)", "three"]);
        assert_eq!(remote.folder.read("home/b/a/one"), "1");
        assert_eq!(remote.names(), ["b"]);
        // Into itself, and to where it is.
        let task = into(Kind::Move, &[remote.at("b")], &remote.at("b/a"));
        assert_eq!(run(task, &[]).0.problems.len(), 1);
        fine(into(Kind::Move, &[remote.at("b")], &remote.home));
        let report = fine(into(Kind::Copy, &[remote.at("b")], &remote.home));
        assert_eq!(report.results, [remote.at("b (2)")]);
        assert_eq!(remote.folder.names("home/b (2)/a").len(), 3);
    }
}

#[test]
fn between_two_servers() {
    let one = Remote::new(ServerKind::Sftp);
    let two = Remote::new(ServerKind::Ftp);
    tree(&one.folder);
    fs::rename(one.folder.0.join("tree"), one.folder.0.join("home/tree")).unwrap();
    fine(into(Kind::Copy, &[one.at("tree")], &two.home));
    assert_eq!(two.folder.names("home/tree"), ["a.txt", "empty", "ä b"]);
    fine(into(Kind::Move, &[two.at("tree/a.txt")], &one.home));
    assert_eq!(two.folder.names("home/tree"), ["empty", "ä b"]);
    assert_eq!(one.folder.read("home/a.txt"), "a");
}

#[test]
fn asks_before_anything_is_replaced() {
    for kind in [ServerKind::Sftp, ServerKind::Ftp] {
        let remote = Remote::new(kind);
        let here = Folder::new();
        let new = here.write("a.txt", "new");
        let old = remote.folder.write("home/a.txt", "old one");
        fs::set_permissions(&old, fs::Permissions::from_mode(0o640)).unwrap();
        let send = || into(Kind::Copy, std::slice::from_ref(&new), &remote.home);

        let (report, asked) = run(send(), &[(Choice::Skip, false)]);
        assert_eq!(
            (asked[0].kind, asked[0].existing.size),
            (ConflictKind::Files, 7)
        );
        assert_eq!((report.replaced, report.results.len()), (0, 0));
        assert_eq!(remote.folder.read("home/a.txt"), "old one");

        let (report, _) = run(send(), &[(Choice::KeepBoth, false)]);
        assert_eq!(report.results, [remote.at("a (2).txt")]);
        assert_eq!(remote.folder.read("home/a.txt"), "old one");

        let (report, _) = run(send(), &[(Choice::Replace, false)]);
        assert_eq!(report.replaced, 1);
        assert_eq!(remote.folder.read("home/a.txt"), "new");
        assert_eq!(remote.names(), ["a (2).txt", "a.txt"]);
        if kind == ServerKind::Sftp {
            let rights = fs::metadata(&old).unwrap().permissions().mode();
            assert_eq!(rights & 0o777, 0o640);
        }

        // And back.
        fs::write(&new, "mine").unwrap();
        let fetch = || into(Kind::Copy, &[remote.at("a.txt")], &here.0);
        let (report, _) = run(fetch(), &[(Choice::KeepBoth, false)]);
        assert_eq!(report.results, [here.0.join("a (2).txt")]);
        assert_eq!(here.read("a.txt"), "mine");
        run(fetch(), &[(Choice::Replace, false)]);
        assert_eq!(here.read("a.txt"), "new");
        assert_eq!(here.names(""), ["a (2).txt", "a.txt"]);
    }
}

#[test]
fn a_file_and_a_folder_do_not_replace_each_other() {
    let remote = Remote::new(ServerKind::Sftp);
    let here = Folder::new();
    remote.folder.write("home/x", "file");
    here.write("x/inner", "1");
    // A link to a folder is not merged into, it could lead anywhere.
    fs::create_dir(here.0.join("private")).unwrap();
    symlink("private", here.0.join("to private")).unwrap();
    remote.folder.write("home/to private/inner", "2");
    let task = into(Kind::Copy, &[here.0.join("x")], &remote.home);
    let (report, asked) = run(task, &[(Choice::Replace, false)]);
    assert_eq!(
        (asked[0].kind, report.problems.len()),
        (ConflictKind::Mixed, 1)
    );
    let task = into(Kind::Copy, &[remote.at("to private")], &here.0);
    let (_, asked) = run(task, &[(Choice::Replace, false)]);
    assert_eq!(asked[0].kind, ConflictKind::Mixed);
    assert_eq!(here.names("private"), [""; 0]);
}

#[test]
fn hostile_names_stay_on_the_server() {
    let names: [&[u8]; 4] = [b"../escape", b"/tmp/usrfm-escape", b"a\nb", b"\xff"];
    let remote = Remote::with(ServerKind::Sftp, &names);
    remote.folder.write("home/dir/fine", "");
    let here = Folder::new();
    fs::create_dir(here.0.join("in")).unwrap();
    let task = into(Kind::Move, &[remote.at("dir")], &here.0.join("in"));
    let (report, _) = run(task, &[]);
    assert_eq!(report.problems.len(), 1);
    assert!(report.problems[0].text.starts_with("4 entries have a name"));
    assert_eq!(here.names(""), ["in"]);
    assert_eq!(here.names("in"), ["dir"]);
    assert_eq!(here.names("in/dir"), ["fine"]);
    assert!(!Path::new("/tmp/usrfm-escape").exists());
    // Not everything was copied, so the folder stays.
    assert!(remote.folder.has("home/dir"));

    for name in ["..", ".", "a/b", ""] {
        assert!(new_path(&here.0, OsStr::new(name)).is_err(), "{name:?}");
        assert!(
            new_path(&remote.home, OsStr::new(name)).is_err(),
            "{name:?}"
        );
    }
}

#[test]
fn cancel_leaves_no_half_files() {
    for kind in [ServerKind::Sftp, ServerKind::Ftp] {
        let remote = Remote::new(kind);
        let here = Folder::new();
        let big = here.write("big", "");
        // Long enough to be cancelled, without filling the disk here.
        fs::File::create(&big)
            .unwrap()
            .set_len(400_000_000)
            .unwrap();
        fs::create_dir(here.0.join("in")).unwrap();
        let back = remote.folder.write("home/big back", "");
        fs::File::create(back)
            .unwrap()
            .set_len(400_000_000)
            .unwrap();
        let tasks = [
            into(Kind::Move, std::slice::from_ref(&big), &remote.home),
            into(Kind::Move, &[remote.at("big back")], &here.0.join("in")),
        ];
        for task in tasks {
            let handle = start(task).unwrap();
            let report = loop {
                match handle.events.recv_blocking().unwrap() {
                    Event::Progress(progress) if progress.bytes > 0 => handle.cancel(),
                    Event::Done(report) => break report,
                    _ => {}
                }
            };
            assert!(report.cancelled);
        }
        // A server that is slow could still write what it got.
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(big.exists());
        assert_eq!(here.names("in"), [""; 0]);
        assert_eq!(remote.names(), ["big back"]);
    }
}

#[test]
fn a_broken_line_is_tried_once_more() {
    for kind in [ServerKind::Sftp, ServerKind::Ftp] {
        let remote = Remote::new(kind);
        let here = Folder::new();
        remote.folder.write("home/big", vec![5; 5_000_000]);
        // Files of FTP do not come through the line, only the commands.
        remote.line.break_after(if kind == ServerKind::Sftp {
            2_000_000
        } else {
            60
        });
        fine(into(Kind::Copy, &[remote.at("big")], &here.0));
        assert_eq!(fs::read(here.0.join("big")).unwrap(), vec![5; 5_000_000]);
        assert_eq!(here.names(""), ["big"]);
    }
}

#[test]
fn a_lost_server_ends_the_move_and_loses_nothing() {
    let remote = Remote::new(ServerKind::Sftp);
    let here = Folder::new();
    for name in ["a", "b", "c"] {
        here.write(&format!("tree/{name}"), vec![1; 3_000_000]);
    }
    let handle = start(into(Kind::Move, &[here.0.join("tree")], &remote.home)).unwrap();
    let report = loop {
        match handle.events.recv_blocking().unwrap() {
            Event::Progress(progress) if progress.bytes > 4_000_000 => remote.line.cut(true),
            Event::Done(report) => break report,
            _ => {}
        }
    };
    // One message, not one for every file.
    assert_eq!(report.problems.len(), 1, "{:?}", report.problems);
    assert_eq!(here.names("tree"), ["a", "b", "c"]);
}

#[test]
fn deletes_for_ever_but_not_behind_links() {
    for kind in [ServerKind::Sftp, ServerKind::Ftp] {
        let remote = Remote::new(kind);
        remote.folder.write("home/dir/deep/a", "123");
        remote.folder.write("home/dir/b", "45");
        remote.folder.write("other/precious", "!");
        symlink("../../other", remote.folder.0.join("home/dir/link")).unwrap();
        let stop = AtomicBool::new(false);
        let counted = count(&[remote.at("dir")], &stop).unwrap();
        assert_eq!((counted.files, counted.folders), (3, 2));
        fine(Task::Delete(vec![remote.at("dir")]));
        assert_eq!(remote.names(), [""; 0]);
        assert!(remote.folder.has("other/precious"));
        // Never the whole server, and never something on this computer.
        let top = address::join_path(&address::split(&remote.home).unwrap().0, "/");
        let here = Folder::new();
        let file = here.write("mine", "");
        let (report, _) = run(Task::Delete(vec![top, file.clone()]), &[]);
        assert_eq!(report.problems.len(), 2);
        assert!(file.exists() && remote.folder.has("other/precious"));
    }
}

#[test]
fn local_links_and_devices_are_not_sent() {
    let remote = Remote::new(ServerKind::Sftp);
    let here = Folder::new();
    here.write("secret", "s");
    symlink(here.0.join("secret"), here.0.join("link")).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(here.0.join("pipe"))
        .status();
    assert!(made.unwrap().success());
    let files = [here.0.join("link"), here.0.join("pipe")];
    let (report, _) = run(into(Kind::Copy, &files, &remote.home), &[]);
    assert_eq!(report.problems.len(), 2);
    assert_eq!(remote.names(), [""; 0]);
}

#[test]
fn opened_files_go_back_when_the_server_file_is_the_same() {
    use super::super::opened::{Opened, prepare};
    let remote = Remote::new(ServerKind::Sftp);
    let file = remote.folder.write("home/a.txt", "first");
    let address = remote.at("a.txt");
    let (server, path) = prepare(&address).unwrap();
    let items = vec![file_ops::Item {
        from: address.clone(),
        to: path.clone(),
    }];
    fine(Task::Transfer(Kind::Copy, items));
    let mode = fs::metadata(path.parent().unwrap())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    let mut opened = Opened::new(address.clone(), path.clone(), server);
    assert!(!opened.is_changed());
    fs::write(&path, "second").unwrap();
    assert!(opened.is_changed());
    let send = |opened: &Opened| Task::Upload {
        from: opened.path.clone(),
        to: opened.address.clone(),
        opened: opened.server.clone(),
    };
    fine(send(&opened));
    assert_eq!(remote.folder.read("home/a.txt"), "second");
    opened.settle();
    assert!(!opened.is_changed());

    // Someone else was faster.
    fs::write(&file, "from someone else").unwrap();
    fs::write(&path, "third").unwrap();
    let (report, asked) = run(send(&opened), &[(Choice::KeepBoth, false)]);
    assert_eq!(asked.len(), 1);
    assert_eq!(report.results, [remote.at("a (2).txt")]);
    assert_eq!(remote.folder.read("home/a.txt"), "from someone else");
    assert_eq!(remote.folder.read("home/a (2).txt"), "third");
}

#[test]
fn s3_copies_both_ways() {
    let storage = S3Server::default();
    let port = storage.start();
    let server = Server {
        kind: ServerKind::S3,
        host: "127.0.0.1".into(),
        port: Some(port),
        user: BUCKET.into(),
        endpoint: format!("http://127.0.0.1:{port}"),
        region: "x".into(),
        access_key: ACCESS_KEY.into(),
        path_style: true,
        ..Server::default()
    };
    let secret = Secret::new(PASSWORD);
    pool::set_saved_for_test(server.clone());
    let top = address::join_path(&server.key(), "/");
    pool::answer(&top, secret, false).unwrap().unwrap();
    let here = Folder::new();
    tree(&here);
    fine(into(Kind::Copy, &[here.0.join("tree")], &top));
    assert_eq!(
        storage.keys(),
        [
            "tree/",
            "tree/a.txt",
            "tree/empty/",
            "tree/ä b/",
            "tree/ä b/c.txt"
        ]
    );
    fs::create_dir(here.0.join("back")).unwrap();
    let tree = address::child(&top, "tree");
    fine(into(
        Kind::Move,
        std::slice::from_ref(&tree),
        &here.0.join("back"),
    ));
    assert_eq!(here.names("back/tree"), ["a.txt", "empty", "ä b"]);
    assert_eq!(storage.keys(), [""; 0]);
}

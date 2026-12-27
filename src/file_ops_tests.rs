// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use super::*;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("usrfm-ops-{}-{count}", std::process::id()));
        fs::create_dir_all(root.join("from")).unwrap();
        fs::create_dir_all(root.join("to")).unwrap();
        Self(root)
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn has(&self, path: &str) -> bool {
        fs::symlink_metadata(self.path(path)).is_ok()
    }

    /// Everything below, as sorted relative paths.
    fn list(&self, path: &str) -> Vec<String> {
        fn add(dir: &Path, base: &Path, found: &mut Vec<String>) {
            for path in children(dir).unwrap() {
                let name = path.strip_prefix(base).unwrap();
                found.push(crate::testing::slashes(name));
                if fs::symlink_metadata(&path).unwrap().is_dir() {
                    add(&path, base, found);
                }
            }
        }
        let (dir, mut found) = (self.path(path), Vec::new());
        add(&dir, &dir, &mut found);
        found
    }

    fn item(&self, from: &str, to: &str) -> Item {
        let (from, to) = (self.path(from), self.path(to));
        Item { from, to }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs in this thread, with the answers given before. Returns the conflicts too.
fn run_with(
    job: Job,
    answers: &[(Choice, bool)],
    change: impl FnOnce(&mut Worker),
) -> (Report, Vec<Conflict>) {
    let (send, events) = unbounded();
    let (give, receive) = unbounded();
    for answer in answers {
        give.try_send(*answer).unwrap();
    }
    // Without another answer, the operation ends as cancelled.
    give.close();
    let mut worker = Worker::new(send, receive, Arc::default());
    change(&mut worker);
    worker.run(job);
    let (mut report, mut conflicts) = (None, Vec::new());
    while let Ok(event) = events.try_recv() {
        match event {
            Event::Done(done) => report = Some(done),
            Event::Conflict(conflict) => conflicts.push(conflict),
            Event::Progress(progress) => assert!((0. ..=1.).contains(&progress.part())),
        }
    }
    (report.unwrap(), conflicts)
}

fn run(job: Job, answers: &[(Choice, bool)]) -> (Report, Vec<Conflict>) {
    run_with(job, answers, |_| {})
}

/// As if the folders were on two disks.
fn run_across(items: Vec<Item>, answers: &[(Choice, bool)]) -> (Report, Vec<Conflict>) {
    run_with(Job::Transfer(Kind::Move, items), answers, |worker| {
        worker.always_copy = true;
    })
}

fn texts(report: &Report) -> Vec<String> {
    let text = |problem: &Problem| format!("{}: {}", name_of(&problem.path), problem.text);
    report.problems.iter().map(text).collect()
}

fn fine(report: &Report) {
    assert_eq!(texts(report), [""; 0]);
    assert!(!report.cancelled);
}

#[test]
fn copies_a_folder_with_everything() {
    let files = Files::new();
    files.write("from/a/one.txt", "one");
    files.write("from/a/deep/two.txt", "two");
    fs::create_dir(files.path("from/a/empty")).unwrap();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let one = File::options()
        .write(true)
        .open(files.path("from/a/one.txt"));
    one.unwrap().set_modified(old).unwrap();
    let empty = crate::paths::open_for_dates(&files.path("from/a/empty"));
    empty.unwrap().set_modified(old).unwrap();
    let job = Job::Transfer(Kind::Copy, vec![files.item("from/a", "to/a")]);
    let (report, conflicts) = run(job, &[]);
    fine(&report);
    assert!(conflicts.is_empty());
    assert_eq!(files.list("to/a"), files.list("from/a"));
    assert_eq!(files.read("to/a/deep/two.txt"), "two");
    let meta = fs::metadata(files.path("to/a/one.txt")).unwrap();
    assert_eq!(meta.modified().unwrap(), old);
    let meta = fs::metadata(files.path("to/a/empty")).unwrap();
    assert_eq!(meta.modified().unwrap(), old);
    assert_eq!(report.results, [files.path("to/a")]);
    assert!(matches!(&report.changes[..], [Change::Made { path, .. }]
        if *path == files.path("to/a")));
}

#[cfg(unix)]
#[test]
fn keeps_links_and_permissions() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let mode = |path: PathBuf| fs::symlink_metadata(path).unwrap().mode() & 0o7777;
    let set = |path: PathBuf, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    for across in [false, true] {
        let files = Files::new();
        files.write("outside/secret.txt", "secret");
        files.write("from/a/run.sh", "run");
        files.write("from/a/locked/x.txt", "x");
        symlink(files.path("outside"), files.path("from/a/link")).unwrap();
        symlink("nowhere", files.path("from/a/broken")).unwrap();
        set(files.path("from/a/run.sh"), 0o4750);
        set(files.path("from/a/locked"), 0o555);
        let job = Job::Transfer(Kind::Copy, vec![files.item("from/a", "to/a")]);
        fine(&run(job, &[]).0);
        // The copy does not run with the rights of its owner.
        assert_eq!(mode(files.path("to/a/run.sh")), 0o750);
        assert_eq!(mode(files.path("to/a/locked")), 0o555);
        let link = fs::read_link(files.path("to/a/link")).unwrap();
        assert_eq!(link, files.path("outside"));
        let broken = fs::read_link(files.path("to/a/broken")).unwrap();
        assert_eq!(broken, Path::new("nowhere"));

        // Moving a link never touches what it points to.
        let item = files.item("from/a/link", "to/link");
        let (report, _) = run_with(Job::Transfer(Kind::Move, vec![item]), &[], |worker| {
            worker.always_copy = across;
        });
        fine(&report);
        assert!(!files.has("from/a/link") && files.has("to/link"));
        assert_eq!(files.read("outside/secret.txt"), "secret");
        for locked in ["from/a/locked", "to/a/locked"] {
            set(files.path(locked), 0o755);
        }
    }
}

#[test]
fn moves_on_the_same_disk_and_across() {
    for across in [false, true] {
        let files = Files::new();
        files.write("from/a/one.txt", "one");
        files.write("from/b.txt", "b");
        let items = vec![
            files.item("from/a", "to/a"),
            files.item("from/b.txt", "to/b.txt"),
        ];
        let (report, _) = if across {
            run_across(items, &[])
        } else {
            run(Job::Transfer(Kind::Move, items), &[])
        };
        fine(&report);
        assert!(files.list("from").is_empty());
        assert_eq!(files.list("to"), ["a", "a/one.txt", "b.txt"]);
        assert_eq!(files.read("to/b.txt"), "b");
        assert_eq!(report.results.len(), 2);

        let (report, _) = run(Job::Undo(report.changes), &[]);
        fine(&report);
        assert!(files.list("to").is_empty());
        assert_eq!(files.list("from"), ["a", "a/one.txt", "b.txt"]);
    }
}

#[test]
fn never_replaces_without_an_answer() {
    for kind in [Kind::Copy, Kind::Move] {
        for across in [false, true] {
            let files = Files::new();
            files.write("from/a.txt", "new");
            files.write("to/a.txt", "old");
            let job = Job::Transfer(kind, vec![files.item("from/a.txt", "to/a.txt")]);
            let (report, conflicts) = run_with(job, &[], |worker| worker.always_copy = across);
            assert!(report.cancelled && report.changes.is_empty());
            assert_eq!(conflicts.len(), 1);
            assert_eq!(conflicts[0].kind, ConflictKind::Files);
            assert_eq!(files.read("to/a.txt"), "old");
            assert_eq!(files.read("from/a.txt"), "new");
            assert_eq!(files.list("to"), ["a.txt"]);
        }
    }
}

#[test]
fn answers_decide() {
    for across in [false, true] {
        let files = Files::new();
        for name in ["a.txt", "b.txt", "c.txt"] {
            files.write(&format!("from/{name}"), "new");
            files.write(&format!("to/{name}"), "old");
        }
        let item = |name: &str| files.item(&format!("from/{name}"), &format!("to/{name}"));
        let items = vec![item("a.txt"), item("b.txt"), item("c.txt")];
        let answers = [
            (Choice::Replace, false),
            (Choice::KeepBoth, false),
            (Choice::Skip, false),
        ];
        let (report, conflicts) = run_with(Job::Transfer(Kind::Move, items), &answers, |worker| {
            worker.always_copy = across;
        });
        fine(&report);
        assert_eq!(conflicts.len(), 3);
        assert_eq!(report.replaced, 1);
        assert_eq!(files.list("from"), ["c.txt"]);
        assert_eq!(files.list("to"), ["a.txt", "b (2).txt", "b.txt", "c.txt"]);
        assert_eq!(files.read("to/a.txt"), "new");
        assert_eq!(files.read("to/b.txt"), "old");
        assert_eq!(files.read("to/b (2).txt"), "new");
        assert_eq!(files.read("to/c.txt"), "old");
    }
}

#[test]
fn one_answer_for_all_is_only_for_the_same_kind() {
    let files = Files::new();
    for name in ["a", "b", "c"] {
        files.write(&format!("from/{name}"), "new");
    }
    files.write("to/a", "old");
    files.write("to/b", "old");
    files.write("to/c/inner", "old");
    let items = ["a", "b", "c"];
    let items = items.map(|name| files.item(&format!("from/{name}"), &format!("to/{name}")));
    let answers = [(Choice::Replace, true), (Choice::Replace, true)];
    let (report, conflicts) = run(Job::Transfer(Kind::Copy, items.into()), &answers);
    let kinds: Vec<_> = conflicts.iter().map(|conflict| conflict.kind).collect();
    assert_eq!(kinds, [ConflictKind::Files, ConflictKind::Mixed]);
    // A folder is never replaced by a file, whatever the answer.
    assert_eq!(files.read("to/c/inner"), "old");
    assert_eq!(report.problems.len(), 1);
    assert_eq!(files.read("to/b"), "new");
}

#[test]
fn merges_folders() {
    for (kind, across) in [(Kind::Copy, false), (Kind::Move, false), (Kind::Move, true)] {
        let files = Files::new();
        files.write("from/a/new.txt", "new");
        files.write("from/a/both.txt", "new");
        files.write("from/a/sub/x.txt", "x");
        files.write("from/a/fresh/y.txt", "y");
        files.write("to/a/both.txt", "old");
        files.write("to/a/kept.txt", "kept");
        files.write("to/a/sub/z.txt", "z");
        let job = Job::Transfer(kind, vec![files.item("from/a", "to/a")]);
        let answers = [(Choice::Replace, false), (Choice::Skip, false)];
        let (report, conflicts) = run_with(job, &answers, |worker| worker.always_copy = across);
        fine(&report);
        // Only the outer folder and the file ask.
        assert_eq!(conflicts.len(), 2, "{kind:?}");
        assert_eq!(conflicts[0].kind, ConflictKind::Folders);
        let all = [
            "both.txt",
            "fresh",
            "fresh/y.txt",
            "kept.txt",
            "new.txt",
            "sub",
            "sub/x.txt",
            "sub/z.txt",
        ];
        assert_eq!(files.list("to/a"), all);
        assert_eq!(files.read("to/a/both.txt"), "old");
        if kind == Kind::Move {
            assert_eq!(files.list("from"), ["a", "a/both.txt"], "{across}");
        }

        fine(&run(Job::Undo(report.changes), &[]).0);
        assert_eq!(files.read("from/a/sub/x.txt"), "x");
        assert_eq!(files.read("from/a/fresh/y.txt"), "y");
        assert_eq!(
            files.list("to/a"),
            ["both.txt", "kept.txt", "sub", "sub/z.txt"]
        );
    }
}

#[test]
fn undo_of_a_merge_brings_the_folder_back() {
    for across in [false, true] {
        let files = Files::new();
        files.write("from/a/sub/x.txt", "x");
        files.write("to/a/sub/z.txt", "z");
        let job = Job::Transfer(Kind::Move, vec![files.item("from/a", "to/a")]);
        let (report, _) = run_with(job, &[(Choice::Replace, false)], |worker| {
            worker.always_copy = across;
        });
        fine(&report);
        assert!(files.list("from").is_empty());
        fine(&run(Job::Undo(report.changes), &[]).0);
        assert_eq!(files.list("from"), ["a", "a/sub", "a/sub/x.txt"]);
        assert_eq!(files.list("to"), ["a", "a/sub", "a/sub/z.txt"]);
    }
}

#[test]
fn finds_free_names() {
    let files = Files::new();
    let free = |name: &str| {
        files.write(&format!("to/{name}"), "");
        name_of(&free_name(&files.path("to").join(name), false).unwrap())
    };
    assert_eq!(free("a.txt"), "a (2).txt");
    assert_eq!(free("a (2).txt"), "a (3).txt");
    assert_eq!(free("b.tar.gz"), "b (2).tar.gz");
    assert_eq!(free(".hidden"), ".hidden (2)");
    assert_eq!(free("c (x).txt"), "c (x) (2).txt");
    assert_eq!(free("(7)"), "(7) (2)");
    fs::create_dir(files.path("to/v1.2")).unwrap();
    let folder = free_name(&files.path("to/v1.2"), true).unwrap();
    assert_eq!(name_of(&folder), "v1.2 (2)");
}

#[test]
fn copies_in_the_same_folder_under_a_new_name() {
    let files = Files::new();
    files.write("from/a.txt", "a");
    let item = files.item("from/a.txt", "from/a.txt");
    let (report, conflicts) = run(Job::Transfer(Kind::Copy, vec![item.clone()]), &[]);
    fine(&report);
    assert!(conflicts.is_empty());
    assert_eq!(files.list("from"), ["a (2).txt", "a.txt"]);
    // A move to where it already is changes nothing.
    let (report, _) = run(Job::Transfer(Kind::Move, vec![item]), &[]);
    fine(&report);
    assert!(report.changes.is_empty());
    assert_eq!(files.list("from"), ["a (2).txt", "a.txt"]);
}

#[cfg(unix)]
#[test]
fn a_link_to_the_same_folder_is_not_another_place() {
    let files = Files::new();
    files.write("from/a.txt", "a");
    std::os::unix::fs::symlink(files.path("from"), files.path("other")).unwrap();
    for across in [false, true] {
        let items = vec![files.item("from/a.txt", "other/a.txt")];
        let (report, conflicts) = run_with(Job::Transfer(Kind::Move, items), &[], |worker| {
            worker.always_copy = across;
        });
        fine(&report);
        assert!(conflicts.is_empty());
        assert_eq!(files.read("from/a.txt"), "a");
    }
    // Two names of one file: moving one onto the other would lose a name.
    fs::hard_link(files.path("from/a.txt"), files.path("to/a.txt")).unwrap();
    let items = vec![files.item("from/a.txt", "to/a.txt")];
    let (report, _) = run(
        Job::Transfer(Kind::Move, items),
        &[(Choice::Replace, false)],
    );
    assert_eq!(texts(&report), ["a.txt: both are the same file"]);
    assert!(files.has("from/a.txt") && files.has("to/a.txt"));
}

#[test]
fn a_folder_cannot_go_into_itself() {
    let files = Files::new();
    files.write("from/a/b/x.txt", "x");
    files.write("from/ab/y.txt", "y");
    for kind in [Kind::Copy, Kind::Move] {
        for to in ["from/a/a", "from/a/b/a"] {
            let (report, _) = run(Job::Transfer(kind, vec![files.item("from/a", to)]), &[]);
            assert_eq!(texts(&report), ["a: a folder cannot go into itself"]);
        }
    }
    assert_eq!(files.list("from/a"), ["b", "b/x.txt"]);
    // A folder whose name only starts the same is fine.
    let item = files.item("from/a", "from/ab/a");
    fine(&run(Job::Transfer(Kind::Move, vec![item]), &[]).0);
    // Neither can it replace the folder around it.
    files.write("from/o/o/x.txt", "x");
    let item = files.item("from/o/o", "from/o");
    let (report, _) = run(
        Job::Transfer(Kind::Move, vec![item]),
        &[(Choice::Replace, true)],
    );
    assert_eq!(
        texts(&report),
        ["o: the folder around it has the same name"]
    );
    assert!(files.has("from/o/o/x.txt"));
}

#[test]
fn one_problem_does_not_stop_the_rest() {
    let files = Files::new();
    files.write("from/b.txt", "b");
    let items = vec![
        files.item("from/gone.txt", "to/gone.txt"),
        files.item("from/b.txt", "to/b.txt"),
    ];
    let (report, _) = run(Job::Transfer(Kind::Copy, items), &[]);
    assert_eq!(texts(&report), ["gone.txt: it does not exist any more"]);
    assert_eq!(files.read("to/b.txt"), "b");
}

/// A pipe is not a normal file, and a thing that cannot be copied is easy to make with it.
#[cfg(unix)]
fn make_pipe(path: &Path) {
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
}

#[cfg(unix)]
#[test]
fn the_original_stays_when_something_failed() {
    let files = Files::new();
    files.write("from/a/one.txt", "one");
    files.write("from/a/two.txt", "two");
    make_pipe(&files.path("from/a/pipe"));
    let before = files.list("from/a");
    let (report, _) = run_across(vec![files.item("from/a", "to/a")], &[]);
    assert_eq!(
        texts(&report),
        [
            "pipe: it is not a normal file",
            "a: it stays in its old place, because not everything could be copied",
        ]
    );
    assert_eq!(files.list("from/a"), before);
    assert_eq!(files.read("from/a/one.txt"), "one");
    // The copy can be taken back.
    fine(&run(Job::Undo(report.changes), &[]).0);
    assert!(files.list("to").is_empty());
    assert_eq!(files.list("from/a"), before);
}

#[test]
fn the_original_stays_when_it_changes_after_the_copy() {
    let files = Files::new();
    files.write("from/a/one.txt", "one");
    files.write("from/a/two.txt", "two");
    let mut worker = Worker::new(unbounded().0, unbounded().1, Arc::default());
    worker.kind = Kind::Move;
    let (from, to) = (files.path("from/a"), files.path("to/a"));
    let meta = fs::symlink_metadata(&from).unwrap();
    let goal = Goal::New(to.clone());
    assert!(worker.copy_to(&from, &meta, goal, &to, 0, true).is_ok());
    files.write("from/a/two.txt", "two and more");
    let copied = std::mem::take(&mut worker.copied);
    assert!(matches!(worker.remove_originals(&copied), Left::Everything));
    assert_eq!(files.list("from/a"), ["one.txt", "two.txt"]);

    // A new file is not removed either, and the rest is.
    files.write("from/a/two.txt", "two");
    worker.copied.clear();
    let (to, meta) = (files.path("to/b"), fs::symlink_metadata(&from).unwrap());
    let goal = Goal::New(to.clone());
    assert!(worker.copy_to(&from, &meta, goal, &to, 0, true).is_ok());
    files.write("from/a/three.txt", "three");
    let copied = std::mem::take(&mut worker.copied);
    assert!(matches!(worker.remove_originals(&copied), Left::Some));
    assert_eq!(files.list("from/a"), ["three.txt"]);
}

#[test]
fn cancel_removes_what_is_unfinished() {
    for kind in [Kind::Copy, Kind::Move] {
        let files = Files::new();
        files.write("from/a.txt", "a");
        // A conflict inside the folder is where the test cancels.
        files.write("from/b/1.txt", "1");
        files.write("from/b/2.txt", "2");
        let (send, events) = unbounded();
        let stop = Arc::<AtomicBool>::default();
        let mut worker = Worker::new(send, unbounded().1, stop.clone());
        worker.always_copy = true;
        worker.kind = kind;
        let item = |name: &str| files.item(&format!("from/{name}"), &format!("to/{name}"));
        let mut needs = HashMap::new();
        for name in ["a.txt", "b"] {
            let mut item = item(name);
            assert!(worker.prepare(&mut item, &mut needs).is_ok());
        }
        worker.counted = true;
        assert!(worker.copy_item(&item("a.txt")).is_ok());
        worker.start_item();
        let (from, to) = (files.path("from/b"), files.path("to/b"));
        let meta = fs::symlink_metadata(&from).unwrap();
        fs::create_dir(&to).unwrap();
        worker.copied(&from, &to, &meta, true, false);
        let one = worker.copy_one(&from.join("1.txt"), &to.join("1.txt"), 1, false);
        assert!(one.is_ok() && files.has("to/b/1.txt"));
        stop.store(true, Ordering::Relaxed);
        let two = worker.copy_one(&from.join("2.txt"), &to.join("2.txt"), 1, false);
        assert!(matches!(two, Err(Fail::Stopped)));
        worker.remove_copies();
        assert_eq!(files.list("to"), ["a.txt"]);
        assert_eq!(files.list("from"), ["a.txt", "b", "b/1.txt", "b/2.txt"]);
        drop(events);
    }
}

#[test]
fn cancel_works_while_it_runs() {
    let files = Files::new();
    let size = 64 * 1024 * 1024;
    let big = File::create(files.path("from/big")).unwrap();
    big.set_len(size).unwrap();
    let handle = start(Job::Transfer(
        Kind::Copy,
        vec![files.item("from/big", "to/big")],
    ))
    .unwrap();
    handle.cancel();
    let report = loop {
        if let Event::Done(report) = handle.events.recv_blocking().unwrap() {
            break report;
        }
    };
    // The copy can win the race, but it is never half.
    if report.cancelled {
        assert!(files.list("to").is_empty());
    } else {
        assert_eq!(fs::metadata(files.path("to/big")).unwrap().len(), size);
    }
}

#[test]
fn no_temporary_files_are_left() {
    let files = Files::new();
    files.write("from/a.txt", "a");
    let mut worker = Worker::new(unbounded().0, unbounded().1, Arc::default());
    let from = files.path("from/a.txt");
    let meta = fs::symlink_metadata(&from).unwrap();
    // Someone else took the name after it was checked.
    let target = files.write("to/a.txt", "theirs");
    let result = worker.copy_file(&from, &meta, &target, false);
    assert!(matches!(result, Err(Fail::Io(e)) if e.kind() == ErrorKind::AlreadyExists));
    assert_eq!(files.list("to"), ["a.txt"]);
    assert_eq!(files.read("to/a.txt"), "theirs");
}

#[test]
fn new_names_never_replace() {
    let files = Files::new();
    let a = files.write("from/a.txt", "a");
    let b = files.write("from/b.txt", "b");
    fs::create_dir(files.path("from/c")).unwrap();
    for name in ["b.txt", "c"] {
        let error = rename(&a, OsStr::new(name)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    }
    let error = rename_over_reserved(&a, &b).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    let error = rename(&files.path("from/c"), OsStr::new("a.txt")).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    assert_eq!(
        (files.read("from/a.txt"), files.read("from/b.txt")),
        ("a".into(), "b".into())
    );
    assert_eq!(rename(&a, OsStr::new("d")).unwrap(), files.path("from/d"));
    rename(&files.path("from/c"), OsStr::new("e")).unwrap();
    rename_over_reserved(&b, &files.path("from/f")).unwrap();
    assert_eq!(files.list("from"), ["d", "e", "f"]);
    assert_eq!(files.read("from/f"), "b");
    // A failed rename leaves no empty file behind.
    rename_over_reserved(&files.path("from/gone"), &files.path("from/g")).unwrap_err();
    assert_eq!(files.list("from"), ["d", "e", "f"]);
}

#[test]
fn creates_new_files_with_free_names() {
    let files = Files::new();
    let dir = files.path("to");
    let names: Vec<_> = (0..2)
        .map(|_| name_of(&create(&dir, "New.txt", Some(b"x")).unwrap()))
        .collect();
    assert_eq!(names, ["New.txt", "New (2).txt"]);
    let folder = create(&dir, "New.txt", None).unwrap();
    assert_eq!(name_of(&folder), "New.txt (2)");
    assert!(folder.is_dir());
}

#[test]
fn checks_names() {
    for bad in ["", "  ", ".", "..", "a/b", "a\0b", &"ü".repeat(128)] {
        assert!(name_problem(bad).is_some(), "{bad:?}");
    }
    for good in [".a", "a b", "…", "a:b", &"ü".repeat(127)] {
        assert!(cfg!(windows) || name_problem(good).is_none(), "{good:?}");
    }
}

#[test]
fn undo_only_when_nothing_changed() {
    let files = Files::new();
    let copy = |name: &str| {
        files.write(&format!("from/{name}/x.txt"), "x");
        let item = files.item(&format!("from/{name}"), &format!("to/{name}"));
        run(Job::Transfer(Kind::Copy, vec![item]), &[]).0.changes
    };
    // Work in the copy is not thrown away.
    let changes = copy("a");
    files.write("to/a/x.txt", "changed");
    let (report, _) = run(Job::Undo(changes), &[]);
    assert_eq!(
        texts(&report),
        ["a: it was changed since then. Nothing was changed."]
    );
    assert_eq!(files.read("to/a/x.txt"), "changed");
    let changes = copy("b");
    files.write("to/b/new.txt", "new");
    assert_eq!(run(Job::Undo(changes), &[]).0.problems.len(), 1);
    assert!(files.has("to/b/new.txt"));

    // The old place is taken.
    let (moved, _) = run(
        Job::Transfer(Kind::Move, vec![files.item("from/a", "to/c")]),
        &[],
    );
    files.write("from/a", "someone else");
    let (report, _) = run(Job::Undo(moved.changes), &[]);
    assert_eq!(report.problems.len(), 1);
    assert_eq!(files.read("from/a"), "someone else");
    assert!(files.has("to/c/x.txt"));
}

#[test]
fn trash_and_back() {
    let files = Files::new();
    let paths = vec![files.write("from/a.txt", "a"), files.path("from/gone")];
    let (report, _) = run(Job::Trash(paths), &[]);
    assert_eq!(report.problems.len(), 1);
    assert!(!files.has("from/a.txt"));
    let changes = report.changes.clone();
    files.write("from/a.txt", "new one");
    assert_eq!(run(Job::Undo(changes), &[]).0.problems.len(), 1);
    assert_eq!(files.read("from/a.txt"), "new one");
    fs::remove_file(files.path("from/a.txt")).unwrap();
    fine(&run(Job::Undo(report.changes), &[]).0);
    assert_eq!(files.read("from/a.txt"), "a");
}

#[test]
fn home_stays() {
    let home = std::env::home_dir().unwrap();
    let files = Files::new();
    let item = Item {
        from: home.clone(),
        to: files.path("to/home"),
    };
    // Only `prepare` runs, so nothing could be moved even if the check was wrong.
    let mut worker = Worker::new(unbounded().0, unbounded().1, Arc::default());
    worker.kind = Kind::Move;
    let result = worker.prepare(&mut item.clone(), &mut HashMap::new());
    assert!(matches!(result, Err(Fail::Io(e)) if e.to_string().contains("home folder")));
    assert!(check_home(&home).is_err() && check_home(home.ancestors().last().unwrap()).is_err());
    assert!(check_home(&files.path("from")).is_ok());
}

/// With two real disks, if this computer has a second one in memory.
#[cfg(target_os = "linux")]
#[test]
fn moves_between_real_disks() {
    use std::os::unix::fs::MetadataExt;
    let files = Files::new();
    let other = Path::new("/dev/shm").join(files.0.file_name().unwrap());
    let is_other = |path: &Path| {
        let dev = |path: &Path| fs::metadata(path).map(|meta| meta.dev()).ok();
        dev(path).is_some() && dev(path) != dev(&files.0)
    };
    if !is_other(Path::new("/dev/shm")) || fs::create_dir(&other).is_err() {
        return;
    }
    let other = Files(other);
    files.write("from/a/one.txt", "one");
    let item = Item {
        from: files.path("from/a"),
        to: other.path("a"),
    };
    let (report, _) = run(Job::Transfer(Kind::Move, vec![item]), &[]);
    fine(&report);
    assert!(!files.has("from/a"));
    assert_eq!(other.read("a/one.txt"), "one");
    fine(&run(Job::Undo(report.changes), &[]).0);
    assert_eq!(files.read("from/a/one.txt"), "one");
    assert!(!other.has("a"));
}

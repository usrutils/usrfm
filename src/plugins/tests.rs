// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Manifests, and programs that behave badly. The programs are written for a Unix shell.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A folder that is removed at the end.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("usrfm-plugins-{}-{count}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A loop in the shell. `$n` is the id of the request, and `answers` are cases for `$line`.
pub fn shell(answers: &str) -> String {
    format!(
        r#"n=0
while read -r line; do
  n=$((n+1))
  case "$line" in
    *'"method":"hello"'*) echo "{{\"id\":$n,\"result\":{{\"protocol\":1}}}}" ;;
    {answers}
  esac
done
"#
    )
}

fn parse(text: &str) -> Result<Plugin, String> {
    manifest::parse("test", Path::new("/p/test"), text)
}

#[test]
fn reads_a_manifest() {
    let plugin = parse(
        r#"
name = "Test"
command = ["python3", "main.py"]
[[actions]]
id = "go"
name = "Go"
icon = "check"
show_for = "files"
extensions = [".PNG", "jpg"]
key = "ctrl-alt-g"
[[columns]]
id = "size"
title = "Real size"
width = 9000
align = "right"
sort = "number"
cache = false
[[previews]]
extensions = ["gz"]
[[places]]
id = "later"
"#,
    )
    .unwrap();
    assert_eq!(plugin.actions[0].extensions, ["png", "jpg"]);
    let column = plugin.columns[0];
    assert_eq!(
        (column.column.key(), column.title),
        ("test/size", "Real size")
    );
    assert_eq!(
        (column.column.plugin(), column.column.id()),
        ("test", "size")
    );
    assert_eq!(column.width, 600.);
    assert!(column.is_right && column.by_number && !column.cache);
    assert!(!plugin.previews[0].replace);
}

#[test]
fn says_what_is_wrong_with_a_manifest() {
    let start = "name = \"T\"\ncommand = [\"x\"]\n";
    let wrong = |more: &str| parse(&format!("{start}{more}")).unwrap_err();
    assert!(parse("name = \"T\"").unwrap_err().contains("command"));
    assert!(
        parse("name = \"T\"\ncommand = []")
            .unwrap_err()
            .contains("empty")
    );
    let text = wrong("colour = 1");
    assert!(text.contains("line 3: unknown field"), "{text}");
    assert!(wrong("homepage = \"file:///etc\"").contains("https"));
    let action = "[[actions]]\nid = \"a\"\nname = \"A\"\n";
    assert!(wrong(&format!("{action}{action}")).contains("two actions"));
    assert!(wrong(&format!("{action}icon = \"nope\"")).contains("unknown icon"));
    assert!(wrong(&format!("{action}key = \"ctrl-\"")).contains("not a key"));
    assert!(wrong("[[actions]]\nid = \"a/b\"\nname = \"A\"").contains("the id"));
    assert!(wrong("[[columns]]\nid = \"a\"\ntitle = \"\"").contains("empty"));
    assert!(wrong("[[previews]]\nextensions = []").contains("no extensions"));
}

#[test]
fn finds_folders() {
    let dir = Dir::new();
    assert_eq!(manifest::find(&dir.0.join("nope")).unwrap(), []);
    for name in ["b", "A", "bad name", ".hidden", "empty"] {
        fs::create_dir(dir.0.join(name)).unwrap();
        if name != "empty" {
            let text = "name = \"T\"\ncommand = [\"x\"]";
            fs::write(dir.0.join(name).join("plugin.toml"), text).unwrap();
        }
    }
    fs::write(dir.0.join("file"), "").unwrap();
    let found = manifest::find(&dir.0).unwrap();
    let ids: Vec<_> = found.iter().map(|f| (&*f.id, f.plugin.is_ok())).collect();
    assert_eq!(
        ids,
        [
            ("A", true),
            ("b", true),
            ("bad name", false),
            ("empty", false)
        ]
    );
}

#[test]
fn the_examples_fit() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let found = manifest::find(&dir).unwrap();
    assert_eq!(found.len(), 2);
    for found in found {
        found.plugin.unwrap();
    }
}

#[test]
fn values_are_kept_and_sorted() {
    let mut info = ColumnInfo {
        column: PluginColumn::new("test/a"),
        title: "A",
        width: 100.,
        is_right: false,
        by_number: true,
        cache: true,
    };
    let mut values = Values::default();
    let round = values.next_round();
    let (a, b, c) = (Path::new("/a"), Path::new("/b"), Path::new("/c"));
    let answer = serde_json::json!({"values": [
        {"text": "2 kB", "sort": 2000}, "10", null
    ]});
    let answers = read_values(answer, 3).unwrap();
    let asked = [a, b, c].map(|path| (path.to_path_buf(), None)).to_vec();
    values.store(&info, asked.clone(), Some(answers), round);
    assert_eq!(values.text(info.column, a), "2 kB");
    use std::cmp::Ordering::*;
    assert_eq!(values.compare(info.column, a, b), Greater);
    assert_eq!(values.compare(info.column, c, b), Less);

    let next = values.next_round();
    assert!(!values.is_missing(&info, a, None, next));
    assert!(values.is_missing(&info, a, Some(SystemTime::UNIX_EPOCH), next));
    info.cache = false;
    assert!(values.is_missing(&info, a, None, next));
    // After a failure the old text stays, and is asked again in the next round.
    info.cache = true;
    values.store(&info, asked, None, next);
    assert_eq!(values.text(info.column, a), "2 kB");
    assert!(!values.is_missing(&info, a, None, next));
    let next = values.next_round();
    assert!(values.is_missing(&info, a, None, next));

    assert!(read_values(serde_json::json!({"values": ["1"]}), 2).is_err());
    assert!(read_values(serde_json::json!({"value": []}), 0).is_err());
    assert!(read_values(Value::Null, 0).is_err());
}

#[test]
fn reads_wishes() {
    assert_eq!(
        read_answer::<Wishes>(Value::Null).unwrap(),
        Wishes::default()
    );
    let ask = serde_json::json!({"ask": {"text": "Name?"}, "refresh": true});
    let wishes: Wishes = read_answer(ask).unwrap();
    assert!(wishes.refresh && wishes.ask.unwrap().choices.is_empty());
    assert!(read_answer::<Wishes>(serde_json::json!({"mesage": "a"})).is_err());
}

#[cfg(unix)]
mod programs {
    use super::*;

    struct Test {
        dir: Dir,
        jobs: mpsc::Sender<Job>,
        handle: Handle,
        log: Log,
    }

    fn limits() -> Limits {
        Limits {
            start: Duration::from_secs(5),
            message: 100_000,
            ..Limits::default()
        }
    }

    fn start_with(command: &[&str], script: &str, limits: Limits) -> Test {
        let dir = Dir::new();
        fs::write(dir.0.join("main.sh"), script).unwrap();
        let (jobs, work) = mpsc::channel();
        let (handle, log) = (Handle::default(), Log::new(channel::bounded(1).0));
        let command: Vec<String> = command.iter().map(|part| part.to_string()).collect();
        let (path, ends, writes) = (dir.0.clone(), handle.clone(), log.clone());
        std::thread::spawn(move || {
            program::work(&command, &path, &work, &ends, &writes, &limits);
        });
        Test {
            dir,
            jobs,
            handle,
            log,
        }
    }

    fn start(script: &str) -> Test {
        start_with(&["sh", "main.sh"], script, limits())
    }

    impl Test {
        fn send(&self, params: Value, limit: Duration) -> Receiver<Answer> {
            let (answer, answers) = channel::bounded(1);
            let job = Job {
                method: "action",
                params,
                limit,
                answer,
            };
            self.jobs.send(job).unwrap();
            answers
        }

        fn ask(&self) -> Answer {
            let answer = self.send(Value::Null, Duration::from_millis(1500));
            answer.recv_blocking().unwrap()
        }

        fn failure(&self) -> String {
            match self.ask() {
                Err(Problem::Failed(text)) => text,
                other => panic!("{other:?}"),
            }
        }
    }

    /// Gone, and not left as a zombie.
    fn is_gone(pid: u32) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            let mut ps = std::process::Command::new("ps");
            let ps = ps.args(["-o", "stat=", "-p", &pid.to_string()]).output();
            if ps.unwrap().stdout.is_empty() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn answers_and_stays() {
        let test = start(&shell(r#"*) echo "{\"id\":$n,\"result\":$$}" ;;"#));
        let first = test.ask().unwrap();
        assert_eq!(test.ask().unwrap(), first);
        let pid = test.handle.pid().unwrap();
        assert_eq!(first, pid);
        test.handle.stop();
        assert!(is_gone(pid));
        assert!(!test.handle.is_running());
        // Starts again when it is needed.
        assert_ne!(test.ask().unwrap(), first);
        let pid = test.handle.pid().unwrap();
        drop(test);
        assert!(is_gone(pid));
    }

    #[test]
    fn errors_do_not_end_it() {
        let test = start(&shell(r#"*) echo "{\"id\":$n,\"error\":\"no $n\"}" ;;"#));
        assert_eq!(test.ask(), Err(Problem::Refused("no 2".into())));
        assert_eq!(test.ask(), Err(Problem::Refused("no 3".into())));
    }

    #[test]
    fn a_line_can_come_in_parts() {
        let test = start(&shell(
            r#"*) printf '{"id":%s,' $n; sleep 0.1; printf '"result":'; sleep 0.1; echo '"ü"}' ;;"#,
        ));
        assert_eq!(test.ask().unwrap(), "ü");
    }

    #[test]
    fn bad_output_is_a_failure() {
        for (answer, expected) in [
            ("echo 'Traceback: oh no'", "not an answer: Traceback: oh no"),
            ("echo '[1]'", "not an answer"),
            (r#"echo '{"id":9}'"#, "answered request 9 instead of 2"),
            ("printf '\\377\\376\\n'", "not an answer"),
            // Without the end of the line, it is not complete.
            (
                r#"printf '{"id":2}'; exit 0"#,
                "ended without an answer (exit code 0)",
            ),
            ("exit 3", "exit code 3"),
            ("kill -9 $$", "ended without an answer"),
            ("exec 1>&-; sleep 100", "ended without an answer"),
            ("sleep 100", "did not answer “action” in 1.5 seconds"),
            (
                "head -c 200000 /dev/zero | tr '\\0' a; sleep 100",
                "longer than 100",
            ),
        ] {
            let test = start(&shell(&format!("*) {answer} ;;")));
            let failure = test.failure();
            assert!(failure.contains(expected), "{answer}: {failure}");
            assert!(!test.handle.is_running());
        }
    }

    #[test]
    fn a_flood_does_not_fill_the_memory() {
        let test = start(&shell("*) yes ;;"));
        assert!(test.failure().contains("not an answer: y"));
        assert!(!test.handle.is_running());
    }

    #[test]
    fn reads_only_what_was_asked() {
        let twice = r#"*) echo "{\"id\":$n}"; echo extra ;;"#;
        let test = start(&shell(twice));
        assert_eq!(test.ask(), Ok(Value::Null));
        std::thread::sleep(Duration::from_millis(100));
        assert!(test.failure().contains("without being asked: extra"));
        // One that ended after its answer is just started again.
        let test = start(&shell(r#"*) echo "{\"id\":$n}"; exit 0 ;;"#));
        for _ in 0..3 {
            assert_eq!(test.ask(), Ok(Value::Null));
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn a_program_that_never_reads_is_ended() {
        let hello = r#"read -r line; echo '{"id":1,"result":{"protocol":1}}'; sleep 100"#;
        let test = start(hello);
        // More than fits into a pipe.
        let large = Value::String("a".repeat(5_000_000));
        let answer = test.send(large, Duration::from_millis(500));
        let answer = answer.recv_blocking().unwrap();
        assert!(matches!(answer, Err(Problem::Failed(_))), "{answer:?}");
        assert!(!test.handle.is_running());
    }

    #[test]
    fn hopeless_starts() {
        let hopeless = |test: Test| match test.ask() {
            Err(Problem::Hopeless(text)) => text,
            other => panic!("{other:?}"),
        };
        let missing = start_with(&["usrfm-no-such-program"], "", limits());
        assert!(hopeless(missing).contains("it is not installed"));
        let missing = start_with(&["./other.sh"], "", limits());
        assert!(hopeless(missing).contains("the file is missing"));
        let test = start_with(&["./main.sh"], "#!/bin/sh\n", limits());
        assert!(hopeless(test).contains("chmod +x"));
        let test = start_with(&["./main.sh"], "#!/no/such/shell\n", limits());
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(test.dir.0.join("main.sh"), mode).unwrap();
        assert!(hopeless(test).contains("first line is not installed"));
        let test = start(r#"read -r line; echo '{"id":1,"result":{"protocol":7}}'; read -r line"#);
        assert!(hopeless(test).contains("version 7"));
        let test = start(r#"read -r line; echo '{"id":1}'; read -r line"#);
        assert!(hopeless(test).contains("did not name"));
    }

    #[test]
    fn ends_everything_it_started() {
        let test = start(&shell(
            r#"*) sleep 1000 & echo "{\"id\":$n,\"result\":$!}"; wait ;;"#,
        ));
        let child = test.ask().unwrap().as_u64().unwrap() as u32;
        let pid = test.handle.pid().unwrap();
        test.handle.close();
        assert!(is_gone(pid) && is_gone(child));
        // Closed for good.
        assert_eq!(test.ask(), Err(Problem::Stopped));
    }

    #[test]
    fn stops_in_the_middle() {
        let test = start(&shell("*) sleep 1000 ;;"));
        let answer = test.send(Value::Null, Duration::from_secs(60));
        while !test.handle.is_running() {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(200));
        test.handle.stop();
        assert_eq!(answer.recv_blocking().unwrap(), Err(Problem::Stopped));
    }

    #[test]
    fn ends_when_there_is_nothing_to_do() {
        let limits = Limits {
            idle: Duration::from_millis(200),
            ..limits()
        };
        let script = shell(r#"*) echo "{\"id\":$n,\"result\":$$}" ;;"#) + "echo bye >&2\n";
        let test = start_with(&["sh", "main.sh"], &script, limits);
        let pid = test.ask().unwrap().as_u64().unwrap() as u32;
        assert!(is_gone(pid));
        // Its input was closed first, so it could end by itself.
        let log = test.log.last(9);
        assert!(log.contains(&"bye".to_string()), "{log:?}");
        assert_ne!(test.ask().unwrap(), pid);
    }

    #[test]
    fn keeps_the_end_of_the_log() {
        let test = start(&shell(r#"*) seq 1 5000 >&2; echo "{\"id\":$n}" ;;"#));
        test.ask().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while test.log.last(1) != ["5000"] && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(test.log.last(1), ["5000"]);
        assert_eq!(test.log.last(1000).len(), 200);
    }
}

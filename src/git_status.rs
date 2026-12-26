// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The Git state of files, from the `git` program.
//!
//! The column asks in every folder someone opens, also in downloaded ones. The settings of a
//! repository can name programs for Git to run, so everything of that kind is switched off.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use smol::process::{Command, Stdio};

const LIMIT: Duration = Duration::from_secs(10);

/// Git is missing, or took too long.
#[derive(Debug, PartialEq)]
pub struct Failed;

/// The state of everything in one folder that is not as in the last commit.
#[derive(Default)]
struct States {
    names: HashMap<OsString, &'static str>,
    /// When the folder itself is new or ignored.
    all: Option<&'static str>,
}

/// One state for each path, in the same order. Dropping this ends `git`.
pub async fn read(paths: Vec<PathBuf>) -> Result<Vec<Option<&'static str>>, Failed> {
    let mut folders: HashMap<PathBuf, States> = HashMap::new();
    let mut states = Vec::new();
    for path in &paths {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            states.push(None);
            continue;
        };
        if !folders.contains_key(dir) {
            folders.insert(dir.into(), read_folder(dir).await?);
        }
        let folder = &folders[dir];
        let state = folder.names.get(name).copied().or(folder.all);
        states.push(state.filter(|_| name != ".git"));
    }
    Ok(states)
}

async fn read_folder(dir: &Path) -> Result<States, Failed> {
    // Not in a repository.
    let Some(prefix) = git(dir, &[], &["rev-parse", "--show-prefix"]).await? else {
        return Ok(States::default());
    };
    let find = [
        "config",
        "--includes",
        "--show-scope",
        "--name-only",
        "-z",
        "--get-regexp",
        r"^filter\..*\.(clean|process|required)$",
    ];
    let filters = git(dir, &[], &find).await?.unwrap_or_default();
    let args = [
        "status",
        "--porcelain",
        "-z",
        "--ignored",
        "--ignore-submodules=dirty",
        "--",
        ".",
    ];
    let listing = git(dir, &without(&filters), &args).await?;
    let prefix = prefix.strip_suffix(b"\n").unwrap_or(&prefix);
    Ok(parse(&listing.unwrap_or_default(), prefix))
}

/// Settings against the filters that the repository itself brings. Those of the user stay, for
/// example the one of Git LFS.
fn without(filters: &[u8]) -> Vec<OsString> {
    let mut parts = filters.split(|&byte| byte == 0);
    let mut settings = Vec::new();
    while let (Some(scope), Some(name)) = (parts.next(), parts.next()) {
        if matches!(scope, b"local" | b"worktree") {
            let mut setting = os_string(name);
            // `required` is a yes or no. The others are programs.
            setting.push(if name.ends_with(b".required") {
                "=false"
            } else {
                "="
            });
            settings.extend(["-c".into(), setting]);
        }
    }
    settings
}

/// None when Git says no.
async fn git(dir: &Path, settings: &[OsString], args: &[&str]) -> Result<Option<Vec<u8>>, Failed> {
    let mut command = Command::new("git");
    command
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .args(settings)
        .arg("-C")
        .arg(dir)
        .args(args)
        // Never downloads what is missing in a partial clone.
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        smol::process::windows::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    let work = async { command.output().await.map_err(|_| Failed) };
    let limit = async {
        smol::Timer::after(LIMIT).await;
        Err(Failed)
    };
    let output = smol::future::or(work, limit).await?;
    Ok(output.status.success().then_some(output.stdout))
}

/// `prefix` is the folder as seen from the top of the repository, with a slash at the end.
fn parse(listing: &[u8], prefix: &[u8]) -> States {
    let mut states = States::default();
    let mut parts = listing.split(|&byte| byte == 0);
    while let Some(part) = parts.next() {
        let [index, files, b' ', path @ ..] = part else {
            continue;
        };
        if matches!(index, b'R' | b'C') {
            // The old name.
            parts.next();
        }
        let state = match (index, files) {
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => "Conflict",
            (b'?', _) => "New",
            (b'!', _) => "Ignored",
            (_, b'D') => "Deleted",
            (_, b' ') => "Staged",
            (b'A', _) | (_, b'A') => "Added",
            _ => "Modified",
        };
        if prefix.starts_with(path) {
            states.all = Some(state);
            continue;
        }
        let Some(rest) = path.strip_prefix(prefix) else {
            continue;
        };
        match rest.iter().position(|&byte| byte == b'/') {
            // Only something inside of this folder is different.
            Some(end) if end + 1 < rest.len() => {
                if state != "Ignored" {
                    states.names.insert(os_string(&rest[..end]), "Changed");
                }
            }
            end => {
                let name = os_string(&rest[..end.unwrap_or(rest.len())]);
                states.names.entry(name).or_insert(state);
            }
        }
    }
    states
}

#[cfg(unix)]
fn os_string(bytes: &[u8]) -> OsString {
    <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes).into()
}

#[cfg(not(unix))]
fn os_string(bytes: &[u8]) -> OsString {
    String::from_utf8_lossy(bytes).into_owned().into()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    struct Repository(PathBuf);

    impl Drop for Repository {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Repository {
        fn git(&self, args: &[&str]) {
            let mut command = std::process::Command::new("git");
            let own = ["-c", "user.name=t", "-c", "user.email=t@example.org"];
            let command = command.arg("-C").arg(&self.0).args(own).args(args);
            let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
            let command = command.env("GIT_CONFIG_GLOBAL", nothing);
            let output = command.output().unwrap();
            assert!(output.status.success(), "{output:?}");
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn states(&self, names: &[&str]) -> Vec<Option<&'static str>> {
            let paths = names.iter().map(|name| self.0.join(name)).collect();
            smol::block_on(read(paths)).unwrap()
        }
    }

    /// None without Git on this computer.
    fn repository() -> Option<Repository> {
        std::process::Command::new("git")
            .arg("version")
            .output()
            .ok()?;
        let name = format!("usrfm-git-{}", uuid::Uuid::now_v7());
        let repository = Repository(std::env::temp_dir().join(name));
        fs::create_dir_all(&repository.0).unwrap();
        repository.git(&["init", "-q"]);
        for name in ["same", "changed", "staged", "sub/deep/file", "old"] {
            repository.write(name, name);
        }
        repository.write(".gitignore", "ignored\nbuild/\n");
        repository.git(&["add", "."]);
        repository.git(&["commit", "-qm", "all"]);
        Some(repository)
    }

    #[test]
    fn reads_every_state() {
        let Some(repository) = repository() else {
            return;
        };
        for name in [
            "changed",
            "staged",
            "ignored",
            "build/a",
            "ü new",
            "more/a/b",
            "sub/deep/file",
        ] {
            repository.write(name, "something else");
        }
        repository.git(&["add", "staged"]);
        repository.git(&["mv", "old", "moved"]);
        let names = [
            "same", "changed", "staged", "ignored", "build", "ü new", "more", "sub", "moved",
            ".git",
        ];
        let expected = [
            None,
            Some("Modified"),
            Some("Staged"),
            Some("Ignored"),
            Some("Ignored"),
            Some("New"),
            Some("New"),
            Some("Changed"),
            Some("Staged"),
            None,
        ];
        assert_eq!(repository.states(&names), expected);
        let names = ["sub/deep", "sub/deep/file", "more/a", "more/a/b", "build/a"];
        let expected = ["Changed", "Modified", "New", "New", "Ignored"].map(Some);
        assert_eq!(repository.states(&names), expected);
    }

    #[test]
    fn a_folder_without_git_has_nothing() {
        let dir = std::env::temp_dir().join("no-such-folder");
        assert_eq!(smol::block_on(read(vec![dir.join("a")])), Ok(vec![None]));
    }

    /// A downloaded folder can have any settings in its `.git/config`.
    #[cfg(unix)]
    #[test]
    fn never_runs_programs_of_the_repository() {
        let Some(repository) = repository() else {
            return;
        };
        let mark = repository.0.join("ran");
        let run = format!("touch '{}'; cat", mark.display());
        repository.write(".gitattributes", "* filter=bad\n");
        for name in ["filter.bad.clean", "filter.bad.process", "core.fsmonitor"] {
            repository.git(&["config", name, &run]);
        }
        repository.git(&["config", "filter.bad.required", "true"]);
        // As long as before, so Git has to look at the content.
        repository.write("changed", "CHANGED");
        assert_eq!(
            repository.states(&["changed", "same"]),
            [Some("Modified"), None]
        );
        assert!(!mark.exists());
    }
}

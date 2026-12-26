// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Moves finished files to their place, without replacing anything by accident.

use std::ffi::OsStr;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use super::names::{file_name, numbered, shown};
use super::{Answer, Choice, Facts, Link, Question, Stop};

/// A hidden folder beside the target. Removed at the end, whatever happens.
pub struct Staging {
    root: PathBuf,
    /// Folders that were made for the target. They go again if nothing was put there.
    made: Vec<PathBuf>,
}

impl Staging {
    pub fn new(target: &Path) -> Result<Self, Stop> {
        let failed = |error: io::Error| Stop::io(format!("write to {}", target.display()), &error);
        let mut staging = Self {
            root: PathBuf::new(),
            made: Vec::new(),
        };
        let missing: Vec<_> = target
            .ancestors()
            .take_while(|dir| fs::symlink_metadata(dir).is_err())
            .map(Path::to_path_buf)
            .collect();
        for dir in missing.into_iter().rev().filter(|dir| dir != Path::new("")) {
            fs::create_dir(&dir).map_err(failed)?;
            staging.made.push(dir);
        }
        let root = target.join(hidden_name());
        create_private(&root).map_err(failed)?;
        staging.root = root;
        fs::create_dir(staging.files()).map_err(failed)?;
        fs::create_dir(staging.old()).map_err(failed)?;
        Ok(staging)
    }

    /// Here the archive is unpacked.
    pub fn files(&self) -> PathBuf {
        self.root.join("files")
    }

    /// Here replaced files wait until everything is in place.
    fn old(&self) -> PathBuf {
        self.root.join("old")
    }

    /// Starts again with an empty folder.
    pub fn clear(&self) -> Result<(), Stop> {
        fs::remove_dir_all(self.files())
            .and_then(|()| fs::create_dir(self.files()))
            .map_err(|error| Stop::io("clean up", &error))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.root.as_os_str().is_empty()
            && let Err(error) = fs::remove_dir_all(&self.root)
        {
            eprintln!("usrfm: cannot remove {}: {error}", self.root.display());
        }
        // Only works for empty folders.
        for dir in self.made.iter().rev() {
            fs::remove_dir(dir).ok();
        }
    }
}

/// Nobody else looks at files that are not finished.
fn create_private(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// For unfinished files. Nobody else has this name.
pub fn hidden_name() -> String {
    format!(".usrfm-{}.part", uuid::Uuid::now_v7().simple())
}

/// One thing to move. `old` is what must go away first.
pub struct Step {
    from: PathBuf,
    to: PathBuf,
    replace: bool,
}

pub struct Plan {
    pub steps: Vec<Step>,
    /// New files and folders at the top.
    pub made: Vec<PathBuf>,
    pub skipped: Vec<String>,
}

/// The first free name, like "photos (2)".
pub fn free_name(dir: &Path, name: &str, is_dir: bool, taken: impl Fn(&Path) -> bool) -> PathBuf {
    (1..)
        .map(|n| dir.join(numbered(name, n, is_dir)))
        .find(|path| fs::symlink_metadata(path).is_err() && !taken(path))
        .expect("endless")
}

/// Decides for everything in `from` where it goes in `to`, and asks about conflicts. Nothing
/// is moved yet, so this can still be cancelled. Folders that exist on both sides are merged.
/// `for_all` is the answer for all further conflicts.
pub fn plan(
    from: &Path,
    to: &Path,
    for_all: &mut Option<Choice>,
    link: &Link,
) -> Result<Plan, Stop> {
    let mut plan = Plan {
        steps: Vec::new(),
        made: Vec::new(),
        skipped: Vec::new(),
    };
    add(&mut plan, from, to, true, for_all, link)?;
    Ok(plan)
}

fn add(
    plan: &mut Plan,
    from: &Path,
    to: &Path,
    top: bool,
    for_all: &mut Option<Choice>,
    link: &Link,
) -> Result<(), Stop> {
    let failed = |error: io::Error| Stop::io(format!("read {}", from.display()), &error);
    let entries: io::Result<Vec<_>> = fs::read_dir(from)
        .map_err(failed)?
        .map(|entry| Ok(entry?.file_name()))
        .collect();
    let mut names = entries.map_err(failed)?;
    names.sort();
    for name in &names {
        link.check()?;
        let source = from.join(name);
        let new = fs::symlink_metadata(&source).map_err(failed)?;
        let mut dest = to.join(name);
        let mut replace = false;
        if let Ok(old) = fs::symlink_metadata(&dest) {
            // A link to a folder is not followed: its content is somewhere else.
            if old.is_dir() && new.is_dir() {
                add(plan, &source, &dest, false, for_all, link)?;
                if top {
                    plan.made.push(dest);
                }
                continue;
            }
            match ask(name, to, &old, &new, for_all, link)? {
                Choice::Skip => {
                    plan.skipped.push(shown(&name.to_string_lossy()));
                    continue;
                }
                Choice::Replace => replace = true,
                Choice::KeepBoth => {
                    let taken = |path: &Path| {
                        plan.steps.iter().any(|step| step.to == path)
                            || path
                                .file_name()
                                .is_some_and(|name| names.iter().any(|n| n == name))
                    };
                    dest = free_name(to, &name.to_string_lossy(), new.is_dir(), taken);
                }
            }
        }
        if top {
            plan.made.push(dest.clone());
        }
        plan.steps.push(Step {
            from: source,
            to: dest,
            replace,
        });
    }
    Ok(())
}

fn ask(
    name: &OsStr,
    folder: &Path,
    old: &Metadata,
    new: &Metadata,
    for_all: &mut Option<Choice>,
    link: &Link,
) -> Result<Choice, Stop> {
    let can_replace = !old.is_dir() && !new.is_dir();
    if let Some(choice) = *for_all
        && (can_replace || choice != Choice::Replace)
    {
        return Ok(choice);
    }
    let facts = |data: &Metadata| Facts {
        size: data.len(),
        modified: data.modified().ok(),
    };
    let answer = link.ask(Question::Conflict {
        name: shown(&name.to_string_lossy()),
        folder: shown(&file_name(folder)),
        old: facts(old),
        new: facts(new),
        can_replace,
    })?;
    match answer {
        Answer::Conflict { choice, .. } if choice == Choice::Replace && !can_replace => {
            Ok(Choice::KeepBoth)
        }
        Answer::Conflict { choice, all } => {
            if all {
                *for_all = Some(choice);
            }
            Ok(choice)
        }
        _ => Err(Stop::Cancelled),
    }
}

/// Moves everything, or nothing: after a problem all finished steps are taken back.
pub fn commit(steps: &[Step], staging: &Staging) -> Result<(), Stop> {
    let mut done: Vec<(&Path, PathBuf)> = Vec::new();
    let mut result = Ok(());
    for (ix, step) in steps.iter().enumerate() {
        if step.replace {
            let old = staging.old().join(ix.to_string());
            result = move_new(&step.to, &old);
            if result.is_err() {
                break;
            }
            done.push((&step.to, old));
        }
        result = move_new(&step.from, &step.to);
        if result.is_err() {
            break;
        }
        done.push((&step.from, step.to.clone()));
    }
    result.map_err(|error| {
        for (from, to) in done.iter().rev() {
            if let Err(error) = move_new(to, from) {
                eprintln!("usrfm: cannot move {} back: {error}", to.display());
            }
        }
        Stop::io("move the files to their place", &error)
    })
}

/// Like `fs::rename`, but fails when something is there already.
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(from)?.is_dir() {
        // A rename only ever replaces an empty folder, which is this one. Windows replaces
        // no folder at all.
        if cfg!(unix) {
            fs::create_dir(to)?;
        }
        return fs::rename(from, to).inspect_err(|_| {
            if cfg!(unix) {
                fs::remove_dir(to).ok();
            }
        });
    }
    // Takes the name with an empty file first. Two programs cannot both get it.
    new_file(to)?;
    fs::rename(from, to).inspect_err(|_| {
        fs::remove_file(to).ok();
    })
}

pub fn new_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

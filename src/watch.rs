// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Reads the open folders again when something changes in them.
//!
//! Only the folders on screen are watched, not what is below them. Where the system cannot watch,
//! as on many network drives, the list still changes with F5.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use super::*;

/// Programs often write several times in a row.
const QUIET: Duration = Duration::from_millis(200);
/// Between two reads, so a folder that changes all the time costs little.
const PAUSE: Duration = Duration::from_millis(800);

type Shared = Arc<Mutex<Option<RecommendedWatcher>>>;

#[derive(Default)]
pub(super) struct Watch {
    /// None when the system cannot do it.
    watcher: Shared,
    watched: HashSet<PathBuf>,
    listener: Option<Task<()>>,
}

fn is_change(event: &notify::Result<Event>) -> bool {
    // Reading a folder also is an event. An error can mean that some events are lost.
    !matches!(event, Ok(event) if matches!(event.kind, EventKind::Access(_)))
}

/// Without the time it was last opened, which changes when something only looks at a file.
fn is_same(old: &Entry, new: &Entry) -> bool {
    let without = |entry: &Entry| Entry {
        opened: None,
        ..entry.clone()
    };
    old == new || without(old) == without(new)
}

impl Explorer {
    pub(super) fn start_watching(&mut self, cx: &mut Context<Self>) {
        // One is enough: it means that something is new.
        let (send, changes) = smol::channel::bounded(1);
        let watcher = notify::recommended_watcher(move |event| {
            if is_change(&event) {
                send.try_send(()).ok();
            }
        });
        let Ok(watcher) = watcher else { return };
        self.watch.watcher = Arc::new(Mutex::new(Some(watcher)));
        self.watch.listener = Some(cx.spawn(async move |this, cx| {
            while changes.recv().await.is_ok() {
                cx.background_executor().timer(QUIET).await;
                changes.try_recv().ok();
                // Rows must not move below the mouse or a text field.
                while this
                    .read_with(cx, |this, cx| this.is_in_use(cx))
                    .unwrap_or(false)
                {
                    cx.background_executor().timer(QUIET).await;
                }
                let read = this.update(cx, |this, cx| this.read_quietly(cx));
                let Ok(read) = read else { return };
                if let Some(read) = read {
                    read.await;
                }
                cx.background_executor().timer(PAUSE).await;
            }
        }));
    }

    pub(super) fn is_in_use(&self, cx: &gpui::App) -> bool {
        self.loading
            || self.press.is_some()
            || self.resizing.is_some()
            || self.menu.is_some()
            || self.is_renaming()
            || self.is_grabbed()
            // It stays there after the files went to another program.
            || (self.work.drag.is_some() && cx.has_active_drag())
    }

    /// Watches what is on screen, and nothing else.
    pub(super) fn watch_folders(&mut self, cx: &mut Context<Self>) {
        let expanded = self.expanded.keys().filter(|path| !is_address(path));
        let mut wanted: HashSet<PathBuf> = expanded.cloned().collect();
        wanted.extend(self.dir());
        if wanted == self.watch.watched {
            return;
        }
        let old: Vec<_> = self.watch.watched.difference(&wanted).cloned().collect();
        let new: Vec<_> = wanted.difference(&self.watch.watched).cloned().collect();
        self.watch.watched = wanted;
        let watcher = self.watch.watcher.clone();
        // A network drive can take its time.
        cx.background_spawn(async move {
            let mut watcher = watcher.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(watcher) = &mut *watcher else { return };
            // Errors: the folder is gone, or the system has no room for more watches.
            for dir in old {
                watcher.unwatch(&dir).ok();
            }
            for dir in new {
                watcher.watch(&dir, RecursiveMode::NonRecursive).ok();
            }
        })
        .detach();
    }

    /// Like `read_folder`, but nothing jumps, and nothing happens when all is as before.
    pub(super) fn read_quietly(&mut self, cx: &mut Context<Self>) -> Option<Task<()>> {
        let dir = self.dir().filter(|_| !self.loading)?;
        let read = self.read;
        let expanded: Vec<_> = self.expanded.keys().cloned().collect();
        let result = cx.background_spawn(async move {
            let entries = listing::read(&dir)?;
            let inside = expanded.into_iter();
            let inside = inside.filter_map(|path| Some((listing::read(&path).ok()?, path)));
            Ok::<_, std::io::Error>((entries, inside.collect::<Vec<_>>()))
        });
        Some(cx.spawn(async move |this, cx| {
            let result = result.await;
            this.update(cx, |this, cx| {
                // Another folder, or a complete read in the meantime.
                if this.read != read {
                    return;
                }
                match result {
                    Ok((entries, inside)) => this.take_changes(entries, inside, cx),
                    // Shows what is wrong, for example that the folder is gone.
                    Err(_) => this.read_folder(cx),
                }
            })
            .ok();
        }))
    }

    fn take_changes(
        &mut self,
        entries: Vec<Entry>,
        inside: Vec<(Vec<Entry>, PathBuf)>,
        cx: &mut Context<Self>,
    ) {
        let all_same = |old: &[Entry], new: &[Entry]| {
            old.len() == new.len() && old.iter().zip(new).all(|(old, new)| is_same(old, new))
        };
        let is_same_inside = |(new, path): &(Vec<Entry>, PathBuf)| {
            let old = self.expanded.get(path).cloned();
            old.is_some_and(|range| all_same(&self.entries[range], new))
        };
        if self.error.is_none()
            && all_same(&self.entries[..self.top], &entries)
            && inside.len() == self.expanded.len()
            && inside.iter().all(is_same_inside)
        {
            return;
        }
        let old: HashMap<_, _> = self
            .entries
            .iter()
            .map(|entry| (entry.path.clone(), entry.clone()))
            .collect();
        let selected: HashSet<_> = self.selected_paths().into_iter().collect();
        let path_at = |ix: Option<usize>| {
            let ix = *self.shown.get(ix?)?;
            Some(self.entries.get(ix)?.path.clone())
        };
        let (cursor, anchor) = (path_at(self.cursor), path_at(Some(self.anchor)));

        // Whatever was started for the old list does not fit any more.
        self.read += 1;
        self.error = None;
        self.is_locked = false;
        self.expanded.clear();
        self.found = None;
        self.top = entries.len();
        self.entries = entries;
        for (entries, path) in inside {
            self.add_children(path, entries);
        }
        for entry in &self.entries {
            if old.get(&entry.path).is_some_and(|old| !is_same(old, entry)) {
                self.facts.remove(&entry.path);
                self.sizes.remove(&entry.path);
                self.pictures.forget(&entry.path);
            }
        }
        self.selected.clear();
        self.filter();
        let row = |path: Option<PathBuf>| {
            let path = path?;
            let is_it = |ix: &usize| self.entries[*ix].path == path;
            self.shown.iter().position(is_it)
        };
        let (cursor, anchor) = (row(cursor), row(anchor));
        self.selected = (0..self.shown.len())
            .filter(|&ix| selected.contains(&self.entries[self.shown[ix]].path))
            .collect();
        self.cursor = cursor.or(self.selected.first().copied());
        self.anchor = anchor.or(self.cursor).unwrap_or(0);
        self.add_up_folders(true, cx);
        self.read_facts(cx);
        self.search_again(cx);
        self.watch_folders(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn hears_changes_but_not_reads() {
        let dir = std::env::temp_dir().join(format!("usrfm-watch-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let (send, changes) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |event| {
            if is_change(&event) {
                send.send(()).ok();
            }
        })
        .unwrap();
        watcher.watch(&dir, RecursiveMode::NonRecursive).unwrap();
        let hears = |time| changes.recv_timeout(Duration::from_millis(time)).is_ok();
        listing::read(&dir).unwrap();
        std::fs::read(dir.join("a.txt")).unwrap();
        std::fs::write(dir.join("sub/deep.txt"), "").unwrap();
        // macOS reports what happened shortly before, too.
        if cfg!(target_os = "linux") {
            assert!(!hears(300));
        }
        std::fs::write(dir.join("new.txt"), "").unwrap();
        assert!(hears(5000));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

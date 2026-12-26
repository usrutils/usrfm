// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Folders that are opened inside the details view, and facts that take longer to read.

use super::*;
use crate::settings::Column;

/// Facts that need a look into the folder or file.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Fact {
    pub(super) items: Option<usize>,
    pub(super) pixels: Option<(u32, u32)>,
}

impl Explorer {
    /// How deep a row is inside opened folders.
    pub(super) fn depth(&self, ix: usize) -> usize {
        self.depths.get(ix).copied().unwrap_or(0)
    }

    pub(super) fn is_expanded(&self, path: &Path) -> bool {
        self.expanded.contains_key(path)
    }

    /// Opens a folder in place, or closes it.
    pub(super) fn toggle_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.expanded.remove(&path).is_some() {
            self.watch_folders(cx);
            self.filter();
            cx.notify();
            return;
        }
        let read = self.read;
        let result = cx.background_spawn({
            let path = path.clone();
            async move {
                if is_address(&path) {
                    return smol::unblock(move || server_actions::read(&path)).await;
                }
                listing::read(&path)
            }
        });
        cx.spawn(async move |this, cx| {
            let result = result.await;
            this.update(cx, |this, cx| {
                // The list was read again in the meantime.
                if this.read != read || this.expanded.contains_key(&path) {
                    return;
                }
                match result {
                    Ok(entries) => {
                        this.add_children(path, entries);
                        this.watch_folders(cx);
                        this.filter();
                        this.add_up_folders(true, cx);
                        this.read_facts(cx);
                        cx.notify();
                    }
                    Err(error) => {
                        let name = path.file_name().unwrap_or(path.as_os_str());
                        let name = name.to_string_lossy();
                        this.report(format!("Cannot open {name}: {}", reason(&error)), cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn add_children(&mut self, path: PathBuf, entries: Vec<Entry>) {
        let start = self.entries.len();
        self.entries.extend(entries);
        self.expanded.insert(path, start..self.entries.len());
    }

    /// Right in the details view: open the folder, then go to its first entry.
    pub(super) fn step_in(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry().filter(|entry| entry.is_dir) else {
            return;
        };
        let path = entry.path.clone();
        if !self.is_expanded(&path) {
            return self.toggle_folder(path, cx);
        }
        let Some(ix) = self.cursor else { return };
        if ix + 1 < self.shown.len() && self.depth(ix + 1) > self.depth(ix) {
            self.select_only(ix + 1, cx);
        }
    }

    /// Left in the details view: close the folder, then go to the one around it.
    pub(super) fn step_out(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let path = entry.path.clone();
        if self.is_expanded(&path) {
            return self.toggle_folder(path, cx);
        }
        let Some(ix) = self.cursor else { return };
        let depth = self.depth(ix);
        if let Some(outer) = (0..ix).rev().find(|&outer| self.depth(outer) < depth) {
            self.select_only(outer, cx);
        }
    }

    /// Reads what the shown columns need and the list does not have yet.
    pub(super) fn read_facts(&mut self, cx: &mut Context<Self>) {
        let columns = &self.settings.columns;
        let wants = |column| columns.shown.contains(&column) || self.order.0 == column;
        let (items, pixels) = (wants(Column::Items), wants(Column::Dimensions));
        if self.view != View::Details || !(items || pixels) {
            return;
        }
        let missing = |entry: &&Entry| {
            if is_address(&entry.path) {
                return false;
            }
            let known = self.facts.get(&entry.path).copied().unwrap_or_default();
            if entry.is_dir {
                items && known.items.is_none()
            } else {
                pixels && known.pixels.is_none() && has_pixels(&entry.path)
            }
        };
        let entries = self.shown.iter().filter_map(|&ix| self.entries.get(ix));
        let wanted: Vec<_> = entries
            .filter(missing)
            .map(|entry| (entry.path.clone(), entry.is_dir))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let read = self.read;
        cx.spawn(async move |this, cx| {
            for part in wanted.chunks(64) {
                let part = part.to_vec();
                let facts = cx.background_spawn(async move {
                    let fact = |(path, is_dir): (PathBuf, bool)| {
                        let fact = Fact {
                            items: is_dir.then(|| listing::count(&path)).flatten(),
                            pixels: (!is_dir).then(|| read_pixels(&path)).flatten(),
                        };
                        (path, fact)
                    };
                    part.into_iter().map(fact).collect::<Vec<_>>()
                });
                let facts = facts.await;
                let go_on = this.update(cx, |this, cx| {
                    this.facts.extend(facts);
                    cx.notify();
                    this.read == read
                });
                if !go_on.unwrap_or(false) {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                if matches!(this.order.0, Column::Items | Column::Dimensions) {
                    this.filter();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

fn has_pixels(path: &Path) -> bool {
    image::ImageFormat::from_path(path).is_ok()
}

/// Reads only the start of the file.
fn read_pixels(path: &Path) -> Option<(u32, u32)> {
    let reader = image::ImageReader::open(path).ok()?;
    reader.with_guessed_format().ok()?.into_dimensions().ok()
}

/// An error in plain words.
pub(super) fn reason(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied => "you do not have permission".into(),
        std::io::ErrorKind::NotFound => "it does not exist".into(),
        _ => error.to_string(),
    }
}

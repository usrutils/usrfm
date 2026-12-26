// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Opens the dialogs for archives, and shows what they have made.

use super::*;
use crate::archive_panel::PanelEvent;

impl Explorer {
    /// Extracts at once, beside each archive.
    pub fn extract_files(
        &mut self,
        paths: &[PathBuf],
        own_folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.archive.is_some() {
            return;
        }
        let (paths, icons) = (paths.to_vec(), self.icons.clone());
        let panel = cx.new(|cx| ArchivePanel::extract(paths, own_folder, icons, window, cx));
        self.show_archive(panel, window, cx);
    }

    /// Asks where to extract.
    pub(super) fn ask_extract(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.archive.is_some() {
            return;
        }
        let (paths, icons) = (paths.to_vec(), self.icons.clone());
        let panel = cx.new(|cx| ArchivePanel::ask_extract(paths, icons, window, cx));
        self.show_archive(panel, window, cx);
    }

    pub(super) fn ask_compress(
        &mut self,
        paths: &[PathBuf],
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.archive.is_some() {
            return;
        }
        // A folder from the sidebar is not in the open folder.
        let dir = paths[0].parent().unwrap_or(dir).to_path_buf();
        let (paths, icons) = (paths.to_vec(), self.icons.clone());
        let panel = cx.new(|cx| ArchivePanel::ask_compress(paths, dir, icons, window, cx));
        self.show_archive(panel, window, cx);
    }

    fn show_archive(
        &mut self,
        panel: Entity<ArchivePanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let events = cx.subscribe_in(&panel, window, |this, _, event, window, cx| match event {
            PanelEvent::Close => {
                this.archive = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }
            PanelEvent::Made(paths) => this.show_made(paths.clone(), cx),
            PanelEvent::Open(folder) => this.go(Page::Folder(folder.clone()), cx),
            PanelEvent::AskFolder(start) => {
                let wanted = Wanted {
                    title: "Extract to",
                    button: "Choose",
                    files: false,
                };
                let accept =
                    |this: &mut Self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>| {
                        if let Some((panel, _)) = &this.archive {
                            let panel = panel.clone();
                            panel.update(cx, |panel, cx| panel.choose_folder(&dir, window, cx));
                        }
                    };
                let start = Some(start.clone()).filter(|start| start.is_dir());
                this.ask_path(wanted, start, accept, window, cx);
            }
        });
        self.archive = Some((panel, events));
        cx.notify();
    }

    /// Reads the open folder again and selects what is new in it.
    fn show_made(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(dir) = self.dir() else { return };
        if paths.iter().any(|path| path.starts_with(&dir)) {
            self.selected.clear();
            self.select_made = paths;
        }
        self.read_folder(cx);
    }
}

#[cfg(test)]
impl Explorer {
    pub fn has_archive_dialog(&self) -> bool {
        self.archive.is_some()
    }

    pub fn selected_names(&self) -> Vec<String> {
        let entries = self.shown.iter().enumerate();
        let entries = entries.filter(|(row, _)| self.selected.contains(row));
        entries
            .map(|(_, ix)| self.entries[*ix].name.to_string_lossy().into_owned())
            .collect()
    }
}

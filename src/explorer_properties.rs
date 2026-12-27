// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Opens the properties window.

use super::*;
use crate::properties::{self, Programs, Start};

impl Explorer {
    /// For these files, or for `dir` when there are none.
    pub(super) fn open_properties(
        &mut self,
        paths: &[PathBuf],
        dir: &Path,
        cx: &mut Context<Self>,
    ) {
        let folders = self.folders.iter().chain(&self.clouds);
        let folders = folders.map(|place| (place.name.clone(), place.path.clone(), place.icon));
        let disks = self.disks.iter();
        let disks = disks.map(|disk| (disk.name.clone().into(), disk.path.clone(), Icon::Disk));
        let start = Start {
            paths: match paths {
                [] => vec![dir.to_path_buf()],
                paths => paths.to_vec(),
            },
            is_open_folder: paths.is_empty(),
            icons: self.icons.clone(),
            thumbs: self.thumbs.clone(),
            places: folders.chain(disks).collect(),
            show_hidden: self.settings.show_hidden,
            font_size: self.settings.appearance.font_size,
            programs: Programs {
                explorer: cx.weak_entity(),
                file: self.paths.as_ref().map(|paths| paths.settings.clone()),
            },
        };
        properties::open(start, cx);
    }

    /// The selection, or the open folder when nothing is selected.
    pub(super) fn show_properties(
        &mut self,
        _: &ShowProperties,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(dir) = self.dir() {
            self.open_properties(&self.selected_paths(), &dir, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gpui::{Modifiers, TestAppContext};

    use super::*;

    #[gpui::test]
    fn opens_from_the_keyboard_and_the_menu(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("usrfm-open-props-{}", std::process::id()));
        fs::create_dir_all(root.join("files")).unwrap();
        fs::write(root.join("files/a.txt"), "a").unwrap();
        cx.executor().allow_parking();
        let paths = Paths {
            settings: root.join("config/settings.toml"),
            context_menu: root.join("config/context-menu"),
            state: root.join("state/state.db"),
            cache: root.join("cache"),
        };
        let page = Page::Folder(root.join("files"));
        let (view, cx) =
            cx.add_window_view(|window, cx| Explorer::new(Some(page), Some(paths), window, cx));
        cx.run_until_parked();
        // Nothing is selected: the open folder.
        cx.simulate_keystrokes("alt-enter");
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 2);

        cx.simulate_keystrokes("down");
        let row = cx.debug_bounds("row 0").unwrap().center();
        cx.simulate_mouse_down(row, gpui::MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(row, gpui::MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
        view.read_with(cx, |this, _| assert!(this.menu.is_some()));
        // The last entry.
        cx.simulate_keystrokes("end enter");
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 3);
        // Windows keeps files that are still open.
        assert!(fs::remove_dir_all(&root).is_ok() || cfg!(windows));
    }
}

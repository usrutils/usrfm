// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod apps;
mod custom_menu;
mod explorer;
mod file_ops;
mod finder;
mod folder_size;
mod format;
mod frame;
mod highlight;
mod icon;
mod input;
mod keymap;
mod keymap_page;
mod kinds;
mod launch;
mod listing;
mod markdown;
mod menu;
mod menu_files;
mod motion;
mod operations;
mod overrides;
mod path_dialog;
mod paths;
mod places;
mod preview;
mod properties;
mod report;
mod root;
mod settings;
mod settings_page;
mod sidebar_files;
mod state;
mod theme;
mod thumbs;
mod trash_bin;
mod typing;
mod widgets;
mod window;
mod wormhole;
mod wormhole_panel;

use std::path::PathBuf;

use explorer::Page;
use gpui::App;

fn main() {
    root::take_display();
    if let Some(paths) = paths::Paths::of_user() {
        report::catch_crashes(report::folder(&paths.state));
    }
    let start = match std::env::args_os().nth(1).map(PathBuf::from) {
        // `take_display` reads these.
        Some(option) if option.as_os_str() == root::OPTION => std::env::args_os()
            .last()
            .map(|dir| Page::Folder(dir.into())),
        Some(option) if option.as_os_str() == "--settings" => Some(Page::Settings),
        Some(path) => Some(Page::Folder(std::path::absolute(&path).unwrap_or(path))),
        None => None,
    };

    gpui_platform::application().run(move |cx: &mut App| {
        if let Err(error) = theme::load_fonts(cx) {
            eprintln!("usrfm: cannot load the fonts: {error:#}");
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                operations::stop_and_quit(cx);
            }
        })
        .detach();

        window::open_window(start, cx);
        cx.activate(true);
    });
}

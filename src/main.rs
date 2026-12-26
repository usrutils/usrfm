// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod custom_menu;
mod explorer;
mod folder_size;
mod format;
mod frame;
mod icon;
mod input;
mod launch;
mod listing;
mod menu;
mod paths;
mod places;
mod settings;
mod settings_page;
mod state;
mod theme;
mod thumbs;
mod widgets;
mod window;

use std::path::PathBuf;

use explorer::Page;
use gpui::App;

fn main() {
    let start = match std::env::args_os().nth(1).map(PathBuf::from) {
        Some(option) if option.as_os_str() == "--settings" => Some(Page::Settings),
        Some(path) => Some(Page::Folder(std::path::absolute(&path).unwrap_or(path))),
        None => None,
    };

    gpui_platform::application().run(move |cx: &mut App| {
        cx.bind_keys(explorer::keys());
        // Later bindings win, so keys that a text field uses stay in the field.
        cx.bind_keys(input::keys());
        cx.bind_keys(menu::keys());
        if let Err(error) = theme::load_fonts(cx) {
            eprintln!("usrfm: cannot load the fonts: {error:#}");
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        window::open_window(start, cx);
        cx.activate(true);
    });
}

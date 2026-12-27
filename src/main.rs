// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod apps;
mod archive;
mod archive_panel;
#[cfg(target_os = "linux")]
mod autostart;
mod cli;
mod clouds;
mod custom_menu;
#[cfg(target_os = "linux")]
mod default_app;
mod explorer;
mod file_ops;
mod finder;
mod folder_size;
mod format;
mod frame;
mod git_status;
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
mod parts;
mod path_dialog;
mod paths;
mod places;
mod plugin_question;
mod plugins;
mod preview;
mod properties;
mod remote;
mod report;
#[cfg(target_os = "linux")]
mod resident;
mod root;
mod server_files;
mod server_panel;
mod server_question;
mod settings;
mod settings_page;
mod sidebar_files;
mod state;
#[cfg(test)]
mod testing;
mod theme;
mod thumbs;
mod trash_bin;
mod typing;
mod widgets;
mod window;
mod wormhole;
mod wormhole_panel;

use explorer::Page;
use gpui::App;

fn main() {
    root::take_display();
    let command = cli::parse(std::env::args_os().skip(1)).unwrap_or_else(|problem| {
        eprintln!("usrfm: {problem}. Try usrfm --help");
        std::process::exit(2);
    });
    if let Some(text) = cli::answer(&command) {
        return println!("{text}");
    }
    let mut select = None;
    let start = match command.clone() {
        cli::Command::Open(Some(path)) if remote::is_address(&path) => Some(Page::Remote(path)),
        cli::Command::Open(Some(path)) => {
            let path = std::path::absolute(&path).unwrap_or(path);
            // The window explains every other error.
            if let Err(error) = path.metadata()
                && error.kind() == std::io::ErrorKind::NotFound
            {
                eprintln!("usrfm: {} does not exist", path.display());
                std::process::exit(1);
            }
            match path.parent() {
                Some(parent) if path.is_file() => {
                    let parent = parent.to_path_buf();
                    select = Some(path);
                    Some(Page::Folder(parent))
                }
                _ => Some(Page::Folder(path)),
            }
        }
        cli::Command::Settings => Some(Page::Settings),
        _ => None,
    };
    let is_hidden = command == cli::Command::Background;
    #[cfg(target_os = "linux")]
    if is_hidden && resident::is_running() {
        return;
    }
    #[cfg(target_os = "linux")]
    if !is_hidden && resident::hand_over(start.as_ref(), select.as_deref()) {
        return;
    }
    if let Some(paths) = paths::Paths::of_user() {
        report::catch_crashes(report::folder(&paths.state));
        remote::start(&paths);
    }

    gpui_platform::application().run(move |cx: &mut App| {
        if let Err(error) = theme::load_fonts(cx) {
            eprintln!("usrfm: cannot load the fonts: {error:#}");
        }
        // The last window decides below.
        cx.set_quit_mode(gpui::QuitMode::Explicit);
        #[cfg(target_os = "linux")]
        resident::listen(cx);
        cx.on_window_closed(|cx, _| {
            if !window::is_any_open(cx) {
                operations::stop_and_quit(cx);
            }
        })
        .detach();

        if is_hidden {
            return window::wait_hidden(cx);
        }
        window::open_window_with(start, select, cx);
        cx.activate(true);
    });
}

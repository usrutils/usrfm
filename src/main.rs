// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod explorer;
mod format;
mod icon;
mod listing;
mod paths;
mod places;
mod settings;
mod settings_page;
mod state;
mod theme;

use std::path::PathBuf;

use explorer::{Explorer, Page};
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use paths::Paths;

fn main() {
    let start = match std::env::args_os().nth(1).map(PathBuf::from) {
        Some(option) if option.as_os_str() == "--settings" => Page::Settings,
        Some(path) => Page::Folder(std::path::absolute(&path).unwrap_or(path)),
        None => Page::Computer,
    };

    gpui_platform::application().run(move |cx: &mut App| {
        cx.bind_keys(explorer::keys());
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1100.), px(720.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(640.), px(400.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("usrfm".into()),
                    ..Default::default()
                }),
                app_id: Some("org.usrutils.usrfm".into()),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Explorer::new(start, Paths::of_user(), window, cx)),
        );
        cx.spawn(async move |cx| {
            if let Err(error) = window.await {
                eprintln!("usrfm: cannot open a window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Opens usrfm windows.

use std::path::PathBuf;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, point,
    prelude::*, px, size,
};

use crate::explorer::{Explorer, Page};
use crate::paths::Paths;

/// Without a page it starts with the one from the settings.
pub fn open_window(start: Option<Page>, cx: &mut App) {
    open_window_with(start, None, cx);
}

/// With a file selected that is in the folder.
pub fn open_window_with(start: Option<Page>, select: Option<PathBuf>, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
    let window = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(720.), px(440.))),
            titlebar: Some(TitlebarOptions {
                title: Some("usrfm".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(18.), px(18.))),
            }),
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("org.usrutils.usrfm".into()),
            ..Default::default()
        },
        |window, cx| {
            cx.new(|cx| {
                let mut explorer = Explorer::new(start, Paths::of_user(), window, cx);
                explorer.select_when_read(select);
                explorer
            })
        },
    );
    cx.spawn(async move |cx| {
        if let Err(error) = window.await {
            eprintln!("usrfm: cannot open a window: {error:#}");
            cx.update(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            });
        }
    })
    .detach();
}

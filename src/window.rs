// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Opens usrfm windows.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, Context, Global, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, point, prelude::*, px, size,
};

use crate::explorer::{Explorer, Page};
use crate::paths::Paths;
#[cfg(target_os = "linux")]
use crate::theme::{MONO, SANS};

const PREPARE_AFTER: Duration = Duration::from_millis(700);

/// Without a page it starts with the one from the settings.
pub fn open_window(start: Option<Page>, cx: &mut App) {
    open_window_with(start, None, cx);
}

/// With a file selected that is in the folder.
pub fn open_window_with(start: Option<Page>, select: Option<PathBuf>, cx: &mut App) {
    // An address from a terminal can be a short one, such as one without the user.
    let start = start.map(|page| match page {
        Page::Remote(address) => Page::Remote(crate::remote::full(address)),
        other => other,
    });
    let explorer = |window: &mut Window, cx: &mut Context<Explorer>| {
        let mut explorer = Explorer::new(start, Paths::of_user(), window, cx);
        explorer.select_when_read(select);
        explorer
    };
    #[cfg(target_os = "linux")]
    prepare_next(cx);
    if let Some(Waiting(waiting)) = take_waiting(cx) {
        let shown = waiting.update(cx, |_, window, cx| {
            window.replace_root(cx, explorer);
            window.activate_window();
        });
        if let Err(error) = shown {
            eprintln!("usrfm: cannot show the window: {error:#}");
        }
        return;
    }
    let window = cx.open_window(options(cx), |window, cx| cx.new(|cx| explorer(window, cx)));
    cx.spawn(async move |cx| {
        if let Err(error) = window.await {
            eprintln!("usrfm: cannot open a window: {error:#}");
            cx.update(|cx| {
                if !is_any_open(cx) {
                    cx.quit();
                }
            });
        }
    })
    .detach();
}

fn options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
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
    }
}

/// A window that is complete but not on the screen. The next one that opens uses it.
struct Waiting(AnyWindowHandle);

impl Global for Waiting {}

/// Set while a window for `Waiting` is being made, so there is never a second one.
#[cfg(target_os = "linux")]
struct Preparing;

#[cfg(target_os = "linux")]
impl Global for Preparing {}

/// What the waiting window holds. Nobody sees it, but it is laid out and painted once, which
/// prepares the letters for the real content.
#[cfg(target_os = "linux")]
struct Letters;

#[cfg(target_os = "linux")]
impl Render for Letters {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let ascii: String = (' '..='~').collect();
        let line = move |font: &'static str, size: f32| {
            div()
                .font_family(font)
                .text_size(px(size))
                .child(ascii.clone())
        };
        div()
            .size_full()
            .children([line(SANS, 13.), line(SANS, 12.), line(MONO, 12.)])
    }
}

/// Only Wayland can keep a window back.
#[cfg(target_os = "linux")]
fn prepare_next(cx: &mut App) {
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|name| name.is_empty()) {
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        // The window that opens now comes first.
        cx.background_executor().timer(PREPARE_AFTER).await;
        let window = cx.update(|cx| {
            let has_one = cx.has_global::<Waiting>() || cx.has_global::<Preparing>();
            let is_wanted = !has_one && crate::resident::is_wanted(cx);
            is_wanted.then(|| {
                cx.set_global(Preparing);
                let options = WindowOptions {
                    show: false,
                    focus: false,
                    ..options(cx)
                };
                cx.open_window(options, |_, cx| cx.new(|_| Letters))
            })
        });
        let Some(window) = window else { return };
        let window = window.await;
        cx.update(|cx| {
            cx.remove_global::<Preparing>();
            if let Ok(window) = window {
                cx.set_global(Waiting(window.into()));
            }
            // The last window can have been closed while this one still counted as open.
            if !is_any_open(cx) {
                crate::operations::stop_and_quit(cx);
            }
        });
    })
    .detach();
}

/// For a start without a window.
pub fn wait_hidden(cx: &mut App) {
    #[cfg(target_os = "linux")]
    if crate::resident::stay(cx) {
        return prepare_next(cx);
    }
    // Quitting has no effect before the app runs.
    cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
}

/// Without the one that waits.
pub fn open_ones(cx: &App) -> impl Iterator<Item = AnyWindowHandle> {
    let waiting = cx.try_global::<Waiting>().map(|waiting| waiting.0);
    let all = cx.windows().into_iter();
    all.filter(move |window| Some(*window) != waiting)
}

pub fn is_any_open(cx: &App) -> bool {
    open_ones(cx).next().is_some()
}

fn take_waiting(cx: &mut App) -> Option<Waiting> {
    cx.has_global::<Waiting>().then(|| cx.remove_global())
}

pub fn drop_waiting(cx: &mut App) {
    if let Some(Waiting(waiting)) = take_waiting(cx) {
        waiting
            .update(cx, |_, window, _| window.remove_window())
            .ok();
    }
}

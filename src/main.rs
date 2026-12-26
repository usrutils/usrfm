// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod listing;

use std::path::PathBuf;

use gpui::{
    App, Bounds, Context, FocusHandle, KeyBinding, TitlebarOptions, Window, WindowBounds,
    WindowOptions, actions, div, prelude::*, px, rgb, size, uniform_list,
};
use listing::Entry;

actions!(usrfm, [GoUp]);

const INK: u32 = 0x0c0c0c;
const SURFACE: u32 = 0x1a1a1a;
const PAPER: u32 = 0xe8e8e8;
const MUTED: u32 = 0xa0a0a0;
const GREEN: u32 = 0x3fd15f;
const RED: u32 = 0xff7a6e;

struct Browser {
    dir: PathBuf,
    entries: Vec<Entry>,
    error: Option<String>,
    focus: FocusHandle,
}

impl Browser {
    fn new(dir: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut browser = Self {
            dir: PathBuf::new(),
            entries: Vec::new(),
            error: None,
            focus: cx.focus_handle(),
        };
        browser.open(dir, cx);
        browser
    }

    // TODO: read on a background thread, so slow drives cannot block the window.
    fn open(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        (self.entries, self.error) = match listing::read(&dir) {
            Ok(entries) => (entries, None),
            Err(error) => (
                Vec::new(),
                Some(format!("Cannot open this folder: {error}")),
            ),
        };
        self.dir = dir;
        cx.notify();
    }

    fn go_up(&mut self, _: &GoUp, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.dir.parent() {
            self.open(parent.to_path_buf(), cx);
        }
    }

    fn row(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entry = &self.entries[ix];
        let target = entry.is_dir.then(|| entry.path.clone());
        div()
            .id(ix)
            .w_full()
            .h(px(28.))
            .px_4()
            .flex()
            .items_center()
            .hover(|row| row.bg(rgb(SURFACE)))
            .text_color(rgb(if entry.is_dir { GREEN } else { PAPER }))
            .child(entry.name.to_string_lossy().into_owned())
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2
                    && let Some(dir) = target.clone()
                {
                    this.open(dir, cx);
                }
            }))
    }
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = uniform_list(
            // A new id per folder, so each folder starts scrolled to the top.
            gpui::SharedString::from(self.dir.to_string_lossy().into_owned()),
            self.entries.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.map(|ix| this.row(ix, cx)).collect::<Vec<_>>()
            }),
        )
        .flex_1();

        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::go_up))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(INK))
            .text_color(rgb(PAPER))
            .text_sm()
            .child(
                div()
                    .h(px(40.))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .bg(rgb(SURFACE))
                    .child(
                        div()
                            .id("up")
                            .cursor_pointer()
                            .text_color(rgb(MUTED))
                            .hover(|button| button.text_color(rgb(PAPER)))
                            .child("Up")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.go_up(&GoUp, window, cx);
                            })),
                    )
                    .child(self.dir.to_string_lossy().into_owned()),
            )
            .children(
                self.error
                    .clone()
                    .map(|error| div().p_4().text_color(rgb(RED)).child(error)),
            )
            .child(list)
    }
}

fn main() {
    let start = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let start = std::path::absolute(&start).unwrap_or(start);

    gpui_platform::application().run(move |cx: &mut App| {
        cx.bind_keys([KeyBinding::new("alt-up", GoUp, None)]);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1000.), px(640.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("usrfm".into()),
                    ..Default::default()
                }),
                app_id: Some("org.usrutils.usrfm".into()),
                ..Default::default()
            },
            |window, cx| {
                let browser = cx.new(|cx| Browser::new(start, cx));
                window.focus(&browser.read(cx).focus.clone(), cx);
                browser
            },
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

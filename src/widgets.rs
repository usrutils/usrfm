// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Small parts that several pages use.

use gpui::{Div, FontWeight, MouseButton, Rgba, SharedString, Stateful, div, prelude::*, px};

use crate::theme::{MONO, Theme};

/// A meter of blocks, like the pixels of the logo.
pub fn meter(part: f32, blocks: usize, height: f32, theme: Theme) -> Div {
    let color = if part > 0.9 {
        theme.danger
    } else {
        theme.accent
    };
    // Anything above zero shows at least one block, and only a full disk shows all.
    let filled = match (part * blocks as f32).round() as usize {
        0 if part > 0. => 1,
        n if n >= blocks && part < 1. => blocks - 1,
        n => n,
    };
    div()
        .w_full()
        .h(px(height))
        .flex()
        .gap(px((height / 4.).max(2.).floor()))
        .children((0..blocks).map(move |ix| {
            let color = if ix < filled { color } else { theme.track };
            div().flex_1().h_full().bg(color)
        }))
}

/// 100 blocks, one for each percent, filled from left to right.
pub fn percent_blocks(part: f32, theme: Theme) -> Div {
    const ROWS: usize = 4;
    let color = if part > 0.9 {
        theme.danger
    } else {
        theme.accent
    };
    let filled = (part * 100.).round() as usize;
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(3.))
        .children((0..ROWS).map(move |row| {
            div()
                .flex()
                .gap(px(3.))
                .children((0..100 / ROWS).map(move |column| {
                    let on = column * ROWS + row < filled;
                    div()
                        .flex_1()
                        .h(px(11.))
                        .bg(if on { color } else { theme.track })
                }))
        }))
}

pub fn mono(text: impl Into<SharedString>) -> Div {
    div().font_family(MONO).child(text.into())
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .font_family(MONO)
        .font_weight(FontWeight::BOLD)
        .text_size(px(15.))
        .child(text.into())
}

pub fn section(title: impl Into<SharedString>, content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(14.))
        .child(heading(title))
        .child(content)
}

/// The scrolling body of a page.
pub fn page_body(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(32.))
        .py(px(28.))
        .flex()
        .flex_col()
        .gap(px(36.))
}

pub fn button(name: impl Into<SharedString>, theme: Theme) -> Stateful<Div> {
    let name = name.into();
    div()
        .debug_selector(|| format!("button {name}"))
        .id(name.clone())
        .h(px(32.))
        .px(px(14.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(8.))
        .bg(theme.hover)
        .cursor_pointer()
        .hover(|button| button.bg(theme.track))
        .child(name)
}

pub fn switch(id: &'static str, on: bool, theme: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| id.into())
        .w(px(40.))
        .h(px(22.))
        .flex_none()
        .p(px(3.))
        .flex()
        .rounded(px(5.))
        .cursor_pointer()
        .bg(if on { theme.accent } else { theme.track })
        .when(on, |switch| switch.justify_end())
        .child(
            div()
                .size(px(16.))
                .rounded(px(3.))
                .bg(if on { theme.panel } else { theme.text }),
        )
}

pub fn problem(text: String, theme: Theme) -> Div {
    div().text_color(theme.danger).child(text)
}

/// Keeps a click on a control in the title bar from moving the window.
pub fn no_drag(control: Stateful<Div>) -> Stateful<Div> {
    control.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Three small shapes that no icon pack has in the same style.
pub fn window_glyph(path: &str, color: Rgba) -> gpui::Svg {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d="{path}" fill="none" stroke="#000" stroke-width="1.5"/></svg>"##
    );
    gpui::svg()
        .data(svg.as_bytes())
        .size(px(12.))
        .text_color(color)
}

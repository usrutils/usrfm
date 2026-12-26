// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Small parts that several pages use.

use gpui::{
    AnyElement, BoxShadow, Div, FontWeight, MouseButton, Rgba, SharedString, Stateful, div,
    prelude::*, px, relative,
};

use crate::theme::{MONO, Theme};

/// A meter of blocks, like the pixels of the logo.
pub fn meter(part: f32, blocks: usize, height: f32, theme: Theme) -> Div {
    let color = if part > 0.9 {
        theme.danger
    } else {
        theme.accent
    };
    blocks_meter(part, blocks, height, color, theme)
}

/// Like `meter`, with a fixed color. For progress, where almost full is good.
pub fn blocks_meter(part: f32, blocks: usize, height: f32, color: Rgba, theme: Theme) -> Div {
    // Anything above zero shows at least one block, and only a full meter shows all.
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
        .justify_center()
        .rounded(px(8.))
        .bg(theme.hover)
        .cursor_pointer()
        .hover(|button| button.bg(theme.track))
        .child(name)
}

pub fn switch(id: impl Into<SharedString>, on: bool, theme: Theme) -> Stateful<Div> {
    let id = id.into();
    div()
        .debug_selector(|| id.to_string())
        .id(id)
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

/// A button that can be the main one of its page, and can be off.
pub fn action_button(
    name: &'static str,
    primary: bool,
    enabled: bool,
    theme: Theme,
) -> Stateful<Div> {
    let (fill, hover, text) = match (enabled, primary) {
        (true, true) => (theme.accent, theme.accent.alpha(0.85), theme.panel),
        (true, false) => (theme.hover, theme.track, theme.text),
        (false, _) => (theme.raised, theme.raised, theme.muted.alpha(0.55)),
    };
    div()
        .id(name)
        .debug_selector(|| format!("button {name}"))
        .h(px(32.))
        .min_w(px(76.))
        .px(px(14.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(fill)
        .text_color(text)
        .when(primary, |button| button.font_weight(FontWeight::BOLD))
        .when(enabled, |button| {
            keyboard(button, theme)
                .cursor_pointer()
                .hover(|button| button.bg(hover))
        })
        .child(name)
}

/// Makes a control reachable with Tab. It needs a background, the ring is drawn below it.
pub fn keyboard(control: Stateful<Div>, theme: Theme) -> Stateful<Div> {
    let ring = BoxShadow::new(px(0.), px(0.), theme.text.into()).spread_radius(px(2.));
    control
        .tab_index(0)
        .focus_visible(|control| control.shadow(vec![ring]))
}

/// Settings that belong together, with a line between the rows.
pub fn settings_panel(rows: Vec<AnyElement>, theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .flex_col()
        .rounded(px(12.))
        .bg(theme.raised)
        .children(rows.into_iter().enumerate().map(|(ix, row)| {
            div()
                .when(ix > 0, |row| row.border_t_1().border_color(theme.border))
                .child(row)
        }))
}

/// The name of a setting and a short note. Add the control as a child.
pub fn setting(title: &'static str, note: impl Into<SharedString>, theme: Theme) -> Div {
    setting_row().child(setting_label(title, note, theme.muted))
}

pub fn setting_row() -> Div {
    div()
        .min_h(px(56.))
        .px(px(16.))
        .py(px(10.))
        .flex()
        .items_center()
        .gap(px(24.))
}

pub fn setting_label(title: &'static str, note: impl Into<SharedString>, color: Rgba) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .line_height(relative(1.35))
        .child(title)
        .child(
            div()
                .text_size(px(12.))
                .text_color(color)
                .child(note.into()),
        )
}

/// Like `setting`, but the control goes below the text when there is little room.
pub fn wide_setting(
    title: &'static str,
    note: impl Into<SharedString>,
    control: impl IntoElement,
    narrow: bool,
    theme: Theme,
) -> Div {
    let label = setting_label(title, note, theme.muted);
    if narrow {
        setting_row()
            .flex_col()
            .items_start()
            .gap(px(10.))
            .child(label.flex_none().w_full())
            .child(control)
    } else {
        setting_row().child(label).child(control)
    }
}

/// Holds the `segment`s of one choice.
pub fn segments(theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .p(px(3.))
        .gap(px(2.))
        .rounded(px(8.))
        .bg(theme.panel)
        .border_1()
        .border_color(theme.border)
}

pub fn segment(name: impl Into<SharedString>, chosen: bool, theme: Theme) -> Stateful<Div> {
    let name = name.into();
    let segment = div()
        .id(name.clone())
        .debug_selector(|| format!("choice {name}"))
        .h(px(26.))
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(5.))
        .cursor_pointer()
        .map(|segment| {
            if chosen {
                segment.bg(theme.selected)
            } else {
                segment
                    .bg(theme.panel)
                    .text_color(theme.muted)
                    .hover(|segment| segment.bg(theme.hover).text_color(theme.text))
            }
        })
        .child(name);
    keyboard(segment, theme)
}

/// Text from a file, line by line.
pub fn code_block(text: impl Into<SharedString>, theme: Theme) -> Div {
    mono(text)
        .px(px(14.))
        .py(px(10.))
        .rounded(px(8.))
        .bg(theme.frame)
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .line_height(px(20.))
}

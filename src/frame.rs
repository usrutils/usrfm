// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The window border, shadow and buttons where the system does not draw them.
//!
//! Linux: usrfm draws everything, unless the desktop insists on its own title bar.
//! Windows: usrfm draws the buttons, the system does the rest. macOS: the system draws all.

use gpui::{
    AnyElement, Bounds, BoxShadow, CursorStyle, Decorations, HitboxBehavior, MouseButton, Pixels,
    Point, ResizeEdge, Size, Window, WindowControlArea, black, canvas, div, point, prelude::*, px,
    transparent_black,
};

use crate::theme::Theme;
use crate::widgets::{no_drag, window_glyph};

const SHADOW: Pixels = px(12.);
const ROUNDING: Pixels = px(14.);
/// Room for the window buttons that macOS draws.
pub const MAC_BUTTONS: f32 = if cfg!(target_os = "macos") { 72. } else { 0. };

pub fn frame(content: impl IntoElement, theme: Theme, window: &mut Window) -> AnyElement {
    let Decorations::Client { tiling } = window.window_decorations() else {
        window.set_client_inset(px(0.));
        return div().size_full().child(content).into_any_element();
    };
    let tiled = tiling.is_tiled() || window.is_maximized() || window.is_fullscreen();
    if tiled {
        window.set_client_inset(px(0.));
        return div().size_full().child(content).into_any_element();
    }
    window.set_client_inset(SHADOW);
    let shadow = BoxShadow::new(px(0.), px(2.), black().opacity(0.45)).blur_radius(px(9.));
    div()
        .size_full()
        .p(SHADOW)
        .bg(transparent_black())
        .child(resize_cursor())
        .on_mouse_move(|_, window, _| window.refresh())
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            let size = window.window_bounds().get_bounds().size;
            if let Some(edge) = resize_edge(event.position, size) {
                window.start_window_resize(edge);
            }
        })
        .child(
            div()
                .size_full()
                .cursor(CursorStyle::Arrow)
                .rounded(ROUNDING)
                .overflow_hidden()
                .border_1()
                .border_color(theme.border)
                .shadow(vec![shadow])
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(content),
        )
        .into_any_element()
}

/// Whether the corners of the content must be rounded to stay inside the window border.
pub fn rounding(window: &Window) -> Pixels {
    match window.window_decorations() {
        Decorations::Client { tiling }
            if !tiling.is_tiled() && !window.is_maximized() && !window.is_fullscreen() =>
        {
            ROUNDING - px(1.)
        }
        _ => px(0.),
    }
}

fn resize_cursor() -> impl IntoElement {
    canvas(
        |_, window, _| {
            let size = window.window_bounds().get_bounds().size;
            let area = Bounds::new(point(px(0.), px(0.)), size);
            window.insert_hitbox(area, HitboxBehavior::Normal)
        },
        |_, hitbox, window, _| {
            let size = window.window_bounds().get_bounds().size;
            let Some(edge) = resize_edge(window.mouse_position(), size) else {
                return;
            };
            let style = match edge {
                ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
                ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
            };
            window.set_cursor_style(style, &hitbox);
        },
    )
    .absolute()
    .size_full()
}

fn resize_edge(at: Point<Pixels>, size: Size<Pixels>) -> Option<ResizeEdge> {
    // Corners are easier to hit when they are larger than the border.
    let corner = SHADOW * 2.;
    let on_border =
        at.x < SHADOW || at.y < SHADOW || at.x > size.width - SHADOW || at.y > size.height - SHADOW;
    if !on_border {
        return None;
    }
    let (left, right) = (at.x < corner, at.x > size.width - corner);
    let (top, bottom) = (at.y < corner, at.y > size.height - corner);
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (_, true, true, _) => ResizeEdge::TopRight,
        (true, _, _, true) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Left,
        (_, true, ..) => ResizeEdge::Right,
        (_, _, true, _) => ResizeEdge::Top,
        _ => ResizeEdge::Bottom,
    })
}

/// Minimize, maximize and close, where the system does not draw them.
pub fn window_buttons(theme: Theme, window: &Window) -> Option<impl IntoElement + use<>> {
    let own = cfg!(target_os = "windows")
        || (cfg!(target_os = "linux")
            && matches!(window.window_decorations(), Decorations::Client { .. }));
    if !own {
        return None;
    }
    let button = |id: &'static str, path: &str, area| {
        no_drag(
            div()
                .id(id)
                .size(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .window_control_area(area)
                .hover(|button| button.bg(theme.hover))
                .child(window_glyph(path, theme.muted)),
        )
    };
    let maximize = if window.is_maximized() {
        "M1.5 4H8V10.5H1.5ZM4 4V1.5H10.5V8H8"
    } else {
        "M1.5 1.5H10.5V10.5H1.5Z"
    };
    Some(
        div()
            .flex()
            .gap(px(2.))
            .child(
                button("minimize", "M1 6H11", WindowControlArea::Min)
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                button("maximize", maximize, WindowControlArea::Max)
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .child(
                button(
                    "close",
                    "M1.5 1.5L10.5 10.5M10.5 1.5L1.5 10.5",
                    WindowControlArea::Close,
                )
                .on_click(|_, window, cx| {
                    if crate::operations::may_close(window, cx) {
                        window.remove_window();
                    }
                }),
            ),
    )
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    #[test]
    fn finds_the_resize_edge() {
        let edge = |x: f32, y: f32| resize_edge(point(px(x), px(y)), size(px(800.), px(600.)));
        assert_eq!(edge(400., 300.), None);
        assert_eq!(edge(20., 20.), None);
        assert_eq!(edge(2., 300.), Some(ResizeEdge::Left));
        assert_eq!(edge(400., 598.), Some(ResizeEdge::Bottom));
        assert_eq!(edge(20., 2.), Some(ResizeEdge::TopLeft));
        assert_eq!(edge(798., 590.), Some(ResizeEdge::BottomRight));
    }
}

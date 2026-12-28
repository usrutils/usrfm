// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Small parts that several pages use.

use gpui::{
    AnimationExt, AnyElement, AnyView, App, BoxShadow, Context, Div, ElementId, FontWeight,
    MouseButton, MouseMoveEvent, Pixels, Point, Rgba, SharedString, Stateful, Transformation,
    Window, div, percentage, prelude::*, px, relative,
};

use crate::motion::{fade_in, mix, spring};
use crate::theme::{MONO, SANS, Theme};

/// The color of a disk that is this full.
fn fill_color(part: f32, theme: Theme) -> Rgba {
    if part > 0.9 {
        theme.danger
    } else {
        theme.accent
    }
}

/// How full a disk is, as a small ring.
pub fn ring(part: f32, size: f32, theme: Theme) -> Div {
    let circle = |dash: String, color: Rgba| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="#000" stroke-width="3.5" transform="rotate(-90 8 8)"{dash}/></svg>"##
        );
        gpui::svg()
            .data(svg.as_bytes())
            .absolute()
            .size_full()
            .text_color(color)
    };
    // Whole percents, so the same few pictures are used again.
    let percent = (part * 100.).round();
    let length = percent / 100. * std::f32::consts::TAU * 6.;
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(circle(String::new(), theme.track))
        .when(percent > 0., |ring| {
            let dash = format!(r#" stroke-dasharray="{length:.2} 100""#);
            ring.child(circle(dash, fill_color(part, theme)))
        })
}

/// How full a disk is, as a bar.
pub fn disk_bar(id: impl Into<SharedString>, part: f32, theme: Theme) -> Div {
    bar(id, part, fill_color(part, theme), theme)
}

/// A bar that fills from left to right and moves smoothly to a new value.
pub fn bar(id: impl Into<SharedString>, part: f32, color: Rgba, theme: Theme) -> Div {
    let fill = div().h_full().rounded_full().bg(color);
    div()
        .w_full()
        .h(px(8.))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(theme.track)
        .child(
            fill.with_spring(id.into(), spring(part).from(0.), |fill, part| {
                fill.w(relative(part.clamp(0., 1.)))
            }),
        )
}

/// A line of text that appears when the mouse rests on something.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let tip = div()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(12.))
            .child(self.0.clone());
        fade_in(tip, "tip")
    }
}

/// For `.tooltip(…)`.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// The small arrow of something that can be opened: to the right, or down when open.
pub fn chevron(id: impl Into<ElementId>, open: bool, size: f32, color: Rgba) -> impl IntoElement {
    let arrow = window_glyph("M4.5 2.5L8 6L4.5 9.5", color)
        .size(px(size))
        .flex_none();
    arrow.with_spring(id, spring(if open { 1. } else { 0. }), |arrow, part| {
        arrow.with_transformation(Transformation::rotate(percentage(part * 0.25)))
    })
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
    let part = if on { 1. } else { 0. };
    let fill = div().absolute().inset_0().rounded(px(11.)).bg(theme.accent);
    let knob = div().absolute().top(px(3.)).size(px(16.)).rounded_full();
    div()
        .debug_selector(|| id.to_string())
        .id(id)
        .relative()
        .w(px(40.))
        .h(px(22.))
        .flex_none()
        .rounded(px(11.))
        .cursor_pointer()
        .bg(theme.track)
        .child(fill.with_spring("fill", spring(part), |fill, part| {
            fill.opacity(part.clamp(0., 1.))
        }))
        .child(knob.with_spring("knob", spring(part), move |knob, part| {
            knob.left(px(3. + 18. * part))
                .bg(mix(theme.text, theme.panel, part))
        }))
}

pub fn problem(text: String, theme: Theme) -> Div {
    div().text_color(theme.danger).child(text)
}

/// Whether the pointer has left the place where it pressed the title bar. The hand often trembles
/// during a double click, and that must not move the window.
pub fn starts_move(pressed: &mut Option<Point<Pixels>>, event: &MouseMoveEvent) -> bool {
    let Some(from) = *pressed else { return false };
    if !event.dragging() {
        *pressed = None;
        return false;
    }
    let far = (event.position - from).magnitude() > 3.;
    if far {
        *pressed = None;
    }
    far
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

/// For something that cannot be undone, beside a button that does nothing.
pub fn danger_button(name: &'static str, theme: Theme) -> Stateful<Div> {
    let button = div()
        .id(name)
        .debug_selector(|| format!("button {name}"))
        .h(px(32.))
        .px(px(14.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(8.))
        .bg(theme.danger)
        .text_color(theme.panel)
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|button| button.bg(theme.danger.alpha(0.85)))
        .child(name);
    keyboard(button, theme)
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
    let fill = div()
        .absolute()
        .inset_0()
        .rounded(px(5.))
        .bg(theme.selected);
    let part = if chosen { 1. } else { 0. };
    let segment = div()
        .id(name.clone())
        .debug_selector(|| format!("choice {name}"))
        .relative()
        .h(px(26.))
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(5.))
        .bg(theme.panel)
        .cursor_pointer()
        .when(!chosen, |segment| {
            segment
                .text_color(theme.muted)
                .hover(|segment| segment.bg(theme.hover).text_color(theme.text))
        })
        .child(fill.with_spring("chosen", spring(part), |fill, part| {
            fill.opacity(part.clamp(0., 1.))
        }))
        .child(div().relative().child(name));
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

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    #[test]
    fn a_trembling_click_does_not_move_the_window() {
        let at = |x: f32, button| MouseMoveEvent {
            position: point(px(x), px(10.)),
            pressed_button: button,
            modifiers: Default::default(),
        };
        let held = Some(MouseButton::Left);
        let mut pressed = Some(point(px(50.), px(10.)));
        assert!(!starts_move(&mut pressed, &at(50., held)));
        assert!(!starts_move(&mut pressed, &at(52., held)));
        assert!(starts_move(&mut pressed, &at(58., held)));
        // Only once for each press.
        assert!(!starts_move(&mut pressed, &at(90., held)));

        let mut pressed = Some(point(px(50.), px(10.)));
        assert!(!starts_move(&mut pressed, &at(90., None)));
        assert_eq!(pressed, None);
    }
}

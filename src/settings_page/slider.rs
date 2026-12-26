// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Sliders for numbers in the settings.

use gpui::{
    Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, canvas, div,
    prelude::*, px, relative,
};

use crate::explorer::Explorer;
use crate::settings::{FILL, FONT_SIZE, ROW_HEIGHT, SIZE, Settings, THICKNESS};
use crate::theme::Theme;
use crate::widgets::{mono, setting};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    Size,
    Thickness,
    Fill,
    RowHeight,
    FontSize,
}

impl Slider {
    pub const COUNT: usize = 5;

    fn name(self) -> &'static str {
        match self {
            Self::Size => "Size",
            Self::Thickness => "Thickness",
            Self::Fill => "Fill strength",
            Self::RowHeight => "Row height",
            Self::FontSize => "Font size",
        }
    }

    fn note(self) -> &'static str {
        match self {
            Self::Size => "Of all icons",
            Self::Thickness => "Of the lines",
            Self::Fill => "Of the second tone",
            Self::RowHeight => "In lists of files",
            Self::FontSize => "In the whole window",
        }
    }

    fn range(self) -> (f32, f32) {
        match self {
            Self::Size => SIZE,
            Self::Thickness => THICKNESS,
            Self::Fill => FILL,
            Self::RowHeight => ROW_HEIGHT,
            Self::FontSize => FONT_SIZE,
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::Thickness => 0.1,
            Self::Fill => 0.05,
            _ => 1.,
        }
    }

    fn text(self, value: f32) -> String {
        match self {
            Self::Thickness => format!("{value:.1} px"),
            Self::Fill => format!("{:.0} %", value * 100.),
            _ => format!("{value:.0} px"),
        }
    }

    fn set(self, settings: &mut Settings, value: f32) {
        match self {
            Self::Size => settings.icons.size = value,
            Self::Thickness => settings.icons.thickness = Some(value),
            Self::Fill => settings.icons.fill = Some(value),
            Self::RowHeight => settings.appearance.row_height = value,
            Self::FontSize => settings.appearance.font_size = value,
        }
    }

    fn round(self, value: f32) -> f32 {
        let (min, max) = self.range();
        ((value / self.step()).round() * self.step()).clamp(min, max)
    }

    /// The value at `part` of the track, between 0 and 1.
    pub fn value_at(self, part: f32) -> f32 {
        let (min, max) = self.range();
        self.round(min + part.clamp(0., 1.) * (max - min))
    }
}

impl Explorer {
    pub fn move_slider(&mut self, slider: Slider, at: Point<Pixels>, cx: &mut Context<Self>) {
        let bounds = self.slider_bounds[slider as usize].get();
        if bounds.size.width <= px(0.) {
            return;
        }
        let value = slider.value_at((at.x - bounds.left()) / bounds.size.width);
        self.change(|settings| slider.set(settings, value), cx);
    }

    pub fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn slider(
        &self,
        slider: Slider,
        value: f32,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let (min, max) = slider.range();
        let part = ((value - min) / (max - min)).clamp(0., 1.);
        let bounds = self.slider_bounds[slider as usize].clone();
        let rail = div()
            .debug_selector(|| slider.name().into())
            .relative()
            .h_full()
            .flex()
            .items_center()
            .child(
                canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.))
                    .bg(theme.track)
                    .child(div().h_full().w(relative(part)).bg(theme.accent)),
            )
            .child(
                // The space around the handle cuts it out of the track.
                div()
                    .absolute()
                    .left(relative(part))
                    .ml(px(-8.))
                    .px(px(3.))
                    .bg(theme.raised)
                    .child(div().w(px(10.)).h(px(16.)).rounded(px(1.)).bg(theme.text)),
            );
        let control = div()
            .id(slider.name())
            .w(px(if narrow { 150. } else { 240. }))
            .h(px(30.))
            // Room for half of the handle on both ends.
            .px(px(10.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme.raised)
            .cursor_pointer()
            .tab_index(0)
            .focus_visible(|control| control.border_color(theme.text))
            .child(rail)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.dragging = Some(slider);
                    this.move_slider(slider, event.position, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let steps = match event.keystroke.key.as_str() {
                    "left" => -1.,
                    "right" => 1.,
                    _ => return,
                };
                let value = slider.round(value + steps * slider.step());
                this.change(|settings| slider.set(settings, value), cx);
                cx.stop_propagation();
            }));
        setting(slider.name(), slider.note(), theme).child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .child(control)
                // As wide as the longest value, so nothing moves.
                .child(
                    mono(slider.text(value))
                        .text_size(px(13.))
                        .w(px(52.))
                        .flex_none()
                        .text_right(),
                ),
        )
    }
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The dialog with a question of a plugin: a text field, or a few choices.

use std::rc::Rc;

use gpui::{
    Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, ScrollHandle,
    SharedString, Subscription, Window, black, div, prelude::*, px,
};

use crate::frame::rounding;
use crate::icon::{Icon, IconSet};
use crate::input::{Input, InputEvent};
use crate::motion::drop_in;
use crate::plugins::Question;
use crate::theme::{SANS, Theme};
use crate::widgets::{action_button, heading};

const WIDTH: f32 = 440.;
const MAX_CHOICES: usize = 200;
const MAX_TEXT: usize = 500;

/// The answer, or None when the dialog was closed without one.
pub struct Answered(pub Option<String>);

pub struct PluginQuestion {
    title: SharedString,
    text: SharedString,
    /// Without choices.
    input: Option<Entity<Input>>,
    choices: Vec<SharedString>,
    selected: usize,
    icons: Rc<IconSet>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _events: Option<Subscription>,
}

impl EventEmitter<Answered> for PluginQuestion {}

impl Focusable for PluginQuestion {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PluginQuestion {
    pub fn new(
        title: SharedString,
        question: Question,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut dialog = Self {
            title,
            text: question
                .text
                .chars()
                .take(MAX_TEXT)
                .collect::<String>()
                .into(),
            input: None,
            choices: question
                .choices
                .iter()
                .take(MAX_CHOICES)
                .map(|choice| choice.replace(['\n', '\r'], " ").into())
                .collect(),
            selected: question
                .choices
                .iter()
                .position(|choice| *choice == question.value)
                .unwrap_or(0),
            icons,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _events: None,
        };
        if !dialog.choices.is_empty() {
            window.focus(&dialog.focus, cx);
            return dialog;
        }
        let input = cx.new(|cx| {
            let mut input = Input::new(question.value.replace(['\n', '\r'], " "), "", cx);
            input.select_all_text(cx);
            input
        });
        let events = cx.subscribe_in(
            &input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Submit => this.accept(cx),
                InputEvent::Cancel if input.focus_handle(cx).is_focused(window) => {
                    cx.emit(Answered(None));
                }
                // Something else in the dialog was clicked.
                InputEvent::Cancel => {}
            },
        );
        window.focus(&input.focus_handle(cx), cx);
        dialog.input = Some(input);
        dialog._events = Some(events);
        dialog
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        let answer = match &self.input {
            Some(input) => input.read(cx).text().to_string(),
            None => self.choices[self.selected].to_string(),
        };
        cx.emit(Answered(Some(answer)));
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.choices.len().saturating_sub(1);
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(Answered(None)),
            "enter" if !event.keystroke.modifiers.modified() => self.accept(cx),
            "up" => self.selected = self.selected.saturating_sub(1),
            "down" => self.selected = (self.selected + 1).min(last),
            "home" => self.selected = 0,
            "end" => self.selected = last,
            _ => return,
        }
        self.scroll.scroll_to_item(self.selected);
        cx.stop_propagation();
        cx.notify();
    }

    fn choice(&self, ix: usize, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = ix == self.selected;
        let mark = div().size(px(16.)).flex_none();
        div()
            .id(("choice", ix))
            .debug_selector(|| format!("plugin choice {ix}"))
            .h(px(36.))
            .px(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .rounded(px(8.))
            .cursor_pointer()
            .map(|row| {
                if selected {
                    row.bg(theme.selected)
                } else {
                    row.hover(|row| row.bg(theme.hover))
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.choices[ix].clone()),
            )
            .child(mark.when(selected, |mark| {
                mark.child(self.icons.draw(Icon::Check, 16., theme.accent))
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = ix;
                this.accept(cx);
            }))
    }

    fn body(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        match &self.input {
            Some(input) => div()
                .h(px(36.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .bg(theme.panel)
                .border_1()
                .border_color(theme.accent)
                .child(div().flex_1().min_w_0().child(input.clone())),
            None => div().mx(px(-8.)).child(
                div()
                    .id("plugin choices")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children((0..self.choices.len()).map(|ix| self.choice(ix, theme, cx))),
            ),
        }
    }
}

impl Render for PluginQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let cancel = action_button("Cancel", false, true, theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Answered(None))));
        let go_on = action_button("Continue", true, true, theme)
            .on_click(cx.listener(|this, _, _, cx| this.accept(cx)));
        div()
            .absolute()
            .inset_0()
            // Nothing below reacts to the mouse.
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .items_center()
            .justify_center()
            .rounded(rounding(window))
            .bg(black().opacity(0.55))
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(13.))
            .child(drop_in(
                div()
                    .debug_selector(|| "plugin question".into())
                    .w(px(WIDTH))
                    .p(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .rounded(px(12.))
                    .bg(theme.raised)
                    .shadow_lg()
                    .child(heading(self.title.clone()))
                    .child(div().line_height(px(20.)).child(self.text.clone()))
                    .child(self.body(theme, cx))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(cancel)
                            .child(go_on),
                    ),
                10.,
                "plugin question in",
            ))
    }
}

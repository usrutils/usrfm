// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Other drawings for single icons.

use std::path::PathBuf;

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, prelude::*, px};

use crate::explorer::Explorer;
use crate::icon::Icon;
use crate::theme::Theme;
use crate::widgets::{action_button, button, keyboard, problem, setting_label, setting_row, tip};

fn shown_name(icon: Icon) -> String {
    let name = icon.name();
    name[..1].to_uppercase() + &name[1..]
}

impl Explorer {
    pub(super) fn single_icons(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let single = &self.settings.icons.single;
        let changed = !single.is_empty();
        let reset = action_button("Reset all icons", false, changed, theme).when(changed, |all| {
            all.on_click(cx.listener(|this, _, _, cx| {
                this.change(|settings| settings.icons.single.clear(), cx);
            }))
        });
        let open = self.settings_view.single_icon;
        let icons = Icon::ALL.iter().map(|&icon| {
            let name = shown_name(icon);
            let is_open = open == Some(icon);
            let color = if single.contains_key(icon.name()) {
                theme.accent
            } else {
                theme.text
            };
            let drawing = self.icons.draw(icon, 18., color);
            tile(format!("icon {}", icon.name()), is_open, drawing, theme)
                .tooltip(tip(name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let view = &mut this.settings_view;
                    view.single_icon = (view.single_icon != Some(icon)).then_some(icon);
                    cx.notify();
                }))
        });
        let problems = self.icons.single_problems.iter();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded(px(12.))
            .bg(theme.raised)
            .child(
                setting_row()
                    .child(setting_label(
                        "Single icons",
                        "Click an icon to use another drawing for it. Changed ones are colored",
                        theme.muted,
                    ))
                    .child(reset),
            )
            .child(row().px(px(16.)).pb(px(14.)).children(icons))
            .children(problems.map(|text| {
                problem(text.clone(), theme)
                    .px(px(16.))
                    .pb(px(12.))
                    .text_size(px(12.))
            }))
            .children(open.map(|icon| self.icon_choices(icon, theme, cx)))
    }

    fn icon_choices(&self, icon: Icon, theme: Theme, cx: &mut Context<Self>) -> Div {
        let source = self.settings.icons.single.get(icon.name());
        let choose = |source: String, drawing: AnyElement, name: String, cx: &mut Context<Self>| {
            let chosen = self.settings.icons.single.get(icon.name()) == Some(&source);
            tile(format!("use {source}"), chosen, drawing, theme)
                .tooltip(tip(name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.replace_icon(icon, Some(source.clone()), cx);
                }))
        };
        // The drawings of the pack without the changes.
        let pack = self
            .packs
            .iter()
            .find(|pack| pack.id == self.settings.icons.pack);
        let style = &self.settings.icons.style;
        let mut from_pack = Vec::new();
        for &other in Icon::ALL.iter().filter(|other| **other != icon) {
            let drawing = match pack {
                Some(pack) => pack.style(style).draw(other, 18., theme.text),
                None => None,
            };
            let drawing = match drawing {
                Some(drawing) => drawing.into_any_element(),
                None => self.icons.draw(other, 18., theme.text),
            };
            from_pack.push(choose(other.name().into(), drawing, shown_name(other), cx));
        }
        let mut from_others = Vec::new();
        for other in self
            .packs
            .iter()
            .filter(|other| other.id != self.settings.icons.pack)
        {
            if let Some(drawing) = other.style(style).draw(icon, 18., theme.text) {
                let source = format!("{}:{}", other.id, icon.name());
                let drawing = drawing.into_any_element();
                from_others.push(choose(source, drawing, other.name.clone(), cx));
            }
        }
        let is_changed = source.is_some();
        let reset = action_button("Reset", false, is_changed, theme).when(is_changed, |reset| {
            reset.on_click(cx.listener(move |this, _, _, cx| this.replace_icon(icon, None, cx)))
        });
        let file = keyboard(button("Choose file…", theme), theme).on_click(cx.listener(
            |this, _, window, cx| {
                this.pick(false, "Use this icon", Self::use_icon_file, window, cx);
            },
        ));
        let part = |title: &'static str| {
            div()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(title)
        };
        let note = source.map_or("As in the pack".into(), |source| format!("Now: {source}"));
        div()
            .debug_selector(|| "icon choices".into())
            .m(px(8.))
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(8.))
            .bg(theme.panel)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(shown_name(icon))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme.muted)
                                    .child(note),
                            ),
                    )
                    .child(reset)
                    .child(file),
            )
            .child(part("The same icon from other packs"))
            .child(row().children(from_others))
            .child(part("Another icon from this pack"))
            .child(row().children(from_pack))
    }

    fn replace_icon(&mut self, icon: Icon, source: Option<String>, cx: &mut Context<Self>) {
        self.change(
            |settings| {
                let single = &mut settings.icons.single;
                match &source {
                    Some(source) => single.insert(icon.name().into(), source.clone()),
                    None => single.remove(icon.name()),
                };
            },
            cx,
        );
    }

    fn use_icon_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(icon) = self.settings_view.single_icon else {
            return;
        };
        match path.to_str() {
            Some(path) if crate::icon::is_picture(path) => {
                self.replace_icon(icon, Some(path.into()), cx);
            }
            _ => self.report("An icon has to be an SVG or PNG file.".into(), cx),
        }
    }
}

fn row() -> Div {
    div().flex().flex_wrap().gap(px(4.))
}

fn tile(id: String, chosen: bool, drawing: AnyElement, theme: Theme) -> Stateful<Div> {
    let id = SharedString::from(id);
    let tile = div()
        .id(id.clone())
        .debug_selector(|| id.to_string())
        .size(px(36.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .when(chosen, |tile| tile.bg(theme.selected))
        .when(!chosen, |tile| tile.hover(|tile| tile.bg(theme.hover)))
        .child(drawing);
    keyboard(tile, theme)
}

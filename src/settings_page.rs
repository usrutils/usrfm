// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The settings page. Everything here can also be edited in the settings file.

use gpui::{
    AnyElement, Context, Div, MouseButton, MouseDownEvent, PathPromptOptions, Pixels, Point,
    SharedString, Stateful, canvas, deferred, div, prelude::*, px, relative,
};

use crate::explorer::{Explorer, page_body, section};
use crate::icon::{CUSTOM, Icon};
use crate::settings::{FILL, IconSettings, SIZE, THICKNESS};
use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    Size,
    Thickness,
    Fill,
}

impl Slider {
    fn name(self) -> &'static str {
        match self {
            Self::Size => "Size",
            Self::Thickness => "Thickness",
            Self::Fill => "Fill strength",
        }
    }

    fn range(self) -> (f32, f32) {
        match self {
            Self::Size => SIZE,
            Self::Thickness => THICKNESS,
            Self::Fill => FILL,
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::Size => 1.,
            Self::Thickness => 0.1,
            Self::Fill => 0.05,
        }
    }

    fn text(self, value: f32) -> String {
        match self {
            Self::Size => format!("{value:.0} px"),
            Self::Thickness => format!("{value:.1} px"),
            Self::Fill => format!("{:.0} %", value * 100.),
        }
    }

    fn set(self, icons: &mut IconSettings, value: f32) {
        match self {
            Self::Size => icons.size = value,
            Self::Thickness => icons.thickness = Some(value),
            Self::Fill => icons.fill = Some(value),
        }
    }

    /// The value at `part` of the track, between 0 and 1.
    pub fn value_at(self, part: f32) -> f32 {
        let (min, max) = self.range();
        let value = min + part.clamp(0., 1.) * (max - min);
        ((value / self.step()).round() * self.step()).clamp(min, max)
    }
}

const PREVIEW: [Icon; 12] = [
    Icon::Folder,
    Icon::Home,
    Icon::Documents,
    Icon::Downloads,
    Icon::Pictures,
    Icon::Music,
    Icon::Videos,
    Icon::Code,
    Icon::Archive,
    Icon::Disk,
    Icon::Usb,
    Icon::Settings,
];

impl Explorer {
    pub fn move_slider(&mut self, slider: Slider, at: Point<Pixels>, cx: &mut Context<Self>) {
        let bounds = self.slider_bounds[slider as usize].get();
        if bounds.size.width <= px(0.) {
            return;
        }
        let value = slider.value_at((at.x - bounds.left()) / bounds.size.width);
        self.change(|settings| slider.set(&mut settings.icons, value), cx);
    }

    pub fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging.take().is_some() {
            self.save_settings(cx);
        }
    }

    /// Thickness and fill belong to one pack, so a new pack starts as it was drawn.
    pub fn choose_pack(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.menu_open = false;
        self.change(
            |settings| {
                let default = IconSettings::default();
                let icons = &mut settings.icons;
                icons.style = if id == default.pack {
                    default.style
                } else {
                    String::new()
                };
                icons.pack = id.into();
                icons.thickness = None;
                icons.fill = None;
            },
            cx,
        );
        self.save_settings(cx);
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        self.menu_open = false;
        cx.notify();
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use as icon pack".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |this, cx| match picked {
                Ok(Ok(Some(mut dirs))) if !dirs.is_empty() => {
                    let dir = dirs.swap_remove(0);
                    this.change(|settings| settings.icons.custom = Some(dir), cx);
                    this.choose_pack(CUSTOM, cx);
                }
                Ok(Err(error)) => {
                    this.icons.error = Some(format!("Cannot open the folder picker: {error}"));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub fn settings_page(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let icons = &self.settings.icons;
        let pack = self.packs.iter().find(|pack| pack.id == icons.pack);

        let mut controls = div().flex().flex_col().gap(px(16.)).child(row(
            "Icon pack",
            self.pack_menu(theme, cx),
            theme,
        ));
        if let Some(pack) = pack.filter(|pack| pack.styles.len() > 1) {
            let current = &pack.style(&icons.style).name;
            let mut styles = div().flex().flex_wrap().gap(px(6.));
            for style in &pack.styles {
                let name = style.name.clone();
                styles = styles.child(
                    button(style.name.clone(), style.name == *current, theme).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.change(|settings| settings.icons.style = name.clone(), cx);
                            this.save_settings(cx);
                        }),
                    ),
                );
            }
            controls = controls.child(row("Style", styles, theme));
        }
        controls = controls.child(self.slider(Slider::Size, self.icons.size, theme, cx));
        if let Some(value) = self.icons.thickness {
            let value = icons.thickness.unwrap_or(value);
            controls = controls.child(self.slider(Slider::Thickness, value, theme, cx));
        }
        if let Some(value) = self.icons.fill {
            let value = icons.fill.unwrap_or(value);
            controls = controls.child(self.slider(Slider::Fill, value, theme, cx));
        }
        if icons.thickness.is_some() || icons.fill.is_some() {
            controls = controls.child(row(
                "",
                div()
                    .flex()
                    .child(
                        button("Reset to original", false, theme).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.change(
                                    |settings| {
                                        settings.icons.thickness = None;
                                        settings.icons.fill = None;
                                    },
                                    cx,
                                );
                                this.save_settings(cx);
                            },
                        )),
                    ),
                theme,
            ));
        }

        let mut preview = div()
            .p(px(16.))
            .flex()
            .flex_wrap()
            .gap(px(18.))
            .rounded(px(8.))
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border);
        for icon in PREVIEW {
            let color = if icon == Icon::Folder {
                theme.accent
            } else {
                theme.text
            };
            preview = preview.child(self.icons.draw(icon, self.icons.size * 1.4, color));
        }
        let credit = match pack {
            Some(pack) => format!("{} by {}, {}", pack.name, pack.author, pack.license),
            None => icons
                .custom
                .as_ref()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default(),
        };
        controls = controls
            .child(preview)
            .child(div().text_xs().text_color(theme.muted).child(credit))
            .children(self.icons.error.clone().map(|error| problem(error, theme)));

        let hidden = self.settings.show_hidden;
        let recent = self.settings.recent;
        let general = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(row(
                "Hidden files",
                switch("show hidden", hidden, theme).on_click(cx.listener(|this, _, _, cx| {
                    this.change(|settings| settings.show_hidden = !settings.show_hidden, cx);
                    this.save_settings(cx);
                })),
                theme,
            ))
            .child(row(
                "Recent folders",
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(switch("recent", recent, theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.change(|settings| settings.recent = !settings.recent, cx);
                            this.save_settings(cx);
                        },
                    )))
                    .child(
                        button("Clear", false, theme)
                            .on_click(cx.listener(|this, _, _, cx| this.clear_recent(cx))),
                    ),
                theme,
            ));

        let file = self.paths.as_ref().map(|paths| {
            let path = paths.settings.clone();
            let shown = path.display().to_string();
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.muted)
                        .child(shown),
                )
                .when(path.exists(), |row| {
                    row.child(
                        button("Edit", false, theme)
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&path))),
                    )
                })
        });

        page_body("settings page")
            .children(
                self.settings_error.clone().map(|error| {
                    problem(format!("The settings file has a problem:\n{error}"), theme)
                }),
            )
            .child(section("Icons", controls))
            .child(section("General", general))
            .children(file.map(|file| section("Settings file", file)))
            .into_any_element()
    }

    fn pack_menu(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.settings.icons.pack.as_str();
        let name = match self.packs.iter().find(|pack| pack.id == id) {
            Some(pack) => pack.name.clone(),
            None if id == CUSTOM => "Your own".into(),
            None => id.to_string(),
        };
        div()
            .relative()
            .w(px(260.))
            .child(
                div()
                    .id("pack menu")
                    .debug_selector(|| "pack menu".into())
                    .h(px(34.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(6.))
                    .bg(theme.sidebar)
                    .border_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .hover(|button| button.bg(theme.hover))
                    .child(name)
                    .child(
                        self.icons
                            .draw(Icon::Chevron, 14., theme.muted)
                            .with_transformation(gpui::Transformation::rotate(gpui::percentage(
                                0.25,
                            ))),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = !this.menu_just_closed;
                        cx.notify();
                    })),
            )
            .when(self.menu_open, |menu| {
                menu.child(deferred(self.pack_list(theme, cx)).with_priority(1))
            })
    }

    fn pack_list(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.settings.icons.pack.as_str();
        let item = |id: SharedString, name: SharedString, selected: bool| {
            div()
                .debug_selector(|| format!("pack {id}"))
                .id(id)
                .h(px(32.))
                .flex_none()
                .px(px(10.))
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|item| item.bg(theme.hover))
                .child(name)
                .when(selected, |item| {
                    item.child(self.icons.draw(Icon::Check, 14., theme.accent))
                })
        };
        let mut list = div()
            .id("packs")
            .max_h(px(300.))
            .flex()
            .flex_col()
            .overflow_y_scroll();
        for pack in &self.packs {
            let id = pack.id;
            list = list.child(
                item(id.into(), pack.name.clone().into(), id == current)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_pack(id, cx))),
            );
        }
        div()
            .absolute()
            .top(px(38.))
            .left_0()
            .w_full()
            .p(px(4.))
            .flex()
            .flex_col()
            .occlude()
            .rounded(px(8.))
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu_open = false;
                this.menu_just_closed = true;
                cx.notify();
            }))
            .child(list)
            // Outside the scrolling list, so it is always visible.
            .child(div().h(px(1.)).flex_none().my(px(4.)).bg(theme.border))
            .child(
                item(CUSTOM.into(), "Add your own…".into(), current == CUSTOM)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx))),
            )
    }

    fn slider(
        &self,
        slider: Slider,
        value: f32,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (min, max) = slider.range();
        let part = ((value - min) / (max - min)).clamp(0., 1.);
        let bounds = self.slider_bounds[slider as usize].clone();
        let track = div()
            .id(slider.name())
            .debug_selector(|| slider.name().into())
            .relative()
            .w(px(260.))
            .h(px(24.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(theme.track)
                    .child(
                        div()
                            .h_full()
                            .w(relative(part))
                            .rounded_full()
                            .bg(theme.accent),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(part))
                    .ml(px(-8.))
                    .size(px(16.))
                    .rounded_full()
                    .bg(theme.text)
                    .border_2()
                    .border_color(theme.background),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.dragging = Some(slider);
                    this.move_slider(slider, event.position, cx);
                }),
            );
        let text = div().text_color(theme.muted).child(slider.text(value));
        row(
            slider.name(),
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(track)
                .child(text),
            theme,
        )
    }
}

fn row(name: &'static str, control: impl IntoElement, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(px(34.))
        .child(
            div()
                .w(px(150.))
                .flex_none()
                .text_color(theme.muted)
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(control))
}

fn button(name: impl Into<SharedString>, selected: bool, theme: Theme) -> Stateful<Div> {
    let name = name.into();
    div()
        .debug_selector(|| format!("button {name}"))
        .id(name.clone())
        .h(px(30.))
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(6.))
        .border_1()
        .cursor_pointer()
        .map(|button| {
            if selected {
                button.bg(theme.selected).border_color(theme.accent)
            } else {
                button
                    .bg(theme.sidebar)
                    .border_color(theme.border)
                    .hover(|button| button.bg(theme.hover))
            }
        })
        .child(name)
}

fn switch(id: &'static str, on: bool, theme: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| id.into())
        .w(px(40.))
        .h(px(22.))
        .p(px(3.))
        .flex()
        .rounded_full()
        .cursor_pointer()
        .bg(if on { theme.accent } else { theme.track })
        .when(on, |switch| switch.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(if on {
            theme.background
        } else {
            theme.text
        }))
}

fn problem(text: String, theme: Theme) -> Div {
    div().text_color(theme.danger).child(text)
}

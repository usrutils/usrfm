// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The icon settings, with a small window that shows every change.

use std::path::PathBuf;

use gpui::{
    Anchor, AnyElement, Context, Div, KeyDownEvent, SharedString, Stateful, anchored, canvas,
    deferred, div, point, prelude::*, px, relative,
};

use super::slider::Slider;
use crate::explorer::Explorer;
use crate::icon::{CUSTOM, DEFAULT_SIZE, Icon, Pack};
use crate::settings::{IconColors, IconSettings};
use crate::theme::Theme;
use crate::widgets::{
    action_button, button, code_block, keyboard, mono, problem, segment, segments, setting_label,
    setting_row, settings_panel, wide_setting,
};

const PROBLEMS_SHOWN: usize = 4;

const FORMATS: [(&str, &str); 4] = [
    (
        "Folder of SVG files",
        "One file for each icon, like folder.svg, home.svg and file.svg, drawn in one color.",
    ),
    (
        "Folder with pack.toml",
        "The same, and the file pack.toml says who made the pack and which styles it has.",
    ),
    (
        "Iconify JSON file",
        "A whole set in one file. The Iconify project has over a hundred of them.",
    ),
    (
        "Linux icon theme",
        "A theme for the whole desktop, such as Papirus or Breeze.",
    ),
];

impl Explorer {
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
    }

    fn choose_custom(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.change(|settings| settings.icons.custom = Some(path), cx);
        self.choose_pack(CUSTOM, cx);
    }

    pub(super) fn icon_settings(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let icons = &self.settings.icons;
        let pack = self.packs.iter().find(|pack| pack.id == icons.pack);

        let own = icons.pack == CUSTOM;
        let label = match &self.icons.error {
            Some(error) if !own => setting_label("Pack", error.clone(), theme.danger),
            _ => setting_label("Pack", "For the whole window", theme.muted),
        };
        let mut rows = vec![
            setting_row()
                .child(label)
                .child(self.pack_menu(narrow, theme, cx))
                .into_any_element(),
        ];
        if own {
            rows.extend(self.own_pack(narrow, theme, cx));
        }
        if let Some(pack) = pack.filter(|pack| pack.styles.len() > 1) {
            rows.push(self.styles(pack, narrow, theme, cx).into_any_element());
        }
        let note = match icons.colors {
            IconColors::Auto => "Colorful icons keep their colors",
            IconColors::Theme => "One color for each icon",
            IconColors::Original => "Icons look as they were drawn",
        };
        let colors = self.choice(
            &[
                ("Auto", IconColors::Auto),
                ("Theme colors", IconColors::Theme),
                ("Original colors", IconColors::Original),
            ],
            icons.colors,
            |settings, colors| settings.icons.colors = colors,
            theme,
            cx,
        );
        rows.push(wide_setting("Colors", note, colors, narrow, theme).into_any_element());
        let sliders = [
            (Slider::Size, Some(self.icons.size)),
            (
                Slider::Thickness,
                self.icons
                    .thickness
                    .map(|own| icons.thickness.unwrap_or(own)),
            ),
            (
                Slider::Fill,
                self.icons.fill.map(|own| icons.fill.unwrap_or(own)),
            ),
        ];
        for (slider, value) in sliders {
            if let Some(value) = value {
                rows.push(
                    self.slider(slider, value, narrow, theme, cx)
                        .into_any_element(),
                );
            }
        }

        let credit = pack.map(|pack| format!("{} by {}, {}", pack.name, pack.author, pack.license));
        let changed =
            icons.size != DEFAULT_SIZE || icons.thickness.is_some() || icons.fill.is_some();
        let reset =
            action_button("Reset to original", false, changed, theme).when(changed, |button| {
                button.on_click(cx.listener(|this, _, _, cx| {
                    this.change(
                        |settings| {
                            settings.icons.size = DEFAULT_SIZE;
                            settings.icons.thickness = None;
                            settings.icons.fill = None;
                        },
                        cx,
                    );
                }))
            });
        let footer = setting_row()
            .child(
                div()
                    .children(credit)
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(theme.muted),
            )
            .child(reset);
        rows.push(footer.into_any_element());

        let mut parts = vec![
            self.preview(narrow, theme).into_any_element(),
            settings_panel(rows, theme).into_any_element(),
            self.single_icons(theme, cx).into_any_element(),
        ];
        if own {
            parts.push(formats(narrow, theme).into_any_element());
        }
        parts
    }

    /// Where the own pack is and what usrfm found in it.
    fn own_pack(&self, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let picker = |name: &'static str, folder: bool, cx: &mut Context<Self>| {
            keyboard(button(name, theme), theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.pick(folder, "Use as icon pack", Self::choose_custom, window, cx);
                },
            ))
        };
        let buttons = div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .child(picker("Choose folder…", true, cx))
            .child(picker("Choose file…", false, cx));
        let path = self.settings.icons.custom.as_ref();
        // Without a pack this describes Phosphor, which stands in for it.
        let info = (path.is_some() && self.icons.error.is_none()).then_some(&self.icons.info);
        let note = match path {
            Some(_) => info.map_or("Phosphor is shown instead", |info| info.format),
            None => "Nothing chosen yet, so you see Phosphor",
        };
        let mut facts = Vec::new();
        let mut problems: Vec<String> = Vec::new();
        if let Some(info) = info {
            let mut credit = info.name.clone();
            if let Some(author) = &info.author {
                credit += &format!(" by {author}");
            }
            if let Some(license) = &info.license {
                credit += &format!(", {license}");
            }
            facts.push(credit);
            let mut found = format!("{} of {} icons found", info.found, Icon::ALL.len());
            if info.own > 0 {
                found += &format!(", and {} for single file types", info.own);
            }
            facts.push(found);
            if !info.missing.is_empty() {
                facts.push(format!("From Phosphor: {}", info.missing.join(", ")));
            }
            problems.extend(info.problems.iter().take(PROBLEMS_SHOWN).cloned());
            let more = info.problems.len().saturating_sub(PROBLEMS_SHOWN);
            if more > 0 {
                problems.push(format!("And {more} more"));
            }
        } else if path.is_some() {
            problems.extend(self.icons.error.clone());
        }
        let details = div()
            .px(px(16.))
            .pb(px(14.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(path.map(|path| code_block(path.display().to_string(), theme)))
            .children(
                problems
                    .into_iter()
                    .map(|error| problem(error, theme).text_size(px(12.))),
            )
            .children(
                facts
                    .into_iter()
                    .map(|fact| div().text_size(px(12.)).text_color(theme.muted).child(fact)),
            );
        let mut rows = vec![
            div()
                .child(wide_setting("Your icons", note, buttons, narrow, theme))
                .when(path.is_some(), |row| row.child(details))
                .into_any_element(),
        ];
        let styles = info.map(|info| info.styles.as_slice()).unwrap_or_default();
        if styles.len() > 1 {
            let used = &self.icons.info.style;
            let styles = styles.iter().map(|name| {
                let set = name.clone();
                segment(name.clone(), name == used, theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.change(|settings| settings.icons.style = set.clone(), cx);
                    },
                ))
            });
            let styles = segments(theme).flex_wrap().children(styles);
            rows.push(
                wide_setting("Style", "As offered by the pack", styles, narrow, theme)
                    .into_any_element(),
            );
        }
        let themes = self.settings_view.icon_themes.clone();
        if !themes.is_empty() {
            let current = path;
            let themes = themes.into_iter().map(|(name, path)| {
                let chosen = current == Some(&path);
                let id = SharedString::from(format!("theme {}", path.display()));
                let theme_button = div()
                    .debug_selector(|| format!("icon theme {name}"))
                    .id(id)
                    .h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(if chosen { theme.selected } else { theme.hover })
                    .when(!chosen, |button| {
                        button.hover(|button| button.bg(theme.track))
                    })
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.choose_custom(path.clone(), cx);
                    }));
                keyboard(theme_button, theme)
            });
            let list = div()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child("Installed icon themes")
                .child(div().flex().flex_wrap().gap(px(6.)).children(themes));
            rows.push(list.into_any_element());
        }
        rows
    }

    /// A small usrfm window. Its height is fixed, so the sliders below stay under the mouse.
    pub(super) fn preview(&self, narrow: bool, theme: Theme) -> Div {
        let places = [
            ("Home", Icon::Home),
            ("Documents", Icon::Documents),
            ("Downloads", Icon::Downloads),
            ("Videos", Icon::Videos),
            ("System", Icon::Disk),
        ];
        let sidebar = div()
            .w(px(if narrow { 132. } else { 156. }))
            .flex_none()
            .py(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(places.into_iter().enumerate().map(|(ix, (name, icon))| {
                let color = if ix == 0 { theme.accent } else { theme.muted };
                div()
                    .h(px(36.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .map(|item| {
                        if ix == 0 {
                            item.bg(theme.hover)
                        } else {
                            item.text_color(theme.muted)
                        }
                    })
                    .child(self.icons.draw(icon, 18., color))
                    .child(div().min_w_0().truncate().child(name))
            }));

        let files = [
            ("Projects", "", Icon::Folder),
            ("sunset.jpg", "2.4 MB", Icon::Pictures),
            ("morning.flac", "31.8 MB", Icon::Music),
            ("main.rs", "4.1 kB", Icon::Code),
            ("backup.zip", "96.0 MB", Icon::Archive),
        ];
        let look = &self.settings.appearance;
        let row_height = look.row_height.max(self.icons.size + 8.);
        let list = div()
            .flex_1()
            .min_w_0()
            .p(px(4.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .children(
                files
                    .into_iter()
                    .enumerate()
                    .map(|(ix, (name, size, icon))| {
                        div()
                            .h(px(row_height))
                            .flex_none()
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .rounded(px(6.))
                            .when(ix == 1, |row| row.bg(theme.selected))
                            .child(self.icons.draw(icon, 20., theme.of_icon(icon)))
                            .child(div().flex_1().min_w_0().truncate().child(name))
                            .child(
                                mono(size)
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(if ix == 1 { theme.text } else { theme.muted }),
                            )
                    }),
            );

        let tiles = [("Pictures", Icon::Pictures), ("Music", Icon::Music)];
        let tiles = div()
            .w(px(116.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(tiles.map(|(name, icon)| {
                div()
                    .flex_1()
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .rounded(px(8.))
                    .bg(theme.raised)
                    .child(self.icons.draw(icon, 30., theme.of_icon(icon)))
                    .child(div().truncate().child(name))
            }));

        div()
            .debug_selector(|| "preview".into())
            .text_size(px(look.font_size))
            .h(px(228.))
            .flex_none()
            .p(px(8.))
            .flex()
            .gap(px(8.))
            .overflow_hidden()
            .rounded(px(12.))
            .bg(theme.frame)
            .border_1()
            .border_color(theme.border)
            .child(sidebar)
            .child(list)
            .when(!narrow, |preview| preview.child(tiles))
    }

    fn styles(&self, pack: &Pack, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Div {
        let current = &pack.style(&self.settings.icons.style).name;
        let mut styles = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .when(!narrow, |styles| styles.justify_end());
        for style in &pack.styles {
            let name = style.name.clone();
            let selected = style.name == *current;
            let color = if selected { theme.accent } else { theme.text };
            let tile = div()
                .debug_selector(|| format!("button {}", style.name))
                .id(SharedString::from(style.name.clone()))
                .min_w(px(76.))
                .h(px(62.))
                .px(px(8.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(8.))
                .border_1()
                .cursor_pointer()
                .map(|tile| {
                    if selected {
                        tile.bg(theme.selected).border_color(theme.accent)
                    } else {
                        tile.bg(theme.panel)
                            .border_color(theme.border)
                            .text_color(theme.muted)
                            .hover(|tile| tile.bg(theme.hover).text_color(theme.text))
                    }
                })
                .children(style.draw(Icon::Folder, 22., color))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(14.))
                        .child(style.name.clone()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(|settings| settings.icons.style = name.clone(), cx);
                }));
            styles = styles.child(keyboard(tile, theme));
        }
        setting_row()
            .when(narrow, |row| row.flex_col().items_start().gap(px(10.)))
            .child(div().flex_none().child("Style"))
            .child(styles)
    }

    fn pack_menu(&self, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Div {
        let id = self.settings.icons.pack.as_str();
        let name = match self.packs.iter().find(|pack| pack.id == id) {
            Some(pack) => pack.name.clone(),
            None if id == CUSTOM => "Your own".into(),
            None => id.to_string(),
        };
        let width = if narrow { 210. } else { 300. };
        let bounds = self.settings_view.pack_button.clone();
        let button = div()
            .id("pack menu")
            .debug_selector(|| "pack menu".into())
            .h(px(36.))
            .px(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(8.))
            .bg(theme.hover)
            .cursor_pointer()
            .hover(|button| button.bg(theme.track))
            .child(div().min_w_0().truncate().child(name))
            .child(self.icons.draw_rotated(Icon::Chevron, 14., theme.muted, 1))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu_open = !this.menu_open && !this.menu_just_closed;
                cx.notify();
            }));
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.menu_open = false;
                    cx.notify();
                }
            }))
            .child(
                canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(keyboard(button, theme))
            .when(self.menu_open, |menu| {
                let list = anchored()
                    .anchor(Anchor::TopLeft)
                    .attach(self.settings_view.pack_button.get(), Anchor::BottomLeft)
                    .offset(point(px(0.), px(6.)))
                    .snap_to_window_with_margin(px(12.))
                    .child(self.pack_list(width, theme, cx));
                menu.child(deferred(list).with_priority(1))
            })
    }

    fn pack_list(&self, width: f32, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let current = self.settings.icons.pack.as_str();
        let sample = [Icon::Folder, Icon::Documents, Icon::Pictures, Icon::Music];
        let item = |id: SharedString, name: SharedString, selected: bool| {
            let item = div()
                .debug_selector(|| format!("pack {id}"))
                .id(id)
                .h(px(34.))
                .flex_none()
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(7.))
                .bg(theme.raised)
                .cursor_pointer()
                .hover(|item| item.bg(theme.hover))
                .when(selected, |item| item.text_color(theme.accent))
                .child(div().flex_1().min_w_0().truncate().child(name));
            keyboard(item, theme)
        };
        let mut list = div()
            .id("packs")
            // Half a row at the end shows that there is more.
            .max_h(px(34. * 6.5))
            .flex()
            .flex_col()
            .overflow_y_scroll();
        for pack in &self.packs {
            let id = pack.id;
            let default = IconSettings::default();
            let style = pack.style(if id == default.pack {
                &default.style
            } else {
                ""
            });
            let color = if id == current {
                theme.accent
            } else {
                theme.muted
            };
            list = list.child(
                item(id.into(), pack.name.clone().into(), id == current)
                    .children(
                        sample
                            .map(|icon| style.draw(icon, 18., color))
                            .into_iter()
                            .flatten()
                            .take(if width < 250. { 2 } else { 4 }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_pack(id, cx))),
            );
        }
        div()
            .id("pack list")
            .debug_selector(|| "pack list".into())
            .w(px(width))
            .p(px(6.))
            .flex()
            .flex_col()
            .occlude()
            .rounded(px(12.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.track)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu_open = false;
                this.menu_just_closed = true;
                cx.notify();
            }))
            .child(list)
            // Outside the scrolling list, so it is always visible.
            .child(div().h(px(1.)).flex_none().my(px(6.)).bg(theme.border))
            .child(
                item(CUSTOM.into(), "Add your own…".into(), current == CUSTOM)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_pack(CUSTOM, cx))),
            )
    }
}

fn formats(narrow: bool, theme: Theme) -> Div {
    let formats = FORMATS.map(|(name, note)| {
        div()
            .flex()
            .gap(px(if narrow { 2. } else { 16. }))
            .when(narrow, |row| row.flex_col())
            .child(
                div()
                    .flex_none()
                    .when(!narrow, |name| name.w(px(150.)))
                    .child(name),
            )
            .child(
                div()
                    .min_w_0()
                    .when(!narrow, |note| note.flex_1())
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(note),
            )
    });
    let rows = vec![
        setting_row()
            .child(setting_label(
                "What can be an icon pack",
                "Icons that a pack does not have come from Phosphor.",
                theme.muted,
            ))
            .into_any_element(),
        div()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .line_height(relative(1.35))
            .children(formats)
            .into_any_element(),
    ];
    settings_panel(rows, theme)
}

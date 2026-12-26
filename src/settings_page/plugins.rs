// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The plugins that were found, and which columns the details view shows.

use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, div, prelude::*, px, relative};

use crate::explorer::{Explorer, Page, column_name};
use crate::icon::Icon;
use crate::keymap;
use crate::parts::{self, Info, PARTS};
use crate::plugins::{self, ColumnInfo, Found, Plugin, State};
use crate::settings::{Column, Settings};
use crate::theme::Theme;
use crate::widgets::{
    button, code_block, keyboard, mono, setting_label, setting_row, settings_panel, switch,
};

/// Someone who switches a column on wants to see it. It can be hidden like the others.
fn show_columns(settings: &mut Settings, columns: impl IntoIterator<Item = ColumnInfo>) {
    let shown = &mut settings.columns.shown;
    for column in columns.into_iter().map(|info| Column::Plugin(info.column)) {
        if !shown.contains(&column) {
            shown.push(column);
        }
    }
}

fn title(text: &'static str) -> Div {
    div().px(px(16.)).font_weight(FontWeight::BOLD).child(text)
}

const GUIDE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/docs/plugins.md");
/// Lines of a log that are shown.
const LOG_LINES: usize = 12;

impl Explorer {
    fn switch_plugin(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        let found = self.plugin_host().read(cx).found.clone();
        let plugins = found.iter().filter(|found| &*found.id == id);
        let columns: Vec<_> = plugins
            .filter_map(|found| found.plugin.as_ref().ok())
            .flat_map(|plugin| plugin.columns.clone())
            .collect();
        // At once, like a program that is started. The other windows have to know, too.
        self.change_now(
            |settings| {
                let list = &mut settings.plugins.on;
                list.retain(|known| known != id);
                if on {
                    list.push(id.into());
                    show_columns(settings, columns.clone());
                }
            },
            cx,
        );
    }

    fn open_plugin_folder(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self
            .plugin_host()
            .read(cx)
            .dir()
            .map(|dir| dir.to_path_buf())
        else {
            return;
        };
        match std::fs::create_dir_all(&dir) {
            Ok(()) => self.go(Page::Folder(dir), cx),
            Err(error) => {
                let problem = format!("Cannot create {}: {error}", dir.display());
                self.settings_problem(problem, cx);
            }
        }
    }

    pub(super) fn plugin_settings(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut parts = vec![
            title("Comes with usrfm").into_any_element(),
            self.part_rows(theme, cx),
            title("Your plugins").mt(px(12.)).into_any_element(),
        ];
        let host = self.plugin_host();
        let host = host.read(cx);
        let Some(dir) = host.dir().map(|dir| dir.display().to_string()) else {
            let text = "This system has no folder for settings, so there is no place for plugins.";
            parts.push(crate::widgets::problem(text.into(), theme).into_any_element());
            return parts;
        };
        if let Some(error) = &host.error {
            parts.push(crate::widgets::problem(error.clone(), theme).into_any_element());
            return parts;
        }
        if !host.is_loaded {
            return parts;
        }
        let found = host.found.clone();
        if found.is_empty() {
            parts.push(self.no_plugins(theme, cx).into_any_element());
        } else {
            let intro = div()
                .px(px(16.))
                .line_height(relative(1.5))
                .text_color(theme.muted)
                .child(
                    "A plugin can do everything you can do on this computer, so only switch on what \
                     you trust.",
                );
            parts.push(intro.into_any_element());
            let rows = found
                .iter()
                .map(|found| self.plugin_row(found, narrow, theme, cx).into_any_element())
                .collect();
            parts.push(settings_panel(rows, theme).into_any_element());
        }
        let path = mono(dir)
            .text_size(px(12.))
            .text_color(theme.muted)
            .truncate();
        let empty = found.is_empty();
        let buttons = div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .child(
                keyboard(button("Reload", theme), theme).on_click(cx.listener(|this, _, _, cx| {
                    this.plugin_host().update(cx, |host, cx| host.reload(cx));
                })),
            )
            .when(!empty, |buttons| {
                buttons.child(self.open_folder_button(theme, cx))
            });
        let guide = div()
            .id("plugin guide")
            .debug_selector(|| "plugin guide".into())
            .flex_none()
            .rounded(px(4.))
            .bg(theme.panel)
            .cursor_pointer()
            .text_color(theme.accent)
            .hover(|link| link.underline())
            .child("How to write a plugin")
            .on_click(|_, _, cx| cx.open_url(GUIDE));
        let folder = div()
            .flex()
            .items_center()
            .gap(px(24.))
            .px(px(16.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child("Each plugin is a folder in here. To install one, copy it there.")
                    .child(path)
                    .when(!empty, |text| {
                        text.child(div().flex().child(keyboard(guide, theme)))
                    }),
            )
            .child(buttons);
        parts.push(folder.into_any_element());
        parts
    }

    /// A switch for each part of usrfm that not everyone needs.
    fn part_rows(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let row = |info: &'static Info| {
            let on = parts::is_on(info.part);
            let toggle = switch(format!("switch part {}", info.id), on, theme);
            let color = if on { theme.accent } else { theme.muted };
            setting_row()
                .gap(px(16.))
                .child(self.icons.draw(info.icon, 18., color))
                .child(setting_label(info.name, info.text, theme.muted))
                .child(
                    keyboard(toggle, theme).on_click(cx.listener(move |this, _, _, cx| {
                        this.change_now(
                            |settings| {
                                parts::switch(info, !on, &mut settings.plugins);
                                if !on {
                                    show_columns(settings, info.column);
                                }
                            },
                            cx,
                        );
                    })),
                )
                .into_any_element()
        };
        settings_panel(PARTS.iter().map(row).collect(), theme).into_any_element()
    }

    fn open_folder_button(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        keyboard(button("Open folder", theme), theme)
            .on_click(cx.listener(|this, _, _, cx| this.open_plugin_folder(cx)))
    }

    fn no_plugins(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let guide = keyboard(button("How to write one", theme), theme)
            .on_click(|_, _, cx| cx.open_url(GUIDE));
        div()
            .debug_selector(|| "no plugins".into())
            .px(px(24.))
            .py(px(48.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .bg(theme.raised)
            .child(self.icons.draw(Icon::Usb, 40., theme.accent))
            .child(
                div()
                    .mt(px(6.))
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("No plugins yet"),
            )
            .child(
                div()
                    .max_w(px(420.))
                    .text_center()
                    .line_height(relative(1.5))
                    .text_color(theme.muted)
                    .child(
                        "Plugins add actions, columns and previews. You can write one in any \
                         language.",
                    ),
            )
            .child(
                div()
                    .mt(px(10.))
                    .flex()
                    .gap(px(8.))
                    .child(self.open_folder_button(theme, cx))
                    .child(guide),
            )
    }

    fn plugin_row(&self, found: &Found, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Div {
        let id = found.id.clone();
        let row = div()
            .debug_selector(|| format!("plugin {id}"))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.));
        let plugin = match &found.plugin {
            Ok(plugin) => plugin,
            Err(problem) => {
                return row
                    .child(self.plugin_title(&found.id, "", "", theme))
                    .child(crate::widgets::problem(problem.clone(), theme).text_size(px(12.)));
            }
        };
        let host = self.plugin_host();
        let host = host.read(cx);
        let (state, on) = (host.state(&id), host.is_on(&id));
        let has_log = on && host.has_log(&id);
        let is_open = has_log && self.settings_view.plugin_logs.contains(&id);
        let log = is_open.then(|| {
            let lines = host.log(&id);
            lines[lines.len().saturating_sub(LOG_LINES)..].join("\n")
        });
        let toggle = {
            let id = id.clone();
            keyboard(switch(format!("switch plugin {id}"), on, theme), theme)
                .on_click(cx.listener(move |this, _, _, cx| this.switch_plugin(&id, !on, cx)))
        };
        let head = div()
            .flex()
            .items_start()
            .gap(px(24.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(self.plugin_title(&plugin.name, &plugin.version, &plugin.author, theme))
                    .when(!plugin.description.is_empty(), |text| {
                        text.child(
                            div()
                                .line_height(relative(1.4))
                                .text_color(theme.muted)
                                .child(plugin.description.clone()),
                        )
                    }),
            )
            .child(toggle);
        let word = match &state {
            State::Off => None,
            State::Ready => Some(("Ready", theme.track)),
            State::Running => Some(("Running", theme.accent)),
            State::Trouble(_) => Some(("Had a problem", theme.danger)),
            State::GaveUp(_) => Some(("Switched off for now", theme.danger)),
        };
        let link = |name: &'static str| {
            keyboard(
                div()
                    .id(gpui::SharedString::from(format!("{name} {id}")))
                    .debug_selector(|| format!("{name} {id}"))
                    .flex_none()
                    .rounded(px(4.))
                    .bg(theme.raised)
                    .cursor_pointer()
                    .text_color(theme.muted)
                    .hover(|link| link.text_color(theme.text)),
                theme,
            )
        };
        let log_id = id.clone();
        let foot = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(20.))
            .gap_y(px(6.))
            .text_size(px(12.))
            .children(word.map(|(word, color)| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(8.)).rounded_full().bg(color))
                    .child(word)
            }))
            .when(has_log, |foot| {
                let name = if is_open { "Hide log" } else { "Show log" };
                foot.child(link("log").child(name).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        let open = &mut this.settings_view.plugin_logs;
                        if !open.remove(&log_id) {
                            open.insert(log_id.clone());
                        }
                        cx.notify();
                    },
                )))
            })
            .children(plugin.homepage.clone().map(|url| {
                link("homepage")
                    .child("Homepage")
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }));
        let has_foot = word.is_some() || plugin.homepage.is_some();
        let trouble = match state {
            State::Trouble(text) | State::GaveUp(text) => Some(text),
            _ => None,
        };
        row.child(head)
            .child(self.what_it_adds(plugin, narrow, theme))
            .children(trouble.map(|text| {
                crate::widgets::problem(text, theme)
                    .text_size(px(12.))
                    .line_height(relative(1.4))
            }))
            .when(has_foot, |row| row.child(foot))
            .children(log.map(|log| code_block(log, theme).line_height(px(18.))))
    }

    fn plugin_title(&self, name: &str, version: &str, author: &str, theme: Theme) -> Div {
        let small = |text: String| {
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(text)
        };
        div()
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(px(10.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .child(name.to_string()),
            )
            .when(!version.is_empty(), |title| {
                title.child(small(version.into()))
            })
            .when(!author.is_empty(), |title| {
                title.child(small(format!("by {author}")))
            })
    }

    /// One line for each kind of thing.
    fn what_it_adds(&self, plugin: &Plugin, narrow: bool, theme: Theme) -> Div {
        let actions = plugin.actions.iter().map(|action| {
            let keys = plugins::keys(&self.settings.keymap, plugin, action);
            match (keys.first(), &action.key) {
                (Some(key), _) => format!("{} ({})", action.name, keymap::display(key)),
                (None, Some(key)) => {
                    format!("{} ({} is taken)", action.name, keymap::display(key))
                }
                (None, None) => action.name.clone(),
            }
        });
        let columns = plugin.columns.iter().map(|column| column.title.to_string());
        let previews = plugin
            .previews
            .iter()
            .flat_map(|preview| &preview.extensions);
        let previews = previews.map(|extension| format!(".{extension}"));
        let line = |one: &'static str, many: &'static str, names: Vec<String>| {
            (!names.is_empty()).then(|| {
                div()
                    .flex()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(if narrow { 64. } else { 76. }))
                            .flex_none()
                            .text_color(theme.muted)
                            .child(if names.len() == 1 { one } else { many }),
                    )
                    .child(div().flex_1().min_w_0().child(names.join(", ")))
            })
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(12.))
            .line_height(px(18.))
            .children(line("Action", "Actions", actions.collect()))
            .children(line("Column", "Columns", columns.collect()))
            .children(line("Preview", "Previews", previews.collect()))
    }

    /// The columns of the details view, with those of the plugins.
    pub(super) fn column_settings(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let columns = Column::available().filter(|column| *column != Column::Name);
        let chips = columns.map(|column| {
            let shown = self.settings.columns.shown.contains(&column);
            let name = column_name(column);
            let chip = div()
                .id(gpui::SharedString::from(format!(
                    "show {}",
                    String::from(column)
                )))
                .debug_selector(|| format!("show {}", String::from(column)))
                .h(px(28.))
                .pl(px(8.))
                .pr(px(12.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .rounded(px(7.))
                .bg(if shown { theme.selected } else { theme.hover })
                .when(!shown, |chip| chip.text_color(theme.muted))
                .cursor_pointer()
                .hover(|chip| chip.text_color(theme.text))
                .child(div().size(px(14.)).flex_none().when(shown, |mark| {
                    mark.child(self.icons.draw(Icon::Check, 14., theme.accent))
                }))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(
                        |settings| {
                            let list = &mut settings.columns.shown;
                            if shown {
                                list.retain(|known| *known != column);
                            } else {
                                list.push(column);
                            }
                        },
                        cx,
                    );
                }));
            keyboard(chip, theme)
        });
        setting_row()
            .py(px(14.))
            .flex_col()
            .items_start()
            .gap(px(12.))
            .child(
                setting_label(
                    "Columns",
                    "What the details view shows beside the name",
                    theme.muted,
                )
                .flex_none()
                .w_full(),
            )
            .child(div().flex().flex_wrap().gap(px(6.)).children(chips))
            .into_any_element()
    }
}

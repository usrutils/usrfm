// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How files are opened, and what usrfm shows first.

use std::path::PathBuf;

use gpui::{AnyElement, Context, SharedString, div, prelude::*, px};

use super::fields::{Field, join_command, split_command, split_extensions};
use crate::explorer::Explorer;
use crate::settings::StartPage;
use crate::theme::Theme;
use crate::widgets::{
    action_button, button, keyboard, mono, setting_label, setting_row, settings_panel, wide_setting,
};

impl Explorer {
    /// The program that is typed below the list, if it is complete.
    fn new_program(&self) -> Option<(Vec<String>, Vec<String>)> {
        let extensions = split_extensions(self.field_text(Field::Extensions));
        let command = split_command(self.field_text(Field::Program));
        (!extensions.is_empty() && !command.is_empty()).then_some((extensions, command))
    }

    pub(super) fn add_program(&mut self, cx: &mut Context<Self>) {
        let Some((extensions, command)) = self.new_program() else {
            return;
        };
        self.change(
            |settings| {
                for extension in extensions {
                    settings.open.programs.insert(extension, command.clone());
                }
            },
            cx,
        );
        self.clear_field(Field::Extensions, cx);
        self.clear_field(Field::Program, cx);
    }

    pub(super) fn opening_settings(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let clicks = self.choice(
            &[("Double click", false), ("Single click", true)],
            self.settings.open.single_click,
            |settings, single| settings.open.single_click = single,
            theme,
            cx,
        );
        let terminal = self.field(Field::Terminal, theme, cx).w(px(260.));
        let general = vec![
            wide_setting("Open with", "Files and folders", clicks, narrow, theme)
                .into_any_element(),
            wide_setting(
                "Terminal",
                "The command for “Open in terminal”",
                terminal,
                narrow,
                theme,
            )
            .into_any_element(),
        ];

        let mut programs = vec![
            setting_row()
                .child(setting_label(
                    "Programs by file type",
                    "All other files open in the default program of your system.",
                    theme.muted,
                ))
                .into_any_element(),
        ];
        let columns = |extension: AnyElement, command: AnyElement| {
            setting_row()
                .min_h(px(50.))
                .py(px(8.))
                .gap(px(8.))
                .child(
                    div()
                        .w(px(if narrow { 96. } else { 150. }))
                        .flex_none()
                        .child(extension),
                )
                .child(div().flex_1().min_w_0().child(command))
        };
        for (extension, command) in &self.settings.open.programs {
            let text = |text: String| mono(text).truncate().text_size(px(12.));
            let remove = {
                let extension = extension.clone();
                button("Remove", theme)
                    .debug_selector(|| format!("remove {extension}"))
                    .w(px(84.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(
                            |settings| {
                                settings.open.programs.remove(&extension);
                            },
                            cx,
                        );
                    }))
            };
            // In line with the text of the fields below.
            let row = columns(
                text(extension.clone()).pl(px(11.)).into_any_element(),
                text(join_command(command)).pl(px(11.)).into_any_element(),
            );
            programs.push(
                row.id(SharedString::from(extension.clone()))
                    .child(keyboard(remove, theme))
                    .into_any_element(),
            );
        }
        let ready = self.new_program().is_some();
        let add = action_button("Add", false, ready, theme)
            .w(px(84.))
            .when(ready, |button| {
                button.on_click(cx.listener(|this, _, _, cx| this.add_program(cx)))
            });
        let new = columns(
            self.field(Field::Extensions, theme, cx).into_any_element(),
            self.field(Field::Program, theme, cx).into_any_element(),
        );
        programs.push(new.child(add).into_any_element());

        vec![
            settings_panel(general, theme).into_any_element(),
            settings_panel(programs, theme).into_any_element(),
        ]
    }

    pub(super) fn start_settings(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let start = &self.settings.start;
        let pages = self.choice(
            &[
                ("My PC", StartPage::MyPc),
                ("Last folder", StartPage::LastFolder),
                ("Chosen folder", StartPage::Folder),
            ],
            start.page,
            |settings, page| settings.start.page = page,
            theme,
            cx,
        );
        let mut rows = vec![
            wide_setting(
                "Start with",
                "When usrfm is opened without a folder",
                pages,
                narrow,
                theme,
            )
            .into_any_element(),
        ];
        if start.page == StartPage::Folder {
            let folder = match &start.folder {
                Some(folder) => mono(folder.display().to_string()),
                None => div().child("No folder chosen yet"),
            };
            let row = setting_row()
                .child(
                    folder
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(theme.muted),
                )
                .child(
                    keyboard(button("Choose folder…", theme), theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            let set = |this: &mut Self, folder: PathBuf, cx: &mut Context<Self>| {
                                this.change(|settings| settings.start.folder = Some(folder), cx);
                            };
                            this.pick(true, "Start here", set, cx);
                        },
                    )),
                );
            rows.push(row.into_any_element());
        }
        vec![settings_panel(rows, theme).into_any_element()]
    }
}

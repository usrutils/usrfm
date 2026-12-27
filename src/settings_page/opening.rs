// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How files are opened, and what usrfm shows first.

use std::path::PathBuf;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Pixels, Point, SharedString, Stateful, Window, div,
    prelude::*, px,
};

use super::fields::{Field, join_command, split_command, split_extensions};
#[cfg(target_os = "linux")]
use crate::default_app::{self, DefaultApp};
use crate::explorer::Explorer;
use crate::menu::{Item, tidy};
use crate::settings::StartPage;
use crate::theme::Theme;
use crate::widgets::{
    action_button, button, keyboard, mono, setting, setting_label, setting_row, settings_panel,
    switch, wide_setting, window_glyph,
};

/// The program that is chosen for new file types.
#[derive(Default)]
pub(super) enum NewProgram {
    #[default]
    None,
    Chosen(Vec<String>),
    /// Typed into the command field.
    Typed,
}

impl Explorer {
    /// What is filled in below the list, if it is complete.
    fn new_rule(&self) -> Option<(Vec<String>, Vec<String>)> {
        let extensions = split_extensions(self.field_text(Field::Extensions));
        let command = match &self.settings_view.new_program {
            NewProgram::None => return None,
            NewProgram::Chosen(command) => command.clone(),
            NewProgram::Typed => split_command(self.field_text(Field::Program)),
        };
        (!extensions.is_empty() && !command.is_empty()).then_some((extensions, command))
    }

    pub(super) fn add_program(&mut self, cx: &mut Context<Self>) {
        let Some((extensions, command)) = self.new_rule() else {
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
        self.settings_view.new_program = NewProgram::None;
        self.clear_field(Field::Extensions, cx);
        self.clear_field(Field::Program, cx);
    }

    /// The name of an installed program, or the command itself.
    fn program_name(&self, command: &[String]) -> String {
        let app = self
            .settings_view
            .apps
            .iter()
            .find(|app| app.command == command);
        app.map_or_else(|| join_command(command), |app| app.name.clone())
    }

    /// Uses a program for `extension`, or for the types that are being added.
    fn choose_program(
        &mut self,
        extension: Option<&str>,
        command: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        match extension {
            Some(extension) => self.change(
                |settings| {
                    settings.open.programs.insert(extension.into(), command);
                },
                cx,
            ),
            None => self.settings_view.new_program = NewProgram::Chosen(command),
        }
        cx.notify();
    }

    fn show_programs(
        &mut self,
        extension: Option<String>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let mut items = Vec::new();
        for app in &self.settings_view.apps {
            let (this, extension, command) = (this.clone(), extension.clone(), app.command.clone());
            items.push(Item::action(app.name.clone(), move |_, cx| {
                this.update(cx, |this, cx| {
                    this.choose_program(extension.as_deref(), command.clone(), cx);
                })
                .ok();
            }));
        }
        let pick = {
            let (this, extension) = (this.clone(), extension.clone());
            move |window: &mut Window, cx: &mut App| {
                let extension = extension.clone();
                let set = move |this: &mut Self, file: PathBuf, cx: &mut Context<Self>| {
                    let command = vec![file.to_string_lossy().into_owned()];
                    this.choose_program(extension.as_deref(), command, cx);
                };
                this.update(cx, |this, cx| {
                    this.pick(false, "Use this program", set, window, cx)
                })
                .ok();
            }
        };
        let type_it = move |_: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                // An existing rule is changed by adding its file type again.
                if let Some(extension) = &extension {
                    let command = this.settings.open.programs.get(extension).cloned();
                    this.set_field(Field::Extensions, extension.clone(), cx);
                    this.set_field(
                        Field::Program,
                        join_command(&command.unwrap_or_default()),
                        cx,
                    );
                }
                this.settings_view.new_program = NewProgram::Typed;
                cx.notify();
            })
            .ok();
        };
        let mut all = vec![
            Item::action("Choose a file…", pick),
            Item::action("Type a command…", type_it),
            Item::Separator,
        ];
        all.append(&mut items);
        self.show_menu(tidy(all), at, window, cx);
    }

    /// The button that says which program is used and opens the list of programs.
    fn program_button(
        &self,
        extension: Option<String>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let command = match &extension {
            Some(extension) => self.settings.open.programs.get(extension),
            None => match &self.settings_view.new_program {
                NewProgram::Chosen(command) => Some(command),
                _ => None,
            },
        };
        let is_typed =
            extension.is_none() && matches!(self.settings_view.new_program, NewProgram::Typed);
        let name = match command {
            Some(command) => self.program_name(command),
            None if is_typed => "Own command".into(),
            None => "Choose a program".into(),
        };
        let id = format!("program {}", extension.as_deref().unwrap_or("new"));
        let button = div()
            .debug_selector(|| id.clone())
            .id(SharedString::from(id))
            .w_full()
            .h(px(34.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .bg(theme.hover)
            .cursor_pointer()
            .hover(|button| button.bg(theme.track))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(command.is_none() && !is_typed, |name| {
                        name.text_color(theme.muted)
                    })
                    .child(name),
            )
            .child(
                window_glyph("M2.5 4.5L6 8L9.5 4.5", theme.muted)
                    .size(px(10.))
                    .flex_none(),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.show_programs(extension.clone(), event.position(), window, cx);
            }));
        keyboard(button, theme)
    }

    /// Every time the page opens, because other programs can change it.
    #[cfg(target_os = "linux")]
    pub(super) fn look_for_default_app(&mut self, cx: &mut Context<Self>) {
        // Tests must not depend on the desktop of whoever runs them, or change it.
        if cfg!(test) {
            return;
        }
        let found = cx.background_spawn(async { default_app::current() });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                this.settings_view.default_app = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    #[cfg(target_os = "linux")]
    fn become_default_app(&mut self, cx: &mut Context<Self>) {
        self.settings_view.problem = None;
        if let Err(error) = default_app::choose_usrfm() {
            self.settings_problem(format!("Cannot change the default: {error}"), cx);
        }
        self.look_for_default_app(cx);
    }

    /// Which program opens folders for other programs, and a button to change that.
    #[cfg(target_os = "linux")]
    fn default_app_setting(&self, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let current = self.settings_view.default_app.as_ref()?;
        let note = match current {
            DefaultApp::Usrfm => "Folders from other programs open in usrfm.".into(),
            DefaultApp::Other(Some(name)) => {
                format!("Folders from other programs open in {name}.")
            }
            DefaultApp::Other(None) => "Your system has not chosen one yet.".into(),
            DefaultApp::NotInstalled => {
                "Install usrfm first, so that it is in your app menu.".into()
            }
        };
        let can_change = matches!(current, DefaultApp::Other(_));
        let name = if *current == DefaultApp::Usrfm {
            "usrfm is the default"
        } else {
            "Make usrfm the default"
        };
        let button = action_button(name, true, can_change, theme).when(can_change, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.become_default_app(cx)))
        });
        let row = setting("Default file manager", note, theme).child(button);
        Some(row.into_any_element())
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
        let tabs = self.choice(
            &[("In the background", false), ("In front", true)],
            self.settings.open.tabs_in_front,
            |settings, front| settings.open.tabs_in_front = front,
            theme,
            cx,
        );
        let terminal = self.field(Field::Terminal, theme, cx).w(px(260.));
        #[cfg_attr(not(target_os = "linux"), expect(unused_mut))]
        let mut general = vec![
            wide_setting("Click to open", "Files and folders", clicks, narrow, theme)
                .into_any_element(),
            wide_setting(
                "New tabs",
                "A middle click on a folder opens it in a new tab.",
                tabs,
                narrow,
                theme,
            )
            .into_any_element(),
            wide_setting(
                "Terminal",
                "For “Open in terminal”. Leave it empty and usrfm finds one itself.",
                terminal,
                narrow,
                theme,
            )
            .into_any_element(),
        ];

        #[cfg(target_os = "linux")]
        general.extend(self.default_app_setting(theme, cx));

        let mut programs = vec![
            setting_row()
                .child(setting_label(
                    "Programs by file type",
                    "Files open in the default program of your system. Here you choose another one \
                     for certain types.",
                    theme.muted,
                ))
                .into_any_element(),
        ];
        let word = |text: &'static str| div().flex_none().text_color(theme.muted).child(text);
        for extension in self.settings.open.programs.keys() {
            let remove = {
                let extension = extension.clone();
                button("Remove", theme)
                    .debug_selector(|| format!("remove {extension}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(
                            |settings| {
                                settings.open.programs.remove(&extension);
                            },
                            cx,
                        );
                    }))
            };
            programs.push(
                setting_row()
                    .id(SharedString::from(extension.clone()))
                    .gap(px(12.))
                    .child(
                        mono(format!(".{extension}"))
                            .w(px(if narrow { 72. } else { 110. }))
                            .flex_none()
                            .truncate(),
                    )
                    .child(word("opens in"))
                    .child(div().flex_1().min_w_0().child(self.program_button(
                        Some(extension.clone()),
                        theme,
                        cx,
                    )))
                    .child(keyboard(remove, theme))
                    .into_any_element(),
            );
        }
        let ready = self.new_rule().is_some();
        let add = action_button("Add", true, ready, theme).when(ready, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.add_program(cx)))
        });
        let is_typed = matches!(self.settings_view.new_program, NewProgram::Typed);
        // Reads as a sentence: open png, jpg files with GIMP.
        programs.push(
            setting_row()
                .flex_wrap()
                .gap(px(12.))
                .child(word("Open"))
                .child(self.field(Field::Extensions, theme, cx).w(px(if narrow {
                    120.
                } else {
                    150.
                })))
                .child(word("files with"))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(170.))
                        .child(self.program_button(None, theme, cx)),
                )
                .child(add)
                .when(is_typed, |row| {
                    row.child(self.field(Field::Program, theme, cx).w_full())
                })
                .into_any_element(),
        );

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
                        |this, _, window, cx| {
                            let set = |this: &mut Self, folder: PathBuf, cx: &mut Context<Self>| {
                                this.change(|settings| settings.start.folder = Some(folder), cx);
                            };
                            this.pick(true, "Start here", set, window, cx);
                        },
                    )),
                );
            rows.push(row.into_any_element());
        }
        if cfg!(target_os = "linux") {
            rows.push(
                setting(
                    "Keep usrfm ready",
                    "Stays running after the last window, so the next one opens at once. Uses about 120 MB of memory",
                    theme,
                )
                .child(self.toggle("keep ready", |s| &mut s.start.keep_ready, theme, cx))
                .into_any_element(),
            );
            // A portable copy leaves nothing behind in the system.
            if self.settings.start.keep_ready && !crate::paths::is_portable() {
                rows.push(
                    setting(
                        "Get ready at login",
                        "Starts in the background when you log in, so the first window opens at once too",
                        theme,
                    )
                    .child(self.toggle("at login", |s| &mut s.start.at_login, theme, cx))
                    .into_any_element(),
                );
            }
        }
        let parts = [
            (
                "overview",
                "Clock and system",
                "Time, date, processor and memory",
            ),
            ("disks", "Disks", "Drives and how full they are"),
            (
                "personal",
                "Your folders",
                "Home, Desktop, Documents and so on",
            ),
            (
                "clouds",
                "Cloud",
                "Folders of Nextcloud, Dropbox and others, when there are any",
            ),
            ("pinned", "Pinned", "Folders you added to the sidebar"),
            ("recent", "Recent folders", "Folders you opened last"),
            ("files", "Recent files", "Files you opened last"),
        ];
        let mut computer = vec![
            setting_row()
                .child(setting_label(
                    "On the My PC page",
                    "You can also right-click that page.",
                    theme.muted,
                ))
                .into_any_element(),
        ];
        for (id, name, note) in parts {
            let shown = !self
                .settings
                .computer
                .hidden
                .iter()
                .any(|known| known == id);
            let toggle = switch(format!("my pc {id}"), shown, theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.change(
                        |settings| {
                            let hidden = &mut settings.computer.hidden;
                            hidden.retain(|known| known != id);
                            if shown {
                                hidden.push(id.into());
                            }
                        },
                        cx,
                    );
                },
            ));
            let row = setting(name, note, theme).child(keyboard(toggle, theme));
            computer.push(row.into_any_element());
        }
        vec![
            settings_panel(rows, theme).into_any_element(),
            settings_panel(computer, theme).into_any_element(),
        ]
    }
}

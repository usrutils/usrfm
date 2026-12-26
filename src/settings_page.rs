// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The settings page. Everything here can also be edited in the settings file.
//!
//! Changes show at once in the window, but only the Save button writes them.

mod about;
mod appearance;
mod fields;
mod icons;
pub mod menu_editor;
mod opening;
mod plugins;
mod sidebar;
mod sidebar_editor;
mod single_icons;
mod slider;
mod types;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Div, Entity, FontWeight, KeyDownEvent, Pixels,
    Stateful, Subscription, Window, canvas, div, prelude::*, px,
};

use crate::apps::{self, App as Program};
use crate::explorer::{Explorer, Page};
use crate::format;
use crate::icon::{Icon, IconSet, installed_themes};
use crate::keymap_page::{Changed, KeymapPage};
use crate::motion::fade_in;
use crate::parts::{self, Part};
use crate::path_dialog::Wanted;
use crate::settings::{Column, Settings, Unit, Units, View as FolderView};
use crate::theme::Theme;
use crate::widgets::{
    action_button, button, code_block, keyboard, mono, segment, segments, setting, setting_label,
    setting_row, settings_panel, switch, wide_setting,
};
use fields::{Field, TextField};
use menu_editor::MenuEditor;
use opening::NewProgram;
pub use slider::Slider;

/// Below this width of the page the categories are a row on top.
const NARROW: Pixels = px(640.);
const CONTENT: f32 = 720.;

macro_rules! categories {
    ($first:ident $first_name:literal $first_icon:ident,
     $($category:ident $name:literal $icon:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum Category { #[default] $first, $($category),+ }

        impl Category {
            pub const ALL: &[Self] = &[Self::$first, $(Self::$category),+];

            fn name(self) -> &'static str {
                match self { Self::$first => $first_name, $(Self::$category => $name),+ }
            }

            fn icon(self) -> Icon {
                match self { Self::$first => Icon::$first_icon, $(Self::$category => Icon::$icon),+ }
            }
        }
    };
}

categories! {
    Appearance "Appearance" Desktop,
    Icons "Icons" Pictures,
    Files "Files" Folder,
    Sidebar "Sidebar" Window,
    Opening "Opening files" Terminal,
    Start "Start" Home,
    Keymap "Keymap" Text,
    Menu "Right-click menu" Menu,
    Plugins "Plugins" Usb,
    File "Settings file" Code,
    About "About" Info,
}

/// What the page remembers while the window is open.
pub struct View {
    pub category: Category,
    /// Something on this page went wrong, apart from the settings file.
    problem: Option<String>,
    copied: bool,
    narrow: Rc<Cell<bool>>,
    /// Where the pack button is, to place its list.
    pack_button: Rc<Cell<Bounds<Pixels>>>,
    fields: [TextField; Field::ALL.len()],
    /// Whether `icon_themes` and `apps` were asked for.
    has_looked: bool,
    /// Icon themes of the desktop, by name.
    icon_themes: Vec<(String, PathBuf)>,
    /// The icon that gets another drawing.
    single_icon: Option<crate::icon::Icon>,
    /// Installed programs, by name.
    apps: Vec<Program>,
    /// The program that opens folders. None: not known yet.
    #[cfg(target_os = "linux")]
    default_app: Option<crate::default_app::DefaultApp>,
    /// The program for the file types that are being added.
    new_program: NewProgram,
    keymap: Entity<KeymapPage>,
    _keymap_changes: Subscription,
    pub menu: Entity<MenuEditor>,
    _menu_changes: Subscription,
    sidebar: sidebar_editor::State,
    /// Plugins whose log is open.
    plugin_logs: std::collections::HashSet<String>,
}

impl View {
    pub fn new(
        settings: &Settings,
        icons: Rc<IconSet>,
        window: &mut Window,
        cx: &mut Context<Explorer>,
    ) -> Self {
        let keymap = cx.new(|cx| KeymapPage::new(settings.keymap.clone(), icons, window, cx));
        let changes = cx.subscribe(&keymap, |this, _, event: &Changed, cx| {
            this.change(|settings| settings.keymap = event.0.clone(), cx);
        });
        let menu = cx.new(MenuEditor::new);
        let menu_changes = cx.subscribe(&menu, |this, _, event, cx| match event {
            menu_editor::Event::Changed => this.load_menu(cx),
            menu_editor::Event::Failed(problem) => this.report(problem.clone(), cx),
        });
        Self {
            category: Category::default(),
            problem: None,
            copied: false,
            narrow: Rc::default(),
            pack_button: Rc::default(),
            fields: Field::ALL.map(|field| TextField::new(field, settings, cx)),
            has_looked: false,
            icon_themes: Vec::new(),
            single_icon: None,
            apps: Vec::new(),
            #[cfg(target_os = "linux")]
            default_app: None,
            new_program: NewProgram::default(),
            keymap,
            _keymap_changes: changes,
            menu,
            _menu_changes: menu_changes,
            sidebar: sidebar_editor::State::new(cx),
            plugin_logs: Default::default(),
        }
    }
}

/// Tab and Shift+Tab walk through the controls of the page.
pub fn move_focus(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let keys = &event.keystroke;
    if keys.key != "tab" || keys.modifiers.control || keys.modifiers.alt {
        return;
    }
    if keys.modifiers.shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
    cx.stop_propagation();
}

impl Explorer {
    /// Hands settings from elsewhere, like the file, to the keymap page.
    pub fn sync_keymap(&self, cx: &mut Context<Self>) {
        let (keymap, icons) = (self.settings.keymap.clone(), self.icons.clone());
        let page = self.settings_view.keymap.clone();
        page.update(cx, |page, cx| page.set(keymap, icons, cx));
    }

    /// Finds icon themes and programs when the settings open first, so other windows do not wait.
    pub fn look_for_programs(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        self.look_for_default_app(cx);
        if std::mem::replace(&mut self.settings_view.has_looked, true) {
            return;
        }
        let found = cx.background_spawn(async { (installed_themes(), apps::installed()) });
        cx.spawn(async move |this, cx| {
            let (themes, apps) = found.await;
            this.update(cx, |this, cx| {
                this.settings_view.icon_themes = themes;
                this.settings_view.apps = apps;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_category(&mut self, category: Category, cx: &mut Context<Self>) {
        self.settings_view.category = category;
        self.settings_view.problem = None;
        self.menu_open = false;
        #[cfg(target_os = "linux")]
        if category == Category::Opening {
            self.look_for_default_app(cx);
        }
        cx.notify();
    }

    fn settings_problem(&mut self, problem: String, cx: &mut Context<Self>) {
        self.settings_view.problem = Some(problem);
        cx.notify();
    }

    /// Asks for a folder or file and hands the answer to `set`.
    fn pick(
        &mut self,
        folder: bool,
        button: &'static str,
        set: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_view.problem = None;
        let wanted = Wanted {
            title: if folder {
                "Choose a folder"
            } else {
                "Choose a file"
            },
            button,
            files: !folder,
        };
        let set = |this: &mut Self, path, _: &mut Window, cx: &mut Context<Self>| {
            set(this, path, cx);
        };
        self.ask_path(wanted, std::env::home_dir(), set, window, cx);
    }

    fn copy_settings_path(&mut self, cx: &mut Context<Self>) {
        let Some(paths) = &self.paths else { return };
        let path = paths.settings.display().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(path));
        self.show_copied(cx);
    }

    /// The copy button says "Copied" for a moment.
    fn show_copied(&mut self, cx: &mut Context<Self>) {
        self.settings_view.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            this.update(cx, |this, cx| {
                this.settings_view.copied = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn edit_settings_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.paths.as_ref().map(|paths| paths.settings.clone()) else {
            return;
        };
        if !path.exists() {
            self.save_settings(cx);
        }
        // Still missing when saving failed. The bar shows why.
        if path.exists() {
            cx.open_with_system(&path);
        }
    }

    fn open_menu_folder(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.paths.as_ref().map(|paths| paths.context_menu.clone()) else {
            return;
        };
        match crate::custom_menu::write_defaults(&dir) {
            Ok(()) => self.go(Page::Folder(dir), cx),
            Err(error) => {
                let problem = format!("Cannot create {}: {error}", dir.display());
                self.settings_problem(problem, cx);
            }
        }
    }

    pub fn settings_page(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.settings_view.category;
        let narrow = self.settings_view.narrow.get();
        let rows = match open {
            Category::Icons => self.icon_settings(narrow, theme, cx),
            Category::Files => self.file_settings(narrow, theme, cx),
            Category::Appearance => self.appearance_settings(narrow, theme, cx),
            Category::Sidebar => self.sidebar_settings(narrow, theme, cx),
            Category::Opening => self.opening_settings(narrow, theme, cx),
            Category::Start => self.start_settings(narrow, theme, cx),
            // Has its own heading and scrolling.
            Category::Keymap => Vec::new(),
            Category::Menu => self.menu_settings(narrow, theme, cx),
            Category::Plugins => self.plugin_settings(narrow, theme, cx),
            Category::File => self.settings_file(theme, cx),
            Category::About => self.about(theme, window, cx),
        };
        let content = div()
            .w_full()
            .max_w(px(CONTENT))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(16.))
            .child(
                mono(open.name())
                    .text_size(px(18.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::BOLD),
            )
            .children(rows)
            .children(
                self.settings_view
                    .problem
                    .clone()
                    .map(|problem| crate::widgets::problem(problem, theme)),
            );
        let body = div()
            // Each category keeps its own scroll position.
            .id(("settings body", open as usize))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(if narrow { 20. } else { 24. }))
            .flex()
            .flex_col()
            .when(open == Category::Menu, |body| {
                body.track_scroll(&self.settings_view.menu.read(cx).scroll)
            })
            .when(open == Category::Sidebar, |body| {
                body.track_scroll(&self.settings_view.sidebar.scroll)
            })
            .child(fade_in(content, ("category", open as usize)));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.measure(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(narrow, |page| page.flex_col())
                    .child(self.categories(narrow, theme, cx))
                    .child(if open == Category::Keymap {
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(self.settings_view.keymap.clone())
                            .into_any_element()
                    } else {
                        body.into_any_element()
                    }),
            )
            .child(self.save_bar(narrow, theme, cx))
            .into_any_element()
    }

    /// The sidebar takes part of the window, so the page measures itself.
    fn measure(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let narrow = self.settings_view.narrow.clone();
        let this = cx.weak_entity();
        canvas(
            move |area, _, cx| {
                let now = area.size.width < NARROW;
                if narrow.replace(now) != now {
                    cx.defer(move |cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn categories(&self, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut list = div()
            .id("categories")
            .flex_none()
            .flex()
            .border_color(theme.border);
        list = if narrow {
            list.flex_wrap()
                .px(px(12.))
                .py(px(8.))
                .gap(px(2.))
                .border_b_1()
                .text_size(px(12.))
        } else {
            // Larger text needs more room.
            let extra = (self.settings.appearance.font_size - 13.).max(0.) * 11.;
            list.w(px(180. + extra))
                .px(px(8.))
                .py(px(20.))
                .flex_col()
                .gap(px(2.))
                .overflow_y_scroll()
                .border_r_1()
        };
        for &category in Category::ALL {
            let open = self.settings_view.category == category;
            let color = if open { theme.accent } else { theme.muted };
            let item = div()
                .id(category.name())
                .debug_selector(|| format!("category {}", category.name()))
                .h(px(if narrow { 28. } else { 34. }))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .map(|item| {
                    if open {
                        item.bg(theme.hover)
                    } else {
                        item.bg(theme.panel)
                            .text_color(theme.muted)
                            .hover(|item| item.bg(theme.raised).text_color(theme.text))
                    }
                })
                .when(!narrow, |item| {
                    // As wide as the largest icon size, so the names stay in place.
                    item.child(
                        div()
                            .w(px(26.))
                            .flex_none()
                            .flex()
                            .justify_center()
                            .child(self.icons.draw(category.icon(), 16., color)),
                    )
                })
                .child(div().min_w_0().truncate().child(category.name()))
                .on_click(cx.listener(move |this, _, _, cx| this.open_category(category, cx)));
            list = list.child(keyboard(item, theme));
        }
        list
    }

    fn save_bar(&self, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Div {
        let changed = self.has_unsaved_settings();
        let state = match &self.settings_error {
            Some(error) => div()
                .id("settings error")
                .debug_selector(|| "settings error".into())
                .max_h(px(160.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_color(theme.danger)
                .child("The settings file has a problem")
                .child(
                    mono(error.trim_end().to_string())
                        .text_size(px(12.))
                        .line_height(px(17.)),
                )
                .into_any_element(),
            None => {
                let (text, color) = if changed {
                    ("Unsaved changes", theme.accent)
                } else {
                    ("Saved", theme.track)
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when(!changed, |state| state.text_color(theme.muted))
                    .child(div().size(px(8.)).flex_none().bg(color))
                    .child(text)
                    .into_any_element()
            }
        };
        let discard = action_button("Discard", false, changed, theme);
        let save = action_button("Save", true, changed, theme);
        div()
            .flex_none()
            .min_h(px(60.))
            .px(px(if narrow { 20. } else { 24. }))
            .py(px(13.))
            .flex()
            .items_center()
            .gap(px(24.))
            .border_t_1()
            .border_color(theme.border)
            .child(div().flex_1().min_w_0().child(state))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(discard.when(changed, |button| {
                        button.on_click(cx.listener(|this, _, _, cx| this.discard_settings(cx)))
                    }))
                    .child(save.when(changed, |button| {
                        button.on_click(cx.listener(|this, _, _, cx| this.save_settings(cx)))
                    })),
            )
    }

    fn toggle(
        &self,
        id: &'static str,
        field: fn(&mut Settings) -> &mut bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = *field(&mut self.settings.clone());
        keyboard(switch(id, on, theme), theme).on_click(cx.listener(move |this, _, _, cx| {
            this.change(|settings| *field(settings) = !on, cx);
        }))
    }

    /// Place for the shortcuts. The page gives it the heading, the width and the scrolling.
    /// Lets the user choose one of a few values.
    fn choice<T: Copy + PartialEq + 'static>(
        &self,
        options: &[(&'static str, T)],
        current: T,
        set: fn(&mut Settings, T),
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        segments(theme).children(options.iter().map(|&(name, value)| {
            segment(name, value == current, theme).on_click(cx.listener(move |this, _, _, cx| {
                this.change(|settings| set(settings, value), cx);
            }))
        }))
    }

    fn file_settings(&self, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hidden_keys = if cfg!(target_os = "macos") {
            "Files that are normally out of sight"
        } else {
            "Files that are normally out of sight. Ctrl+H switches this in any folder."
        };
        // Without the setting the list is empty, but old folders can still be stored.
        let can_clear = !self.settings.recent || !self.recent.is_empty();
        let clear = action_button("Clear", false, can_clear, theme).when(can_clear, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.clear_recent(cx)))
        });
        let views = self.choice(
            &[
                ("Details", FolderView::Details),
                ("List", FolderView::List),
                ("Grid", FolderView::Grid),
                ("Gallery", FolderView::Gallery),
            ],
            self.settings.view,
            |settings, view| settings.view = view,
            theme,
            cx,
        );
        let wormhole = &self.settings.wormhole;
        let asked = wormhole.asked;
        let servers = match (&wormhole.mailbox, &wormhole.relay) {
            _ if !asked => "usrfm asks before the next transfer".to_string(),
            (None, None) => "Transfers use the public servers".to_string(),
            (mailbox, relay) => {
                let own: Vec<&str> = [mailbox, relay]
                    .into_iter()
                    .flatten()
                    .map(|s| &**s)
                    .collect();
                format!("Transfers use {}", own.join(" and "))
            }
        };
        let example = |bytes| format::size_with(bytes, self.settings.sizes);
        let units = self.choice(
            &[
                ("kB, MB", Units::Decimal),
                ("KiB, MiB", Units::Binary),
                ("KB, MB as in Windows", Units::Windows),
            ],
            self.settings.sizes.units,
            |settings, units| settings.sizes.units = units,
            theme,
            cx,
        );
        let kilo = match self.settings.sizes.units {
            Units::Decimal => "1 kB is 1000 bytes",
            Units::Binary => "1 KiB is 1024 bytes",
            Units::Windows => "1 KB is 1024 bytes",
        };
        let unit = self.choice(
            &[
                ("Best fit", Unit::Auto),
                ("Bytes", Unit::Bytes),
                ("Kilo", Unit::Kilo),
                ("Mega", Unit::Mega),
                ("Giga", Unit::Giga),
            ],
            self.settings.sizes.unit,
            |settings, unit| settings.sizes.unit = unit,
            theme,
            cx,
        );
        let sizes = vec![
            wide_setting("Size units", kilo, units, narrow, theme).into_any_element(),
            wide_setting(
                "Show file sizes in",
                format!("Like {} and {}", example(48_300), example(2_750_000_000)),
                unit,
                narrow,
                theme,
            )
            .into_any_element(),
        ];
        let order = self.choice(
            &[
                ("Name", Column::Name),
                ("Type", Column::Kind),
                ("Size", Column::Size),
                ("Modified", Column::Modified),
            ],
            self.settings.columns.sort,
            |settings, column| settings.columns.sort = column,
            theme,
            cx,
        );
        let direction = self.choice(
            &[("Ascending", false), ("Descending", true)],
            self.settings.columns.descending,
            |settings, descending| settings.columns.descending = descending,
            theme,
            cx,
        );
        let mut rows = vec![
            wide_setting("View", "How folders are shown", views, narrow, theme).into_any_element(),
            setting(
                "Remember the view of each folder",
                "A view you choose in a folder stays with that folder. The others use the one above.",
                theme,
            )
            .child(self.toggle("folder views", |s| &mut s.view_per_folder, theme, cx))
            .into_any_element(),
            wide_setting("Sort by", "How folders are sorted", order, narrow, theme)
                .into_any_element(),
            wide_setting("Direction", "Descending starts with the largest", direction, narrow, theme)
                .into_any_element(),
            setting(
                "Remember the order of each folder",
                "Sorting by a column only changes the open folder. Off: it changes every folder.",
                theme,
            )
            .child(self.toggle("folder orders", |s| &mut s.sort_per_folder, theme, cx))
            .into_any_element(),
            setting("Chosen views and orders", "Lets every folder use the ones above again", theme)
                .child(
                    action_button("Forget them", false, true, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.forget_views(cx))),
                )
                .into_any_element(),
            setting("Show hidden files", hidden_keys, theme)
                .child(self.toggle("show hidden", |s| &mut s.show_hidden, theme, cx))
                .into_any_element(),
            setting(
                "Calculate folder sizes",
                "Adds up everything inside a folder. Big folders take a while, but this runs in \
                 the background.",
                theme,
            )
            .child(self.toggle("folder sizes", |s| &mut s.folder_sizes, theme, cx))
            .into_any_element(),
            setting(
                "Remember recent folders and files",
                "Shown on the My PC page. Clear removes them right away.",
                theme,
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(16.))
                    .child(clear)
                    .child(self.toggle("recent", |s| &mut s.recent, theme, cx)),
            )
            .into_any_element(),
        ];
        if parts::is_on(Part::Wormhole) {
            rows.push(
                setting("Wormhole servers", servers, theme)
                    .child(
                        action_button("Ask again", false, asked, theme).when(asked, |button| {
                            button.on_click(cx.listener(|this, _, _, cx| {
                                this.change(|settings| settings.wormhole.asked = false, cx);
                            }))
                        }),
                    )
                    .into_any_element(),
            );
        }
        vec![
            settings_panel(rows, theme).into_any_element(),
            settings_panel(vec![self.column_settings(theme, cx)], theme).into_any_element(),
            settings_panel(sizes, theme).into_any_element(),
            settings_panel(self.type_settings(narrow, theme, cx), theme).into_any_element(),
        ]
    }

    fn menu_settings(&self, narrow: bool, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(paths) = &self.paths else {
            let text = "This system has no folder for settings, so the menu cannot be changed.";
            return vec![crate::widgets::problem(text.into(), theme).into_any_element()];
        };
        let editor = self.settings_view.menu.clone();
        let icons = self.icons.clone();
        editor.update(cx, |editor, _| editor.prepare(icons, narrow));
        let path = mono(paths.context_menu.display().to_string())
            .text_size(px(12.))
            .text_color(theme.muted)
            .truncate();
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
                    .gap(px(3.))
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child("Every entry is a file, so you can also edit the menu by hand.")
                    .child(path),
            )
            .child(
                keyboard(button("Open folder", theme), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.open_menu_folder(cx))),
            );
        vec![editor.into_any_element(), folder.into_any_element()]
    }

    fn settings_file(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(paths) = &self.paths else {
            let text = "This system has no folder for settings, so they cannot be saved.";
            return vec![crate::widgets::problem(text.into(), theme).into_any_element()];
        };
        let copy = if self.settings_view.copied {
            "Copied"
        } else {
            "Copy"
        };
        let buttons = div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .child(
                keyboard(button(copy, theme).w(px(76.)), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_settings_path(cx))),
            )
            .child(
                keyboard(button("Edit", theme).w(px(76.)), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.edit_settings_file(cx))),
            );
        let location = div()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(24.))
                    .child(setting_label(
                        "Location",
                        "Everything on this page is stored here",
                        theme.muted,
                    ))
                    .child(buttons),
            )
            .child(code_block(paths.settings.display().to_string(), theme));
        let hand = setting_row().child(setting_label(
            "Editing by hand",
            "usrfm reads the file again when its window gets focus. Your comments stay when you \
             save here.",
            theme.muted,
        ));
        let rows = vec![location.into_any_element(), hand.into_any_element()];
        vec![settings_panel(rows, theme).into_any_element()]
    }
}

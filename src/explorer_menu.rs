// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What the right-click menus of the window contain and do.

use gpui::{App, DismissEvent, MouseDownEvent, Point};

use super::files::{column_name, view_name};
use super::view::{PARTS, section_name};
use super::*;
use crate::custom_menu::{self, BuiltIn, Node};
use crate::icon::Icon;
use crate::launch;
use crate::menu::{Item, Menu};
use crate::parts::{self, Part};
use crate::settings::{Column, Columns};
use crate::settings_page::menu_editor;
use crate::theme::Theme;
use crate::window::open_window;
use crate::wormhole_panel::PanelEvent;

/// Runs a method of the window from a menu entry.
pub(super) fn with<R>(
    window: &Entity<Explorer>,
    run: impl Fn(&mut Explorer, &mut Window, &mut Context<Explorer>) -> R + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let weak = window.downgrade();
    move |window, cx| {
        weak.update(cx, |this, cx| {
            run(this, window, cx);
        })
        .ok();
    }
}

impl Explorer {
    /// Reads the entries from the settings folder, for the next time a menu opens.
    pub fn load_menu(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.paths.as_ref().map(|paths| paths.context_menu.clone()) else {
            self.menu_nodes = custom_menu::standard();
            return;
        };
        let editor = self.settings_view.menu.clone();
        let read = editor.update(cx, |editor, _| editor.start_reading());
        let loaded = cx.background_spawn(async move {
            // First, because this can create the folder.
            let nodes = custom_menu::load_or_standard(&dir);
            (nodes, menu_editor::read(&dir))
        });
        cx.spawn(async move |this, cx| {
            let (nodes, files): (Vec<Node>, _) = loaded.await;
            this.update(cx, |this, cx| {
                // The editor may have changed the files again in the meantime.
                let newest = editor.update(cx, |editor, cx| editor.show(read, files, cx));
                if newest {
                    this.menu_nodes = nodes;
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn show_menu(
        &mut self,
        items: Vec<Item>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Someone may have deleted all entries.
        if items.is_empty() {
            return;
        }
        let icons = self.icons.clone();
        let menu = cx.new(|cx| Menu::new(items, at, icons, window, cx));
        let closed = cx.subscribe(&menu, |this, menu, _: &DismissEvent, cx| {
            // Another menu may have replaced this one already.
            if this.menu.as_ref().is_some_and(|(open, _)| *open == menu) {
                this.menu = None;
            }
            cx.notify();
        });
        self.menu = Some((menu, closed));
        cx.notify();
    }

    /// `in_list`: the paths are in the file list and not a place elsewhere, which must stay.
    fn entries(
        &self,
        paths: Vec<PathBuf>,
        dir: PathBuf,
        in_list: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Item> {
        let mut off = Vec::new();
        if paths.len() > 1 || !self.can_paste(cx) {
            off.push(BuiltIn::Paste);
        }
        if paths.len() != 1 || !in_list {
            off.push(BuiltIn::Rename);
        }
        if !in_list {
            off.extend([BuiltIn::Cut, BuiltIn::Trash]);
        }
        let key = |action: BuiltIn, id: &str| Some((action, self.key(id)?.into()));
        // Files have no shortcut, so there is room for what they will be.
        let ending = |action: BuiltIn| Some((action, file_actions::new_ending(action)?.into()));
        let state = custom_menu::State {
            off,
            hidden_shown: self.settings.show_hidden,
            can_open_as_root: crate::root::is_possible(),
            pane_shown: self.has_preview_pane(),
            on_server: false,
            has_folders: false,
            has_files: false,
            keys: [
                key(BuiltIn::Open, "open"),
                key(BuiltIn::OpenInTerminal, "terminal"),
                key(BuiltIn::CopyAbsolutePath, "copy-path"),
                key(BuiltIn::CopyRelativePath, "copy-relative-path"),
                key(BuiltIn::SelectAll, "select-all"),
                key(BuiltIn::ToggleHidden, "hidden"),
                key(BuiltIn::Refresh, "refresh"),
                key(BuiltIn::Preview, "preview"),
                key(BuiltIn::TogglePreviewPane, "preview-pane"),
                key(BuiltIn::Send, "wormhole-send"),
                key(BuiltIn::Receive, "wormhole-receive"),
                key(BuiltIn::Cut, "cut"),
                key(BuiltIn::Copy, "copy"),
                key(BuiltIn::Paste, "paste"),
                key(BuiltIn::Rename, "rename"),
                key(BuiltIn::Trash, "trash"),
                key(BuiltIn::NewFolder, "new-folder"),
                key(BuiltIn::Properties, "properties"),
                ending(BuiltIn::NewText),
                ending(BuiltIn::NewMarkdown),
                ending(BuiltIn::NewDocument),
                ending(BuiltIn::NewSpreadsheet),
                ending(BuiltIn::NewPresentation),
            ]
            .into_iter()
            .flatten()
            .collect(),
        };
        let weak = cx.weak_entity();
        let report = weak.clone();
        let target = (paths.clone(), dir.clone());
        let is_folder = |path: &PathBuf| self.is_folder(path);
        let state = custom_menu::State {
            on_server: is_address(&dir) || paths.iter().any(|path| is_address(path)),
            has_folders: paths.iter().any(is_folder),
            has_files: !paths.iter().all(is_folder),
            ..state
        };
        custom_menu::items(
            &self.menu_nodes,
            &paths,
            &dir,
            &state,
            Rc::new(move |action, window, cx| {
                let (paths, dir) = &target;
                weak.update(cx, |this, cx| {
                    this.run_built_in(action, paths, dir, window, cx)
                })
                .ok();
            }),
            Rc::new(move |problem, _, cx| {
                report.update(cx, |this, cx| this.report(problem, cx)).ok();
            }),
        )
    }

    fn run_built_in(
        &mut self,
        action: BuiltIn,
        paths: &[PathBuf],
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = paths.first().map_or(dir, PathBuf::as_path);
        match action {
            BuiltIn::Open => {
                let is_folder = |path: &&PathBuf| self.is_folder(path);
                let (folders, files): (Vec<_>, Vec<_>) = paths.iter().partition(is_folder);
                if let [folder] = folders[..] {
                    self.go(Page::of(folder.clone()), cx);
                }
                for path in files {
                    self.open_file(path, cx);
                }
            }
            BuiltIn::OpenInNewTab | BuiltIn::OpenInNewWindow => {
                let folders: Vec<&Path> = match paths {
                    [] => vec![dir],
                    _ => paths
                        .iter()
                        .filter(|path| self.is_folder(path))
                        .map(PathBuf::as_path)
                        .collect(),
                };
                for folder in folders {
                    let page = Page::of(folder.to_path_buf());
                    if action == BuiltIn::OpenInNewTab {
                        self.open_tab(page, cx);
                    } else {
                        open_window(Some(page), cx);
                    }
                }
            }
            BuiltIn::OpenInTerminal => {
                let folder = if target.is_dir() { target } else { dir };
                self.open_terminal_in(folder, cx);
            }
            BuiltIn::OpenAsRoot => {
                let folder = if target.is_dir() { target } else { dir };
                self.open_as_root(folder, Theme::of(window).dark, cx);
            }
            BuiltIn::CopyAbsolutePath if paths.is_empty() => copy(&[dir], cx),
            BuiltIn::CopyAbsolutePath => copy(paths, cx),
            BuiltIn::CopyRelativePath => {
                let relative = |path: &PathBuf| custom_menu::relative_path(path, dir);
                copy(&paths.iter().map(relative).collect::<Vec<_>>(), cx);
            }
            BuiltIn::CopyName => {
                let names = paths.iter().filter_map(|path| path.file_name());
                copy(&names.collect::<Vec<_>>(), cx);
            }
            BuiltIn::SelectAll => self.select_all(&SelectAll, window, cx),
            BuiltIn::ToggleHidden => self.toggle_hidden(&ToggleHidden, window, cx),
            BuiltIn::Refresh => self.refresh(&Refresh, window, cx),
            BuiltIn::Send => self.send_files(paths.to_vec(), window, cx),
            BuiltIn::Receive => self.receive_files(dir.to_path_buf(), window, cx),
            BuiltIn::Preview => self.open_look(window, cx),
            BuiltIn::TogglePreviewPane => {
                self.toggle_preview_pane(&TogglePreviewPane, window, cx);
            }
            BuiltIn::Properties => self.open_properties(paths, dir, cx),
            BuiltIn::AddToSidebar => {
                let paths = match paths {
                    [] => vec![dir.to_path_buf()],
                    _ => paths.to_vec(),
                };
                let (on_servers, paths): (Vec<_>, Vec<_>) =
                    paths.into_iter().partition(|path| is_address(path));
                for folder in on_servers {
                    self.add_server_folder(&folder, cx);
                }
                self.add_folders(paths, cx);
            }
            BuiltIn::ExtractHere => self.extract_files(paths, false, window, cx),
            BuiltIn::ExtractToFolder => self.extract_files(paths, true, window, cx),
            BuiltIn::ExtractTo => self.ask_extract(paths, window, cx),
            BuiltIn::Compress => self.ask_compress(paths, dir, window, cx),
            BuiltIn::Separator => {}
            action => self.run_file_action(action, paths, dir, window, cx),
        }
    }

    pub(super) fn open_as_root(&mut self, dir: &Path, dark: bool, cx: &mut Context<Self>) {
        let look = crate::root::look(&self.settings, dark);
        if let Err(error) = crate::root::open(dir, &look) {
            self.report(format!("Cannot open a root window: {error}"), cx);
        }
    }

    fn open_terminal_in(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let started = match self.settings.open.terminal.as_slice() {
            [program, args @ ..] => launch::spawn(program, args, dir),
            [] => launch::terminal(dir),
        };
        if let Err(error) = started {
            self.report(format!("Cannot open a terminal: {error}"), cx);
        }
    }

    pub(super) fn open_terminal(
        &mut self,
        _: &OpenTerminal,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(dir) = self.dir() {
            self.open_terminal_in(&dir, cx);
        }
    }

    pub(super) fn send_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One transfer at a time in each window. Files on servers have to be copied here first.
        if paths.is_empty()
            || paths.iter().any(|path| is_address(path))
            || self.wormhole.is_some()
            || !parts::is_on(Part::Wormhole)
        {
            return;
        }
        let (servers, icons) = (self.settings.wormhole.clone(), self.icons.clone());
        let panel = cx.new(|cx| WormholePanel::send(paths, servers, icons, window, cx));
        self.show_wormhole(panel, window, cx);
    }

    pub(super) fn receive_files(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.wormhole.is_some() || !parts::is_on(Part::Wormhole) {
            return;
        }
        let (servers, icons) = (self.settings.wormhole.clone(), self.icons.clone());
        let panel = cx.new(|cx| WormholePanel::receive(dir, servers, icons, window, cx));
        self.show_wormhole(panel, window, cx);
    }

    fn show_wormhole(
        &mut self,
        panel: Entity<WormholePanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let events = cx.subscribe_in(&panel, window, |this, _, event, window, cx| match event {
            PanelEvent::Close => {
                this.wormhole = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }
            PanelEvent::AskFolder => {
                let wanted = Wanted {
                    title: "Save in",
                    button: "Save here",
                    files: false,
                };
                let accept = |this: &mut Self, dir, _: &mut Window, cx: &mut Context<Self>| {
                    if let Some((panel, _)) = &this.wormhole {
                        panel.clone().update(cx, |panel, cx| panel.accept(dir, cx));
                    }
                };
                this.ask_path(wanted, None, accept, window, cx);
            }
            PanelEvent::Settings(servers) => {
                this.change_now(|settings| settings.wormhole = servers.clone(), cx);
            }
            PanelEvent::Received(path) => {
                if let Page::Folder(dir) = &this.page
                    && path.parent() == Some(dir)
                {
                    this.select_path = Some(path.clone());
                    this.read_folder(cx);
                }
            }
            PanelEvent::Show(path) => {
                if let Some(parent) = path.parent() {
                    let page = Page::Folder(parent.to_path_buf());
                    this.select_path = Some(path.clone());
                    if this.page == page {
                        this.read_folder(cx);
                    }
                    this.go(page, cx);
                }
            }
        });
        self.wormhole = Some((panel, events));
        cx.notify();
    }

    pub(super) fn dir(&self) -> Option<PathBuf> {
        match &self.page {
            Page::Folder(dir) => Some(dir.clone()),
            _ => None,
        }
    }

    pub(super) fn copy_path(&mut self, _: &CopyPath, _: &mut Window, cx: &mut Context<Self>) {
        match self.selected_paths() {
            paths if paths.is_empty() => self.copy_address(cx),
            paths => copy(&paths, cx),
        }
    }

    pub(super) fn copy_relative_path(
        &mut self,
        _: &CopyRelativePath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(dir) = self.open_folder() {
            let paths = self.selected_paths();
            self.run_built_in(BuiltIn::CopyRelativePath, &paths, &dir, window, cx);
        }
    }

    /// Menu for the selection, or for the open folder when nothing is selected.
    pub(super) fn show_entry_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = self.open_folder() else {
            return;
        };
        let mut items = self.entries(self.selected_paths(), dir, true, cx);
        self.add_plugin_items(&mut items, cx);
        if self.selected.is_empty() {
            let this = cx.entity();
            let views = [View::Details, View::List, View::Grid, View::Gallery];
            let views = views.map(|view| {
                Item::action(
                    view_name(view),
                    with(&this, move |this, _, cx| this.set_view(view, cx)),
                )
                .checked(self.view == view)
            });
            let mut top = vec![
                Item::submenu("View", views.into()),
                Item::submenu("Sort by", self.sort_items(cx)),
                Item::Separator,
            ];
            top.append(&mut items);
            items = top;
        }
        self.show_menu(items, at, window, cx);
    }

    /// Opens the menu with the keyboard, beside the selected entry.
    pub(super) fn show_menu_by_key(
        &mut self,
        _: &ShowMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.cursor_position();
        self.show_entry_menu(at, window, cx);
    }

    fn sort_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        let this = cx.entity();
        let (sorted, is_descending) = self.order;
        let columns = Column::available();
        let mut items: Vec<Item> = columns
            .map(|column| {
                let sort = with(&this, move |this, _, cx| {
                    this.set_order((column, this.order.1), cx);
                });
                Item::action(column_name(column), sort).checked(sorted == column)
            })
            .collect();
        items.push(Item::Separator);
        for (name, descending) in [("Ascending", false), ("Descending", true)] {
            let order = with(&this, move |this, _, cx| {
                this.set_order((this.order.0, descending), cx);
            });
            items.push(Item::action(name, order).checked(is_descending == descending));
        }
        items
    }

    /// `column` is the one that was clicked.
    pub(super) fn show_column_menu(
        &mut self,
        column: Option<Column>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity();
        let mut items = Vec::new();
        if let Some(column) = column {
            let shown = self.settings.columns.visible();
            let ix = shown.iter().position(|known| *known == column);
            let step = |name: &'static str, target: Option<Column>| {
                let run = with(&this, move |this, _, cx| {
                    this.move_column(column, target.unwrap_or(column), cx);
                });
                Item::action(name, run).enabled(target.is_some())
            };
            let at = |ix: Option<usize>| shown.get(ix?).copied();
            items.extend([
                step("Move left", at(ix.and_then(|ix| ix.checked_sub(1)))),
                step("Move right", at(ix.map(|ix| ix + 1))),
                Item::Separator,
            ]);
        }
        items.push(Item::label("Columns"));
        for column in Column::available().filter(|column| *column != Column::Name) {
            let shown = self.settings.columns.shown.contains(&column);
            let toggle = with(&this, move |this, _, cx| {
                this.change_now(
                    |settings| {
                        let columns = &mut settings.columns.shown;
                        if shown {
                            columns.retain(|known| *known != column);
                        } else {
                            columns.push(column);
                        }
                    },
                    cx,
                );
            });
            items.push(Item::action(column_name(column), toggle).checked(shown));
        }
        let sizes = self.settings.folder_sizes;
        items.extend([
            Item::Separator,
            Item::action(
                "Calculate folder sizes",
                with(&this, move |this, _, cx| {
                    this.change_now(|settings| settings.folder_sizes = !sizes, cx);
                }),
            )
            .checked(sizes),
            Item::submenu("Sort by", self.sort_items(cx)),
            Item::Separator,
            Item::action(
                "Reset columns",
                with(&this, |this, _, cx| {
                    this.change_now(|settings| settings.columns = Columns::default(), cx);
                }),
            ),
        ]);
        self.show_menu(items, at, window, cx);
    }

    /// Shows or hides a section of the My PC page.
    pub(super) fn show_part(&mut self, id: &'static str, show: bool, cx: &mut Context<Self>) {
        self.change_now(
            |settings| {
                let hidden = &mut settings.computer.hidden;
                hidden.retain(|known| known != id);
                if !show {
                    hidden.push(id.into());
                }
            },
            cx,
        );
    }

    pub(super) fn show_computer_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity();
        let mut items = vec![Item::label("Show on this page")];
        for id in PARTS {
            let shown = !self.is_hidden_here(id);
            let toggle = with(&this, move |this, _, cx| this.show_part(id, !shown, cx));
            items.push(Item::action(section_name(id), toggle).checked(shown));
        }
        self.show_menu(items, at, window, cx);
    }

    /// Right click on a folder or disk outside of the file list.
    pub(super) fn place_menu(
        &self,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        let path = path.to_path_buf();
        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            let dir = this
                .dir()
                .unwrap_or_else(|| path.parent().unwrap_or(&path).to_path_buf());
            let mut items = this.entries(vec![path.clone()], dir, false, cx);
            items.extend(this.sidebar_items(&path, cx));
            this.show_menu(items, event.position, window, cx);
        })
    }

    /// Order and visibility of an entry in the sidebar.
    fn sidebar_items(&self, path: &Path, cx: &mut Context<Self>) -> Vec<Item> {
        let folders: Vec<_> = self
            .sorted_folders()
            .into_iter()
            .map(|p| p.path.clone())
            .collect();
        let disks: Vec<_> = self
            .sorted_disks()
            .into_iter()
            .map(|p| p.path.clone())
            .collect();
        let Some(group) = [folders, disks]
            .into_iter()
            .find(|g| g.iter().any(|p| p == path))
        else {
            return Vec::new();
        };
        let this = cx.entity();
        let ix = group.iter().position(|known| known == path).unwrap_or(0);
        let step = |name: &'static str, icon: Option<Icon>, target: Option<PathBuf>| {
            let (path, enabled) = (path.to_path_buf(), target.is_some());
            let target = target.unwrap_or_default();
            let run = with(&this, move |this, _, cx| {
                this.move_place(&path, &target, cx)
            });
            Item::action(name, run).icon(icon).enabled(enabled)
        };
        let hidden = path.to_string_lossy().into_owned();
        vec![
            Item::Separator,
            step(
                "Move up",
                None,
                ix.checked_sub(1).map(|ix| group[ix].clone()),
            ),
            step("Move down", None, group.get(ix + 1).cloned()),
            Item::action(
                "Hide from sidebar",
                with(&this, move |this, _, cx| {
                    let hide =
                        |settings: &mut Settings| settings.sidebar.hidden.push(hidden.clone());
                    this.change_now(hide, cx);
                }),
            ),
        ]
    }

    pub(super) fn section_menu(
        &self,
        id: String,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            let owner = cx.entity();
            let sections = this.sections();
            let ix = sections.iter().position(|known| *known == id).unwrap_or(0);
            let step = |name: &'static str, target: Option<&String>| {
                let (id, enabled) = (id.clone(), target.is_some());
                let target = target.unwrap_or(&id).clone();
                let run = with(&owner, move |this, _, cx| {
                    this.move_section(&id, &target, cx);
                });
                Item::action(name, run).enabled(enabled)
            };
            let hidden = this.settings.sidebar.hidden.clone();
            let is_open = this.is_section_open(&id);
            let toggled = id.clone();
            let mut items = vec![
                Item::label(this.section_label(&id).0),
                Item::action(
                    if is_open { "Collapse" } else { "Expand" },
                    with(&owner, move |this, _, cx| this.toggle_section(&toggled, cx)),
                ),
                step("Move up", ix.checked_sub(1).map(|ix| &sections[ix])),
                step("Move down", sections.get(ix + 1)),
                Item::Separator,
            ];
            items.extend(this.own_section_items(&id, cx));
            items.extend([
                Item::Separator,
                Item::action(
                    "Show hidden entries",
                    with(&owner, |this, _, cx| {
                        this.change_now(|settings| settings.sidebar.hidden.clear(), cx);
                    }),
                )
                .enabled(!hidden.is_empty()),
            ]);
            this.show_menu(items, event.position, window, cx);
        })
    }

    /// The shortcut of a command as text.
    fn key(&self, id: &str) -> Option<String> {
        first_key(&self.settings.keymap, id)
    }
}

fn copy<P: AsRef<Path>>(paths: &[P], cx: &mut App) {
    let text = custom_menu::copy_text(paths);
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

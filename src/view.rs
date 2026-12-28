// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The title bar with the address, and the sidebar.

use std::sync::{Arc, LazyLock};

use gpui::{
    AnimationExt, Div, FontWeight, Image, ImageFormat, MouseDownEvent, SharedString, Stateful, img,
};

use super::own_sidebar::{DraggedSection, category_of};
use super::*;
use crate::frame::{MAC_BUTTONS, window_buttons};
use crate::icon::Icon;
use crate::motion::spring;
use crate::places::user_name;
use crate::settings::{HomeName, Logo};
use crate::theme::MONO;
use crate::widgets::{chevron, mono, no_drag, ring, tip};

pub(super) const SIDEBAR: f32 = 228.;
/// Ids of the sidebar sections in the settings file.
pub(super) const PERSONAL: &str = "personal";
pub(super) const CLOUDS: &str = "clouds";
pub(super) const DISKS: &str = "disks";
/// Only on the My PC page.
pub(super) const RECENT: &str = "recent";
pub(super) const FILES: &str = "files";
pub(super) const PINNED: &str = "pinned";
pub(super) const OVERVIEW: &str = "overview";
/// What the My PC page can show, in this order.
pub(super) const PARTS: [&str; 7] = [OVERVIEW, DISKS, PERSONAL, CLOUDS, PINNED, RECENT, FILES];
const CRUMBS_SHOWN: usize = 5;
/// The sidebar and all buttons in the title bar.
const BESIDE_CRUMBS: f32 = 690.;

static LOGO_ON_DARK: LazyLock<Arc<Image>> =
    LazyLock::new(|| svg_image(include_bytes!("../assets/logo/usrfm-lockup-on-dark.svg")));
static LOGO_ON_LIGHT: LazyLock<Arc<Image>> =
    LazyLock::new(|| svg_image(include_bytes!("../assets/logo/usrfm-lockup-on-light.svg")));

const LOGO_WIDTH: f32 = 96.2;
/// Ends between the u and the s.
const SHORT_LOGO_WIDTH: f32 = 35.;

/// The logo in colors that fit the theme.
pub fn usrfm_logo(theme: Theme) -> &'static Arc<Image> {
    if theme.dark {
        &LOGO_ON_DARK
    } else {
        &LOGO_ON_LIGHT
    }
}

pub fn svg_image(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()))
}

/// How many folders to show, counted from the open one, which always is there.
pub(super) fn crumbs_that_fit(lengths: &[usize], room: f32) -> usize {
    let mut used = 0.;
    let fitting = lengths
        .iter()
        .rev()
        .take(CRUMBS_SHOWN)
        .take_while(|length| {
            // Letters, the space around them and the slash.
            used += (**length as f32 * 8.).min(228.) + 20.;
            used <= room
        });
    fitting.count().max(1).min(lengths.len())
}

impl Explorer {
    fn tool(&self, id: &'static str, icon: Icon, enabled: bool, theme: Theme) -> Stateful<Div> {
        let color = if enabled { theme.text } else { theme.track };
        no_drag(
            div()
                .id(id)
                .debug_selector(|| id.into())
                .size(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .when(enabled, |button| {
                    button
                        .cursor_pointer()
                        .hover(|button| button.bg(theme.hover))
                })
                .child(self.icons.draw(icon, 17., color)),
        )
    }

    pub(super) fn title_bar(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let hidden = self.settings.show_hidden;
        let eye = if hidden { Icon::Visible } else { Icon::Hidden };
        let logo = usrfm_logo(theme);
        let shown = match self.settings.appearance.logo {
            Logo::Full => LOGO_WIDTH,
            Logo::Short => SHORT_LOGO_WIDTH,
            Logo::None => 0.,
        };
        div()
            .id("title bar")
            .h(px(52.))
            .flex_none()
            .pr(px(10.))
            .flex()
            .items_center()
            .gap(px(2.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.moving = Some(event.position);
                }),
            )
            .on_click(|event, window, _| {
                if event.click_count() == 2 {
                    window.zoom_window();
                }
            })
            .child(
                div()
                    .w(px(SIDEBAR))
                    .flex_none()
                    .pl(px(20. + MAC_BUTTONS))
                    .child(
                        // The logo starts with the short one, so cutting it off is enough.
                        div()
                            .h(px(26.))
                            .overflow_hidden()
                            // The file cursor in the logo is taller than the letters.
                            .child(
                                img(Arc::clone(logo))
                                    .h(px(26.))
                                    .w(px(LOGO_WIDTH))
                                    .flex_none(),
                            )
                            .with_spring("logo", spring(shown), |corner, width| {
                                let width = width.clamp(0., LOGO_WIDTH);
                                // Fades only on the way between the short one and none.
                                corner
                                    .w(px(width))
                                    .opacity((width / SHORT_LOGO_WIDTH).min(1.))
                            }),
                    ),
            )
            .map(|bar| match self.search_bar(theme, window, cx) {
                Some(search) => bar.child(search),
                None => bar
                    .child(
                        self.tool("back", Icon::Back, !self.back.is_empty(), theme)
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(|this, _, _, cx| {
                                    if let Some(page) = this.back.last().cloned() {
                                        this.open_tab(page, cx);
                                    }
                                }),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.go_back(&GoBack, window, cx)
                                }),
                            ),
                    )
                    .child(
                        self.tool("forward", Icon::Forward, !self.forward.is_empty(), theme)
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(|this, _, _, cx| {
                                    if let Some(page) = this.forward.last().cloned() {
                                        this.open_tab(page, cx);
                                    }
                                }),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.go_forward(&GoForward, window, cx);
                            })),
                    )
                    .child(
                        self.tool("up", Icon::Up, self.parent().is_some(), theme)
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(|this, _, _, cx| {
                                    if let Some(page) = this.parent() {
                                        this.open_tab(page, cx);
                                    }
                                }),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.go_up(&GoUp, window, cx)),
                            ),
                    )
                    .child(self.path_bar(theme, window, cx))
                    .child(
                        self.tool("search", Icon::Search, self.open_folder().is_some(), theme)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_search(&StartSearch, window, cx);
                            })),
                    )
                    .child(self.tool("hidden", eye, true, theme).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.toggle_hidden(&ToggleHidden, window, cx);
                        },
                    )))
                    .child(
                        self.tool("refresh", Icon::Refresh, true, theme)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.refresh(&Refresh, window, cx);
                            })),
                    )
                    .child(self.tool("settings", Icon::Settings, true, theme).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.open_settings(&OpenSettings, window, cx);
                        }),
                    )),
            })
            .children(window_buttons(theme, window).map(|buttons| div().ml(px(14.)).child(buttons)))
    }

    /// The path as buttons, or as a text field after a click beside them.
    fn path_bar(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let editing = self.address.as_ref().map(|(input, _)| input.clone());
        let border = if editing.is_some() {
            theme.accent
        } else {
            theme.border
        };
        let copied = self.copied;
        div()
            .id("address")
            .debug_selector(|| "address".into())
            .mx(px(8.))
            .h(px(36.))
            .flex_1()
            .min_w_0()
            .pr(px(4.))
            .flex()
            .items_center()
            .rounded(px(9.))
            .bg(theme.panel)
            .border_1()
            .border_color(border)
            .font_family(MONO)
            .cursor_text()
            .child(match editing {
                Some(input) => no_drag(div().id("address field"))
                    .flex_1()
                    .min_w_0()
                    .px(px(12.))
                    .child(input)
                    .into_any_element(),
                None => self.crumb_bar(theme, window, cx).into_any_element(),
            })
            .when(self.address_text().is_some(), |bar| {
                let (icon, color) = if copied {
                    (Icon::Check, theme.accent)
                } else {
                    (Icon::Copy, theme.muted)
                };
                bar.child(
                    no_drag(div().id("copy path"))
                        .debug_selector(|| "copy path".into())
                        .size(px(28.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|button| button.bg(theme.hover))
                        .child(self.icons.draw(icon, 15., color))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.copy_address(cx);
                        })),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.edit_address(&EditAddress, window, cx);
            }))
    }

    /// The folders on the way to the page. The last one is the page itself.
    pub(super) fn crumbs_of(&self, page: &Page) -> Vec<(SharedString, Page)> {
        match page {
            Page::Computer => vec![("My PC".into(), Page::Computer)],
            Page::Settings => vec![("Settings".into(), Page::Settings)],
            Page::Remote(dir) => self.server_crumbs(dir),
            Page::Folder(dir) => {
                let home = std::env::home_dir();
                let name = match self.settings.appearance.home {
                    HomeName::Home => "Home".into(),
                    HomeName::User => user_name(),
                    HomeName::Tilde => "~".into(),
                    HomeName::Path => String::new(),
                };
                let home = home.as_deref().filter(|_| !name.is_empty());
                crumbs(dir, home.map(|home| (home, &*name)))
            }
        }
    }

    fn crumb_bar(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let crumbs = self.crumbs_of(&self.page);
        let room = f32::from(window.viewport_size().width) - BESIDE_CRUMBS;
        let lengths = crumbs.iter().map(|(name, _)| name.chars().count());
        let skipped = crumbs.len() - crumbs_that_fit(&lengths.collect::<Vec<_>>(), room);
        let last = crumbs.len() - 1;
        let mut bar = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .px(px(6.))
            .flex()
            .items_center();
        if skipped > 0 {
            bar = bar.child(div().pl(px(6.)).text_color(theme.muted).child("…/"));
        }
        let starts_at_root = skipped == 0 && crumbs[0].0 == "/";
        for (ix, (name, page)) in crumbs.into_iter().enumerate().skip(skipped) {
            // The root already is a slash.
            if ix > skipped && !(ix == 1 && starts_at_root) {
                bar = bar.child(div().text_color(theme.muted).child("/"));
            }
            let taker = match &page {
                Page::Folder(path) | Page::Remote(path) => {
                    let is_target = ix != last && self.is_drop_target(path, cx);
                    self.takes_files(div(), Spot::Folder(path.clone()), cx)
                        .when(is_target, |crumb| {
                            crumb.bg(theme.selected).text_color(theme.text)
                        })
                }
                _ => div(),
            };
            let crumb = taker
                .id(("crumb", ix))
                .debug_selector(|| format!("crumb {ix}"))
                .px(px(6.))
                .py(px(4.))
                .max_w(px(240.))
                .rounded(px(6.))
                .truncate()
                .child(name);
            // A click on the open folder edits the path, like a click beside it.
            bar = bar.child(if ix == last {
                crumb.font_weight(FontWeight::BOLD)
            } else {
                no_drag(crumb)
                    .text_color(theme.muted)
                    .cursor_pointer()
                    .hover(|crumb| crumb.bg(theme.hover).text_color(theme.text))
                    .on_mouse_down(MouseButton::Middle, self.tab_click(page.clone(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.go(page.clone(), cx);
                    }))
            });
        }
        bar
    }

    pub(super) fn sorted_folders(&self) -> Vec<&Place> {
        self.sorted(&self.folders, |place| &place.path)
    }

    pub(super) fn sorted_clouds(&self) -> Vec<&Place> {
        self.sorted(&self.clouds, |place| &place.path)
    }

    /// A folder of the user or a cloud.
    pub(super) fn known_place(&self, path: &Path) -> Option<&Place> {
        let mut places = self.folders.iter().chain(&self.clouds);
        places.find(|place| place.path == path)
    }

    pub(super) fn sorted_disks(&self) -> Vec<&Disk> {
        self.sorted(&self.disks, |disk| &disk.path)
    }

    /// In the order of the settings, without hidden entries.
    fn sorted<'a, T>(&self, items: &'a [T], path: impl Fn(&T) -> &PathBuf) -> Vec<&'a T> {
        let sidebar = &self.settings.sidebar;
        let is_hidden = |item: &T| {
            sidebar
                .hidden
                .iter()
                .any(|key| Path::new(key) == path(item))
        };
        let place = |item: &T| {
            let place = sidebar.order.iter().position(|known| known == path(item));
            place.unwrap_or(usize::MAX)
        };
        let mut sorted: Vec<&T> = items.iter().filter(|item| !is_hidden(item)).collect();
        sorted.sort_by_key(|item| place(item));
        sorted
    }

    /// Puts the dragged folder or disk where `target` is. Disks that are not there keep their place.
    pub(super) fn move_place(&mut self, path: &Path, target: &Path, cx: &mut Context<Self>) {
        let mut order = self.settings.sidebar.order.clone();
        let folders = self.sorted_folders().into_iter().map(|place| &place.path);
        let disks = self.sorted_disks().into_iter().map(|disk| &disk.path);
        let clouds = self.sorted_clouds().into_iter().map(|place| &place.path);
        let missing: Vec<_> = folders
            .chain(clouds)
            .chain(disks)
            .filter(|p| !order.contains(p))
            .cloned()
            .collect();
        order.extend(missing);
        let order = moved(order, &path.to_path_buf(), &target.to_path_buf());
        self.change_now(|settings| settings.sidebar.order = order.clone(), cx);
    }

    pub(super) fn sidebar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut sidebar = self
            .takes_files(div(), Spot::Sidebar, cx)
            .id("sidebar")
            .debug_selector(|| "sidebar".into())
            .w(px(SIDEBAR))
            .h_full()
            .flex_none()
            .px(px(8.))
            .pt(px(2.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .overflow_y_scroll()
            .on_mouse_down(MouseButton::Right, cx.listener(Self::show_sidebar_menu));
        let my_pc = self.sidebar_item("My PC".into(), Icon::Computer, Page::Computer, theme, cx);
        sidebar = sidebar.child(self.top_places(my_pc, theme, cx));
        for id in self.sections() {
            let id = id.as_str();
            if self
                .settings
                .sidebar
                .hidden
                .iter()
                .any(|hidden| hidden == id)
            {
                continue;
            }
            let is_open = self.is_section_open(id);
            let mut items = Vec::new();
            if let Some(category) = category_of(id) {
                items = self.own_entries(Some(category), theme, cx);
            } else if id != DISKS {
                let (section, places) = match id {
                    CLOUDS => (CLOUDS, self.sorted_clouds()),
                    _ => (PERSONAL, self.sorted_folders()),
                };
                for place in places {
                    let page = Page::Folder(place.path.clone());
                    let item = self.sidebar_item(place.name.clone(), place.icon, page, theme, cx);
                    let name = place.name.clone();
                    let item = self.movable(item, section, name, &place.path, theme, cx);
                    items.push(item.into_any_element());
                }
            } else {
                for disk in self.sorted_disks() {
                    let page = Page::Folder(disk.path.clone());
                    let name = SharedString::from(disk.name.clone());
                    let item = self
                        .sidebar_item(name.clone(), disk_icon(disk), page, theme, cx)
                        .items_center()
                        .child(disk_part(disk, theme));
                    let item = self.movable(item, DISKS, name, &disk.path, theme, cx);
                    items.push(item.into_any_element());
                }
            }
            let height = if is_open {
                items.len() as f32 * 35.
            } else {
                0.
            };
            // Closed entries stay for the animation, but only as long as it needs them.
            let list = div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(1.))
                .overflow_hidden()
                .children(items)
                .with_spring(
                    SharedString::from(format!("entries {id}")),
                    spring(height),
                    |list, height| list.h(px(height.max(0.))),
                );
            let title = self.section_title(id, is_open, theme, cx);
            sidebar = sidebar
                .child(self.section_frame(id, title, list, theme, cx))
                .children(self.new_category(Some(id), theme));
        }
        sidebar.children(self.new_category(None, theme))
    }

    /// Click: collapse. Drag: change the order.
    fn section_title(
        &self,
        id: &str,
        is_open: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, icon) = self.section_label(id);
        let name = SharedString::from(name);
        let id = id.to_string();
        let dragged = DraggedSection(id.clone());
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(|| format!("section {id}"))
            .h(px(28.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(7.))
            .text_size(px(12.))
            .text_color(theme.muted)
            .cursor_pointer()
            .hover(|title| title.text_color(theme.text))
            .children(icon.map(|icon| self.icons.draw(icon, 14., theme.muted)))
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .when_some(self.section_problem(&id), |title, problem| {
                title
                    .child(div().text_color(theme.danger).child("!"))
                    .tooltip(tip(problem))
            })
            .child(chevron("chevron", is_open, 10., theme.muted))
            .on_mouse_down(MouseButton::Right, self.section_menu(id.clone(), cx))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_section(&id, cx)))
            .on_drag(dragged, move |_, at, _, cx| {
                let name = name.clone();
                cx.new(|_| Dragged { name, at })
            })
    }

    fn movable(
        &self,
        item: Stateful<Div>,
        section: &'static str,
        name: SharedString,
        path: &Path,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let target = path.to_path_buf();
        let dragged = DraggedPlace {
            section,
            path: path.to_path_buf(),
        };
        item.on_mouse_down(MouseButton::Right, self.place_menu(path, cx))
            .on_drag(dragged, move |_, at, _, cx| {
                let name = name.clone();
                cx.new(|_| Dragged { name, at })
            })
            .drag_over::<DraggedPlace>(move |style, dragged, _, _| {
                if dragged.section == section {
                    style.bg(theme.selected)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedPlace, _, cx| {
                if dragged.section == section {
                    this.move_place(&dragged.path, &target, cx);
                }
            }))
    }

    fn sidebar_item(
        &self,
        name: SharedString,
        icon: Icon,
        page: Page,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = self.page == page;
        let color = if open { theme.accent } else { theme.muted };
        let taker = match &page {
            Page::Folder(path) => {
                let is_target = self.is_drop_target(path, cx);
                self.takes_files(div(), Spot::Folder(path.clone()), cx)
                    .when(is_target, |item| item.border_1().border_color(theme.accent))
            }
            _ => div(),
        };
        taker
            .id(SharedString::from(format!("side {name} {page:?}")))
            .debug_selector(|| format!("side {name}"))
            .relative()
            .h(px(34.))
            .flex_none()
            .px(px(12.))
            .flex()
            .gap(px(12.))
            .rounded(px(8.))
            .cursor_pointer()
            .map(|item| {
                if open {
                    item.bg(theme.hover)
                } else {
                    item.text_color(theme.muted)
                        .hover(|item| item.bg(theme.raised).text_color(theme.text))
                }
            })
            .child(
                div()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .child(self.icons.draw(icon, 18., color)),
            )
            .child(
                div()
                    .h(px(34.))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .child(div().w_full().truncate().child(name)),
            )
            .on_mouse_down(MouseButton::Middle, self.tab_click(page.clone(), cx))
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
    }
}

/// `items` with `item` at the place of `target`.
pub(super) fn moved<T: PartialEq>(mut items: Vec<T>, item: &T, target: &T) -> Vec<T> {
    let place = |wanted: &T| items.iter().position(|known| known == wanted);
    if let (Some(from), Some(to)) = (place(item), place(target)) {
        let item = items.remove(from);
        items.insert(to, item);
    }
    items
}

pub(super) fn section_name(id: &str) -> String {
    match id {
        CLOUDS => "Cloud".into(),
        DISKS => "Disks".into(),
        RECENT => "Recent folders".into(),
        FILES => "Recent files".into(),
        PINNED => "Pinned".into(),
        OVERVIEW => "Clock and system".into(),
        _ => user_name(),
    }
}

struct DraggedPlace {
    section: &'static str,
    path: PathBuf,
}

/// The name that follows the mouse.
pub(super) struct Dragged {
    pub(super) name: SharedString,
    pub(super) at: gpui::Point<Pixels>,
}

impl Render for Dragged {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div().pl(self.at.x).pt(self.at.y).child(
            div()
                .px(px(12.))
                .py(px(7.))
                .rounded(px(8.))
                .bg(theme.raised)
                .border_1()
                .border_color(theme.accent)
                .text_color(theme.text)
                .font_family(SANS)
                .text_size(px(13.))
                .child(self.name.clone()),
        )
    }
}

/// Path parts from the home folder with its name, or from the root when outside of it.
pub(super) fn crumbs(dir: &Path, home: Option<(&Path, &str)>) -> Vec<(SharedString, Page)> {
    let mut crumbs = Vec::new();
    for path in dir.ancestors() {
        let home = home.filter(|(home, _)| *home == path);
        let is_home = home.is_some();
        let name = home.map_or_else(
            || {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            },
            |(_, name)| name.to_string(),
        );
        let name = SharedString::from(name);
        crumbs.push((name, Page::Folder(path.to_path_buf())));
        if is_home {
            break;
        }
    }
    crumbs.reverse();
    crumbs
}

/// How full a disk is, at the end of its line.
pub(super) fn disk_part(disk: &Disk, theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .child(mono(format!("{:.0}%", disk.fill() * 100.)))
        .child(ring(disk.fill(), 16., theme))
}

pub(super) fn disk_icon(disk: &Disk) -> Icon {
    if disk.removable {
        Icon::Usb
    } else {
        Icon::Disk
    }
}

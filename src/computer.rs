// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The My PC page.

use gpui::{AnyElement, Div, FontWeight, MouseDownEvent, SharedString, Stateful};

use super::view::{
    CLOUDS, DISKS, FILES, OVERVIEW, PARTS, PERSONAL, PINNED, RECENT, disk_icon, section_name,
};
use super::*;
use crate::format;
use crate::sidebar_files::Target;
use crate::widgets::{action_button, disk_bar, heading, mono, page_body, tip};

impl Explorer {
    pub(super) fn computer_page(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut disks = div().flex().flex_wrap().gap(px(14.));
        for disk in self.sorted_disks() {
            disks = disks.child(self.disk_card(disk, theme, cx));
        }
        let mut folders = div().flex().flex_wrap().gap(px(10.));
        for place in self.sorted_folders() {
            folders = folders.child(self.folder_tile(place, theme, cx));
        }
        let mut clouds = div().flex().flex_wrap().gap(px(10.));
        for place in self.sorted_clouds() {
            clouds = clouds.child(self.folder_tile(place, theme, cx));
        }
        // Empty tiles keep those in the last row as wide as the others.
        let spacer = || div().flex_grow(1.).flex_basis(px(180.)).max_w(px(300.));
        folders = folders.children((0..4).map(|_| spacer()));
        clouds = clouds.children((0..4).map(|_| spacer()));
        let shows = |id: &str, has_content: bool| has_content && !self.is_hidden_here(id);
        if PARTS.iter().all(|id| self.is_hidden_here(id)) {
            return self.empty_computer(theme, cx);
        }
        // Side by side when there is room, below each other otherwise.
        let mut below = Vec::new();
        if shows(PERSONAL, true) {
            below.push(self.part(PERSONAL, folders, theme, cx));
        }
        if shows(CLOUDS, !self.clouds.is_empty()) {
            below.push(self.part(CLOUDS, clouds, theme, cx));
        }
        let pinned = self.pinned(theme, cx);
        if shows(PINNED, !pinned.is_empty()) {
            let pinned = list(theme).children(pinned);
            below.push(self.part(PINNED, pinned, theme, cx));
        }
        if shows(RECENT, !self.recent.is_empty()) {
            let recent = self.recent_list(&self.recent, true, theme, cx);
            below.push(self.part(RECENT, recent, theme, cx));
        }
        if shows(FILES, !self.recent_files.is_empty()) {
            let recent = self.recent_list(&self.recent_files, false, theme, cx);
            below.push(self.part(FILES, recent, theme, cx));
        }
        page_body("computer")
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.show_computer_menu(event.position, window, cx);
                }),
            )
            .when(shows(OVERVIEW, true), |page| {
                page.child(self.overview_part(theme))
            })
            .when(shows(DISKS, !self.disks.is_empty()), |page| {
                page.child(self.part(DISKS, disks, theme, cx))
            })
            .when(!below.is_empty(), |page| {
                let below = below
                    .into_iter()
                    .map(|part| part.flex_grow(1.).flex_basis(px(360.)).min_w_0());
                page.child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .gap_x(px(40.))
                        .gap_y(px(36.))
                        .children(below),
                )
            })
            .into_any_element()
    }

    /// The folders the user added to the sidebar.
    fn pinned(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let files = &self.own.files;
        let items = files.items.iter();
        let items = items.chain(files.categories.iter().flat_map(|category| &category.items));
        items
            .filter_map(|item| {
                let entry = item.entry.as_ref().ok()?;
                // Servers are only in the sidebar.
                let Target::Folder(path) = &entry.target else {
                    return None;
                };
                let icon = self.icons.draw(self.place_icon(item), 20., theme.accent);
                Some(self.path_row("pinned", &entry.name, path, true, icon, theme, cx))
            })
            .collect()
    }

    pub(super) fn is_hidden_here(&self, id: &str) -> bool {
        let hidden = &self.settings.computer.hidden;
        hidden.iter().any(|known| known == id)
    }

    /// A section with a button that hides it. The button shows up under the mouse.
    fn part(
        &self,
        id: &'static str,
        content: impl IntoElement,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let hide = div()
            .id(SharedString::from(format!("hide {id}")))
            .debug_selector(|| format!("hide {id}"))
            .px(px(8.))
            .h(px(22.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .text_size(px(12.))
            .text_color(theme.muted)
            .cursor_pointer()
            .opacity(0.)
            .group_hover(id, |button| button.opacity(1.))
            .hover(|button| button.bg(theme.hover).text_color(theme.text))
            .child("Hide")
            .on_click(cx.listener(move |this, _, _, cx| this.show_part(id, false, cx)));
        div()
            .group(id)
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading(section_name(id)))
                    .child(hide),
            )
            .child(content)
    }

    fn empty_computer(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let show = action_button("Show everything", false, true, theme).on_click(cx.listener(
            |this, _, _, cx| {
                this.change_now(|settings| settings.computer.hidden.clear(), cx);
            },
        ));
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .text_color(theme.muted)
            .child("Everything on this page is hidden")
            .child(show)
            .into_any_element()
    }

    fn disk_card(&self, disk: &Disk, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let page = Page::Folder(disk.path.clone());
        let fact = |number: u64, what: &str| {
            let (number, unit) = format::size_parts(number);
            div()
                .flex()
                .items_baseline()
                .gap(px(6.))
                .child(mono(format!("{number} {unit}")).font_weight(FontWeight::BOLD))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .child(what.to_string()),
                )
        };
        card(format!("disk {}", disk.path.display()), theme)
            .flex_col()
            .flex_grow(1.)
            .flex_basis(px(330.))
            .max_w(px(640.))
            .p(px(22.))
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(self.icons.draw(disk_icon(disk), 28., theme.text))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(disk.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme.muted)
                                    .child(format::size(disk.total)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_baseline()
                            .gap(px(6.))
                            .child(
                                mono(format!("{:.0}%", disk.fill() * 100.))
                                    .text_size(px(26.))
                                    .line_height(px(32.))
                                    .font_weight(FontWeight::BOLD),
                            )
                            .child(div().text_color(theme.muted).child("full")),
                    ),
            )
            .child(disk_bar(
                format!("fill {}", disk.path.display()),
                disk.fill(),
                theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_x(px(16.))
                    .child(fact(disk.used(), "used"))
                    .child(fact(disk.free, "free")),
            )
            .tooltip(tip(disk.path.to_string_lossy().into_owned()))
            .on_mouse_down(MouseButton::Right, self.place_menu(&disk.path, cx))
            .on_mouse_down(MouseButton::Middle, self.tab_click(page.clone(), cx))
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
    }

    fn folder_tile(&self, place: &Place, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let page = Page::Folder(place.path.clone());
        let count = self.counts.get(&place.path);
        card(format!("folder {}", place.name), theme)
            .flex_grow(1.)
            .flex_basis(px(180.))
            .max_w(px(300.))
            .h(px(68.))
            .px(px(18.))
            .items_center()
            .gap(px(16.))
            .child(self.icons.draw(place.icon, 28., theme.of_icon(place.icon)))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(place.name.clone()),
                    )
                    .child(
                        mono(
                            count.map_or_else(String::new, |&n| format::count(n, "item", "items")),
                        )
                        .text_size(px(12.))
                        .text_color(theme.muted),
                    ),
            )
            .on_mouse_down(MouseButton::Right, self.place_menu(&place.path, cx))
            .on_mouse_down(MouseButton::Middle, self.tab_click(page.clone(), cx))
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
    }

    fn recent_list(
        &self,
        paths: &[PathBuf],
        folders: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        list(theme).children(paths.iter().map(|path| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            let icon = self.icons.for_entry(Path::new(name), folders);
            let icon = self.icons.draw_entry(&icon, 20., theme.of_icon(icon.icon));
            self.path_row(
                "recent",
                &name.to_string_lossy(),
                path,
                folders,
                icon,
                theme,
                cx,
            )
        }))
    }

    /// `id` keeps the same path in two lists apart.
    #[allow(clippy::too_many_arguments)]
    fn path_row(
        &self,
        id: &str,
        name: &str,
        path: &Path,
        is_dir: bool,
        icon: AnyElement,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let parent = path.parent().unwrap_or(path).to_string_lossy().into_owned();
        let target = path.to_path_buf();
        div()
            .id(SharedString::from(format!("{id} {}", path.display())))
            .debug_selector(|| format!("{id} {name}"))
            .h(px(48.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(14.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|row| row.bg(theme.hover))
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name.to_string()))
                    .child(
                        mono(parent)
                            .truncate()
                            .text_size(px(11.))
                            .text_color(theme.muted),
                    ),
            )
            .on_mouse_down(MouseButton::Right, self.place_menu(path, cx))
            .when(is_dir, |row| {
                row.on_mouse_down(
                    MouseButton::Middle,
                    self.tab_click(Page::Folder(path.to_path_buf()), cx),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if is_dir {
                    this.go(Page::Folder(target.clone()), cx);
                } else {
                    this.open_file(&target, cx);
                }
            }))
    }
}

fn list(theme: Theme) -> Div {
    div()
        .p(px(6.))
        .flex()
        .flex_col()
        .rounded(px(12.))
        .bg(theme.raised)
}

fn card(id: String, theme: Theme) -> Stateful<Div> {
    div()
        .debug_selector(|| id.clone())
        .id(SharedString::from(id))
        .flex()
        .rounded(px(12.))
        .bg(theme.raised)
        .cursor_pointer()
        .hover(|card| card.bg(theme.hover))
}

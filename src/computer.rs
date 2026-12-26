// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The My PC page.

use gpui::{AnyElement, Div, FontWeight, SharedString, Stateful};

use super::view::disk_icon;
use super::*;
use crate::format;
use crate::icon::Icon;
use crate::places::user_name;
use crate::widgets::{mono, page_body, percent_blocks, section};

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
        // Empty tiles keep those in the last row as wide as the others.
        let spacer = || div().flex_grow(1.).flex_basis(px(180.)).max_w(px(300.));
        folders = folders.children((0..4).map(|_| spacer()));
        // Side by side when there is room, below each other otherwise.
        let below = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_x(px(40.))
            .gap_y(px(36.))
            .child(
                section(user_name(), folders)
                    .flex_grow(1.)
                    .flex_basis(px(380.))
                    .min_w_0(),
            )
            .when(!self.recent.is_empty(), |below| {
                below.child(
                    section("Recent", self.recent_list(theme, cx))
                        .flex_grow(1.)
                        .flex_basis(px(340.))
                        .min_w_0(),
                )
            });
        page_body("computer")
            .when(!self.disks.is_empty(), |page| {
                page.child(section("Disks", disks))
            })
            .child(below)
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
                                mono(disk.path.to_string_lossy().into_owned())
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme.muted),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_baseline()
                            .gap(px(8.))
                            .child(
                                mono(format!("{:.0}%", disk.fill() * 100.))
                                    .text_size(px(34.))
                                    .line_height(px(38.))
                                    .font_weight(FontWeight::BOLD),
                            )
                            .child(div().text_color(theme.muted).child("full")),
                    ),
            )
            .child(percent_blocks(disk.fill(), theme))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_x(px(16.))
                    .child(fact(disk.used(), "used"))
                    .child(fact(
                        disk.free,
                        &format!("free of {}", format::size(disk.total)),
                    )),
            )
            .on_mouse_down(MouseButton::Right, self.place_menu(&disk.path, cx))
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
                            .child(place.name),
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
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
    }

    fn recent_list(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut list = div()
            .p(px(6.))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .bg(theme.raised);
        for path in &self.recent {
            let page = Page::Folder(path.clone());
            let name = path.file_name().unwrap_or(path.as_os_str());
            let parent = path.parent().unwrap_or(path).to_string_lossy().into_owned();
            list = list.child(
                div()
                    .id(SharedString::from(format!("recent {}", path.display())))
                    .h(px(48.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.hover))
                    .child(self.icons.draw(Icon::Folder, 20., theme.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(name.to_string_lossy().into_owned()))
                            .child(
                                mono(parent)
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(theme.muted),
                            ),
                    )
                    .on_mouse_down(MouseButton::Right, self.place_menu(path, cx))
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
            );
        }
        list
    }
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

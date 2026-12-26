// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What the sidebar shows, and in which order.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, prelude::*, px};

use crate::explorer::Explorer;
use crate::icon::Icon;
use crate::theme::Theme;
use crate::widgets::{heading, keyboard, mono, setting_row, settings_panel, switch};

const PERSONAL: &str = "personal";
const DISKS: &str = "disks";

/// Something that can be hidden and moved, as it is named in the settings.
#[derive(Clone)]
enum Part {
    Section(&'static str),
    Entry(PathBuf),
}

impl Part {
    fn id(&self) -> String {
        match self {
            Self::Section(id) => (*id).into(),
            Self::Entry(path) => path.to_string_lossy().into_owned(),
        }
    }
}

struct Entry {
    name: String,
    path: PathBuf,
    icon: Icon,
}

/// `all`, first what is in `order`, then the rest as it was.
fn ordered<T: Clone + PartialEq>(all: &[T], order: &[T]) -> Vec<T> {
    let first = order.iter().filter(|item| all.contains(item));
    let rest = all.iter().filter(|item| !order.contains(item));
    first.chain(rest).cloned().collect()
}

impl Explorer {
    fn sidebar_sections(&self) -> Vec<&'static str> {
        let order = self.settings.sidebar.sections.iter();
        let known = order.filter_map(|id| [PERSONAL, DISKS].into_iter().find(|known| id == known));
        ordered(&[PERSONAL, DISKS], &known.collect::<Vec<_>>())
    }

    fn sidebar_entries(&self, section: &str) -> Vec<Entry> {
        let all: Vec<Entry> = if section == PERSONAL {
            let folders = self.folders.iter().map(|place| Entry {
                name: place.name.into(),
                path: place.path.clone(),
                icon: place.icon,
            });
            folders.collect()
        } else {
            let disks = self.disks.iter().map(|disk| Entry {
                name: disk.name.clone(),
                path: disk.path.clone(),
                icon: if disk.removable {
                    Icon::Usb
                } else {
                    Icon::Disk
                },
            });
            disks.collect()
        };
        let paths: Vec<_> = all.iter().map(|entry| entry.path.clone()).collect();
        let order = ordered(&paths, &self.settings.sidebar.order);
        let mut all = all;
        all.sort_by_key(|entry| order.iter().position(|path| *path == entry.path));
        all
    }

    fn move_part(&mut self, part: &Part, down: bool, cx: &mut Context<Self>) {
        match part {
            Part::Section(id) => {
                let mut sections = self.sidebar_sections();
                move_one(&mut sections, |section| section == id, down);
                let sections = sections.into_iter().map(String::from).collect();
                self.change(|settings| settings.sidebar.sections = sections, cx);
            }
            Part::Entry(path) => {
                let mut order = Vec::new();
                for section in [PERSONAL, DISKS] {
                    let entries = self.sidebar_entries(section).into_iter();
                    let mut paths: Vec<_> = entries.map(|entry| entry.path).collect();
                    move_one(&mut paths, |entry| entry == path, down);
                    order.extend(paths);
                }
                // Disks that are not connected right now keep their place at the end.
                let known = &self.settings.sidebar.order;
                let away = known.iter().filter(|path| !order.contains(path)).cloned();
                order.extend(away.collect::<Vec<_>>());
                self.change(|settings| settings.sidebar.order = order, cx);
            }
        }
    }

    pub(super) fn sidebar_settings(
        &self,
        narrow: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let sections = self.sidebar_sections();
        let last = sections.len() - 1;
        let panels = sections.into_iter().enumerate().map(|(ix, section)| {
            let title = if section == PERSONAL {
                user_name()
            } else {
                "Disks".into()
            };
            let part = Part::Section(section);
            let shown = !self.settings.sidebar.hidden.contains(&part.id());
            let mut rows = vec![
                setting_row()
                    .child(heading(title).flex_1())
                    .child(self.part_controls(&part, ix > 0, ix < last, theme, cx))
                    .into_any_element(),
            ];
            if shown {
                let entries = self.sidebar_entries(section);
                let last = entries.len().saturating_sub(1);
                for (ix, entry) in entries.into_iter().enumerate() {
                    let part = Part::Entry(entry.path.clone());
                    let controls = self.part_controls(&part, ix > 0, ix < last, theme, cx);
                    let row = self.sidebar_row(&entry, narrow, theme).child(controls);
                    rows.push(row.into_any_element());
                }
            }
            settings_panel(rows, theme).into_any_element()
        });
        panels.collect()
    }

    fn sidebar_row(&self, entry: &Entry, narrow: bool, theme: Theme) -> Div {
        let id = entry.path.to_string_lossy().into_owned();
        let shown = !self.settings.sidebar.hidden.contains(&id);
        let color = if shown { theme.text } else { theme.muted };
        setting_row()
            .min_h(px(46.))
            .py(px(6.))
            .gap(px(12.))
            .child(
                div()
                    .w(px(30.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(self.icons.draw(entry.icon, 18., theme.muted)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color)
                    .map(|name| {
                        if narrow {
                            name.flex_1()
                        } else {
                            name.w(px(150.)).flex_none()
                        }
                    })
                    .child(entry.name.clone()),
            )
            .when(!narrow, |row| {
                row.child(
                    mono(id)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.muted),
                )
            })
    }

    /// Buttons to move something up and down, and the switch that shows it.
    fn part_controls(
        &self,
        part: &Part,
        can_go_up: bool,
        can_go_down: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = part.id();
        let shown = !self.settings.sidebar.hidden.contains(&id);
        let arrow = |name: &str, down: bool, enabled: bool, cx: &mut Context<Self>| {
            let part = part.clone();
            self.arrow(format!("{name} {id}"), down, enabled, theme)
                .when(enabled, |button| {
                    button.on_click(
                        cx.listener(move |this, _, _, cx| this.move_part(&part, down, cx)),
                    )
                })
        };
        let up = arrow("up", false, can_go_up, cx);
        let down = arrow("down", true, can_go_down, cx);
        let toggle = switch(format!("show {id}"), shown, theme).on_click(cx.listener(
            move |this, _, _, cx| {
                let id = id.clone();
                this.change(
                    |settings| {
                        let hidden = &mut settings.sidebar.hidden;
                        if shown {
                            hidden.push(id);
                        } else {
                            hidden.retain(|hidden| *hidden != id);
                        }
                    },
                    cx,
                );
            },
        ));
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(up)
            .child(down)
            .child(keyboard(toggle, theme).ml(px(12.)))
    }

    fn arrow(&self, id: String, down: bool, enabled: bool, theme: Theme) -> Stateful<Div> {
        let color = if enabled { theme.text } else { theme.track };
        let turn = if down { 0.5 } else { 0. };
        div()
            .debug_selector(|| id.clone())
            .id(SharedString::from(id))
            .size(px(28.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(theme.raised)
            .when(enabled, |button| {
                keyboard(button, theme)
                    .cursor_pointer()
                    .hover(|button| button.bg(theme.track))
            })
            .child(
                self.icons
                    .draw(Icon::Up, 14., color)
                    .with_transformation(gpui::Transformation::rotate(gpui::percentage(turn))),
            )
    }
}

fn move_one<T>(list: &mut [T], is_it: impl Fn(&T) -> bool, down: bool) {
    let Some(ix) = list.iter().position(is_it) else {
        return;
    };
    let other = if down { ix + 1 } else { ix.wrapping_sub(1) };
    if other < list.len() {
        list.swap(ix, other);
    }
}

fn user_name() -> SharedString {
    let home = std::env::home_dir();
    let name = home.as_deref().and_then(Path::file_name);
    name.map_or("Personal".into(), |name| {
        name.to_string_lossy().into_owned().into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_entries_come_last() {
        assert_eq!(
            ordered(&["a", "b", "c"], &["c", "gone", "a"]),
            ["c", "a", "b"]
        );
    }

    #[test]
    fn moves_stop_at_the_ends() {
        let mut list = ["a", "b", "c"];
        move_one(&mut list, |item| *item == "a", false);
        assert_eq!(list, ["a", "b", "c"]);
        move_one(&mut list, |item| *item == "a", true);
        assert_eq!(list, ["b", "a", "c"]);
        move_one(&mut list, |item| *item == "c", true);
        assert_eq!(list, ["b", "a", "c"]);
    }
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Draws the properties window.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use gpui::{
    AnyElement, ClickEvent, Context, Div, Focusable, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, ObjectFit, SharedString, Stateful, Window, black, div, img,
    prelude::*, px,
};
use jiff::{Timestamp, tz::TimeZone};

use super::checksum::{Comparison, compare};
use super::content::{Content, SHOWN};
use super::count::Counted;
use super::facts::{Class, Facts, Unix};
use super::page::{Category, Properties};
use super::permissions::may_change;
use super::report::octal;
use super::signature::is_marked;
use crate::format;
use crate::frame::{MAC_BUTTONS, frame, rounding, window_buttons};
use crate::icon::Icon;
use crate::motion::{drop_in, fade_in};
use crate::settings::{Sizes, Unit, Units};
use crate::theme::{MONO, SANS, Theme};
use crate::widgets::{
    action_button, bar, disk_bar, heading, keyboard, mono, segment, segments, starts_move, switch,
    window_glyph,
};

const PADDING: f32 = 18.;
const LABEL: f32 = 118.;
/// Bytes in one line of the signature.
const LINE: usize = 8;

/// What stands on the right of a row.
struct Shown {
    text: String,
    /// Smaller, below the text.
    note: Option<String>,
    /// Smaller, beside the text.
    aside: Option<String>,
    is_mono: bool,
    is_quiet: bool,
    /// What a click copies, if it is not the text.
    copy: Option<String>,
}

fn shown(text: impl Into<String>) -> Shown {
    Shown {
        text: text.into(),
        note: None,
        aside: None,
        is_mono: false,
        is_quiet: false,
        copy: None,
    }
}

impl Shown {
    fn note(mut self, note: impl Into<Option<String>>) -> Self {
        self.note = note.into();
        self
    }

    fn aside(mut self, aside: impl Into<Option<String>>) -> Self {
        self.aside = aside.into();
        self
    }

    fn mono(mut self) -> Self {
        self.is_mono = true;
        self
    }

    fn copy(mut self, text: impl Into<String>) -> Self {
        self.copy = Some(text.into());
        self
    }
}

/// The selected items do not agree.
fn different() -> Shown {
    Shown {
        is_quiet: true,
        ..shown("Different")
    }
}

fn path(path: &Path) -> Shown {
    shown(path.to_string_lossy()).mono()
}

fn yes_no(yes: bool) -> Shown {
    shown(if yes { "Yes" } else { "No" })
}

/// `1.2 MB` and beside it `1 234 567 bytes`. A click copies the plain number.
fn size(bytes: u64) -> Shown {
    let sizes = Sizes {
        units: Units::Decimal,
        unit: Unit::Bytes,
    };
    let exact = format::size_with(bytes, sizes);
    let exact = exact.trim_end_matches('B').trim_end().to_string();
    let short = format::size(bytes);
    let is_exact = short.ends_with(" B");
    shown(short)
        .aside((!is_exact).then(|| format!("{exact} bytes")))
        .copy(bytes.to_string())
}

fn date(time: SystemTime) -> Shown {
    let text = Timestamp::try_from(time).map(|time| {
        let time = time.to_zoned_datetime(TimeZone::system());
        time.strftime("%Y-%m-%d %H:%M:%S").to_string()
    });
    shown(text.unwrap_or_default()).aside(ago(time, SystemTime::now()))
}

/// None for the future, for example after the clock was wrong.
fn ago(time: SystemTime, now: SystemTime) -> Option<String> {
    let seconds = now.duration_since(time).ok()?.as_secs();
    let (number, one, many) = match seconds {
        0..60 => return Some("Just now".into()),
        60..3600 => (seconds / 60, "minute", "minutes"),
        3600..86_400 => (seconds / 3600, "hour", "hours"),
        86_400..2_592_000 => (seconds / 86_400, "day", "days"),
        2_592_000..31_536_000 => (seconds / 2_592_000, "month", "months"),
        _ => (seconds / 31_536_000, "year", "years"),
    };
    Some(format!("{} ago", format::count(number as usize, one, many)))
}

fn contents(counted: Counted) -> String {
    let number = |n: u64, one, many| format::count(n as usize, one, many);
    format!(
        "{}, {}",
        number(counted.files, "file", "files"),
        number(counted.folders, "folder", "folders")
    )
}

fn card(title: &'static str, rows: Vec<AnyElement>, theme: Theme) -> AnyElement {
    div()
        .debug_selector(|| format!("card {title}"))
        .p(px(6.))
        .flex()
        .flex_none()
        .flex_col()
        .rounded(px(12.))
        .bg(theme.raised)
        .child(
            div()
                .px(px(10.))
                .pt(px(8.))
                .pb(px(6.))
                .font_weight(FontWeight::BOLD)
                .child(title),
        )
        .children(rows)
        .into_any_element()
}

/// Text or controls in a card, in line with the rows.
fn part() -> Div {
    div().px(px(10.)).py(px(7.))
}

fn hint(text: impl Into<SharedString>, theme: Theme) -> AnyElement {
    part()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(theme.muted)
        .child(text.into())
        .into_any_element()
}

impl Properties {
    /// A name and its value. A click copies the value.
    fn row(
        &self,
        label: &'static str,
        value: Shown,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.named_row(label, label.into(), value, theme, cx)
    }

    fn named_row(
        &self,
        id: &'static str,
        label: SharedString,
        value: Shown,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(format!("value {id} {label}"));
        let is_copied = self.copied.as_ref() == Some(&id);
        let (icon, color) = if is_copied {
            (Icon::Check, theme.accent)
        } else {
            (Icon::Copy, theme.muted)
        };
        let copy = value.copy.unwrap_or_else(|| value.text.clone());
        let selector = format!("row {label}");
        div()
            .id(id.clone())
            .debug_selector(|| selector)
            .group(id.clone())
            .px(px(10.))
            .py(px(6.))
            .flex()
            .gap(px(12.))
            .rounded(px(8.))
            .cursor_pointer()
            .line_height(px(19.))
            .hover(|row| row.bg(theme.hover))
            .tab_index(0)
            .focus_visible(|row| row.bg(theme.track))
            .child(
                div()
                    .w(px(LABEL))
                    .flex_none()
                    .text_color(theme.muted)
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x(px(10.))
                            .child(
                                div()
                                    .min_w_0()
                                    .when(value.is_mono, |text| {
                                        text.font_family(MONO).text_size(px(12.))
                                    })
                                    .when(value.is_quiet, |text| text.text_color(theme.muted))
                                    .child(value.text),
                            )
                            .children(value.aside.map(|aside| {
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.muted)
                                    .when(value.is_mono, |aside| aside.font_family(MONO))
                                    .child(aside)
                            })),
                    )
                    .children(value.note.map(|note| {
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(theme.muted)
                            .child(note)
                    })),
            )
            .child(
                div()
                    .w(px(14.))
                    .h(px(19.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .when(!is_copied, |icon| {
                        icon.opacity(0.)
                            .group_hover(id.clone(), |icon| icon.opacity(1.))
                    })
                    .child(self.start.icons.draw(icon, 14., color)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.copy(id.clone(), copy.clone(), cx);
            }))
            .into_any_element()
    }

    fn title_bar(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("title bar")
            .h(px(46.))
            .flex_none()
            .pl(px(PADDING + MAC_BUTTONS))
            .pr(px(8.))
            .flex()
            .items_center()
            .justify_between()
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
            .child(heading("Properties").text_size(px(13.)))
            .children(window_buttons(theme, window))
    }

    fn header(&self, theme: Theme) -> Div {
        let single = self.report.single();
        let name = match (single, &self.report.items[..]) {
            (Some(item), _) => item.name.clone(),
            (_, []) => self
                .start
                .paths
                .first()
                .map_or_else(String::new, |path| super::name_of(path)),
            (_, items) => format!("{} items", items.len()),
        };
        let below = match single {
            Some(item) if item.class == Class::File => {
                format!("{} · {}", item.kind, format::size(item.size))
            }
            Some(item) => item.kind.clone(),
            None if self.report.items.is_empty() => String::new(),
            None => match self.report.common(|item| item.kind.clone()) {
                Some(kind) => kind,
                None => "Different types".into(),
            },
        };
        let picture = match (&self.thumb, single) {
            (Some(thumb), _) => img(thumb.clone())
                .max_w_full()
                .max_h_full()
                .rounded(px(4.))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            (None, Some(item)) if item.path.parent().is_none() => {
                self.start.icons.draw(Icon::Disk, 40., theme.muted)
            }
            (None, Some(item)) => {
                let is_dir = item.class == Class::Folder
                    || item
                        .link
                        .as_ref()
                        .is_some_and(|_| item.kind == "Link to a folder");
                let icon = self.start.icons.for_entry(Path::new(&item.name), is_dir);
                let color = theme.of_icon(icon.icon);
                self.start.icons.draw_entry(&icon, 40., color)
            }
            (None, None) => self.start.icons.draw(Icon::File, 40., theme.muted),
        };
        div()
            .flex_none()
            .px(px(PADDING))
            .pb(px(14.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .size(px(72.))
                    .flex_none()
                    .p(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .bg(theme.raised)
                    .child(picture),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .debug_selector(|| "name".into())
                            .text_size(px(16.))
                            .line_height(px(21.))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(3)
                            .child(name),
                    )
                    .child(div().text_color(theme.muted).child(below)),
            )
    }

    fn strip(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let all = self.categories();
        if all.len() < 2 {
            return None;
        }
        let items = all.into_iter().map(|category| {
            segment(category.name(), self.category == category, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.open_category(category, cx)))
        });
        Some(
            div()
                .flex_none()
                .px(px(PADDING))
                .pb(px(12.))
                .flex()
                .child(segments(theme).children(items)),
        )
    }

    // General

    fn general(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(item) = self.report.single() else {
            return self.several(theme, cx);
        };
        let mut rows = vec![self.row("Type", shown(&item.kind), theme, cx)];
        if let Some(extension) = &item.extension {
            rows.push(self.row("Extension", shown(extension), theme, cx));
        }
        if let Some(link) = &item.link {
            let note = match link.resolved {
                Some(_) => "The target exists",
                None => "The target does not exist",
            };
            let target = path(&link.target).note(note.to_string());
            rows.push(self.row("Target", target, theme, cx));
        }
        if let Some(location) = item.location() {
            rows.push(self.row("Location", path(location), theme, cx));
        }
        rows.push(self.row("Full path", path(&item.path), theme, cx));
        rows.extend(self.size_rows(item, theme, cx));
        if item
            .link
            .as_ref()
            .is_some_and(|link| link.resolved.is_some())
        {
            let open = action_button("Properties of the target", false, true, theme)
                .on_click(cx.listener(|this, _, _, cx| this.open_target(cx)));
            rows.push(part().flex().child(open).into_any_element());
        }
        let mut cards = vec![card("General", rows, theme)];

        cards.extend(self.disk_card_first(item, theme, cx));
        cards.extend(self.content_facts(theme, cx));
        if item.class == Class::File {
            cards.push(self.program_card(item, theme, cx));
        }

        let dates = [
            ("Created", item.created),
            ("Modified", item.modified),
            ("Last opened", item.opened),
            ("Changed", item.changed),
        ];
        let dates = dates.into_iter().filter_map(|(name, time)| {
            let mut value = date(time?);
            if name == "Changed" {
                // Few people know this one.
                value.aside = Some("Content, name or permissions".into());
            }
            Some(self.row(name, value, theme, cx))
        });
        let dates = dates.collect();
        cards.push(card("Dates", dates, theme));

        let flags = vec![
            self.row("Read-only", yes_no(item.read_only), theme, cx),
            self.row("Hidden", yes_no(item.hidden), theme, cx),
        ];
        cards.push(card("Attributes", flags, theme));
        cards
    }

    fn size_rows(&self, item: &Facts, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if item.class != Class::Folder {
            let mut rows = vec![self.row("Size", size(item.size), theme, cx)];
            if let Some(on_disk) = item.on_disk {
                rows.push(self.row("Size on disk", size(on_disk), theme, cx));
            }
            return rows;
        }
        self.count_rows(theme, cx)
    }

    /// Numbers that grow while the window is open.
    fn count_rows(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(counted) = self.count.as_ref().map(|count| count.now()) else {
            return Vec::new();
        };
        let mut rows = vec![
            self.row("Contents", shown(contents(counted)), theme, cx),
            self.row("Size", size(counted.size), theme, cx),
        ];
        if cfg!(unix) {
            rows.push(self.row("Size on disk", size(counted.on_disk), theme, cx));
        }
        if counted.locked > 0 {
            let folders = format::count(counted.locked as usize, "folder", "folders");
            rows.push(hint(
                format!("{folders} could not be read and are not included."),
                theme,
            ));
        }
        if self.is_counting || !counted.is_done {
            let (text, name) = if self.is_counting {
                ("Counting", "Stop")
            } else {
                ("Stopped, so there is more than this", "Count again")
            };
            let button =
                action_button(name, false, true, theme).on_click(cx.listener(|this, _, _, cx| {
                    if this.is_counting {
                        this.stop_count(cx);
                    } else {
                        this.start_count(cx);
                    }
                }));
            rows.push(
                part()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_color(theme.muted).child(text))
                    .child(button)
                    .into_any_element(),
            );
        }
        rows
    }

    fn several(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let report = &self.report;
        let of = |class: Class| report.items.iter().filter(|i| i.class == class).count();
        let (files, folders, links) = (of(Class::File), of(Class::Folder), of(Class::Link));
        let mut parts = Vec::new();
        for (number, one, many) in [
            (files, "file", "files"),
            (folders, "folder", "folders"),
            (links, "link", "links"),
            (
                report.items.len() - files - folders - links,
                "other",
                "others",
            ),
        ] {
            if number > 0 {
                parts.push(format::count(number, one, many));
            }
        }
        let mut total = vec![self.row("Selected", shown(parts.join(", ")), theme, cx)];
        total.extend(self.count_rows(theme, cx));

        let value = |value: Option<Option<String>>| match value {
            Some(Some(text)) => shown(text),
            Some(None) => shown("None"),
            None => different(),
        };
        let unix = |text: fn(&Unix) -> String| report.common(|item| item.unix.as_ref().map(text));
        let time = |time: fn(&Facts) -> Option<SystemTime>| {
            report
                .common(time)
                .map_or_else(different, |t| t.map_or_else(|| shown("Unknown"), date))
        };
        let flag = |flag: fn(&Facts) -> bool| report.common(flag).map_or_else(different, yes_no);
        let location = report.common(|item| item.location().map(Path::to_path_buf));
        let location = match &location {
            Some(Some(folder)) => path(folder),
            Some(None) => shown("None"),
            None => different(),
        };
        let mut rows = vec![
            ("Type", value(report.common(|item| Some(item.kind.clone())))),
            (
                "Extension",
                value(report.common(|item| item.extension.clone())),
            ),
            ("Location", location),
            ("Created", time(|item| item.created)),
            ("Modified", time(|item| item.modified)),
            ("Last opened", time(|item| item.opened)),
            ("Read-only", flag(|item| item.read_only)),
            ("Hidden", flag(|item| item.hidden)),
        ];
        if report.items.iter().any(|item| item.unix.is_some()) {
            rows.extend([
                ("Owner", value(unix(Unix::owner_text))),
                ("Group", value(unix(Unix::group_text))),
                (
                    "Permissions",
                    value(unix(|unix| {
                        format!("{}  {}", format::permissions(unix.mode), octal(unix.mode))
                    }))
                    .mono(),
                ),
            ]);
        }
        let rows = rows
            .into_iter()
            .map(|(name, value)| self.row(name, value, theme, cx));
        let rows = rows.collect();
        vec![
            card("Together", total, theme),
            card("In common", rows, theme),
        ]
    }

    /// What the file holds, for pictures and text.
    fn content_facts(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(Ok(content)) = &self.report.content else {
            return Vec::new();
        };
        let mut cards = Vec::new();
        if let Some(image) = &content.image {
            let pixels = u64::from(image.width) * u64::from(image.height);
            let rows = vec![
                self.row(
                    "Dimensions",
                    shown(format!("{} × {}", image.width, image.height))
                        .aside(format!("{:.1} megapixels", pixels as f64 / 1e6)),
                    theme,
                    cx,
                ),
                self.row(
                    "Color",
                    shown(&image.color).aside(format!("{} bits per channel", image.bits)),
                    theme,
                    cx,
                ),
                self.row("Format", shown(&image.format), theme, cx),
            ];
            cards.push(card("Image", rows, theme));
        }
        if let Some(text) = &content.text {
            let lines = shown(text.lines.to_string());
            let lines = lines.note(text.is_cut.then(|| "In the first megabyte".into()));
            let mut rows = vec![
                self.row("Lines", lines, theme, cx),
                self.row("Encoding", shown(text.encoding), theme, cx),
            ];
            if let Some(endings) = text.endings {
                rows.push(self.row("Line endings", shown(endings), theme, cx));
            }
            cards.push(card("Text", rows, theme));
        }
        cards
    }

    fn program_card(&self, item: &Facts, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let program = self.report.program.as_ref();
        let own = program.and_then(|program| program.own.as_ref());
        let system = program.and_then(|program| program.system.as_ref());
        let name = match (own, system) {
            (Some((name, _)), _) | (None, Some(name)) => name.clone(),
            _ => "Default program of the system".into(),
        };
        let Some(extension) = &item.extension else {
            let rows = vec![
                self.row("Program", shown(name), theme, cx),
                hint(
                    "Files without an extension open in the default program of your system.",
                    theme,
                ),
            ];
            return card("Opens with", rows, theme);
        };
        let choose = div()
            .id("program")
            .debug_selector(|| "program".into())
            .h(px(34.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .bg(theme.hover)
            .cursor_pointer()
            .hover(|button| button.bg(theme.track))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                window_glyph("M2.5 4.5L6 8L9.5 4.5", theme.muted)
                    .size(px(10.))
                    .flex_none(),
            )
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.show_programs(event.position(), window, cx);
            }));
        let from = if own.is_some() {
            "Chosen in usrfm"
        } else {
            "Default of your system"
        };
        let rows = vec![
            part().child(keyboard(choose, theme)).into_any_element(),
            hint(
                format!("{from}. A change applies to all .{extension} files in usrfm."),
                theme,
            ),
        ];
        card("Opens with", rows, theme)
    }

    // Permissions

    fn permissions(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(item) = self.report.single() else {
            return Vec::new();
        };
        let (Some(unix), Some(old)) = (&item.unix, item.mode()) else {
            return Vec::new();
        };
        let mode = self.mode.unwrap_or(old);
        let may_change = may_change(unix.owner_id) != Some(false);
        let is_free = may_change && self.applying.is_none();
        let is_folder = item.class == Class::Folder;

        let mut owner = vec![
            self.row("Owner", shown(unix.owner_text()), theme, cx),
            self.row("Group", shown(unix.group_text()), theme, cx),
        ];

        let names = if is_folder {
            ["List", "Change", "Enter"]
        } else {
            ["Read", "Write", "Run"]
        };
        let cell = || div().flex_1().flex().justify_center();
        let mut rows = vec![
            part()
                .flex()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(div().w(px(LABEL)).flex_none())
                .children(names.map(|name| cell().child(name)))
                .into_any_element(),
        ];
        for (ix, who) in ["Owner", "Group", "Others"].into_iter().enumerate() {
            let boxes = (0..3).map(|right| {
                let bit = 0o400 >> (ix * 3 + right);
                cell().child(self.check_box(bit, mode & bit != 0, is_free, theme, cx))
            });
            rows.push(
                part()
                    .flex()
                    .items_center()
                    .child(div().w(px(LABEL)).flex_none().child(who))
                    .children(boxes)
                    .into_any_element(),
            );
        }
        let text = shown(format::permissions(mode)).mono();
        rows.push(self.row("As text", text, theme, cx));
        rows.push(self.row("As a number", shown(octal(mode)).mono(), theme, cx));
        if !may_change {
            rows.push(hint(
                format!(
                    "Only {} can change these permissions.",
                    unix.owner.as_deref().unwrap_or("the owner")
                ),
                theme,
            ));
        } else {
            if is_folder {
                let toggle =
                    switch("inside", self.inside, theme).on_click(cx.listener(|this, _, _, cx| {
                        this.inside = !this.inside && this.applying.is_none();
                        cx.notify();
                    }));
                rows.push(
                    part()
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .child(div().flex_1().min_w_0().child("Also everything inside"))
                        .child(keyboard(toggle, theme))
                        .into_any_element(),
                );
            }
            rows.push(self.apply_bar(theme, cx));
        }
        if is_folder {
            rows.push(hint(
                "List: see the names inside. Change: add, rename and delete. Enter: open what is \
                 inside.",
                theme,
            ));
        }

        let special: Vec<_> = [
            (0o4000, "Set user ID"),
            (0o2000, "Set group ID"),
            (0o1000, "Sticky"),
        ]
        .into_iter()
        .filter(|(bit, _)| mode & bit != 0)
        .map(|(_, name)| name)
        .collect();
        let special = if special.is_empty() {
            shown("None")
        } else {
            shown(special.join(", ")).note("They stay as they are".to_string())
        };
        owner.push(self.row("Special rights", special, theme, cx));
        vec![
            card("Permissions", rows, theme),
            card("Owner and special rights", owner, theme),
        ]
    }

    fn apply_bar(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        if let Some(progress) = self.applying.clone() {
            let done = progress.done.load(Ordering::Relaxed) as usize;
            return part()
                .flex()
                .items_center()
                .justify_between()
                .text_color(theme.muted)
                .child(format!("{} changed", format::count(done, "item", "items")))
                .child(
                    action_button("Stop", false, true, theme)
                        .on_click(move |_, _, _| progress.cancel()),
                )
                .into_any_element();
        }
        let is_changed = self.mode.is_some() || self.inside;
        let reset = action_button("Reset", false, is_changed, theme).when(is_changed, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.reset_rights(cx)))
        });
        let apply = action_button("Apply", true, is_changed, theme).when(is_changed, |button| {
            button.on_click(cx.listener(|this, _, window, cx| this.apply_rights(window, cx)))
        });
        part()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(reset)
            .child(apply)
            .into_any_element()
    }

    fn check_box(
        &self,
        bit: u32,
        on: bool,
        enabled: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let fill = match (on, enabled) {
            (true, true) => theme.accent,
            (true, false) => theme.muted,
            (false, _) => theme.panel,
        };
        let check = window_glyph("M2.5 6.2L5 8.7L9.5 3.7", theme.panel);
        let check_box = div()
            .id(("right", bit as usize))
            .debug_selector(|| format!("right {bit:o}"))
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(fill)
            .border_1()
            .border_color(if on { fill } else { theme.track })
            .when(on, |check_box| check_box.child(check));
        if !enabled {
            return check_box;
        }
        keyboard(check_box, theme)
            .cursor_pointer()
            .hover(|check_box| check_box.border_color(theme.muted))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_right(bit, cx)))
    }

    // Content

    fn content(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(item) = self.report.single() else {
            return Vec::new();
        };
        let signature = match &self.report.content {
            None => vec![hint("Reading", theme)],
            Some(Err(error)) => vec![hint(format!("Cannot read the file: {error}."), theme)],
            Some(Ok(content)) if content.head.is_empty() => {
                vec![hint("The file is empty, so it has no signature.", theme)]
            }
            Some(Ok(content)) => self.signature(content, theme, cx),
        };
        vec![
            card("File signature", signature, theme),
            self.checksums(item, theme, window, cx),
        ]
    }

    fn signature(
        &self,
        content: &Content,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let found = content.found;
        let mut rows = Vec::new();
        match (found, &content.text) {
            (Some(found), _) => {
                rows.push(self.row("Looks like", shown(found.name), theme, cx));
                rows.push(self.row("MIME type", shown(found.mime).mono(), theme, cx));
            }
            (None, Some(_)) => rows.push(self.row(
                "Looks like",
                shown("Plain text").note("Text files have no signature".to_string()),
                theme,
                cx,
            )),
            (None, None) => rows.push(self.row("Looks like", shown("Unknown"), theme, cx)),
        }
        rows.extend(content.mismatch.clone().map(|text| {
            part()
                .child(
                    div()
                        .debug_selector(|| "mismatch".into())
                        .p(px(12.))
                        .flex()
                        .gap(px(10.))
                        .rounded(px(8.))
                        .bg(theme.panel)
                        .border_1()
                        .border_color(theme.track)
                        .line_height(px(18.))
                        .child(self.start.icons.draw(Icon::Info, 17., theme.accent))
                        .child(div().flex_1().min_w_0().child(text)),
                )
                .into_any_element()
        }));

        let is_marked = |at: usize| found.is_some_and(|found| is_marked(found, at));
        let lines = content.head.chunks(LINE).enumerate().map(|(line, bytes)| {
            let cells = |width: f32, text: fn(u8) -> String| {
                (0..LINE).map(move |ix| {
                    let color = if is_marked(line * LINE + ix) {
                        theme.accent
                    } else {
                        theme.text
                    };
                    div()
                        .w(px(width))
                        .flex_none()
                        .text_color(color)
                        .children(bytes.get(ix).copied().map(text))
                })
            };
            div()
                .flex()
                .child(
                    div()
                        .w(px(32.))
                        .flex_none()
                        .text_color(theme.muted)
                        .child(format!("{:02x}", line * LINE)),
                )
                .children(cells(25., |byte| format!("{byte:02x}")))
                .child(div().w(px(14.)).flex_none())
                .children(cells(9., |byte| {
                    // Other characters could break the line.
                    let char = if byte.is_ascii_graphic() { byte } else { b'.' };
                    char::from(char).to_string()
                }))
        });
        let hex = super::checksum::hex(&content.head);
        let id = SharedString::from("first bytes");
        let is_copied = self.copied.as_ref() == Some(&id);
        let bytes = div()
            .id(id.clone())
            .debug_selector(|| "first bytes".into())
            .px(px(14.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(theme.frame)
            .border_1()
            .border_color(theme.border)
            .font_family(MONO)
            .text_size(px(12.))
            .line_height(px(20.))
            .cursor_pointer()
            .hover(|bytes| bytes.border_color(theme.track))
            .children(lines)
            .on_click(cx.listener(move |this, _, _, cx| this.copy(id.clone(), hex.clone(), cx)));
        rows.push(part().child(keyboard(bytes, theme)).into_any_element());

        let number = format::count(content.head.len(), "byte", "bytes");
        let place = found
            .map(|found| found.parts[0].0)
            .filter(|at| *at >= SHOWN);
        let text = match place {
            _ if is_copied => "Copied".to_string(),
            Some(at) => format!("The first {number}. The signature is at byte {at}."),
            None => format!("The first {number}. A click copies them."),
        };
        rows.push(hint(text, theme));
        rows
    }

    fn checksums(
        &self,
        item: &Facts,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = Vec::new();
        if let Some(progress) = &self.summing {
            let done = progress.done.load(Ordering::Relaxed);
            let part_done = if item.size == 0 {
                1.
            } else {
                (done as f64 / item.size as f64).min(1.) as f32
            };
            let cancel = {
                let progress = progress.clone();
                action_button("Cancel", false, true, theme)
                    .on_click(move |_, _, _| progress.cancel())
            };
            rows.push(
                part()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(bar("checksums", part_done, theme.accent, theme).flex_1())
                    .child(
                        mono(format!("{:.0}%", part_done * 100.))
                            .w(px(38.))
                            .flex_none()
                            .text_size(px(12.)),
                    )
                    .child(cancel)
                    .into_any_element(),
            );
        } else if let Some(sums) = &self.report.sums {
            for (name, sum) in sums.all() {
                rows.push(self.named_row("sum", name.into(), shown(sum).mono(), theme, cx));
            }
        } else {
            let text = match &self.sums_error {
                Some(error) => format!("Cannot calculate them: {error}."),
                None => format!(
                    "SHA-256, BLAKE3, SHA-1, MD5 and CRC32. Reads the whole file, {}.",
                    format::size(item.size)
                ),
            };
            rows.push(
                part()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(theme.muted)
                            .child(text),
                    )
                    .child(
                        action_button("Calculate", false, true, theme)
                            .on_click(cx.listener(|this, _, _, cx| this.start_sums(cx))),
                    )
                    .into_any_element(),
            );
        }
        rows.push(self.compare_field(theme, window, cx));
        card("Checksums", rows, theme)
    }

    fn compare_field(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let is_editing = self.compare.focus_handle(cx).is_focused(window);
        let pasted = self.compare.read(cx).text();
        let answer = match &self.report.sums {
            None if pasted.trim().is_empty() => None,
            None => Some((
                "Calculate the checksums to compare".to_string(),
                theme.muted,
            )),
            Some(sums) => match compare(pasted, sums) {
                Comparison::Empty => None,
                Comparison::Unknown => Some((
                    "This is not a SHA-256, BLAKE3, SHA-1, MD5 or CRC32 checksum".into(),
                    theme.muted,
                )),
                Comparison::Same(name) => {
                    Some((format!("The {name} checksum is the same"), theme.accent))
                }
                Comparison::Different(names) => {
                    let text = match names.as_slice() {
                        [name] => format!("The {name} checksum is different"),
                        names => format!("The {} checksums are different", names.join(" and ")),
                    };
                    Some((text, theme.danger))
                }
            },
        };
        let field = div()
            .debug_selector(|| "field compare".into())
            .h(px(34.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(if is_editing {
                theme.accent
            } else {
                theme.border
            })
            .font_family(MONO)
            .text_size(px(12.))
            .child(div().flex_1().min_w_0().child(self.compare.clone()));
        part()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(field)
            .children(answer.map(|(text, color)| {
                div()
                    .debug_selector(|| "comparison".into())
                    .text_size(px(12.))
                    .text_color(color)
                    .child(text)
            }))
            .into_any_element()
    }

    // Details

    fn details(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(item) = self.report.single() else {
            return Vec::new();
        };
        let mut cards = Vec::new();
        if !self.is_mount_point(item) {
            cards.extend(self.disk_card(theme, cx));
        }
        let mut rows = Vec::new();
        if let Some(mime) = self.report.mime_type() {
            rows.push(self.row("MIME type", shown(mime).mono(), theme, cx));
        }
        if let Some(unix) = &item.unix {
            rows.extend([
                self.row("Inode", shown(unix.inode.to_string()).mono(), theme, cx),
                self.row(
                    "Hard links",
                    shown(unix.links.to_string()).mono(),
                    theme,
                    cx,
                ),
                self.row("Device number", shown(unix.device_text()).mono(), theme, cx),
            ]);
        }
        if !rows.is_empty() {
            cards.push(card("File system entry", rows, theme));
        }
        if !self.report.attributes.is_empty() {
            let rows = self.report.attributes.iter().map(|(name, value)| {
                // Their names are long, so the value goes below.
                self.named_row(
                    "attribute",
                    "".into(),
                    shown(name).mono().note(value.clone()).copy(value),
                    theme,
                    cx,
                )
            });
            let rows = rows.collect();
            cards.push(card("Extended attributes", rows, theme));
        }
        cards
    }

    fn is_mount_point(&self, item: &Facts) -> bool {
        let mount = self.report.mount.as_ref();
        item.class == Class::Folder && mount.is_some_and(|mount| mount.point == item.path)
    }

    /// For a disk itself, how full it is comes right after the name.
    fn disk_card_first(
        &self,
        item: &Facts,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.is_mount_point(item)
            .then(|| self.disk_card(theme, cx))
            .flatten()
    }

    fn disk_card(&self, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mount = self.report.mount.as_ref()?;
        let mut rows = Vec::new();
        if let (Some((total, free)), Some(used)) = (mount.space, mount.used()) {
            let filled = (used as f64 / total as f64) as f32;
            let fact = |bytes: u64, what: &'static str| {
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .child(mono(format::size(bytes)).font_weight(FontWeight::BOLD))
                    .child(div().text_size(px(12.)).text_color(theme.muted).child(what))
            };
            rows.push(
                part()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(disk_bar("disk", filled, theme))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_between()
                            .gap_x(px(12.))
                            .child(fact(used, "used"))
                            .child(fact(free, "free"))
                            .child(fact(total, "in all")),
                    )
                    .into_any_element(),
            );
        }
        let file_system =
            shown(&mount.file_system).note(mount.read_only.then(|| "Can only be read".into()));
        rows.extend([
            self.row("Mounted at", path(&mount.point), theme, cx),
            self.row("Device", shown(&mount.device).mono(), theme, cx),
            self.row("File system", file_system, theme, cx),
        ]);
        Some(card("Disk", rows, theme))
    }

    // Around it

    fn footer(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let is_ready = !self.report.items.is_empty();
        let copy = action_button("Copy JSON", false, is_ready, theme).when(is_ready, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.copy_json(cx)))
        });
        let export = action_button("Export JSON", false, is_ready, theme)
            .when(is_ready, |button| {
                button.on_click(cx.listener(|this, _, window, cx| this.export(window, cx)))
            });
        div()
            .flex_none()
            .px(px(PADDING))
            .py(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(theme.border)
            .child(
                div()
                    .debug_selector(|| "note".into())
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .line_clamp(3)
                    .children(self.note.as_ref().map(|note| {
                        let color = if note.is_problem {
                            theme.danger
                        } else {
                            theme.muted
                        };
                        div().text_color(color).child(note.text.clone())
                    })),
            )
            .child(copy)
            .child(export)
    }

    fn question(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let item = self.report.single().filter(|_| self.is_asking)?;
        let counted = self.count.as_ref().map(|count| count.now());
        let what = match counted {
            Some(counted) if counted.is_done => contents(counted),
            _ => "Everything".into(),
        };
        let text = format!(
            "{what} in “{}” get the same read and write permissions. Links and other disks are \
             left out. Who can run a file or enter a folder stays as it is. usrfm cannot undo \
             this.",
            item.name
        );
        let cancel = action_button("Cancel", false, true, theme)
            .on_click(cx.listener(|this, _, window, cx| this.close_question(window, cx)));
        let change = action_button("Change all", true, true, theme)
            .on_click(cx.listener(|this, _, _, cx| this.apply_now(cx)));
        let dialog = div()
            .debug_selector(|| "question".into())
            .w(px(400.).min(window.viewport_size().width - px(64.)))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .rounded(px(12.))
            .bg(theme.raised)
            .shadow_lg()
            .child(heading("Change everything inside?"))
            .child(
                div()
                    .line_height(px(20.))
                    .text_color(theme.muted)
                    .child(text),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(cancel)
                    .child(change),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .rounded(rounding(window))
                .bg(black().opacity(0.55))
                .child(drop_in(dialog, 10., "question in")),
        )
    }
}

impl Render for Properties {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let body = if let Some(error) = &self.error {
            let again = action_button("Try again", false, true, theme)
                .on_click(cx.listener(|this, _, _, cx| this.read(cx)));
            div()
                .debug_selector(|| "error".into())
                .flex_1()
                .p(px(24.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(16.))
                .text_center()
                .child(self.start.icons.draw(Icon::Info, 40., theme.muted))
                .child(error.clone())
                .child(again)
                .into_any_element()
        } else if self.report.items.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted)
                .child("Reading")
                .into_any_element()
        } else {
            let cards = match self.category {
                Category::General => self.general(theme, cx),
                Category::Permissions => self.permissions(theme, cx),
                Category::Content => self.content(theme, window, cx),
                Category::Details => self.details(theme, cx),
            };
            // Each category keeps its own scroll position.
            div()
                .id(self.category.name())
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(PADDING))
                .pb(px(PADDING))
                .child(fade_in(
                    div().flex().flex_col().gap(px(12.)).children(cards),
                    SharedString::from(format!("page {}", self.category.name())),
                ))
                .into_any_element()
        };
        let content = div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::copy_path))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_key(event, window, cx);
            }))
            // Later than the press, so a double click still arrives.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                if starts_move(&mut this.moving, event) {
                    window.start_window_move();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.moving = None),
            )
            .size_full()
            .flex()
            .flex_col()
            .rounded(rounding(window))
            .bg(theme.panel)
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(self.start.font_size))
            .child(self.title_bar(theme, window, cx))
            .when(self.error.is_none(), |content| {
                content
                    .child(self.header(theme))
                    .children(self.strip(theme, cx))
            })
            .child(body)
            .child(self.footer(theme, cx))
            .children(self.question(theme, window, cx))
            .children(self.menu.as_ref().map(|(menu, _)| menu.clone()));
        // Beside the page, so the keys of the dialog do not reach it.
        let content = div()
            .relative()
            .size_full()
            .child(content)
            .children(self.path_dialog.as_ref().map(|(dialog, _)| dialog.clone()));
        frame(content, theme, window)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn says_how_long_ago() {
        let now = SystemTime::now();
        let ago = |seconds| ago(now - Duration::from_secs(seconds), now).unwrap();
        assert_eq!(ago(3), "Just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(7300), "2 hours ago");
        assert_eq!(ago(86_400 * 800), "2 years ago");
        assert_eq!(super::ago(now + Duration::from_secs(60), now), None);
    }

    #[test]
    fn copies_the_exact_size() {
        let shown = size(1_234_567);
        assert_eq!(shown.copy.unwrap(), "1234567");
        assert_eq!(
            shown.aside.unwrap().replace('\u{2009}', ""),
            "1234567 bytes"
        );
        assert_eq!(size(10).aside, None);
    }
}

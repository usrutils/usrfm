// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The top of the My PC page: the time and how the PC is doing.

use std::sync::LazyLock;

use gpui::{AnyElement, Div, FontWeight, SharedString, Task, div, px};
use jiff::{Timestamp, tz::TimeZone};
use sysinfo::{MemoryRefreshKind, System};

use super::view::OVERVIEW;
use super::*;
use crate::format;
use crate::widgets::{mono, ring};

/// Between two looks at the system.
const PAUSE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Overview {
    facts: Facts,
    /// Only runs while the page is open.
    running: Option<Task<()>>,
}

/// As shown, so nothing is drawn again when nothing visible changed.
#[derive(Debug, Clone, Default, PartialEq)]
struct Facts {
    time: String,
    date: String,
    /// In percent.
    processor: u8,
    memory: u8,
    memory_text: String,
    up: String,
}

/// What stays the same while the PC runs.
struct Machine {
    system: String,
    kernel: String,
    name: String,
    processor: String,
}

static MACHINE: LazyLock<Machine> = LazyLock::new(|| Machine {
    system: System::name().unwrap_or_else(|_| std::env::consts::OS.into()),
    kernel: System::kernel_version().unwrap_or_default(),
    name: System::host_name().unwrap_or_default(),
    processor: {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        format::count(threads, "thread", "threads")
    },
});

/// Without a system, the clock still runs.
fn read(system: Option<&mut System>) -> Facts {
    let (mut processor, mut used, mut total) = (0., 0, 0);
    if let Some(system) = system {
        system.refresh_cpu_usage();
        system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        processor = system.global_cpu_usage();
        (used, total) = (system.used_memory(), system.total_memory());
    }
    let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
    let percent = |part: f32| part.clamp(0., 100.).round() as u8;
    Facts {
        time: now.strftime("%H:%M").to_string(),
        date: now.strftime("%A, %-d %B %Y").to_string(),
        processor: percent(processor),
        memory: percent(used as f32 / total.max(1) as f32 * 100.),
        memory_text: format!("{} of {}", format::size(used), format::size(total)),
        up: System::uptime().map_or_else(|_| "unknown".into(), up_text),
    }
}

fn up_text(seconds: u64) -> String {
    let minutes = seconds / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{} {hours} h", format::count(days as usize, "day", "days")),
    }
}

impl Explorer {
    /// Starts or stops looking at the system. For every change of the page.
    pub(super) fn follow_system(&mut self, cx: &mut Context<Self>) {
        let is_shown = self.page == Page::Computer && !self.is_hidden_here(OVERVIEW);
        if !is_shown {
            self.overview.running = None;
            return;
        }
        // The clock would keep tests from ever becoming idle.
        if cfg!(test) || self.overview.running.is_some() {
            return;
        }
        self.overview.running = Some(cx.spawn(async move |this, cx| {
            let mut system = System::new().ok();
            loop {
                let read = cx.background_spawn(async move {
                    LazyLock::force(&MACHINE);
                    let facts = read(system.as_mut());
                    (system, facts)
                });
                let facts;
                (system, facts) = read.await;
                let shown = this.update(cx, |this, cx| {
                    if this.overview.facts != facts {
                        this.overview.facts = facts;
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(PAUSE).await;
            }
        }));
    }

    pub(super) fn overview_part(&self, theme: Theme) -> AnyElement {
        let facts = &self.overview.facts;
        // Nothing jumps when the first facts arrive.
        let machine = (!facts.time.is_empty()).then(|| &*MACHINE);
        let text = |get: fn(&Machine) -> &String| {
            SharedString::from(
                machine
                    .map(|machine| get(machine).clone())
                    .unwrap_or_default(),
            )
        };
        let gauge = |title, percent: u8, note: SharedString| {
            fact(title, format!("{percent}%").into(), note, theme).child(ring(
                f32::from(percent) / 100.,
                30.,
                theme,
            ))
        };
        let clock = div()
            .flex_grow(1.)
            .flex_basis(px(260.))
            .flex()
            .flex_col()
            .justify_center()
            .child(
                mono(facts.time.clone())
                    .h(px(62.))
                    .text_size(px(56.))
                    .line_height(px(62.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                div()
                    .h(px(22.))
                    .text_size(px(15.))
                    .text_color(theme.muted)
                    .child(facts.date.clone()),
            );
        let row = || div().flex().flex_wrap().gap(px(10.));
        let up = SharedString::from(facts.up.clone());
        div()
            .debug_selector(|| "overview".into())
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(20.))
            .child(clock)
            .child(
                row()
                    .flex_grow(2.)
                    .flex_basis(px(440.))
                    .child(gauge(
                        "Processor",
                        facts.processor,
                        text(|pc| &pc.processor),
                    ))
                    .child(gauge(
                        "Memory",
                        facts.memory,
                        facts.memory_text.clone().into(),
                    ))
                    .child(fact(
                        "System",
                        text(|pc| &pc.system),
                        text(|pc| &pc.kernel),
                        theme,
                    ))
                    .child(fact("Running for", up, text(|pc| &pc.name), theme)),
            )
            .into_any_element()
    }
}

fn fact(title: &'static str, value: SharedString, note: SharedString, theme: Theme) -> Div {
    let small = |text: SharedString| {
        div()
            .h(px(16.))
            .truncate()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(theme.muted)
            .child(text)
    };
    div()
        .flex_grow(1.)
        .flex_basis(px(200.))
        .min_w_0()
        .px(px(18.))
        .py(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(12.))
        .bg(theme.raised)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(small(title.into()))
                .child(
                    div()
                        .h(px(22.))
                        .truncate()
                        .text_size(px(15.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .child(value),
                )
                .child(small(note)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_it_runs() {
        assert_eq!(up_text(59), "0 min");
        assert_eq!(up_text(3 * 3600 + 5 * 60), "3 h 5 min");
        assert_eq!(up_text(86_400 + 7200), "1 day 2 h");
        assert_eq!(up_text(3 * 86_400), "3 days 0 h");
    }

    #[test]
    fn reads_this_pc() {
        let facts = read(System::new().ok().as_mut());
        assert_eq!(facts.time.len(), 5);
        assert!(facts.memory > 0 && facts.processor <= 100);
        assert!(facts.date.contains("20"));
    }
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How running file operations look: the strip below the files, and the questions.

use gpui::{AnyElement, Div, FontWeight, KeyDownEvent, Stateful, WindowId, black, deferred};

use super::*;
use crate::file_ops::{Choice, Conflict, ConflictKind, Problem, Side, name_of};
use crate::format;
use crate::motion::drop_in;
use crate::operations::{Outcome, Running, belongs_here};
use crate::widgets::{action_button, bar, heading, mono, switch, tip, window_glyph};
use crate::wormhole_panel::time_left;

/// More operations at once are only counted.
const SHOWN: usize = 3;
const CLOSE: &str = "M1.5 1.5L10.5 10.5M10.5 1.5L1.5 10.5";

enum Dialog {
    /// The last window should close while something runs.
    Closing,
    Conflict(usize),
    Problems(usize),
}

impl Explorer {
    fn dialog(&self, here: WindowId, cx: &gpui::App) -> Option<Dialog> {
        let operations = self.work.operations.read(cx);
        if operations.closing == Some(here) && !operations.running.is_empty() {
            return Some(Dialog::Closing);
        }
        let mut running = operations.running.iter();
        let asks = running.find(|one| one.conflict.is_some() && belongs_here(one.window, here, cx));
        if let Some(asks) = asks {
            return Some(Dialog::Conflict(asks.id));
        }
        let open = self.work.problems_of?;
        let is_there = operations.outcomes.iter().any(|one| one.id == open);
        is_there.then_some(Dialog::Problems(open))
    }

    /// A dialog takes the keys while it is open and then gives them back.
    pub(super) fn focus_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = self
            .dialog(window.window_handle().window_id(), cx)
            .is_some();
        if is_open && self.work.before_dialog.is_none() {
            self.menu = None;
            self.work.before_dialog = Some(window.focused(cx));
            window.focus(&self.work.dialog, cx);
        } else if !is_open && let Some(before) = self.work.before_dialog.take() {
            self.work.for_all = false;
            window.focus(&before.unwrap_or_else(|| self.focus.clone()), cx);
        }
    }

    fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.dialog(window.window_handle().window_id(), cx) {
            Some(Dialog::Closing) => self.set_closing(None, cx),
            Some(Dialog::Conflict(id)) => {
                self.work
                    .operations
                    .update(cx, |all, cx| all.cancel(id, cx));
            }
            Some(Dialog::Problems(id)) => {
                self.work.problems_of = None;
                self.work
                    .operations
                    .update(cx, |all, cx| all.dismiss(id, cx));
            }
            None => {}
        }
        self.focus_dialog(window, cx);
        cx.notify();
    }

    fn set_closing(&mut self, closing: Option<WindowId>, cx: &mut Context<Self>) {
        self.work.operations.update(cx, |operations, cx| {
            operations.closing = closing;
            cx.notify();
        });
    }

    // The strip

    pub(super) fn operations_strip(
        &self,
        theme: Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let here = window.window_handle().window_id();
        let operations = self.work.operations.clone();
        let operations = operations.read(cx);
        let long: Vec<_> = operations
            .running
            .iter()
            .filter(|one| one.is_long)
            .collect();
        let outcomes = operations.outcomes.iter();
        let outcomes: Vec<_> = outcomes
            .filter(|one| belongs_here(one.window, here, cx))
            .collect();
        if long.is_empty() && outcomes.is_empty() {
            return None;
        }
        let more = long.len().saturating_sub(SHOWN);
        let mut rows: Vec<AnyElement> = Vec::new();
        for one in long.into_iter().take(SHOWN) {
            rows.push(self.running_row(one, theme, cx).into_any_element());
        }
        if more > 0 {
            let text = format!("{} running", format::count(more, "more is", "more are"));
            rows.push(small(text, theme).into_any_element());
        }
        // The newest is what the user just did.
        for one in outcomes.into_iter().rev().take(2) {
            rows.push(self.outcome_row(one, theme, cx).into_any_element());
        }
        Some(
            div()
                .debug_selector(|| "operations".into())
                .flex_none()
                .px(px(20.))
                .py(px(14.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .border_t_1()
                .border_color(theme.border)
                .children(rows),
        )
    }

    fn running_row(&self, one: &Running, theme: Theme, cx: &Context<Self>) -> Div {
        let id = one.id;
        let progress = &one.progress;
        let starts = progress.bytes == 0 && progress.items == 0;
        let mut facts = Vec::new();
        if one.is_stopping {
            facts.push("Stopping".to_string());
        } else if one.conflict.is_some() {
            facts.push("Waiting for your answer".into());
        } else if starts {
            facts.push(format!(
                "Preparing {}",
                format::count(progress.total_items, "item", "items")
            ));
        } else if progress.total_bytes > 0 {
            facts.push(format!(
                "{} of {}",
                format::size(progress.bytes),
                format::size(progress.total_bytes)
            ));
            if let Some(speed) = one.speed.per_second().filter(|speed| *speed >= 1.) {
                facts.push(format!("{}/s", format::size(speed as u64)));
                let left = progress.total_bytes.saturating_sub(progress.bytes);
                facts.extend(time_left(left, speed).map(|time| format!("{time} left")));
            }
        } else {
            facts.push(format!("{} of {}", progress.items, progress.total_items));
        }
        let percent = format!("{:.0}%", (progress.part() * 100.).floor());
        div()
            .debug_selector(|| format!("operation {id}"))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().truncate().child(one.title.clone()))
                    .child(
                        mono(percent)
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(theme.muted),
                    )
                    .child(
                        cross(format!("cancel {id}"), theme)
                            .tooltip(tip("Cancel"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.work
                                    .operations
                                    .update(cx, |all, cx| all.cancel(id, cx));
                            })),
                    ),
            )
            .child(bar(
                format!("operation bar {id}"),
                progress.part(),
                theme.accent,
                theme,
            ))
            .child(
                mono(facts.join("   "))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(theme.muted),
            )
    }

    fn outcome_row(&self, one: &Outcome, theme: Theme, cx: &Context<Self>) -> Div {
        let id = one.id;
        let (text, has_more) = match &one.problems[..] {
            [problem] => (sentence(problem), false),
            problems => (
                format!(
                    "{} had a problem",
                    format::count(problems.len(), "item", "items")
                ),
                true,
            ),
        };
        div()
            .debug_selector(|| format!("outcome {id}"))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(small(one.title.clone(), theme).truncate())
                    .child(div().text_color(theme.danger).child(text)),
            )
            .when(has_more, |row| {
                row.child(
                    action_button("Show", false, true, theme).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.work.problems_of = Some(id);
                            this.focus_dialog(window, cx);
                            cx.notify();
                        },
                    )),
                )
            })
            .child(cross(format!("dismiss {id}"), theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.work
                        .operations
                        .update(cx, |all, cx| all.dismiss(id, cx));
                },
            )))
    }

    // Dialogs

    pub(super) fn operations_dialog(
        &self,
        theme: Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.dialog(window.window_handle().window_id(), cx)?;
        let operations = self.work.operations.clone();
        let operations = operations.read(cx);
        let (title, body) = match dialog {
            Dialog::Closing => (
                "Files are still being worked on".into(),
                self.closing_view(theme, cx),
            ),
            Dialog::Conflict(id) => {
                let one = operations.running.iter().find(|one| one.id == id)?;
                let conflict = one.conflict.as_ref()?;
                let name = name_of(&conflict.new.path);
                let title = match conflict.kind {
                    ConflictKind::Files => format!("Replace “{name}”?"),
                    ConflictKind::Folders => format!("Merge the folders “{name}”?"),
                    ConflictKind::Mixed => format!("“{name}” exists already"),
                };
                (
                    title,
                    self.conflict_view(id, one.is_upload(), conflict, theme, cx),
                )
            }
            Dialog::Problems(id) => {
                let one = operations.outcomes.iter().find(|one| one.id == id)?;
                (one.title.to_string(), self.problems_view(one, theme, cx))
            }
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(heading(title).flex_1().min_w_0().truncate())
            .child(
                cross("dialog close", theme)
                    .mr(px(-6.))
                    .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
            );
        let panel = div()
            .debug_selector(|| "operations dialog".into())
            .w(px(500.))
            .max_w(window.viewport_size().width - px(48.))
            .max_h(window.viewport_size().height - px(48.))
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .rounded(px(12.))
            .bg(theme.raised)
            .shadow_lg()
            .child(header)
            .child(body);
        let shade = div()
            .absolute()
            .inset_0()
            // Nothing below reacts to the mouse.
            .occlude()
            .track_focus(&self.work.dialog)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_dialog(window, cx);
                    cx.stop_propagation();
                } else {
                    settings_page::move_focus(event, window, cx);
                }
            }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(rounding(window))
            .bg(black().opacity(0.55))
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(13.))
            .child(drop_in(panel, 10., "operations dialog in"));
        Some(shade.into_any_element())
    }

    fn closing_view(&self, theme: Theme, cx: &Context<Self>) -> Div {
        let text = "This is the last window. If you close it now, the work stops: finished files \
                    stay, the unfinished one is removed, and no original is lost.";
        column(20.).child(paragraph(text, theme)).child(
            buttons()
                .child(
                    action_button("Stop and close", false, true, theme)
                        .on_click(|_, window, _| window.remove_window()),
                )
                .child(
                    action_button("Keep open", true, true, theme)
                        .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                ),
        )
    }

    fn conflict_view(
        &self,
        id: usize,
        is_upload: bool,
        conflict: &Conflict,
        theme: Theme,
        cx: &Context<Self>,
    ) -> Div {
        let folder = conflict.existing.path.parent().map(name_of);
        let folder = folder.unwrap_or_default();
        let text = match (conflict.kind, conflict.new.is_dir) {
            (ConflictKind::Files, _) if is_upload => {
                "Someone changed this file on the server after you opened it. Keep both puts your \
                 file beside it with another name."
                    .into()
            }
            (ConflictKind::Files, _) => {
                format!("There is already a file with this name in {folder}.")
            }
            (ConflictKind::Folders, _) => format!(
                "There is already a folder with this name in {folder}. Nothing in it is replaced \
                 without asking you."
            ),
            (ConflictKind::Mixed, true) => format!(
                "There is a file with this name in {folder}. A folder cannot replace a file."
            ),
            (ConflictKind::Mixed, false) => format!(
                "There is a folder with this name in {folder}. A file cannot replace a folder."
            ),
        };
        let from = conflict.new.path.parent().map(name_of).unwrap_or_default();
        let (new, existing) = (&conflict.new, &conflict.existing);
        let sides = div()
            .flex()
            .gap(px(12.))
            .child(self.side_card(format!("In {folder}"), existing, new, theme))
            .child(self.side_card(
                if is_upload {
                    "Your version".into()
                } else {
                    format!("New, from {from}")
                },
                new,
                existing,
                theme,
            ));
        let answer = |name: &'static str, choice: Choice, primary: bool, cx: &Context<Self>| {
            action_button(name, primary, true, theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    let all = this.work.for_all;
                    this.work.operations.update(cx, |operations, cx| {
                        operations.answer(id, choice, all, cx);
                    });
                    this.focus_dialog(window, cx);
                },
            ))
        };
        let is_folder = conflict.kind == ConflictKind::Folders;
        // The main button never loses anything.
        let mut answers = buttons()
            .child(answer("Skip", Choice::Skip, false, cx))
            .when(conflict.kind == ConflictKind::Files, |buttons| {
                buttons.child(answer("Replace", Choice::Replace, false, cx))
            })
            .child(answer("Keep both", Choice::KeepBoth, !is_folder, cx));
        if is_folder {
            answers = answers.child(answer("Merge", Choice::Replace, true, cx));
        }
        let all = self.work.for_all;
        let for_all = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                crate::widgets::keyboard(switch("for all", all, theme), theme).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.work.for_all = !all;
                        cx.notify();
                    }),
                ),
            )
            .child(div().text_size(px(12.)).child("Same for all"));
        column(18.)
            .child(paragraph(text, theme))
            .child(sides)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(for_all)
                    .child(answers),
            )
    }

    /// One of the two files, and in what it beats the other.
    fn side_card(&self, title: String, side: &Side, other: &Side, theme: Theme) -> Div {
        let entry = self.icons.for_entry(&side.path, side.is_dir);
        let is_newer = side.modified > other.modified && other.modified.is_some();
        let is_larger = side.size > other.size && !side.is_dir && !other.is_dir;
        let fact = |text: String, best: bool, word: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .child(mono(text).text_color(if best { theme.text } else { theme.muted }))
                .when(best, |fact| {
                    fact.child(div().text_color(theme.accent).child(word))
                })
        };
        let size = if side.is_dir {
            "Folder".into()
        } else {
            format::size(side.size)
        };
        let date = side.modified.map(format::date).unwrap_or_default();
        div()
            .flex_1()
            .flex_basis(px(0.))
            .min_w_0()
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(8.))
            .bg(theme.panel)
            .child(small(title, theme).truncate())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        self.icons
                            .draw_entry(&entry, 24., theme.of_icon(entry.icon)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(name_of(&side.path)),
                    ),
            )
            .child(
                column(4.)
                    .child(fact(size, is_larger, "larger"))
                    .child(fact(date, is_newer, "newer")),
            )
    }

    fn problems_view(&self, one: &Outcome, theme: Theme, cx: &Context<Self>) -> Div {
        let list = div()
            .id("problems")
            .debug_selector(|| "problems".into())
            .max_h(px(320.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(theme.panel)
            .children(one.problems.iter().enumerate().map(|(ix, problem)| {
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(3.))
                    .px(px(14.))
                    .py(px(10.))
                    .when(ix > 0, |row| row.border_t_1().border_color(theme.border))
                    .child(div().truncate().child(name_of(&problem.path)))
                    .child(small(problem.text.clone(), theme))
            }));
        column(18.)
            .min_h_0()
            .child(paragraph("These items could not be finished:", theme))
            .child(list)
            .child(
                buttons()
                    .child(action_button("Close", true, true, theme).on_click(
                        cx.listener(|this, _, window, cx| this.close_dialog(window, cx)),
                    )),
            )
    }

    /// Everything that lies above the page.
    pub(super) fn above_the_files(
        &self,
        theme: Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let dialog = self.operations_dialog(theme, window, cx);
        let dialog = dialog.map(|dialog| deferred(dialog).with_priority(1).into_any_element());
        self.drag_label(theme, cx)
            .into_iter()
            .chain(dialog)
            .collect()
    }
}

fn sentence(problem: &Problem) -> String {
    if problem.path.as_os_str().is_empty() {
        problem.text.clone()
    } else {
        format!("{}: {}", name_of(&problem.path), problem.text)
    }
}

fn cross(id: impl Into<SharedString>, theme: Theme) -> Stateful<Div> {
    let id = id.into();
    div()
        .debug_selector(|| id.to_string())
        .id(id)
        .size(px(28.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|button| button.bg(theme.hover))
        .child(window_glyph(CLOSE, theme.muted).size(px(10.)))
}

fn column(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

fn buttons() -> Div {
    div().flex().justify_end().gap(px(8.))
}

fn small(text: impl Into<SharedString>, theme: Theme) -> Div {
    let text = text.into();
    div().text_size(px(12.)).text_color(theme.muted).child(text)
}

fn paragraph(text: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .text_color(theme.muted)
        .line_height(px(20.))
        .child(text.into())
}

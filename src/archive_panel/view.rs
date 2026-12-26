// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How the archive dialogs look.

use gpui::{
    Context, Div, FontWeight, KeyDownEvent, SharedString, Stateful, Window, black, div, prelude::*,
    px,
};

use super::{ArchivePanel, CompressForm, ExtractForm, Field, Stage, Work};
use crate::archive::{
    self, Answer, Choice, Dictionary, Facts, Level, NewFormat, Progress, Question, Report, Solid,
    Summary,
};
use crate::format;
use crate::frame::rounding;
use crate::icon::Icon;
use crate::motion::drop_in;
use crate::settings_page::move_focus;
use crate::theme::{MONO, SANS, Theme};
use crate::widgets::{
    action_button, bar, chevron, heading, keyboard, mono, problem, segment, segments, switch, tip,
    window_glyph,
};

const WIDTH: f32 = 480.;
const PADDING: f32 = 24.;
/// Where the advanced section is in the scrolling part, after the files and the form.
const ADVANCED: usize = 2;

/// What a format is good for.
fn hint(format: NewFormat) -> &'static str {
    match format {
        NewFormat::Zip => "Opens on every computer and phone. The best choice for sharing.",
        NewFormat::SevenZip => {
            "Smaller than zip, but slower. Many computers need an extra program for it."
        }
        NewFormat::TarGz => "The classic of Linux and macOS. Keeps permissions and links.",
        NewFormat::TarXz => "Very small, but slow to make. For Linux and macOS.",
        NewFormat::TarZst => "Very fast and still small. For newer Linux systems and backups.",
    }
}

impl ArchivePanel {
    pub(super) fn title(&self) -> &'static str {
        let is_extract = matches!(self.work, Work::Extract(_));
        match (&self.stage, is_extract) {
            (Stage::Form, true) => "Extract",
            (Stage::Form, false) => "Compress",
            (Stage::Working(_), true) => "Extracting",
            (Stage::Working(_), false) => "Compressing",
            (Stage::Asking(Question::Password { .. }), _) => "Password needed",
            (Stage::Asking(Question::Conflict { .. }), _) => "This name is taken",
            (Stage::Asking(Question::Huge { .. }), _) => "Unusually large content",
            (Stage::Done(_), true) => "Extracted",
            (Stage::Done(_), false) => "Compressed",
            (Stage::Failed(_), true) => "Cannot extract",
            (Stage::Failed(_), false) => "Cannot compress",
        }
    }

    fn header(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let close = div()
            .id("archive close")
            .debug_selector(|| "archive close".into())
            .size(px(32.))
            .mr(px(-8.))
            .my(px(-8.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|button| button.bg(theme.hover))
            .child(window_glyph(
                "M1.5 1.5L10.5 10.5M10.5 1.5L1.5 10.5",
                theme.muted,
            ))
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(heading(self.title()))
            .child(close)
    }

    /// The archive or the files that this is about.
    fn subject(&self, theme: Theme) -> Div {
        let (paths, note) = match &self.work {
            Work::Extract(form) => (&form.archives, self.content(form, theme)),
            Work::Compress(form) => (&form.paths, None),
        };
        let (name, icon) = match paths.as_slice() {
            [path] => {
                let icon = match &self.work {
                    Work::Extract(_) => Icon::Archive,
                    Work::Compress(form) if form.is_folder => Icon::Folder,
                    Work::Compress(_) => Icon::for_file(path),
                };
                (archive::shown(&archive::file_name(path)), icon)
            }
            _ if matches!(self.work, Work::Extract(_)) => (
                format::count(paths.len(), "archive", "archives"),
                Icon::Archive,
            ),
            _ => (format::count(paths.len(), "item", "items"), Icon::Documents),
        };
        div()
            .p(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .rounded(px(8.))
            .bg(theme.panel)
            .child(self.icons.draw(icon, 28., theme.of_icon(icon)))
            .child(
                column(2.)
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name))
                    .children(note),
            )
    }

    /// How much is in the archives. Only the form asks for it.
    fn content(&self, form: &ExtractForm, theme: Theme) -> Option<Div> {
        if !form.has_form || !matches!(self.stage, Stage::Form) {
            return None;
        }
        Some(match &form.summary {
            None => small("Reading the content", theme),
            Some(Ok(summary)) => small(content_text(summary), theme),
            Some(Err(error)) => small(error.clone(), theme).text_color(theme.danger),
        })
    }

    fn folder_row(&self, label: &'static str, theme: Theme, cx: &mut Context<Self>) -> Div {
        let choose = action_button("Choose…", false, true, theme)
            .h(px(36.))
            .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx)));
        labelled(
            label,
            div()
                .flex()
                .gap(px(8.))
                .child(self.folder.draw("folder", theme, cx).flex_1().min_w_0())
                .child(choose),
        )
    }

    /// The eye at the end of the first password field shows both.
    fn password_field(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let (icon, text) = if self.show_password {
            (Icon::Hidden, "Hide the password")
        } else {
            (Icon::Visible, "Show the password")
        };
        let eye = div()
            .id("show password")
            .debug_selector(|| "show password".into())
            .size(px(28.))
            .mr(px(-8.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(theme.panel)
            .cursor_pointer()
            .hover(|eye| eye.bg(theme.hover))
            .tooltip(tip(text))
            .child(self.icons.draw(icon, 16., theme.muted))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_password(cx)));
        self.password
            .draw("password", theme, cx)
            .child(keyboard(eye, theme))
    }

    fn extract_view(&self, form: &ExtractForm, theme: Theme, cx: &mut Context<Self>) -> Div {
        let encrypted = matches!(&form.summary, Some(Ok(summary)) if summary.encrypted);
        let own = match form.archives.as_slice() {
            [path] => {
                let name = archive::shown(&archive::file_name(path));
                format!("Everything goes into {}/", archive::stem(&name))
            }
            _ => "Every archive gets a folder with its name.".into(),
        };
        let own_switch =
            switch("own folder", form.own_folder, theme).on_click(cx.listener(|this, _, _, cx| {
                if let Work::Extract(form) = &mut this.work {
                    form.own_folder = !form.own_folder;
                    cx.notify();
                }
            }));
        let open_switch =
            switch("open after", form.open_after, theme).on_click(cx.listener(|this, _, _, cx| {
                if let Work::Extract(form) = &mut this.work {
                    form.open_after = !form.open_after;
                    cx.notify();
                }
            }));
        column(18.)
            .child(self.folder_row("Extract to", theme, cx))
            .children(encrypted.then(|| labelled("Password", self.password_field(theme, cx))))
            .child(choice_row("Into a new folder", own, own_switch, theme))
            .child(choice_row(
                "Open the folder afterwards",
                "",
                open_switch,
                theme,
            ))
    }

    fn compress_view(&self, form: &CompressForm, theme: Theme, cx: &mut Context<Self>) -> Div {
        let ending = mono(form.format.ending())
            .flex_none()
            .text_size(px(12.))
            .text_color(theme.muted);
        let formats = NewFormat::ALL.map(|format| {
            segment(format.name(), format == form.format, theme).on_click(
                cx.listener(move |this, _, window, cx| this.choose_format(format, window, cx)),
            )
        });
        column(18.)
            .child(labelled(
                "Name",
                form.name.draw("name", theme, cx).child(ending),
            ))
            .child(self.folder_row("Save in", theme, cx))
            .child(
                labelled("Format", chooser("format", formats, theme))
                    .child(small(hint(form.format), theme)),
            )
    }

    /// The rare choices, closed at first.
    fn advanced_section(&self, form: &CompressForm, theme: Theme, cx: &mut Context<Self>) -> Div {
        column(18.)
            .flex_none()
            .child(self.advanced_header(form, theme, cx))
            .children(form.advanced.then(|| self.advanced_view(form, theme, cx)))
    }

    fn advanced_header(
        &self,
        form: &CompressForm,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let has_password = !self.password.raw(cx).is_empty();
        let row = div()
            .id("advanced")
            .debug_selector(|| "advanced".into())
            .h(px(32.))
            .mx(px(-8.))
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(theme.raised)
            .cursor_pointer()
            .hover(|row| row.bg(theme.hover))
            .child(chevron("advanced arrow", form.advanced, 12., theme.muted))
            .child("Advanced")
            .child(div().flex_1())
            // A closed section must not hide that there is one.
            .children((has_password && !form.advanced).then(|| small("With a password", theme)))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Work::Compress(form) = &mut this.work {
                    form.advanced = !form.advanced;
                    if form.advanced {
                        this.scroll.scroll_to_top_of_item(ADVANCED);
                    }
                    cx.notify();
                }
            }));
        keyboard(row, theme)
    }

    fn advanced_view(&self, form: &CompressForm, theme: Theme, cx: &mut Context<Self>) -> Div {
        let levels = Level::ALL.map(|level| {
            segment(level.name(), level == form.level, theme)
                .on_click(change(cx, move |form| form.level = level))
        });
        let view = column(18.).child(
            labelled("Level", chooser("level", levels, theme))
                .child(small("Smaller archives take longer to make.", theme)),
        );
        let view = if form.format.can_encrypt() {
            view.child(self.password_view(form, theme, cx))
        } else {
            view.child(labelled("Password", div()).gap(px(2.)).child(small(
                "This format has no encryption. Choose zip or 7z to set a password.",
                theme,
            )))
        };
        let dictionary = form.format.has_dictionary().then(|| {
            let sizes = Dictionary::ALL.map(|size| {
                segment(size.name(), size == form.dictionary, theme)
                    .on_click(change(cx, move |form| form.dictionary = size))
            });
            labelled("Dictionary", chooser("dictionary", sizes, theme)).child(small(
                "How far back it looks for repeated data. More helps with large files, but \
                 needs more memory, also to open the archive.",
                theme,
            ))
        });
        let solid = (form.format == NewFormat::SevenZip).then(|| {
            let sizes = Solid::ALL.map(|size| {
                segment(size.name(), size == form.solid, theme)
                    .on_click(change(cx, move |form| form.solid = size))
            });
            labelled("Solid blocks", chooser("solid", sizes, theme)).child(small(
                "Packs files together up to this size. Larger blocks save space, but taking \
                 out a single file takes longer.",
                theme,
            ))
        });
        view.children(dictionary).children(solid)
    }

    fn password_view(&self, form: &CompressForm, theme: Theme, cx: &mut Context<Self>) -> Div {
        let is_7z = form.format == NewFormat::SevenZip;
        let has_password = !self.password.raw(cx).is_empty();
        let note = if is_7z {
            "Encrypts with AES-256. Without the password nobody can open it, not even you."
        } else {
            "Encrypts with AES-256, but file names stay visible. Windows needs an extra program \
             to open it."
        };
        let view = labelled("Password", self.password_field(theme, cx))
            .children(has_password.then(|| form.repeat.draw("repeat", theme, cx)))
            .child(small(note, theme));
        let hide = (is_7z && has_password).then(|| {
            let switch = switch("hide names", form.hide_names, theme)
                .on_click(change(cx, |form| form.hide_names = !form.hide_names));
            choice_row(
                "Hide file names",
                "The list of files needs the password too.",
                switch,
                theme,
            )
            .pt(px(8.))
        });
        view.children(hide)
    }

    fn working_view(&self, progress: &Progress, theme: Theme) -> Div {
        let text = if self.stopping {
            "Stopping".into()
        } else if progress.name.is_empty() {
            "Starting".into()
        } else {
            progress.name.clone()
        };
        let percent = format!("{:.0}%", (progress.part * 100.).floor());
        column(10.)
            .child(bar("archive bar", progress.part, theme.accent, theme))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .child(mono(format::size(progress.bytes)).flex_none())
                    .child(mono(percent).flex_none().text_color(theme.text)),
            )
    }

    fn question_view(&self, question: &Question, theme: Theme, cx: &mut Context<Self>) -> Div {
        match question {
            Question::Password { archive, wrong } => column(14.)
                .child(paragraph(format!("{archive} is encrypted.")))
                .child(self.password_field(theme, cx))
                .children(
                    (*wrong && self.problem.is_none())
                        .then(|| problem("This password is wrong.".into(), theme)),
                ),
            Question::Conflict {
                name,
                folder,
                old,
                new,
                ..
            } => {
                let all = switch("for all", self.for_all, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.for_all = !this.for_all;
                        cx.notify();
                    },
                ));
                column(14.)
                    .child(paragraph(format!("“{name}” is already in “{folder}”.")))
                    .child(
                        column(8.)
                            .p(px(12.))
                            .rounded(px(8.))
                            .bg(theme.panel)
                            .child(facts_row("There now", old, theme))
                            .child(facts_row("From the archive", new, theme)),
                    )
                    .child(choice_row("Do this for all conflicts", "", all, theme))
            }
            Question::Huge {
                archive,
                packed,
                size,
                is_total,
            } => {
                let (packed, size) = (format::size(*packed), format::size(*size));
                let size = if *is_total {
                    format!("has {size} of content")
                } else {
                    format!("already gave {size} and is not at its end")
                };
                column(10.)
                    .child(paragraph(format!(
                        "{archive} is only {packed} large, but {size}."
                    )))
                    .child(
                        paragraph(
                            "Such archives are sometimes made to fill up a disk. Only go on if \
                             you know where it is from.",
                        )
                        .text_color(theme.muted),
                    )
            }
        }
    }

    fn done_view(&self, report: &Report, theme: Theme) -> Div {
        let text = match (&self.work, report.made.as_slice()) {
            (Work::Compress(_), [path]) => format!(
                "{} is {} large.",
                archive::shown(&archive::file_name(path)),
                format::size(report.bytes)
            ),
            (_, []) => "Nothing new was saved.".into(),
            (_, _) => format!(
                "{}, {}.",
                format::count(report.files, "item", "items"),
                format::size(report.bytes)
            ),
        };
        let notes = report
            .notes
            .iter()
            .map(|note| paragraph(note.clone()).text_color(theme.muted));
        column(12.)
            .child(paragraph(text))
            .children((!report.notes.is_empty()).then(|| {
                column(8.)
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(theme.panel)
                    .text_size(px(12.))
                    .children(notes)
            }))
    }

    fn footer(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let row = div().flex().flex_none().justify_end().gap(px(8.));
        let cancel = |cx: &mut Context<Self>| {
            action_button("Cancel", false, !self.stopping, theme)
                .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
        };
        let main = |name, cx: &mut Context<Self>| {
            action_button(name, true, true, theme)
                .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
        };
        let pick = |name, choice, cx: &mut Context<Self>| {
            action_button(name, false, true, theme)
                .on_click(cx.listener(move |this, _, window, cx| this.choose(choice, window, cx)))
        };
        match &self.stage {
            Stage::Form => row.child(cancel(cx)).child(main(self.title(), cx)),
            Stage::Working(_) => row.child(cancel(cx)),
            Stage::Asking(Question::Password { .. }) => {
                row.child(cancel(cx)).child(main("Continue", cx))
            }
            Stage::Asking(Question::Conflict { can_replace, .. }) => row
                .child(pick("Skip", Choice::Skip, cx))
                .children(can_replace.then(|| pick("Replace", Choice::Replace, cx)))
                .child(main("Keep both", cx)),
            Stage::Asking(Question::Huge { .. }) => row
                .child(
                    action_button("Extract anyway", false, true, theme).on_click(
                        cx.listener(|this, _, window, cx| this.answer(Answer::GoOn, window, cx)),
                    ),
                )
                .child(main("Cancel", cx)),
            Stage::Done(_) => row.child(main("Done", cx)),
            Stage::Failed(_) => row.child(main("Close", cx)),
        }
    }

    /// Tab stays in the dialog.
    fn tab(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "tab" {
            return;
        }
        for _ in 0..500 {
            move_focus(event, window, cx);
            if self.focus.contains_focused(window, cx) && !self.focus.is_focused(window) {
                break;
            }
        }
    }
}

impl Render for ArchivePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div();
        }
        let theme = Theme::of(window);
        let body = match (&self.stage, &self.work) {
            (Stage::Form, Work::Extract(form)) => self.extract_view(form, theme, cx),
            (Stage::Form, Work::Compress(form)) => self.compress_view(form, theme, cx),
            (Stage::Working(progress), _) => self.working_view(progress, theme),
            (Stage::Asking(question), _) => self.question_view(question, theme, cx),
            (Stage::Done(report), _) => self.done_view(report, theme),
            (Stage::Failed(text), _) => paragraph(text.clone()).text_color(theme.danger),
        };
        let advanced = match (&self.stage, &self.work) {
            (Stage::Form, Work::Compress(form)) => Some(self.advanced_section(form, theme, cx)),
            _ => None,
        };
        let has_subject = matches!(self.stage, Stage::Form | Stage::Working(_));
        let error = self.problem.clone().map(|text| problem(text, theme));
        div()
            .absolute()
            .inset_0()
            // Nothing below reacts to the mouse.
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => this.close(cx),
                    // A focused button takes Enter itself.
                    "enter" if this.focus.is_focused(window) => this.submit(window, cx),
                    "tab" => this.tab(event, window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(rounding(window))
            .bg(black().opacity(0.55))
            .text_color(theme.text)
            .font_family(SANS)
            .text_size(px(13.))
            .child(drop_in(
                column(0.)
                    .id("archive panel")
                    .debug_selector(|| "archive panel".into())
                    .w(px(WIDTH))
                    .max_h(window.viewport_size().height - px(48.))
                    .rounded(px(12.))
                    .bg(theme.raised)
                    .shadow_lg()
                    .child(
                        self.header(theme, cx)
                            .px(px(PADDING))
                            .pt(px(PADDING))
                            .pb(px(16.)),
                    )
                    // Only the middle scrolls, so the buttons are always there.
                    .child(
                        column(18.)
                            .id("archive body")
                            .flex_shrink(1.)
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .px(px(PADDING))
                            .pb(px(4.))
                            .children(has_subject.then(|| self.subject(theme)))
                            .child(body.flex_none())
                            .children(advanced),
                    )
                    .child(
                        column(14.)
                            .flex_none()
                            .px(px(PADDING))
                            .pt(px(16.))
                            .pb(px(PADDING))
                            .children(error)
                            .child(self.footer(theme, cx)),
                    ),
                10.,
                "archive in",
            ))
    }
}

impl Field {
    fn draw(&self, id: &'static str, theme: Theme, cx: &gpui::App) -> Stateful<Div> {
        let focus = gpui::Focusable::focus_handle(self.input.read(cx), cx);
        div()
            .id(id)
            .debug_selector(|| format!("field {id}"))
            .track_focus(&focus.tab_index(0).tab_stop(true))
            .focus(|field| field.border_color(theme.accent))
            .h(px(36.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .font_family(MONO)
            .text_size(px(12.))
            .cursor_text()
            .child(div().flex_1().min_w_0().child(self.input.clone()))
    }
}

/// Changes something in the form for compressing.
fn change(
    cx: &mut Context<ArchivePanel>,
    change: impl Fn(&mut CompressForm) + 'static,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |this, _, _, cx| {
        if let Work::Compress(form) = &mut this.work {
            change(form);
            cx.notify();
        }
    })
}

fn content_text(summary: &Summary) -> String {
    if summary.hidden {
        return "The file names are encrypted".into();
    }
    let mut text = format::count(summary.files, "file", "files");
    if summary.folders > 0 {
        text += &format!(", {}", format::count(summary.folders, "folder", "folders"));
    }
    text += &format!(", {}", format::size(summary.size));
    if summary.encrypted {
        text += ", encrypted";
    }
    text
}

fn column(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

fn small(text: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(theme.muted)
        .child(text.into())
}

fn paragraph(text: impl Into<SharedString>) -> Div {
    div().line_height(px(19.)).child(text.into())
}

fn labelled(name: &'static str, control: impl IntoElement) -> Div {
    column(8.)
        .child(div().font_weight(FontWeight::BOLD).child(name))
        .child(control)
}

/// Two choices can have the same names in it, so it has its own id.
fn chooser<const N: usize>(
    id: &'static str,
    choices: [Stateful<Div>; N],
    theme: Theme,
) -> Stateful<Div> {
    div().id(id).flex().child(segments(theme).children(choices))
}

fn choice_row(
    name: &'static str,
    note: impl Into<SharedString>,
    switch: Stateful<Div>,
    theme: Theme,
) -> Div {
    let note = note.into();
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(
            column(2.)
                .flex_1()
                .min_w_0()
                .child(name)
                .children((!note.is_empty()).then(|| small(note, theme).truncate())),
        )
        .child(keyboard(switch, theme))
}

fn facts_row(name: &'static str, facts: &Facts, theme: Theme) -> Div {
    let date = facts.modified.map(format::date).unwrap_or_default();
    div()
        .flex()
        .gap(px(16.))
        .child(div().flex_1().child(name))
        .child(mono(date).text_size(px(12.)).text_color(theme.muted))
        .child(
            mono(format::size(facts.size))
                .text_size(px(12.))
                .min_w(px(72.))
                .text_right(),
        )
}

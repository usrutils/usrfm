// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Text fields of the settings page. Their text changes the settings while typing.

use gpui::{Context, Entity, Focusable, Stateful, div, prelude::*, px};

use crate::explorer::Explorer;
use crate::input::{Input, InputEvent};
use crate::settings::Settings;
use crate::theme::{MONO, Theme, color};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Accent,
    Terminal,
    /// File types and command of a program that is not in the list yet.
    Extensions,
    Program,
    /// Extensions and name of an own file type.
    TypeExtensions,
    TypeName,
}

impl Field {
    pub const ALL: [Self; 6] = [
        Self::Accent,
        Self::Terminal,
        Self::Extensions,
        Self::Program,
        Self::TypeExtensions,
        Self::TypeName,
    ];

    fn placeholder(self) -> &'static str {
        match self {
            Self::Accent => "#rrggbb",
            Self::Terminal => "Automatic",
            Self::Extensions => "png, jpg",
            Self::Program => "gimp --new-instance",
            Self::TypeExtensions => "xyz",
            Self::TypeName => "My file type",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Accent => "field accent",
            Self::Terminal => "field terminal",
            Self::Extensions => "field extensions",
            Self::Program => "field program",
            Self::TypeExtensions => "field type extensions",
            Self::TypeName => "field type name",
        }
    }

    fn text(self, settings: &Settings) -> String {
        match self {
            Self::Accent => settings.appearance.accent.clone().unwrap_or_default(),
            Self::Terminal => join_command(&settings.open.terminal),
            _ => String::new(),
        }
    }

    /// Whether the field already says what the settings hold.
    fn fits(self, text: &str, settings: &Settings) -> bool {
        match self {
            Self::Accent => read_accent(text).as_ref() == Some(&settings.appearance.accent),
            Self::Terminal => split_command(text) == settings.open.terminal,
            _ => true,
        }
    }
}

pub struct TextField {
    input: Entity<Input>,
    /// The text at the last look. The field also reports cursor movements.
    seen: String,
}

impl TextField {
    pub fn new(field: Field, settings: &Settings, cx: &mut Context<Explorer>) -> Self {
        Self::with_text(field, field.text(settings), cx)
    }

    fn with_text(field: Field, seen: String, cx: &mut Context<Explorer>) -> Self {
        let input = cx.new(|cx| Input::new(seen.clone(), field.placeholder(), cx));
        cx.observe(&input, move |this, _, cx| this.typed(field, cx))
            .detach();
        if matches!(field, Field::Extensions | Field::Program) {
            cx.subscribe(&input, |this, _, event, cx| {
                if *event == InputEvent::Submit {
                    this.add_program(cx);
                }
            })
            .detach();
        }
        if matches!(field, Field::TypeExtensions | Field::TypeName) {
            cx.subscribe(&input, |this, _, event, cx| {
                if *event == InputEvent::Submit {
                    this.add_type(cx);
                }
            })
            .detach();
        }
        Self { input, seen }
    }
}

impl Explorer {
    pub(super) fn field_text(&self, field: Field) -> &str {
        &self.settings_view.fields[field as usize].seen
    }

    pub(super) fn clear_field(&mut self, field: Field, cx: &mut Context<Self>) {
        self.settings_view.fields[field as usize] = TextField::new(field, &self.settings, cx);
        cx.notify();
    }

    pub(super) fn set_field(&mut self, field: Field, text: String, cx: &mut Context<Self>) {
        self.settings_view.fields[field as usize] = TextField::with_text(field, text, cx);
        cx.notify();
    }

    /// Shows settings that were changed elsewhere, for example with Discard.
    pub fn sync_fields(&mut self, cx: &mut Context<Self>) {
        for field in Field::ALL {
            if !field.fits(self.field_text(field), &self.settings) {
                self.clear_field(field, cx);
            }
        }
    }

    fn typed(&mut self, field: Field, cx: &mut Context<Self>) {
        let shown = &mut self.settings_view.fields[field as usize];
        let text = shown.input.read(cx).text().to_string();
        if text == shown.seen {
            return;
        }
        shown.seen.clone_from(&text);
        match field {
            Field::Accent => match read_accent(&text) {
                Some(accent) => self.change(|settings| settings.appearance.accent = accent, cx),
                None => {
                    let input = shown.input.clone();
                    input.update(cx, |input, cx| input.set_error(true, cx));
                }
            },
            Field::Terminal => {
                self.change(|settings| settings.open.terminal = split_command(&text), cx);
            }
            _ => cx.notify(),
        }
    }

    pub(super) fn field(
        &self,
        field: Field,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let input = self.settings_view.fields[field as usize].input.clone();
        let focus = input.focus_handle(cx).tab_index(0).tab_stop(true);
        div()
            .id(field.name())
            .debug_selector(|| field.name().into())
            .track_focus(&focus)
            .focus(|field| field.border_color(theme.accent))
            .h(px(34.))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(8.))
            .bg(theme.panel)
            .border_1()
            .border_color(theme.track)
            .font_family(MONO)
            .text_size(px(12.))
            .cursor_text()
            .child(input)
    }
}

/// None: not a color. An empty field means the green of usrfm.
fn read_accent(text: &str) -> Option<Option<String>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    let text = format!("#{}", text.trim_start_matches('#').to_lowercase());
    color(&text).map(|_| Some(text))
}

/// Splits at spaces, except between quotes. Backslashes stay, since Windows paths have them.
pub(super) fn split_command(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut part: Option<String> = None;
    let mut quote = None;
    for char in text.chars() {
        match quote {
            Some(open) if char == open => quote = None,
            Some(_) => part.get_or_insert_default().push(char),
            None if char == '"' || char == '\'' => {
                quote = Some(char);
                part.get_or_insert_default();
            }
            None if char.is_whitespace() => parts.extend(part.take()),
            None => part.get_or_insert_default().push(char),
        }
    }
    parts.extend(part);
    parts
}

pub(super) fn join_command(parts: &[String]) -> String {
    let quoted = |part: &String| {
        let plain = |char: char| !char.is_whitespace() && char != '"' && char != '\'';
        if !part.is_empty() && part.chars().all(plain) {
            return part.clone();
        }
        // Text in double quotes can hold single quotes, and the other way round.
        let pieces = part.split_inclusive('"').map(|piece| {
            let text = piece.strip_suffix('"');
            let end = if text.is_some() { "'\"'" } else { "" };
            match text.unwrap_or(piece) {
                "" => end.to_string(),
                text => format!("\"{text}\"{end}"),
            }
        });
        let text: String = pieces.collect();
        if text.is_empty() { "\"\"".into() } else { text }
    };
    parts.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

/// Reads `png, .JPG` as `png` and `jpg`.
pub(super) fn split_extensions(text: &str) -> Vec<String> {
    text.split(|char: char| char == ',' || char.is_whitespace())
        .map(|part| part.trim_start_matches(['*', '.']).to_lowercase())
        .filter(|part| !part.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_keep_their_arguments() {
        let parts = |text| split_command(text);
        assert_eq!(parts(" foot  -e "), ["foot", "-e"]);
        assert_eq!(
            parts(r#""C:\Program Files\wt.exe" -d"#),
            [r"C:\Program Files\wt.exe", "-d"]
        );
        assert!(parts("  ").is_empty());
        for command in [
            vec!["a b", "", "c"],
            vec!["it's", "say \"hi\" you", "\"'"],
            vec![r"C:\x y\z"],
        ] {
            let command: Vec<String> = command.into_iter().map(String::from).collect();
            assert_eq!(split_command(&join_command(&command)), command);
        }
    }

    #[test]
    fn reads_extensions_and_colors() {
        assert_eq!(
            split_extensions("png, .JPG *.tar.gz"),
            ["png", "jpg", "tar.gz"]
        );
        assert_eq!(read_accent(" "), Some(None));
        assert_eq!(read_accent("0D7dd4"), Some(Some("#0d7dd4".into())));
        assert_eq!(read_accent("#0d7d"), None);
        assert_eq!(read_accent("#+d7dd4"), None);
    }
}

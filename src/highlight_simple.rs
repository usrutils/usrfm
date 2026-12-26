// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Colors for languages that syntect does not know or knows only an old version of. This only
//! looks at words, strings and comments.

use std::path::Path;

use super::{Spans, Token, add};

const SCRIPT: &str = "abstract as async await break case catch class const continue declare default \
    delete do else enum export extends finally for from function get if implements import in \
    instanceof interface keyof let namespace new of private protected public readonly return \
    satisfies set static super switch this throw try type typeof var void while yield";
const KOTLIN: &str = "as break by class companion constructor continue data do else enum final for \
    fun if import in init interface internal is lateinit object open override package private \
    protected public return sealed super suspend this throw try typealias val var when while";
const SWIFT: &str = "actor as async await break case catch class continue default defer deinit do \
    else enum extension fileprivate final for func guard if import in init inout internal is let \
    mutating override private protocol public repeat return self static struct super switch throw \
    throws try typealias var weak where while";
const DART: &str = "abstract as async await break case catch class const continue default do else \
    enum export extends extension factory final finally for if implements import in is late \
    library mixin new on part required return static super switch this throw try typedef var void \
    while with yield";
const VALUES: &str = "true false null undefined nil NaN Infinity";

pub struct Language {
    keywords: &'static str,
    /// `key = value` lines, with sections in brackets.
    is_config: bool,
    /// The mark that ends a comment or string over several lines.
    open: Option<(&'static str, Token)>,
}

/// None when syntect does better.
pub fn language(path: &Path, first_line: &str) -> Option<Language> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    let (keywords, is_config) = match extension.as_str() {
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "mts" | "cts" => (SCRIPT, false),
        "kt" | "kts" => (KOTLIN, false),
        "swift" => (SWIFT, false),
        "dart" => (DART, false),
        "lock" if first_line.starts_with(['#', '[']) => ("", true),
        "toml" | "ini" | "cfg" | "conf" | "desktop" | "service" => ("", true),
        _ => return None,
    };
    Some(Language {
        keywords,
        is_config,
        open: None,
    })
}

impl Language {
    /// The spans of the next line.
    pub fn line(&mut self, line: &str) -> Spans {
        let mut spans = Spans::new();
        let mut at = 0;
        if self.is_config {
            let start = line.trim_start();
            if start.starts_with(['#', ';']) {
                return vec![(0..line.len(), Token::Comment)];
            }
            if start.starts_with('[') && line.trim_end().ends_with(']') && !line.contains('"') {
                return vec![(0..line.len(), Token::Type)];
            }
            let key = line.split_once('=').map(|(key, _)| key.trim_end().len());
            if let Some(end) = key.filter(|_| !start.starts_with(['"', '{'])) {
                add(&mut spans, 0..end, Some(Token::Name));
                at = end;
            }
        }
        while at < line.len() {
            let rest = &line[at..];
            let (length, token) = self.next(rest);
            add(&mut spans, at..at + length, token);
            at += length;
        }
        spans
    }

    /// Length and token of what `rest` starts with. The length is never 0.
    fn next(&mut self, rest: &str) -> (usize, Option<Token>) {
        if let Some((mark, token)) = self.open {
            let end = rest.find(mark).map(|end| end + mark.len());
            if end.is_some() {
                self.open = None;
            }
            return (end.unwrap_or(rest.len()), Some(token));
        }
        let first = rest.chars().next().unwrap_or(' ');
        let comment = if self.is_config { "#" } else { "//" };
        if rest.starts_with(comment) {
            return (rest.len(), Some(Token::Comment));
        }
        if !self.is_config && rest.starts_with("/*") {
            self.open = Some(("*/", Token::Comment));
            return (2, Some(Token::Comment));
        }
        if first == '`' && !self.is_config {
            self.open = Some(("`", Token::Text));
            return (1, Some(Token::Text));
        }
        if first == '"' || first == '\'' {
            // Without an end in the same line it is only a sign, like in `don't`.
            let end = string_end(rest, first);
            return (end.unwrap_or(1), end.map(|_| Token::Text));
        }
        if first.is_alphanumeric() || first == '_' {
            let is_part = |c: char| c.is_alphanumeric() || c == '_';
            let end = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
            return (end, self.word(&rest[..end], &rest[end..]));
        }
        (first.len_utf8(), None)
    }

    fn word(&self, word: &str, after: &str) -> Option<Token> {
        let is_in = |list: &str| list.split(' ').any(|known| known == word);
        if word.starts_with(|c: char| c.is_ascii_digit()) || is_in(VALUES) {
            Some(Token::Number)
        } else if self.is_config {
            None
        } else if is_in(self.keywords) {
            Some(Token::Keyword)
        } else if after.starts_with('(') {
            Some(Token::Name)
        } else {
            word.starts_with(char::is_uppercase).then_some(Token::Type)
        }
    }
}

fn string_end(text: &str, mark: char) -> Option<usize> {
    let mut escaped = false;
    for (at, letter) in text.char_indices().skip(1) {
        match letter {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            _ if letter == mark => return Some(at + mark.len_utf8()),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(name: &str, text: &str) -> Vec<(String, Token)> {
        let mut language = language(Path::new(name), text).unwrap();
        let mut found = Vec::new();
        for line in text.lines() {
            let spans = language.line(line).into_iter();
            found.extend(spans.map(|(range, token)| (line[range].to_string(), token)));
        }
        found
    }

    #[test]
    fn colors_scripts() {
        use Token::*;
        let text = "export const é = \"a\\\"b\"; // don't\nrun(`a\nb` + 12) /* x\ny */ App don't";
        let expected = [
            ("export", Keyword),
            ("const", Keyword),
            ("\"a\\\"b\"", Text),
            ("// don't", Comment),
            ("run", Name),
            ("`a", Text),
            ("b`", Text),
            ("12", Number),
            ("/* x", Comment),
            ("y */", Comment),
            ("App", Type),
        ];
        let expected = expected.map(|(text, token)| (text.to_string(), token));
        assert_eq!(tokens("a.ts", text), expected);
    }

    #[test]
    fn colors_settings() {
        use Token::*;
        let text = "# a\n[b.c]\nkey = \"v # w\" # note\non = true\nExec=run it";
        let expected = [
            ("# a", Comment),
            ("[b.c]", Type),
            ("key", Name),
            ("\"v # w\"", Text),
            ("# note", Comment),
            ("on", Name),
            ("true", Number),
            ("Exec", Name),
        ];
        let expected = expected.map(|(text, token)| (text.to_string(), token));
        assert_eq!(tokens("a.toml", text), expected);
        assert!(language(Path::new("a.rs"), "").is_none());
    }
}

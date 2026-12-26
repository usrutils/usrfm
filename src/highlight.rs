// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Finds out what the parts of source code are. The colors are in `theme.rs`.

use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use gpui::SharedString;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

#[path = "highlight_simple.rs"]
mod simple;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Comment,
    Text,
    Number,
    Keyword,
    Name,
    Type,
}

/// The parts of one line that have a color.
pub type Spans = Vec<(Range<usize>, Token)>;

/// Lines that are handed over together.
const PART: usize = 200;
/// The rest stays without colors when it takes longer.
const TIME: Duration = Duration::from_secs(4);
/// Longer lines are data, not code.
const MAX_LINE: usize = 1000;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);

/// The first match from the innermost scope outwards wins. None: no color.
static SCOPES: LazyLock<Vec<(Scope, Option<Token>)>> = LazyLock::new(|| {
    use Token::*;
    let table = [
        ("comment", Some(Comment)),
        ("meta.mapping.key", Some(Name)),
        ("meta.structure.dictionary.key", Some(Name)),
        ("constant", Some(Number)),
        ("string", Some(Text)),
        ("keyword.operator", None),
        ("keyword", Some(Keyword)),
        ("storage", Some(Keyword)),
        ("entity.name.function", Some(Name)),
        ("entity.name.tag", Some(Name)),
        ("entity.other.attribute-name", Some(Type)),
        ("entity.other.inherited-class", Some(Type)),
        ("entity.name", Some(Type)),
        ("support.function", Some(Name)),
        ("support.type.property-name", Some(Name)),
        ("support", Some(Type)),
        ("variable.function", Some(Name)),
        ("variable.language", Some(Keyword)),
        ("markup.heading", Some(Keyword)),
        ("markup.inserted", Some(Text)),
        ("markup.deleted", Some(Number)),
    ];
    let scope = |(name, token)| Some((Scope::new(name).ok()?, token));
    table.into_iter().filter_map(scope).collect()
});

fn token(stack: &ScopeStack) -> Option<Token> {
    let find = |scope: &Scope| SCOPES.iter().find(|(known, _)| known.is_prefix_of(*scope));
    let (_, token) = stack.scopes.iter().rev().find_map(find)?;
    *token
}

/// None for plain text.
fn syntax(path: &Path, first_line: &str) -> Option<&'static SyntaxReference> {
    let name = path.file_name()?.to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let extension = extension.to_lowercase();
    let similar = match extension.as_str() {
        "lock" if first_line.starts_with('{') => "json",
        "jsonc" | "json5" | "webmanifest" => "json",
        "vue" | "svelte" => "html",
        "zsh" | "ksh" => "sh",
        "svg" => "xml",
        other => other,
    };
    let find = |token: &str| SYNTAXES.find_syntax_by_extension(token);
    find(&name)
        .or_else(|| find(similar))
        .or_else(|| SYNTAXES.find_syntax_by_first_line(first_line))
        .filter(|syntax| syntax.name != "Plain Text")
}

/// Can take seconds. `send` gets the spans of the next lines and says whether to go on.
pub fn highlight(path: &Path, lines: &[SharedString], mut send: impl FnMut(Vec<Spans>) -> bool) {
    let first = lines.first().map(SharedString::as_ref).unwrap_or_default();
    if let Some(mut language) = simple::language(path, first) {
        for part in lines.chunks(PART) {
            if !send(part.iter().map(|line| language.line(line)).collect()) {
                return;
            }
        }
        return;
    }
    let Some(syntax) = syntax(path, first) else {
        return;
    };
    let start = Instant::now();
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut with_end = String::new();
    for part in lines.chunks(PART) {
        let mut all = Vec::with_capacity(part.len());
        for line in part {
            if start.elapsed() > TIME {
                return;
            }
            if line.len() > MAX_LINE {
                all.push(Vec::new());
                continue;
            }
            with_end.clear();
            with_end.push_str(line);
            with_end.push('\n');
            let Ok(changes) = state.parse_line(&with_end, &SYNTAXES) else {
                return;
            };
            let mut spans = Spans::new();
            let mut from = 0;
            for (at, change) in changes {
                add(&mut spans, from..at.min(line.len()), token(&stack));
                from = at;
                if stack.apply(&change).is_err() {
                    return;
                }
            }
            add(&mut spans, from..line.len(), token(&stack));
            all.push(spans);
        }
        if !send(all) {
            return;
        }
    }
}

fn add(spans: &mut Spans, range: Range<usize>, token: Option<Token>) {
    let Some(token) = token.filter(|_| !range.is_empty()) else {
        return;
    };
    match spans.last_mut() {
        Some((last, known)) if last.end == range.start && *known == token => last.end = range.end,
        _ => spans.push((range, token)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(name: &str, text: &str) -> Vec<(String, Token)> {
        let lines: Vec<SharedString> = text.lines().map(|l| l.to_string().into()).collect();
        let mut found = Vec::new();
        highlight(Path::new(name), &lines, |part| {
            for (line, spans) in lines.iter().skip(found.len()).zip(part) {
                found.extend(spans.into_iter().map(|(r, t)| (line[r].to_string(), t)));
            }
            true
        });
        found
    }

    fn has(tokens: &[(String, Token)], text: &str, token: Token) {
        let wanted = |(known, kind): &(String, Token)| known.trim() == text && *kind == token;
        assert!(tokens.iter().any(wanted), "{text}: {tokens:?}");
    }

    #[test]
    fn finds_tokens() {
        let rust = tokens("a.rs", "// héllo\nfn main() { let a = \"b\"; }");
        has(&rust, "// héllo", Token::Comment);
        has(&rust, "main", Token::Name);
        has(&rust, "\"b\"", Token::Text);
        has(&tokens("a.ts", "return 12"), "return", Token::Keyword);
        has(&tokens("a.json", "{\"a\": 12}"), "12", Token::Number);
        has(
            &tokens("run", "#!/bin/sh\n# note"),
            "# note",
            Token::Comment,
        );
        has(
            &tokens("a.toml", "# note\nkey = 1"),
            "# note",
            Token::Comment,
        );
    }

    #[test]
    fn plain_text_has_none() {
        assert!(tokens("a.txt", "if 12").is_empty());
        assert!(tokens("unknown", "if 12").is_empty());
        assert!(tokens("a.rs", "").is_empty());
    }

    #[test]
    fn stops_when_asked() {
        let lines = vec![SharedString::from("fn a() {}"); PART * 3];
        let mut parts = 0;
        highlight(Path::new("a.rs"), &lines, |_| {
            parts += 1;
            false
        });
        assert_eq!(parts, 1);
    }
}

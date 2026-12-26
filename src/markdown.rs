// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! A simple reader for Markdown, for previews. Links are only text, and pictures only their
//! description, so nothing is ever loaded.

use std::ops::Range;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
}

/// Text with styles for some parts, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rich {
    pub text: String,
    pub styles: Vec<(Range<usize>, Style)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading(usize, Rich),
    Paragraph(Rich),
    Item {
        depth: usize,
        marker: String,
        text: Rich,
    },
    Quote(Rich),
    /// Also tables, which are readable as they are.
    Code(String),
    Line,
}

/// Styles inside each other.
const MAX_DEPTH: usize = 6;
/// Longer paragraphs are shown as they are.
const MAX_LENGTH: usize = 8000;

pub fn parse<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = lines.into_iter().peekable();
    // The settings of a page at the start of the file.
    if lines.peek().is_some_and(|line| *line == "---") {
        let front: Vec<_> = lines.by_ref().skip(1).take_while(|l| *l != "---").collect();
        blocks.push(Block::Code(front.join("\n")));
    }
    // A block whose text can go on in the next line, and that text.
    let mut open: Option<(Kind, String)> = None;
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let fence = ["```", "~~~"]
            .into_iter()
            .find(|mark| trimmed.starts_with(mark));
        if let Some(fence) = fence {
            close(&mut open, &mut blocks);
            let code: Vec<_> = lines
                .by_ref()
                .take_while(|line| !line.trim_start().starts_with(fence))
                .collect();
            blocks.push(Block::Code(code.join("\n")));
        } else if trimmed.is_empty() {
            close(&mut open, &mut blocks);
        } else if trimmed.starts_with('|') {
            close(&mut open, &mut blocks);
            let mut table = vec![trimmed];
            while let Some(row) = lines.next_if(|line| line.trim().starts_with('|')) {
                table.push(row.trim());
            }
            blocks.push(Block::Code(table.join("\n")));
        } else if let Some((level, text)) = heading(trimmed) {
            close(&mut open, &mut blocks);
            blocks.push(Block::Heading(level, rich(text)));
        } else if matches!(&open, Some((Kind::Paragraph, _))) && is_all(trimmed, '=') {
            open = open.map(|(_, text)| (Kind::Heading(1), text));
            close(&mut open, &mut blocks);
        } else if matches!(&open, Some((Kind::Paragraph, _))) && is_all(trimmed, '-') {
            open = open.map(|(_, text)| (Kind::Heading(2), text));
            close(&mut open, &mut blocks);
        } else if trimmed.len() > 2 && ['-', '*', '_'].iter().any(|mark| is_all(trimmed, *mark)) {
            close(&mut open, &mut blocks);
            blocks.push(Block::Line);
        } else if let Some((marker, text)) = item(trimmed) {
            close(&mut open, &mut blocks);
            let space = line.len() - line.trim_start().len();
            open = Some((Kind::Item((space / 2).min(6), marker), text.into()));
        } else if let Some(text) = trimmed.strip_prefix('>') {
            if !matches!(&open, Some((Kind::Quote, _))) {
                close(&mut open, &mut blocks);
            }
            add_line(&mut open, Kind::Quote, text.trim());
        } else if open.is_none() && line.starts_with("    ") {
            let mut code = vec![&line[4..]];
            while let Some(next) = lines.next_if(|line| line.starts_with("    ")) {
                code.push(&next[4..]);
            }
            blocks.push(Block::Code(code.join("\n")));
        } else {
            add_line(&mut open, Kind::Paragraph, trimmed);
        }
    }
    close(&mut open, &mut blocks);
    blocks
}

enum Kind {
    Paragraph,
    Heading(usize),
    Quote,
    Item(usize, String),
}

fn add_line(open: &mut Option<(Kind, String)>, kind: Kind, line: &str) {
    match open {
        Some((_, text)) => {
            text.push(' ');
            text.push_str(line);
        }
        None => *open = Some((kind, line.into())),
    }
}

fn close(open: &mut Option<(Kind, String)>, blocks: &mut Vec<Block>) {
    let Some((kind, text)) = open.take() else {
        return;
    };
    let text = rich(&text);
    // Only tags or a picture.
    if text.text.trim().is_empty() {
        return;
    }
    blocks.push(match kind {
        Kind::Paragraph => Block::Paragraph(text),
        Kind::Heading(level) => Block::Heading(level, text),
        Kind::Quote => Block::Quote(text),
        Kind::Item(depth, marker) => Block::Item {
            depth,
            marker,
            text,
        },
    });
}

fn is_all(line: &str, mark: char) -> bool {
    line.chars().all(|c| c == mark || c == ' ') && line.contains(mark)
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    let text = line[level..].strip_prefix(' ')?;
    (1..=6)
        .contains(&level)
        .then(|| (level, text.trim_end_matches('#').trim()))
}

fn item(line: &str) -> Option<(String, &str)> {
    let (marker, text) = line.split_once(' ')?;
    let text = text.trim_start();
    if matches!(marker, "-" | "*" | "+") {
        let boxes = [("[ ] ", "☐"), ("[x] ", "☑"), ("[X] ", "☑")];
        let checked = boxes
            .iter()
            .find_map(|(mark, shown)| Some((shown.to_string(), text.strip_prefix(mark)?)));
        return Some(checked.unwrap_or_else(|| ("•".into(), text)));
    }
    let number = marker.strip_suffix(['.', ')'])?;
    let is_number = (1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    is_number.then(|| (format!("{number}."), text))
}

fn rich(text: &str) -> Rich {
    let mut rich = Rich::default();
    if text.len() > MAX_LENGTH {
        rich.text = text.into();
    } else {
        rich.add(text, Style::default(), 0);
    }
    rich
}

impl Rich {
    fn push(&mut self, text: &str, style: Style) {
        let start = self.text.len();
        self.text.push_str(text);
        if style != Style::default() && !text.is_empty() {
            self.styles.push((start..self.text.len(), style));
        }
    }

    fn add(&mut self, text: &str, style: Style, depth: usize) {
        if depth > MAX_DEPTH {
            return self.push(text, style);
        }
        let mut rest = text;
        let mut before = None;
        while let Some(at) = rest.find(['\\', '`', '*', '_', '[', '!', '<']) {
            self.push(&rest[..at], style);
            before = rest[..at].chars().next_back().or(before);
            rest = &rest[at..];
            match self.special(rest, before, style, depth) {
                Some(length) => rest = &rest[length..],
                None => {
                    self.push(&rest[..1], style);
                    before = rest.chars().next();
                    rest = &rest[1..];
                    continue;
                }
            }
            before = None;
        }
        self.push(rest, style);
    }

    /// Adds the special part that `text` starts with and returns its length.
    fn special(
        &mut self,
        text: &str,
        before: Option<char>,
        style: Style,
        depth: usize,
    ) -> Option<usize> {
        let first = text.chars().next()?;
        let inside = |open: &str, close: &str| {
            let inner = text.strip_prefix(open)?;
            let inner = &inner[..inner.find(close)?];
            (!inner.is_empty()).then_some(inner)
        };
        match first {
            '\\' => {
                let next = text[1..]
                    .chars()
                    .next()
                    .filter(char::is_ascii_punctuation)?;
                self.push(&next.to_string(), style);
                Some(2)
            }
            '`' => {
                let mark = if text.starts_with("``") { "``" } else { "`" };
                let code = inside(mark, mark)?;
                let style = Style {
                    code: true,
                    ..style
                };
                self.push(code.trim(), style);
                Some(code.len() + mark.len() * 2)
            }
            '*' | '_' => {
                // Names like `my_file_name` stay as they are.
                if first == '_' && before.is_some_and(char::is_alphanumeric) {
                    return None;
                }
                for mark in ["**", "__", "*", "_"] {
                    let Some(inner) = inside(mark, mark) else {
                        continue;
                    };
                    let length = inner.len() + mark.len() * 2;
                    let goes_on = text[length..].starts_with(char::is_alphanumeric);
                    if inner.starts_with(' ') || (first == '_' && goes_on) {
                        return None;
                    }
                    let style = Style {
                        bold: style.bold || mark.len() == 2,
                        italic: style.italic || mark.len() == 1,
                        ..style
                    };
                    self.add(inner, style, depth + 1);
                    return Some(length);
                }
                None
            }
            '!' | '[' => {
                let open = if first == '!' { "![" } else { "[" };
                // A picture with a link around it has brackets inside.
                let close = if text.starts_with("[![") { ")](" } else { "](" };
                let inner =
                    inside(open, close).or_else(|| text.starts_with("![](").then_some(""))?;
                let inner_length = open.len() + inner.len();
                let target = &text[inner_length + close.len()..];
                let length = inner_length + close.len() + target.find(')')? + 1;
                if close.len() == 3 {
                    self.add(&text[1..inner_length + 1], style, depth + 1);
                } else if first == '!' {
                    self.push(inner, style);
                } else {
                    let style = Style {
                        link: true,
                        ..style
                    };
                    self.add(inner, style, depth + 1);
                }
                Some(length)
            }
            '<' => {
                let tag = inside("<", ">")?;
                if tag.starts_with("http") || tag.starts_with("mailto:") {
                    let style = Style {
                        link: true,
                        ..style
                    };
                    self.push(tag, style);
                } else if !tag.starts_with(|c: char| c.is_ascii_alphabetic() || "/!".contains(c)) {
                    return None;
                }
                Some(tag.len() + 2)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(block: &Block) -> String {
        match block {
            Block::Heading(level, text) => format!("h{level} {}", text.text),
            Block::Paragraph(text) => format!("p {}", text.text),
            Block::Item {
                depth,
                marker,
                text,
            } => format!("li{depth} {marker} {}", text.text),
            Block::Quote(text) => format!("q {}", text.text),
            Block::Code(text) => format!("code {text}"),
            Block::Line => "line".into(),
        }
    }

    fn blocks(text: &str) -> Vec<String> {
        parse(text.lines()).iter().map(plain).collect()
    }

    #[test]
    fn reads_blocks() {
        let text = "# One #\n\nfirst\nsecond\n\n- a\n  - b\n    more\n3. c\n- [x] d\n\n> q\n> r\n\n***\n\
                    ```rs\n# no\n```\n|a|b|\n|-|-|\nTwo\n---\n    code";
        assert_eq!(
            blocks(text),
            [
                "h1 One",
                "p first second",
                "li0 • a",
                "li1 • b more",
                "li0 3. c",
                "li0 ☑ d",
                "q q r",
                "line",
                "code # no",
                "code |a|b|\n|-|-|",
                "h2 Two",
                "code code",
            ]
        );
        assert_eq!(blocks("---\ntitle: a\n---\nb"), ["code title: a", "p b"]);
        assert_eq!(blocks("<p>\n<img src=\"http://a\">\n</p>"), [""; 0]);
        assert_eq!(blocks("```\nnever closed"), ["code never closed"]);
    }

    #[test]
    fn reads_styles() {
        let styled = |text: &str| {
            let rich = rich(text);
            let part = |(range, style): &(Range<usize>, Style)| {
                let marks = [
                    (style.bold, 'b'),
                    (style.italic, 'i'),
                    (style.code, 'c'),
                    (style.link, 'l'),
                ];
                let marks = marks.iter().filter(|(on, _)| *on).map(|(_, mark)| *mark);
                format!(
                    "{}:{}",
                    marks.collect::<String>(),
                    &rich.text[range.clone()]
                )
            };
            let parts: Vec<_> = rich.styles.iter().map(part).collect();
            (rich.text.clone(), parts.join(" "))
        };
        let both = |text: &str, styles: &str| (text.to_string(), styles.to_string());
        assert_eq!(styled("a **b** *c* `d*`"), both("a b c d*", "b:b i:c c:d*"));
        assert_eq!(styled("[**é** x](http://a) y"), both("é x y", "bl:é l: x"));
        assert_eq!(
            styled("my_file_name 2 * 3 * 4"),
            both("my_file_name 2 * 3 * 4", "")
        );
        assert_eq!(styled("\\*a\\* a < b"), both("*a* a < b", ""));
        assert_eq!(styled("![alt](x) ![](y)"), both("alt ", ""));
        assert_eq!(styled("[![CI](a)](b) z"), both("CI z", ""));
        assert_eq!(styled("[a] [b](c"), both("[a] [b](c", ""));
        assert_eq!(styled("<http://a>"), both("http://a", "l:http://a"));
    }

    #[test]
    fn strange_text_is_fine() {
        for mark in ["[", "*", "_", "`", "<", "![", "[![", "> ", "\\", "é*"] {
            for length in [1, 2, 3, 1000, 9000] {
                parse([mark.repeat(length).as_str()]);
                parse([format!("{}a](b)", mark.repeat(length)).as_str()]);
            }
        }
    }
}

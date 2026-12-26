// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Reads what the preview of a file or folder shows. This module only reads: it runs nothing
//! and follows no links inside of files.

use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui::SharedString;
use image::metadata::Orientation;
use image::{ImageDecoder, ImageReader};
use smol::channel::Sender;

use crate::format;
use crate::highlight::{Spans, highlight};
use crate::markdown::{self, Block};
use crate::thumbs::{Side, Thumbs, can_preview};

/// Only the start of a text is read.
const MAX_TEXT: usize = 256 * 1000;
/// Longer lines are cut, since drawing one costs time for every character.
const MAX_LINE: usize = 2000;
/// Entries of a folder that are listed.
const LISTED: usize = 200;
/// Larger folders are only counted, without looking for the first names.
const MAX_NAMES: usize = 20_000;
/// Spaces for a tab. Only at the start of a line it is always as wide as it should be.
const TAB: usize = 4;

/// What to preview. A change of the file is another request.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub path: PathBuf,
    pub is_dir: bool,
    pub show_hidden: bool,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    /// The cache for pictures is open.
    pub has_thumbs: bool,
}

pub enum Event {
    Loaded(Loaded),
    /// Colors of the next lines.
    Colors(Vec<Spans>),
}

#[derive(Debug, Default)]
pub struct Loaded {
    pub body: Body,
    /// Name and value of what is only known after reading.
    pub facts: Vec<(&'static str, String)>,
}

#[derive(Debug, Default, PartialEq)]
pub enum Body {
    /// Shown as a large icon.
    #[default]
    None,
    /// Like `None`, with a reason.
    Note(&'static str),
    /// Like `Note`, from a plugin.
    Message(SharedString),
    Picture(PathBuf),
    Text {
        lines: Vec<SharedString>,
        /// Index of the longest line.
        longest: usize,
    },
    Markdown(Vec<Block>),
    /// Names, and whether they are folders.
    Folder(Vec<(SharedString, bool)>),
}

/// Runs in the background. Stops early when nobody listens any more.
pub fn load(request: &Request, thumbs: Option<&Thumbs>, events: &Sender<Event>) {
    let path = &request.path;
    let loaded = if request.is_dir {
        read_folder(path, request.show_hidden, &|| events.is_closed())
    } else if can_preview(path) {
        Ok(read_picture(path, thumbs))
    } else {
        read_file(path)
    };
    let loaded = loaded.unwrap_or_else(|error| Loaded {
        body: Body::Note(match (error.kind(), request.is_dir) {
            (io::ErrorKind::PermissionDenied, true) => {
                "You do not have permission to open this folder"
            }
            (io::ErrorKind::PermissionDenied, _) => "You do not have permission to read this file",
            (io::ErrorKind::NotFound, true) => "This folder does not exist any more",
            (io::ErrorKind::NotFound, _) => "This file does not exist any more",
            (_, true) => "This folder cannot be read",
            _ => "This file cannot be read",
        }),
        facts: Vec::new(),
    });
    send(loaded, path, events);
}

/// Shows it, and then its colors. The name of `path` says which language it is.
pub fn send(loaded: Loaded, path: &Path, events: &Sender<Event>) {
    let lines = match &loaded.body {
        Body::Text { lines, .. } => lines.clone(),
        _ => Vec::new(),
    };
    if events.send_blocking(Event::Loaded(loaded)).is_err() {
        return;
    }
    // A mistake in a language description only costs the colors.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        highlight(path, &lines, |spans| {
            events.send_blocking(Event::Colors(spans)).is_ok()
        });
    }));
}

/// Text from somewhere else, shown like the one of a file.
pub fn from_text(text: &str, is_markdown: bool) -> Loaded {
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut facts = Vec::new();
    if end < text.len() {
        facts.push(("Shown", format!("First {}", format::size(MAX_TEXT as u64))));
    }
    let lines: Vec<&str> = text[..end].lines().collect();
    let body = if is_markdown {
        Body::Markdown(markdown::parse(lines))
    } else {
        text_body(lines)
    };
    let is_empty = match &body {
        Body::Markdown(blocks) => blocks.is_empty(),
        Body::Text { lines, .. } => lines.is_empty(),
        _ => false,
    };
    Loaded {
        body: if is_empty { Body::None } else { body },
        facts,
    }
}

fn text_body(lines: Vec<&str>) -> Body {
    let lines: Vec<SharedString> = lines.into_iter().map(clean).collect();
    let longest = (0..lines.len()).max_by_key(|&ix| lines[ix].chars().count());
    Body::Text {
        longest: longest.unwrap_or(0),
        lines,
    }
}

fn read_folder(dir: &Path, hidden: bool, stopped: &dyn Fn() -> bool) -> io::Result<Loaded> {
    let mut names = Vec::new();
    let mut count = 0;
    for item in fs::read_dir(dir)? {
        if stopped() {
            break;
        }
        let item = item?;
        if !hidden && crate::listing::is_hidden(&item) {
            continue;
        }
        count += 1;
        if count <= MAX_NAMES {
            let is_dir = item.file_type().is_ok_and(|kind| kind.is_dir());
            names.push((!is_dir, item.file_name().to_string_lossy().into_owned()));
        }
    }
    names.sort_by_cached_key(|(is_file, name)| (*is_file, name.to_lowercase()));
    names.truncate(LISTED);
    let body = match (count, hidden) {
        (0, true) => Body::Note("This folder is empty"),
        (0, false) => Body::Note("Nothing to see in here"),
        (MAX_NAMES.., _) => Body::None,
        _ => Body::Folder(names.into_iter().map(|(f, n)| (n.into(), !f)).collect()),
    };
    Ok(Loaded {
        body,
        facts: vec![("Items", count.to_string())],
    })
}

fn read_picture(path: &Path, thumbs: Option<&Thumbs>) -> Loaded {
    let picture = thumbs.and_then(|thumbs| thumbs.get(path, Side::Large));
    let size = picture.as_ref().and_then(|_| dimensions(path));
    let fact = size.map(|(w, h)| ("Dimensions", format!("{w} × {h}")));
    Loaded {
        body: match (picture, thumbs) {
            (Some(picture), _) => Body::Picture(picture),
            // Loaded again when the cache is open.
            (None, None) => Body::None,
            (None, _) => match File::open(path).map_err(|error| error.kind()) {
                Err(io::ErrorKind::PermissionDenied) => {
                    Body::Note("You do not have permission to read this file")
                }
                Err(io::ErrorKind::NotFound) => Body::Note("This file does not exist any more"),
                _ => Body::Note("This picture cannot be shown"),
            },
        },
        facts: fact.into_iter().collect(),
    }
}

/// As the picture is shown, so a photo taken upright is higher than wide.
fn dimensions(path: &Path) -> Option<(u32, u32)> {
    let reader = ImageReader::new(BufReader::new(File::open(path).ok()?));
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    use Orientation::*;
    Some(match decoder.orientation().unwrap_or(NoTransforms) {
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH => (height, width),
        _ => (width, height),
    })
}

fn read_file(path: &Path) -> io::Result<Loaded> {
    // Opening something like a pipe would wait forever.
    if !fs::metadata(path)?.is_file() {
        return Ok(Loaded::default());
    }
    let mut data = Vec::new();
    // One byte more shows whether there is more.
    File::open(path)?
        .take(MAX_TEXT as u64 + 1)
        .read_to_end(&mut data)?;
    if data.is_empty() {
        return Ok(Loaded {
            body: Body::Note("This file is empty"),
            facts: Vec::new(),
        });
    }
    let is_cut = data.len() > MAX_TEXT;
    data.truncate(MAX_TEXT);
    let Some((text, encoding)) = decode(&data, is_cut) else {
        return Ok(Loaded::default());
    };
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    let mut facts = Vec::new();
    if is_cut {
        facts.push(("Shown", format!("First {}", format::size(MAX_TEXT as u64))));
    } else {
        facts.push(("Lines", lines.len().to_string()));
    }
    if encoding != "UTF-8" {
        facts.push(("Encoding", encoding.into()));
    }
    let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
    if extension == "md" || extension == "markdown" {
        let blocks = markdown::parse(lines.iter().map(|line| line.trim_end_matches('\r')));
        if !blocks.is_empty() {
            let body = Body::Markdown(blocks);
            return Ok(Loaded { body, facts });
        }
    }
    Ok(Loaded {
        body: text_body(lines),
        facts,
    })
}

/// A line that can be drawn: with spaces for tabs, and signs for characters that are not visible.
fn clean(line: &str) -> SharedString {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut clean = String::with_capacity(line.len());
    for (column, letter) in line.chars().enumerate() {
        if column == MAX_LINE {
            clean.push_str(" …");
            break;
        }
        match letter {
            '\t' => clean.push_str(&" ".repeat(TAB)),
            '\0'..='\x1f' => clean.extend(char::from_u32(0x2400 + letter as u32)),
            '\x7f' => clean.push('␡'),
            _ => clean.push(letter),
        }
    }
    clean.into()
}

/// The text and the name of its encoding. None: this is no text. `is_cut` says that the last
/// character can be incomplete.
fn decode(data: &[u8], is_cut: bool) -> Option<(String, &'static str)> {
    if let Some(data) = data.strip_prefix(b"\xef\xbb\xbf") {
        return Some((String::from_utf8_lossy(data).into_owned(), "UTF-8"));
    }
    if data.starts_with(b"%PDF-") {
        return None;
    }
    // Before UTF-16, whose mark is the start of this one.
    if data.starts_with(b"\xff\xfe\0\0") || data.starts_with(b"\0\0\xfe\xff") {
        return None;
    }
    if let Some(data) = data.strip_prefix(b"\xff\xfe") {
        return Some((utf16(data, u16::from_le_bytes), "UTF-16 LE"));
    }
    if let Some(data) = data.strip_prefix(b"\xfe\xff") {
        return Some((utf16(data, u16::from_be_bytes), "UTF-16 BE"));
    }
    if data.contains(&0) {
        return utf16_without_mark(data);
    }
    let is_control = |byte: &&u8| **byte < 32 && !b"\t\n\r\x08\x0c\x1b".contains(byte);
    if data.iter().filter(is_control).count() * 50 > data.len() {
        return None;
    }
    if let Err(error) = std::str::from_utf8(data) {
        let ends_early = is_cut && error.error_len().is_none();
        if !ends_early {
            return other_encoding(data);
        }
        let valid = &data[..error.valid_up_to()];
        return Some((String::from_utf8_lossy(valid).into_owned(), "UTF-8"));
    }
    Some((String::from_utf8_lossy(data).into_owned(), "UTF-8"))
}

fn utf16(data: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = data.as_chunks().0.iter().map(|pair| unit(*pair));
    char::decode_utf16(units)
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// In most languages every other byte of UTF-16 is often zero, and the others never are.
fn utf16_without_mark(data: &[u8]) -> Option<(String, &'static str)> {
    let zeros = |from: usize| {
        data.iter()
            .skip(from)
            .step_by(2)
            .filter(|b| **b == 0)
            .count()
    };
    let (even, odd) = (zeros(0), zeros(1));
    let many = data.len() / 2 * 2 / 5;
    let (text, name) = match (even, odd) {
        (0, odd) if odd > many => (utf16(data, u16::from_le_bytes), "UTF-16 LE"),
        (even, 0) if even > many => (utf16(data, u16::from_be_bytes), "UTF-16 BE"),
        _ => return None,
    };
    let is_control = |c: &char| c.is_control() && !"\t\r\n".contains(*c);
    (text.chars().filter(is_control).count() * 50 <= text.len()).then_some((text, name))
}

/// UTF-8 with a few mistakes, or an old encoding with one byte for each letter.
fn other_encoding(data: &[u8]) -> Option<(String, &'static str)> {
    let mistakes = data.utf8_chunks().filter(|c| !c.invalid().is_empty());
    let letters =
        |chunk: std::str::Utf8Chunk| chunk.valid().chars().filter(|c| !c.is_ascii()).count();
    if data.utf8_chunks().map(letters).sum::<usize>() > mistakes.count() {
        let text = String::from_utf8_lossy(data).into_owned();
        return Some((text, "UTF-8 with errors"));
    }
    // Too many for a language with Latin letters, so the result would not be readable.
    if data.iter().filter(|byte| **byte >= 0x80).count() * 3 > data.len() {
        return None;
    }
    // Windows-1252 has these where Latin-1 has control characters.
    const LETTERS: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    let table: Vec<char> = LETTERS.chars().collect();
    let letter = |&byte: &u8| match byte {
        0x80..0xa0 => table[usize::from(byte - 0x80)],
        _ => char::from(byte),
    };
    Some((data.iter().map(letter).collect(), "Probably Windows-1252"))
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;

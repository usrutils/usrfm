// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What is inside a file: its signature, and facts about pictures and text.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use image::{ExtendedColorType, ImageDecoder, ImageReader};

use super::signature::{self, Known};

/// Text is only counted up to here.
const MAX_TEXT: u64 = 1024 * 1024;
/// So many bytes are shown.
pub const SHOWN: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    /// The first bytes of the file.
    pub head: Vec<u8>,
    pub found: Option<&'static Known>,
    /// Why the name does not fit the content.
    pub mismatch: Option<String>,
    pub image: Option<Picture>,
    pub text: Option<Text>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub color: String,
    pub bits: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub lines: u64,
    pub encoding: &'static str,
    /// None: there is only one line.
    pub endings: Option<&'static str>,
    /// Only the start of the file was read.
    pub is_cut: bool,
}

/// Reads the start of a file. Call it only for real files: a pipe would wait forever.
pub fn read(path: &Path, extension: Option<&str>) -> io::Result<Content> {
    let mut start = Vec::new();
    let file = File::open(path)?;
    // One more byte tells whether there is more.
    file.take(MAX_TEXT + 1).read_to_end(&mut start)?;
    let is_cut = start.len() as u64 > MAX_TEXT;
    start.truncate(MAX_TEXT as usize);

    let found = signature::find(&start);
    let is_empty = start.is_empty();
    Ok(Content {
        mismatch: (!is_empty)
            .then(|| signature::mismatch(extension, found))
            .flatten(),
        image: found
            .is_some_and(|found| found.mime.starts_with("image/"))
            .then(|| picture(path))
            .flatten(),
        text: match found {
            Some(found) if !found.text => None,
            _ => text(&start, is_cut),
        },
        found,
        head: start[..start.len().min(SHOWN)].to_vec(),
    })
}

/// Reads only the header of the picture.
fn picture(path: &Path) -> Option<Picture> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let format = reader.format()?;
    let decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let color = decoder.original_color_type();
    Some(Picture {
        width,
        height,
        format: format!("{format:?}").to_uppercase(),
        color: color_name(color).into(),
        bits: color.bits_per_pixel() / u16::from(color.channel_count()).max(1),
    })
}

fn color_name(color: ExtendedColorType) -> &'static str {
    use ExtendedColorType::*;
    match color {
        A8 => "Only transparency",
        L1 | L2 | L4 | L8 | L16 => "Gray",
        La1 | La2 | La4 | La8 | La16 => "Gray with transparency",
        Rgba1 | Rgba2 | Rgba4 | Rgba8 | Rgba16 | Rgba32F | Bgra8 => "RGB with transparency",
        Cmyk8 | Cmyk16 => "CMYK",
        Rgb1 | Rgb2 | Rgb4 | Rgb8 | Rgb16 | Rgb32F | Bgr8 | Rgb5x1 => "RGB",
        _ => "Other",
    }
}

/// None when the bytes are not text.
fn text(bytes: &[u8], is_cut: bool) -> Option<Text> {
    if bytes.is_empty() {
        return None;
    }
    let (encoding, wide) = match bytes {
        [0xff, 0xfe, ..] => ("UTF-16 LE", Some(u16::from_le_bytes as fn([u8; 2]) -> u16)),
        [0xfe, 0xff, ..] => ("UTF-16 BE", Some(u16::from_be_bytes as fn([u8; 2]) -> u16)),
        [0xef, 0xbb, 0xbf, ..] => ("UTF-8 with mark (BOM)", None),
        _ => (plain_encoding(bytes, is_cut)?, None),
    };
    // Line ends are single units in all of these.
    let units: Vec<u16> = match wide {
        Some(join) => {
            let (pairs, _) = bytes.as_chunks::<2>();
            pairs.iter().map(|pair| join(*pair)).collect()
        }
        None => bytes.iter().map(|byte| u16::from(*byte)).collect(),
    };
    let (mut lf, mut crlf, mut cr) = (0u64, 0u64, 0u64);
    let mut before = 0;
    for unit in units.iter().copied() {
        match (before, unit) {
            (0x0d, 0x0a) => {
                cr -= 1;
                crlf += 1;
            }
            (_, 0x0a) => lf += 1,
            (_, 0x0d) => cr += 1,
            _ => {}
        }
        before = unit;
    }
    let ends_open = !matches!(before, 0x0a | 0x0d);
    Some(Text {
        lines: lf + crlf + cr + u64::from(ends_open),
        encoding,
        endings: match (lf > 0, crlf > 0, cr > 0) {
            (false, false, false) => None,
            (true, false, false) => Some("LF (Linux, macOS)"),
            (false, true, false) => Some("CRLF (Windows)"),
            (false, false, true) => Some("CR (old Mac)"),
            _ => Some("Mixed"),
        },
        is_cut,
    })
}

fn plain_encoding(bytes: &[u8], is_cut: bool) -> Option<&'static str> {
    // Tab, line feed, form feed, carriage return and escape are the ones text uses.
    let is_strange = |byte: &u8| *byte < 0x20 && !matches!(byte, 9 | 10 | 12 | 13 | 27);
    if bytes.iter().any(is_strange) {
        return None;
    }
    if bytes.is_ascii() {
        return Some("ASCII");
    }
    match std::str::from_utf8(bytes) {
        Ok(_) => Some("UTF-8"),
        // The cut went through a character.
        Err(error) if is_cut && error.error_len().is_none() => Some("UTF-8"),
        Err(_) => Some("Not UTF-8, probably an older 8-bit encoding"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(bytes: &[u8]) -> (u64, &'static str, Option<&'static str>) {
        let text = text(bytes, false).unwrap();
        (text.lines, text.encoding, text.endings)
    }

    #[test]
    fn counts_lines() {
        assert_eq!(lines(b"a"), (1, "ASCII", None));
        assert_eq!(lines(b"a\nb\n"), (2, "ASCII", Some("LF (Linux, macOS)")));
        assert_eq!(lines(b"a\r\nb"), (2, "ASCII", Some("CRLF (Windows)")));
        assert_eq!(lines(b"a\rb\nc").2, Some("Mixed"));
        assert_eq!(lines("ä\n".as_bytes()).1, "UTF-8");
        assert_eq!(
            lines(b"\xe4\n").1,
            "Not UTF-8, probably an older 8-bit encoding"
        );
        assert_eq!(
            lines(b"\xff\xfea\0\r\0\n\0b\0"),
            (2, "UTF-16 LE", Some("CRLF (Windows)"))
        );
    }

    #[test]
    fn binary_is_not_text() {
        assert_eq!(text(b"ab\0c", false), None);
        assert_eq!(text(b"", false), None);
        // Half a character is fine only where the text was cut.
        let half = &"aä".as_bytes()[..2];
        assert_eq!(text(half, true).unwrap().encoding, "UTF-8");
        assert_ne!(text(half, false).unwrap().encoding, "UTF-8");
    }
}

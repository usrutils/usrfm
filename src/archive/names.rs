// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Names from archives: where they may go, and how they are shown.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// Endings that belong together, longest first.
const ENDINGS: &[&str] = &[
    ".tar.zst", ".tar.bz2", ".tar.gz", ".tar.xz", ".tbz2", ".tzst", ".tbz", ".tgz", ".txz", ".tar",
    ".zip", ".zst", ".bz2", ".rar", ".7z", ".gz", ".xz",
];
const MAX_SHOWN: usize = 160;

/// The name without the ending of an archive: `photos.tar.gz` is `photos`.
pub fn stem(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    ENDINGS
        .iter()
        .find(|ending| lower.ends_with(*ending) && name.len() > ending.len())
        .map_or(name, |ending| &name[..name.len() - ending.len()])
}

pub fn is_tar_name(name: &str) -> bool {
    let ending = name[stem(name).len()..].to_ascii_lowercase();
    ending.starts_with(".t")
}

/// What an unpacked `.gz` file is called.
pub fn unpacked_name(name: &str) -> String {
    match stem(name) {
        same if same == name => format!("{name}.unpacked"),
        stem => stem.into(),
    }
}

pub fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// "photo (2).jpg" for a file and "v1.2 (2)" for a folder. The first number is 1, which
/// changes nothing.
pub fn numbered(name: &str, n: usize, is_dir: bool) -> String {
    if n == 1 {
        return name.into();
    }
    let split = if is_dir {
        name.len()
    } else if stem(name) != name {
        stem(name).len()
    } else {
        name.rfind('.').filter(|&at| at > 0).unwrap_or(name.len())
    };
    let (stem, ending) = name.split_at(split);
    format!("{stem} ({n}){ending}")
}

/// One line without characters that change the text around them, like right-to-left marks.
pub fn shown(name: &str) -> String {
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let mut text: String = name
        .chars()
        .take(MAX_SHOWN)
        .map(|c| if odd(c) { '\u{fffd}' } else { c })
        .collect();
    if name.chars().nth(MAX_SHOWN).is_some() {
        text.push('…');
    }
    text
}

/// Turns a name from an archive into a path below the target. None: it would lead outside,
/// or is no name at all. An empty path is the target itself.
pub fn inside(name: &[u8], backslash: bool) -> Option<PathBuf> {
    if name.contains(&0) {
        return None;
    }
    let is_separator = |byte: &u8| *byte == b'/' || (backslash && *byte == b'\\');
    if name.first().is_some_and(is_separator) {
        return None;
    }
    let mut path = PathBuf::new();
    for (ix, part) in name.split(is_separator).enumerate() {
        let is_drive = part.len() == 2 && part[0].is_ascii_alphabetic() && part[1] == b':';
        match part {
            b"" | b"." => continue,
            b".." => return None,
            _ if ix == 0 && is_drive => return None,
            _ => {}
        }
        let part = component(part)?;
        // Asks the system as well: only one plain name may be added.
        let mut parts = Path::new(&part).components();
        if !matches!(parts.next(), Some(Component::Normal(_))) || parts.next().is_some() {
            return None;
        }
        path.push(part);
    }
    Some(path)
}

#[cfg(unix)]
fn component(part: &[u8]) -> Option<OsString> {
    Some(std::os::unix::ffi::OsStringExt::from_vec(part.to_vec()))
}

/// Windows cannot have names like `a:b` or `NUL`.
#[cfg(not(unix))]
fn component(part: &[u8]) -> Option<OsString> {
    let part = String::from_utf8_lossy(part);
    Some(crate::wormhole::clean_name(&part).into())
}

/// Whether following the link stays inside the archive, with all links of the archive in
/// place. `target_of` gives the target if there is a link at this path.
pub fn link_stays_inside<'a>(link: &Path, target_of: impl Fn(&Path) -> Option<&'a Path>) -> bool {
    let mut at = PathBuf::new();
    // Last in, first out.
    let mut left: Vec<OsString> = link.iter().rev().map(OsString::from).collect();
    let mut followed = 0;
    while let Some(part) = left.pop() {
        if part == ".." {
            if !at.pop() {
                return false;
            }
            continue;
        }
        at.push(part);
        let Some(target) = target_of(&at) else {
            continue;
        };
        followed += 1;
        // A loop leads nowhere.
        if followed > 40 {
            return true;
        }
        at.pop();
        for part in target.components().rev() {
            match part {
                Component::Normal(part) => left.push(part.into()),
                Component::ParentDir => left.push("..".into()),
                Component::CurDir => {}
                Component::RootDir | Component::Prefix(_) => return false,
            }
        }
    }
    true
}

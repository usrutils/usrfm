// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Sizes and dates as text, the same on every system.

use std::sync::{PoisonError, RwLock};
use std::time::SystemTime;

use jiff::{Timestamp, tz::TimeZone};

use crate::settings::{Sizes, Unit, Units};

/// What the settings say. Sizes are also written outside of the window's thread.
static SIZES: RwLock<Sizes> = RwLock::new(Sizes {
    units: Units::Decimal,
    unit: Unit::Auto,
});

pub fn choose_sizes(sizes: Sizes) {
    *SIZES.write().unwrap_or_else(PoisonError::into_inner) = sizes;
}

fn chosen() -> Sizes {
    *SIZES.read().unwrap_or_else(PoisonError::into_inner)
}

/// With the unit that fits best.
pub fn size(bytes: u64) -> String {
    let (number, unit) = size_parts(bytes);
    format!("{number} {unit}")
}

pub fn size_parts(bytes: u64) -> (String, &'static str) {
    let unit = Unit::Auto;
    parts(bytes, Sizes { unit, ..chosen() })
}

/// With the unit the user wants for files.
pub fn file_size(bytes: u64) -> String {
    size_with(bytes, chosen())
}

pub fn size_with(bytes: u64, sizes: Sizes) -> String {
    let (number, unit) = parts(bytes, sizes);
    format!("{number} {unit}")
}

fn parts(bytes: u64, sizes: Sizes) -> (String, &'static str) {
    let (step, names) = match sizes.units {
        Units::Decimal => (1000., ["kB", "MB", "GB", "TB", "PB", "EB"]),
        Units::Binary => (1024., ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"]),
        Units::Windows => (1024., ["KB", "MB", "GB", "TB", "PB", "EB"]),
    };
    let fixed = match sizes.unit {
        Unit::Auto => None,
        Unit::Bytes => return (grouped(&bytes.to_string()), "B"),
        Unit::Kilo => Some(0),
        Unit::Mega => Some(1),
        Unit::Giga => Some(2),
    };
    if let Some(unit) = fixed {
        let value = bytes as f64 / f64::powi(step, unit as i32 + 1);
        // Small files would all be 0.0 otherwise.
        let number = if bytes > 0 && value < 0.1 {
            format!("{value:.3}")
        } else {
            format!("{value:.1}")
        };
        return (grouped(&number), names[unit]);
    }
    if (bytes as f64) < step {
        return (bytes.to_string(), "B");
    }
    let mut value = bytes as f64 / step;
    let mut unit = 0;
    // 999.95 would be shown as 1000.0, so move on to the next unit first.
    while value >= step - 0.05 && unit < names.len() - 1 {
        value /= step;
        unit += 1;
    }
    (format!("{value:.1}"), names[unit])
}

/// Thin spaces between groups of three digits.
fn grouped(number: &str) -> String {
    let (whole, rest) = number.split_at(number.find('.').unwrap_or(number.len()));
    let mut text = String::new();
    for (ix, digit) in whole.chars().enumerate() {
        if ix > 0 && (whole.len() - ix).is_multiple_of(3) {
            text.push('\u{2009}');
        }
        text.push(digit);
    }
    text + rest
}

/// `rwxr-xr-x`, as `ls` writes it.
/// Like `ls`, without the letter for the type of the file.
pub fn permissions(mode: u32) -> String {
    let bits = (0..9).rev().zip("rwxrwxrwx".chars());
    let mut text: Vec<char> = bits
        .map(|(bit, letter)| if mode >> bit & 1 == 1 { letter } else { '-' })
        .collect();
    // Run as the owner, run as the group, only owners may delete.
    for (bit, at, letter) in [(11, 2, 's'), (10, 5, 's'), (9, 8, 't')] {
        if mode >> bit & 1 == 1 {
            text[at] = if text[at] == 'x' {
                letter
            } else {
                letter.to_ascii_uppercase()
            };
        }
    }
    text.into_iter().collect()
}

pub fn date(time: SystemTime) -> String {
    Timestamp::try_from(time)
        .map(|t| {
            t.to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1000), "1.0 kB");
        assert_eq!(size(999_949), "999.9 kB");
        assert_eq!(size(999_999), "1.0 MB");
        assert_eq!(size(38_600_000_000), "38.6 GB");
        assert_eq!(size(u64::MAX), "18.4 EB");
    }

    #[test]
    fn formats_other_units() {
        let with =
            |bytes, units, unit| size_with(bytes, Sizes { units, unit }).replace('\u{2009}', " ");
        assert_eq!(with(1023, Units::Binary, Unit::Auto), "1023 B");
        assert_eq!(with(1_572_864, Units::Binary, Unit::Auto), "1.5 MiB");
        assert_eq!(with(1_048_575, Units::Windows, Unit::Auto), "1.0 MB");
        assert_eq!(with(1_234_567, Units::Decimal, Unit::Bytes), "1 234 567 B");
        assert_eq!(
            with(1_234_567_890, Units::Decimal, Unit::Kilo),
            "1 234 567.9 kB"
        );
        assert_eq!(with(4000, Units::Decimal, Unit::Mega), "0.004 MB");
        assert_eq!(with(0, Units::Decimal, Unit::Giga), "0.0 GB");
    }

    #[test]
    fn writes_permissions() {
        assert_eq!(permissions(0o100_755), "rwxr-xr-x");
        assert_eq!(permissions(0o640), "rw-r-----");
        assert_eq!(permissions(0o4755), "rwsr-xr-x");
        assert_eq!(permissions(0o1777), "rwxrwxrwt");
        assert_eq!(permissions(0o2640), "rw-r-S---");
    }

    #[test]
    fn counts() {
        assert_eq!(count(1, "item", "items"), "1 item");
        assert_eq!(count(0, "item", "items"), "0 items");
    }
}

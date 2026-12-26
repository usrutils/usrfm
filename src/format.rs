// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Sizes and dates as text, the same on every system.

use std::time::SystemTime;

use jiff::{Timestamp, tz::TimeZone};

pub fn size(bytes: u64) -> String {
    let (number, unit) = size_parts(bytes);
    format!("{number} {unit}")
}

/// Number and unit. Decimal units: 1 kB is 1000 bytes.
pub fn size_parts(bytes: u64) -> (String, &'static str) {
    const UNITS: [&str; 6] = ["kB", "MB", "GB", "TB", "PB", "EB"];
    if bytes < 1000 {
        return (bytes.to_string(), "B");
    }
    let mut value = bytes as f64 / 1000.;
    let mut unit = 0;
    // 999.95 would be shown as 1000.0, so move on to the next unit first.
    while value >= 999.95 && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    (format!("{value:.1}"), UNITS[unit])
}

/// What a file is, from its name.
pub fn kind(name: &std::path::Path, is_dir: bool) -> String {
    match name.extension() {
        _ if is_dir => "Folder".into(),
        Some(extension) => format!("{} file", extension.to_string_lossy().to_uppercase()),
        None => "File".into(),
    }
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
    fn counts() {
        assert_eq!(count(1, "item", "items"), "1 item");
        assert_eq!(count(0, "item", "items"), "0 items");
    }
}

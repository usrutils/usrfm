// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The MIME type of a file name, and the program the system opens it with.

/// By name only. The content can say something else.
pub fn mime(name: &str) -> Option<String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let files = data_dirs().into_iter().map(|dir| dir.join("mime/globs2"));
        let text = files.filter_map(|file| std::fs::read_to_string(file).ok());
        if let Some(mime) = text.filter_map(|text| from_globs(&text, name)).next() {
            return Some(mime);
        }
    }
    let extension = name.rsplit_once('.')?.1.to_lowercase();
    let known = super::signature::KNOWN
        .iter()
        .find(|known| known.extensions[0] == extension)?;
    Some(known.mime.into())
}

/// Lines like `50:image/png:*.png`. The highest number wins, then the longest name.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn from_globs(text: &str, name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let fits = |line: &str| {
        let mut parts = line.split(':');
        let weight: u32 = parts.next()?.parse().ok()?;
        let (mime, glob) = (parts.next()?, parts.next()?);
        let exact = parts.next().is_some_and(|flags| flags.contains("cs"));
        let name = if exact { name } else { &*lower };
        let fits = match glob.strip_prefix('*') {
            Some(end) if !end.contains(['*', '?', '[']) => name.ends_with(end),
            Some(_) => false,
            None => name == glob,
        };
        fits.then(|| (weight, glob.len(), mime.to_string()))
    };
    let best = text.lines().filter_map(fits);
    best.max_by_key(|(weight, length, _)| (*weight, *length))
        .map(|(_, _, mime)| mime)
}

/// The name of the program that the system uses. None: unknown, or there is none.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn default_program(mime: &str) -> Option<String> {
    use std::path::PathBuf;

    let list = |name: &str| std::env::var(name).unwrap_or_default();
    let mut dirs: Vec<PathBuf> = dirs::config_dir().into_iter().collect();
    let system = list("XDG_CONFIG_DIRS");
    dirs.extend(std::env::split_paths(if system.is_empty() {
        "/etc/xdg"
    } else {
        &system
    }));
    let apps: Vec<PathBuf> = data_dirs()
        .into_iter()
        .map(|dir| dir.join("applications"))
        .collect();
    dirs.extend(apps.iter().cloned());

    // `KDE` can have a list of its own, which wins over the common one.
    let desktops = list("XDG_CURRENT_DESKTOP").to_lowercase();
    let own = desktops.split(':').filter(|name| !name.is_empty());
    let names: Vec<String> = own
        .map(|name| format!("{name}-mimeapps.list"))
        .chain(["mimeapps.list".into()])
        .collect();
    let chosen = dirs
        .iter()
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .map(|file| (file, "[Default Applications]"));
    let cached = apps
        .iter()
        .map(|dir| (dir.join("mimeinfo.cache"), "[MIME Cache]"));
    chosen
        .chain(cached)
        .filter_map(|(file, section)| {
            let text = std::fs::read_to_string(file).ok()?;
            let entries = value(&text, section, mime)?.to_string();
            let mut entries = entries.split(';').filter(|entry| !entry.is_empty());
            entries.find_map(|entry| {
                apps.iter().find_map(|dir| {
                    let text = std::fs::read_to_string(dir.join(entry)).ok()?;
                    value(&text, "[Desktop Entry]", "Name").map(ToString::to_string)
                })
            })
        })
        .next()
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn default_program(_: &str) -> Option<String> {
    None
}

/// A value from a file with `[sections]`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    text.lines()
        .map(str::trim)
        .skip_while(|line| *line != section)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim_end() == key)
        .map(|(_, value)| value.trim_start())
        .filter(|value| !value.is_empty())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn data_dirs() -> Vec<std::path::PathBuf> {
    let system = std::env::var_os("XDG_DATA_DIRS").filter(|dirs| !dirs.is_empty());
    let system = system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs::data_dir()
        .into_iter()
        .chain(std::env::split_paths(&system))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_type_of_a_name() {
        let globs = "# comment\n50:application/gzip:*.gz\n50:application/x-compressed-tar:*.tar.gz\n\
                     50:text/x-makefile:makefile\n50:text/x-c++src:*.C:cs\n50:text/x-csrc:*.c\n\
                     10:text/x-readme:readme*\n";
        let mime = |name| from_globs(globs, name);
        assert_eq!(mime("a.GZ").unwrap(), "application/gzip");
        assert_eq!(mime("a.tar.gz").unwrap(), "application/x-compressed-tar");
        assert_eq!(mime("Makefile").unwrap(), "text/x-makefile");
        assert_eq!(mime("a.c").unwrap(), "text/x-csrc");
        assert_eq!(mime("gz"), None);
    }

    #[test]
    fn reads_sections() {
        let text = "[Added]\nimage/png=no;\n[Default Applications]\nimage/png = a.desktop;b.desktop\n[X]\nimage/gif=c\n";
        let get = |mime| value(text, "[Default Applications]", mime);
        assert_eq!(get("image/png"), Some("a.desktop;b.desktop"));
        assert_eq!(get("image/gif"), None);
        assert_eq!(value(text, "[Nope]", "image/png"), None);
    }
}

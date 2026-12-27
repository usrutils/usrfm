// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Finds the folders that cloud programs keep in sync, by reading where those programs say
//! they are. Nothing is sent anywhere, and no account data is read.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::icon::Icon;
use crate::places::Place;

/// A settings file of another program is small. Anything else is not one.
const MAX_FILE: u64 = 4 << 20;

/// Where to look. Tests have their own folders.
#[derive(Default)]
struct Roots {
    home: PathBuf,
    /// Settings: `~/.config`, `~/Library/Preferences` or `%APPDATA%`.
    settings: PathBuf,
    /// Data that stays on this computer: `~/.local/share`, `%LOCALAPPDATA%`.
    local: PathBuf,
    /// The folder where GNOME shows accounts and servers.
    gvfs: Option<PathBuf>,
    /// Windows has the folders of OneDrive in variables.
    one_drive: Vec<PathBuf>,
    /// The list of mounted file systems on Linux.
    mounts: String,
}

/// The name is only there when the service has more than one folder, or no name of its own.
struct Found {
    service: Icon,
    name: Option<String>,
    path: PathBuf,
}

impl Found {
    fn new(service: Icon, path: impl Into<PathBuf>) -> Self {
        Self {
            service,
            name: None,
            path: path.into(),
        }
    }

    fn named(service: Icon, name: &str, path: impl Into<PathBuf>) -> Self {
        Self {
            name: Some(name.into()),
            ..Self::new(service, path)
        }
    }
}

/// All cloud folders of this computer. Can be slow for network drives, so call it in the
/// background.
pub fn clouds() -> Vec<Place> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let variables = ["OneDriveCommercial", "OneDriveConsumer", "OneDrive"];
    let one_drive = variables.iter().filter_map(std::env::var_os);
    find(&Roots {
        settings: dirs::preference_dir().unwrap_or_else(|| home.join(".config")),
        local: dirs::data_local_dir().unwrap_or_else(|| home.join(".local/share")),
        gvfs: dirs::runtime_dir().map(|dir| dir.join("gvfs")),
        one_drive: match cfg!(windows) {
            true => one_drive.map(PathBuf::from).collect(),
            false => Vec::new(),
        },
        mounts: match cfg!(target_os = "linux") {
            true => fs::read_to_string("/proc/self/mounts").unwrap_or_default(),
            false => String::new(),
        },
        home,
    })
}

fn find(roots: &Roots) -> Vec<Place> {
    let mut found = Vec::new();
    nextcloud(roots, &mut found);
    dropbox(roots, &mut found);
    one_drive(roots, &mut found);
    by_folder(roots, &mut found);
    mac_storage(roots, &mut found);
    gnome(roots, &mut found);
    rclone(&roots.mounts, &mut found);

    let mut seen = HashSet::from([roots.home.clone()]);
    found.retain(|cloud| {
        // The same folder can be found twice, also through a link.
        let real = crate::paths::real(&cloud.path);
        real.is_ok_and(|real| real.is_dir() && seen.insert(real))
    });
    let count = |service| found.iter().filter(|c| c.service == service).count();
    let places = found.iter().map(|cloud| {
        // Without a slash at the end.
        let path: PathBuf = cloud.path.components().collect();
        let folder = path.file_name().unwrap_or(path.as_os_str());
        let name = match &cloud.name {
            Some(name) => name.clone(),
            None if count(cloud.service) == 1 => service_name(cloud.service).into(),
            None => folder.to_string_lossy().into_owned(),
        };
        Place {
            name: name.replace(char::is_control, " ").into(),
            path,
            icon: cloud.service,
        }
    });
    places.collect()
}

fn service_name(service: Icon) -> &'static str {
    match service {
        Icon::Nextcloud => "Nextcloud",
        Icon::OwnCloud => "ownCloud",
        Icon::Dropbox => "Dropbox",
        Icon::GoogleDrive => "Google Drive",
        Icon::OneDrive => "OneDrive",
        Icon::ICloud => "iCloud Drive",
        Icon::BoxCloud => "Box",
        Icon::Mega => "MEGA",
        Icon::ProtonDrive => "Proton Drive",
        Icon::Seafile => "Seafile",
        _ => "Cloud",
    }
}

/// The service that a name chosen by the user or a program talks about.
fn guess(name: &str) -> Icon {
    let name = name.to_lowercase().replace([' ', '-', '_'], "");
    let known = [
        ("nextcloud", Icon::Nextcloud),
        ("owncloud", Icon::OwnCloud),
        ("dropbox", Icon::Dropbox),
        ("googledrive", Icon::GoogleDrive),
        ("gdrive", Icon::GoogleDrive),
        ("onedrive", Icon::OneDrive),
        ("icloud", Icon::ICloud),
        ("protondrive", Icon::ProtonDrive),
        ("seafile", Icon::Seafile),
        ("mega", Icon::Mega),
    ];
    let known = known.iter().find(|(text, _)| name.contains(text));
    match known {
        Some((_, icon)) => *icon,
        None if name == "box" => Icon::BoxCloud,
        None => Icon::Cloud,
    }
}

fn read(path: &Path) -> Option<String> {
    let data = fs::metadata(path).ok()?;
    if !data.is_file() || data.len() > MAX_FILE {
        return None;
    }
    Some(String::from_utf8_lossy(&fs::read(path).ok()?).into_owned())
}

/// Nextcloud comes from ownCloud, so both have the same settings file.
fn nextcloud(roots: &Roots, found: &mut Vec<Found>) {
    let flatpak = roots.home.join(".var/app");
    let files = [
        (
            Icon::Nextcloud,
            roots.settings.join("Nextcloud/nextcloud.cfg"),
        ),
        (
            Icon::Nextcloud,
            flatpak
                .join("com.nextcloud.desktopclient.nextcloud/config")
                .join("Nextcloud/nextcloud.cfg"),
        ),
        (Icon::OwnCloud, roots.settings.join("ownCloud/owncloud.cfg")),
        (
            Icon::OwnCloud,
            flatpak
                .join("com.owncloud.desktopclient.ownCloud/config")
                .join("ownCloud/owncloud.cfg"),
        ),
    ];
    for (service, file) in files {
        let text = read(&file).unwrap_or_default();
        let folders = text.lines().filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            key.trim().ends_with("\\localPath").then(|| qt_text(value))
        });
        found.extend(folders.map(|path| Found::new(service, path)));
    }
}

/// A value of a settings file written by Qt, which escapes much like C does.
fn qt_text(value: &str) -> String {
    let value = value.trim();
    let inner = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'));
    let mut chars = inner.unwrap_or(value).chars().peekable();
    // Characters outside of the usual range are two escapes, as in UTF-16.
    let mut text: Vec<u16> = Vec::new();
    while let Some(char) = chars.next() {
        if char != '\\' {
            text.extend(char.encode_utf16(&mut [0; 2]).iter());
            continue;
        }
        match chars.next() {
            Some('x') => {
                let mut code = 0u32;
                while let Some(digit) = chars.peek().and_then(|char| char.to_digit(16)) {
                    code = (code << 4 | digit) & 0xffff;
                    chars.next();
                }
                text.push(code as u16);
            }
            Some(char) => text.extend(char.encode_utf16(&mut [0; 2]).iter()),
            None => {}
        }
    }
    String::from_utf16_lossy(&text)
}

fn dropbox(roots: &Roots, found: &mut Vec<Found>) {
    let files = [
        roots.home.join(".dropbox/info.json"),
        roots.settings.join("Dropbox/info.json"),
        roots.local.join("Dropbox/info.json"),
    ];
    for file in files {
        let accounts = read(&file)
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .unwrap_or_default();
        // One entry for a personal account, one for a business account.
        let accounts = accounts.as_object().into_iter().flatten();
        let paths = accounts.filter_map(|(_, account)| account["path"].as_str());
        found.extend(paths.map(|path| Found::new(Icon::Dropbox, path)));
    }
}

fn one_drive(roots: &Roots, found: &mut Vec<Found>) {
    let paths = roots.one_drive.iter();
    found.extend(paths.map(|path| Found::new(Icon::OneDrive, path)));
    // The common program for Linux.
    let settings = roots.settings.join("onedrive");
    if settings.is_dir() {
        let text = read(&settings.join("config")).unwrap_or_default();
        let chosen = text.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "sync_dir").then(|| value.trim().trim_matches('"').to_string())
        });
        let path = chosen.unwrap_or_else(|| "~/OneDrive".into());
        let path = match path.strip_prefix("~/") {
            Some(rest) => roots.home.join(rest),
            None => path.into(),
        };
        found.push(Found::new(Icon::OneDrive, path));
    }
}

/// Programs that always use the same folder. A folder that only has the right name does not
/// count, so each needs a trace of its program.
fn by_folder(roots: &Roots, found: &mut Vec<Found>) {
    let home = &roots.home;
    let mega = [
        roots.local.join("data/Mega Limited"),
        roots.local.join("Mega Limited"),
    ];
    if mega.iter().any(|dir| dir.is_dir()) {
        found.push(Found::new(Icon::Mega, home.join("MEGA")));
    }
    if home.join(".pcloud").is_dir() {
        for name in ["pCloudDrive", "pCloud Drive"] {
            found.push(Found::named(Icon::Cloud, "pCloud", home.join(name)));
        }
    }
    // The file names the folder with the data, which is inside the one with the libraries.
    for dir in [".ccnet", "ccnet"] {
        let data = read(&home.join(dir).join("seafile.ini"));
        if let Some(dir) = data
            .as_deref()
            .and_then(|text| Path::new(text.trim()).parent())
        {
            found.push(Found::new(Icon::Seafile, dir));
        }
    }
    if cfg!(windows) {
        found.push(Found::new(Icon::ICloud, home.join("iCloudDrive")));
        found.push(Found::new(Icon::ProtonDrive, home.join("Proton Drive")));
        if roots.local.join("Box").is_dir() {
            found.push(Found::new(Icon::BoxCloud, home.join("Box")));
        }
    }
}

/// macOS has one folder for all clouds, with names like `GoogleDrive-me@example.org`.
fn mac_storage(roots: &Roots, found: &mut Vec<Found>) {
    let library = roots.home.join("Library");
    let icloud = library.join("Mobile Documents/com~apple~CloudDocs");
    found.push(Found::new(Icon::ICloud, icloud));
    let entries = fs::read_dir(library.join("CloudStorage"));
    let mut paths: Vec<_> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let program = name.split('-').next().unwrap_or(&name);
        if program.starts_with('.') {
            continue;
        }
        found.push(match guess(program) {
            Icon::Cloud => Found::named(Icon::Cloud, program, &path),
            service => Found::new(service, &path),
        });
    }
}

/// Accounts from the settings of GNOME, once a program has opened them.
fn gnome(roots: &Roots, found: &mut Vec<Found>) {
    let entries = roots.gvfs.as_ref().and_then(|dir| fs::read_dir(dir).ok());
    let mut paths: Vec<_> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let Some((kind, facts)) = name.split_once(':') else {
            continue;
        };
        let fact = |wanted: &str| {
            let mut facts = facts.split(',').filter_map(|fact| fact.split_once('='));
            facts
                .find(|(key, _)| *key == wanted)
                .map(|(_, value)| value)
        };
        match kind {
            "google-drive" => found.push(Found::new(Icon::GoogleDrive, &path)),
            "onedrive" => found.push(Found::new(Icon::OneDrive, &path)),
            // The address that Nextcloud and ownCloud have for files.
            "dav" | "davs" if facts.contains("remote.php") => {
                let host = fact("host").unwrap_or("Nextcloud");
                found.push(Found::named(Icon::Nextcloud, host, &path));
            }
            _ => {}
        }
    }
}

fn rclone(mounts: &str, found: &mut Vec<Found>) {
    for line in mounts.lines() {
        let mut parts = line.split(' ');
        let (Some(source), Some(path), Some("fuse.rclone")) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let source = octal(source);
        let name = source.split(':').next().unwrap_or(&source);
        found.push(Found::named(guess(name), name, octal(path)));
    }
}

/// Linux writes a space in this list as `\040`.
fn octal(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let code = rest
            .strip_prefix(b"\\")
            .and_then(|code| std::str::from_utf8(code.get(..3)?).ok())
            .and_then(|code| u8::from_str_radix(code, 8).ok());
        bytes.push(code.unwrap_or(first));
        rest = if code.is_some() { &rest[4..] } else { tail };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
#[path = "clouds_tests.rs"]
mod tests;

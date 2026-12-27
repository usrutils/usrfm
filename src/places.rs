// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! User folders and disks for the sidebar and the My PC page.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::SharedString;
use sysinfo::Disks;

use crate::icon::Icon;

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: SharedString,
    pub path: PathBuf,
    pub icon: Icon,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub name: String,
    pub path: PathBuf,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

impl Disk {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    /// Between 0 and 1.
    pub fn fill(&self) -> f32 {
        if self.total == 0 {
            return 0.;
        }
        (self.used() as f64 / self.total as f64) as f32
    }
}

/// The name of the signed-in user, as the title for their folders.
pub fn user_name() -> String {
    let from_env = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" });
    from_env
        .ok()
        .filter(|name| !name.is_empty())
        .or_else(|| {
            Some(
                dirs::home_dir()?
                    .file_name()?
                    .to_string_lossy()
                    .into_owned(),
            )
        })
        .unwrap_or_else(|| "Personal".into())
}

pub fn user_folders() -> Vec<Place> {
    let home = dirs::home_dir();
    [
        ("Home", home.clone(), Icon::Home),
        ("Desktop", dirs::desktop_dir(), Icon::Desktop),
        ("Documents", dirs::document_dir(), Icon::Documents),
        ("Downloads", dirs::download_dir(), Icon::Downloads),
        ("Pictures", dirs::picture_dir(), Icon::Pictures),
        ("Music", dirs::audio_dir(), Icon::Music),
        ("Videos", dirs::video_dir(), Icon::Videos),
    ]
    .into_iter()
    .filter_map(|(name, path, icon)| {
        let path = path?;
        // A folder that is turned off in xdg-user-dirs points to the home folder.
        let is_extra_home = name != "Home" && Some(&path) == home.as_ref();
        (!is_extra_home && path.is_dir()).then(|| Place {
            name: name.into(),
            path,
            icon,
        })
    })
    .collect()
}

/// Mounted disks. Can be slow for network drives, so call it in the background.
pub fn disks() -> Vec<Disk> {
    let labels = labels();
    let mut found: HashMap<PathBuf, Disk> = HashMap::new();
    let mounted = match Disks::new_with_refreshed_list() {
        Ok(disks) => disks,
        Err(error) => {
            eprintln!("usrfm: cannot list the disks: {error}");
            return Vec::new();
        }
    };
    for disk in mounted.iter() {
        let path = disk.mount_point();
        if disk.total_space() == 0 || is_system_mount(path) {
            continue;
        }
        let device = PathBuf::from(disk.name());
        let entry = Disk {
            name: name(&device, path, &labels),
            path: path.to_path_buf(),
            total: disk.total_space(),
            free: disk.available_space(),
            removable: disk.is_removable(),
        };
        // One disk can be mounted several times (btrfs subvolumes): keep the shortest path.
        // On Windows and macOS the device is a volume label, which need not be unique.
        let key = if cfg!(target_os = "linux") {
            device
        } else {
            path.to_path_buf()
        };
        match found.get(&key) {
            Some(known) if known.path.as_os_str().len() <= path.as_os_str().len() => {}
            _ => {
                found.insert(key, entry);
            }
        }
    }
    let mut disks: Vec<_> = found.into_values().collect();
    disks.sort_by(|a, b| a.path.cmp(&b.path));
    disks
}

/// Mounts that belong to the system or to programs, like the ones Flatpak makes for an update.
fn is_system_mount(path: &Path) -> bool {
    if !cfg!(unix) || path.starts_with("/run/media") {
        return false;
    }
    let places = [
        "/boot", "/efi", "/dev", "/proc", "/sys", "/run", "/tmp", "/var", "/snap", "/usr", "/etc",
        "/System", "/private",
    ];
    places.iter().any(|place| path.starts_with(place))
}

fn name(device: &Path, path: &Path, labels: &HashMap<PathBuf, String>) -> String {
    let label = if cfg!(target_os = "linux") {
        labels.get(device).cloned()
    } else {
        Some(device.to_string_lossy().into_owned())
    };
    label
        .filter(|label| !label.trim().is_empty())
        .or_else(|| Some(path.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "System".into())
}

/// Disk labels by device. Linux only, empty elsewhere.
fn labels() -> HashMap<PathBuf, String> {
    let Ok(links) = std::fs::read_dir("/dev/disk/by-label") else {
        return HashMap::new();
    };
    links
        .flatten()
        .filter_map(|link| {
            let device = link.path().canonicalize().ok()?;
            Some((device, unescape(&link.file_name().to_string_lossy())))
        })
        .collect()
}

/// udev writes special characters as `\x20`.
fn unescape(label: &str) -> String {
    let mut bytes = Vec::with_capacity(label.len());
    let mut rest = label.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let code = rest
            .strip_prefix(b"\\x")
            .and_then(|hex| std::str::from_utf8(hex.get(..2)?).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = code {
            bytes.push(byte);
            rest = &rest[4..];
        } else {
            bytes.push(first);
            rest = tail;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_labels() {
        assert_eq!(unescape("WD\\x20Black"), "WD Black");
        assert_eq!(unescape("Gr\\xc3\\xb6\\xc3\\x9fe"), "Größe");
        assert_eq!(unescape("a\\xzz"), "a\\xzz");
        assert_eq!(unescape("end\\x2"), "end\\x2");
    }

    #[test]
    #[cfg(unix)]
    fn leaves_out_mounts_of_programs() {
        let is_system = |path: &str| is_system_mount(Path::new(path));
        assert!(is_system("/var/tmp/flatpak-cache-X/org.gnome.Platform-Y"));
        assert!(is_system("/run/user/1000/doc") && is_system("/boot/efi"));
        assert!(!is_system("/") && !is_system("/run/media/me/stick"));
        assert!(!is_system("/mnt/data") && !is_system("/home") && !is_system("/Volumes/Stick"));
    }

    #[test]
    fn names_disks() {
        let labels = HashMap::from([(PathBuf::from("/dev/sda1"), "Data".to_string())]);
        if cfg!(target_os = "linux") {
            assert_eq!(
                name(Path::new("/dev/sda1"), Path::new("/mnt/x"), &labels),
                "Data"
            );
            assert_eq!(
                name(Path::new("/dev/sdb1"), Path::new("/mnt/x"), &labels),
                "x"
            );
            assert_eq!(
                name(Path::new("/dev/sdb1"), Path::new("/"), &labels),
                "System"
            );
        }
    }

    #[test]
    fn fill_is_a_fraction() {
        let mut disk = Disk {
            name: String::new(),
            path: PathBuf::new(),
            total: 200,
            free: 50,
            removable: false,
        };
        assert_eq!(disk.fill(), 0.75);
        disk.total = 0;
        assert_eq!(disk.fill(), 0.);
    }
}

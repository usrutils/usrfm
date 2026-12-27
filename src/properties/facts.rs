// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What one file, folder or link says about itself, without looking inside.

use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    File,
    Folder,
    Link,
    /// Pipes, devices and so on. Opening one could wait forever.
    Special(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// As it is written in the link.
    pub target: PathBuf,
    /// Where it ends. None: there is nothing.
    pub resolved: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Unix {
    pub mode: u32,
    pub owner_id: u32,
    pub group_id: u32,
    /// None: the system has no name for the number.
    pub owner: Option<String>,
    pub group: Option<String>,
    pub inode: u64,
    pub links: u64,
    pub device: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub path: PathBuf,
    pub name: String,
    pub class: Class,
    /// The type in words.
    pub kind: String,
    /// In lower case. None for folders.
    pub extension: Option<String>,
    pub link: Option<Link>,
    /// For a folder this is not its content.
    pub size: u64,
    /// None where the system does not say.
    pub on_disk: Option<u64>,
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    pub opened: Option<SystemTime>,
    /// When rights, name or owner changed last.
    pub changed: Option<SystemTime>,
    pub read_only: bool,
    pub hidden: bool,
    pub unix: Option<Unix>,
}

/// User and group names by number.
#[derive(Default)]
pub struct Names {
    users: HashMap<u32, String>,
    groups: HashMap<u32, String>,
}

impl Names {
    pub fn load() -> Self {
        #[cfg(unix)]
        {
            let users = sysinfo::Users::new_with_refreshed_list().ok();
            let groups = sysinfo::Groups::new_with_refreshed_list().ok();
            Self {
                users: users
                    .iter()
                    .flat_map(|users| users.iter())
                    .map(|user| (**user.id(), user.name().to_string()))
                    .collect(),
                groups: groups
                    .iter()
                    .flat_map(|groups| groups.iter())
                    .map(|group| (**group.id(), group.name().to_string()))
                    .collect(),
            }
        }
        #[cfg(not(unix))]
        Self::default()
    }
}

impl Facts {
    /// Describes a link itself, not what it points to.
    pub fn read(path: &Path, names: &Names) -> io::Result<Self> {
        let data = fs::symlink_metadata(path)?;
        let class = class(&data);
        let name = path.file_name().unwrap_or(path.as_os_str());
        let link = (class == Class::Link)
            .then(|| fs::read_link(path).ok())
            .flatten()
            .map(|target| Link {
                target,
                resolved: crate::paths::real(path).ok(),
            });
        let extension = path
            .extension()
            .filter(|_| class != Class::Folder)
            .map(|extension| extension.to_string_lossy().to_lowercase());
        let kind = match (class, &link) {
            (Class::File, _) => crate::kinds::kind(Path::new(name), false),
            (Class::Folder, _) if path.parent().is_none() => "Disk".into(),
            (Class::Folder, _) => "Folder".into(),
            (Class::Special(kind), _) => kind.into(),
            (Class::Link, Some(link)) => match &link.resolved {
                Some(path) if path.is_dir() => "Link to a folder".into(),
                Some(_) => "Link to a file".into(),
                None => "Broken link".into(),
            },
            (Class::Link, None) => "Link".into(),
        };
        Ok(Self {
            name: name.to_string_lossy().into_owned(),
            path: path.to_path_buf(),
            class,
            kind,
            extension,
            link,
            size: data.len(),
            on_disk: on_disk(&data),
            created: data.created().ok(),
            modified: data.modified().ok(),
            opened: data.accessed().ok(),
            changed: changed(&data),
            read_only: class != Class::Link && data.permissions().readonly(),
            hidden: is_hidden(path, &data),
            unix: unix(&data, names),
        })
    }

    /// Whether the content may be different. Opening a file changes only `opened`.
    pub fn is_same_version(&self, other: &Self) -> bool {
        let version = |facts: &Self| (facts.class, facts.size, facts.modified, facts.changed);
        version(self) == version(other)
    }

    pub fn location(&self) -> Option<&Path> {
        self.path.parent()
    }

    pub fn mode(&self) -> Option<u32> {
        self.unix.as_ref().map(|unix| unix.mode & 0o7777)
    }
}

impl Unix {
    pub fn owner_text(&self) -> String {
        named(self.owner.as_deref(), self.owner_id)
    }

    pub fn group_text(&self) -> String {
        named(self.group.as_deref(), self.group_id)
    }

    /// As `ls -l` writes it for devices.
    pub fn device_text(&self) -> String {
        if cfg!(target_os = "linux") {
            let major = (self.device >> 8 & 0xfff) | (self.device >> 32 & !0xfff);
            let minor = (self.device & 0xff) | (self.device >> 12 & 0xffff_ff00);
            format!("{major}:{minor}")
        } else {
            self.device.to_string()
        }
    }
}

fn named(name: Option<&str>, id: u32) -> String {
    match name {
        Some(name) => format!("{name} ({id})"),
        None => id.to_string(),
    }
}

fn class(data: &Metadata) -> Class {
    let kind = data.file_type();
    if kind.is_symlink() {
        return Class::Link;
    }
    if kind.is_dir() {
        return Class::Folder;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if kind.is_fifo() {
            return Class::Special("Pipe");
        }
        if kind.is_socket() {
            return Class::Special("Socket");
        }
        if kind.is_block_device() || kind.is_char_device() {
            return Class::Special("Device");
        }
    }
    Class::File
}

fn is_hidden(path: &Path, data: &Metadata) -> bool {
    #[cfg(windows)]
    {
        const HIDDEN: u32 = 2;
        if std::os::windows::fs::MetadataExt::file_attributes(data) & HIDDEN != 0 {
            return true;
        }
    }
    let _ = data;
    path.file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

#[cfg(unix)]
pub fn on_disk(data: &Metadata) -> Option<u64> {
    // Always in units of 512 bytes, no matter what the disk uses.
    Some(std::os::unix::fs::MetadataExt::blocks(data) * 512)
}

#[cfg(not(unix))]
pub fn on_disk(_: &Metadata) -> Option<u64> {
    None
}

#[cfg(unix)]
fn changed(data: &Metadata) -> Option<SystemTime> {
    use std::os::unix::fs::MetadataExt;
    use std::time::{Duration, UNIX_EPOCH};
    let part = Duration::from_nanos(data.ctime_nsec().try_into().ok()?);
    let whole = Duration::from_secs(data.ctime().unsigned_abs());
    let second = if data.ctime() < 0 {
        UNIX_EPOCH.checked_sub(whole)
    } else {
        UNIX_EPOCH.checked_add(whole)
    };
    second?.checked_add(part)
}

#[cfg(not(unix))]
fn changed(_: &Metadata) -> Option<SystemTime> {
    None
}

#[cfg(unix)]
fn unix(data: &Metadata, names: &Names) -> Option<Unix> {
    use std::os::unix::fs::MetadataExt;
    Some(Unix {
        mode: data.mode(),
        owner_id: data.uid(),
        group_id: data.gid(),
        owner: names.users.get(&data.uid()).cloned(),
        group: names.groups.get(&data.gid()).cloned(),
        inode: data.ino(),
        links: data.nlink(),
        device: data.dev(),
    })
}

#[cfg(not(unix))]
fn unix(_: &Metadata, names: &Names) -> Option<Unix> {
    let _ = (&names.users, &names.groups);
    None
}

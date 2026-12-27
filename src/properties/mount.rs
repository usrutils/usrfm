// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The file system that holds a file.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub point: PathBuf,
    pub device: String,
    pub file_system: String,
    pub read_only: bool,
    /// All and free bytes.
    pub space: Option<(u64, u64)>,
}

impl Mount {
    pub fn used(&self) -> Option<u64> {
        self.space.map(|(total, free)| total.saturating_sub(free))
    }
}

/// Can be slow, so call it in the background.
pub fn find(path: &Path) -> Option<Mount> {
    // A link lies where its own folder is, not where it points to.
    let real = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => crate::paths::real(parent).ok()?.join(name),
        _ => path.to_path_buf(),
    };
    let disks = sysinfo::Disks::new_with_refreshed_list().ok();
    let disks: Vec<_> = disks.iter().flat_map(|disks| disks.iter()).collect();
    #[cfg(target_os = "linux")]
    {
        let mounts = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
        let mut mount = from_mountinfo(&mounts, &real)?;
        let disk = disks.iter().find(|disk| disk.mount_point() == mount.point);
        mount.space = disk
            .map(|disk| (disk.total_space(), disk.available_space()))
            .filter(|(total, _)| *total > 0);
        Some(mount)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let disk = disks
            .iter()
            .filter(|disk| real.starts_with(disk.mount_point()))
            .max_by_key(|disk| disk.mount_point().as_os_str().len())?;
        Some(Mount {
            point: disk.mount_point().to_path_buf(),
            device: disk.name().to_string_lossy().into_owned(),
            file_system: disk.file_system().to_string_lossy().into_owned(),
            read_only: disk.is_read_only(),
            space: Some((disk.total_space(), disk.available_space())),
        })
    }
}

/// The deepest mount above the path. Of two at the same place, the later one covers the other.
#[cfg(target_os = "linux")]
fn from_mountinfo(text: &str, path: &Path) -> Option<Mount> {
    let mounts = text.lines().filter_map(|line| {
        let (left, right) = line.split_once(" - ")?;
        let mut left = left.split(' ').skip(4);
        let (point, options) = (left.next()?, left.next()?);
        let mut right = right.split(' ');
        let (file_system, device) = (right.next()?, right.next()?);
        Some(Mount {
            point: unescape(point),
            device: unescape(device).to_string_lossy().into_owned(),
            file_system: file_system.into(),
            read_only: options.split(',').any(|option| option == "ro"),
            space: None,
        })
    });
    mounts
        .filter(|mount| path.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())
}

/// The kernel writes a space as `\040`.
#[cfg(target_os = "linux")]
fn unescape(text: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let code = text
            .get(at + 1..at + 4)
            .filter(|_| bytes[at] == b'\\')
            .and_then(|code| u8::from_str_radix(code, 8).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 4 } else { 1 };
    }
    std::ffi::OsString::from_vec(out).into()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn finds_the_deepest_mount() {
        let text = "\
22 1 0:20 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,ssd
30 22 8:1 / /mnt/my\\040disk ro,noatime shared:2 - ext4 /dev/sda1 rw
31 22 0:40 / /mnt/net rw - autofs systemd-1 rw
32 31 0:41 / /mnt/net rw - nfs4 server:/share rw
";
        let find = |path: &str| from_mountinfo(text, Path::new(path)).unwrap();
        let disk = find("/mnt/my disk/a/b");
        assert_eq!(disk.point, Path::new("/mnt/my disk"));
        assert_eq!((&*disk.file_system, disk.read_only), ("ext4", true));
        assert_eq!(find("/mnt/my diskette").device, "/dev/nvme0n1p2");
        assert_eq!(find("/mnt/net/x").device, "server:/share");
        assert_eq!(find("/").file_system, "btrfs");
    }

    #[test]
    fn finds_a_real_mount() {
        let mount = super::find(&std::env::temp_dir()).unwrap();
        assert!(std::env::temp_dir().starts_with(&mount.point));
        assert_eq!(super::find(Path::new("/no/such/folder/file")), None);
    }
}

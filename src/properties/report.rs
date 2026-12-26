// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Everything the window knows, and how it is written as JSON.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::Timestamp;
use serde_json::{Map, Value, json};

use super::checksum::{Sums, hex};
use super::content::Content;
use super::count::Counted;
use super::facts::{Class, Facts};
use super::mount::Mount;
use crate::format;

/// Changes when a key gets another meaning.
const VERSION: u32 = 1;
/// Most file systems allow 255 bytes for a name.
const MAX_NAME: usize = 200;

/// Which program opens the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Program {
    /// Chosen in usrfm for this extension, with its name.
    pub own: Option<(String, Vec<String>)>,
    /// The one of the system, if its name is known.
    pub system: Option<String>,
}

/// Parts that are not read yet are missing.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub items: Vec<Facts>,
    pub counted: Option<Counted>,
    pub content: Option<Result<Content, String>>,
    pub mount: Option<Mount>,
    /// By the name of the file.
    pub mime: Option<String>,
    pub attributes: Vec<(String, String)>,
    pub sums: Option<Sums>,
    pub program: Option<Program>,
}

impl Report {
    /// The item, when there is only one.
    pub fn single(&self) -> Option<&Facts> {
        match &self.items[..] {
            [item] => Some(item),
            _ => None,
        }
    }

    /// A value that all items have. None when they differ.
    pub fn common<T: PartialEq>(&self, value: impl Fn(&Facts) -> T) -> Option<T> {
        let mut values = self.items.iter().map(value);
        let first = values.next()?;
        values.all(|other| other == first).then_some(first)
    }

    pub fn mime_type(&self) -> Option<String> {
        let item = self.single()?;
        match item.class {
            Class::Folder => return Some("inode/directory".into()),
            Class::Link => return Some("inode/symlink".into()),
            Class::Special(_) => return None,
            Class::File => {}
        }
        let content = self
            .content
            .as_ref()
            .and_then(|content| content.as_ref().ok());
        self.mime
            .clone()
            .or_else(|| Some(content?.found?.mime.into()))
            .or_else(|| content?.text.as_ref().map(|_| "text/plain".into()))
    }

    pub fn json(&self) -> Value {
        let mut all = Map::new();
        all.insert("format_version".into(), json!(VERSION));
        all.insert(
            "exported_at".into(),
            json!(rfc3339(Some(SystemTime::now()))),
        );
        match self.single() {
            Some(item) => {
                all.append(&mut facts(item));
                self.add_details(item, &mut all);
            }
            None => {
                all.insert("item_count".into(), json!(self.items.len()));
                all.insert("common".into(), self.common_values());
                let items = self.items.iter().map(|item| Value::Object(facts(item)));
                all.insert("items".into(), items.collect());
            }
        }
        if let Some(counted) = &self.counted {
            all.insert(
                "contents".into(),
                json!({
                    "files": counted.files,
                    "folders": counted.folders,
                    "size_bytes": counted.size,
                    "size": format::size(counted.size),
                    "size_on_disk_bytes": on_disk(counted.on_disk),
                    "unreadable_folders": counted.locked,
                    // False when the numbers were still growing.
                    "is_complete": counted.is_done,
                }),
            );
        }
        if let Some(mount) = &self.mount {
            all.insert(
                "disk".into(),
                json!({
                    "mount_point": text(&mount.point),
                    "device": mount.device,
                    "file_system": mount.file_system,
                    "is_read_only": mount.read_only,
                    "total_bytes": mount.space.map(|(total, _)| total),
                    "free_bytes": mount.space.map(|(_, free)| free),
                    "used_bytes": mount.used(),
                }),
            );
        }
        Value::Object(all)
    }

    fn add_details(&self, item: &Facts, all: &mut Map<String, Value>) {
        all.insert("mime_type".into(), json!(self.mime_type()));
        let attributes: Map<_, _> = self
            .attributes
            .iter()
            .map(|(name, value)| (name.clone(), json!(value)))
            .collect();
        all.insert("extended_attributes".into(), attributes.into());
        if let Some(program) = &self.program {
            let own = program.own.as_ref();
            all.insert(
                "opens_with".into(),
                json!({
                    "program": own.map(|(name, _)| name).or(program.system.as_ref()),
                    "command": own.map(|(_, command)| command),
                    "is_system_default": own.is_none(),
                }),
            );
        }
        match &self.content {
            Some(Ok(content)) => add_content(content, item, all),
            Some(Err(error)) => {
                all.insert("content_error".into(), json!(error));
            }
            None => {}
        }
        if let Some(sums) = &self.sums {
            all.insert(
                "checksums".into(),
                json!({
                    "sha256": sums.sha256,
                    "blake3": sums.blake3,
                    "sha1": sums.sha1,
                    "md5": sums.md5,
                    "crc32": sums.crc32,
                }),
            );
        }
    }

    fn common_values(&self) -> Value {
        let mut common = Map::new();
        let mut different = Vec::new();
        // The same keys as for a single item.
        let all: Vec<_> = self.items.iter().map(facts).collect();
        for key in [
            "type",
            "extension",
            "location",
            "size_bytes",
            "modified",
            "is_read_only",
            "is_hidden",
            "permissions",
        ] {
            let mut values = all.iter().map(|item| item.get(key));
            let first = values.next().flatten();
            if values.all(|other| other == first) {
                common.insert(key.into(), first.cloned().unwrap_or_default());
            } else {
                different.push(key);
            }
        }
        common.insert("different".into(), json!(different));
        common.into()
    }
}

fn facts(item: &Facts) -> Map<String, Value> {
    let class = match item.class {
        Class::File => "file",
        Class::Folder => "folder",
        Class::Link => "link",
        Class::Special(_) => "special",
    };
    let mut all = json!({
        "name": item.name,
        "path": text(&item.path),
        "location": item.location().map(text),
        "kind": class,
        "type": item.kind,
        "extension": item.extension,
        "created": rfc3339(item.created),
        "modified": rfc3339(item.modified),
        "opened": rfc3339(item.opened),
        "changed": rfc3339(item.changed),
        "is_read_only": item.read_only,
        "is_hidden": item.hidden,
    });
    // For folders, `contents` has the real numbers.
    if item.class != Class::Folder {
        all["size_bytes"] = json!(item.size);
        all["size"] = json!(format::size(item.size));
        all["size_on_disk_bytes"] = json!(item.on_disk);
    }
    if item.path.to_str().is_none() {
        // `path` has replacement characters then.
        all["path_bytes_hex"] = json!(hex(item.path.as_os_str().as_encoded_bytes()));
    }
    if let Some(link) = &item.link {
        all["link"] = json!({
            "target": text(&link.target),
            "resolved": link.resolved.as_deref().map(text),
            "target_exists": link.resolved.is_some(),
        });
    }
    if let Some(unix) = &item.unix {
        let has = |bit: u32| unix.mode & bit != 0;
        all["permissions"] = json!({
            "mode": unix.mode & 0o7777,
            "octal": octal(unix.mode),
            "text": format::permissions(unix.mode),
            "owner": unix.owner,
            "owner_id": unix.owner_id,
            "group": unix.group,
            "group_id": unix.group_id,
            "set_user_id": has(0o4000),
            "set_group_id": has(0o2000),
            "sticky": has(0o1000),
        });
        all["inode"] = json!(unix.inode);
        all["hard_links"] = json!(unix.links);
        all["device_number"] = json!(unix.device_text());
    }
    match all {
        Value::Object(all) => all,
        _ => Map::new(),
    }
}

fn add_content(content: &Content, item: &Facts, all: &mut Map<String, Value>) {
    let found = content.found;
    all.insert(
        "signature".into(),
        json!({
            "first_bytes_hex": hex(&content.head),
            "type": found.map(|found| found.name),
            "mime_type": found.map(|found| found.mime),
            "offset": found.map(|found| found.parts[0].0),
            "is_empty": item.size == 0 && content.head.is_empty(),
            "fits_name": content.mismatch.is_none(),
            "note": content.mismatch,
        }),
    );
    if let Some(image) = &content.image {
        all.insert(
            "image".into(),
            json!({
                "width": image.width,
                "height": image.height,
                "format": image.format,
                "color": image.color,
                "bits_per_channel": image.bits,
            }),
        );
    }
    if let Some(text) = &content.text {
        all.insert(
            "text".into(),
            json!({
                "lines": text.lines,
                "encoding": text.encoding,
                "line_endings": text.endings,
                "is_first_megabyte_only": text.is_cut,
            }),
        );
    }
}

/// Other systems do not say how much room files take.
fn on_disk(size: u64) -> Option<u64> {
    cfg!(unix).then_some(size)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `755`, or `2755` with special rights.
pub fn octal(mode: u32) -> String {
    format!("{:03o}", mode & 0o7777)
}

fn rfc3339(time: Option<SystemTime>) -> Option<String> {
    Timestamp::try_from(time?).ok().map(|time| time.to_string())
}

/// What the exported file is called, without the end.
pub fn file_stem(items: &[Facts]) -> String {
    let mut name = match items {
        [item] if item.path.file_name().is_some() => item.name.clone(),
        [_] => "disk".into(),
        items => format!("{} items", items.len()),
    };
    while name.len() > MAX_NAME {
        name.pop();
    }
    name
}

/// Writes `<stem>.properties.json` into the folder, with a number when the name is taken.
pub fn save(dir: &Path, stem: &str, text: &str) -> io::Result<PathBuf> {
    for number in 1.. {
        let name = match number {
            1 => format!("{stem}.properties.json"),
            number => format!("{stem} ({number}).properties.json"),
        };
        let path = dir.join(name);
        // Fails for a file that is already there, so nothing is ever replaced.
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        if let Err(error) = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
        {
            // Half a file is of no use.
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
    unreachable!("there is always another number")
}

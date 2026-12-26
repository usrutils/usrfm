// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Icon packs of the user: finds out the format and reads the icons.
//! `docs/icon-packs.md` describes the formats.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use toml_edit::{DocumentMut, Item, TableLike};

use super::drawing::{Drawing, wrap_png};
use super::{Icon, iconify, linux};
use crate::settings::IconColors;

const MAX_SVG: u64 = 256 * 1024;
const MAX_PNG: u64 = 1024 * 1024;
const MAX_TEXT: u64 = 1024 * 1024;
/// Entries for file extensions and names in one pack.
const MAX_OWN: usize = 5000;
const MAX_PROBLEMS: usize = 30;

pub const FOLDER: &str = "Folder of SVG files";
pub const PACK_TOML: &str = "Icon pack with pack.toml";
pub const ICONIFY: &str = "Iconify set";
pub const LINUX: &str = "Linux icon theme";

/// Which file names count as which icon, best first.
pub static NAMES: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/icons/names.json")).expect("valid names")
});

/// What there is to say about a pack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub author: Option<String>,
    pub license: Option<String>,
    /// Starts with http:// or https://.
    pub url: Option<String>,
    /// In words, to be shown.
    pub format: &'static str,
    /// How many of usrfm's own icons the pack has.
    pub found: usize,
    /// usrfm's names of the others. They are taken from Phosphor.
    pub missing: Vec<&'static str>,
    /// Icons for file extensions and for names of files or folders.
    pub own: usize,
    /// Things to fix in the pack. The rest of it works.
    pub problems: Vec<String>,
    /// Empty when there is nothing to choose.
    pub styles: Vec<String>,
    /// The one that is used. Empty when there are none.
    pub style: String,
}

/// A pack as it was read, before the settings are applied. All icons are SVG text.
#[derive(Debug, Default)]
pub struct Loaded {
    pub info: Info,
    /// What the pack wants when the user has not decided.
    pub colors: Option<IconColors>,
    pub icons: HashMap<Icon, Arc<str>>,
    /// Lower case, without the first dot.
    pub extensions: HashMap<String, Arc<str>>,
    pub names: HashMap<String, Arc<str>>,
}

impl Loaded {
    pub fn problem(&mut self, text: impl Into<String>) {
        let problems = &mut self.info.problems;
        match problems.len() {
            len if len < MAX_PROBLEMS => problems.push(text.into()),
            MAX_PROBLEMS => problems.push("There are more problems.".into()),
            _ => {}
        }
    }

    /// Throws away icons that cannot be drawn and counts the rest.
    fn finish(mut self, path: &Path) -> Result<Self, String> {
        for &icon in Icon::ALL {
            let Some(text) = self.icons.get(&icon) else {
                continue;
            };
            if let Err(error) = Drawing::new(text, IconColors::Auto) {
                self.icons.remove(&icon);
                self.problem(format!("The icon “{}” is broken: {error}.", icon.name()));
            }
        }
        let info = &mut self.info;
        info.found = self.icons.len();
        info.own = self.extensions.len() + self.names.len();
        info.missing = Icon::ALL
            .iter()
            .filter(|icon| !self.icons.contains_key(icon))
            .map(|icon| icon.name())
            .collect();
        if info.found + info.own > 0 {
            return Ok(self);
        }
        let mut message = format!(
            "No known icons in {}. usrfm looks for names like “folder” and “home”.",
            path.display()
        );
        if let Some(problem) = self.info.problems.first() {
            message += &format!(" {problem}");
        }
        Err(message)
    }
}

/// Reads the pack to tell what it is, without using it.
#[cfg(test)]
pub fn check_pack(path: &Path) -> Result<Info, String> {
    Ok(read(path, "")?.info)
}

/// Like `read`, but quick when it is asked again soon. Moving a slider does that.
pub fn load(path: &Path, style: &str) -> Result<Arc<Loaded>, String> {
    struct Last {
        path: PathBuf,
        style: String,
        used: Instant,
        pack: Arc<Loaded>,
    }
    const KEEP: Duration = Duration::from_secs(3);
    static LAST: Mutex<Option<Last>> = Mutex::new(None);

    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(last) = last.as_mut()
        && last.path == path
        && last.style == style
        && last.used.elapsed() < KEEP
    {
        last.used = Instant::now();
        return Ok(last.pack.clone());
    }
    let pack = Arc::new(read(path, style)?);
    *last = Some(Last {
        path: path.into(),
        style: style.into(),
        used: Instant::now(),
        pack: pack.clone(),
    });
    Ok(pack)
}

pub fn read(path: &Path, style: &str) -> Result<Loaded, String> {
    let is_file = fs::metadata(path)
        .map_err(|_| format!("The icon pack {} does not exist.", path.display()))?
        .is_file();
    let name = path.file_name().and_then(OsStr::to_str);
    let dir = match name {
        _ if !is_file => path,
        // Somebody chose the main file instead of its folder.
        Some("pack.toml" | "index.theme") => path.parent().unwrap_or(path),
        Some(name) if name.to_lowercase().ends_with(".json") => {
            return iconify::read(path, style)?.finish(path);
        }
        _ => {
            return Err(format!(
                "{} is not an icon pack. Choose a folder or an Iconify JSON file.",
                path.display()
            ));
        }
    };
    let has = |name: &str| dir.join(name).is_file();
    let pack = if has("pack.toml") {
        read_toml(dir, style)
    } else if has("index.theme") {
        linux::read(dir)
    } else if has("icons.json") {
        iconify::read(&dir.join("icons.json"), style)
    } else {
        read_folder(dir)
    };
    pack?.finish(dir)
}

/// A folder that files may not leave, also not through links.
struct Folder(PathBuf);

impl Folder {
    fn new(dir: &Path) -> Result<Self, String> {
        dir.canonicalize()
            .map(Self)
            .map_err(|error| format!("Cannot open {}: {error}.", dir.display()))
    }

    /// `Ok(None)`: there is no such file.
    fn read(&self, file: &Path) -> Result<Option<Arc<str>>, String> {
        let is_inside = file
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        let outside = || format!("{} is outside of the pack.", file.display());
        if !is_inside {
            return Err(outside());
        }
        let Ok(path) = self.0.join(file).canonicalize() else {
            return Ok(None);
        };
        if !path.starts_with(&self.0) {
            return Err(outside());
        }
        read_icon(&path)
            .map(Some)
            .map_err(|error| format!("{} cannot be used: {error}.", file.display()))
    }
}

/// Reads an SVG or PNG file as SVG text.
pub fn read_icon(path: &Path) -> Result<Arc<str>, String> {
    let is_png = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
    if is_png {
        return Ok(wrap_png(&read_limited(path, MAX_PNG)?)?.into());
    }
    let text = String::from_utf8(read_limited(path, MAX_SVG)?)
        .map_err(|_| "it is not an SVG file".to_string())?;
    if !text.contains("<svg") {
        return Err("it is not an SVG file".into());
    }
    Ok(text.into())
}

pub fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let too_large = || match limit / 1024 {
        kb if kb >= 1024 => format!("it is larger than {} MB", kb / 1024),
        kb => format!("it is larger than {kb} kB"),
    };
    let meta = fs::metadata(path).map_err(|error| error.to_string())?;
    // Opening a pipe could wait forever.
    if !meta.is_file() {
        return Err("it is not a file".into());
    }
    if meta.len() > limit {
        return Err(too_large());
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut data))
        .map_err(|error| error.to_string())?;
    if data.len() as u64 > limit {
        return Err(too_large());
    }
    Ok(data)
}

/// Text from a pack that is shown in one line.
pub fn line(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub fn web(url: &str) -> Option<String> {
    let is_web = url.starts_with("https://") || url.starts_with("http://");
    line(url).filter(|_| is_web)
}

pub fn folder_name(dir: &Path) -> String {
    let name = dir.file_name().unwrap_or(dir.as_os_str());
    line(&name.to_string_lossy()).unwrap_or_default()
}

fn read_folder(dir: &Path) -> Result<Loaded, String> {
    let mut pack = Loaded::default();
    pack.info.name = folder_name(dir);
    pack.info.format = FOLDER;
    let folder = Folder::new(dir)?;
    find_by_names(&mut pack, &[PathBuf::new()], &folder);
    Ok(pack)
}

/// Fills in the icons that the pack does not have yet.
fn find_by_names(pack: &mut Loaded, dirs: &[PathBuf], folder: &Folder) {
    for &icon in Icon::ALL {
        if pack.icons.contains_key(&icon) {
            continue;
        }
        let names = std::iter::once(icon.name()).chain(NAMES[icon.name()].iter().map(|n| &**n));
        let files = dirs.iter().flat_map(|dir| {
            names
                .clone()
                .map(move |name| dir.join(format!("{name}.svg")))
        });
        for file in files {
            match folder.read(&file) {
                Ok(Some(text)) => {
                    pack.icons.insert(icon, text);
                    break;
                }
                Ok(None) => {}
                Err(problem) => {
                    // Several icons can look for the same file.
                    if !pack.info.problems.contains(&problem) {
                        pack.problem(problem);
                    }
                }
            }
        }
    }
}

fn read_toml(dir: &Path, style: &str) -> Result<Loaded, String> {
    let text = read_limited(&dir.join("pack.toml"), MAX_TEXT)
        .and_then(|data| String::from_utf8(data).map_err(|_| "it is not UTF-8 text".into()))
        .map_err(|error| format!("Cannot read pack.toml: {error}."))?;
    let toml: DocumentMut = text
        .parse()
        .map_err(|error| format!("pack.toml has a mistake:\n{error}"))?;
    let folder = Folder::new(dir)?;
    let mut pack = Loaded::default();
    pack.info.name = folder_name(dir);
    pack.info.format = PACK_TOML;

    let mut styles: Vec<(String, PathBuf)> = Vec::new();
    for (key, item) in toml.iter() {
        match key {
            "name" | "author" | "license" | "url" => {
                let Some(text) = item.as_str() else {
                    pack.problem(format!("“{key}” must be text in quotes."));
                    continue;
                };
                let info = &mut pack.info;
                match key {
                    "name" => info.name = line(text).unwrap_or(std::mem::take(&mut info.name)),
                    "author" => info.author = line(text),
                    "license" => info.license = line(text),
                    _ => {
                        info.url = web(text);
                        if info.url.is_none() {
                            pack.problem("“url” must start with https://.");
                        }
                    }
                }
            }
            "colors" => match item.as_str() {
                Some("theme") => pack.colors = Some(IconColors::Theme),
                Some("original") => pack.colors = Some(IconColors::Original),
                _ => pack.problem("“colors” must be \"theme\" or \"original\"."),
            },
            "styles" => styles = read_styles(item, &folder, &mut pack),
            "icons" | "extensions" | "names" => {
                if item.as_table_like().is_none() {
                    pack.problem(format!("“{key}” must be a table: [{key}]"));
                }
            }
            _ => pack.problem(format!("“{}” is not known in pack.toml.", short(key))),
        }
    }

    // Files are looked for in the folder of the style, then in the pack itself.
    let chosen = styles
        .iter()
        .find(|(name, _)| name == style)
        .or(styles.first());
    let mut dirs: Vec<PathBuf> = chosen.iter().map(|(_, dir)| dir.clone()).collect();
    dirs.push(PathBuf::new());
    pack.info.style = chosen.map(|(name, _)| name.clone()).unwrap_or_default();
    pack.info.styles = styles.iter().map(|(name, _)| name.clone()).collect();

    // Many extensions often share one file.
    let mut files: HashMap<String, Option<Arc<str>>> = HashMap::new();
    let mut entries = |key: &str, pack: &mut Loaded| -> Vec<(String, Arc<str>)> {
        let Some(table) = toml.get(key).and_then(Item::as_table_like) else {
            return Vec::new();
        };
        if table.len() > MAX_OWN {
            pack.problem(format!("[{key}] has more than {MAX_OWN} entries."));
        }
        let mut found = Vec::new();
        for (name, item) in table.iter().take(MAX_OWN) {
            let Some(file) = item.as_str() else {
                pack.problem(format!(
                    "[{key}] {}: the file must be text in quotes.",
                    short(name)
                ));
                continue;
            };
            if !files.contains_key(file) {
                let text = read_listed(file, &dirs, &folder);
                let text = text.map_err(|problem| pack.problem(format!("[{key}] {problem}")));
                files.insert(file.to_string(), text.ok());
            }
            if let Some(text) = &files[file] {
                found.push((name.to_string(), text.clone()));
            }
        }
        found
    };

    for (name, text) in entries("icons", &mut pack) {
        match Icon::ALL.iter().find(|icon| icon.name() == name) {
            Some(&icon) => {
                pack.icons.insert(icon, text);
            }
            None => pack.problem(format!(
                "[icons] “{}” is not an icon of usrfm.",
                short(&name)
            )),
        }
    }
    pack.extensions = entries("extensions", &mut pack)
        .into_iter()
        .map(|(name, text)| (name.trim_start_matches('.').to_lowercase(), text))
        .collect();
    pack.names = entries("names", &mut pack).into_iter().collect();
    find_by_names(&mut pack, &dirs, &folder);
    Ok(pack)
}

/// A file that `pack.toml` names, so it has to be there and has to work.
fn read_listed(file: &str, dirs: &[PathBuf], folder: &Folder) -> Result<Arc<str>, String> {
    let is_icon = Path::new(file)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("png"));
    if !is_icon {
        return Err(format!("{} is not an SVG or PNG file.", short(file)));
    }
    for dir in dirs {
        if let Some(text) = folder.read(&dir.join(file))? {
            Drawing::new(&text, IconColors::Auto)
                .map_err(|error| format!("{} cannot be used: {error}.", short(file)))?;
            return Ok(text);
        }
    }
    Err(format!("{} is missing.", short(file)))
}

fn read_styles(item: &Item, folder: &Folder, pack: &mut Loaded) -> Vec<(String, PathBuf)> {
    let tables: Vec<&dyn TableLike> = match (item.as_array_of_tables(), item.as_array()) {
        (Some(tables), _) => tables.iter().map(|table| table as _).collect(),
        (_, Some(array)) => array
            .iter()
            .filter_map(|value| Some(value.as_inline_table()? as _))
            .collect(),
        _ => {
            pack.problem("Styles must be written as [[styles]] with two brackets.");
            return Vec::new();
        }
    };
    let mut styles: Vec<(String, PathBuf)> = Vec::new();
    for table in tables.into_iter().take(50) {
        for (key, _) in table.iter() {
            if key != "name" && key != "folder" {
                pack.problem(format!("[[styles]] “{}” is not known.", short(key)));
            }
        }
        let text = |key| table.get(key).and_then(Item::as_str);
        let (Some(name), Some(dir)) = (text("name").and_then(line), text("folder")) else {
            pack.problem("[[styles]] needs a “name” and a “folder”, both in quotes.");
            continue;
        };
        let path = PathBuf::from(dir);
        let is_inside = path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        let real = folder.0.join(&path).canonicalize();
        if !is_inside || real.as_ref().is_ok_and(|real| !real.starts_with(&folder.0)) {
            pack.problem(format!("[[styles]] {} is outside of the pack.", short(dir)));
        } else if !real.is_ok_and(|real| real.is_dir()) {
            pack.problem(format!("[[styles]] The folder {} is missing.", short(dir)));
        } else if styles.iter().any(|(known, _)| *known == name) {
            pack.problem(format!("[[styles]] “{name}” is there twice."));
        } else {
            styles.push((name, path));
        }
    }
    styles
}

fn short(text: &str) -> String {
    line(text).unwrap_or_default()
}

#[cfg(test)]
#[path = "custom_tests.rs"]
pub mod tests;

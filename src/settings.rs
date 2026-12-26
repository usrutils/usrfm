// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The settings file. The settings page and hand edits use the same file.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::Deserialize;
use toml_edit::{DocumentMut, Item, Table, value};

pub const SIZE: (f32, f32) = (14., 32.);
pub const THICKNESS: (f32, f32) = (0.5, 3.);
pub const FILL: (f32, f32) = (0.05, 0.8);

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub show_hidden: bool,
    /// Remember recently opened folders.
    pub recent: bool,
    pub icons: IconSettings,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct IconSettings {
    /// File name of a bundled pack, or `custom`.
    pub pack: String,
    /// Empty: the default style of the pack.
    pub style: String,
    pub size: f32,
    /// Line thickness on a 24 px icon. None: as drawn.
    pub thickness: Option<f32>,
    /// Strength of the second tone. None: as drawn.
    pub fill: Option<f32>,
    /// Folder with SVG files, used when `pack` is `custom`.
    pub custom: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_hidden: false,
            recent: true,
            icons: IconSettings::default(),
        }
    }
}

impl Default for IconSettings {
    fn default() -> Self {
        Self {
            pack: "ph".into(),
            style: "Bold".into(),
            size: 20.,
            thickness: None,
            fill: None,
            custom: None,
        }
    }
}

/// A missing file means default settings.
pub fn load(path: &Path) -> Result<Settings, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(error) => return Err(error.to_string()),
    };
    parse(&text)
}

fn parse(text: &str) -> Result<Settings, String> {
    let mut settings: Settings =
        toml_edit::de::from_str(text).map_err(|error| error.to_string())?;
    let icons = &mut settings.icons;
    // NaN would survive clamp and break the layout.
    icons.size = if icons.size.is_nan() { 20. } else { icons.size };
    icons.size = icons.size.clamp(SIZE.0, SIZE.1);
    let limit = |value: Option<f32>, (min, max): (f32, f32)| {
        value.filter(|v| !v.is_nan()).map(|v| v.clamp(min, max))
    };
    icons.thickness = limit(icons.thickness, THICKNESS);
    icons.fill = limit(icons.fill, FILL);
    Ok(settings)
}

/// Changes only the known keys, so comments and other keys in the file stay.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    let old = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let text = update(&old, settings).map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Write through a link, so a file managed as a dotfile stays linked.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let temporary = target.with_extension("toml.new");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, &target)
}

fn update(old: &str, settings: &Settings) -> Result<String, toml_edit::TomlError> {
    let mut document: DocumentMut = old.parse()?;
    set(
        document.as_table_mut(),
        "show_hidden",
        Some(settings.show_hidden.into()),
    );
    set(
        document.as_table_mut(),
        "recent",
        Some(settings.recent.into()),
    );
    if !document.get("icons").is_some_and(Item::is_table) {
        document["icons"] = Item::Table(Table::new());
    }
    let icons = &settings.icons;
    let table = document["icons"].as_table_mut().expect("set above");
    set(table, "pack", Some(icons.pack.as_str().into()));
    set(table, "style", Some(icons.style.as_str().into()));
    set(table, "size", Some(round(icons.size).into()));
    set(table, "thickness", icons.thickness.map(|v| round(v).into()));
    set(table, "fill", icons.fill.map(|v| round(v).into()));
    let custom = icons.custom.as_ref().map(|path| path.to_string_lossy());
    set(table, "custom", custom.map(|path| path.as_ref().into()));
    Ok(document.to_string())
}

fn set(table: &mut Table, key: &str, new: Option<toml_edit::Value>) {
    let Some(mut new) = new else {
        table.remove(key);
        return;
    };
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            // Keeps a comment behind the value.
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        None => table[key] = value(new),
    }
}

/// Avoids 0.30000001192092896 in the file.
fn round(value: f32) -> f64 {
    (f64::from(value) * 100.).round() / 100.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_bold_phosphor() {
        let settings = parse("").unwrap();
        assert_eq!(settings, Settings::default());
        assert_eq!(
            (settings.icons.pack.as_str(), settings.icons.style.as_str()),
            ("ph", "Bold")
        );
    }

    #[test]
    fn keeps_comments_and_unknown_keys() {
        let old = "# mine\nshow_hidden = false # why\nfuture = 1\n\n[icons]\npack = \"ph\"\nthickness = 2.0\n";
        let mut settings = parse(old).unwrap();
        settings.show_hidden = true;
        settings.icons.pack = "lucide".into();
        settings.icons.thickness = None;
        settings.icons.fill = Some(0.3);
        let new = update(old, &settings).unwrap();
        assert!(
            new.contains("# mine\nshow_hidden = true # why\nfuture = 1"),
            "{new}"
        );
        assert!(
            new.contains("fill = 0.3\n") && !new.contains("thickness"),
            "{new}"
        );
        assert_eq!(parse(&new).unwrap(), settings);
    }

    #[test]
    fn limits_values_from_hand_edits() {
        let icons = parse("[icons]\nsize = 900\nthickness = -4\nfill = nan")
            .unwrap()
            .icons;
        assert_eq!(
            (icons.size, icons.thickness, icons.fill),
            (32., Some(0.5), None)
        );
        assert!(parse("icons = 3").is_err());
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("usrfm-settings-{}", std::process::id()));
        let path = dir.join("sub").join("settings.toml");
        assert_eq!(load(&path).unwrap(), Settings::default());
        let mut settings = Settings::default();
        settings.icons.custom = Some("/tmp/my icons".into());
        save(&path, &settings).unwrap();
        let loaded = load(&path);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(loaded.unwrap(), settings);
    }
}

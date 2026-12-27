// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The settings file. The settings page and hand edits use the same file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table};

use crate::plugins::PluginColumn;

pub const SIZE: (f32, f32) = (14., 32.);
pub const THICKNESS: (f32, f32) = (0.5, 3.);
pub const FILL: (f32, f32) = (0.05, 0.8);
pub const ROW_HEIGHT: (f32, f32) = (26., 56.);
pub const FONT_SIZE: (f32, f32) = (11., 18.);
pub const COLUMN_WIDTH: (f32, f32) = (56., 600.);
pub const PREVIEW_WIDTH: (f32, f32) = (220., 800.);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub show_hidden: bool,
    /// Remember recently opened folders.
    pub recent: bool,
    /// Add up the content of folders for the size column.
    pub folder_sizes: bool,
    /// How folders are shown.
    pub view: View,
    pub appearance: Appearance,
    pub icons: IconSettings,
    pub columns: Columns,
    /// Remember the view of each folder. `view` is for the others.
    pub view_per_folder: bool,
    /// Remember the order of each folder. The one in `columns` is for the others.
    pub sort_per_folder: bool,
    pub sizes: Sizes,
    pub types: Types,
    pub computer: Computer,
    pub sidebar: Sidebar,
    pub start: Start,
    pub open: Opening,
    pub keymap: Keymap,
    pub wormhole: Wormhole,
    pub preview: Preview,
    pub plugins: Plugins,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum View {
    #[default]
    Details,
    List,
    Grid,
    Gallery,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: ThemeChoice,
    /// `#rrggbb`. None: the usrfm green.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    pub row_height: f32,
    pub font_size: f32,
    pub animations: bool,
    pub home: HomeName,
    /// At the top left.
    #[serde(deserialize_with = "logo")]
    pub logo: Logo,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Logo {
    /// `#usrfm`
    #[default]
    Full,
    /// `#u`
    Short,
    None,
}

/// It was a switch before.
fn logo<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Logo, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Switch(bool),
        Logo(Logo),
    }
    Ok(match Value::deserialize(value)? {
        Value::Switch(true) => Logo::Full,
        Value::Switch(false) => Logo::None,
        Value::Logo(logo) => logo,
    })
}

/// What the address bar calls the home folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HomeName {
    #[default]
    Home,
    /// The name of the user.
    User,
    /// `~`
    Tilde,
    /// No short name: `/home/me`.
    Path,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IconSettings {
    /// File name of a bundled pack, or `custom`.
    pub pack: String,
    /// Empty: the default style of the pack.
    pub style: String,
    pub size: f32,
    /// Line thickness on a 24 px icon. None: as drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f32>,
    /// Strength of the second tone. None: as drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<f32>,
    pub colors: IconColors,
    /// The user's own pack, used when `pack` is `custom`: a folder or an Iconify JSON file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom: Option<PathBuf>,
    /// Other drawings for single icons, by name: the name of another icon, `pack:name`, or the
    /// path of an SVG or PNG file.
    pub single: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IconColors {
    /// Colorful icons keep their colors, single-color icons follow the theme.
    #[default]
    Auto,
    Theme,
    Original,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Column {
    #[default]
    Name,
    Size,
    Kind,
    Extension,
    Modified,
    Created,
    Opened,
    /// Number of things in a folder.
    Items,
    /// Width and height of an image.
    Dimensions,
    Owner,
    Permissions,
    /// Where a link points to.
    Target,
    Plugin(PluginColumn),
}

/// As in the file, in the order of `Column::ALL`.
const COLUMN_NAMES: [&str; 12] = [
    "name",
    "size",
    "kind",
    "extension",
    "modified",
    "created",
    "opened",
    "items",
    "dimensions",
    "owner",
    "permissions",
    "target",
];

impl From<Column> for String {
    fn from(column: Column) -> Self {
        if let Column::Plugin(column) = column {
            return column.key().into();
        }
        let ix = Column::ALL.iter().position(|known| *known == column);
        COLUMN_NAMES[ix.unwrap_or(0)].into()
    }
}

impl TryFrom<String> for Column {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        match COLUMN_NAMES.iter().position(|known| *known == name) {
            Some(ix) => Ok(Self::ALL[ix]),
            // The plugin does not have to be there.
            None if name.contains('/') => Ok(Self::Plugin(PluginColumn::new(&name))),
            None => Err(format!("unknown column `{name}`")),
        }
    }
}

impl Column {
    pub const ALL: [Self; 12] = [
        Self::Name,
        Self::Size,
        Self::Kind,
        Self::Extension,
        Self::Modified,
        Self::Created,
        Self::Opened,
        Self::Items,
        Self::Dimensions,
        Self::Owner,
        Self::Permissions,
        Self::Target,
    ];

    /// Columns that this system can fill, and those of the plugins that are on.
    pub fn available() -> impl Iterator<Item = Self> {
        let unix = |column: &Self| cfg!(unix) || !matches!(column, Self::Owner | Self::Permissions);
        let plugins = crate::plugins::columns().into_iter().map(Self::Plugin);
        Self::ALL.into_iter().filter(unix).chain(plugins)
    }
}

/// What the types of files are called.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Types {
    pub style: TypeNames,
    /// Own names by extension in lower case.
    pub names: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TypeNames {
    /// Image
    #[default]
    Simple,
    /// PNG image
    Detailed,
    /// PNG file
    Extension,
}

/// How file sizes are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sizes {
    pub units: Units,
    /// For files only. Disks always use the unit that fits.
    pub unit: Unit,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Units {
    /// 1 kB is 1000 bytes.
    #[default]
    Decimal,
    /// 1 KiB is 1024 bytes.
    Binary,
    /// 1 KB is 1024 bytes, as in Windows.
    Windows,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unit {
    #[default]
    Auto,
    Bytes,
    Kilo,
    Mega,
    Giga,
}

/// The My PC page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Computer {
    /// `overview`, `disks`, `personal`, `pinned`, `recent` and `files`.
    pub hidden: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Columns {
    /// For folders without an order of their own.
    pub sort: Column,
    pub descending: bool,
    /// From left to right. The name is always there.
    pub shown: Vec<Column>,
    pub widths: BTreeMap<Column, f32>,
}

impl Columns {
    /// The shown ones, without those of plugins that are missing or off. They keep their place.
    pub fn visible(&self) -> Vec<Column> {
        let is_there = |column: &Column| match column {
            Column::Plugin(column) => crate::plugins::column(*column).is_some(),
            _ => true,
        };
        self.shown.iter().copied().filter(is_there).collect()
    }

    pub fn width(&self, column: Column) -> f32 {
        let default = match column {
            Column::Size => 96.,
            Column::Kind | Column::Dimensions | Column::Permissions => 120.,
            Column::Extension | Column::Items | Column::Owner => 96.,
            Column::Target => 220.,
            Column::Plugin(column) => {
                crate::plugins::column(column).map_or(120., |info| info.width)
            }
            _ => 152.,
        };
        self.widths.get(&column).copied().unwrap_or(default)
    }
}

/// Order of things in the sidebar. What is not listed comes last, in its usual order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sidebar {
    /// `personal` and `disks`. With a number like `100-personal` they are sorted together with
    /// the folders of the user's own categories.
    pub sections: Vec<String>,
    pub collapsed: Vec<String>,
    pub hidden: Vec<String>,
    /// Paths of folders and disks.
    pub order: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Start {
    pub page: StartPage,
    /// Used when `page` is `folder`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// Stay in the memory after the last window, so the next one opens at once. Only on Linux.
    pub keep_ready: bool,
    /// Start in the background at login, so the first window opens at once too. Only on Linux.
    pub at_login: bool,
}

impl Default for Start {
    fn default() -> Self {
        Self {
            page: StartPage::default(),
            folder: None,
            keep_ready: true,
            at_login: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartPage {
    #[default]
    MyPc,
    LastFolder,
    Folder,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opening {
    pub single_click: bool,
    /// Shows a new tab at once, instead of opening it behind the open one.
    pub tabs_in_front: bool,
    /// Command that opens a terminal. Empty: find the terminal of the system.
    pub terminal: Vec<String>,
    /// Command by file extension, without the dot. Others open in the default program.
    pub programs: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keymap {
    pub preset: Preset,
    /// Keys by action. Replaces what the preset has for that action.
    pub keys: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    #[default]
    Usrfm,
    Windows,
    Macos,
    Vim,
}

/// Magic Wormhole, for sending files to other devices.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wormhole {
    /// The user has chosen the servers.
    pub asked: bool,
    /// None: the public server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mailbox: Option<String>,
    /// None: the public server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
}

/// The preview pane beside the files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preview {
    pub pane: bool,
    pub width: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plugins {
    /// Folder names of the plugins that are switched on.
    pub on: Vec<String>,
    /// Parts of usrfm that are switched off.
    pub off: Vec<String>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            pane: false,
            width: 320.,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_hidden: false,
            recent: true,
            folder_sizes: false,
            view: View::default(),
            appearance: Appearance::default(),
            icons: IconSettings::default(),
            columns: Columns::default(),
            view_per_folder: true,
            sort_per_folder: true,
            sizes: Sizes::default(),
            types: Types::default(),
            computer: Computer::default(),
            sidebar: Sidebar::default(),
            start: Start::default(),
            open: Opening::default(),
            keymap: Keymap::default(),
            wormhole: Wormhole::default(),
            preview: Preview::default(),
            plugins: Plugins::default(),
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            accent: None,
            row_height: 34.,
            font_size: 13.,
            animations: true,
            home: HomeName::default(),
            logo: Logo::default(),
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
            colors: IconColors::default(),
            custom: None,
            single: BTreeMap::new(),
        }
    }
}

impl Default for Columns {
    fn default() -> Self {
        Self {
            sort: Column::default(),
            descending: false,
            shown: vec![Column::Name, Column::Size, Column::Modified],
            widths: BTreeMap::new(),
        }
    }
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            sections: vec!["personal".into(), "clouds".into(), "disks".into()],
            collapsed: Vec::new(),
            hidden: Vec::new(),
            order: Vec::new(),
        }
    }
}

/// A missing file means default settings, or in a root window the look of the user.
pub fn load(path: &Path) -> Result<Settings, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let look = crate::root::look_of_user();
            return look.map_or_else(|| Ok(Settings::default()), parse);
        }
        Err(error) => return Err(error.to_string()),
    };
    parse(&text)
}

pub fn parse(text: &str) -> Result<Settings, String> {
    let mut settings: Settings =
        toml_edit::de::from_str(text).map_err(|error| error.to_string())?;
    // NaN would survive clamp and break the layout.
    let limit = |value: f32, (min, max): (f32, f32), default: f32| {
        if value.is_nan() {
            default
        } else {
            value.clamp(min, max)
        }
    };
    let limit_some = |value: Option<f32>, range: (f32, f32)| {
        value.filter(|v| !v.is_nan()).map(|v| limit(v, range, v))
    };
    let icons = &mut settings.icons;
    icons.size = limit(icons.size, SIZE, 20.);
    icons.thickness = limit_some(icons.thickness, THICKNESS);
    icons.fill = limit_some(icons.fill, FILL);
    let look = &mut settings.appearance;
    look.row_height = limit(look.row_height, ROW_HEIGHT, 34.);
    look.font_size = limit(look.font_size, FONT_SIZE, 13.);
    settings.preview.width = limit(settings.preview.width, PREVIEW_WIDTH, 320.);
    let columns = &mut settings.columns;
    for width in columns.widths.values_mut() {
        *width = limit(*width, COLUMN_WIDTH, 120.);
    }
    let mut seen = Vec::new();
    columns.shown.retain(|column| {
        let new = !seen.contains(column);
        seen.push(*column);
        new
    });
    // Files from before the name could be moved do not list it.
    if !seen.contains(&Column::Name) {
        columns.shown.insert(0, Column::Name);
    }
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

/// Keys that are missing in the new settings when they are not set.
const OPTIONAL: [(&str, &str); 7] = [
    ("appearance", "accent"),
    ("icons", "thickness"),
    ("icons", "fill"),
    ("icons", "custom"),
    ("start", "folder"),
    ("wormhole", "mailbox"),
    ("wormhole", "relay"),
];
/// Tables whose keys are chosen by the user, so a missing key was removed.
const MAPS: [(&str, &str); 4] = [
    ("icons", "single"),
    ("columns", "widths"),
    ("open", "programs"),
    ("keymap", "keys"),
];

fn update(old: &str, settings: &Settings) -> Result<String, String> {
    let mut document: DocumentMut = old
        .parse()
        .map_err(|e: toml_edit::TomlError| e.to_string())?;
    let new = toml_edit::ser::to_document(settings).map_err(|error| error.to_string())?;
    for (table, key) in OPTIONAL {
        if new.get(table).and_then(|t| t.get(key)).is_none()
            && let Some(old) = document.get_mut(table).and_then(Item::as_table_like_mut)
        {
            old.remove(key);
        }
    }
    for (table, map) in MAPS {
        let kept = new
            .get(table)
            .and_then(|t| t.get(map))
            .and_then(Item::as_table_like);
        if let Some(old) = document
            .get_mut(table)
            .and_then(|t| t.get_mut(map))
            .and_then(Item::as_table_like_mut)
        {
            let gone: Vec<String> = old
                .iter()
                .map(|(key, _)| key.to_string())
                .filter(|key| kept.is_none_or(|kept| !kept.contains_key(key)))
                .collect();
            for key in gone {
                old.remove(&key);
            }
        }
    }
    merge(document.as_table_mut(), new.as_table());
    Ok(document.to_string())
}

/// Copies values that differ and leaves the rest of the text as it is.
fn merge(old: &mut dyn toml_edit::TableLike, new: &dyn toml_edit::TableLike) {
    for (key, item) in new.iter() {
        if let Some(table) = item.as_table_like() {
            if old.get(key).and_then(Item::as_table_like).is_none() {
                if table.is_empty() {
                    continue;
                }
                old.insert(key, Item::Table(Table::new()));
            }
            let old = old.get_mut(key).and_then(Item::as_table_like_mut);
            merge(old.expect("set above"), table);
            continue;
        }
        let Some(new) = item.as_value().map(shorten) else {
            continue;
        };
        match old.get_mut(key).and_then(Item::as_value_mut) {
            Some(old) if text(old) == text(&new) => {}
            Some(old) => {
                let mut new = new;
                // Keeps a comment behind the value.
                *new.decor_mut() = old.decor().clone();
                *old = new;
            }
            None => {
                old.insert(key, Item::Value(new));
            }
        }
    }
}

/// Settings are f32. Writes 0.3 instead of 0.30000001192092896.
fn shorten(value: &toml_edit::Value) -> toml_edit::Value {
    match value
        .as_float()
        .map(|number| (number as f32).to_string().parse::<f64>())
    {
        Some(Ok(number)) => number.into(),
        _ => value.clone(),
    }
}

/// The value without spaces around it. 2 and 2.0 are equal.
fn text(value: &toml_edit::Value) -> String {
    let number = value
        .as_float()
        .or_else(|| value.as_integer().map(|n| n as f64));
    match number {
        Some(number) => (number as f32).to_string(),
        None => value.clone().decorated("", "").to_string(),
    }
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
    fn reads_the_logo_of_older_files() {
        let logo = |value: &str| parse(&format!("[appearance]\nlogo = {value}"));
        for (value, expected) in [
            ("true", Logo::Full),
            ("false", Logo::None),
            ("\"short\"", Logo::Short),
            ("\"none\"", Logo::None),
        ] {
            assert_eq!(logo(value).unwrap().appearance.logo, expected);
        }
        assert!(logo("\"huge\"").is_err());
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
        // Saving again changes nothing.
        assert_eq!(update(&new, &settings).unwrap(), new);
    }

    #[test]
    fn removes_keys_the_user_removed() {
        let old = "[keymap.keys]\nrefresh = [\"f5\"] # mine\nopen = [\"o\"]\n";
        let mut settings = parse(old).unwrap();
        settings.keymap.keys.remove("open");
        settings.columns.widths.insert(Column::Size, 80.5);
        let new = update(old, &settings).unwrap();
        assert!(
            new.contains("refresh = [\"f5\"] # mine") && !new.contains("[\"o\"]"),
            "{new}"
        );
        assert!(new.contains("size = 80.5"), "{new}");
        assert_eq!(parse(&new).unwrap(), settings);
    }

    #[test]
    fn name_is_always_shown() {
        let settings = parse("[columns]\nshown = [\"size\", \"name\", \"size\"]").unwrap();
        assert_eq!(settings.columns.shown, [Column::Size, Column::Name]);
        let settings = parse("[columns]\nshown = [\"size\"]").unwrap();
        assert_eq!(settings.columns.shown, [Column::Name, Column::Size]);
    }

    #[test]
    fn columns_of_missing_plugins_stay() {
        let old = "[columns]\nsort = \"git/state\"\nshown = [\"name\", \"git/state\"]\n\n\
                   [columns.widths]\n\"git/state\" = 90.0\n";
        let mut settings = parse(old).unwrap();
        let column = Column::Plugin(PluginColumn::new("git/state"));
        assert_eq!(settings.columns.shown, [Column::Name, column]);
        assert_eq!(settings.columns.width(column), 90.);
        assert_eq!(settings.columns.visible(), [Column::Name]);
        settings.columns.shown.push(Column::Size);
        settings.plugins.on.push("git".into());
        let new = update(old, &settings).unwrap();
        assert!(new.contains("\"git/state\" = 90.0"), "{new}");
        assert_eq!(parse(&new).unwrap(), settings);
        assert!(parse("[columns]\nsort = \"colour\"").is_err());
        for column in Column::ALL {
            assert_eq!(Column::try_from(String::from(column)), Ok(column));
        }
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

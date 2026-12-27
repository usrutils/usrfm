// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Icon packs. `assets/icons` is written by `tools/bundle-icons.py`.

mod custom;
mod drawing;
mod iconify;
mod linux;

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, LazyLock};

use gpui::{AnyElement, Rgba, Svg, prelude::*, px, svg};
use serde::Deserialize;

pub use custom::Info;
use custom::Loaded;
use drawing::Drawing;
pub use linux::installed_themes;

use crate::settings::{IconColors, IconSettings};

pub const CUSTOM: &str = "custom";
/// The icon size setting that draws everything as designed.
pub const DEFAULT_SIZE: f32 = 20.;

macro_rules! icons {
    ($($icon:ident => $name:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($icon),+ }

        impl Icon {
            pub const ALL: &[Icon] = &[$(Icon::$icon),+];

            /// Name in the pack files.
            pub fn name(self) -> &'static str {
                match self { $(Self::$icon => $name),+ }
            }
        }
    };
}

icons! {
    Archive => "archive", Back => "back", Check => "check", Chevron => "chevron", Code => "code",
    Add => "add", Computer => "computer", Copy => "copy", Cut => "cut", Desktop => "desktop", Disk => "disk", Documents => "documents",
    Downloads => "downloads", File => "file", Folder => "folder", Forward => "forward",
    Hidden => "hidden", Home => "home", Info => "info", Lock => "lock", Menu => "menu", Music => "music", Paste => "paste", Pictures => "pictures",
    Refresh => "refresh", Rename => "rename", Search => "search", Settings => "settings", Terminal => "terminal", Text => "text", Trash => "trash", Up => "up", Usb => "usb",
    Videos => "videos", Visible => "visible", Window => "window",
    // For folders in the sidebar.
    Cloud => "cloud", Server => "server", User => "user", Star => "star", Heart => "heart", Work => "work", Games => "games", Book => "book", Camera => "camera", Phone => "phone", School => "school", Globe => "globe", Key => "key", Calendar => "calendar", Mail => "mail", Chat => "chat", Art => "art", Tools => "tools", Money => "money", Package => "package", Branch => "branch",
    // Logos of cloud services. All packs have the same ones.
    Nextcloud => "nextcloud", OwnCloud => "owncloud", Dropbox => "dropbox", GoogleDrive => "google-drive", OneDrive => "onedrive", ICloud => "icloud", BoxCloud => "box-cloud", Mega => "mega", ProtonDrive => "proton-drive", Seafile => "seafile",
}

impl Icon {
    /// The logo of a cloud service, or a plain cloud.
    pub fn is_cloud(self) -> bool {
        self == Self::Cloud || BRANDS.contains_key(self.name())
    }

    /// Picks an icon from the name of a folder, in English and German.
    pub fn for_folder(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "code" | "projects" | "projekte" | "source" | "src" | "dev" | "development" => {
                Self::Code
            }
            "git" | "repos" | "repositories" => Self::Branch,
            "games" | "spiele" | "steam" => Self::Games,
            "work" | "arbeit" | "office" | "büro" => Self::Work,
            "school" | "schule" | "uni" | "university" | "studium" => Self::School,
            "books" | "bücher" | "ebooks" => Self::Book,
            "photos" | "fotos" | "camera" | "kamera" | "dcim" => Self::Camera,
            "pictures" | "bilder" | "images" | "wallpapers" | "screenshots" => Self::Pictures,
            "music" | "musik" => Self::Music,
            "videos" | "movies" | "filme" => Self::Videos,
            "documents" | "dokumente" => Self::Documents,
            "downloads" => Self::Downloads,
            "art" | "design" | "drawings" | "zeichnungen" => Self::Art,
            "finance" | "finanzen" | "invoices" | "rechnungen" | "taxes" | "steuer" => Self::Money,
            "mail" | "mails" => Self::Mail,
            "tools" | "bin" | "scripts" | "skripte" => Self::Tools,
            "backup" | "backups" | "archive" | "archiv" => Self::Archive,
            "server" | "servers" => Self::Server,
            "cloud" => Self::Cloud,
            _ => return None,
        })
    }

    /// Picks an icon from the file extension.
    pub fn for_file(name: &Path) -> Self {
        let extension = name
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match extension.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "avif" | "heic" | "tiff"
            | "ico" => Self::Pictures,
            "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" => Self::Music,
            "mp4" | "mkv" | "webm" | "mov" | "avi" => Self::Videos,
            "zip" | "tar" | "gz" | "xz" | "zst" | "bz2" | "7z" | "rar" | "tgz" => Self::Archive,
            "rs" | "go" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "java"
            | "lua" | "php" | "sh" | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "xml"
            | "svelte" | "vue" => Self::Code,
            "txt" | "md" | "log" | "conf" | "cfg" | "ini" | "csv" | "pdf" | "doc" | "docx"
            | "odt" | "ods" | "xlsx" | "pptx" | "odp" => Self::Text,
            _ => Self::File,
        }
    }
}

#[derive(Deserialize)]
pub struct Pack {
    #[serde(skip)]
    pub id: &'static str,
    pub name: String,
    pub author: String,
    pub license: String,
    pub styles: Vec<Style>,
}

#[derive(Deserialize)]
pub struct Style {
    pub name: String,
    icons: HashMap<String, String>,
}

/// Logos, by the name of the icon.
static BRANDS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let json = include_str!("../assets/icons/brands.json");
    serde_json::from_str(json).expect("bundled logos are valid")
});

impl Style {
    fn get(&self, name: &str) -> Option<&String> {
        self.icons.get(name).or_else(|| BRANDS.get(name))
    }

    /// Draws the icon as the pack has it, without any settings.
    pub fn draw(&self, icon: Icon, size: f32, color: Rgba) -> Option<Svg> {
        let svg = self.get(icon.name())?;
        Some(draw(svg.as_bytes(), size, color))
    }
}

fn draw(data: &[u8], size: f32, color: Rgba) -> Svg {
    svg()
        .data(data)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

impl Pack {
    pub fn style(&self, name: &str) -> &Style {
        let find = |name: &str| self.styles.iter().find(|style| style.name == name);
        find(name)
            .or_else(|| find("Regular"))
            .unwrap_or(&self.styles[0])
    }
}

macro_rules! packs {
    ($($id:literal),+ $(,)?) => {
        [$(($id, include_str!(concat!("../assets/icons/", $id, ".json")))),+]
    };
}

/// All bundled packs, Phosphor first.
pub fn bundled() -> Vec<Pack> {
    packs![
        "ph",
        "boxicons",
        "fluent",
        "hugeicons",
        "iconaut",
        "iconmind",
        "icon-park-twotone",
        "lucide",
        "majesticons",
        "material-symbols-light",
        "mingcute",
        "pixelarticons",
        "proicons",
        "qlementine-icons",
        "ri",
        "tabler",
    ]
    .into_iter()
    .map(|(id, json)| {
        let mut pack: Pack = serde_json::from_str(json).expect("bundled icon pack is valid");
        pack.id = id;
        pack
    })
    .collect()
}

/// The icon of a file or folder.
#[derive(Debug, Clone)]
pub struct EntryIcon {
    /// The kind of file. The theme has a color for it.
    pub icon: Icon,
    /// The pack has an icon for exactly this name or extension.
    own: Option<Drawing>,
}

/// The icons as they are drawn, with all icon settings applied.
pub struct IconSet {
    drawings: HashMap<Icon, Drawing>,
    names: HashMap<String, Lazy>,
    extensions: HashMap<String, Lazy>,
    adjust: Adjust,
    pub size: f32,
    /// Thickness and fill as drawn by the pack. None: the pack does not support it.
    pub thickness: Option<f32>,
    pub fill: Option<f32>,
    pub info: Info,
    /// Why some of the chosen single icons are not used.
    pub single_problems: Vec<String>,
    /// Why the chosen pack is not used at all. Smaller problems are in `info`.
    pub error: Option<String>,
}

/// Most icons for names and extensions are never on the screen, so they are only prepared
/// when they are needed.
struct Lazy {
    svg: Arc<str>,
    drawing: OnceCell<Option<Drawing>>,
}

/// The settings that change the SVG itself.
struct Adjust {
    thickness: Option<f32>,
    fill: Option<f32>,
    colors: IconColors,
}

impl Adjust {
    fn apply(&self, svg: &str) -> String {
        let mut svg = svg.to_string();
        if let Some(value) = self.thickness {
            svg = set_thickness(&svg, value);
        }
        if let Some(value) = self.fill {
            svg = set_fill(&svg, value);
        }
        svg
    }

    fn drawing(&self, svg: &str) -> Option<Drawing> {
        Drawing::new(&self.apply(svg), self.colors).ok()
    }
}

impl IconSet {
    pub fn new(packs: &[Pack], settings: &IconSettings) -> Self {
        let mut error = None;
        let mut custom = None;
        if settings.pack == CUSTOM {
            let loaded = match &settings.custom {
                Some(path) => custom::load(path, &settings.style),
                None => Err("No icon pack of your own is set.".into()),
            };
            match loaded {
                Ok(pack) => custom = Some(pack),
                Err(message) => error = Some(message),
            }
        }
        let mut set = match custom {
            Some(pack) => Self::custom(&pack, settings),
            None => {
                let pack = packs.iter().find(|pack| pack.id == settings.pack);
                if pack.is_none() && settings.pack != CUSTOM {
                    error = Some(format!("There is no icon pack called “{}”.", settings.pack));
                }
                Self::bundled(pack.unwrap_or(&packs[0]), settings)
            }
        };
        set.error = error;
        let fallback = packs[0].style("Bold");
        for &icon in Icon::ALL {
            if let Some(svg) = fallback.get(icon.name()) {
                let drawing = set.drawings.entry(icon);
                drawing.or_insert_with(|| Drawing::bundled(svg));
            }
        }
        set.replace_single(packs, &settings.single, &settings.style);
        set
    }

    fn replace_single(&mut self, packs: &[Pack], single: &BTreeMap<String, String>, style: &str) {
        let by_name = |name: &str| Icon::ALL.iter().find(|icon| icon.name() == name).copied();
        // Every name means the icon as the pack has it, so two icons can change places.
        let before = self.drawings.clone();
        for (name, source) in single {
            let Some(icon) = by_name(name) else {
                let problem = format!("There is no icon called “{name}”.");
                self.single_problems.push(problem);
                continue;
            };
            let drawing = if is_picture(source) {
                custom::read_icon(Path::new(source)).and_then(|svg| {
                    let drawing = self.adjust.drawing(&svg);
                    drawing.ok_or_else(|| "it cannot be drawn".into())
                })
            } else if let Some((pack, other)) = source.split_once(':') {
                let pack = packs.iter().find(|known| known.id == pack);
                let svg = pack.and_then(|pack| pack.style(style).get(other));
                svg.map(|svg| Drawing::bundled(&self.adjust.apply(svg)))
                    .ok_or_else(|| "no pack has it".into())
            } else {
                let drawing = by_name(source).and_then(|other| before.get(&other));
                drawing.cloned().ok_or_else(|| "it does not exist".into())
            };
            match drawing {
                Ok(drawing) => {
                    self.drawings.insert(icon, drawing);
                }
                Err(error) => {
                    let problem = format!("Cannot use “{source}” as {name}: {error}");
                    self.single_problems.push(problem);
                }
            }
        }
    }

    fn empty<'a>(settings: &IconSettings, svgs: impl Iterator<Item = &'a str> + Clone) -> Self {
        Self {
            drawings: HashMap::new(),
            names: HashMap::new(),
            extensions: HashMap::new(),
            adjust: Adjust {
                thickness: settings.thickness,
                fill: settings.fill,
                colors: settings.colors,
            },
            size: settings.size,
            thickness: svgs.clone().find_map(thickness),
            fill: svgs.filter_map(fill).reduce(f32::max),
            info: Info::default(),
            single_problems: Vec::new(),
            error: None,
        }
    }

    fn bundled(pack: &Pack, settings: &IconSettings) -> Self {
        let style = pack.style(&settings.style);
        let mut set = Self::empty(settings, style.icons.values().map(|svg| &**svg));
        for &icon in Icon::ALL {
            match style.get(icon.name()) {
                Some(svg) => {
                    let svg = set.adjust.apply(svg);
                    set.drawings.insert(icon, Drawing::bundled(&svg));
                }
                None => set.info.missing.push(icon.name()),
            }
        }
        set.info.name = pack.name.clone();
        set.info.author = Some(pack.author.clone());
        set.info.license = Some(pack.license.clone());
        set.info.format = "Comes with usrfm";
        set.info.found = set.drawings.len();
        if pack.styles.len() > 1 {
            set.info.styles = pack.styles.iter().map(|style| style.name.clone()).collect();
            set.info.style = style.name.clone();
        }
        set
    }

    fn custom(pack: &Loaded, settings: &IconSettings) -> Self {
        // In a fixed order, or the sliders could start somewhere else each time.
        let svgs = Icon::ALL
            .iter()
            .filter_map(|icon| Some(&**pack.icons.get(icon)?));
        let mut set = Self::empty(settings, svgs);
        if pack.info.format == custom::LINUX {
            // The shadows and lines in these drawings are not made to be changed.
            (set.thickness, set.fill) = (None, None);
            (set.adjust.thickness, set.adjust.fill) = (None, None);
        }
        if settings.colors == IconColors::Auto {
            set.adjust.colors = pack.colors.unwrap_or_default();
        }
        for (&icon, svg) in &pack.icons {
            if let Some(drawing) = set.adjust.drawing(svg) {
                set.drawings.insert(icon, drawing);
            }
        }
        let lazy = |icons: &HashMap<String, Arc<str>>| {
            let lazy = |svg: &Arc<str>| Lazy {
                svg: svg.clone(),
                drawing: OnceCell::new(),
            };
            let icons = icons.iter();
            icons.map(|(name, svg)| (name.clone(), lazy(svg))).collect()
        };
        set.names = lazy(&pack.names);
        set.extensions = lazy(&pack.extensions);
        set.info = pack.info.clone();
        set
    }

    /// `size` is the size at the default icon size; the setting scales it.
    /// Icons with their own colors ignore `color`.
    pub fn draw(&self, icon: Icon, size: f32, color: Rgba) -> AnyElement {
        self.draw_rotated(icon, size, color, 0)
    }

    /// Turned clockwise.
    pub fn draw_rotated(
        &self,
        icon: Icon,
        size: f32,
        color: Rgba,
        quarter_turns: u8,
    ) -> AnyElement {
        match self.drawings.get(&icon) {
            Some(drawing) => drawing.draw(self.scale(size), color, quarter_turns),
            None => gpui::Empty.into_any_element(),
        }
    }

    pub fn draw_entry(&self, entry: &EntryIcon, size: f32, color: Rgba) -> AnyElement {
        match &entry.own {
            Some(drawing) => drawing.draw(self.scale(size), color, 0),
            None => self.draw(entry.icon, size, color),
        }
    }

    fn scale(&self, size: f32) -> f32 {
        (size * self.size / DEFAULT_SIZE).round()
    }

    /// Picks an icon from the name. Fast enough to be called for every row.
    pub fn for_entry(&self, name: &Path, is_dir: bool) -> EntryIcon {
        let icon = if is_dir {
            Icon::Folder
        } else {
            Icon::for_file(name)
        };
        let own = self.own_icon(name, is_dir).and_then(|lazy| {
            let make = || self.adjust.drawing(&lazy.svg);
            lazy.drawing.get_or_init(make).clone()
        });
        EntryIcon { icon, own }
    }

    fn own_icon(&self, name: &Path, is_dir: bool) -> Option<&Lazy> {
        if self.names.is_empty() && self.extensions.is_empty() {
            return None;
        }
        let name = name.file_name()?.to_string_lossy();
        if let Some(icon) = self.names.get(&*name) {
            return Some(icon);
        }
        if is_dir {
            return None;
        }
        // The longest extension first: tar.gz before gz. A dot at the start hides a file.
        let name = name.to_lowercase();
        name.char_indices()
            .filter(|(at, c)| *at > 0 && *c == '.')
            .find_map(|(at, _)| self.extensions.get(&name[at + 1..]))
    }
}

pub fn is_picture(source: &str) -> bool {
    let extension = Path::new(source).extension();
    extension.is_some_and(|end| end.eq_ignore_ascii_case("svg") || end.eq_ignore_ascii_case("png"))
}

/// Width of the drawing area. Thickness is stored for a 24 px icon.
fn view_width(svg: &str) -> f32 {
    svg.split_once("viewBox=\"")
        .and_then(|(_, rest)| {
            rest.split('"')
                .next()?
                .split_whitespace()
                .nth(2)?
                .parse()
                .ok()
        })
        .filter(|width| *width > 0.)
        .unwrap_or(24.)
}

fn thickness(svg: &str) -> Option<f32> {
    let width: f32 = values(svg, "stroke-width=\"").find_map(|value| value.parse().ok())?;
    Some(width * 24. / view_width(svg))
}

fn set_thickness(svg: &str, value: f32) -> String {
    let width = value * view_width(svg) / 24.;
    replace(svg, "stroke-width=\"", |_| Some(width))
}

/// Packs draw the second tone with partial opacity. IconPark uses gray in a mask.
const MASK_GRAY: &str = "\"#555\"";

fn fill(svg: &str) -> Option<f32> {
    let opacity = values(svg, "opacity=\"").filter_map(|value| value.parse().ok());
    opacity
        .filter(|value: &f32| *value > 0. && *value < 1.)
        .reduce(f32::max)
        .or_else(|| svg.contains(MASK_GRAY).then_some(1. / 3.))
}

fn set_fill(svg: &str, value: f32) -> String {
    let gray = (value * 255.).round() as u8;
    replace(svg, "opacity=\"", |old| {
        (old > 0. && old < 1.).then_some(value)
    })
    .replace(MASK_GRAY, &format!("\"#{gray:02x}{gray:02x}{gray:02x}\""))
}

fn values<'a>(svg: &'a str, start: &'a str) -> impl Iterator<Item = &'a str> {
    svg.split(start)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
}

fn replace(svg: &str, start: &str, new: impl Fn(f32) -> Option<f32>) -> String {
    let mut parts = svg.split(start);
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (old, rest) = part.split_once('"').unwrap_or((part, ""));
        out += start;
        match old.parse().ok().and_then(&new) {
            Some(value) => out += &value.to_string(),
            None => out += old,
        }
        out.push('"');
        out += rest;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(pack: &str, style: &str) -> IconSettings {
        IconSettings {
            pack: pack.into(),
            style: style.into(),
            ..Default::default()
        }
    }

    #[test]
    fn every_pack_draws_every_icon() {
        let packs = bundled();
        for pack in &packs {
            for style in &pack.styles {
                let icons = IconSet::new(&packs, &set(pack.id, &style.name));
                assert_eq!(
                    icons.drawings.len(),
                    Icon::ALL.len(),
                    "{} {}",
                    pack.name,
                    style.name
                );
                assert_eq!(icons.error, None);
            }
        }
    }

    #[test]
    fn names_match_the_icons() {
        let names = &*custom::NAMES;
        assert_eq!(names.len(), Icon::ALL.len());
        assert!(Icon::ALL.iter().all(|icon| names.contains_key(icon.name())));
    }

    #[test]
    fn offers_only_what_a_pack_supports() {
        let packs = bundled();
        let offers = |pack, style| {
            let icons = IconSet::new(&packs, &set(pack, style));
            (icons.thickness.is_some(), icons.fill.is_some())
        };
        assert_eq!(offers("ph", "Bold"), (false, false));
        assert_eq!(offers("ph", "Duotone"), (false, true));
        assert_eq!(offers("lucide", "Line"), (true, false));
        assert_eq!(offers("icon-park-twotone", ""), (true, true));
    }

    #[test]
    fn changes_thickness_and_fill() {
        let svg = r#"<svg viewBox="0 0 48 48"><path stroke-width="4" opacity=".2"/><path opacity="1"/></svg>"#;
        assert_eq!(thickness(svg), Some(2.));
        assert!(set_thickness(svg, 1.5).contains(r#"stroke-width="3""#));
        assert_eq!(fill(svg), Some(0.2));
        let changed = set_fill(svg, 0.5);
        assert!(changed.contains(r#"opacity="0.5""#) && changed.contains(r#"opacity="1""#));
    }

    #[test]
    fn unknown_pack_is_reported() {
        assert!(IconSet::new(&bundled(), &set("nope", "")).error.is_some());
    }
}

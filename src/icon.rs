// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Icon packs. `assets/icons` is written by `tools/bundle-icons.py`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use gpui::{Rgba, Svg, prelude::*, px, svg};
use serde::Deserialize;

use crate::settings::IconSettings;

pub const CUSTOM: &str = "custom";
/// The icon size setting that draws everything as designed.
pub const DEFAULT_SIZE: f32 = 20.;
/// Larger files in a custom pack are not icons.
const MAX_FILE: u64 = 256 * 1024;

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
    Computer => "computer", Copy => "copy", Desktop => "desktop", Disk => "disk", Documents => "documents",
    Downloads => "downloads", File => "file", Folder => "folder", Forward => "forward",
    Hidden => "hidden", Home => "home", Menu => "menu", Music => "music", Pictures => "pictures",
    Refresh => "refresh", Settings => "settings", Terminal => "terminal", Text => "text", Up => "up", Usb => "usb",
    Videos => "videos", Visible => "visible", Window => "window",
}

impl Icon {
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

impl Style {
    /// Draws the icon as the pack has it, without any settings.
    pub fn draw(&self, icon: Icon, size: f32, color: Rgba) -> Option<Svg> {
        let svg = self.icons.get(icon.name())?;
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

/// The icons as they are drawn, with all icon settings applied.
pub struct IconSet {
    svgs: HashMap<Icon, Arc<[u8]>>,
    pub size: f32,
    /// Thickness and fill as drawn by the pack. None: the pack does not support it.
    pub thickness: Option<f32>,
    pub fill: Option<f32>,
    pub error: Option<String>,
}

impl IconSet {
    pub fn new(packs: &[Pack], settings: &IconSettings) -> Self {
        let fallback = packs[0].style("Bold");
        let mut error = None;
        let custom = (settings.pack == CUSTOM).then(|| {
            let icons = match &settings.custom {
                Some(dir) => read_custom(dir),
                None => Err("No folder is set for your own icon pack.".into()),
            };
            icons.unwrap_or_else(|message| {
                error = Some(message);
                HashMap::new()
            })
        });
        let chosen = match &custom {
            Some(icons) => icons,
            None => {
                let pack = packs.iter().find(|pack| pack.id == settings.pack);
                if pack.is_none() {
                    error = Some(format!("There is no icon pack called “{}”.", settings.pack));
                }
                &pack.unwrap_or(&packs[0]).style(&settings.style).icons
            }
        };

        let thickness = chosen.values().find_map(|svg| thickness(svg));
        let fill = chosen.values().filter_map(|svg| fill(svg)).reduce(f32::max);
        let svgs = Icon::ALL
            .iter()
            .filter_map(|&icon| {
                let own = chosen.get(icon.name());
                let mut svg = own.or_else(|| fallback.icons.get(icon.name()))?.clone();
                if own.is_some() {
                    if let Some(value) = settings.thickness {
                        svg = set_thickness(&svg, value);
                    }
                    if let Some(value) = settings.fill {
                        svg = set_fill(&svg, value);
                    }
                }
                Some((icon, Arc::from(svg.into_bytes())))
            })
            .collect();
        Self {
            svgs,
            size: settings.size,
            thickness,
            fill,
            error,
        }
    }

    /// `size` is the size at the default icon size; the setting scales it.
    pub fn draw(&self, icon: Icon, size: f32, color: Rgba) -> Svg {
        let size = (size * self.size / DEFAULT_SIZE).round();
        draw(self.svgs.get(&icon).map_or(&[], |svg| svg), size, color)
    }
}

/// Reads the SVG files that usrfm needs. Known names are in `assets/icons/names.json`.
fn read_custom(dir: &Path) -> Result<HashMap<String, String>, String> {
    let names: HashMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../assets/icons/names.json")).expect("valid names");
    if !dir.is_dir() {
        return Err(format!("The icon folder {} does not exist.", dir.display()));
    }
    let read = |name: &str| {
        let path = dir.join(name).with_extension("svg");
        let small = fs::metadata(&path).is_ok_and(|file| file.is_file() && file.len() <= MAX_FILE);
        let text = small.then(|| fs::read_to_string(path).ok()).flatten()?;
        text.contains("<svg").then_some(text)
    };
    let icons: HashMap<_, _> = names
        .into_iter()
        .filter_map(|(icon, names)| {
            let svg = read(&icon).or_else(|| names.iter().find_map(|name| read(name)))?;
            Some((icon, svg))
        })
        .collect();
    if icons.is_empty() {
        return Err(format!(
            "No known icons in {}. usrfm looks for files like folder.svg and home.svg.",
            dir.display()
        ));
    }
    Ok(icons)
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
                    icons.svgs.len(),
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
        let names: HashMap<String, Vec<String>> =
            serde_json::from_str(include_str!("../assets/icons/names.json")).unwrap();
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
    fn reads_custom_packs_by_common_names() {
        let packs = bundled();
        let dir = std::env::temp_dir().join(format!("usrfm-icons-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut settings = set(CUSTOM, "");
        settings.custom = Some(dir.clone());
        assert!(IconSet::new(&packs, &settings).error.is_some());
        let house = r#"<svg viewBox="0 0 24 24" id="mine"></svg>"#;
        fs::write(dir.join("house.svg"), house).unwrap();
        let icons = IconSet::new(&packs, &settings);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(icons.error, None);
        assert_eq!(&*icons.svgs[&Icon::Home], house.as_bytes());
        // The rest comes from Phosphor.
        assert_eq!(icons.svgs.len(), Icon::ALL.len());
    }

    #[test]
    fn unknown_pack_is_reported() {
        assert!(IconSet::new(&bundled(), &set("nope", "")).error.is_some());
    }
}

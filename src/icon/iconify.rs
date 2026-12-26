// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Icon sets in the JSON format of Iconify: <https://iconify.design/docs/types/iconify-json.html>

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::Icon;
use super::custom::{ICONIFY, Loaded, NAMES, folder_name, line, read_limited, web};

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_INFO: u64 = 1024 * 1024;
const MAX_BODY: usize = 256 * 1024;
/// An alias can point to another alias.
const MAX_ALIASES: usize = 10;
/// A style that has fewer of usrfm's icons is not worth choosing.
const MIN_ICONS: usize = 10;

#[derive(Deserialize)]
struct Set {
    #[serde(default)]
    prefix: String,
    info: Option<About>,
    icons: HashMap<String, Data>,
    #[serde(default)]
    aliases: HashMap<String, Data>,
    #[serde(flatten)]
    default: Shape,
    /// Name part without the dash, and what it is called.
    #[serde(default)]
    prefixes: BTreeMap<String, String>,
    #[serde(default)]
    suffixes: BTreeMap<String, String>,
}

/// An icon has a body, an alias has a parent.
#[derive(Deserialize)]
struct Data {
    #[serde(default)]
    body: String,
    #[serde(default)]
    parent: String,
    #[serde(flatten)]
    shape: Shape,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "camelCase", default)]
struct Shape {
    left: Option<f32>,
    top: Option<f32>,
    width: Option<f32>,
    height: Option<f32>,
    rotate: Option<i64>,
    h_flip: Option<bool>,
    v_flip: Option<bool>,
}

impl Shape {
    /// `self` is the alias or the icon, `base` what it builds on.
    fn over(self, base: Self) -> Self {
        let flip = |a, b| Some((a == Some(true)) != (b == Some(true)));
        let turns = |shape: Self| shape.rotate.unwrap_or(0).rem_euclid(4);
        Self {
            left: self.left.or(base.left),
            top: self.top.or(base.top),
            width: self.width.or(base.width),
            height: self.height.or(base.height),
            rotate: Some((turns(self) + turns(base)) % 4),
            h_flip: flip(self.h_flip, base.h_flip),
            v_flip: flip(self.v_flip, base.v_flip),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct About {
    name: String,
    author: Author,
    license: License,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Author {
    Full {
        #[serde(default)]
        name: String,
        #[serde(default)]
        url: String,
    },
    Name(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum License {
    Full {
        #[serde(default)]
        title: String,
        #[serde(default)]
        spdx: String,
    },
    Name(String),
}

impl Default for Author {
    fn default() -> Self {
        Self::Name(String::new())
    }
}

impl Default for License {
    fn default() -> Self {
        Self::Name(String::new())
    }
}

/// The names of styles in a separate file of the npm packages.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Metadata {
    prefixes: BTreeMap<String, String>,
    suffixes: BTreeMap<String, String>,
}

/// Name parts that sets commonly use for styles.
const SUFFIXES: &[(&str, &str)] = &[
    ("-thin", "Thin"),
    ("-light", "Light"),
    ("-regular", "Regular"),
    ("-line", "Line"),
    ("-linear", "Linear"),
    ("-outline", "Outline"),
    ("-outlined", "Outlined"),
    ("-20-regular", "Regular"),
    ("-24-regular", "Regular"),
    ("-bold", "Bold"),
    ("-fill", "Filled"),
    ("-filled", "Filled"),
    ("-solid", "Solid"),
    ("-20-filled", "Filled"),
    ("-24-filled", "Filled"),
    ("-20-solid", "Solid, small"),
    ("-duotone", "Duotone"),
    ("-duotone-line", "Duotone line"),
    ("-line-duotone", "Line duotone"),
    ("-bold-duotone", "Bold duotone"),
    ("-twotone", "Two-tone"),
    ("-bulk", "Bulk"),
    ("-broken", "Broken"),
    ("-rounded", "Rounded"),
    ("-outline-rounded", "Outline rounded"),
    ("-sharp", "Sharp"),
    ("-outline-sharp", "Outline sharp"),
    ("-16", "16 px"),
    ("-24", "24 px"),
];
const PREFIXES: &[(&str, &str)] = &[
    ("outline-", "Outline"),
    ("line-", "Line"),
    ("solid-", "Solid"),
    ("filled-", "Filled"),
    ("baseline-", "Filled"),
    ("round-", "Rounded"),
    ("sharp-", "Sharp"),
    ("twotone-", "Two-tone"),
    ("bx-", "Regular"),
    ("bxs-", "Solid"),
];
/// Styles that look right without choosing, best first.
const PLAIN: &[&str] = &[
    "Regular",
    "20 Regular",
    "Outline Regular",
    "Line",
    "Linear",
    "Outline",
];
/// Many sets number their drawings of the same thing.
const NUMBERS: &[&str] = &["", "-01", "-1", "-02", "-2", "-03", "-3"];

struct Style {
    name: String,
    before: String,
    after: String,
}

fn parse<T: DeserializeOwned>(path: &Path, limit: u64) -> Result<T, String> {
    let data = read_limited(path, limit)?;
    serde_json::from_slice(&data).map_err(|error| error.to_string())
}

pub fn read(path: &Path, style: &str) -> Result<Loaded, String> {
    let set: Set = parse(path, MAX_FILE).map_err(|error| {
        let path = path.display();
        format!("{path} is not an Iconify set: {error}.")
    })?;
    let mut pack = Loaded::default();
    pack.info.format = ICONIFY;

    let near = |name: &str| path.with_file_name(name);
    let mut about = set.info.as_ref();
    let info_file: Option<About>;
    if about.is_none() && near("info.json").is_file() {
        info_file = match parse(&near("info.json"), MAX_INFO) {
            Ok(info) => Some(info),
            Err(error) => {
                pack.problem(format!("info.json cannot be used: {error}."));
                None
            }
        };
        about = info_file.as_ref();
    }
    let info = &mut pack.info;
    if let Some(about) = about {
        info.name = line(&about.name).unwrap_or_default();
        let (author, url) = match &about.author {
            Author::Full { name, url } => (name, url.as_str()),
            Author::Name(name) => (name, ""),
        };
        info.author = line(author);
        info.url = web(url);
        info.license = match &about.license {
            License::Full { title, spdx } => line(spdx).or_else(|| line(title)),
            License::Name(name) => line(name),
        };
    }
    if info.name.is_empty() {
        info.name = line(&set.prefix)
            .or_else(|| {
                path.file_stem()
                    .and_then(|name| line(&name.to_string_lossy()))
            })
            .unwrap_or_else(|| folder_name(path));
    }

    let mut metadata = Metadata::default();
    if set.prefixes.is_empty() && set.suffixes.is_empty() {
        // Only helps to name the styles, so mistakes in it do not matter.
        metadata = parse(&near("metadata.json"), MAX_INFO).unwrap_or_default();
    }
    let styles = set.styles(
        [&set.prefixes, &metadata.prefixes],
        [&set.suffixes, &metadata.suffixes],
    );
    let chosen = styles
        .iter()
        .position(|known| known.name == style)
        .unwrap_or(0);
    if styles.len() > 1 {
        pack.info.styles = styles.iter().map(|style| style.name.clone()).collect();
        pack.info.style = styles[chosen].name.clone();
    }

    // Missing in this style: another style is better than another pack.
    let order: Vec<&Style> = std::iter::once(&styles[chosen])
        .chain(
            styles
                .iter()
                .enumerate()
                .filter(|(ix, _)| *ix != chosen)
                .map(|(_, style)| style),
        )
        .collect();
    for &icon in Icon::ALL {
        let found = order.iter().find_map(|style| set.find(icon, style));
        if let Some(svg) = found.and_then(|name| set.svg(&name)) {
            pack.icons.insert(icon, svg.into());
        }
    }
    Ok(pack)
}

impl Set {
    fn has(&self, name: &str) -> bool {
        self.icons.contains_key(name) || self.aliases.contains_key(name)
    }

    /// Name of the icon in this style.
    fn find(&self, icon: Icon, style: &Style) -> Option<String> {
        let names = &NAMES[icon.name()];
        NUMBERS
            .iter()
            .flat_map(|number| names.iter().map(move |name| (name, number)))
            .map(|(name, number)| format!("{}{name}{number}{}", style.before, style.after))
            .find(|name| self.has(name))
    }

    /// The styles that have enough icons. There is always one.
    fn styles(
        &self,
        prefixes: [&BTreeMap<String, String>; 2],
        suffixes: [&BTreeMap<String, String>; 2],
    ) -> Vec<Style> {
        let style = |name: &str, before: &str, after: &str| Style {
            name: name.into(),
            before: before.into(),
            after: after.into(),
        };
        let mut all = vec![style("Regular", "", "")];
        // The names in the file are better than ours.
        for (key, name) in prefixes
            .into_iter()
            .flatten()
            .filter(|(key, _)| !key.is_empty())
        {
            all.push(style(name, &format!("{}-", key.trim_end_matches('-')), ""));
        }
        for (key, name) in suffixes
            .into_iter()
            .flatten()
            .filter(|(key, _)| !key.is_empty())
        {
            all.push(style(
                name,
                "",
                &format!("-{}", key.trim_start_matches('-')),
            ));
        }
        if let Some(name) = prefixes
            .into_iter()
            .chain(suffixes)
            .find_map(|map| map.get(""))
        {
            all[0].name = name.clone();
        }
        all.extend(
            PREFIXES
                .iter()
                .map(|(before, name)| style(name, before, "")),
        );
        all.extend(SUFFIXES.iter().map(|(after, name)| style(name, "", after)));

        let mut styles: Vec<Style> = Vec::new();
        for mut style in all {
            let count = Icon::ALL
                .iter()
                .filter(|icon| self.find(**icon, &style).is_some())
                .count();
            let known = |style: &Style, other: &Style| {
                (&style.before, &style.after) == (&other.before, &other.after)
            };
            if count < MIN_ICONS || styles.iter().any(|other| known(&style, other)) {
                continue;
            }
            style.name = line(&style.name).unwrap_or_else(|| "Other".into());
            if styles.iter().any(|other| other.name == style.name) {
                style.name += &format!(" ({}{})", style.before, style.after);
            }
            styles.push(style);
        }
        // The first style is used until the user chooses one.
        let plain = PLAIN.iter().find_map(|name| {
            let is_plain = |style: &Style| style.name.eq_ignore_ascii_case(name);
            styles.iter().position(is_plain)
        });
        if let Some(ix) = plain.filter(|_| !styles[0].after.is_empty()) {
            styles[..=ix].rotate_right(1);
        }
        if styles.is_empty() {
            styles.push(style("Regular", "", ""));
        }
        styles
    }

    fn svg(&self, name: &str) -> Option<String> {
        let mut shape = Shape::default();
        let mut name = name;
        for _ in 0..MAX_ALIASES {
            if let Some(icon) = self.icons.get(name) {
                let shape = shape.over(icon.shape).over(self.default);
                return (icon.body.len() <= MAX_BODY).then(|| svg(&icon.body, shape))?;
            }
            let alias = self.aliases.get(name)?;
            shape = shape.over(alias.shape);
            name = &alias.parent;
        }
        None
    }
}

/// Same steps as `iconToSVG` of Iconify.
fn svg(body: &str, shape: Shape) -> Option<String> {
    let (mut left, mut top) = (shape.left.unwrap_or(0.), shape.top.unwrap_or(0.));
    let (mut width, mut height) = (shape.width.unwrap_or(16.), shape.height.unwrap_or(16.));
    let valid =
        [left, top, width, height].iter().all(|v| v.is_finite()) && width > 0. && height > 0.;
    if !valid {
        return None;
    }
    let mut turns = shape.rotate.unwrap_or(0);
    let mut moves = Vec::new();
    match (shape.h_flip == Some(true), shape.v_flip == Some(true)) {
        (true, true) => turns += 2,
        (true, false) => {
            moves.push(format!("translate({} {}) scale(-1 1)", width + left, -top));
            (left, top) = (0., 0.);
        }
        (false, true) => {
            moves.push(format!("translate({} {}) scale(1 -1)", -left, height + top));
            (left, top) = (0., 0.);
        }
        (false, false) => {}
    }
    match turns % 4 {
        1 => {
            let center = height / 2. + top;
            moves.insert(0, format!("rotate(90 {center} {center})"));
        }
        2 => {
            let (x, y) = (width / 2. + left, height / 2. + top);
            moves.insert(0, format!("rotate(180 {x} {y})"));
        }
        3 => {
            let center = width / 2. + left;
            moves.insert(0, format!("rotate(-90 {center} {center})"));
        }
        _ => {}
    }
    if turns % 2 == 1 {
        (left, top) = (top, left);
        (width, height) = (height, width);
    }
    let body = match moves.is_empty() {
        true => body.to_string(),
        false => format!("<g transform=\"{}\">{body}</g>", moves.join(" ")),
    };
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         viewBox=\"{left} {top} {width} {height}\">{body}</svg>"
    ))
}

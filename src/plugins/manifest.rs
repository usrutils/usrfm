// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Finds plugins and reads their `plugin.toml`. Nothing here starts a program.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::Deserialize;

use super::columns::{ColumnInfo, intern};
use crate::custom_menu::ShowFor;
use crate::icon::Icon;
use crate::settings::COLUMN_WIDTH;

pub const FILE: &str = "plugin.toml";
const MAX_FILE: u64 = 64 * 1024;
const MAX_PLUGINS: usize = 100;
/// Of each kind in one plugin.
const MAX_PARTS: usize = 50;
const MAX_NAME: usize = 60;
const MAX_TEXT: usize = 300;

#[derive(Debug, Clone, PartialEq)]
pub struct Plugin {
    /// Name of its folder.
    pub id: String,
    pub dir: PathBuf,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub homepage: Option<String>,
    pub command: Vec<String>,
    pub actions: Vec<Action>,
    pub columns: Vec<ColumnInfo>,
    pub previews: Vec<Preview>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub icon: Option<Icon>,
    pub show_for: ShowFor,
    /// In lower case. Empty: all.
    pub extensions: Vec<String>,
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub extensions: Vec<String>,
    /// Comes before the preview of usrfm.
    pub replace: bool,
}

/// A folder in the plugin folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: String,
    pub dir: PathBuf,
    /// Or what is wrong with it.
    pub plugin: Result<Plugin, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PluginFile {
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    homepage: Option<String>,
    command: Vec<String>,
    #[serde(default)]
    actions: Vec<ActionFile>,
    #[serde(default)]
    columns: Vec<ColumnFile>,
    #[serde(default)]
    previews: Vec<PreviewFile>,
    /// Reserved for places in the sidebar.
    #[serde(default, rename = "places")]
    _places: serde::de::IgnoredAny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionFile {
    id: String,
    name: String,
    icon: Option<String>,
    #[serde(default)]
    show_for: ShowFor,
    #[serde(default)]
    extensions: Vec<String>,
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnFile {
    id: String,
    title: String,
    width: Option<f32>,
    #[serde(default)]
    align: Align,
    #[serde(default)]
    sort: Sort,
    #[serde(default = "yes")]
    cache: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewFile {
    extensions: Vec<String>,
    #[serde(default)]
    replace: bool,
}

#[derive(Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Align {
    #[default]
    Left,
    Right,
}

#[derive(Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Sort {
    #[default]
    Text,
    Number,
}

fn yes() -> bool {
    true
}

/// All folders with plugins, by name. A missing folder has none.
pub fn find(dir: &Path) -> io::Result<Vec<Found>> {
    let items = match fs::read_dir(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        items => items?,
    };
    let mut found = Vec::new();
    for item in items.flatten() {
        let (dir, name) = (item.path(), item.file_name());
        let id = name.to_string_lossy().into_owned();
        // Also follows a link, for people who write plugins somewhere else.
        if id.starts_with('.') || !dir.is_dir() {
            continue;
        }
        let plugin = if id == crate::parts::OWNER {
            Err("The name “usrfm” is taken by usrfm itself. Rename the folder".into())
        } else if name.to_str().is_some_and(is_id) {
            read(&id, &dir)
        } else {
            Err("The name of the folder can only have letters, digits, “-”, “_” and “.”".into())
        };
        found.push(Found { id, dir, plugin });
    }
    found.sort_by_cached_key(|found| (found.id.to_lowercase(), found.id.clone()));
    found.truncate(MAX_PLUGINS);
    Ok(found)
}

fn read(id: &str, dir: &Path) -> Result<Plugin, String> {
    let path = dir.join(FILE);
    let size = match fs::metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(format!("There is no {FILE} in this folder"));
        }
        meta => meta.map(|meta| meta.is_file().then_some(meta.len())),
    };
    match size {
        Ok(Some(size)) if size <= MAX_FILE => {}
        Ok(Some(_)) => return Err(format!("{FILE} is too large")),
        Ok(None) => return Err(format!("{FILE} is not a file")),
        Err(error) => return Err(format!("Cannot read {FILE}: {error}")),
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("Cannot read {FILE}: {e}"))?;
    parse(id, dir, &text).map_err(|error| format!("{FILE}: {error}"))
}

/// Ids are part of names in the settings file.
fn is_id(text: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    !text.is_empty() && text.len() <= MAX_NAME && text.chars().all(fits)
}

fn is_one_line(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.contains(char::is_control)
}

pub fn parse(id: &str, dir: &Path, text: &str) -> Result<Plugin, String> {
    let file: PluginFile = toml_edit::de::from_str(text).map_err(|error| {
        let before = error.span().and_then(|span| text.get(..span.start));
        let place = before.map(|before| format!("line {}: ", before.matches('\n').count() + 1));
        place.unwrap_or_default() + error.message()
    })?;
    if file
        .command
        .first()
        .is_none_or(|program| program.is_empty())
    {
        return Err("the command is empty".into());
    }
    let homepage = file.homepage.filter(|url| !url.is_empty());
    if let Some(url) = &homepage
        && !["https://", "http://"].iter().any(|s| url.starts_with(s))
    {
        return Err("the homepage must start with https://".into());
    }
    for (what, text, max) in [
        ("name", &file.name, MAX_NAME),
        ("version", &file.version, MAX_NAME),
        ("author", &file.author, MAX_NAME),
        ("description", &file.description, MAX_TEXT),
    ] {
        if !is_one_line(text, max) {
            return Err(format!(
                "the {what} must be one line of up to {max} letters"
            ));
        }
    }
    let parts = [file.actions.len(), file.columns.len(), file.previews.len()];
    if parts.iter().any(|count| *count > MAX_PARTS) {
        return Err(format!(
            "more than {MAX_PARTS} actions, columns or previews"
        ));
    }
    let ids = file.actions.iter().map(|action| ("action", &action.id));
    let ids = ids.chain(file.columns.iter().map(|column| ("column", &column.id)));
    let mut seen = HashSet::new();
    for (what, id) in ids {
        if !is_id(id) {
            return Err(format!(
                "the id “{id}” can only have letters, digits, “-”, “_” and “.”"
            ));
        }
        if !seen.insert((what, id.clone())) {
            return Err(format!("two {what}s have the id “{id}”"));
        }
    }
    Ok(Plugin {
        actions: file
            .actions
            .into_iter()
            .map(action)
            .collect::<Result<_, _>>()?,
        columns: file
            .columns
            .into_iter()
            .map(|file| column(id, file))
            .collect::<Result<_, _>>()?,
        previews: file
            .previews
            .into_iter()
            .map(preview)
            .collect::<Result<_, _>>()?,
        id: id.into(),
        dir: dir.into(),
        name: named(file.name)?,
        version: file.version,
        description: file.description,
        author: file.author,
        homepage,
        command: file.command,
    })
}

fn named(name: String) -> Result<String, String> {
    if name.trim().is_empty() {
        return Err("a name is empty".into());
    }
    if !is_one_line(&name, MAX_NAME) {
        return Err(format!("“{name}” is too long"));
    }
    Ok(name)
}

fn action(file: ActionFile) -> Result<Action, String> {
    let find = |name: String| {
        let icon = Icon::ALL.iter().copied().find(|icon| icon.name() == name);
        icon.ok_or_else(|| format!("unknown icon “{name}”"))
    };
    if let Some(key) = file
        .key
        .as_ref()
        .filter(|key| !crate::keymap::is_valid(key))
    {
        return Err(format!("“{key}” is not a key"));
    }
    Ok(Action {
        id: file.id,
        name: named(file.name)?,
        icon: file.icon.map(find).transpose()?,
        show_for: file.show_for,
        extensions: extensions(&file.extensions),
        key: file.key,
    })
}

fn column(plugin: &str, file: ColumnFile) -> Result<ColumnInfo, String> {
    let width = file.width.unwrap_or(120.);
    if width.is_nan() {
        return Err("a width is not a number".into());
    }
    Ok(ColumnInfo {
        column: super::PluginColumn::new(&format!("{plugin}/{}", file.id)),
        title: intern(&named(file.title)?),
        width: width.clamp(COLUMN_WIDTH.0, COLUMN_WIDTH.1),
        is_right: file.align == Align::Right,
        by_number: file.sort == Sort::Number,
        cache: file.cache,
    })
}

fn preview(file: PreviewFile) -> Result<Preview, String> {
    let extensions = extensions(&file.extensions);
    if extensions.is_empty() {
        return Err("a preview has no extensions".into());
    }
    Ok(Preview {
        extensions,
        replace: file.replace,
    })
}

fn extensions(list: &[String]) -> Vec<String> {
    let clean = |text: &String| text.trim_start_matches('.').to_lowercase();
    list.iter().map(clean).filter(|e| !e.is_empty()).collect()
}

// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The user's own part of the sidebar, as files.
//!
//! Every `.toml` file in the folder is an entry and every folder a category with more of them.
//! A number at the start of a name only sorts. A category can have a `category.toml` with
//! another name and an icon. The rules for writing are those of `menu_files`: only what changes
//! is touched, never half a file, and never something behind a link.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;
use toml_edit::DocumentMut;

use crate::custom_menu::{has_extension, shown_name, sort_key};
use crate::icon::Icon;
use crate::menu_files::{
    check_file_name, number, remove_key, rename_all, rename_free, set, slug, sorted_names,
    write_whole,
};
use crate::remote::Server;
use crate::server_files;
use crate::theme::COLORS;

/// More files than this are not a sidebar.
const MAX_FILES: usize = 1000;
const MAX_ENTRIES: usize = 200;
const MAX_FILE: u64 = 64 * 1024;
/// Name and icon of the category around it.
const CATEGORY: &str = "category.toml";
/// Between two built-in sections, so that categories fit in between.
const SECTION_STEP: u64 = 100;
const CHANGED: &str =
    "The sidebar was changed outside of usrfm, so nothing was done. You see the new state now.";
const HEADER: &str = "# A folder in the sidebar of usrfm. ~ is your home folder.\n";

type Result<T> = std::result::Result<T, String>;

/// What an entry leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Folder(PathBuf),
    Server(Box<Server>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub target: Target,
    /// None: the one that fits the folder.
    pub icon: Option<Icon>,
    /// One of `COLORS`.
    pub color: Option<&'static str>,
}

/// One file with an entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Below the folder of the sidebar.
    pub file: PathBuf,
    /// Also known if the file is broken.
    pub name: String,
    /// Or what is wrong with it.
    pub entry: Result<Entry>,
    /// Size and time, to notice changes.
    stamp: (u64, SystemTime),
}

impl Item {
    pub fn path(&self) -> Option<&Path> {
        match &self.entry.as_ref().ok()?.target {
            Target::Folder(path) => Some(path),
            Target::Server(_) => None,
        }
    }

    pub fn server(&self) -> Option<&Server> {
        match &self.entry.as_ref().ok()?.target {
            Target::Folder(_) => None,
            Target::Server(server) => Some(server),
        }
    }

    /// The folder of the category it is in.
    pub fn category(&self) -> Option<&str> {
        self.file.parent()?.to_str().filter(|dir| !dir.is_empty())
    }

    pub fn file_name(&self) -> &str {
        let name = self.file.file_name().and_then(|name| name.to_str());
        name.unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Category {
    /// Name of its folder.
    pub dir: String,
    pub name: String,
    pub icon: Option<Icon>,
    pub items: Vec<Item>,
    /// What is wrong with the folder or its `category.toml`.
    pub problem: Option<String>,
    /// The name is in `category.toml`.
    has_own_name: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Files {
    /// Without a category.
    pub items: Vec<Item>,
    pub categories: Vec<Category>,
    /// There are more entries than the sidebar shows.
    pub too_many: bool,
}

impl Files {
    pub fn category(&self, dir: &str) -> Option<&Category> {
        self.categories.iter().find(|category| category.dir == dir)
    }

    /// The entries of a category, or those without one.
    pub fn items_in(&self, category: Option<&str>) -> &[Item] {
        match category {
            None => &self.items,
            Some(dir) => self.category(dir).map_or(&[], |category| &category.items),
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &Item> {
        let inside = self.categories.iter().flat_map(|category| &category.items);
        self.items.iter().chain(inside)
    }

    pub fn find(&self, file: &Path) -> Option<&Item> {
        self.all().find(|item| item.file == file)
    }
}

// The files

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct EntryFile {
    name: Option<String>,
    path: Option<String>,
    /// The address of a server, instead of `path`. The rest is explained in `server_files`.
    url: Option<String>,
    sign_in: Option<String>,
    key_file: Option<String>,
    endpoint: Option<String>,
    region: Option<String>,
    access_key: Option<String>,
    path_style: Option<bool>,
    icon: Option<String>,
    color: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CategoryFile {
    name: Option<String>,
    icon: Option<String>,
}

fn find_icon(name: String) -> Result<Icon> {
    let icon = Icon::ALL.iter().copied().find(|icon| icon.name() == name);
    icon.ok_or_else(|| format!("unknown icon “{name}”"))
}

fn own_name(name: Option<String>) -> Option<String> {
    name.map(|name| name.trim().replace(['\n', '\r'], " "))
        .filter(|name| !name.is_empty())
}

/// `10-my-files.toml` as `my-files`.
fn default_name(file: &str) -> &str {
    let stem = file.len().saturating_sub(".toml".len());
    shown_name(file.get(..stem).unwrap_or(file))
}

pub fn parse(file: &str, text: &str, home: Option<&Path>) -> Result<Entry> {
    let entry: EntryFile =
        toml_edit::de::from_str(text).map_err(|error| error.message().to_string())?;
    let fields = server_files::Fields {
        sign_in: entry.sign_in,
        key_file: entry.key_file,
        endpoint: entry.endpoint,
        region: entry.region,
        access_key: entry.access_key,
        path_style: entry.path_style,
    };
    let target = match (entry.path, entry.url) {
        (Some(_), Some(_)) => return Err("has a “path” and a “url”, but only one can count".into()),
        (None, Some(url)) => Target::Server(Box::new(server_files::read(&url, fields)?)),
        (Some(_), None) if !fields.is_empty() => {
            return Err("has a “path” together with settings for servers".into());
        }
        (Some(path), None) => Target::Folder(full_path(&path, home)?),
        (None, None) => return Err("has no path".into()),
    };
    let color = |name: String| {
        let color = COLORS.into_iter().find(|color| *color == name);
        color.ok_or_else(|| format!("unknown color “{name}”"))
    };
    Ok(Entry {
        name: own_name(entry.name).unwrap_or_else(|| default_name(file).into()),
        target,
        icon: entry.icon.map(find_icon).transpose()?,
        color: entry.color.map(color).transpose()?,
    })
}

/// Only `~` is replaced. Everything else has to be a whole path.
pub fn full_path(text: &str, home: Option<&Path>) -> Result<PathBuf> {
    let in_home = text.strip_prefix('~').filter(|rest| {
        let rest = rest.chars().next();
        rest.is_none_or(std::path::is_separator)
    });
    let path = match (in_home, home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(std::path::is_separator)),
        _ => PathBuf::from(text),
    };
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("“{text}” is not a whole path, like ~/Projects"))
    }
}

/// As it is written into a file.
pub fn short_path(path: &Path, home: Option<&Path>) -> Result<String> {
    let text = path
        .to_str()
        .ok_or("The path of this folder is not valid text, so it cannot be saved.")?;
    let rest = home.and_then(|home| path.strip_prefix(home).ok()?.to_str());
    Ok(match rest {
        Some("") => "~".into(),
        Some(rest) => format!("~{}{rest}", std::path::MAIN_SEPARATOR),
        None => text.into(),
    })
}

/// The built-in sections from the settings, sorted and with a number like `100-personal`.
/// The numbers sort them together with the folders of the categories.
pub fn numbered(order: &[String], known: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut last = 0;
    let listed = order.iter().map(String::as_str);
    for name in listed.chain(known.iter().copied()) {
        let id = shown_name(name);
        if !known.contains(&id) || names.iter().any(|name| shown_name(name) == id) {
            continue;
        }
        let number = number(name).unwrap_or(last / SECTION_STEP * SECTION_STEP + SECTION_STEP);
        last = last.max(number);
        names.push(format!("{number}-{id}"));
    }
    names.sort_by_cached_key(|name| sort_key(name));
    names
}

/// Changes only what differs from `old`, so comments stay.
fn write(
    file: &str,
    text: &str,
    old: Option<&Entry>,
    new: &Entry,
    home: Option<&Path>,
) -> Result<String> {
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| error.message().to_string())?;
    if old.is_none_or(|old| old.name != new.name) {
        set(document.as_table_mut(), "name", new.name.as_str().into());
    }
    if old.is_none_or(|old| old.target != new.target) {
        match &new.target {
            Target::Folder(path) => {
                let path = short_path(path, home)?;
                set(document.as_table_mut(), "path", path.into());
            }
            Target::Server(server) => {
                let old = old.and_then(|old| match &old.target {
                    Target::Server(server) => Some(&**server),
                    Target::Folder(_) => None,
                });
                server_files::write(&mut document, old, server);
            }
        }
    }
    let icon = new.icon.map(Icon::name);
    if old.is_none_or(|old| old.icon != new.icon) {
        set_or_remove(&mut document, "icon", icon);
    }
    if old.is_none_or(|old| old.color != new.color) {
        set_or_remove(&mut document, "color", new.color);
    }
    let text = document.to_string();
    match parse(file, &text, home) {
        Ok(entry) if entry == *new => Ok(text),
        Ok(_) => Err("The entry cannot be written: its file would mean something else.".into()),
        Err(error) => Err(format!("The entry cannot be written: {error}")),
    }
}

fn set_or_remove(document: &mut DocumentMut, key: &str, value: Option<&str>) {
    match value {
        Some(value) => set(document.as_table_mut(), key, value.into()),
        None => remove_key(document, key),
    }
}

pub fn check_name(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("Type a name.".into());
    }
    let is_bad = name.chars().any(char::is_control);
    is_bad.then(|| "The name can only have one line.".into())
}

// The folder

/// The folder with all of it. It does not have to exist until something is added.
#[derive(Debug, Clone)]
pub struct Folder {
    root: PathBuf,
    home: Option<PathBuf>,
}

/// The files of one folder that are shown, in order, and all others in lower case.
struct Names {
    shown: Vec<String>,
    others: HashSet<String>,
}

fn io(error: std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => CHANGED.into(),
        _ => format!("The files of the sidebar cannot be changed: {error}"),
    }
}

impl Folder {
    pub fn new(root: PathBuf, home: Option<PathBuf>) -> Self {
        Self { root, home }
    }

    pub fn create(&self) -> std::io::Result<()> {
        fs::create_dir_all(&self.root)
    }

    pub fn full_path(&self, file: &Path) -> PathBuf {
        self.root.join(file)
    }

    // Reading

    /// A missing folder is an empty one.
    pub fn read(&self) -> Result<Files> {
        let mut files = Files::default();
        for name in self.names(Path::new(""))? {
            let data = fs::metadata(self.root.join(&name));
            if data.is_ok_and(|data| data.is_dir()) {
                files.categories.push(self.category(name));
            } else {
                files.items.extend(self.item(name.into()));
            }
        }
        let mut left = MAX_ENTRIES;
        let categories = files.categories.iter_mut();
        let lists = categories.map(|category| &mut category.items);
        for items in std::iter::once(&mut files.items).chain(lists) {
            files.too_many |= items.len() > left;
            items.truncate(left);
            left -= items.len();
        }
        Ok(files)
    }

    /// Everything that is not hidden, sorted.
    fn names(&self, dir: &Path) -> Result<Vec<String>> {
        let read = |error| format!("Cannot read {}: {error}", self.root.join(dir).display());
        let list = match fs::read_dir(self.root.join(dir)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            list => list.map_err(read)?,
        };
        let mut names = Vec::new();
        for file in list {
            if names.len() == MAX_FILES {
                return Err(format!(
                    "There are more than {MAX_FILES} files in {}.",
                    self.root.join(dir).display()
                ));
            }
            // Other names cannot be written into the settings, so they are left alone.
            if let Ok(name) = file.map_err(read)?.file_name().into_string()
                && !name.starts_with('.')
            {
                names.push(name);
            }
        }
        names.sort_by_cached_key(|name| sort_key(name));
        Ok(names)
    }

    fn category(&self, dir: String) -> Category {
        let mut category = Category {
            name: shown_name(&dir).into(),
            icon: None,
            items: Vec::new(),
            problem: None,
            has_own_name: false,
            dir,
        };
        let dir = Path::new(&category.dir);
        match self.names(dir) {
            Ok(names) => {
                let names = names.iter().filter(|name| *name != CATEGORY);
                category.items = names.filter_map(|name| self.item(dir.join(name))).collect();
            }
            Err(error) => category.problem = Some(error),
        }
        let text = match fs::read_to_string(self.root.join(dir).join(CATEGORY)) {
            Ok(text) => text,
            Err(_) => return category,
        };
        let read: Result<CategoryFile> =
            toml_edit::de::from_str(&text).map_err(|error| error.message().to_string());
        let icon = read.and_then(|file| {
            if let Some(name) = own_name(file.name) {
                category.name = name;
                category.has_own_name = true;
            }
            file.icon.map(find_icon).transpose()
        });
        match icon {
            Ok(icon) => category.icon = icon,
            Err(error) => category.problem = Some(format!("{CATEGORY}: {error}")),
        }
        category
    }

    /// None: not an entry.
    fn item(&self, file: PathBuf) -> Option<Item> {
        let name = file.file_name()?.to_str()?;
        if !has_extension(name, &["toml"]) {
            return None;
        }
        let full = self.root.join(&file);
        let own = fs::symlink_metadata(&full).ok()?;
        let text = match fs::metadata(&full) {
            Ok(data) if data.is_dir() => return None,
            Ok(data) if !data.is_file() || data.len() > MAX_FILE => {
                Err("the file is too large".into())
            }
            Ok(_) => fs::read_to_string(&full).map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };
        let entry = match &text {
            Ok(text) => parse(name, text, self.home.as_deref()),
            Err(error) => Err(error.clone()),
        };
        let shown = match &entry {
            Ok(entry) => entry.name.clone(),
            Err(_) => {
                // Often only one line is wrong.
                let document: Option<DocumentMut> = text.ok().and_then(|text| text.parse().ok());
                let own = document.and_then(|d| Some(d.get("name")?.as_str()?.to_string()));
                own_name(own).unwrap_or_else(|| default_name(name).into())
            }
        };
        Some(Item {
            name: shown,
            entry,
            stamp: (own.len(), own.modified().unwrap_or(SystemTime::UNIX_EPOCH)),
            file,
        })
    }

    // Writing

    /// The full path of the folder itself or a category, if it is not a link.
    fn dir(&self, category: Option<&str>) -> Result<PathBuf> {
        let Some(name) = category else {
            return Ok(self.root.clone());
        };
        let full = self.root.join(name);
        if fs::symlink_metadata(&full).map_err(io)?.is_symlink() {
            return Err(format!(
                "The category “{}” is a link to another folder. Change it there.",
                shown_name(name)
            ));
        }
        Ok(full)
    }

    /// Makes sure that `item` is still what the user sees.
    fn expect(&self, item: &Item) -> Result<PathBuf> {
        let full = self.dir(item.category())?.join(item.file_name());
        if self.item(item.file.clone()).as_ref() == Some(item) {
            Ok(full)
        } else {
            Err(CHANGED.into())
        }
    }

    fn entries(&self, category: Option<&str>) -> Result<Names> {
        let dir = Path::new(category.unwrap_or(""));
        let mut names = Names {
            shown: Vec::new(),
            others: HashSet::new(),
        };
        for name in self.names(dir)? {
            let is_entry = category.is_none() || name != CATEGORY;
            if is_entry && self.item(dir.join(&name)).is_some() {
                names.shown.push(name);
            } else {
                names.others.insert(name.to_lowercase());
            }
        }
        if category.is_some() {
            names.others.insert(CATEGORY.into());
        }
        Ok(names)
    }

    /// Adds an entry before the file `before`, or at the end.
    pub fn add(
        &self,
        category: Option<&str>,
        before: Option<&str>,
        entry: &Entry,
    ) -> Result<PathBuf> {
        self.create().map_err(io)?;
        let dir = self.dir(category)?;
        let name = format!("{}.toml", slug(&entry.name));
        let text = write(&name, "", None, entry, self.home.as_deref())?;
        let names = self.entries(category)?;
        let name = free_name(&name, 0, &names);
        let header = match entry.target {
            Target::Folder(_) => HEADER,
            Target::Server(_) => server_files::HEADER,
        };
        write_whole(
            &dir.join(&name),
            &(header.to_string() + &text),
            None,
            rename_free,
        )
        .map_err(io)?;
        let file = Path::new(category.unwrap_or("")).join(name);
        match (before, self.item(file.clone())) {
            (Some(before), Some(item)) => self.place(&item, category, Some(before)),
            _ => Ok(file),
        }
    }

    /// Moves an entry before the file `before` of a category, or to its end. Returns its new
    /// path. Other files only get a new number if there is no other way.
    pub fn place(
        &self,
        item: &Item,
        category: Option<&str>,
        before: Option<&str>,
    ) -> Result<PathBuf> {
        self.expect(item)?;
        self.dir(category)?;
        let dir = Path::new(category.unwrap_or(""));
        let own = item.file_name();
        let Names { mut shown, others } = self.entries(category)?;
        if item.category() == category {
            if before == Some(own) {
                return Ok(item.file.clone());
            }
            shown.retain(|name| name != own);
        }
        let at = match before {
            Some(before) => shown.iter().position(|name| name == before),
            None => Some(shown.len()),
        };
        let at = at.ok_or(CHANGED)?;
        shown.insert(at, own.into());
        let new = sorted_names(&shown, at, &others).ok_or("No free name was found.")?;
        // The moved file goes first, since it can come from another folder.
        let mut renames = vec![(item.file.clone(), dir.join(&new[at]))];
        for (ix, (old, new)) in shown.iter().zip(&new).enumerate() {
            if ix != at {
                renames.push((dir.join(old), dir.join(new)));
            }
        }
        renames.retain(|(old, new)| old != new);
        rename_all(&self.root, &renames).map_err(io)?;
        Ok(dir.join(&new[at]))
    }

    /// Writes the changes from the entry of `item` to `new` into its file.
    pub fn change(&self, item: &Item, new: &Entry) -> Result<()> {
        let full = self.expect(item)?;
        if let Some(problem) = check_name(&new.name) {
            return Err(problem);
        }
        let data = fs::symlink_metadata(&full).map_err(io)?;
        if data.is_symlink() {
            return Err("This entry is a link to another file. Change it there.".into());
        }
        let text = fs::read_to_string(&full).map_err(io)?;
        let old = item.entry.as_ref().ok();
        let new = write(item.file_name(), &text, old, new, self.home.as_deref())?;
        if new == text {
            return Ok(());
        }
        let rename = |from: &Path, to: &Path| fs::rename(from, to);
        write_whole(&full, &new, Some(data.permissions()), rename).map_err(io)
    }

    /// Removes an entry. Of a link, only the link.
    pub fn remove(&self, item: &Item) -> Result<()> {
        fs::remove_file(self.expect(item)?).map_err(io)
    }

    /// Adds a category behind the others and behind the number `last`. Returns its folder.
    pub fn add_category(&self, name: &str, icon: Option<Icon>, last: u64) -> Result<String> {
        if let Some(problem) = check_name(name) {
            return Err(problem);
        }
        self.create().map_err(io)?;
        let name = name.trim();
        let is_dir_name = check_file_name(name).is_none();
        let dir = if is_dir_name { name.into() } else { slug(name) };
        let names = Names {
            shown: self.names(Path::new(""))?,
            others: HashSet::new(),
        };
        let dir = free_name(&dir, last, &names);
        fs::create_dir(self.root.join(&dir)).map_err(io)?;
        let name = (!is_dir_name).then_some(name);
        if name.is_some() || icon.is_some() {
            self.write_category(&dir, name, icon)?;
        }
        Ok(dir)
    }

    /// Gives a category another name and icon. Returns its folder, which can be a new one.
    pub fn change_category(
        &self,
        category: &Category,
        name: &str,
        icon: Option<Icon>,
    ) -> Result<String> {
        if let Some(problem) = check_name(name) {
            return Err(problem);
        }
        self.expect_category(category)?;
        let name = name.trim();
        let is_new = name != category.name;
        let number = &category.dir[..category.dir.len() - shown_name(&category.dir).len()];
        let mut dir = format!("{number}{name}");
        // Without a number, names like “7 zip” would be read in another way.
        let fits_folder =
            check_file_name(name).is_none() && shown_name(&dir) == name && !dir.starts_with('.');
        let rename = is_new && !category.has_own_name && fits_folder;
        let write_name = is_new && !rename;
        let write = write_name || icon != category.icon;
        // A file that cannot be read is not written.
        if let Some(problem) = category.problem.clone().filter(|_| write) {
            return Err(problem);
        }
        if rename {
            let renames = [(PathBuf::from(&category.dir), PathBuf::from(&dir))];
            rename_all(&self.root, &renames).map_err(|error| match error.kind() {
                std::io::ErrorKind::AlreadyExists => "This name is taken.".into(),
                _ => io(error),
            })?;
        } else {
            dir = category.dir.clone();
        }
        if write {
            self.write_category(&dir, write_name.then_some(name), icon)?;
        }
        Ok(dir)
    }

    fn expect_category(&self, category: &Category) -> Result<()> {
        self.dir(Some(&category.dir))?;
        if self.category(category.dir.clone()) == *category {
            Ok(())
        } else {
            Err(CHANGED.into())
        }
    }

    fn write_category(&self, dir: &str, name: Option<&str>, icon: Option<Icon>) -> Result<()> {
        let path = self.root.join(dir).join(CATEGORY);
        let (text, rights) = match fs::symlink_metadata(&path) {
            Ok(data) if data.is_symlink() => {
                return Err(format!("{CATEGORY} is a link to another file."));
            }
            Ok(data) => (
                fs::read_to_string(&path).map_err(io)?,
                Some(data.permissions()),
            ),
            Err(_) => (String::new(), None),
        };
        let mut document: DocumentMut = text
            .parse()
            .map_err(|error: toml_edit::TomlError| error.message().to_string())?;
        if name.is_some() {
            set_or_remove(&mut document, "name", name);
        }
        set_or_remove(&mut document, "icon", icon.map(Icon::name));
        let rename = |from: &Path, to: &Path| fs::rename(from, to);
        write_whole(&path, &document.to_string(), rights, rename).map_err(io)
    }

    /// Removes a category with its entries. Of a link, only the link. Does nothing if there
    /// are other files in it.
    pub fn remove_category(&self, category: &Category) -> Result<()> {
        let full = self.root.join(&category.dir);
        if self.category(category.dir.clone()) != *category {
            return Err(CHANGED.into());
        }
        if fs::symlink_metadata(&full).map_err(io)?.is_symlink() {
            // Windows has another kind of link for folders.
            let removed = fs::remove_file(&full).or_else(|_| fs::remove_dir(&full));
            return removed.map_err(io);
        }
        let mut own: HashSet<PathBuf> = category
            .items
            .iter()
            .map(|item| full.join(item.file_name()))
            .collect();
        own.insert(full.join(CATEGORY));
        for file in fs::read_dir(&full).map_err(io)? {
            if !own.contains(&file.map_err(io)?.path()) {
                return Err(format!(
                    "There are other files in {}, so it was not removed.",
                    full.display()
                ));
            }
        }
        for file in own {
            match fs::remove_file(file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(io(error));
                }
                _ => {}
            }
        }
        fs::remove_dir(full).map_err(io)
    }

    /// Renames the folders of categories, so that all sections are sorted like `names`. The one
    /// at `moved` was moved there. Only those that are a folder are renamed, the others just get
    /// their new name.
    pub fn arrange(
        &self,
        names: &[String],
        moved: usize,
        is_folder: impl Fn(usize) -> bool,
    ) -> Result<Vec<String>> {
        let others = self.names(Path::new(""))?.into_iter();
        let others = others.filter(|name| !names.contains(name));
        let others = others.map(|name| name.to_lowercase()).collect();
        let new = sorted_names(names, moved, &others).ok_or("No free name was found.")?;
        let mut renames = Vec::new();
        for (ix, (old, new)) in names.iter().zip(&new).enumerate() {
            if old != new && is_folder(ix) {
                renames.push((old.into(), new.into()));
            }
        }
        rename_all(&self.root, &renames).map_err(io)?;
        Ok(new)
    }
}

/// `name` with the next number behind all others and behind `last`.
fn free_name(name: &str, last: u64, names: &Names) -> String {
    let numbers = names.shown.iter().filter_map(|name| number(name));
    let last = numbers.max().unwrap_or(0).max(last);
    let mut next = (last / 10).saturating_add(1).saturating_mul(10);
    let is_taken = |new: &str| {
        let new = new.to_lowercase();
        names.others.contains(&new) || names.shown.iter().any(|name| name.to_lowercase() == new)
    };
    while is_taken(&format!("{next}-{name}")) && next < u64::MAX {
        next += 1;
    }
    format!("{next}-{name}")
}

#[cfg(test)]
#[path = "sidebar_files_tests.rs"]
mod tests;

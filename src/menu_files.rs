// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Changes the files of the right-click menu, for the editor on the settings page.
//! `custom_menu` says what the files mean.
//!
//! Nothing outside the menu folder is ever written or deleted: links are moved and removed
//! as links, and never followed.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, Metadata, Permissions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use toml_edit::{Array, Decor, DocumentMut, Item as TomlItem, Key, Table, Value};

use crate::custom_menu::{
    BuiltIn, Entry, MAX_DEPTH, MAX_ENTRIES, Run, ShowFor, has_extension, parse_entry, read_entry,
    script_name, script_stem, shown_name, sort_key, split_number,
};

/// With more files than this, the folder is not a menu.
const MAX_FILES: usize = 2000;
/// Longest name of a submenu or script, in bytes. File systems allow 255.
const MAX_NAME: usize = 200;
/// Longest part of an entry's name in its file name.
const MAX_SLUG: usize = 40;
/// Between two entries, so that others fit in without new numbers.
const STEP: u64 = 10;
const SEPARATOR: &str = "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\n";

#[derive(Debug)]
pub enum Error {
    /// The files are no longer as they were read.
    Changed,
    /// A link, or something that is only reached through one.
    Link,
    TooDeep,
    Other(String),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Changed => write!(
                f,
                "This was changed outside of this page, so nothing was done. You see the new state now."
            ),
            Self::Link => write!(
                f,
                "This is a link to a place outside the menu folder. Change it there."
            ),
            Self::TooDeep => write!(f, "Submenus can only be {MAX_DEPTH} levels deep."),
            Self::Other(text) => write!(f, "{text}"),
            Self::Io(error) => write!(f, "The menu folder cannot be changed: {error}"),
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::Changed,
            _ => Self::Io(error),
        }
    }
}

/// One line of the menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Below the menu folder.
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    /// Where it points to, if it is a link.
    pub link: Option<PathBuf>,
    /// Size and time of a file, to notice changes.
    stamp: Option<(u64, SystemTime)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Submenu {
        /// Empty for a link.
        items: Vec<Item>,
        /// Files in the folder that are not part of the menu.
        others: usize,
    },
    Entry(Entry),
    /// Says what is wrong.
    Broken(String),
}

impl Item {
    pub fn is_separator(&self) -> bool {
        matches!(&self.kind, Kind::Entry(entry) if entry.run == Run::BuiltIn(BuiltIn::Separator))
    }

    pub fn is_submenu(&self) -> bool {
        matches!(self.kind, Kind::Submenu { .. })
    }

    /// How many entries and other files are inside, on all levels. Separators do not count.
    pub fn count(&self) -> (usize, usize) {
        let Kind::Submenu { items, others } = &self.kind else {
            return (0, 0);
        };
        items.iter().fold((0, *others), |(entries, others), item| {
            let (inside, more) = item.count();
            let own = usize::from(!item.is_separator() && !item.is_submenu());
            (entries + own + inside, others + more)
        })
    }

    /// Levels of submenus, with this one.
    pub fn height(&self) -> usize {
        match &self.kind {
            Kind::Submenu { items, .. } => 1 + items.iter().map(Self::height).max().unwrap_or(0),
            _ => 0,
        }
    }
}

/// Finds the item with this path.
pub fn find<'a>(items: &'a [Item], path: &Path) -> Option<&'a Item> {
    let item = items.iter().find(|item| path.starts_with(&item.path))?;
    match &item.kind {
        _ if item.path == path => Some(item),
        Kind::Submenu { items, .. } => find(items, path),
        _ => None,
    }
}

/// The menu as it is on the disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    pub items: Vec<Item>,
    /// There are more entries than the menu shows.
    pub too_many: bool,
}

/// Old and new paths, both below the menu folder.
#[derive(Debug, Default)]
pub struct Renames(Vec<(PathBuf, PathBuf)>);

impl Renames {
    /// Where the file at `path` is now.
    pub fn follow(&self, path: &Path) -> PathBuf {
        let around = self.0.iter().filter(|(old, _)| path.starts_with(old));
        // A file can move out of a folder that gets a new name at the same time.
        match around.max_by_key(|(old, _)| old.components().count()) {
            Some((old, new)) => match path.strip_prefix(old) {
                Ok(rest) if rest.as_os_str().is_empty() => new.clone(),
                Ok(rest) => new.join(rest),
                Err(_) => path.into(),
            },
            None => path.into(),
        }
    }
}

/// What is wrong with an entry, next to the field where it is wrong.
#[derive(Debug, Default, PartialEq)]
pub struct Problems {
    pub name: Option<String>,
    pub command: Option<String>,
    pub extensions: Option<String>,
}

pub fn check(entry: &Entry) -> Problems {
    let mut problems = Problems::default();
    if entry.name.trim().is_empty() {
        problems.name = Some("Give the entry a name.".into());
    }
    if let Run::Command(command) = &entry.run {
        let glued = |arg: &&String| arg.contains("{paths}") && *arg != "{paths}";
        problems.command = match command.first().map(String::as_str) {
            None | Some("") => Some("Type the program to start.".into()),
            Some("{paths}") => Some("Start with a program. {paths} are only the files.".into()),
            Some(_) => command.iter().find(glued).map(|arg| {
                format!(
                    "{{paths}} can be many files, so it needs a space on both sides, not “{arg}”."
                )
            }),
        };
    }
    // Only the last part of a file name counts, so these would never fit.
    if let Some(extension) = entry.extensions.iter().find(|e| e.contains('.')) {
        let last = extension.rsplit('.').next().unwrap_or_default();
        problems.extensions = Some(format!(
            "Only the last part counts: “{last}” instead of “{extension}”."
        ));
    }
    problems
}

/// What is wrong with the name of a submenu or script. Both are file names.
pub fn check_file_name(name: &str) -> Option<String> {
    let name = name.trim();
    let forbidden = if cfg!(windows) { "<>:\"/\\|?*" } else { "/" };
    if name.is_empty() {
        return Some("Type a name.".into());
    }
    if let Some(char) = name.chars().find(|char| forbidden.contains(*char)) {
        return Some(format!("The name cannot contain {char}"));
    }
    if name.chars().any(char::is_control) || (cfg!(windows) && name.ends_with('.')) {
        return Some("Folders cannot have this name.".into());
    }
    (name.len() > MAX_NAME).then(|| "The name is too long.".into())
}

/// The folder with the files of the menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    /// Without links.
    root: PathBuf,
}

impl Folder {
    pub fn open(dir: &Path) -> io::Result<Self> {
        let root = dir.canonicalize()?;
        Ok(Self { root })
    }

    // Reading

    pub fn tree(&self) -> Result<Tree, Error> {
        let mut left = MAX_FILES;
        let (items, _) = self.items(Path::new(""), &mut left)?;
        let count: usize = items.iter().map(count_all).sum();
        Ok(Tree {
            items,
            too_many: count > MAX_ENTRIES,
        })
    }

    /// The items of a folder and the number of other files.
    fn items(&self, dir: &Path, left: &mut usize) -> Result<(Vec<Item>, usize), Error> {
        let mut names: Vec<OsString> = Vec::new();
        for file in fs::read_dir(self.root.join(dir))? {
            *left = left
                .checked_sub(1)
                .ok_or_else(|| Error::Other(format!("There are more than {MAX_FILES} files.")))?;
            names.push(file?.file_name());
        }
        names.sort_by_cached_key(|name| sort_key(&name.to_string_lossy()));
        let all = names.len();
        let mut items = Vec::new();
        for name in names {
            items.extend(self.item(dir.join(name), left)?);
        }
        let others = all - items.len();
        Ok((items, others))
    }

    /// None: not part of the menu.
    fn item(&self, path: PathBuf, left: &mut usize) -> Result<Option<Item>, Error> {
        let full = self.root.join(&path);
        let file = file_name(&path);
        if file.starts_with('.') {
            return Ok(None);
        }
        let own = fs::symlink_metadata(&full)?;
        let link = own.is_symlink().then(|| fs::read_link(&full)).transpose()?;
        let item = |name: &str, kind| {
            // The time of a folder also changes when something else in it does.
            let is_menu = matches!(kind, Kind::Submenu { .. });
            let time = own.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Ok(Some(Item {
                name: name.into(),
                kind,
                link: link.clone(),
                stamp: (!is_menu).then_some((own.len(), time)),
                path: path.clone(),
            }))
        };
        let data = match fs::metadata(&full) {
            Ok(data) => data,
            Err(error) => return item(&file, Kind::Broken(error.to_string())),
        };
        if data.is_dir() {
            if path.components().count() > MAX_DEPTH {
                return item(&file, Kind::Broken(Error::TooDeep.to_string()));
            }
            // Like in the menu, which does not check folders for this.
            let (items, others) = match link {
                Some(_) => (Vec::new(), 0),
                None => match self.items(&path, left) {
                    Ok(found) => found,
                    Err(Error::Io(error)) => {
                        return item(&file, Kind::Broken(error.to_string()));
                    }
                    Err(error) => return Err(error),
                },
            };
            return item(shown_name(&file), Kind::Submenu { items, others });
        }
        match read_entry(&file, full, &data) {
            None => Ok(None),
            Some(Ok(entry)) => item(&entry.name.clone(), Kind::Entry(entry)),
            Some(Err(error)) => item(&file, Kind::Broken(error)),
        }
    }

    /// Makes sure that `item` is still what the user sees.
    fn expect(&self, item: &Item) -> Result<(), Error> {
        self.inside(&item.path)?;
        let now = self.item(item.path.clone(), &mut MAX_FILES.clone())?;
        if now.as_ref() == Some(item) {
            Ok(())
        } else {
            Err(Error::Changed)
        }
    }

    /// The path for the system. Only for opening it, not for changes.
    pub fn full_path(&self, path: &Path) -> PathBuf {
        self.root.join(path)
    }

    /// The full path, if no link leads to it. It can still be a link itself.
    fn inside(&self, path: &Path) -> Result<PathBuf, Error> {
        let Some(name) = path.file_name() else {
            return Err(Error::Link);
        };
        Ok(self.dir(path.parent().unwrap_or(Path::new("")))?.join(name))
    }

    /// The full path of a real folder in the menu folder, or of the menu folder itself.
    fn dir(&self, path: &Path) -> Result<PathBuf, Error> {
        let plain = path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        let full = if path.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.root.join(path)
        };
        if !plain || full.canonicalize()? != full {
            return Err(Error::Link);
        }
        Ok(full)
    }

    /// The text of an entry, to edit it.
    pub fn text(&self, path: &Path) -> Result<String, Error> {
        let full = self.inside(path)?;
        if fs::symlink_metadata(&full)?.is_symlink() {
            return Err(Error::Link);
        }
        Ok(fs::read_to_string(full)?)
    }

    // Writing

    /// Writes the changes from `old` to `new` into the file. `seen` is its text when `old`
    /// was read.
    pub fn save_entry(
        &self,
        path: &Path,
        seen: &str,
        old: &Entry,
        new: &Entry,
    ) -> Result<(), Error> {
        if self.text(path)? != seen {
            return Err(Error::Changed);
        }
        let text = write_entry(&file_name(path), seen, Some(old), new)?;
        if text == seen {
            return Ok(());
        }
        let full = self.inside(path)?;
        let rights = fs::metadata(&full)?.permissions();
        Ok(write_whole(&full, &text, Some(rights), |new, full| {
            fs::rename(new, full)
        })?)
    }

    /// Adds a file for `entry` behind the numbered files in `dir`.
    pub fn add_entry(&self, dir: &Path, entry: &Entry) -> Result<PathBuf, Error> {
        let name = format!("{}.toml", slug(&entry.name));
        let text = write_entry(&name, "", None, entry)?;
        self.add_file(dir, &name, &text)
    }

    pub fn add_separator(&self, dir: &Path) -> Result<PathBuf, Error> {
        self.add_file(dir, "separator.toml", SEPARATOR)
    }

    pub fn add_submenu(&self, dir: &Path, name: &str) -> Result<PathBuf, Error> {
        if dir.components().count() >= MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        if let Some(problem) = check_file_name(name) {
            return Err(Error::Other(problem));
        }
        let name = self.name_at_end(dir, name.trim())?;
        // Fails if there is one already.
        fs::create_dir(self.dir(dir)?.join(&name))?;
        Ok(dir.join(name))
    }

    fn add_file(&self, dir: &Path, name: &str, text: &str) -> Result<PathBuf, Error> {
        let name = self.name_at_end(dir, name)?;
        let full = self.dir(dir)?.join(&name);
        write_whole(&full, text, None, rename_free)?;
        Ok(dir.join(name))
    }

    /// `name` with the next number.
    fn name_at_end(&self, dir: &Path, name: &str) -> Result<String, Error> {
        let mut used = HashSet::new();
        let mut last = 0;
        for file in fs::read_dir(self.dir(dir)?)? {
            let file = file?.file_name().to_string_lossy().into_owned();
            last = last.max(number(&file).unwrap_or(0));
            used.insert(file.to_lowercase());
        }
        let mut next = (last / STEP).saturating_add(1).saturating_mul(STEP);
        loop {
            let name = format!("{next}-{name}");
            if !used.contains(&name.to_lowercase()) {
                return Ok(name);
            }
            next = next.checked_add(1).ok_or_else(|| {
                Error::Other("The numbers of the files are too large.".to_string())
            })?;
        }
    }

    /// Moves `item` into the folder `dir`, before the file `before` or to the end. Other files
    /// only get a new number if there is no other way.
    pub fn place(&self, item: &Item, dir: &Path, before: Option<&OsStr>) -> Result<Renames, Error> {
        self.expect(item)?;
        if dir.starts_with(&item.path) {
            return Err(Error::Other("A submenu cannot be inside itself.".into()));
        }
        if item.is_submenu() && dir.components().count() + item.height() > MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        let own = item.path.file_name().unwrap_or_default();
        let mut files = Files::read(self, dir)?;
        if item.path.parent() == Some(dir) {
            if before == Some(own) {
                return Ok(Renames::default());
            }
            files.names.retain(|name| name != own);
        }
        let at = match before {
            Some(before) => files.names.iter().position(|name| name == before),
            None => Some(files.names.len()),
        };
        let at = at.ok_or(Error::Changed)?;
        files.names.insert(at, own.into());
        self.arrange(item, dir, at, &file_name(&item.path), files)
    }

    /// Gives a submenu or script another name. It keeps its place.
    pub fn rename(&self, item: &Item, name: &str) -> Result<Renames, Error> {
        self.expect(item)?;
        let name = name.trim();
        if let Some(problem) = check_file_name(name) {
            return Err(Error::Other(problem));
        }
        let file = file_name(&item.path);
        let is_script = !item.is_submenu();
        let stem = if is_script { script_stem(&file) } else { &file };
        let shown = |file: &str| -> String {
            let name = if is_script {
                script_name(file)
            } else {
                shown_name(file)
            };
            name.into()
        };
        let number = &stem[..stem.len() - shown_name(stem).len()];
        let mut new = format!("{number}{name}{}", &file[stem.len()..]);
        // Without a number, a name like “7 zip” or “.net” would be read in another way.
        if number.is_empty() && (shown(&new) != name || new.starts_with('.')) {
            new = format!("0-{new}");
        }
        if shown(&new) != name || (is_script && has_extension(&new, &["toml"])) {
            let text = "The end of this name looks like a file type. Use another one.";
            return Err(Error::Other(text.into()));
        }
        let dir = item.path.parent().unwrap_or(Path::new(""));
        let files = Files::read(self, dir)?;
        let own = item.path.file_name();
        let at = files.names.iter().position(|name| Some(&**name) == own);
        self.arrange(item, dir, at.ok_or(Error::Changed)?, &new, files)
    }

    /// Renames the files in `dir`, so that they are sorted like `files`. `item` is the one at
    /// `at` and gets the name `name`, maybe with another number.
    fn arrange(
        &self,
        item: &Item,
        dir: &Path,
        at: usize,
        name: &str,
        files: Files,
    ) -> Result<Renames, Error> {
        let mut names: Vec<_> = files
            .names
            .iter()
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names[at] = name.into();
        let new = sorted_names(&names, at, &files.others)
            .ok_or_else(|| Error::Other("No free name was found for this file.".into()))?;
        let mut renames = Vec::new();
        for (ix, (old, new)) in files.names.iter().zip(new).enumerate() {
            let from = if ix == at {
                item.path.clone()
            } else {
                dir.join(old)
            };
            let to = dir.join(&new);
            if from == to {
                continue;
            }
            if old.to_str().is_none() {
                return Err(Error::Other(format!(
                    "Rename “{}” by hand. Its name is not valid text.",
                    old.to_string_lossy()
                )));
            }
            // The moved file goes first: its folder can be one of the others.
            if ix == at {
                renames.insert(0, (from, to));
            } else {
                renames.push((from, to));
            }
        }
        self.dir(dir)?;
        rename_all(&self.root, &renames)?;
        Ok(Renames(renames))
    }

    /// Deletes an item for good, a submenu with everything in it. Of a link, only the link.
    pub fn remove(&self, item: &Item) -> Result<(), Error> {
        self.expect(item)?;
        let full = self.inside(&item.path)?;
        let data = fs::symlink_metadata(&full)?;
        if data.is_dir() {
            // Does not follow links inside.
            fs::remove_dir_all(&full)?;
        } else if cfg!(windows) && data.is_symlink() && full.is_dir() {
            fs::remove_dir(&full)?;
        } else {
            fs::remove_file(&full)?;
        }
        Ok(())
    }
}

fn count_all(item: &Item) -> usize {
    match &item.kind {
        // The menu does not have empty ones.
        Kind::Submenu { items, .. } if items.is_empty() => 0,
        Kind::Submenu { items, .. } => 1 + items.iter().map(count_all).sum::<usize>(),
        _ => 1,
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The content of one folder.
struct Files {
    /// Part of the menu, in its order.
    names: Vec<OsString>,
    /// All others, in lower case.
    others: HashSet<String>,
}

impl Files {
    fn read(folder: &Folder, dir: &Path) -> Result<Self, Error> {
        folder.dir(dir)?;
        let (items, _) = folder.items(dir, &mut MAX_FILES.clone())?;
        let names: Vec<OsString> = items
            .iter()
            .filter_map(|item| item.path.file_name().map(OsStr::to_owned))
            .collect();
        let mut others = HashSet::new();
        for file in fs::read_dir(folder.root.join(dir))? {
            let file = file?.file_name();
            if !names.contains(&file) {
                others.insert(file.to_string_lossy().to_lowercase());
            }
        }
        Ok(Self { names, others })
    }
}

// Names

pub fn number(file: &str) -> Option<u64> {
    split_number(file).map(|(number, _)| number.parse().unwrap_or(u64::MAX))
}

/// `10-Name` with another number. Keeps the space or hyphen, and zeros at the start.
fn with_number(file: &str, new: u64) -> String {
    match split_number(file) {
        Some((old, _)) => format!("{new:0width$}{}", &file[old.len()..], width = old.len()),
        None => format!("{new}-{file}"),
    }
}

/// Changes as few numbers as possible, so that the names are sorted as they are given. The one
/// at `moved` changes first. No name is in `taken`, which is in lower case.
pub fn sorted_names(
    names: &[String],
    moved: usize,
    taken: &HashSet<String>,
) -> Option<Vec<String>> {
    let is_free = |name: &str| !taken.contains(&name.to_lowercase());
    let fits = |names: &[String]| {
        let mut seen = HashSet::new();
        names.is_sorted_by(|a, b| sort_key(a) < sort_key(b))
            && names
                .iter()
                .all(|name| is_free(name) && seen.insert(name.to_lowercase()))
    };
    if fits(names) {
        return Some(names.to_vec());
    }

    // Often the gap between two numbers is enough.
    let before = match moved {
        0 => Some(0),
        _ => number(&names[moved - 1]),
    };
    if let Some(before) = before {
        let after = names.get(moved + 1).and_then(|name| number(name));
        let middle = match after {
            Some(after) => before + after.saturating_sub(before) / 2,
            None => (before / STEP).saturating_add(1).saturating_mul(STEP),
        };
        for number in [Some(middle), Some(before), after].into_iter().flatten() {
            let mut new = names.to_vec();
            new[moved] = with_number(&names[moved], number);
            if fits(&new) {
                return Some(new);
            }
        }
    }

    // Files without a number come last, so those before the moved one need a number too.
    let needs_number = |ix: usize| ix == moved || (ix < moved && number(&names[ix]).is_none());
    let mut new: Vec<String> = Vec::new();
    let mut last = 0;
    for (ix, name) in names.iter().enumerate() {
        let is_behind = new
            .last()
            .is_none_or(|before| sort_key(before) < sort_key(name));
        if !needs_number(ix) && is_behind {
            last = number(name).unwrap_or(last);
            new.push(name.clone());
            continue;
        }
        let rest = names.iter().enumerate().skip(ix + 1);
        let kept = rest.filter(|(ix, _)| !needs_number(*ix));
        let next = kept
            .filter_map(|(at, name)| Some((at, number(name)?)))
            .find(|(_, number)| *number > last);
        let step = match next {
            Some((at, next)) => ((next - last) / (at - ix + 1) as u64).clamp(1, STEP),
            None => STEP,
        };
        last = last.saturating_add(step);
        while !is_free(&with_number(name, last)) && last < u64::MAX {
            last += 1;
        }
        new.push(with_number(name, last));
    }
    if fits(&new) {
        return Some(new);
    }

    // Very large numbers, for example dates. Starts over.
    let mut last = 0;
    let new: Vec<_> = names
        .iter()
        .map(|name| {
            last += STEP;
            while !is_free(&with_number(name, last)) {
                last += 1;
            }
            with_number(name, last)
        })
        .collect();
    fits(&new).then_some(new)
}

/// `Resize to 50 %` as `resize-to-50`.
pub fn slug(name: &str) -> String {
    let mut slug = String::new();
    for char in name.to_lowercase().chars() {
        if char.is_alphanumeric() {
            slug.push(char);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.chars().count() >= MAX_SLUG {
            break;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "entry" } else { slug }.into()
}

// Files

/// Writes a hidden file next to `path` first, so there is never half a file. The menu ignores
/// it. `rename` then gives it its name.
pub fn write_whole(
    path: &Path,
    text: &str,
    rights: Option<Permissions>,
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let new = hidden_name(path);
    let mut file = File::options().write(true).create_new(true).open(&new)?;
    let mut written = file.write_all(text.as_bytes());
    if let Some(rights) = rights {
        written = written.and_then(|()| file.set_permissions(rights));
    }
    written = written.and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| rename(&new, path));
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

/// Short, since `path` can already have the longest possible name.
fn hidden_name(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".usrfm-{}-{count}.new", std::process::id()))
}

fn data(path: &Path) -> Option<Metadata> {
    fs::symlink_metadata(path).ok()
}

/// Like `fs::rename`, but never replaces a file.
pub fn rename_free(from: &Path, to: &Path) -> io::Result<()> {
    if data(to).is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

/// Renames files below `root`, all or none. The first one can come from another folder.
pub fn rename_all(root: &Path, renames: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    let mut left: Vec<_> = renames
        .iter()
        .map(|(from, to)| (root.join(from), root.join(to)))
        .collect();
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut run = || -> io::Result<()> {
        if let Some((from, to)) = left.first_mut()
            && from.parent() != to.parent()
        {
            let waiting = hidden_name(to);
            rename_free(from, &waiting)?;
            done.push((from.clone(), waiting.clone()));
            *from = waiting;
        }
        while !left.is_empty() {
            let free = left.iter().position(|(_, to)| data(to).is_none());
            if let Some(ix) = free {
                let (from, to) = left.remove(ix);
                rename_free(&from, &to)?;
                done.push((from, to));
                continue;
            }
            // Each one waits for the name of another, or a name differs only in its case.
            let is_waiting = |path: &Path| file_name(path).starts_with(".usrfm-");
            let Some(ix) = left.iter().position(|(from, _)| !is_waiting(from)) else {
                return Err(io::ErrorKind::AlreadyExists.into());
            };
            let from = &mut left[ix].0;
            let waiting = hidden_name(from);
            rename_free(from, &waiting)?;
            done.push((from.clone(), waiting.clone()));
            *from = waiting;
        }
        Ok(())
    };
    let result = run();
    if result.is_err() {
        for (from, to) in done.into_iter().rev() {
            let _ = rename_free(&to, &from);
        }
    }
    result
}

// The text of an entry

/// Changes only what differs between `old` and `new`, so comments and other keys stay.
fn write_entry(file: &str, text: &str, old: Option<&Entry>, new: &Entry) -> Result<String, Error> {
    let other = |error: String| Error::Other(format!("The entry cannot be written: {error}"));
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| other(error.message().into()))?;
    let differs = |same: fn(&Entry, &Entry) -> bool| old.is_none_or(|old| !same(old, new));
    if differs(|old, new| old.name == new.name) {
        set(document.as_table_mut(), "name", new.name.as_str().into());
    }
    if differs(|old, new| old.run == new.run) {
        let table = document.as_table_mut();
        match &new.run {
            Run::Command(command) => {
                replace_key(table, "action", "command");
                set_list(table, "command", command);
            }
            Run::BuiltIn(action) => {
                replace_key(table, "command", "action");
                set(table, "action", action.name().into());
            }
            Run::Script(_) => return Err(other("it is a script".into())),
        }
    }
    if differs(|old, new| old.icon == new.icon) {
        match new.icon {
            Some(icon) => set(document.as_table_mut(), "icon", icon.name().into()),
            None => remove_key(&mut document, "icon"),
        }
    }
    if differs(|old, new| old.show_for == new.show_for) {
        match new.show_for {
            ShowFor::Any => remove_key(&mut document, "show_for"),
            some => set(document.as_table_mut(), "show_for", some.name().into()),
        }
    }
    if differs(|old, new| old.extensions == new.extensions) {
        if new.extensions.is_empty() {
            remove_key(&mut document, "extensions");
        } else {
            set_list(document.as_table_mut(), "extensions", &new.extensions);
        }
    }
    let text = document.to_string();
    // The menu has to read exactly what the user chose.
    match parse_entry(file, &text) {
        Ok(entry) if entry == *new => Ok(text),
        Ok(_) => Err(other("its file has other content".into())),
        Err(error) => Err(other(error)),
    }
}

pub fn set(table: &mut Table, key: &str, mut value: Value) {
    match table.get_mut(key).and_then(TomlItem::as_value_mut) {
        Some(old) => {
            // Keeps a comment behind the value.
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(key, TomlItem::Value(value));
        }
    }
}

fn set_list(table: &mut Table, key: &str, new: &[String]) {
    if table.get(key).and_then(TomlItem::as_array).is_none() {
        set(table, key, Value::Array(Array::new()));
    }
    let Some(list) = table.get_mut(key).and_then(TomlItem::as_array_mut) else {
        return;
    };
    while list.len() > new.len() {
        list.remove(list.len() - 1);
    }
    for (ix, text) in new.iter().enumerate() {
        match list.get(ix) {
            Some(old) if old.as_str() == Some(text) => {}
            Some(_) => {
                list.replace(ix, text.as_str());
            }
            None => list.push(text.as_str()),
        }
    }
}

/// Renames a key at its place. The comments around it stay, the value is replaced later.
fn replace_key(table: &mut Table, old: &str, new: &str) {
    if !table.contains_key(old) {
        return;
    }
    let keys: Vec<String> = table.iter().map(|(key, _)| key.into()).collect();
    for name in keys {
        let Some((mut key, mut item)) = table.remove_entry(&name) else {
            continue;
        };
        if name == old {
            key = Key::new(new).with_leaf_decor(key.leaf_decor().clone());
            let mut value = Value::from("");
            if let Some(old) = item.as_value() {
                *value.decor_mut() = old.decor().clone();
            }
            item = TomlItem::Value(value);
        }
        table.insert_formatted(&key, item);
    }
}

/// Removes a key. Comments above and behind it move to what follows.
pub fn remove_key(document: &mut DocumentMut, name: &str) {
    let table = document.as_table_mut();
    let keys = table.iter().map(|(key, _)| key.to_string());
    let next = keys.skip_while(|key| key != name).nth(1);
    let Some((key, item)) = table.remove_entry(name) else {
        return;
    };
    let text = |raw: Option<&toml_edit::RawString>| {
        let text = raw.and_then(|raw| raw.as_str());
        text.unwrap_or_default().to_string()
    };
    let mut comments = text(key.leaf_decor().prefix());
    if !comments.contains('#') {
        comments.clear();
    }
    let behind = item.as_value().map(|value| text(value.decor().suffix()));
    let behind = behind.unwrap_or_default();
    if behind.contains('#') {
        comments += &format!("{}\n", behind.trim());
    }
    if comments.is_empty() {
        return;
    }
    let next = next.and_then(|next| table.key_mut(&next).map(|key| (next, key)));
    match next {
        Some((_, mut key)) => {
            let own = text(key.leaf_decor().prefix());
            let suffix = text(key.leaf_decor().suffix());
            *key.leaf_decor_mut() = Decor::new(comments + &own, suffix);
        }
        None => {
            let own = text(Some(document.trailing()));
            document.set_trailing(comments + &own);
        }
    }
}

#[cfg(test)]
#[path = "menu_files_tests.rs"]
mod tests;

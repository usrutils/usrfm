// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The right-click menu, built from the files of a folder.
//!
//! Every folder is a submenu and every `.toml` file an entry. An executable file is an entry
//! too and gets the selected paths as arguments. The files are sorted by name; a number at
//! the start only sorts and is not shown.

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::{fs, process};

use gpui::{App, SharedString, Window};
use serde::Deserialize;

use crate::archive;
use crate::icon::Icon;
use crate::launch;
use crate::menu::{self, Item};

/// Submenus inside each other.
pub const MAX_DEPTH: usize = 5;
pub const MAX_ENTRIES: usize = 200;
/// Larger files are not entries.
const MAX_FILE: u64 = 64 * 1024;

/// What a new user finds in the folder. The gaps in the numbers leave room for own entries.
const STANDARD: &[(&str, &str)] = &[
    (
        "05-New/10-folder.toml",
        r#"# Makes a folder and lets you type its name.
name = "Folder"
action = "new-folder"
icon = "folder"
show_for = "empty"
"#,
    ),
    (
        "05-New/15-separator.toml",
        "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\nshow_for = \"empty\"\n",
    ),
    (
        "05-New/20-text-file.toml",
        r#"# Makes an empty text file.
name = "Text file"
action = "new-text-file"
icon = "text"
show_for = "empty"
"#,
    ),
    (
        "05-New/25-markdown-file.toml",
        r#"# Makes an empty Markdown file.
name = "Markdown file"
action = "new-markdown-file"
icon = "text"
show_for = "empty"
"#,
    ),
    (
        "05-New/30-document.toml",
        r#"# Makes an empty OpenDocument text for LibreOffice, Word and others.
name = "Document"
action = "new-document"
icon = "documents"
show_for = "empty"
"#,
    ),
    (
        "05-New/35-spreadsheet.toml",
        r#"# Makes an empty OpenDocument spreadsheet.
name = "Spreadsheet"
action = "new-spreadsheet"
icon = "documents"
show_for = "empty"
"#,
    ),
    (
        "05-New/40-presentation.toml",
        r#"# Makes an empty OpenDocument presentation.
name = "Presentation"
action = "new-presentation"
icon = "documents"
show_for = "empty"
"#,
    ),
    (
        "07-separator.toml",
        "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\nshow_for = \"empty\"\n",
    ),
    (
        "10-open.toml",
        r#"# Opens the selected files and folders.
# This menu is made of the files in this folder. Change, delete or add files as you like.
# Delete the whole folder to get the standard menu back.
name = "Open"
action = "open"
icon = "folder"
show_for = "selection"
"#,
    ),
    (
        "12-preview.toml",
        r#"# Shows the selected file or folder in large.
name = "Preview"
action = "preview"
icon = "visible"
show_for = "selection"
"#,
    ),
    (
        "13-open-in-new-tab.toml",
        r#"# Opens the folder in a new tab.
name = "Open in new tab"
action = "open-in-new-tab"
icon = "add"
show_for = "folders"
"#,
    ),
    (
        "15-open-in-new-window.toml",
        r#"# Opens the folder in a second window.
name = "Open in new window"
action = "open-in-new-window"
icon = "window"
show_for = "folders"
"#,
    ),
    (
        "20-open-in-terminal.toml",
        r#"# Opens your terminal in the folder.
name = "Open in terminal"
action = "open-in-terminal"
icon = "terminal"
"#,
    ),
    (
        "25-open-as-root.toml",
        r#"# Opens the folder in a second window with all rights. The system asks for your password.
# Only shown where this is possible.
name = "Open as root"
action = "open-as-root"
icon = "lock"
"#,
    ),
    (
        "27-add-to-sidebar.toml",
        r#"# Adds the folder to the sidebar, below My PC.
name = "Add to sidebar"
action = "add-to-sidebar"
icon = "menu"
show_for = "folders"
"#,
    ),
    (
        "30-separator.toml",
        "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\n",
    ),
    (
        "32-cut.toml",
        r#"# Moves the selection to where you paste it.
name = "Cut"
action = "cut"
icon = "cut"
show_for = "selection"
"#,
    ),
    (
        "34-copy.toml",
        r#"# Copies the selection to where you paste it.
name = "Copy"
action = "copy"
icon = "copy"
show_for = "selection"
"#,
    ),
    (
        "36-paste.toml",
        r#"# Puts what was cut or copied into the open folder, or into the selected one.
name = "Paste"
action = "paste"
icon = "paste"
show_for = "folders"
"#,
    ),
    (
        "38-separator.toml",
        "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\n",
    ),
    (
        "40-copy-absolute-path.toml",
        r#"# Copies the whole path, one line for each selected file.
name = "Copy absolute path"
action = "copy-absolute-path"
icon = "copy"
"#,
    ),
    (
        "45-copy-relative-path.toml",
        r#"# Copies the path as seen from the open folder.
name = "Copy relative path"
action = "copy-relative-path"
icon = "copy"
show_for = "selection"
"#,
    ),
    (
        "50-copy-name.toml",
        r#"# Copies only the file name.
name = "Copy name"
action = "copy-name"
icon = "copy"
show_for = "selection"
"#,
    ),
    (
        "52-Extract/10-extract-here.toml",
        r#"# Extracts the content of the archives into the folder they are in.
# Add more file types here if you like. Many other files are zip archives inside, like jar.
name = "Extract here"
action = "extract-here"
icon = "archive"
extensions = ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "txz", "zst", "tzst", "bz2", "tbz", "tbz2"]
"#,
    ),
    (
        "52-Extract/20-extract-to-folder.toml",
        r#"# Extracts every archive into a new folder. {archive} becomes the name of that folder.
name = "Extract to {archive}/"
action = "extract-to-folder"
icon = "folder"
extensions = ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "txz", "zst", "tzst", "bz2", "tbz", "tbz2"]
"#,
    ),
    (
        "52-Extract/30-extract-to.toml",
        r#"# Asks where the content should go.
name = "Extract to…"
action = "extract-to"
extensions = ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "txz", "zst", "tzst", "bz2", "tbz", "tbz2"]
"#,
    ),
    (
        "54-compress.toml",
        r#"# Packs the selection into a new archive. Asks for the format and a password first.
name = "Compress…"
action = "compress"
icon = "archive"
show_for = "selection"
"#,
    ),
    (
        "55-send-with-wormhole.toml",
        r#"# Sends the selection to another device. usrfm shows a code and a QR code for it.
name = "Send with Wormhole"
action = "send-with-wormhole"
icon = "up"
show_for = "selection"
"#,
    ),
    (
        "57-receive-with-wormhole.toml",
        r#"# Receives files from another device with its code.
name = "Receive with Wormhole"
action = "receive-with-wormhole"
icon = "downloads"
show_for = "empty"
"#,
    ),
    (
        "60-separator.toml",
        "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\n",
    ),
    (
        "62-rename.toml",
        r#"# Changes the name of the selected file or folder.
name = "Rename"
action = "rename"
icon = "rename"
show_for = "selection"
"#,
    ),
    (
        "64-move-to-trash.toml",
        r#"# Moves the selection to the trash of your system.
name = "Move to trash"
action = "trash"
icon = "trash"
show_for = "selection"
"#,
    ),
    (
        "66-separator.toml",
        "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\n",
    ),
    (
        "70-select-all.toml",
        r#"# Selects everything in the open folder.
name = "Select all"
action = "select-all"
show_for = "empty"
"#,
    ),
    (
        "75-show-hidden-files.toml",
        r#"# Shows or hides hidden files. The menu has a check mark while they are shown.
name = "Show hidden files"
action = "toggle-hidden"
show_for = "empty"
"#,
    ),
    (
        "77-preview-pane.toml",
        r#"# Shows or hides the preview beside the files.
name = "Preview pane"
action = "toggle-preview-pane"
show_for = "empty"
"#,
    ),
    (
        "80-refresh.toml",
        r#"# Reads the open folder again.
name = "Refresh"
action = "refresh"
icon = "refresh"
show_for = "empty"
"#,
    ),
    (
        "85-separator.toml",
        "# A line between two groups. Lines without a neighbor are not shown.\naction = \"separator\"\n",
    ),
    (
        "90-properties.toml",
        r#"# Opens a window with everything about the selection, or about the open folder.
name = "Properties"
action = "properties"
icon = "info"
"#,
    ),
];

/// Changes when there are new standard entries. The number is kept in the menu folder, so
/// everyone gets them once and can delete them for good.
const VERSION: u32 = 5;
const VERSION_FILE: &str = ".version";
/// The version that brought an entry, by the number of its file.
const NEW_ENTRIES: &[(u32, &[&str])] = &[
    (
        2,
        &[
            "05", "07", "12", "25", "32", "34", "36", "38", "62", "64", "66", "77", "85", "90",
        ],
    ),
    (3, &["27"]),
    (4, &["52", "54"]),
    (5, &["13"]),
];

macro_rules! built_ins {
    ($($action:ident => $name:literal),+ $(,)?) => {
        /// What usrfm can do itself, without another program.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum BuiltIn { $($action),+ }

        impl BuiltIn {
            pub const ALL: &[Self] = &[$(Self::$action),+];

            /// As in the files.
            pub fn name(self) -> &'static str {
                match self { $(Self::$action => $name),+ }
            }

            fn from_name(name: &str) -> Option<Self> {
                match name { $($name => Some(Self::$action),)+ _ => None }
            }
        }
    };
}

built_ins! {
    Open => "open",
    OpenInNewTab => "open-in-new-tab",
    OpenInNewWindow => "open-in-new-window",
    OpenInTerminal => "open-in-terminal",
    OpenAsRoot => "open-as-root",
    CopyAbsolutePath => "copy-absolute-path",
    CopyRelativePath => "copy-relative-path",
    CopyName => "copy-name",
    SelectAll => "select-all",
    ToggleHidden => "toggle-hidden",
    Refresh => "refresh",
    Send => "send-with-wormhole",
    Receive => "receive-with-wormhole",
    Preview => "preview",
    TogglePreviewPane => "toggle-preview-pane",
    Cut => "cut",
    Copy => "copy",
    Paste => "paste",
    Rename => "rename",
    Trash => "trash",
    NewFolder => "new-folder",
    NewText => "new-text-file",
    NewMarkdown => "new-markdown-file",
    NewDocument => "new-document",
    NewSpreadsheet => "new-spreadsheet",
    NewPresentation => "new-presentation",
    Properties => "properties",
    AddToSidebar => "add-to-sidebar",
    ExtractHere => "extract-here",
    ExtractToFolder => "extract-to-folder",
    ExtractTo => "extract-to",
    Compress => "compress",
    Separator => "separator",
}

/// What the menu shows about the built-in actions.
#[derive(Default)]
pub struct State {
    /// Sets the check mark of `ToggleHidden`.
    pub hidden_shown: bool,
    pub can_open_as_root: bool,
    /// Sets the check mark of `TogglePreviewPane`.
    pub pane_shown: bool,
    /// Something that was clicked is on a server, so it cannot be looked at here, and nothing that
    /// needs a local file is offered. The two others say what it is.
    pub on_server: bool,
    pub has_folders: bool,
    pub has_files: bool,
    /// Shortcuts as shown on the right.
    pub keys: Vec<(BuiltIn, SharedString)>,
    /// Shown, but not possible at the moment.
    pub off: Vec<BuiltIn>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Folder {
        name: String,
        nodes: Vec<Node>,
    },
    Entry(Entry),
    /// Shown disabled. The text says which file and what is wrong.
    Broken(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub icon: Option<Icon>,
    pub run: Run,
    pub show_for: ShowFor,
    /// In lower case. Empty: all.
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    /// Program and arguments, with placeholders.
    Command(Vec<String>),
    /// Gets the selected paths as arguments.
    Script(PathBuf),
    BuiltIn(BuiltIn),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShowFor {
    #[default]
    Any,
    /// Files or folders are selected.
    Selection,
    Files,
    /// The open folder counts as one if nothing is selected.
    Folders,
    /// Nothing is selected.
    Empty,
}

impl ShowFor {
    /// As in the files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Selection => "selection",
            Self::Files => "files",
            Self::Folders => "folders",
            Self::Empty => "empty",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryFile {
    name: Option<String>,
    command: Option<Vec<String>>,
    action: Option<String>,
    icon: Option<String>,
    #[serde(default)]
    show_for: ShowFor,
    #[serde(default)]
    extensions: Vec<String>,
}

// Reading

/// Reads the entries. A missing folder gives an empty list.
#[cfg(test)]
pub fn load(dir: &Path) -> Vec<Node> {
    read(dir).unwrap_or_default()
}

/// Like `load`, but creates a missing folder with the standard entries first. If that is not
/// possible or the folder cannot be read, the standard entries are used without files.
pub fn load_or_standard(dir: &Path) -> Vec<Node> {
    if let Err(error) = write_defaults(dir) {
        eprintln!("usrfm: cannot create {}: {error}", dir.display());
    }
    if let Err(error) = add_new_entries(dir) {
        eprintln!("usrfm: cannot add to {}: {error}", dir.display());
    }
    read(dir).unwrap_or_else(|error| {
        eprintln!("usrfm: cannot read {}: {error}", dir.display());
        standard()
    })
}

/// The standard entries without any files.
pub fn standard() -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::new();
    for (path, text) in STANDARD {
        let Some((folder, file)) = path.split_once('/') else {
            nodes.push(parse(path, text));
            continue;
        };
        let node = parse(file, text);
        match nodes.last_mut() {
            Some(Node::Folder { name, nodes }) if name == shown_name(folder) => nodes.push(node),
            _ => nodes.push(Node::Folder {
                name: shown_name(folder).into(),
                nodes: vec![node],
            }),
        }
    }
    nodes
}

/// Creates the folder with the standard entries, if there is none.
pub fn write_defaults(dir: &Path) -> io::Result<()> {
    // Two windows can get here at the same time.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock();
    // Does not follow links: a broken link is also something the user made.
    if fs::symlink_metadata(dir).is_ok() {
        return add_new_entries(dir);
    }
    let (Some(parent), Some(name)) = (dir.parent(), dir.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    fs::create_dir_all(parent)?;
    let mut new = OsString::from(".");
    new.push(name);
    new.push(format!(".{}.new", process::id()));
    let new = parent.join(new);
    // Filled under another name, so a crash cannot leave half a menu.
    let result = fill(&new).and_then(|()| fs::rename(&new, dir));
    if result.is_err() {
        let _ = fs::remove_dir_all(&new);
        // Another usrfm was faster.
        if dir.is_dir() {
            return Ok(());
        }
    }
    result
}

fn fill(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for (name, text) in STANDARD {
        write_entry(dir, name, text)?;
    }
    fs::write(dir.join(VERSION_FILE), format!("{VERSION}\n"))
}

/// Never replaces a file of the user.
fn write_entry(dir: &Path, name: &str, text: &str) -> io::Result<()> {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap_or(dir))?;
    let mut file = match fs::File::create_new(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
        file => file?,
    };
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Adds the entries that are newer than the folder.
fn add_new_entries(dir: &Path) -> io::Result<()> {
    let version = fs::read_to_string(dir.join(VERSION_FILE)).unwrap_or_default();
    let version = version.trim().parse().unwrap_or(1);
    if !dir.is_dir() || version >= VERSION {
        return Ok(());
    }
    // The number first: after a failure, missing entries are better than ones that come back.
    fs::write(dir.join(VERSION_FILE), format!("{VERSION}\n"))?;
    let is_new = |name: &str| {
        let newer = NEW_ENTRIES.iter().filter(|(since, _)| *since > version);
        newer
            .flat_map(|(_, new)| *new)
            .any(|new| name.starts_with(new))
    };
    for (name, text) in STANDARD.iter().filter(|(name, _)| is_new(name)) {
        write_entry(dir, name, text)?;
    }
    Ok(())
}

fn read(dir: &Path) -> io::Result<Vec<Node>> {
    let mut reader = Reader {
        left: MAX_ENTRIES,
        open: Vec::new(),
    };
    let mut nodes = reader.read(dir)?;
    if reader.left == 0 {
        nodes.push(Node::Broken(format!(
            "Only the first {MAX_ENTRIES} entries are shown"
        )));
    }
    Ok(nodes)
}

struct Reader {
    /// How many more entries fit.
    left: usize,
    /// The folders around the current one, with links resolved.
    open: Vec<PathBuf>,
}

impl Reader {
    fn read(&mut self, dir: &Path) -> io::Result<Vec<Node>> {
        let real = dir.canonicalize()?;
        if self.open.contains(&real) || self.open.len() > MAX_DEPTH {
            return Ok(Vec::new());
        }
        let mut files: Vec<_> = fs::read_dir(dir)?
            .filter_map(|file| Some(file.ok()?.file_name()))
            .map(|name| (name.to_string_lossy().into_owned(), name))
            .filter(|(name, _)| !name.starts_with('.'))
            .collect();
        files.sort_by_cached_key(|(name, _)| sort_key(name));

        self.open.push(real);
        let mut nodes = Vec::new();
        for (name, file) in files {
            if self.left == 0 {
                break;
            }
            if let Some(node) = self.node(&name, dir.join(file)) {
                self.left = self.left.saturating_sub(1);
                nodes.push(node);
            }
        }
        self.open.pop();
        Ok(nodes)
    }

    fn node(&mut self, file: &str, path: PathBuf) -> Option<Node> {
        let broken = |error: io::Error| Node::Broken(format!("{file}: {error}"));
        let data = match fs::metadata(&path) {
            Ok(data) => data,
            Err(error) => return Some(broken(error)),
        };
        if data.is_dir() {
            return match self.read(&path) {
                Ok(nodes) if nodes.is_empty() => None,
                Ok(nodes) => Some(Node::Folder {
                    name: shown_name(file).into(),
                    nodes,
                }),
                Err(error) => Some(broken(error)),
            };
        }
        Some(match read_entry(file, path, &data)? {
            Ok(entry) => Node::Entry(entry),
            Err(error) => Node::Broken(format!("{file}: {error}")),
        })
    }
}

/// The entry in a file, or what is wrong with it. None: the file is not part of the menu.
pub fn read_entry(file: &str, path: PathBuf, data: &fs::Metadata) -> Option<Result<Entry, String>> {
    if !data.is_file() || is_hidden(data) {
        return None;
    }
    if has_extension(file, &["toml"]) {
        if data.len() > MAX_FILE {
            return Some(Err("the file is too large".into()));
        }
        let text = fs::read_to_string(&path).map_err(|error| error.to_string());
        return Some(text.and_then(|text| parse_entry(file, &text)));
    }
    is_executable(file, data).then(|| {
        Ok(Entry {
            name: script_name(file).into(),
            icon: None,
            run: Run::Script(path),
            show_for: ShowFor::Any,
            extensions: Vec::new(),
        })
    })
}

#[cfg(unix)]
fn is_executable(_: &str, data: &fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&data.permissions()) & 0o111 != 0
}

#[cfg(windows)]
fn is_executable(file: &str, _: &fs::Metadata) -> bool {
    has_extension(file, &["bat", "cmd", "exe", "ps1"])
}

#[cfg(unix)]
fn is_hidden(_: &fs::Metadata) -> bool {
    false
}

#[cfg(windows)]
fn is_hidden(data: &fs::Metadata) -> bool {
    const HIDDEN: u32 = 0x2;
    std::os::windows::fs::MetadataExt::file_attributes(data) & HIDDEN != 0
}

/// `file` is the file name.
fn parse(file: &str, text: &str) -> Node {
    match parse_entry(file, text) {
        Ok(entry) => Node::Entry(entry),
        Err(error) => Node::Broken(format!("{file}: {error}")),
    }
}

pub fn parse_entry(file: &str, text: &str) -> Result<Entry, String> {
    let entry: EntryFile =
        toml_edit::de::from_str(text).map_err(|error| error.message().to_string())?;
    let run = match (entry.command, entry.action) {
        (Some(command), None) => {
            check_command(&command)?;
            Run::Command(command)
        }
        (None, Some(action)) => Run::BuiltIn(
            BuiltIn::from_name(&action).ok_or_else(|| format!("unknown action “{action}”"))?,
        ),
        (Some(_), Some(_)) => return Err("has both a command and an action".into()),
        (None, None) => return Err("has no command and no action".into()),
    };
    let find_icon = |name: String| {
        let icon = Icon::ALL.iter().copied().find(|icon| icon.name() == name);
        icon.ok_or_else(|| format!("unknown icon “{name}”"))
    };
    let own_name = entry.name.filter(|name| !name.trim().is_empty());
    let default_name = shown_name(&file[..file.len() - ".toml".len()]);
    Ok(Entry {
        name: own_name.unwrap_or_else(|| default_name.into()),
        icon: entry.icon.map(find_icon).transpose()?,
        run,
        show_for: entry.show_for,
        extensions: entry
            .extensions
            .iter()
            .map(|extension| extension.trim_start_matches('.').to_lowercase())
            .collect(),
    })
}

fn check_command(command: &[String]) -> Result<(), String> {
    match command.first().map(String::as_str) {
        None | Some("") => return Err("the command is empty".into()),
        Some("{paths}") => return Err("the command starts with {paths}, not a program".into()),
        Some(_) => {}
    }
    match command
        .iter()
        .find(|arg| arg.contains("{paths}") && *arg != "{paths}")
    {
        Some(arg) => Err(format!(
            "{{paths}} must be an argument of its own, not “{arg}”"
        )),
        None => Ok(()),
    }
}

pub fn has_extension(file: &str, extensions: &[&str]) -> bool {
    file.rsplit_once('.').is_some_and(|(_, extension)| {
        extensions
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// Splits `10-Name` and `10 Name`.
pub fn split_number(name: &str) -> Option<(&str, &str)> {
    let digits = name.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = name.split_at(digits);
    let rest = rest.strip_prefix(['-', ' '])?.trim_start();
    (digits > 0 && !rest.is_empty()).then_some((number, rest))
}

pub fn shown_name(name: &str) -> &str {
    split_number(name).map_or(name, |(_, rest)| rest)
}

pub fn script_name(file: &str) -> &str {
    shown_name(script_stem(file))
}

/// Without the extension, if it is one of a script.
pub fn script_stem(file: &str) -> &str {
    let known = ["sh", "bash", "fish", "py", "bat", "cmd", "exe", "ps1"];
    match file.rsplit_once('.') {
        Some((name, _)) if !name.is_empty() && has_extension(file, &known) => name,
        _ => file,
    }
}

/// By number, so 5 comes before 10. Names without a number come last.
pub fn sort_key(name: &str) -> (Reverse<bool>, u64, String, String) {
    let number = split_number(name).map(|(number, _)| number.parse().unwrap_or(u64::MAX));
    (
        Reverse(number.is_some()),
        number.unwrap_or(0),
        name.to_lowercase(),
        name.into(),
    )
}

// Showing

/// What was right-clicked.
struct Target {
    paths: Rc<[PathBuf]>,
    dir: Rc<Path>,
    empty: bool,
    /// Files, folders. Only looked up if an entry asks for it.
    kinds: OnceCell<(bool, bool)>,
}

impl Target {
    fn kinds(&self) -> (bool, bool) {
        *self.kinds.get_or_init(|| {
            if self.empty {
                return (false, true);
            }
            let folders = self.paths.iter().filter(|path| path.is_dir()).count();
            (folders < self.paths.len(), folders > 0)
        })
    }

    fn fits(&self, entry: &Entry) -> bool {
        self.suits(entry.show_for, &entry.extensions)
    }

    fn suits(&self, show_for: ShowFor, extensions: &[String]) -> bool {
        let kind = match show_for {
            ShowFor::Any => true,
            ShowFor::Selection => !self.empty,
            ShowFor::Empty => self.empty,
            ShowFor::Files => self.kinds() == (true, false),
            ShowFor::Folders => self.kinds() == (false, true),
        };
        let matches = |path: &PathBuf| {
            let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase());
            extension.is_some_and(|extension| extensions.contains(&extension))
        };
        kind && (extensions.is_empty()
            || (self.kinds() == (true, false) && self.paths.iter().all(matches)))
    }
}

/// For entries from elsewhere: which of them fit the selection. Each is what it is shown for and
/// its extensions.
pub fn which_fit<'a>(
    entries: impl Iterator<Item = (ShowFor, &'a [String])>,
    paths: &[PathBuf],
) -> Vec<bool> {
    let target = Target {
        paths: paths.into(),
        dir: Path::new("").into(),
        empty: paths.is_empty(),
        kinds: OnceCell::new(),
    };
    entries
        .map(|(show_for, extensions)| target.suits(show_for, extensions))
        .collect()
}

type OnBuiltIn = Rc<dyn Fn(BuiltIn, &mut Window, &mut App)>;
type OnError = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// The entries that fit the selection. Nothing selected means the open folder `dir`.
pub fn items(
    nodes: &[Node],
    paths: &[PathBuf],
    dir: &Path,
    state: &State,
    on_built_in: OnBuiltIn,
    on_error: OnError,
) -> Vec<Item> {
    let absolute = |path: &Path| match std::path::absolute(path) {
        Ok(full) if !crate::remote::is_address(path) => full,
        _ => path.into(),
    };
    let dir = absolute(dir);
    let empty = paths.is_empty();
    let paths = if empty {
        vec![dir.clone()]
    } else {
        paths.iter().map(|path| absolute(path)).collect()
    };
    let target = Target {
        paths: paths.into(),
        dir: dir.into(),
        empty,
        kinds: OnceCell::new(),
    };
    if state.on_server && !empty {
        target.kinds.set((state.has_files, state.has_folders)).ok();
    }
    build(nodes, &target, state, &on_built_in, &on_error)
}

fn build(
    nodes: &[Node],
    target: &Target,
    state: &State,
    on_built_in: &OnBuiltIn,
    on_error: &OnError,
) -> Vec<Item> {
    let item = |node: &Node| match node {
        Node::Broken(text) => Some(Item::action(text.clone(), |_, _| {}).enabled(false)),
        Node::Folder { name, nodes } => {
            let items = build(nodes, target, state, on_built_in, on_error);
            (!items.is_empty()).then(|| Item::submenu(name.clone(), items))
        }
        Node::Entry(Entry {
            run: Run::BuiltIn(action),
            ..
        }) if !crate::parts::has_entry(*action) => None,
        Node::Entry(entry) if !target.fits(entry) => None,
        Node::Entry(entry) if state.on_server && needs_local_file(&entry.run) => None,
        Node::Entry(entry)
            if entry.run == Run::BuiltIn(BuiltIn::OpenAsRoot) && !state.can_open_as_root =>
        {
            None
        }
        Node::Entry(entry) => Some(match &entry.run {
            Run::BuiltIn(BuiltIn::Separator) => Item::Separator,
            Run::BuiltIn(action) => {
                let name = match action {
                    // There is no trash on servers.
                    BuiltIn::Trash if state.on_server => "Delete…".into(),
                    _ => built_in_name(&entry.name, &target.paths),
                };
                built_in(*action, name, entry.icon, state, on_built_in.clone())
            }
            Run::Command(_) | Run::Script(_) => program(entry, target, on_error.clone()),
        }),
    };
    menu::tidy(nodes.iter().filter_map(item).collect())
}

fn needs_local_file(run: &Run) -> bool {
    match run {
        Run::Command(_) | Run::Script(_) => true,
        Run::BuiltIn(action) => matches!(
            action,
            BuiltIn::OpenInTerminal
                | BuiltIn::OpenAsRoot
                | BuiltIn::Preview
                | BuiltIn::TogglePreviewPane
                | BuiltIn::Properties
                | BuiltIn::Send
                | BuiltIn::Receive
                | BuiltIn::ExtractHere
                | BuiltIn::ExtractToFolder
                | BuiltIn::ExtractTo
                | BuiltIn::Compress
        ),
    }
}

/// Fills in the name of the archive.
fn built_in_name(name: &str, paths: &[PathBuf]) -> String {
    match paths {
        _ if !name.contains("{archive}") => name.into(),
        [path] => {
            let file = archive::shown(&archive::file_name(path));
            name.replace("{archive}", archive::stem(&file))
        }
        _ => "Extract each into its own folder".into(),
    }
}

fn built_in(
    action: BuiltIn,
    name: String,
    icon: Option<Icon>,
    state: &State,
    on_built_in: OnBuiltIn,
) -> Item {
    let item = Item::action(name, move |window, cx| {
        on_built_in(action, window, cx);
    })
    .icon(icon)
    .enabled(!state.off.contains(&action))
    .checked(match action {
        BuiltIn::ToggleHidden => state.hidden_shown,
        BuiltIn::TogglePreviewPane => state.pane_shown,
        _ => false,
    });
    match state.keys.iter().find(|(known, _)| *known == action) {
        Some((_, keys)) => item.keys(keys.clone()),
        None => item,
    }
}

fn program(entry: &Entry, target: &Target, on_error: OnError) -> Item {
    let run = entry.run.clone();
    let paths = target.paths.clone();
    let dir = target.dir.clone();
    Item::action(entry.name.clone(), move |window, cx| {
        let call = match &run {
            Run::Command(command) => fill_in(command, &paths, &dir),
            Run::Script(script) => script_call(script, &paths),
            Run::BuiltIn(_) => return,
        };
        let Some((program, args)) = call.split_first() else {
            return;
        };
        if let Err(error) = launch::spawn(program, args, &dir) {
            let program = program.display();
            on_error(format!("Cannot start {program}: {error}"), window, cx);
        }
    })
    .icon(entry.icon)
}

fn script_call(script: &Path, paths: &[PathBuf]) -> Vec<OsString> {
    let is_powershell = script
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ps1"));
    let mut call: Vec<OsString> = Vec::new();
    if cfg!(windows) && is_powershell {
        call.extend(["powershell".into(), "-File".into()]);
    }
    call.push(script.into());
    call.extend(paths.iter().map(OsString::from));
    call
}

/// Replaces the placeholders. No shell sees the result, so any file name is safe.
fn fill_in(command: &[String], paths: &[PathBuf], dir: &Path) -> Vec<OsString> {
    let first = paths.first().map_or(dir, PathBuf::as_path);
    let mut call = Vec::new();
    for arg in command {
        if arg == "{paths}" {
            call.extend(paths.iter().map(OsString::from));
        } else {
            call.push(fill_in_one(arg, first.as_os_str(), dir.as_os_str()));
        }
    }
    call
}

fn fill_in_one(mut arg: &str, path: &OsStr, dir: &OsStr) -> OsString {
    let mut full = OsString::new();
    // In one pass, since a path can hold the text of a placeholder.
    while let Some(start) = arg.find('{') {
        full.push(&arg[..start]);
        arg = &arg[start..];
        if let Some(rest) = arg.strip_prefix("{path}") {
            full.push(path);
            arg = rest;
        } else if let Some(rest) = arg.strip_prefix("{dir}") {
            full.push(dir);
            arg = rest;
        } else {
            full.push("{");
            arg = &arg[1..];
        }
    }
    full.push(arg);
    full
}

// Copying

/// The way from the folder `base` to `path`. Both must be absolute. Stays absolute if there
/// is none, like between two Windows drives.
pub fn relative_path(path: &Path, base: &Path) -> PathBuf {
    let shared = path
        .components()
        .zip(base.components())
        .take_while(|(a, b)| a == b)
        .count();
    let up = base.components().skip(shared);
    // It is unknown where `..` in the base leads without asking the disk.
    if shared == 0 || up.clone().any(|part| part == Component::ParentDir) {
        return path.into();
    }
    let relative: PathBuf = up
        .map(|_| Component::ParentDir)
        .chain(path.components().skip(shared))
        .collect();
    if relative.as_os_str().is_empty() {
        ".".into()
    } else {
        relative
    }
}

/// One path per line.
pub fn copy_text<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> String {
    let lines: Vec<_> = paths
        .into_iter()
        .map(|path| path.as_ref().to_string_lossy().into_owned())
        .collect();
    lines.join("\n")
}

#[cfg(test)]
#[path = "custom_menu_tests.rs"]
mod tests;

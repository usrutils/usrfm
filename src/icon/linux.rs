// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Icon themes of Linux desktops:
//! <https://specifications.freedesktop.org/icon-theme-spec/latest/>

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use super::Icon;
use super::custom::{LINUX, Loaded, folder_name, line, read_icon, read_limited};

const MAX_INDEX: u64 = 1024 * 1024;
const MAX_FOLDERS: usize = 2000;
/// A theme and everything it inherits.
const MAX_THEMES: usize = 12;

/// Which drawing of an icon fits. Themes often draw small icons in one color and large
/// ones with more detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// For buttons and menus.
    Tool,
    /// Folders, disks and files.
    Thing,
}

impl Kind {
    fn size(self) -> i64 {
        match self {
            Self::Tool => 22,
            Self::Thing => 48,
        }
    }
}

type Names = &'static [&'static str];

/// The names of the icon naming specification, then what common themes have instead.
fn names(icon: Icon) -> (Kind, Names) {
    let names: Names = match icon {
        Icon::Archive => &[
            "package-x-generic",
            "application-x-archive",
            "application-zip",
        ],
        Icon::Back => &["go-previous", "go-previous-symbolic"],
        Icon::Check => &[
            "object-select-symbolic",
            "object-select",
            "checkmark",
            "dialog-ok",
        ],
        Icon::Chevron => &[
            "pan-end-symbolic",
            "go-next-symbolic",
            "arrow-right",
            "go-next",
        ],
        Icon::Code => &["text-x-script", "text-x-source"],
        Icon::Computer => &["computer", "computer-symbolic"],
        Icon::Copy => &["edit-copy", "edit-copy-symbolic"],
        Icon::Desktop => &["user-desktop", "folder-desktop"],
        Icon::Disk => &["drive-harddisk"],
        Icon::Documents => &["folder-documents"],
        Icon::Downloads => &["folder-download", "folder-downloads"],
        Icon::File => &[
            "application-x-generic",
            "application-octet-stream",
            "text-x-generic",
        ],
        Icon::Folder => &["folder", "inode-directory"],
        Icon::Forward => &["go-next", "go-next-symbolic"],
        Icon::Lock => &[
            "object-locked",
            "changes-prevent-symbolic",
            "system-lock-screen",
            "lock",
        ],
        Icon::Hidden => &[
            "view-hidden",
            "view-conceal-symbolic",
            "view-conceal",
            "hint",
        ],
        Icon::Home => &["user-home", "folder-home"],
        Icon::Menu => &["open-menu", "open-menu-symbolic", "application-menu"],
        Icon::Music => &["folder-music"],
        Icon::Pictures => &["folder-pictures", "folder-images"],
        Icon::Refresh => &["view-refresh", "view-refresh-symbolic"],
        Icon::Add => &["list-add", "list-add-symbolic"],
        Icon::Cut => &["edit-cut", "edit-cut-symbolic"],
        Icon::Paste => &["edit-paste", "edit-paste-symbolic"],
        Icon::Rename => &["edit-rename", "document-edit", "edit-rename-symbolic"],
        Icon::Trash => &["edit-delete", "user-trash", "user-trash-symbolic"],
        Icon::Info => &["help-about", "dialog-information"],
        Icon::Search => &["edit-find", "system-search", "edit-find-symbolic"],
        Icon::Settings => &[
            "configure",
            "preferences-system-symbolic",
            "emblem-system-symbolic",
            "preferences-system",
        ],
        Icon::Terminal => &["utilities-terminal", "utilities-terminal-symbolic"],
        Icon::Text => &["text-x-generic", "text-plain"],
        Icon::Up => &["go-up", "go-up-symbolic"],
        Icon::Usb => &[
            "drive-removable-media-usb",
            "drive-removable-media",
            "media-removable",
        ],
        Icon::Videos => &["folder-videos", "folder-video"],
        Icon::Visible => &["view-visible", "view-reveal-symbolic", "view-reveal"],
        Icon::Window => &["window-new", "window-new-symbolic"],
        Icon::Cloud => &["folder-cloud", "folder-remote"],
        Icon::Server => &["network-server", "folder-remote"],
        Icon::User => &["user-identity", "system-users"],
        Icon::Star => &["folder-favorites", "emblem-favorite", "starred"],
        Icon::Heart => &["emblem-favorite", "folder-favorites"],
        Icon::Work => &["folder-work", "folder-project"],
        Icon::Games => &["folder-games", "applications-games"],
        Icon::Book => &["folder-books", "folder-book"],
        Icon::Camera => &["folder-camera", "camera-photo"],
        Icon::Phone => &["folder-phone", "phone", "smartphone"],
        Icon::School => &["folder-school", "applications-education"],
        Icon::Globe => &["folder-html", "applications-internet"],
        Icon::Key => &["folder-private", "dialog-password"],
        Icon::Calendar => &["folder-calendar", "office-calendar", "x-office-calendar"],
        Icon::Mail => &["folder-mail", "mail-folder-inbox", "internet-mail"],
        Icon::Chat => &["folder-chat", "internet-chat"],
        Icon::Art => &["folder-art", "applications-graphics"],
        Icon::Tools => &["folder-build", "applications-utilities"],
        Icon::Money => &["folder-money", "folder-bank", "wallet-open"],
        Icon::Package => &["folder-package", "package-x-generic"],
        Icon::Branch => &["folder-git", "vcs-branch"],
        Icon::Nextcloud => &["folder-nextcloud", "nextcloud", "Nextcloud"],
        Icon::OwnCloud => &["folder-owncloud", "owncloud"],
        Icon::Dropbox => &["folder-dropbox", "dropbox"],
        Icon::GoogleDrive => &["folder-google-drive", "folder-gdrive", "google-drive"],
        Icon::OneDrive => &["folder-onedrive", "onedrive"],
        Icon::ICloud => &["folder-icloud", "icloud"],
        Icon::BoxCloud => &["folder-box", "box"],
        Icon::Mega => &["folder-mega", "mega", "megasync"],
        Icon::ProtonDrive => &["folder-proton-drive", "proton-drive"],
        Icon::Seafile => &["folder-seafile", "seafile"],
    };
    let kind = match icon {
        Icon::Back
        | Icon::Check
        | Icon::Chevron
        | Icon::Copy
        | Icon::Forward
        | Icon::Hidden
        | Icon::Lock
        | Icon::Menu
        | Icon::Refresh
        | Icon::Settings
        | Icon::Terminal
        | Icon::Up
        | Icon::Visible
        | Icon::Window => Kind::Tool,
        _ => Kind::Thing,
    };
    (kind, names)
}

/// Icon names for extensions: the MIME type with a dash, best first.
#[rustfmt::skip]
const EXTENSIONS: &[(&str, Names)] = &[
    ("7z", &["application-x-7z-compressed", "application-x-archive"]),
    ("aac ac3 aiff ape flac m4a m4b mid midi mka mp3 oga ogg opus wav wma", &["audio-x-generic"]),
    ("apk", &["application-vnd.android.package-archive", "android-package-archive"]),
    ("appimage", &["application-vnd.appimage", "application-x-executable"]),
    ("avif bmp gif heic heif ico jpeg jpg jxl png qoi tga tif tiff webp", &["image-x-generic"]),
    ("bash fish ksh sh zsh", &["application-x-shellscript", "text-x-script"]),
    ("bat cmd ps1", &["text-x-script"]),
    ("blend", &["application-x-blender"]),
    ("bz2 gz lz4 lzma tbz2 tgz txz xz zst", &["application-x-compressed-tar", "application-x-archive"]),
    ("c", &["text-x-csrc", "text-x-c"]),
    ("cc cpp cxx", &["text-x-c++src", "text-x-cpp"]),
    ("cer crt key pem", &["application-x-x509-ca-cert", "application-certificate"]),
    ("cfg conf ini", &["text-x-generic"]),
    ("cs", &["text-x-csharp"]),
    ("css less sass scss", &["text-css"]),
    ("csv tsv", &["text-csv", "x-office-spreadsheet"]),
    ("db sqlite sqlite3", &["application-vnd.sqlite3", "application-x-sqlite3"]),
    ("deb", &["application-vnd.debian.binary-package", "application-x-deb"]),
    ("desktop", &["application-x-desktop"]),
    ("diff patch", &["text-x-patch"]),
    ("djvu", &["image-vnd.djvu"]),
    ("dll so", &["application-x-sharedlib"]),
    ("doc docx", &["application-msword", "x-office-document"]),
    ("eot otf ttf woff woff2", &["font-x-generic", "font-ttf", "application-x-font-ttf"]),
    ("epub mobi", &["application-epub+zip"]),
    ("exe msi", &["application-x-ms-dos-executable", "application-x-executable"]),
    ("flatpakref", &["application-vnd.flatpak.ref"]),
    ("go", &["text-x-go"]),
    ("h", &["text-x-chdr"]),
    ("hpp hxx", &["text-x-c++hdr"]),
    ("htm html", &["text-html"]),
    ("img iso", &["application-x-cd-image", "application-x-iso"]),
    ("jar", &["application-x-java-archive", "application-x-jar"]),
    ("java", &["text-x-java"]),
    ("js mjs", &["text-javascript", "application-javascript", "application-x-javascript"]),
    ("json jsonc", &["application-json"]),
    ("kra", &["application-x-krita"]),
    ("kt", &["text-x-kotlin"]),
    ("log", &["text-x-log"]),
    ("lua", &["text-x-lua"]),
    ("m4v avi mkv mov mp4 mpeg mpg ogv webm wmv", &["video-x-generic"]),
    ("md markdown", &["text-markdown", "text-x-markdown"]),
    ("odp ppt pptx", &["x-office-presentation"]),
    ("ods xls xlsx", &["x-office-spreadsheet"]),
    ("odt rtf", &["x-office-document"]),
    ("pdf", &["application-pdf"]),
    ("php", &["text-x-php", "application-x-php"]),
    ("po", &["text-x-gettext-translation"]),
    ("ps eps", &["application-postscript"]),
    ("psd", &["image-vnd.adobe.photoshop", "image-x-psd"]),
    ("py", &["text-x-python"]),
    ("qml", &["text-x-qml"]),
    ("rar", &["application-vnd.rar", "application-x-rar"]),
    ("rb", &["application-x-ruby", "text-x-ruby"]),
    ("rpm", &["application-x-rpm"]),
    ("rs", &["text-rust", "text-x-rust"]),
    ("sql", &["application-sql", "text-x-sql"]),
    ("srt vtt", &["application-x-subrip"]),
    ("svg", &["image-svg+xml", "image-x-generic"]),
    ("tar", &["application-x-tar", "application-x-archive"]),
    ("tex", &["text-x-tex"]),
    ("toml", &["application-toml"]),
    ("torrent", &["application-x-bittorrent"]),
    ("ts tsx", &["application-typescript", "text-x-typescript"]),
    ("txt", &["text-plain", "text-x-generic"]),
    ("vue", &["text-x-vue"]),
    ("xcf", &["image-x-xcf"]),
    ("xml", &["application-xml", "text-xml"]),
    ("yaml yml", &["application-x-yaml", "application-yaml", "text-x-yaml"]),
    ("zip", &["application-zip", "application-x-zip"]),
];

const NAMES: &[(&str, Names)] = &[
    ("AUTHORS", &["text-x-authors"]),
    ("CMakeLists.txt", &["text-x-cmake"]),
    ("CHANGELOG CHANGELOG.md", &["text-x-changelog"]),
    (
        "COPYING LICENSE LICENSE.md LICENSE.txt",
        &["text-x-copying"],
    ),
    ("Dockerfile", &["text-dockerfile", "text-x-dockerfile"]),
    ("Makefile makefile", &["text-x-makefile"]),
    ("README README.md README.txt", &["text-x-readme"]),
];

struct Folder {
    path: PathBuf,
    kind: Option<Kind>,
    scale: i64,
    min: i64,
    max: i64,
}

impl Folder {
    /// 0 when icons of this size belong here.
    fn distance(&self, size: i64) -> i64 {
        (self.min - size).max(size - self.max).max(0)
    }
}

struct Theme {
    name: Option<String>,
    hidden: bool,
    inherits: Vec<String>,
    folders: Vec<Folder>,
}

impl Theme {
    fn read(dir: &Path) -> Result<Self, String> {
        let data = read_limited(&dir.join("index.theme"), MAX_INDEX)
            .map_err(|error| format!("Cannot read index.theme: {error}."))?;
        let text = String::from_utf8_lossy(&data);

        let mut sections: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
        let mut section = "";
        for text in text.lines().map(str::trim) {
            if text.starts_with('#') {
                continue;
            }
            if let Some(name) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
                section = name;
            } else if let Some((key, value)) = text.split_once('=') {
                let keys = sections.entry(section).or_default();
                keys.insert(key.trim_end(), value.trim_start());
            }
        }
        let main = sections
            .get("Icon Theme")
            .ok_or("index.theme has no [Icon Theme].")?;
        let list = |key: &str| {
            let value = main.get(key).copied().unwrap_or_default();
            value
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
        };
        let mut seen = HashSet::new();
        let folders = list("Directories")
            .chain(list("ScaledDirectories"))
            .filter(|name| seen.insert(*name))
            .take(MAX_FOLDERS)
            .filter_map(|name| folder(dir, name, sections.get(name)?))
            .collect();
        Ok(Self {
            name: main.get("Name").and_then(|name| line(name)),
            hidden: main
                .get("Hidden")
                .is_some_and(|v| v.eq_ignore_ascii_case("true")),
            inherits: list("Inherits").map(Into::into).collect(),
            folders,
        })
    }
}

fn folder(dir: &Path, name: &str, keys: &HashMap<&str, &str>) -> Option<Folder> {
    let path = Path::new(name);
    let is_inside = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if !is_inside {
        return None;
    }
    // Real sizes go up to about 1024. The limit keeps the arithmetic safe.
    let number = |key: &str| {
        let number = keys.get(key)?.parse::<i64>().ok()?;
        (0..=100_000).contains(&number).then_some(number)
    };
    let size = number("Size")?;
    let (min, max) = match keys.get("Type").copied().unwrap_or("Threshold") {
        "Fixed" => (size, size),
        "Scalable" => (
            number("MinSize").unwrap_or(size),
            number("MaxSize").unwrap_or(size),
        ),
        _ => {
            let threshold = number("Threshold").unwrap_or(2);
            (size - threshold, size + threshold)
        }
    };
    let context = keys.get("Context").map(|context| context.to_lowercase());
    let kind = match context.as_deref() {
        Some("places" | "devices" | "mimetypes") => Some(Kind::Thing),
        // usrfm needs none of these.
        Some("animations" | "emblems" | "emotes" | "international" | "stock") => return None,
        Some(_) => Some(Kind::Tool),
        None => None,
    };
    Some(Folder {
        path: dir.join(path),
        kind,
        scale: number("Scale").unwrap_or(1),
        min,
        max,
    })
}

/// The theme and all it inherits, in the order in which they are searched.
struct Search {
    /// The folders for `Kind::Tool` and `Kind::Thing`, best size first.
    themes: Vec<[Vec<PathBuf>; 2]>,
    /// Real folders whose files may be used.
    allowed: HashSet<PathBuf>,
    /// The same file often has many names.
    files: HashMap<PathBuf, Option<Arc<str>>>,
}

impl Search {
    fn new(themes: Vec<Theme>) -> Self {
        let sorted = |mut theme: Theme| {
            // Folders for sharper screens have the same drawings.
            if theme.folders.iter().any(|folder| folder.scale == 1) {
                theme.folders.retain(|folder| folder.scale == 1);
            }
            [Kind::Tool, Kind::Thing].map(|kind| {
                let fits = |folder: &&Folder| folder.kind.is_none_or(|own| own == kind);
                let mut folders: Vec<&Folder> = theme.folders.iter().filter(fits).collect();
                folders.sort_by_key(|folder| folder.distance(kind.size()));
                folders.iter().map(|folder| folder.path.clone()).collect()
            })
        };
        Self {
            themes: themes.into_iter().map(sorted).collect(),
            allowed: HashSet::new(),
            files: HashMap::new(),
        }
    }

    fn find(&mut self, kind: Kind, names: &[&str]) -> Result<Option<Arc<str>>, String> {
        let mut problem = None;
        for theme in 0..self.themes.len() {
            for name in names {
                for extension in ["svg", "png"] {
                    let file = format!("{name}.{extension}");
                    let path = self.themes[theme][kind as usize]
                        .iter()
                        .map(|folder| folder.join(&file))
                        .find(|path| path.is_file());
                    let Some(path) = path else {
                        continue;
                    };
                    match self.read(&path) {
                        Ok(Some(text)) => return Ok(Some(text)),
                        Ok(None) => {}
                        Err(error) => {
                            problem = Some(format!("{} cannot be used: {error}.", path.display()));
                        }
                    }
                }
            }
        }
        problem.map_or(Ok(None), Err)
    }

    fn read(&mut self, path: &Path) -> Result<Option<Arc<str>>, String> {
        let real = path.canonicalize().map_err(|error| error.to_string())?;
        if let Some(text) = self.files.get(&real) {
            return Ok(text.clone());
        }
        let text = if self.is_allowed(&real) {
            read_icon(&real)
        } else {
            Err("it is a link to a file outside of the icon themes".into())
        };
        self.files.insert(real, text.as_ref().ok().cloned());
        text.map(Some)
    }

    /// Themes link to each other a lot, so a file may come from any theme.
    fn is_allowed(&mut self, real: &Path) -> bool {
        let Some(folder) = real.parent() else {
            return false;
        };
        if self.allowed.contains(folder) {
            return true;
        }
        let is_theme = folder
            .ancestors()
            .any(|folder| folder.join("index.theme").is_file());
        if is_theme {
            self.allowed.insert(folder.into());
        }
        is_theme
    }
}

pub fn read(dir: &Path) -> Result<Loaded, String> {
    read_with(dir, &roots())
}

fn read_with(dir: &Path, roots: &[PathBuf]) -> Result<Loaded, String> {
    let theme = Theme::read(dir)?;
    if theme.folders.is_empty() {
        return Err(format!("{} is a theme without icons.", dir.display()));
    }
    let mut pack = Loaded::default();
    pack.info.format = LINUX;
    pack.info.name = theme.name.clone().unwrap_or_else(|| folder_name(dir));

    let mut search = Search::new(with_parents(theme, dir, roots));
    for &icon in Icon::ALL {
        let (kind, names) = names(icon);
        match search.find(kind, names) {
            Ok(Some(text)) => {
                pack.icons.insert(icon, text);
            }
            Ok(None) => {}
            Err(problem) => pack.problem(problem),
        }
    }
    let mut own = |table: &[(&str, Names)]| {
        let mut found = HashMap::new();
        for (keys, names) in table {
            if let Ok(Some(text)) = search.find(Kind::Thing, names) {
                for key in keys.split_whitespace() {
                    found.insert(key.to_string(), text.clone());
                }
            }
        }
        found
    };
    pack.extensions = own(EXTENSIONS);
    pack.names = own(NAMES);
    Ok(pack)
}

fn with_parents(theme: Theme, dir: &Path, roots: &[PathBuf]) -> Vec<Theme> {
    let mut seen: HashSet<String> = HashSet::from([folder_name(dir)]);
    // Depth first, as the specification says, with hicolor at the end.
    let mut open: Vec<String> = vec!["hicolor".into()];
    let parents = |theme: &Theme| -> Vec<String> {
        let names = theme.inherits.iter().rev();
        names.filter(|name| *name != "hicolor").cloned().collect()
    };
    open.extend(parents(&theme));
    let mut themes = vec![theme];
    while let Some(name) = open.pop() {
        let mut parts = Path::new(&name).components();
        let is_name = matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        );
        if !is_name || themes.len() >= MAX_THEMES || !seen.insert(name.clone()) {
            continue;
        }
        let near = dir.parent().into_iter();
        let found = near
            .chain(roots.iter().map(PathBuf::as_path))
            .find_map(|root| Theme::read(&root.join(&name)).ok());
        if let Some(parent) = found {
            open.extend(parents(&parent));
            themes.push(parent);
        }
    }
    themes
}

/// Where icon themes are installed.
fn roots() -> Vec<PathBuf> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let mut roots = Vec::new();
    roots.extend(dirs::data_dir().map(|dir| dir.join("icons")));
    roots.extend(dirs::home_dir().map(|dir| dir.join(".icons")));
    let system = std::env::var_os("XDG_DATA_DIRS").filter(|dirs| !dirs.is_empty());
    let system = system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    roots.extend(
        std::env::split_paths(&system)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("icons")),
    );
    roots
}

/// Name and folder of the icon themes on this PC, sorted by name.
pub fn installed_themes() -> Vec<(String, PathBuf)> {
    themes_in(&roots())
}

fn themes_in(roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut seen = HashSet::new();
    let mut themes = Vec::new();
    for root in roots {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .collect();
        dirs.sort();
        for dir in dirs {
            let id = dir.file_name().map(OsStr::to_os_string);
            // hicolor only fills the gaps of other themes.
            if id.as_deref() == Some(OsStr::new("hicolor")) || seen.contains(&id) {
                continue;
            }
            let Ok(theme) = Theme::read(&dir) else {
                continue;
            };
            seen.insert(id);
            // Themes of mouse pointers have no folders for icons.
            if !theme.hidden && theme.folders.iter().any(|folder| folder.path.is_dir()) {
                themes.push((theme.name.unwrap_or_else(|| folder_name(&dir)), dir));
            }
        }
    }
    themes.sort_by_key(|(name, _)| name.to_lowercase());
    themes
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;

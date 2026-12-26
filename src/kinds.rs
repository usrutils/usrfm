// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What the type of a file is called.
//!
//! The names are usrfm's own, so they are the same on every system.

use std::path::Path;
use std::sync::{PoisonError, RwLock};

use crate::settings::{TypeNames, Types};

static TYPES: RwLock<Option<Types>> = RwLock::new(None);

pub fn choose(types: Types) {
    *TYPES.write().unwrap_or_else(PoisonError::into_inner) = Some(types);
}

pub fn kind(name: &Path, is_dir: bool) -> String {
    let types = TYPES.read().unwrap_or_else(PoisonError::into_inner);
    match &*types {
        Some(types) => name_of(name, is_dir, types),
        None => name_of(name, is_dir, &Types::default()),
    }
}

/// The file name comes in with its extension, for example `photo.JPG`.
fn name_of(name: &Path, is_dir: bool, types: &Types) -> String {
    if is_dir {
        return "Folder".into();
    }
    let Some(extension) = name.extension() else {
        return "File".into();
    };
    let extension = extension.to_string_lossy();
    let lower = extension.to_lowercase();
    if let Some(own) = types.names.get(&lower) {
        return own.clone();
    }
    let upper = extension.to_uppercase();
    match (types.style, known(&lower)) {
        (TypeNames::Extension, _) | (_, None) => format!("{upper} file"),
        (TypeNames::Simple, Some((name, _))) => name.into(),
        // "Rust code" says it already, while "Image" becomes "PNG image".
        (TypeNames::Detailed, Some((name, true))) => name.into(),
        (TypeNames::Detailed, Some((name, false))) => {
            let mut letters = name.chars();
            let first = letters.next().into_iter().flat_map(char::to_lowercase);
            format!("{upper} {}{}", first.collect::<String>(), letters.as_str())
        }
    }
}

/// The name, and whether it is about this extension alone.
fn known(extension: &str) -> Option<(&'static str, bool)> {
    let shared = |name| Some((name, false));
    let own = |name| Some((name, true));
    match extension {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "heic" | "heif" | "tif"
        | "tiff" | "jxl" | "qoi" | "tga" => shared("Image"),
        "svg" | "eps" | "ai" => shared("Vector image"),
        "ico" | "icns" => shared("Icon"),
        "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "raf" => shared("Raw photo"),
        "psd" => own("Photoshop image"),
        "xcf" => own("GIMP image"),
        "kra" => own("Krita image"),
        "blend" => own("Blender project"),
        "stl" | "obj" | "gltf" | "glb" | "fbx" | "3mf" | "step" => shared("3D model"),
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" | "aiff" | "wma" => shared("Audio"),
        "mid" | "midi" => own("MIDI music"),
        "m3u" | "m3u8" | "pls" => shared("Playlist"),
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "wmv" | "mpg" | "mpeg" => shared("Video"),
        "srt" | "vtt" | "ass" => shared("Subtitles"),
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" | "tgz" | "txz" => {
            shared("Archive")
        }
        "iso" | "img" => shared("Disk image"),
        "qcow2" | "vdi" | "vmdk" | "vhdx" => shared("Virtual disk"),
        "deb" | "rpm" | "flatpak" | "apk" | "snap" | "msi" | "pkg" | "msix" => shared("Package"),
        "flatpakref" | "flatpakrepo" => own("Flatpak link"),
        "appimage" | "exe" | "app" => shared("Program"),
        "dmg" => own("macOS disk image"),
        "dll" | "so" | "dylib" => shared("Library"),
        "desktop" => own("App entry"),
        "lnk" | "url" | "webloc" => shared("Link"),
        "pdf" => own("PDF document"),
        "doc" | "docx" | "odt" | "rtf" | "pages" => shared("Document"),
        "xls" | "xlsx" | "ods" | "numbers" => shared("Spreadsheet"),
        "ppt" | "pptx" | "odp" | "key" => shared("Presentation"),
        "epub" | "mobi" | "azw3" => shared("Book"),
        "txt" => own("Text"),
        "md" | "markdown" => own("Markdown"),
        "log" => own("Log"),
        "csv" | "tsv" => shared("Table"),
        "ttf" | "otf" | "woff" | "woff2" | "ttc" => shared("Font"),
        "toml" | "yaml" | "yml" | "ini" | "conf" | "cfg" => shared("Configuration"),
        "json" | "xml" | "ron" => shared("Data"),
        "db" | "sqlite" | "sqlite3" => shared("Database"),
        "rs" => own("Rust code"),
        "go" => own("Go code"),
        "py" => own("Python code"),
        "js" | "mjs" | "jsx" => own("JavaScript code"),
        "ts" | "tsx" => own("TypeScript code"),
        "c" | "h" => own("C code"),
        "cpp" | "cc" | "hpp" => own("C++ code"),
        "cs" => own("C# code"),
        "java" => own("Java code"),
        "kt" => own("Kotlin code"),
        "swift" => own("Swift code"),
        "lua" => own("Lua code"),
        "php" => own("PHP code"),
        "rb" => own("Ruby code"),
        "sql" => own("SQL code"),
        "html" | "htm" => own("Web page"),
        "css" | "scss" => own("Stylesheet"),
        "vue" | "svelte" => shared("Code"),
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" => shared("Script"),
        "peltontheme" => own("Theme file"),
        "xpal" => own("Color palette"),
        "torrent" => own("Torrent"),
        "ics" => own("Calendar"),
        "vcf" => own("Contact"),
        "eml" => own("Email"),
        "pem" | "crt" | "cer" => shared("Certificate"),
        "bak" | "old" => shared("Backup"),
        "part" | "crdownload" => own("Unfinished download"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_types_in_three_ways() {
        let name = |file: &str, style| {
            let types = Types {
                style,
                names: [("abc".to_string(), "My type".to_string())].into(),
            };
            name_of(Path::new(file), false, &types)
        };
        let all = |file| {
            [TypeNames::Simple, TypeNames::Detailed, TypeNames::Extension]
                .map(|style| name(file, style))
        };
        assert_eq!(all("a.PNG"), ["Image", "PNG image", "PNG file"]);
        assert_eq!(
            all("a.xpal"),
            ["Color palette", "Color palette", "XPAL file"]
        );
        assert_eq!(all("a.peltontheme")[0], "Theme file");
        assert_eq!(all("a.unknown")[0], "UNKNOWN file");
        assert_eq!(all("a.abc"), ["My type"; 3]);
        assert_eq!(all("Makefile")[0], "File");
    }
}

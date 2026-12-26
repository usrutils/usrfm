// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! The first bytes of a file, which say what it is no matter how it is called.

/// One kind of file and the bytes it has at fixed places.
#[derive(Debug, PartialEq, Eq)]
pub struct Known {
    pub name: &'static str,
    pub mime: &'static str,
    /// Names that such a file normally ends with. The first one stands for the kind.
    pub extensions: &'static [&'static str],
    pub parts: &'static [(usize, &'static [u8])],
    /// Is text as well, so it can have any name.
    pub text: bool,
}

const fn of(
    name: &'static str,
    mime: &'static str,
    extensions: &'static [&'static str],
    parts: &'static [(usize, &'static [u8])],
) -> Known {
    Known {
        name,
        mime,
        extensions,
        parts,
        text: false,
    }
}

const fn text(
    name: &'static str,
    mime: &'static str,
    extensions: &'static [&'static str],
    parts: &'static [(usize, &'static [u8])],
) -> Known {
    Known {
        text: true,
        ..of(name, mime, extensions, parts)
    }
}

/// Many formats are zip files with certain files inside.
const ZIP: &[&str] = &[
    "zip",
    "docx",
    "docm",
    "dotx",
    "xlsx",
    "xlsm",
    "xltx",
    "pptx",
    "pptm",
    "potx",
    "vsdx",
    "odt",
    "ods",
    "odp",
    "odg",
    "odf",
    "ott",
    "ots",
    "otp",
    "epub",
    "jar",
    "war",
    "ear",
    "aar",
    "apk",
    "apks",
    "aab",
    "ipa",
    "xpi",
    "crx",
    "whl",
    "cbz",
    "3mf",
    "kra",
    "ora",
    "kmz",
    "usdz",
    "nupkg",
    "vsix",
    "msix",
    "appx",
    "msixbundle",
    "appxbundle",
    "pages",
    "numbers",
    "key",
    "sketch",
    "fcstd",
    "mcpack",
    "mrpack",
    "ggb",
    "oxt",
    "wsz",
    "xmind",
    "pk3",
];
/// Office files with a password are kept in this older container.
const OLE: &[&str] = &[
    "doc", "dot", "xls", "xlt", "ppt", "pps", "pot", "msi", "msp", "msg", "vsd", "pub", "mpp",
    "docx", "xlsx", "pptx", "db",
];
const TIFF: &[&str] = &[
    "tif", "tiff", "nef", "cr2", "arw", "dng", "pef", "srw", "sr2", "3fr", "iiq",
];
const MP4: &[&str] = &[
    "mp4", "m4v", "m4a", "m4b", "mov", "3gp", "3g2", "f4v", "m4s",
];
const MATROSKA: &[&str] = &["mkv", "webm", "mka", "mks", "mk3d"];
const OGG: &[&str] = &["ogg", "oga", "ogv", "opus", "spx", "ogx"];
const PROGRAM: &[&str] = &[
    "elf", "so", "o", "ko", "appimage", "bin", "run", "out", "axf", "mod", "node",
];
const WINDOWS: &[&str] = &[
    "exe", "dll", "sys", "scr", "ocx", "cpl", "efi", "drv", "mui", "com", "ax", "winmd", "pyd",
    "node", "xll", "msstyles", "tlb",
];
const APPLE: &[&str] = &["dylib", "so", "o", "bundle", "node"];
const MPEG: &[&str] = &["mpg", "mpeg", "vob", "m2p", "mpv", "m2v"];
const MP3: &[&str] = &["mp3", "mp2", "mpga"];
const AAC: &[&str] = &["aac", "adts"];

/// The first match counts, so what says more comes first.
#[rustfmt::skip]
pub const KNOWN: &[Known] = &[
    of("PNG image", "image/png", &["png", "apng"], &[(0, b"\x89PNG\r\n\x1a\n")]),
    of("JPEG image", "image/jpeg", &["jpg", "jpeg", "jpe", "jfif", "mpo"], &[(0, b"\xff\xd8\xff")]),
    of("GIF image", "image/gif", &["gif"], &[(0, b"GIF87a")]),
    of("GIF image", "image/gif", &["gif"], &[(0, b"GIF89a")]),
    of("WebP image", "image/webp", &["webp"], &[(0, b"RIFF"), (8, b"WEBP")]),
    of("WAV audio", "audio/x-wav", &["wav", "wave"], &[(0, b"RIFF"), (8, b"WAVE")]),
    of("AVI video", "video/x-msvideo", &["avi"], &[(0, b"RIFF"), (8, b"AVI ")]),
    of("Animated cursor", "application/x-navi-animation", &["ani"], &[(0, b"RIFF"), (8, b"ACON")]),
    of("Canon raw photo", "image/x-canon-cr2", &["cr2"], &[(0, b"II*\0"), (8, b"CR")]),
    of("TIFF image", "image/tiff", TIFF, &[(0, b"II*\0")]),
    of("TIFF image", "image/tiff", TIFF, &[(0, b"MM\0*")]),
    of("Panasonic raw photo", "image/x-panasonic-rw2", &["rw2", "raw", "rwl"], &[(0, b"IIU\0")]),
    of("Olympus raw photo", "image/x-olympus-orf", &["orf"], &[(0, b"IIRO")]),
    of("Fujifilm raw photo", "image/x-fuji-raf", &["raf"], &[(0, b"FUJIFILM")]),
    of("Photoshop image", "image/vnd.adobe.photoshop", &["psd", "psb"], &[(0, b"8BPS")]),
    of("GIMP image", "image/x-xcf", &["xcf"], &[(0, b"gimp xcf")]),
    of("JPEG XL image", "image/jxl", &["jxl"], &[(0, b"\xff\x0a")]),
    of("JPEG XL image", "image/jxl", &["jxl"], &[(0, b"\0\0\0\x0cJXL \r\n\x87\n")]),
    of("QOI image", "image/qoi", &["qoi"], &[(0, b"qoif")]),
    of("Windows icon", "image/vnd.microsoft.icon", &["ico"], &[(0, b"\0\0\x01\0"), (5, b"\0")]),
    of("Windows cursor", "image/x-win-bitmap", &["cur"], &[(0, b"\0\0\x02\0"), (5, b"\0")]),
    of("macOS icon", "image/x-icns", &["icns"], &[(0, b"icns")]),
    of("BMP image", "image/bmp", &["bmp", "dib"], &[(0, b"BM"), (6, b"\0\0\0\0")]),
    of("HEIC image", "image/heic", &["heic", "heif", "hif"], &[(4, b"ftyphei")]),
    of("HEIF image", "image/heif", &["heif", "heic", "hif", "avif"], &[(4, b"ftypmif1")]),
    of("AVIF image", "image/avif", &["avif", "avifs"], &[(4, b"ftypavi")]),
    of("Canon raw photo", "image/x-canon-cr3", &["cr3"], &[(4, b"ftypcrx")]),
    of("QuickTime video", "video/quicktime", &["mov", "qt", "mp4"], &[(4, b"ftypqt  ")]),
    of("MPEG-4 audio", "audio/mp4", &["m4a", "m4b", "mp4", "m4r"], &[(4, b"ftypM4")]),
    of("MPEG-4 video", "video/mp4", MP4, &[(4, b"ftyp")]),
    of("Matroska or WebM video", "video/x-matroska", MATROSKA, &[(0, b"\x1a\x45\xdf\xa3")]),
    of("Flash video", "video/x-flv", &["flv"], &[(0, b"FLV\x01")]),
    of("Windows media", "video/x-ms-asf", &["wmv", "wma", "asf"], &[(0, b"\x30\x26\xb2\x75\x8e\x66\xcf\x11")]),
    of("MPEG video", "video/mpeg", MPEG, &[(0, b"\0\0\x01\xba")]),
    of("MPEG video", "video/mpeg", MPEG, &[(0, b"\0\0\x01\xb3")]),
    of("FLAC audio", "audio/flac", &["flac"], &[(0, b"fLaC")]),
    of("Opus audio", "audio/ogg", OGG, &[(0, b"OggS"), (28, b"OpusHead")]),
    of("Ogg media", "audio/ogg", OGG, &[(0, b"OggS")]),
    of("MP3 audio", "audio/mpeg", &["mp3", "mp2", "mpga", "aac", "flac"], &[(0, b"ID3")]),
    of("AAC audio", "audio/aac", AAC, &[(0, b"\xff\xf1")]),
    of("AAC audio", "audio/aac", AAC, &[(0, b"\xff\xf9")]),
    of("MP3 audio", "audio/mpeg", MP3, &[(0, b"\xff\xfb")]),
    of("MP3 audio", "audio/mpeg", MP3, &[(0, b"\xff\xf3")]),
    of("MP3 audio", "audio/mpeg", MP3, &[(0, b"\xff\xf2")]),
    of("AIFF audio", "audio/x-aiff", &["aiff", "aif", "aifc"], &[(0, b"FORM"), (8, b"AIF")]),
    of("MIDI music", "audio/midi", &["mid", "midi", "kar"], &[(0, b"MThd")]),
    of("EPUB book", "application/epub+zip", ZIP, &[(0, b"PK\x03\x04"), (30, b"mimetypeapplication/epub+zip")]),
    of("OpenDocument file", "application/vnd.oasis.opendocument", ZIP, &[(0, b"PK\x03\x04"), (30, b"mimetypeapplication/vnd.oasis.opendocument")]),
    of("Office document", "application/vnd.openxmlformats-officedocument", ZIP, &[(0, b"PK\x03\x04"), (30, b"[Content_Types].xml")]),
    of("Zip archive", "application/zip", ZIP, &[(0, b"PK\x03\x04")]),
    of("Empty zip archive", "application/zip", ZIP, &[(0, b"PK\x05\x06")]),
    of("7-Zip archive", "application/x-7z-compressed", &["7z", "cb7"], &[(0, b"7z\xbc\xaf\x27\x1c")]),
    of("RAR archive", "application/vnd.rar", &["rar", "cbr"], &[(0, b"Rar!\x1a\x07")]),
    of("Gzip archive", "application/gzip", &["gz", "tgz", "svgz", "emz", "blend", "z", "adz", "schematic", "nbt"], &[(0, b"\x1f\x8b")]),
    of("Bzip2 archive", "application/x-bzip2", &["bz2", "tbz", "tbz2", "tb2"], &[(0, b"BZh")]),
    of("XZ archive", "application/x-xz", &["xz", "txz"], &[(0, b"\xfd7zXZ\0")]),
    of("Zstandard archive", "application/zstd", &["zst", "tzst", "blend"], &[(0, b"\x28\xb5\x2f\xfd")]),
    of("LZ4 archive", "application/x-lz4", &["lz4", "tlz4"], &[(0, b"\x04\x22\x4d\x18")]),
    of("Tar archive", "application/x-tar", &["tar", "ova", "cbt", "gem"], &[(257, b"ustar")]),
    of("Cabinet archive", "application/vnd.ms-cab-compressed", &["cab", "msu"], &[(0, b"MSCF")]),
    of("Debian package", "application/vnd.debian.binary-package", &["deb", "udeb", "ipk"], &[(0, b"!<arch>\ndebian")]),
    of("Static library", "application/x-archive", &["a", "lib", "rlib", "deb"], &[(0, b"!<arch>\n")]),
    of("RPM package", "application/x-rpm", &["rpm"], &[(0, b"\xed\xab\xee\xdb")]),
    of("macOS package", "application/x-xar", &["pkg", "xar", "xip"], &[(0, b"xar!")]),
    of("SquashFS image", "application/vnd.squashfs", &["squashfs", "snap", "sfs", "sqsh"], &[(0, b"hsqs")]),
    of("Disc image", "application/vnd.efi.iso", &["iso", "udf"], &[(32769, b"CD001")]),
    of("QEMU disk", "application/x-qemu-disk", &["qcow2", "qcow"], &[(0, b"QFI\xfb")]),
    of("VirtualBox disk", "application/x-virtualbox-vdi", &["vdi"], &[(64, b"\x7f\x10\xda\xbe")]),
    of("Hyper-V disk", "application/x-virtualbox-vhdx", &["vhdx"], &[(0, b"vhdxfile")]),
    of("PDF document", "application/pdf", &["pdf", "ai"], &[(0, b"%PDF-")]),
    of("PostScript document", "application/postscript", &["ps", "eps", "ai"], &[(0, b"%!PS")]),
    text("Rich text", "application/rtf", &["rtf", "doc"], &[(0, b"{\\rtf")]),
    of("Older Office document", "application/x-ole-storage", OLE, &[(0, b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1")]),
    of("SQLite database", "application/vnd.sqlite3", &["sqlite", "sqlite3", "db", "db3", "gpkg", "mbtiles"], &[(0, b"SQLite format 3\0")]),
    of("Linux program or library", "application/x-executable", PROGRAM, &[(0, b"\x7fELF")]),
    of("Windows program or library", "application/vnd.microsoft.portable-executable", WINDOWS, &[(0, b"MZ")]),
    of("macOS program or library", "application/x-mach-binary", APPLE, &[(0, b"\xcf\xfa\xed\xfe")]),
    of("macOS program or library", "application/x-mach-binary", APPLE, &[(0, b"\xce\xfa\xed\xfe")]),
    of("Java class or macOS program", "application/java-vm", &["class", "dylib", "so", "o"], &[(0, b"\xca\xfe\xba\xbe")]),
    of("WebAssembly program", "application/wasm", &["wasm"], &[(0, b"\0asm")]),
    of("Android program", "application/vnd.android.dex", &["dex"], &[(0, b"dex\n")]),
    of("Windows shortcut", "application/x-ms-shortcut", &["lnk"], &[(0, b"L\0\0\0\x01\x14\x02\0")]),
    of("WOFF font", "font/woff", &["woff"], &[(0, b"wOFF")]),
    of("WOFF2 font", "font/woff2", &["woff2"], &[(0, b"wOF2")]),
    of("OpenType font", "font/otf", &["otf", "ttf"], &[(0, b"OTTO")]),
    of("TrueType font", "font/ttf", &["ttf", "otf"], &[(0, b"\0\x01\0\0\0")]),
    of("Font collection", "font/collection", &["ttc", "otc"], &[(0, b"ttcf")]),
    of("Blender project", "application/x-blender", &["blend", "blend1"], &[(0, b"BLENDER")]),
    of("glTF model", "model/gltf-binary", &["glb"], &[(0, b"glTF")]),
    of("Torrent", "application/x-bittorrent", &["torrent"], &[(0, b"d8:announce")]),
    text("Certificate or key", "application/x-pem-file", &["pem", "crt", "cer", "key", "csr"], &[(0, b"-----BEGIN ")]),
    text("XML", "application/xml", &["xml", "svg", "html", "xhtml", "plist"], &[(0, b"<?xml")]),
    text("Script", "text/x-script", &["sh", "py", "pl", "rb"], &[(0, b"#!")]),
    text("Text (UTF-8 with mark)", "text/plain", &["txt"], &[(0, b"\xef\xbb\xbf")]),
    text("Text (UTF-16)", "text/plain", &["txt"], &[(0, b"\xff\xfe")]),
    text("Text (UTF-16)", "text/plain", &["txt"], &[(0, b"\xfe\xff")]),
];

/// These names are used for many things, or their files need not start in a certain way.
const LOOSE: &[&str] = &[
    "a",
    "aac",
    "adts",
    "adz",
    "ai",
    "bin",
    "blend1",
    "cbr",
    "cbz",
    "cer",
    "com",
    "crt",
    "crx",
    "csr",
    "db",
    "doc",
    "dot",
    "gem",
    "heif",
    "ico",
    "key",
    "lib",
    "mod",
    "mov",
    "mp2",
    "mp3",
    "mpg",
    "mpeg",
    "mpga",
    "mpv",
    "msg",
    "nbt",
    "node",
    "o",
    "out",
    "pages",
    "pkg",
    "pot",
    "ppt",
    "pub",
    "qt",
    "raw",
    "run",
    "schematic",
    "so",
    "sys",
    "tar",
    "tlb",
    "torrent",
    "udf",
    "xls",
    "xlt",
    "z",
    "html",
    "xhtml",
    "xml",
    "svg",
    "plist",
    "sh",
    "py",
    "pl",
    "rb",
    "txt",
    "pem",
    "m2v",
    "m4s",
    "vob",
    "numbers",
    "msp",
    "mpp",
];

/// Text without a signature. A picture with one of these names is worth a word.
const TEXT: &[&str] = &[
    "bat", "c", "cfg", "conf", "cpp", "css", "csv", "go", "h", "hpp", "htm", "ini", "java", "js",
    "json", "log", "lua", "markdown", "md", "php", "ps1", "rs", "rst", "sql", "srt", "tex", "toml",
    "tsv", "tsx", "yaml", "yml",
];

pub fn find(head: &[u8]) -> Option<&'static Known> {
    let has = |(at, bytes): &(usize, &[u8])| head.get(*at..at + bytes.len()) == Some(*bytes);
    KNOWN.iter().find(|known| known.parts.iter().all(has))
}

/// Which of the first bytes belong to the signature.
pub fn is_marked(known: &Known, at: usize) -> bool {
    let mut parts = known.parts.iter();
    parts.any(|(start, bytes)| (*start..start + bytes.len()).contains(&at))
}

/// What to say when name and content do not belong together. `extension` is in lower case.
pub fn mismatch(extension: Option<&str>, found: Option<&Known>) -> Option<String> {
    let extension = extension?;
    let named = |known: &Known| known.extensions.contains(&extension);
    let has_signature = KNOWN.iter().any(named);
    match found {
        Some(found) if named(found) || found.text => None,
        Some(found) => (has_signature || TEXT.contains(&extension)).then(|| {
            let advice = if [PROGRAM, WINDOWS, APPLE].contains(&found.extensions) {
                "Be careful with programs that look like something else."
            } else {
                "Usually the file just has the wrong name."
            };
            format!(
                "The name ends in .{extension}, but the content is of another type: {}. {advice}",
                found.name
            )
        }),
        None => (has_signature && !LOOSE.contains(&extension)).then(|| {
            format!(
                "The name ends in .{extension}, but the file does not start like one. \
                 It may be damaged or have the wrong name."
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So many bytes are needed to find all of them.
    const NEEDED: usize = 32769 + 5;

    fn name(head: &[u8]) -> Option<&'static str> {
        find(head).map(|known| known.name)
    }

    #[test]
    fn finds_signatures_at_any_place() {
        assert_eq!(name(b"\x89PNG\r\n\x1a\n\0\0"), Some("PNG image"));
        assert_eq!(name(b"RIFF\x10\0\0\0WEBPVP8 "), Some("WebP image"));
        assert_eq!(name(b"RIFF\x10\0\0\0WAVEfmt "), Some("WAV audio"));
        assert_eq!(name(b"\0\0\0\x20ftypisom"), Some("MPEG-4 video"));
        assert_eq!(name(b"\0\0\0\x20ftypavif"), Some("AVIF image"));
        let mut tar = vec![b'a'; 512];
        tar[257..262].copy_from_slice(b"ustar");
        assert_eq!(name(&tar), Some("Tar archive"));
        let mut iso = vec![0; NEEDED];
        iso[32769..].copy_from_slice(b"CD001");
        assert_eq!(name(&iso), Some("Disc image"));
        for head in [&b""[..], b"P", b"hello", b"RIFF1234"] {
            assert_eq!(name(head), None);
        }
    }

    #[test]
    fn table_is_complete() {
        assert!(KNOWN.len() >= 60);
        for known in KNOWN {
            let end = known.parts.iter().map(|(at, bytes)| at + bytes.len()).max();
            assert!(end.unwrap() <= NEEDED && !known.extensions.is_empty());
            // Nothing before it takes its files away.
            let mut head = vec![0xaa; end.unwrap()];
            for (at, bytes) in known.parts {
                head[*at..at + bytes.len()].copy_from_slice(bytes);
            }
            assert_eq!(name(&head), Some(known.name));
        }
        for extension in LOOSE {
            let known = KNOWN.iter().any(|k| k.extensions.contains(extension));
            assert!(known, "{extension} is not in the table");
        }
    }

    #[test]
    fn warns_only_with_a_reason() {
        let zip = find(b"PK\x03\x04");
        for extension in ["docx", "odt", "jar", "apk", "epub", "zip", "abc", "1"] {
            assert_eq!(mismatch(Some(extension), zip), None, "{extension}");
        }
        let png = find(b"\x89PNG\r\n\x1a\n");
        assert_eq!(mismatch(Some("png"), png), None);
        assert_eq!(mismatch(None, png), None);
        assert!(mismatch(Some("jpg"), png).unwrap().contains("PNG image"));
        assert!(mismatch(Some("txt"), png).is_some());
        let program = find(b"MZ\x90\0");
        assert!(mismatch(Some("pdf"), program).is_some());
        // Text in a file that should not be text.
        assert!(mismatch(Some("png"), None).is_some());
        assert!(mismatch(Some("png"), find(b"#!/bin/sh")).is_none());
        for extension in ["txt", "mp3", "rs", "tar", "unknown"] {
            assert_eq!(mismatch(Some(extension), None), None, "{extension}");
        }
    }

    #[test]
    fn marks_the_signature() {
        let webp = find(b"RIFF\x10\0\0\0WEBP").unwrap();
        let marked: Vec<_> = (0..14).filter(|at| is_marked(webp, *at)).collect();
        assert_eq!(marked, [0, 1, 2, 3, 8, 9, 10, 11]);
    }
}

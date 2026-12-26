// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A folder with test files, removed at the end.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("usrfm-pre-{}-{count}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, data).unwrap();
        path
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request(path: &Path) -> Request {
    Request {
        path: path.into(),
        is_dir: path.is_dir(),
        show_hidden: false,
        size: None,
        modified: None,
        has_thumbs: false,
    }
}

/// The preview and the number of lines with colors.
fn loaded(path: &Path, thumbs: Option<&Thumbs>) -> (Loaded, usize) {
    let (events, received) = smol::channel::unbounded();
    load(&request(path), thumbs, &events);
    let Ok(Event::Loaded(loaded)) = received.try_recv() else {
        panic!("nothing is loaded");
    };
    let mut colored = 0;
    while let Ok(event) = received.try_recv() {
        match event {
            Event::Colors(spans) => colored += spans.len(),
            Event::Loaded(_) => panic!("loaded twice"),
        }
    }
    (loaded, colored)
}

fn lines(path: &Path) -> Vec<String> {
    match loaded(path, None).0.body {
        Body::Text { lines, .. } => lines.iter().map(|line| line.to_string()).collect(),
        other => panic!("{other:?}"),
    }
}

fn fact(loaded: &Loaded, name: &str) -> Option<String> {
    let mut facts = loaded.facts.iter();
    facts
        .find(|(known, _)| *known == name)
        .map(|(_, value)| value.clone())
}

#[test]
fn reads_text() {
    let files = Files::new();
    let path = files.write("a.rs", "fn main() {\r\n\tlet a = 1;\x1b\n}\n");
    assert_eq!(lines(&path), ["fn main() {", "    let a = 1;␛", "}"]);
    let (loaded, colored) = loaded(&path, None);
    assert_eq!(fact(&loaded, "Lines").as_deref(), Some("3"));
    assert_eq!((fact(&loaded, "Encoding"), colored), (None, 3));
    assert!(matches!(loaded.body, Body::Text { longest: 1, .. }));
}

#[test]
fn empty_and_missing_files() {
    let files = Files::new();
    let empty = files.write("a.txt", "");
    assert_eq!(
        loaded(&empty, None).0.body,
        Body::Note("This file is empty")
    );
    let gone = loaded(&files.0.join("gone.txt"), None).0.body;
    assert_eq!(gone, Body::Note("This file does not exist any more"));
}

#[test]
fn huge_files_are_cut() {
    let files = Files::new();
    let one_line = files.write("one.json", "x".repeat(5_000_000));
    let (text, _) = loaded(&one_line, None);
    assert_eq!(fact(&text, "Shown").as_deref(), Some("First 256.0 kB"));
    let shown = lines(&one_line);
    assert_eq!((shown.len(), shown[0].chars().count()), (1, MAX_LINE + 2));

    // 3 GB without using the disk. Zeros are no text.
    let huge = files.0.join("huge.txt");
    File::create(&huge).unwrap().set_len(3_000_000_000).unwrap();
    assert_eq!(loaded(&huge, None).0.body, Body::None);

    // The cut is inside of the last letter.
    let letters = files.write("letters.txt", "x".to_string() + &"é".repeat(200_000));
    let shown = lines(&letters);
    assert!(!shown[0].contains('\u{fffd}'));
    assert_eq!(fact(&loaded(&letters, None).0, "Encoding"), None);
}

#[test]
fn many_lines_are_fast() {
    let files = Files::new();
    let path = files.write("lines.rs", "\n".repeat(1_000_000));
    let start = std::time::Instant::now();
    assert_eq!(lines(&path).len(), MAX_TEXT);
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn finds_encodings() {
    let encoding = |data: &[u8]| decode(data, false);
    let utf16 = |text: &str, unit: fn(u16) -> [u8; 2]| {
        text.encode_utf16().flat_map(unit).collect::<Vec<u8>>()
    };
    let (little, big) = (
        utf16("Grüße 🎉\n", u16::to_le_bytes),
        utf16("Grüße 🎉\n", u16::to_be_bytes),
    );
    let marked = |mark: &[u8], data: &[u8]| [mark, data].concat();
    let is = |text: &str, name| Some((text.to_string(), name));
    let text = "Grüße 🎉\n";
    assert_eq!(
        encoding(&marked(b"\xff\xfe", &little)),
        is(text, "UTF-16 LE")
    );
    assert_eq!(encoding(&marked(b"\xfe\xff", &big)), is(text, "UTF-16 BE"));
    let long = utf16("some longer text", u16::to_le_bytes);
    assert_eq!(encoding(&long), is("some longer text", "UTF-16 LE"));
    let long = utf16("some longer text", u16::to_be_bytes);
    assert_eq!(encoding(&long), is("some longer text", "UTF-16 BE"));

    assert_eq!(encoding(b"\xef\xbb\xbfab"), is("ab", "UTF-8"));
    let old = b"Gr\xfc\xdfe f\xfcr 5 \x80";
    assert_eq!(encoding(old), is("Grüße für 5 €", "Probably Windows-1252"));
    let mistake = marked("äöüß".as_bytes(), b"\xff!");
    assert_eq!(encoding(&mistake), is("äöüß\u{fffd}!", "UTF-8 with errors"));
    // Without the cut this is a mistake.
    assert_eq!(decode(b"a\xc3", true), is("a", "UTF-8"));

    assert_eq!(encoding(b"\x7fELF\x02\x01\x01\0\0\0\0\0\x03\0"), None);
    assert_eq!(encoding(b"\x01\x02\x03abc"), None);
    assert_eq!(encoding(b"%PDF-1.7\n"), None);
    // Japanese in Shift JIS.
    assert_eq!(encoding(b"\x93\xfa\x96\x7b\x8c\xea\x82\xcc\x95\xb6"), None);
    // Noise.
    let noise: Vec<u8> = (0..4000_u32).map(|n| ((n * n * 7) >> 5) as u8).collect();
    assert_eq!(encoding(&noise), None);
}

#[cfg(unix)]
#[test]
fn no_permission_and_no_pipes() {
    use std::os::unix::fs::PermissionsExt;
    let files = Files::new();
    let path = files.write("secret.txt", "abc");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
    let dir = files.0.join("closed");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o0)).unwrap();
    let picture = files.write("secret.png", "abc");
    fs::set_permissions(&picture, fs::Permissions::from_mode(0o0)).unwrap();
    // Root can read everything.
    if File::open(&path).is_err() {
        let note = |path: &Path| loaded(path, None).0.body;
        assert_eq!(
            note(&path),
            Body::Note("You do not have permission to read this file")
        );
        assert_eq!(
            note(&dir),
            Body::Note("You do not have permission to open this folder")
        );
        let thumbs = Thumbs::open(&files.0.join("cache")).unwrap();
        assert_eq!(
            loaded(&picture, Some(&thumbs)).0.body,
            Body::Note("You do not have permission to read this file")
        );
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();

    // Reading it would wait forever.
    let pipe = files.0.join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    if made.is_ok_and(|status| status.success()) {
        assert_eq!(loaded(&pipe, None).0.body, Body::None);
    }
}

#[test]
fn shows_pictures_through_the_cache() {
    let files = Files::new();
    let path = files.0.join("a.png");
    image::RgbImage::new(1500, 30).save(&path).unwrap();
    assert_eq!(loaded(&path, None).0.body, Body::None);
    let thumbs = Thumbs::open(&files.0.join("cache")).unwrap();
    let (picture, _) = loaded(&path, Some(&thumbs));
    assert!(matches!(&picture.body, Body::Picture(shown) if *shown != path));
    assert_eq!(fact(&picture, "Dimensions").as_deref(), Some("1500 × 30"));
    let broken = files.write("b.png", "no picture");
    let note = Body::Note("This picture cannot be shown");
    assert_eq!(loaded(&broken, Some(&thumbs)).0.body, note);
}

#[test]
fn lists_folders() {
    let files = Files::new();
    let dir = files.0.join("dir");
    fs::create_dir_all(dir.join("Sub")).unwrap();
    assert_eq!(
        fact(&loaded(&files.0, None).0, "Items").as_deref(),
        Some("1")
    );
    for name in ["dir/b", "dir/A", "dir/.hidden"] {
        files.write(name, "");
    }
    let (folder, _) = loaded(&dir, None);
    let names = [("Sub", true), ("A", false), ("b", false)];
    let names = names.map(|(name, is_dir)| (name.into(), is_dir));
    assert_eq!(folder.body, Body::Folder(names.into()));
    assert_eq!(fact(&folder, "Items").as_deref(), Some("3"));
}

#[test]
fn reads_markdown() {
    let files = Files::new();
    let (page, _) = loaded(&files.write("a.md", "# Hi\n\n- a"), None);
    assert!(matches!(&page.body, Body::Markdown(blocks) if blocks.len() == 2));
}

#[test]
fn stops_when_nobody_listens() {
    let files = Files::new();
    let path = files.write("a.rs", "fn a() {}\n".repeat(20_000));
    let (events, received) = smol::channel::unbounded();
    drop(received);
    let start = std::time::Instant::now();
    load(&request(&path), None, &events);
    assert!(start.elapsed().as_secs() < 1);
}

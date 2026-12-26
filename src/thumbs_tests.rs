// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use std::sync::Barrier;
use std::sync::atomic::AtomicUsize;

use image::{ExtendedColorType, ImageEncoder, Rgb, RgbImage, Rgba};

use super::*;

/// A folder that is removed after the test.
struct Files(PathBuf);

impl Files {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "usrfm-thumbs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn open(&self) -> Thumbs {
        Thumbs::open(&self.cache()).unwrap()
    }

    fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }

    fn write(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, data).unwrap();
        path
    }

    /// Left half red, right half blue.
    fn picture(&self, name: &str, width: u32, height: u32) -> PathBuf {
        let path = self.0.join(name);
        halves(width, height).save(&path).unwrap();
        path
    }

    fn cached(&self) -> Vec<PathBuf> {
        own_files(&self.cache().canonicalize().unwrap())
            .unwrap()
            .into_iter()
            .map(|(path, _)| path)
            .collect()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn halves(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, _| {
        Rgb(if x < width / 2 {
            [255, 0, 0]
        } else {
            [0, 0, 255]
        })
    })
}

fn load(path: &Path) -> DynamicImage {
    image::open(path).unwrap()
}

fn is_red(pixel: &Rgb<u8>) -> bool {
    pixel[0] > 200 && pixel[2] < 60
}

fn set_mtime(path: &Path, time: SystemTime) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

#[test]
fn knows_the_extensions() {
    for name in ["a.PNG", "a.jpeg", "a.svg", "a.tiff", "/x/a.b.webp"] {
        assert!(can_preview(Path::new(name)), "{name}");
    }
    for name in ["a.txt", "png", ".png", "a.svgz", "a.png.part"] {
        assert!(!can_preview(Path::new(name)), "{name}");
    }
}

#[test]
fn makes_and_reuses() {
    let files = Files::new();
    let source = files.picture("wide.png", 2000, 1000);
    let thumbs = files.open();
    let small = thumbs.get(&source, Side::Small).unwrap();
    let large = thumbs.get(&source, Side::Large).unwrap();
    assert_eq!(
        own_id(small.file_name().unwrap())
            .unwrap()
            .get_version_num(),
        7
    );
    assert_eq!(small.extension().unwrap(), "jpg");
    let image = load(&small).into_rgb8();
    assert_eq!(image.dimensions(), (256, 128));
    assert!(is_red(image.get_pixel(20, 60)) && !is_red(image.get_pixel(230, 60)));
    assert_eq!(load(&large).width(), 1024);

    assert_eq!(thumbs.get(&source, Side::Small).unwrap(), small);
    drop(thumbs);
    let thumbs = files.open();
    assert_eq!(thumbs.get(&source, Side::Small).unwrap(), small);
    assert_eq!(files.cached().len(), 2);

    // Missing and incomplete files are made again.
    fs::remove_file(&small).unwrap();
    let again = thumbs.get(&source, Side::Small).unwrap();
    assert_eq!(load(&again).width(), 256);
    fs::write(&again, "").unwrap();
    assert_eq!(
        load(&thumbs.get(&source, Side::Small).unwrap()).width(),
        256
    );
}

#[test]
fn makes_all_formats() {
    let files = Files::new();
    let thumbs = files.open();
    for name in ["a.jpg", "a.gif", "a.webp", "a.bmp", "a.tiff"] {
        let source = files.picture(name, 600, 300);
        let thumb = thumbs.get(&source, Side::Small).expect(name);
        assert_eq!(load(&thumb).width(), 256, "{name}");
    }
    let icon = files.0.join("a.ico");
    RgbaImage::new(128, 128).save(&icon).unwrap();
    assert_eq!(load(&thumbs.get(&icon, Side::Small).unwrap()).width(), 128);
}

#[test]
fn small_pictures_are_not_cached() {
    let files = Files::new();
    let source = files.picture("small.png", 256, 100);
    let thumbs = files.open();
    assert_eq!(thumbs.get(&source, Side::Small).unwrap(), source);
    assert!(files.cached().is_empty());

    // Small sides, but a large file.
    let mut data = fs::read(&source).unwrap();
    data.resize(SMALL_FILE as usize + 1, 0);
    let padded = files.write("padded.png", data);
    let thumb = thumbs.get(&padded, Side::Small).unwrap();
    assert_ne!(thumb, padded);
    assert_eq!(load(&thumb).width(), 256);
}

#[test]
fn makes_again_after_a_change() {
    let files = Files::new();
    let source = files.picture("a.png", 600, 300);
    let thumbs = files.open();
    let old = thumbs.get(&source, Side::Small).unwrap();
    files.picture("a.png", 300, 600);
    set_mtime(&source, SystemTime::now() + Duration::from_secs(9));
    let new = thumbs.get(&source, Side::Small).unwrap();
    assert_eq!(load(&new).height(), 256);
    assert!(!old.exists());

    files.picture("a.png", 50, 50);
    assert_eq!(thumbs.get(&source, Side::Small).unwrap(), source);
    assert!(files.cached().is_empty());
}

#[test]
fn remembers_broken_pictures() {
    let files = Files::new();
    let good = fs::read(files.picture("good.png", 600, 300)).unwrap();
    let mut broken = good.clone();
    broken[8..].fill(7);
    let source = files.write("a.png", broken);
    let time = SystemTime::now() - Duration::from_secs(100);
    set_mtime(&source, time);
    let thumbs = files.open();
    assert_eq!(thumbs.get(&source, Side::Small), None);

    // The same time and size: not even looked at.
    fs::write(&source, good).unwrap();
    set_mtime(&source, time);
    assert_eq!(thumbs.get(&source, Side::Small), None);
    set_mtime(&source, SystemTime::now());
    assert!(thumbs.get(&source, Side::Small).is_some());
}

#[test]
fn refuses_huge_pictures() {
    let files = Files::new();
    // Only the header of a BMP with 20000 x 20000 pixels.
    let mut data = b"BM".to_vec();
    data.extend([0; 8]);
    data.extend(54u32.to_le_bytes());
    data.extend(40u32.to_le_bytes());
    data.extend(20_000i32.to_le_bytes());
    data.extend(20_000i32.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(24u16.to_le_bytes());
    data.extend([0; 24]);
    let source = files.write("huge.bmp", data);
    let thumbs = files.open();
    assert_eq!(thumbs.get(&source, Side::Small), None);

    let long = files.write("long.png", "");
    File::options()
        .write(true)
        .open(&long)
        .unwrap()
        .set_len(MAX_FILE + 1)
        .unwrap();
    assert_eq!(thumbs.get(&long, Side::Small), None);
    assert_eq!(thumbs.get(&files.0.join("missing.png"), Side::Small), None);
    let folder = files.0.join("folder.png");
    fs::create_dir(&folder).unwrap();
    assert_eq!(thumbs.get(&folder, Side::Small), None);
}

#[test]
fn applies_the_rotation() {
    // Orientation 6: turn it 90 degrees to the right to see it upright.
    let exif = [
        b"MM\0\x2a\0\0\0\x08".as_slice(),
        b"\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0",
    ]
    .concat();
    let files = Files::new();
    let thumbs = files.open();
    for (name, width, height) in [("large.jpg", 800, 400), ("small.jpg", 200, 100)] {
        let mut data = Vec::new();
        let mut encoder = JpegEncoder::new(&mut data);
        encoder.set_exif_metadata(exif.clone()).unwrap();
        encoder
            .write_image(
                &halves(width, height),
                width,
                height,
                ExtendedColorType::Rgb8,
            )
            .unwrap();
        let source = files.write(name, data);
        let image = load(&thumbs.get(&source, Side::Small).unwrap()).into_rgb8();
        assert_eq!(image.width() * 2, image.height(), "{name}");
        // Left is now at the top.
        assert!(is_red(image.get_pixel(image.width() / 2, 10)));
        assert!(!is_red(
            image.get_pixel(image.width() / 2, image.height() - 10)
        ));
    }
}

#[test]
fn keeps_transparency() {
    let files = Files::new();
    let thumbs = files.open();
    // The hidden color of the transparent half is green.
    let source = files.0.join("a.png");
    RgbaImage::from_fn(601, 601, |x, _| {
        Rgba(if x < 300 {
            [0, 255, 0, 0]
        } else {
            [255, 0, 0, 255]
        })
    })
    .save(&source)
    .unwrap();
    let thumb = thumbs.get(&source, Side::Small).unwrap();
    assert_eq!(thumb.extension().unwrap(), "png");
    let image = load(&thumb).into_rgba8();
    assert_eq!(image.get_pixel(5, 100)[3], 0);
    assert_eq!(image.get_pixel(250, 100).0, [255, 0, 0, 255]);
    assert!(image.pixels().all(|pixel| pixel[1] < 10));

    let opaque = files.0.join("opaque.png");
    RgbaImage::from_pixel(600, 600, Rgba([9, 9, 9, 255]))
        .save(&opaque)
        .unwrap();
    let thumb = thumbs.get(&opaque, Side::Small).unwrap();
    assert_eq!(thumb.extension().unwrap(), "jpg");
}

#[test]
fn draws_svg_without_other_files() {
    let files = Files::new();
    let red = files.picture("red.png", 600, 600);
    let svg = |inside: &str| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
            width="600" height="300">{inside}</svg>"#
        )
    };
    let thumbs = files.open();
    let get = |name: &str, inside: &str| {
        let source = files.write(name, svg(inside));
        load(&thumbs.get(&source, Side::Small).unwrap()).into_rgba8()
    };
    let image = get("a.svg", r#"<rect width="300" height="300" fill="red"/>"#);
    assert_eq!(image.dimensions(), (256, 128));
    assert_eq!(image.get_pixel(20, 20).0, [255, 0, 0, 255]);
    assert_eq!(image.get_pixel(200, 20)[3], 0);

    for href in [red.to_str().unwrap(), "red.png"] {
        let picture = format!(r#"<image width="600" height="300" xlink:href="{href}"/>"#);
        assert!(get("b.svg", &picture).pixels().all(|pixel| pixel[3] == 0));
        fs::remove_file(files.0.join("b.svg")).unwrap();
    }
    let broken = files.write("c.svg", "<svg");
    assert_eq!(thumbs.get(&broken, Side::Small), None);
    let deep = files.write(
        "d.svg",
        svg(&("<g>".repeat(50_000) + &"</g>".repeat(50_000))),
    );
    assert_eq!(thumbs.get(&deep, Side::Small), None);
}

#[test]
fn removes_the_least_recently_used() {
    let files = Files::new();
    let thumbs = files.open();
    let sources: Vec<_> = (0..4)
        .map(|i| files.picture(&format!("{i}.png"), 600, 300))
        .collect();
    let made: Vec<_> = sources
        .iter()
        .map(|source| thumbs.get(source, Side::Small).unwrap())
        .collect();
    // Number 0 is the oldest, until it is used again.
    for (i, source) in sources.iter().enumerate() {
        lock(&thumbs.0.db)
            .execute(
                "UPDATE thumbs SET last_used = ?1 WHERE path = ?2",
                params![i as i64, source.as_os_str().as_encoded_bytes()],
            )
            .unwrap();
    }
    thumbs.get(&sources[0], Side::Small).unwrap();
    drop(thumbs);

    let each = fs::metadata(&made[0]).unwrap().len();
    Thumbs::open_with(&files.cache(), each * 5 / 2).unwrap();
    let left: Vec<_> = made.iter().map(|path| path.exists()).collect();
    assert_eq!(left, [true, false, false, true]);
}

#[test]
fn checks_the_total_after_a_hundred_files() {
    let files = Files::new();
    let data = fs::read(files.picture("a.png", 300, 30)).unwrap();
    let thumbs = Thumbs::open_with(&files.cache(), 1).unwrap();
    for i in 0..CHECK_EVERY {
        assert_eq!(files.cached().len() as u64, i);
        let source = files.write(&format!("{i}.png"), &data);
        thumbs.get(&source, Side::Small);
    }
    assert!(files.cached().is_empty());
}

#[test]
fn rebuilds_a_broken_cache() {
    let files = Files::new();
    let source = files.picture("a.png", 600, 300);
    let breaks: [fn(&Path); 3] = [
        |db| {
            fs::write(
                db,
                "not a database, but long enough to be read as one".repeat(99),
            )
            .unwrap()
        },
        |db| {
            let db = Connection::open(db).unwrap();
            db.pragma_update(None, "user_version", VERSION + 1).unwrap();
        },
        |db| {
            let db = Connection::open(db).unwrap();
            db.execute_batch("DROP TABLE thumbs").unwrap();
        },
    ];
    for damage in breaks {
        let thumbs = files.open();
        let old = thumbs.get(&source, Side::Small).unwrap();
        drop(thumbs);
        damage(&files.cache().join("cache.db"));
        let thumbs = files.open();
        assert!(!old.exists());
        assert!(thumbs.get(&source, Side::Small).unwrap().exists());
    }
}

#[test]
fn removes_only_its_own_files() {
    let files = Files::new();
    drop(files.open());
    let id = Uuid::now_v7();
    let old = "01890000-0000-7000-8000-000000000000";
    let foreign = [
        "holiday.jpg".to_string(),
        format!("{id}.txt"),
        format!("{}.jpg", id.simple()),
        "00000000-0000-4000-8000-000000000000.jpg".into(),
    ];
    let orphans = [format!("{id}.jpg"), format!("{old}.part")];
    let unfinished = format!("{id}.part");
    for name in foreign.iter().chain(&orphans).chain([&unfinished]) {
        fs::write(files.cache().join(name), "x").unwrap();
    }
    let exists = |name: &String| files.cache().join(name).exists();
    drop(files.open());
    assert!(!orphans.iter().any(exists));
    // Another window can be writing it.
    assert!(exists(&unfinished));

    fs::write(files.cache().join("cache.db"), "broken".repeat(999)).unwrap();
    drop(files.open());
    assert!(foreign.iter().all(exists));
    assert!(!exists(&unfinished));
}

#[test]
fn makes_a_picture_only_once() {
    let files = Files::new();
    let source = files.picture("a.png", 1500, 1500);
    let thumbs = files.open();
    let start = Barrier::new(8);
    let made: HashSet<_> = thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let thumbs = thumbs.clone();
                let (start, source) = (&start, &source);
                scope.spawn(move || {
                    start.wait();
                    thumbs.get(source, Side::Small).unwrap()
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(made.len(), 1);
    assert_eq!(thumbs.0.made.load(Ordering::Relaxed), 1);
    assert!(lock(&thumbs.0.busy).is_empty());
}

#[test]
fn several_windows_share_the_cache() {
    let files = Files::new();
    let sources: Vec<_> = (0..12)
        .map(|i| files.picture(&format!("{i}.png"), 400, 400))
        .collect();
    let start = Barrier::new(4);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                start.wait();
                let thumbs = files.open();
                for source in &sources {
                    assert!(thumbs.get(source, Side::Small).is_some());
                }
            });
        }
    });
    drop(files.open());
    assert_eq!(files.cached().len(), sources.len());
}

#[test]
fn ignores_its_own_folder() {
    let files = Files::new();
    let source = files.picture("a.png", 2000, 1000);
    let thumbs = files.open();
    let thumb = thumbs.get(&source, Side::Large).unwrap();
    assert_eq!(thumbs.get(&thumb, Side::Small), None);
}

#[cfg(unix)]
#[test]
fn the_folder_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let files = Files::new();
    fs::create_dir(files.cache()).unwrap();
    fs::set_permissions(files.cache(), fs::Permissions::from_mode(0o755)).unwrap();
    files.open();
    let mode = fs::metadata(files.cache()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

/// Run with `cargo test thumbs::tests::speed -- --ignored --nocapture`.
#[test]
#[ignore = "only measures"]
fn speed() {
    let files = Files::new();
    let source = files.0.join("a.jpg");
    RgbImage::from_fn(6000, 4000, |x, y| {
        let noise = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 27;
        Rgb([(x / 24) as u8, (y / 16) as u8, 100 + noise as u8])
    })
    .save(&source)
    .unwrap();
    println!("source: {} kB", fs::metadata(&source).unwrap().len() / 1024);
    let thumbs = files.open();
    for side in [Side::Small, Side::Large] {
        for what in ["new", "cached"] {
            let start = std::time::Instant::now();
            thumbs.get(&source, side).unwrap();
            println!("{side:?} {what}: {:?}", start.elapsed());
        }
    }
}

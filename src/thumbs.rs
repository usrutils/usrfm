// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Small versions of pictures, kept in the cache folder.
//!
//! `cache.db` knows which file belongs to which picture. The files are named by a UUIDv7.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io::{self, BufReader, Cursor};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use resvg::{tiny_skia, usvg};
use rusqlite::{Connection, ErrorCode, OptionalExtension, TransactionBehavior, params};
use uuid::Uuid;

/// Change it together with the table. Other versions of the cache are thrown away.
const VERSION: i64 = 1;
const TABLE: &str = "CREATE TABLE thumbs (
    path BLOB NOT NULL,
    side INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    size INTEGER NOT NULL,
    id BLOB,                    -- NULL: the picture is broken
    png INTEGER NOT NULL,
    bytes INTEGER NOT NULL,
    last_used INTEGER NOT NULL,
    PRIMARY KEY (path, side)
) STRICT;";

const MAX_TOTAL: u64 = 512 * 1024 * 1024;
/// Broken pictures have no file, so the total does not limit them.
const MAX_BROKEN: i64 = 10_000;
/// New files between two checks of the total.
const CHECK_EVERY: u64 = 100;

const MAX_FILE: u64 = 200 * 1024 * 1024;
/// An SVG needs many times its size in memory, and drawings are never this large.
const MAX_SVG: u64 = 16 * 1024 * 1024;
const MAX_PIXELS: u64 = 100_000_000;
const MAX_MEMORY: u64 = 512 * 1024 * 1024;
/// Larger pictures are decoded one at a time, to save memory.
const BIG_PIXELS: u64 = 32_000_000;
/// Smaller files can be shown as they are.
const SMALL_FILE: u64 = 512 * 1024;

/// `last_used` is only written again after this time.
const TOUCH_MS: i64 = 60 * 60 * 1000;
/// Unfinished files of this age are from a crash.
const PART_AGE: Duration = Duration::from_secs(60 * 60);

/// The longest side of a thumbnail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Small,
    Large,
}

impl Side {
    pub fn pixels(self) -> u32 {
        match self {
            Self::Small => 256,
            Self::Large => 1024,
        }
    }
}

/// Decided by the extension only, so it is fast.
pub fn can_preview(path: &Path) -> bool {
    is_svg(path)
        || extension(path).is_some_and(|e| {
            matches!(
                e.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff"
            )
        })
}

fn is_svg(path: &Path) -> bool {
    extension(path).is_some_and(|e| e == "svg")
}

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_lowercase())
}

/// The thumbnail cache. Clones share everything.
#[derive(Clone)]
pub struct Thumbs(Arc<Inner>);

struct Inner {
    /// Without symbolic links.
    dir: PathBuf,
    db: Mutex<Connection>,
    /// What the threads are working on right now.
    busy: Mutex<HashSet<(PathBuf, Side)>>,
    done: Condvar,
    /// New files since the start.
    made: AtomicU64,
    max_total: u64,
}

/// Frees the picture for other threads, also after a panic.
struct Claim<'a>(&'a Inner, (PathBuf, Side));

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        lock(&self.0.busy).remove(&self.1);
        self.0.done.notify_all();
    }
}

/// When these are the same, the picture is the same.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    mtime: i64,
    size: i64,
}

impl Stamp {
    fn of(meta: &Metadata) -> Self {
        let mtime = meta
            .modified()
            .map_or(0, |time| match time.duration_since(UNIX_EPOCH) {
                Ok(after) => after.as_nanos() as i64,
                Err(before) => -(before.duration().as_nanos() as i64),
            });
        Self {
            mtime,
            size: meta.len() as i64,
        }
    }
}

enum Found {
    Thumb(PathBuf),
    Broken,
    Nothing,
}

enum Picture {
    /// Small enough to be shown as it is.
    Original,
    Thumb(DynamicImage),
}

/// A file in the cache folder that has a row.
#[derive(Clone, Copy)]
struct Stored {
    id: Uuid,
    png: bool,
}

impl Stored {
    fn path(self, dir: &Path) -> PathBuf {
        let extension = if self.png { "png" } else { "jpg" };
        dir.join(format!("{}.{extension}", self.id))
    }
}

impl Thumbs {
    pub fn open(dir: &Path) -> Result<Self, String> {
        Self::open_with(dir, MAX_TOTAL)
    }

    fn open_with(dir: &Path, max_total: u64) -> Result<Self, String> {
        let error = |error: io::Error| format!("{}: {error}", dir.display());
        create_private(dir).map_err(error)?;
        let dir = dir.canonicalize().map_err(error)?;
        let db = match prepare(&dir, max_total) {
            Err(error) if is_broken(&error) => {
                clear(&dir).map_err(|error| error.to_string())?;
                prepare(&dir, max_total)
            }
            result => result,
        };
        Ok(Self(Arc::new(Inner {
            dir,
            db: Mutex::new(db.map_err(|error| error.to_string())?),
            busy: Mutex::default(),
            done: Condvar::new(),
            made: AtomicU64::new(0),
            max_total,
        })))
    }

    /// The file to show for a picture: a thumbnail, or the picture itself when it is small.
    /// `None` when there is no preview. Can take seconds, so call it in the background.
    pub fn get(&self, path: &Path, side: Side) -> Option<PathBuf> {
        if !can_preview(path) {
            return None;
        }
        let inner = &*self.0;
        let _claim = inner.claim(path, side);

        // Opening something like a pipe would wait forever.
        let meta = fs::metadata(path).ok().filter(Metadata::is_file)?;
        let max = if is_svg(path) { MAX_SVG } else { MAX_FILE };
        if meta.len() > max {
            return None;
        }
        let stamp = Stamp::of(&meta);
        match inner.find(path, side, stamp).ok()? {
            Found::Thumb(file) => return Some(file),
            Found::Broken => return None,
            Found::Nothing => {}
        }
        if path.canonicalize().ok()?.starts_with(&inner.dir) {
            return None;
        }

        // A decoder can panic on a broken file.
        let picture = catch_unwind(AssertUnwindSafe(|| {
            if is_svg(path) {
                draw_svg(path, side)
            } else {
                decode(path, side, meta.len())
            }
        }));
        match picture.ok().flatten() {
            Some(Picture::Original) => {
                let _ = inner.forget(path, side);
                Some(path.to_path_buf())
            }
            Some(Picture::Thumb(image)) => inner.store(path, side, stamp, image),
            None => {
                // An unplugged drive is not a broken picture.
                if is_readable(path, stamp) {
                    let _ = inner.save_row(path, side, stamp, None, 0);
                }
                None
            }
        }
    }
}

impl Inner {
    /// Waits while another thread works on the same picture.
    fn claim(&self, path: &Path, side: Side) -> Claim<'_> {
        let key = (path.to_path_buf(), side);
        let mut busy = self
            .done
            .wait_while(lock(&self.busy), |busy| busy.contains(&key))
            .unwrap_or_else(PoisonError::into_inner);
        busy.insert(key.clone());
        Claim(self, key)
    }

    fn find(&self, path: &Path, side: Side, stamp: Stamp) -> rusqlite::Result<Found> {
        let key = path.as_os_str().as_encoded_bytes();
        let db = lock(&self.db);
        let row = db
            .prepare_cached(
                "SELECT id, png, bytes, last_used FROM thumbs
                 WHERE path = ?1 AND side = ?2 AND mtime = ?3 AND size = ?4",
            )?
            .query_row(
                params![key, side.pixels(), stamp.mtime, stamp.size],
                |row| {
                    Ok((
                        stored(row.get(0)?, row.get(1)?),
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((stored, bytes, last_used)) = row else {
            return Ok(Found::Nothing);
        };
        let now = now_ms();
        // The clock can also have been wrong before.
        if (now - last_used).abs() > TOUCH_MS {
            // The thumbnail is still good when this fails.
            let _ = db.execute(
                "UPDATE thumbs SET last_used = ?3 WHERE path = ?1 AND side = ?2",
                params![key, side.pixels(), now],
            );
        }
        drop(db);
        let Some(stored) = stored else {
            return Ok(Found::Broken);
        };
        let file = stored.path(&self.dir);
        // After a power loss the file can be missing or incomplete.
        let complete = fs::metadata(&file).is_ok_and(|meta| meta.len() as i64 == bytes);
        Ok(if complete {
            Found::Thumb(file)
        } else {
            Found::Nothing
        })
    }

    fn store(&self, path: &Path, side: Side, stamp: Stamp, image: DynamicImage) -> Option<PathBuf> {
        let png = image.color().has_alpha();
        let data = encode(&image, png)?;
        let stored = Stored {
            id: Uuid::now_v7(),
            png,
        };
        let file = stored.path(&self.dir);
        let part = file.with_extension("part");
        // The row comes before the final name: another window removes files without a row.
        let result = fs::write(&part, &data).is_ok()
            && self
                .save_row(path, side, stamp, Some(stored), data.len())
                .is_ok()
            && fs::rename(&part, &file).is_ok();
        if !result {
            let _ = fs::remove_file(&part);
            return None;
        }
        let made = self.made.fetch_add(1, Ordering::Relaxed) + 1;
        if made.is_multiple_of(CHECK_EVERY) {
            let _ = shrink_cache(&mut lock(&self.db), &self.dir, self.max_total);
        }
        Some(file)
    }

    /// Replaces the row and removes the file of the old one.
    fn save_row(
        &self,
        path: &Path,
        side: Side,
        stamp: Stamp,
        new: Option<Stored>,
        bytes: usize,
    ) -> rusqlite::Result<()> {
        let key = path.as_os_str().as_encoded_bytes();
        let mut db = lock(&self.db);
        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = take_row(&change, key, side)?;
        change.execute(
            "INSERT INTO thumbs (path, side, mtime, size, id, png, bytes, last_used)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                key,
                side.pixels(),
                stamp.mtime,
                stamp.size,
                new.map(|new| new.id.into_bytes()),
                new.is_some_and(|new| new.png),
                bytes as i64,
                now_ms(),
            ],
        )?;
        change.commit()?;
        if let Some(old) = old {
            let _ = fs::remove_file(old.path(&self.dir));
        }
        Ok(())
    }

    fn forget(&self, path: &Path, side: Side) -> rusqlite::Result<()> {
        let old = take_row(&lock(&self.db), path.as_os_str().as_encoded_bytes(), side)?;
        if let Some(old) = old {
            let _ = fs::remove_file(old.path(&self.dir));
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as i64)
}

fn is_readable(path: &Path, stamp: Stamp) -> bool {
    let read = || -> io::Result<bool> {
        let mut file = File::open(path)?;
        io::copy(&mut file, &mut io::sink())?;
        Ok(Stamp::of(&file.metadata()?) == stamp)
    };
    read().unwrap_or(false)
}

// The database and the files.

fn stored(id: Option<[u8; 16]>, png: bool) -> Option<Stored> {
    id.map(|id| Stored {
        id: Uuid::from_bytes(id),
        png,
    })
}

fn take_row(db: &Connection, key: &[u8], side: Side) -> rusqlite::Result<Option<Stored>> {
    db.query_row(
        "DELETE FROM thumbs WHERE path = ?1 AND side = ?2 RETURNING id, png",
        params![key, side.pixels()],
        |row| Ok(stored(row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map(Option::flatten)
}

fn create_private(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        builder.mode(0o700).create(dir)?;
        // The folder can be older than this rule.
        if fs::metadata(dir)?.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    builder.create(dir)
}

fn prepare(dir: &Path, max_total: u64) -> rusqlite::Result<Connection> {
    let mut db = Connection::open(dir.join("cache.db"))?;
    // Several windows can write at the same time.
    db.busy_timeout(Duration::from_secs(5))?;
    // Some file systems cannot do WAL. The cache works without it too.
    let _ = db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
    db.execute_batch("PRAGMA synchronous = NORMAL")?;

    // Two windows can start with an empty database at once.
    let setup = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = setup.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let empty = setup.query_row("SELECT count(*) = 0 FROM sqlite_schema", [], |r| r.get(0))?;
    if version == 0 && empty {
        setup.execute_batch(TABLE)?;
        setup.pragma_update(None, "user_version", VERSION)?;
    } else if version != VERSION {
        return Err(rusqlite::Error::InvalidQuery);
    }
    setup.commit()?;

    remove_orphans(&db, dir)?;
    shrink_cache(&mut db, dir, max_total)?;
    Ok(db)
}

/// Says if a new database helps. It does not when the disk is full or another window is busy.
fn is_broken(error: &rusqlite::Error) -> bool {
    match error {
        rusqlite::Error::SqliteFailure(error, _) => matches!(
            error.code,
            ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt | ErrorCode::Unknown
        ),
        // Another version, or other columns.
        _ => true,
    }
}

/// Removes the database and all thumbnails, but nothing else that is in the folder.
fn clear(dir: &Path) -> io::Result<()> {
    // With a new database SQLite would read the old log again.
    for name in ["cache.db", "cache.db-wal", "cache.db-shm"] {
        match fs::remove_file(dir.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    for (path, _) in own_files(dir)? {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

fn own_files(dir: &Path) -> io::Result<Vec<(PathBuf, Uuid)>> {
    Ok(fs::read_dir(dir)?
        .flatten()
        .filter_map(|entry| Some((entry.path(), own_id(&entry.file_name())?)))
        .collect())
}

/// The id when the name is exactly one that this cache gives.
fn own_id(name: &OsStr) -> Option<Uuid> {
    let (stem, extension) = name.to_str()?.split_once('.')?;
    let id = Uuid::try_parse(stem).ok()?;
    let own = matches!(extension, "png" | "jpg" | "part")
        && id.get_version_num() == 7
        && id.to_string() == stem;
    own.then_some(id)
}

fn remove_orphans(db: &Connection, dir: &Path) -> rusqlite::Result<()> {
    // List before asking the database: then a new file of another window has its row already.
    let files = own_files(dir).unwrap_or_default();
    let rows: HashSet<PathBuf> = db
        .prepare("SELECT id, png FROM thumbs WHERE id IS NOT NULL")?
        .query_map([], |row| Ok(stored(row.get(0)?, row.get(1)?)))?
        .filter_map(|row| row.map(|row| Some(row?.path(dir))).transpose())
        .collect::<rusqlite::Result<_>>()?;
    for (path, id) in files {
        let unfinished = path.extension().is_some_and(|e| e == "part") && !is_old(id);
        if !unfinished && !rows.contains(&path) {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

fn is_old(id: Uuid) -> bool {
    let Some((seconds, _)) = id.get_timestamp().map(|time| time.to_unix()) else {
        return true;
    };
    let created = UNIX_EPOCH + Duration::from_secs(seconds);
    created.elapsed().is_ok_and(|age| age > PART_AGE)
}

/// Removes what was not used for the longest time when there is too much.
fn shrink_cache(db: &mut Connection, dir: &Path, max_total: u64) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM thumbs WHERE id IS NULL AND rowid NOT IN
         (SELECT rowid FROM thumbs WHERE id IS NULL ORDER BY last_used DESC LIMIT ?1)",
        params![MAX_BROKEN],
    )?;
    let total: i64 = db.query_row("SELECT coalesce(sum(bytes), 0) FROM thumbs", [], |row| {
        row.get(0)
    })?;
    if total as u64 <= max_total {
        return Ok(());
    }
    // Some extra room, so the next new files do not need this again.
    let keep = (max_total - max_total / 8) as i64;
    let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let removed: Vec<Option<Stored>> = change
        .prepare(
            "DELETE FROM thumbs WHERE id IS NOT NULL AND rowid IN (
                SELECT rowid FROM (
                    SELECT rowid, sum(bytes) OVER (ORDER BY last_used DESC, rowid DESC) AS total
                    FROM thumbs
                ) WHERE total > ?1
             ) RETURNING id, png",
        )?
        .query_map(params![keep], |row| Ok(stored(row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    change.commit()?;
    for stored in removed.into_iter().flatten() {
        let _ = fs::remove_file(stored.path(dir));
    }
    Ok(())
}

// Pictures.

fn decode(path: &Path, side: Side, bytes: u64) -> Option<Picture> {
    static BIG: Mutex<()> = Mutex::new(());

    let file = BufReader::new(File::open(path).ok()?);
    let mut reader = ImageReader::new(file).with_guessed_format().ok()?;
    // The content decides, not the extension. Other crates can enable more formats.
    let format = reader.format().filter(|format| {
        use ImageFormat::*;
        matches!(format, Png | Jpeg | Gif | WebP | Bmp | Ico | Tiff)
    })?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > MAX_PIXELS || decoder.total_bytes() > MAX_MEMORY {
        return None;
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    // GIF and WebP can be animations, which would play in the file list. GPUI ignores the rotation.
    if width.max(height) <= side.pixels()
        && bytes <= SMALL_FILE
        && orientation == Orientation::NoTransforms
        && matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp
        )
    {
        return Some(Picture::Original);
    }

    let _one_at_a_time = (pixels > BIG_PIXELS).then(|| lock(&BIG));
    let image = DynamicImage::from_decoder(decoder).ok()?;
    let mut image = shrink(image, side.pixels());
    image.apply_orientation(orientation);
    Some(Picture::Thumb(image))
}

/// Returns 8 bit RGB, or RGBA when something is transparent.
fn shrink(image: DynamicImage, side: u32) -> DynamicImage {
    let (width, height) = (image.width(), image.height());
    let scale = f64::from(side) / f64::from(width.max(height));
    let scaled = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
    let (to_width, to_height) = if scale < 1. {
        (scaled(width), scaled(height))
    } else {
        (width, height)
    };

    let resize = |image: DynamicImage| {
        if (to_width, to_height) == (width, height) {
            return image;
        }
        // Fast and rough to twice the size first, then the good filter has little to do.
        // Uses the methods of `DynamicImage`, since those are optimized in debug builds too.
        let rough = if width / 3 >= to_width && height / 3 >= to_height {
            image.thumbnail_exact(to_width * 2, to_height * 2)
        } else {
            image
        };
        rough.resize_exact(to_width, to_height, FilterType::CatmullRom)
    };

    if !image.color().has_alpha() {
        return resize(image.into_rgb8().into());
    }
    let mut rgba = image.into_rgba8();
    if rgba.pixels().all(|pixel| pixel[3] == 255) {
        return resize(DynamicImage::from(rgba).into_rgb8().into());
    }
    // Otherwise the hidden color of transparent pixels leaks into the edges.
    for pixel in rgba.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let multiply = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        pixel.0 = [multiply(r), multiply(g), multiply(b), a];
    }
    let mut rgba = resize(rgba.into()).into_rgba8();
    for pixel in rgba.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let divide = |c: u8| match u16::from(a) {
            0 => 0,
            a => ((u16::from(c) * 255 + a / 2) / a).min(255) as u8,
        };
        pixel.0 = [divide(r), divide(g), divide(b), a];
    }
    rgba.into()
}

fn encode(image: &DynamicImage, png: bool) -> Option<Vec<u8>> {
    let mut data = Cursor::new(Vec::new());
    if png {
        image.write_to(&mut data, ImageFormat::Png).ok()?;
    } else {
        let encoder = JpegEncoder::new_with_quality(&mut data, 85);
        image.write_with_encoder(encoder).ok()?;
    }
    Some(data.into_inner())
}

/// Never returns the original, since GPUI would load other files that the drawing names.
fn draw_svg(path: &Path, side: Side) -> Option<Picture> {
    let data = fs::read(path).ok()?;
    // Deeply nested drawings need a lot of stack, and a stack overflow cannot be caught.
    let image = thread::scope(|scope| {
        thread::Builder::new()
            .name("svg".into())
            .stack_size(64 * 1024 * 1024)
            .spawn_scoped(scope, || render_svg(&data, side.pixels()))
            .ok()?
            .join()
            .ok()?
    })?;
    let image = DynamicImage::from(image);
    Some(Picture::Thumb(shrink(image, side.pixels())))
}

fn render_svg(data: &[u8], side: u32) -> Option<RgbaImage> {
    static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });

    // Unpacked it could have any size.
    if is_gzip(data) {
        return None;
    }
    let budget = AtomicU64::new(MAX_PIXELS);
    let load = usvg::ImageHrefResolver::default_data_resolver();
    let options = usvg::Options {
        fontdb: FONTS.clone(),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(move |mime, data, options| {
                let fits = match embedded_pixels(&data) {
                    // All pictures inside the drawing together.
                    Some(pixels) => budget
                        .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                            left.checked_sub(pixels)
                        })
                        .is_ok(),
                    None => !is_gzip(&data),
                };
                fits.then(|| load(mime, data, options)).flatten()
            }),
            // No other files.
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(data, &options).ok()?;
    let size = tree.size();
    let scale = (side as f32 / size.width().max(size.height())).min(1.);
    let pixels = |length: f32| ((length * scale).round() as u32).clamp(1, side);
    let mut pixmap = tiny_skia::Pixmap::new(pixels(size.width()), pixels(size.height()))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let (width, height) = (pixmap.width(), pixmap.height());
    RgbaImage::from_raw(width, height, pixmap.take_demultiplied())
}

fn is_gzip(data: &[u8]) -> bool {
    data.starts_with(&[0x1f, 0x8b])
}

/// `None` when it is not a picture made of pixels.
fn embedded_pixels(data: &[u8]) -> Option<u64> {
    let reader = ImageReader::new(Cursor::new(data));
    let (width, height) = reader.with_guessed_format().ok()?.into_dimensions().ok()?;
    Some(u64::from(width) * u64::from(height))
}

#[cfg(test)]
#[path = "thumbs_tests.rs"]
mod tests;

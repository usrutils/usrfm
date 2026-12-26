// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Packs files and folders into a new archive. It has a hidden name until it is complete.

use std::fs::{self, File, Metadata};
use std::io::{self, BufWriter, Read, Write};
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::SystemTime;

use sevenz_rust2::encoder_options::{AesEncoderOptions, EncoderOptions, Lzma2Options};
use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, NtTime, Password,
    SourceReader,
};
use zip::write::SimpleFileOptions;
use zip::{AesMode, CompressionMethod, ZipWriter};

use super::names::{file_name, numbered, shown};
use super::place;
use super::read::permissions;
use super::{Link, Report, Secret, Stop};

const MB: u64 = 1024 * 1024;
/// Memory for packing with several threads. One thread may need more.
const MAX_MEMORY: u64 = 2 * 1024 * MB;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewFormat {
    Zip,
    SevenZip,
    TarGz,
    TarXz,
    TarZst,
}

impl NewFormat {
    pub const ALL: [Self; 5] = [
        Self::Zip,
        Self::SevenZip,
        Self::TarGz,
        Self::TarXz,
        Self::TarZst,
    ];

    pub fn name(self) -> &'static str {
        &self.ending()[1..]
    }

    pub fn ending(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::SevenZip => ".7z",
            Self::TarGz => ".tar.gz",
            Self::TarXz => ".tar.xz",
            Self::TarZst => ".tar.zst",
        }
    }

    pub fn can_encrypt(self) -> bool {
        matches!(self, Self::Zip | Self::SevenZip)
    }

    pub fn has_dictionary(self) -> bool {
        matches!(self, Self::SevenZip | Self::TarXz | Self::TarZst)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Fastest,
    Fast,
    Normal,
    Small,
    Smallest,
}

impl Level {
    pub const ALL: [Self; 5] = [
        Self::Fastest,
        Self::Fast,
        Self::Normal,
        Self::Small,
        Self::Smallest,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Fastest => "Fastest",
            Self::Fast => "Fast",
            Self::Normal => "Normal",
            Self::Small => "Small",
            Self::Smallest => "Smallest",
        }
    }

    /// Deflate, LZMA and Zstandard count differently.
    fn number(self, format: NewFormat) -> u32 {
        let numbers = match format {
            NewFormat::Zip | NewFormat::TarGz => [1, 3, 6, 8, 9],
            NewFormat::SevenZip | NewFormat::TarXz => [0, 3, 5, 7, 9],
            NewFormat::TarZst => [1, 3, 6, 12, 19],
        };
        numbers[self as usize]
    }
}

/// How far back the packer looks for something it has seen before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dictionary {
    Auto,
    /// 2 to the power of this many bytes.
    Bits(u32),
}

impl Dictionary {
    /// Every program can open archives with these.
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Bits(22),
        Self::Bits(24),
        Self::Bits(26),
        Self::Bits(27),
    ];

    pub fn name(self) -> String {
        match self {
            Self::Auto => "Automatic".into(),
            Self::Bits(bits) => format!("{} MB", (1u64 << bits) / MB),
        }
    }
}

/// How many files 7z packs together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solid {
    Off,
    /// In MB.
    Blocks(u64),
    All,
}

impl Solid {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Blocks(16),
        Self::Blocks(256),
        Self::Blocks(4096),
        Self::All,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Blocks(16) => "16 MB",
            Self::Blocks(256) => "256 MB",
            Self::Blocks(_) => "4 GB",
            Self::All => "All",
        }
    }
}

pub struct Compress {
    pub paths: Vec<PathBuf>,
    pub folder: PathBuf,
    /// With its ending.
    pub name: String,
    pub format: NewFormat,
    pub level: Level,
    pub dictionary: Dictionary,
    pub solid: Solid,
    /// Only for formats that can encrypt.
    pub password: Option<Secret>,
    /// 7z can encrypt the file names too.
    pub hide_names: bool,
}

struct Item {
    source: PathBuf,
    /// Path in the archive.
    name: PathBuf,
    kind: Kind,
    data: Metadata,
}

enum Kind {
    File,
    Folder,
    Link(PathBuf),
}

impl Item {
    fn modified(&self) -> Option<SystemTime> {
        self.data.modified().ok()
    }

    fn mode(&self) -> u32 {
        let usual = match self.kind {
            Kind::File => 0o644,
            Kind::Folder => 0o755,
            Kind::Link(_) => 0o777,
        };
        permissions(&self.data).map_or(usual, |mode| mode & 0o777)
    }

    /// Text names, with `/` between folders.
    fn text(&self) -> String {
        slashes(&self.name)
    }
}

fn slashes(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// The unfinished archive.
struct Unfinished(PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        fs::remove_file(&self.0).ok();
    }
}

pub fn run(request: &Compress, link: &mut Link) -> Result<Report, Stop> {
    if request.password.is_some() && !request.format.can_encrypt() {
        return Stop::failed("This format cannot have a password.");
    }
    if fs::symlink_metadata(request.folder.join(&request.name)).is_ok() {
        return Stop::failed(format!(
            "{} exists already. Choose another name.",
            shown(&request.name)
        ));
    }
    let (items, notes) = collect(request, link)?;
    let hidden = Unfinished(request.folder.join(place::hidden_name()));
    let file = place::new_file(&hidden.0)
        .map_err(|error| Stop::io(format!("write to {}", request.folder.display()), &error))?;
    let bytes = items.iter().filter(|item| matches!(item.kind, Kind::File));
    let total = bytes.map(|item| item.data.len()).sum();
    let watch = Watch::new(total, link);
    let result = match request.format {
        NewFormat::Zip => write_zip(request, &items, file, &watch),
        NewFormat::SevenZip => write_7z(request, items_by_kind(&items), file, &watch),
        _ => write_tar(request, &items, file, &watch),
    };
    watch.end(result)?;
    link.check()?;

    // Someone may have taken the name in the meantime.
    let mut path = request.folder.join(&request.name);
    let mut n = 1;
    while let Err(error) = place::move_new(&hidden.0, &path) {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(Stop::io("save the archive", &error));
        }
        n += 1;
        path = request.folder.join(numbered(&request.name, n, false));
    }
    Ok(Report {
        bytes: fs::metadata(&path).map_or(0, |data| data.len()),
        made: vec![path],
        files: items.len(),
        notes,
    })
}

/// Lists everything that goes into the archive. Links stay links.
fn collect(request: &Compress, link: &Link) -> Result<(Vec<Item>, Vec<String>), Stop> {
    let failed = |path: &Path, error: io::Error| {
        Stop::io(format!("read {}", shown(&path.to_string_lossy())), &error)
    };
    let mut open = Vec::new();
    let mut used: Vec<PathBuf> = Vec::new();
    for path in &request.paths {
        let is_dir = fs::symlink_metadata(path).is_ok_and(|data| data.is_dir());
        // Files from different folders can have the same name.
        let plain = PathBuf::from(path.file_name().unwrap_or("Disk".as_ref()));
        let name = if used.contains(&plain) {
            (2..)
                .map(|n| PathBuf::from(numbered(&file_name(path), n, is_dir)))
                .find(|name| !used.contains(name))
                .expect("endless")
        } else {
            plain
        };
        used.push(name.clone());
        open.push((path.clone(), name));
    }
    // Last in, first out.
    open.reverse();
    let mut items = Vec::new();
    let mut special = Vec::new();
    let mut renamed = Vec::new();
    while let Some((source, name)) = open.pop() {
        link.check()?;
        let data = fs::symlink_metadata(&source).map_err(|error| failed(&source, error))?;
        let kind = if data.is_dir() {
            let children: io::Result<Vec<_>> = fs::read_dir(&source)
                .map_err(|error| failed(&source, error))?
                .map(|child| Ok(child?.file_name()))
                .collect();
            let mut children = children.map_err(|error| failed(&source, error))?;
            children.sort_by(|a, b| b.cmp(a));
            open.extend(children.iter().map(|c| (source.join(c), name.join(c))));
            Kind::Folder
        } else if data.is_symlink() {
            Kind::Link(fs::read_link(&source).map_err(|error| failed(&source, error))?)
        } else if data.is_file() {
            // Better now than after minutes of packing.
            File::open(&source).map_err(|error| failed(&source, error))?;
            Kind::File
        } else {
            special.push(shown(&name.to_string_lossy()));
            continue;
        };
        if request.format.can_encrypt() && name.to_str().is_none() {
            renamed.push(shown(&name.to_string_lossy()));
        }
        items.push(Item {
            source,
            name,
            kind,
            data,
        });
    }
    if items.is_empty() {
        return Stop::failed("There is nothing to compress.");
    }
    let mut notes = Vec::new();
    for (names, why) in [
        (special, "left out, it is a device and not a file"),
        (renamed, "renamed, the archive cannot have such a name"),
    ] {
        if !names.is_empty() {
            notes.push(super::extract::listed(&names, names.len(), why));
        }
    }
    Ok((items, notes))
}

// Watching

/// Counts what is read, and stops the packer.
struct Watch<'a> {
    total: u64,
    done: AtomicU64,
    cancel: Arc<AtomicBool>,
    link: std::sync::Mutex<&'a mut Link>,
    /// What went wrong with a file, since the crates only give their own errors back.
    problem: std::sync::Mutex<Option<Stop>>,
}

impl<'a> Watch<'a> {
    fn new(total: u64, link: &'a mut Link) -> Self {
        Self {
            total,
            done: AtomicU64::new(0),
            cancel: link.cancel.clone(),
            link: std::sync::Mutex::new(link),
            problem: std::sync::Mutex::new(None),
        }
    }

    fn stop(&self, problem: Stop) -> io::Error {
        let mut first = self.problem.lock().expect("no panics");
        first.get_or_insert(problem);
        io::Error::other("stopped")
    }

    fn end(&self, result: io::Result<()>) -> Result<(), Stop> {
        if let Some(problem) = self.problem.lock().expect("no panics").take() {
            return Err(problem);
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        result.map_err(|error| Stop::io("write the archive", &error))
    }
}

/// Reads one file. It is opened late, since a system allows only some thousand open files.
struct Source<'a, 'b> {
    item: &'a Item,
    name: String,
    file: Option<File>,
    left: u64,
    watch: &'a Watch<'b>,
}

impl<'a, 'b> Source<'a, 'b> {
    fn new(item: &'a Item, watch: &'a Watch<'b>) -> Self {
        Self {
            item,
            name: file_name(&item.name),
            file: None,
            left: item.data.len(),
            watch,
        }
    }

    fn failed(&self, error: &io::Error) -> io::Error {
        let name = shown(&self.item.source.to_string_lossy());
        self.watch.stop(Stop::io(format!("read {name}"), error))
    }
}

impl Read for Source<'_, '_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.watch.cancel.load(Ordering::Relaxed) {
            return Err(self.watch.stop(Stop::Cancelled));
        }
        if self.left == 0 {
            self.file = None;
            return Ok(0);
        }
        if self.file.is_none() {
            let file = File::open(&self.item.source).map_err(|error| self.failed(&error))?;
            self.file = Some(file);
        }
        let Some(file) = &mut self.file else {
            return Ok(0);
        };
        // The size is written before the content, so a file that grows is cut here.
        let most = buffer
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let count = match file.read(&mut buffer[..most]) {
            Ok(count) => count,
            Err(error) => return Err(self.failed(&error)),
        };
        if count == 0 {
            let name = shown(&self.item.source.to_string_lossy());
            let text = format!("{name} changed while it was read. Try again.");
            return Err(self.watch.stop(Stop::Failed(text)));
        }
        self.left -= count as u64;
        let done = self.watch.done.fetch_add(count as u64, Ordering::Relaxed) + count as u64;
        let part = done as f64 / self.watch.total.max(1) as f64;
        if let Ok(mut link) = self.watch.link.lock() {
            link.progress(part, done, &self.name);
        }
        Ok(count)
    }
}

// zip

fn write_zip(request: &Compress, items: &[Item], file: File, watch: &Watch) -> io::Result<()> {
    let mut archive = ZipWriter::new(BufWriter::new(file));
    let level = request.level.number(request.format);
    for item in items {
        let mut options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(i64::from(level)))
            .unix_permissions(item.mode())
            // From 4 GB on the header has to be a larger one.
            .large_file(item.data.len() >= u64::from(u32::MAX) - MB);
        if let Some(password) = &request.password {
            options = options.with_aes_encryption(AesMode::Aes256, password.text());
        }
        let time = item.modified();
        if let Some(time) = time.and_then(zip_time) {
            options = options.last_modified_time(time);
        }
        let seconds = time
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .and_then(|time| u32::try_from(time.as_secs()).ok());
        let mut options = options.into_full_options();
        if let Some(seconds) = seconds {
            options = options
                .with_extended_timestamp(Some(seconds), None, None)
                .map_err(io::Error::other)?;
        }
        let name = item.text();
        match &item.kind {
            Kind::Folder => archive.add_directory(name, options),
            Kind::Link(target) => archive.add_symlink(name, slashes(target), options),
            Kind::File => archive.start_file(name, options),
        }
        .map_err(io::Error::other)?;
        if matches!(item.kind, Kind::File) {
            io::copy(&mut Source::new(item, watch), &mut archive)?;
        }
    }
    archive.finish().map_err(io::Error::other)?.flush()
}

/// Local time, as old programs expect it.
fn zip_time(time: SystemTime) -> Option<zip::DateTime> {
    let time = jiff::Timestamp::try_from(time).ok()?;
    let time = time.to_zoned_datetime(jiff::tz::TimeZone::system());
    let part = |number: i8| u8::try_from(number).ok();
    zip::DateTime::from_date_and_time(
        u16::try_from(time.year()).ok()?,
        part(time.month())?,
        part(time.day())?,
        part(time.hour())?,
        part(time.minute())?,
        part(time.second())?,
    )
    .ok()
}

// 7z

/// Files of the same kind pack better beside each other.
fn items_by_kind(items: &[Item]) -> Vec<&Item> {
    let mut sorted: Vec<_> = items.iter().collect();
    sorted.sort_by_cached_key(|item| {
        let extension = item
            .name
            .extension()
            .unwrap_or_default()
            .to_ascii_lowercase();
        (!matches!(item.kind, Kind::Folder), extension)
    });
    sorted
}

fn write_7z(request: &Compress, items: Vec<&Item>, file: File, watch: &Watch) -> io::Result<()> {
    let mut archive = ArchiveWriter::new(BufWriter::new(file)).map_err(io::Error::other)?;
    let level = request.level.number(request.format);
    let dictionary = match request.dictionary {
        Dictionary::Auto => lzma_rust2::LzmaOptions::with_preset(level).dict_size,
        Dictionary::Bits(bits) => 1 << bits,
    };
    let threads = threads(dictionary);
    let mut options = Lzma2Options::from_level_mt(level, threads, chunk(dictionary));
    options.set_dictionary_size(dictionary);
    options.set_cancellation(watch.cancel.clone());
    let lzma = EncoderConfiguration::new(EncoderMethod::LZMA2)
        .with_options(EncoderOptions::Lzma2(options));
    let mut methods = Vec::new();
    if let Some(password) = &request.password {
        let aes = AesEncoderOptions::new(Password::new(password.text()));
        methods.push(aes.into());
    }
    methods.push(lzma);
    archive.set_content_methods(methods);
    archive.set_encrypt_header(request.hide_names);

    let block = match request.solid {
        Solid::Off => 0,
        Solid::Blocks(size) => size * MB,
        Solid::All => u64::MAX,
    };
    let mut entries = Vec::new();
    let mut sources: Vec<SourceReader<Box<dyn Read + '_>>> = Vec::new();
    let mut size = 0u64;
    for item in items {
        let entry = entry_7z(item);
        if !entry.has_stream {
            archive
                .push_archive_entry(entry, None::<&[u8]>)
                .map_err(io::Error::other)?;
            continue;
        }
        if !entries.is_empty() && size.saturating_add(item.data.len()) > block {
            archive
                .push_archive_entries(std::mem::take(&mut entries), std::mem::take(&mut sources))
                .map_err(io::Error::other)?;
            size = 0;
        }
        size = size.saturating_add(item.data.len());
        entries.push(entry);
        let source: Box<dyn Read> = match &item.kind {
            Kind::Link(target) => Box::new(io::Cursor::new(slashes(target).into_bytes())),
            _ => Box::new(Source::new(item, watch)),
        };
        sources.push(SourceReader::new(source));
    }
    if !entries.is_empty() {
        archive
            .push_archive_entries(entries, sources)
            .map_err(io::Error::other)?;
    }
    archive.finish()?.flush()
}

fn entry_7z(item: &Item) -> ArchiveEntry {
    let name = item.text();
    let mut entry = match item.kind {
        Kind::Folder => ArchiveEntry::new_directory(&name),
        _ => ArchiveEntry::new_file(&name),
    };
    entry.has_stream = match item.kind {
        Kind::Folder => false,
        Kind::File => item.data.len() > 0,
        Kind::Link(_) => true,
    };
    if let Some(time) = item.modified().and_then(|time| NtTime::try_from(time).ok()) {
        entry.has_last_modified_date = true;
        entry.last_modified_date = time;
    }
    // Unix permissions in the upper half, like 7-Zip writes them.
    let (kind, attributes) = match item.kind {
        Kind::Folder => (0o040_000, 0x10),
        Kind::File => (0o100_000, 0x20),
        Kind::Link(_) => (0o120_000, 0x20),
    };
    if cfg!(unix) {
        entry.has_windows_attributes = true;
        entry.windows_attributes = attributes | 0x8000 | ((kind | item.mode()) << 16);
    }
    entry
}

/// Parts that are packed on their own by the threads.
fn chunk(dictionary: u32) -> u64 {
    (u64::from(dictionary) * 3).max(4 * MB)
}

/// As many threads as the memory allows: each needs about twelve times the dictionary.
fn threads(dictionary: u32) -> u32 {
    let each = u64::from(dictionary) * 12 + chunk(dictionary) * 2;
    let most = u32::try_from(MAX_MEMORY / each).unwrap_or(1).max(1);
    let cores = thread::available_parallelism().map_or(1, |n| n.get() as u32);
    cores.min(most)
}

// tar

fn write_tar(request: &Compress, items: &[Item], file: File, watch: &Watch) -> io::Result<()> {
    let file = BufWriter::new(file);
    let level = request.level.number(request.format);
    match request.format {
        NewFormat::TarXz => {
            let mut options = lzma_rust2::XzOptions::with_preset(level);
            if let Dictionary::Bits(bits) = request.dictionary {
                options.lzma_options.dict_size = 1 << bits;
            }
            let dictionary = options.lzma_options.dict_size;
            options.set_block_size(NonZeroU64::new(chunk(dictionary)));
            let mut packer = lzma_rust2::XzWriterMt::new(file, options, threads(dictionary))?;
            packer.set_cancellation(watch.cancel.clone())?;
            write_entries(items, packer, watch)?.finish()?.flush()
        }
        NewFormat::TarZst => {
            let mut packer = zstd::Encoder::new(file, level as i32)?;
            packer.include_checksum(true)?;
            if let Dictionary::Bits(bits) = request.dictionary {
                packer.window_log(bits)?;
                packer.long_distance_matching(true)?;
            }
            packer.multithread(thread::available_parallelism().map_or(1, |n| n.get() as u32))?;
            write_entries(items, packer, watch)?.finish()?.flush()
        }
        _ => {
            let level = flate2::Compression::new(level);
            let packer = flate2::write::GzEncoder::new(file, level);
            write_entries(items, packer, watch)?.finish()?.flush()
        }
    }
}

fn write_entries<W: Write>(items: &[Item], to: W, watch: &Watch) -> io::Result<W> {
    let mut archive = tar::Builder::new(to);
    for item in items {
        let mut header = tar::Header::new_gnu();
        header.set_mode(item.mode());
        header.set_uid(0);
        header.set_gid(0);
        let time = item
            .modified()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok());
        header.set_mtime(time.map_or(0, |time| time.as_secs()));
        header.set_size(0);
        match &item.kind {
            Kind::Folder => {
                header.set_entry_type(tar::EntryType::Directory);
                archive.append_data(&mut header, &item.name, io::empty())?;
            }
            Kind::Link(target) => {
                header.set_entry_type(tar::EntryType::Symlink);
                archive.append_link(&mut header, &item.name, target)?;
            }
            Kind::File => {
                header.set_entry_type(tar::EntryType::Regular);
                header.set_size(item.data.len());
                archive.append_data(&mut header, &item.name, Source::new(item, watch))?;
            }
        }
    }
    archive.into_inner()
}

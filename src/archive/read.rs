// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Goes through the entries of an archive, whatever its format is.

use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use sevenz_rust2::{ArchiveEntry, ArchiveReader, EncoderMethod, EntryDecision, Password};
use zip::result::ZipError;
use zip::{ExtraField, ZipArchive};

use super::{Format, Packing, Secret, Stop, names, shown};

/// Archives can ask for any amount of memory. No usual one needs more.
const MAX_MEMORY_KB: u32 = 2 * 1024 * 1024;
const MAX_ZSTD_WINDOW: u32 = 30;
const MAX_PADDING: u64 = 64 * 1024 * 1024;
const TYPE_BITS: u32 = 0o170_000;

pub struct Entry {
    /// As it is in the archive, with all the tricks that may be in there.
    pub name: Vec<u8>,
    /// `\` separates folders too.
    pub backslash: bool,
    pub kind: Kind,
    /// None: only known after reading.
    pub size: Option<u64>,
    pub mode: Option<u32>,
    pub modified: Option<SystemTime>,
    pub encrypted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    File,
    Folder,
    /// The content is the target.
    Link,
    /// The target, from tar files.
    LinkTo(Vec<u8>),
    /// The same file as this one.
    Same(Vec<u8>),
    /// Devices and the like.
    Special,
}

impl Kind {
    fn from_mode(mode: Option<u32>) -> Self {
        match mode.unwrap_or(0) & TYPE_BITS {
            0o040_000 => Self::Folder,
            0o120_000 => Self::Link,
            0 | 0o100_000 => Self::File,
            _ => Self::Special,
        }
    }
}

/// How far a stream is, as a part of the archive's size.
#[derive(Clone, Default)]
pub struct Position(Arc<AtomicU64>);

impl Position {
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

struct Counted<R> {
    reader: R,
    position: Position,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(buffer)?;
        self.position.0.fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

pub fn decoder<'a>(reader: impl Read + 'a, packing: Packing) -> io::Result<Box<dyn Read + 'a>> {
    let reader = BufReader::with_capacity(128 * 1024, reader);
    Ok(match packing {
        Packing::None => Box::new(reader),
        Packing::Gzip => Box::new(flate2::bufread::MultiGzDecoder::new(reader)),
        Packing::Bzip2 => Box::new(bzip2::bufread::MultiBzDecoder::new(reader)),
        Packing::Xz => Box::new(lzma_rust2::XzReader::new_mem_limit(
            reader,
            true,
            MAX_MEMORY_KB,
        )),
        Packing::Zstd => {
            let mut decoder = zstd::Decoder::with_buffer(reader)?;
            decoder.window_log_max(MAX_ZSTD_WINDOW)?;
            Box::new(decoder)
        }
    })
}

/// What `walk` calls for every entry. The reader gives the content.
pub type Visit<'a> = &'a mut dyn FnMut(&Entry, &mut dyn Read) -> Result<(), Stop>;

fn damaged(path: &Path, error: impl std::fmt::Display) -> Stop {
    let name = shown(&names::file_name(path));
    Stop::Failed(format!("{name} is damaged: {}", shown(&error.to_string())))
}

fn open(path: &Path) -> Result<File, Stop> {
    let name = shown(&names::file_name(path));
    File::open(path).map_err(|error| Stop::io(format!("read {name}"), &error))
}

/// Visits every entry. With `only_names` the content may be missing, which is a lot faster
/// for zip and 7z.
pub fn walk(
    path: &Path,
    format: Format,
    password: Option<&Secret>,
    only_names: bool,
    position: &Position,
    visit: Visit,
) -> Result<(), Stop> {
    match format {
        Format::Zip => walk_zip(path, password, only_names, visit),
        Format::SevenZip => walk_7z(path, password, only_names, visit),
        Format::Tar(packing) => walk_tar(path, packing, position, visit),
        Format::Single(packing) => walk_single(path, packing, position, visit),
        Format::Rar => Stop::failed("RAR files are read by another program."),
    }
}

// zip

fn walk_zip(
    path: &Path,
    password: Option<&Secret>,
    only_names: bool,
    visit: Visit,
) -> Result<(), Stop> {
    let explain = |error: ZipError| match error {
        ZipError::InvalidPassword => Stop::Password(true),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => Stop::Password(false),
        ZipError::CompressionMethodNotSupported(_) | ZipError::UnsupportedArchive(_) => {
            let name = shown(&names::file_name(path));
            Stop::Failed(format!("{name} is packed in a way that usrfm cannot read."))
        }
        error => damaged(path, error),
    };
    let mut archive = ZipArchive::new(BufReader::new(open(path)?)).map_err(explain)?;
    for ix in 0..archive.len() {
        let mut file = if only_names {
            archive.by_index_raw(ix)
        } else {
            let encrypted = archive.by_index_data(ix).map_err(explain)?.encrypted();
            match password {
                Some(password) if encrypted => {
                    archive.by_index_decrypt(ix, password.text().as_bytes())
                }
                _ if encrypted => return Err(Stop::Password(false)),
                _ => archive.by_index(ix),
            }
        }
        .map_err(explain)?;
        let mode = file.unix_mode();
        let raw = file.name_raw();
        // Many programs write UTF-8 without saying so.
        let name = match std::str::from_utf8(raw) {
            Ok(_) => raw.to_vec(),
            Err(_) => file.name().map_err(explain)?.into_owned().into_bytes(),
        };
        let is_folder = file.is_dir() || (name.ends_with(b"\\") && file.size() == 0);
        let entry = Entry {
            name,
            backslash: true,
            kind: if is_folder {
                Kind::Folder
            } else {
                Kind::from_mode(mode)
            },
            size: Some(file.size()),
            mode,
            modified: zip_time(&file),
            encrypted: file.encrypted(),
        };
        visit(&entry, &mut file)?;
    }
    Ok(())
}

fn zip_time<R: Read>(file: &zip::read::ZipFile<'_, R>) -> Option<SystemTime> {
    let exact = file.extra_data_fields().find_map(|field| match field {
        ExtraField::ExtendedTimestamp(times) => {
            let seconds = Duration::from_secs(times.mod_time()?.into());
            SystemTime::UNIX_EPOCH.checked_add(seconds)
        }
        ExtraField::Ntfs(times) => windows_time(times.mtime()),
        _ => None,
    });
    exact.or_else(|| {
        // Local time in steps of two seconds.
        let time = file.last_modified()?;
        let date = jiff::civil::DateTime::new(
            i16::try_from(time.year()).ok()?,
            i8::try_from(time.month()).ok()?,
            i8::try_from(time.day()).ok()?,
            i8::try_from(time.hour()).ok()?,
            i8::try_from(time.minute()).ok()?,
            i8::try_from(time.second()).ok()?,
            0,
        );
        let zoned = date
            .ok()?
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .ok()?;
        let seconds = u64::try_from(zoned.timestamp().as_second()).ok()?;
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
    })
}

/// Steps of 100 ns since 1601.
fn windows_time(time: u64) -> Option<SystemTime> {
    let since_1970 = time.checked_sub(116_444_736_000_000_000)?;
    let time = Duration::new(
        since_1970 / 10_000_000,
        (since_1970 % 10_000_000) as u32 * 100,
    );
    SystemTime::UNIX_EPOCH.checked_add(time)
}

// 7z

fn walk_7z(
    path: &Path,
    password: Option<&Secret>,
    only_names: bool,
    visit: Visit,
) -> Result<(), Stop> {
    use sevenz_rust2::Error;

    let has_password = password.is_some();
    let explain = |error: Error, encrypted: bool| match error {
        Error::PasswordRequired => Stop::Password(has_password),
        Error::MaybeBadPassword(_) => Stop::Password(has_password),
        // A wrong password only shows as nonsense.
        _ if encrypted => Stop::Password(has_password),
        Error::UnsupportedCompressionMethod(_)
        | Error::Unsupported(_)
        | Error::ExternalUnsupported => {
            let name = shown(&names::file_name(path));
            Stop::Failed(format!("{name} is packed in a way that usrfm cannot read."))
        }
        Error::MaxMemLimited { .. } => {
            let name = shown(&names::file_name(path));
            Stop::Failed(format!("{name} needs too much memory to unpack."))
        }
        Error::Io(error, _) => damaged(path, error),
        Error::ChecksumVerificationFailed | Error::NextHeaderCrcMismatch => {
            damaged(path, "the checksum is wrong")
        }
        _ => damaged(path, "the content makes no sense"),
    };
    let key = Password::new(password.map_or("", Secret::text));
    let file = BufReader::new(open(path)?);
    let mut archive = ArchiveReader::new_with_memory_limit(file, key, MAX_MEMORY_KB as usize)
        // Only an encrypted header needs a password here.
        .map_err(|error| explain(error, false))?;
    let encrypted = archive.archive().blocks.iter().any(|block| {
        let aes = EncoderMethod::ID_AES256_SHA256;
        block
            .coders
            .iter()
            .any(|coder| coder.encoder_method_id() == aes)
    });
    if only_names {
        for (ix, file) in archive.archive().files.iter().enumerate() {
            let encrypted = archive.archive().is_file_encrypted(ix);
            visit(&entry_7z(file, encrypted), &mut io::empty())?;
        }
        return Ok(());
    }
    if encrypted && !has_password {
        return Err(Stop::Password(false));
    }
    // The crate has its own errors, so ours waits here.
    let mut stop = None;
    let result = archive.for_each_entries_with_decision(|file, content| {
        if file.is_anti_item {
            return Ok(EntryDecision::Continue);
        }
        match visit(&entry_7z(file, encrypted), content) {
            Ok(()) => Ok(EntryDecision::Continue),
            Err(error) => {
                stop = Some(error);
                Ok(EntryDecision::Stop)
            }
        }
    });
    match stop {
        Some(stop) => Err(stop),
        None => result.map_err(|error| explain(error, encrypted)),
    }
}

fn entry_7z(file: &ArchiveEntry, encrypted: bool) -> Entry {
    // Unix permissions are in the upper half when this bit is set.
    let mode = (file.has_windows_attributes && file.windows_attributes & 0x8000 != 0)
        .then_some(file.windows_attributes >> 16);
    Entry {
        name: file.name.clone().into_bytes(),
        backslash: true,
        kind: if file.is_directory {
            Kind::Folder
        } else {
            Kind::from_mode(mode)
        },
        size: Some(file.size),
        mode,
        modified: file
            .has_last_modified_date
            .then(|| windows_time(file.last_modified_date.into()))
            .flatten(),
        encrypted: encrypted && file.has_stream,
    }
}

// tar and single files

fn walk_tar(path: &Path, packing: Packing, position: &Position, visit: Visit) -> Result<(), Stop> {
    let bad = |error: io::Error| damaged(path, error);
    let mut content = decoder(count(open(path)?, position), packing).map_err(bad)?;
    let mut archive = tar::Archive::new(&mut content);
    for entry in archive.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        let header = entry.header();
        let target = || {
            let target = entry.link_name_bytes().unwrap_or_default();
            target.into_owned()
        };
        let kind = match header.entry_type() {
            // Only describes the entries after it.
            tar::EntryType::XGlobalHeader => continue,
            tar::EntryType::Regular | tar::EntryType::Continuous | tar::EntryType::GNUSparse => {
                Kind::File
            }
            tar::EntryType::Directory => Kind::Folder,
            tar::EntryType::Symlink => Kind::LinkTo(target()),
            tar::EntryType::Link => Kind::Same(target()),
            _ => Kind::Special,
        };
        let modified = header
            .mtime()
            .ok()
            .and_then(|seconds| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds)));
        let name = entry.path_bytes().into_owned();
        let found = Entry {
            // Old archives mark folders only with the name.
            kind: if kind == Kind::File && name.ends_with(b"/") {
                Kind::Folder
            } else {
                kind
            },
            name,
            backslash: cfg!(windows),
            size: Some(entry.size()),
            mode: header.mode().ok(),
            modified,
            encrypted: false,
        };
        visit(&found, &mut entry)?;
    }
    // The checksum of the whole file comes last, sometimes after a lot of padding.
    io::copy(&mut content.take(MAX_PADDING), &mut io::sink()).map_err(bad)?;
    Ok(())
}

fn walk_single(
    path: &Path,
    packing: Packing,
    position: &Position,
    visit: Visit,
) -> Result<(), Stop> {
    let file = open(path)?;
    let data = file.metadata().ok();
    let bad = |error: io::Error| damaged(path, error);
    let mut content = decoder(count(file, position), packing).map_err(bad)?;
    let entry = Entry {
        name: names::unpacked_name(&names::file_name(path)).into_bytes(),
        backslash: false,
        kind: Kind::File,
        size: None,
        mode: data.as_ref().and_then(permissions),
        modified: data.and_then(|data| data.modified().ok()),
        encrypted: false,
    };
    visit(&entry, &mut content)
}

fn count(file: File, position: &Position) -> impl Read {
    Counted {
        reader: file,
        position: position.clone(),
    }
}

#[cfg(unix)]
pub fn permissions(data: &std::fs::Metadata) -> Option<u32> {
    Some(std::os::unix::fs::PermissionsExt::mode(&data.permissions()))
}

#[cfg(not(unix))]
pub fn permissions(_: &std::fs::Metadata) -> Option<u32> {
    None
}

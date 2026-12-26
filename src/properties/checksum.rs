// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Checksums of a file, all of them in one pass.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use sha2::Digest;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sums {
    pub sha256: String,
    pub blake3: String,
    pub sha1: String,
    pub md5: String,
    pub crc32: String,
}

impl Sums {
    /// With their names.
    pub fn all(&self) -> [(&'static str, &str); 5] {
        [
            ("SHA-256", &self.sha256),
            ("BLAKE3", &self.blake3),
            ("SHA-1", &self.sha1),
            ("MD5", &self.md5),
            ("CRC32", &self.crc32),
        ]
    }
}

/// How far a calculation is, and how to stop it.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub stop: AtomicBool,
}

impl Progress {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// None when it was cancelled.
pub fn calculate(path: &Path, progress: &Progress) -> io::Result<Option<Sums>> {
    let mut file = File::open(path)?;
    let before = file.metadata()?;
    let mut sha256 = sha2::Sha256::new();
    let mut blake3 = blake3::Hasher::new();
    let mut md5 = md5::Md5::new();
    let mut sha1 = sha1::Sha1::default();
    let mut crc32 = crc32fast::Hasher::new();
    let mut part = vec![0; 1024 * 1024];
    loop {
        if progress.is_stopped() {
            return Ok(None);
        }
        let length = match file.read(&mut part) {
            Ok(0) => break,
            Ok(length) => length,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        let part = &part[..length];
        sha256.update(part);
        blake3.update(part);
        md5.update(part);
        sha1::Digest::update(&mut sha1, part);
        crc32.update(part);
        progress.done.fetch_add(length as u64, Ordering::Relaxed);
    }
    let after = file.metadata()?;
    if (before.len(), before.modified().ok()) != (after.len(), after.modified().ok()) {
        return Err(io::Error::other("the file changed while it was read"));
    }
    Ok(Some(Sums {
        sha256: hex(&sha256.finalize()),
        blake3: blake3.finalize().to_hex().to_string(),
        sha1: hex(&sha1::Digest::finalize(sha1)),
        md5: hex(&md5.finalize()),
        crc32: format!("{:08x}", crc32.finalize()),
    }))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a pasted checksum says about the file.
#[derive(Debug, PartialEq, Eq)]
pub enum Comparison {
    Empty,
    /// It has no length that fits a known checksum.
    Unknown,
    Same(&'static str),
    /// With the names of all checksums that are this long.
    Different(Vec<&'static str>),
}

/// Accepts what checksum files and websites contain: spaces, upper case, `sha256:` before it
/// or the file name after it.
pub fn compare(pasted: &str, sums: &Sums) -> Comparison {
    let pasted = pasted.trim();
    if pasted.is_empty() {
        return Comparison::Empty;
    }
    let words = pasted.split([' ', '\t', ':', '=', '*']);
    let is_sum = |word: &&str| {
        matches!(word.len(), 8 | 32 | 40 | 64) && word.bytes().all(|b| b.is_ascii_hexdigit())
    };
    // Some tools write it in groups.
    let joined: String = pasted.split([' ', ':', '-']).collect();
    let Some(sum) = words
        .into_iter()
        .find(is_sum)
        .or_else(|| Some(&*joined).filter(is_sum))
    else {
        return Comparison::Unknown;
    };
    let all = sums.all();
    if let Some((name, _)) = all.iter().find(|(_, own)| own.eq_ignore_ascii_case(sum)) {
        return Comparison::Same(name);
    }
    // SHA-256 and BLAKE3 have the same length.
    let same_length = all.iter().filter(|(_, own)| own.len() == sum.len());
    Comparison::Different(same_length.map(|(name, _)| *name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums(text: &[u8]) -> Sums {
        // The tests run at the same time, so each call needs a file of its own.
        let file = std::env::temp_dir().join(format!("usrfm-sums-{}", uuid::Uuid::now_v7()));
        std::fs::write(&file, text).unwrap();
        let progress = Progress::default();
        let sums = calculate(&file, &progress).unwrap().unwrap();
        assert_eq!(progress.done.load(Ordering::Relaxed), text.len() as u64);
        progress.cancel();
        assert_eq!(calculate(&file, &progress).unwrap(), None);
        std::fs::remove_file(&file).unwrap();
        assert!(calculate(&file, &progress).is_err());
        sums
    }

    #[test]
    fn calculates_known_sums() {
        let abc = sums(b"abc");
        assert_eq!(
            abc.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            abc.blake3,
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
        assert_eq!(abc.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(abc.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(abc.crc32, "352441c2");
        let empty = sums(b"");
        assert_eq!(
            empty.blake3,
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
        assert_eq!(empty.md5, "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(empty.crc32, "00000000");
    }

    #[test]
    fn compares_what_people_paste() {
        let sums = sums(b"abc");
        let compare = |text: &str| compare(text, &sums);
        assert_eq!(compare("  "), Comparison::Empty);
        assert_eq!(compare("352441C2"), Comparison::Same("CRC32"));
        assert_eq!(
            compare("900150983cd24fb0d6963f7d28e17f72  my file.iso\n"),
            Comparison::Same("MD5")
        );
        assert_eq!(
            compare(&format!("sha256:{}", sums.sha256.to_uppercase())),
            Comparison::Same("SHA-256")
        );
        assert_eq!(
            compare("a999 3e36 4706 816a ba3e 2571 7850 c26c 9cd0 d89d"),
            Comparison::Same("SHA-1")
        );
        for text in [
            sums.blake3.clone(),
            format!("{}  my file.iso", sums.blake3),
            format!("BLAKE3 (my file.iso) = {}", sums.blake3),
        ] {
            assert_eq!(compare(&text), Comparison::Same("BLAKE3"));
        }
        let different = |names: &[&'static str]| Comparison::Different(names.to_vec());
        assert_eq!(compare(&"0".repeat(40)), different(&["SHA-1"]));
        assert_eq!(compare(&"0".repeat(64)), different(&["SHA-256", "BLAKE3"]));
        assert_eq!(compare("hello"), Comparison::Unknown);
        assert_eq!(compare(&"0".repeat(50)), Comparison::Unknown);
    }
}

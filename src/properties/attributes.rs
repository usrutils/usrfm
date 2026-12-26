// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Extended attributes: small notes that file systems keep beside a file, for example where
//! a download came from. Only on Linux.

/// Values as text, or as hex when they are not text.
#[cfg(target_os = "linux")]
pub fn read(path: &std::path::Path) -> Vec<(String, String)> {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::os::unix::ffi::OsStrExt;

    // From the C library, which the standard library links anyway.
    unsafe extern "C" {
        fn llistxattr(path: *const c_char, list: *mut c_char, size: usize) -> isize;
        fn lgetxattr(
            path: *const c_char,
            name: *const c_char,
            value: *mut c_void,
            size: usize,
        ) -> isize;
    }
    /// The kernel allows no longer lists and values.
    const MAX: usize = 64 * 1024;

    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return Vec::new();
    };
    let mut list = vec![0u8; MAX];
    // SAFETY: `path` ends with a zero byte, and at most `MAX` bytes are written into `list`.
    let length = unsafe { llistxattr(path.as_ptr(), list.as_mut_ptr().cast(), MAX) };
    // Negative when the file system has none or the file is gone.
    list.truncate(usize::try_from(length).unwrap_or(0));

    let mut value = vec![0u8; MAX];
    let mut found: Vec<_> = list
        .split_inclusive(|byte| *byte == 0)
        .filter_map(|name| CStr::from_bytes_with_nul(name).ok())
        .filter_map(|name| {
            // SAFETY: both names end with a zero byte, and `value` has room for `MAX` bytes.
            let length =
                unsafe { lgetxattr(path.as_ptr(), name.as_ptr(), value.as_mut_ptr().cast(), MAX) };
            let value = &value[..usize::try_from(length).ok()?];
            Some((name.to_string_lossy().into_owned(), show(value)))
        })
        .collect();
    found.sort();
    found
}

#[cfg(not(target_os = "linux"))]
pub fn read(_: &std::path::Path) -> Vec<(String, String)> {
    Vec::new()
}

#[cfg(target_os = "linux")]
fn show(value: &[u8]) -> String {
    const SHOWN: usize = 64;
    let text = std::str::from_utf8(value.strip_suffix(b"\0").unwrap_or(value));
    match text {
        Ok(text) if !text.chars().any(char::is_control) => text.into(),
        _ if value.len() > SHOWN => {
            format!(
                "{}… ({} bytes)",
                super::checksum::hex(&value[..SHOWN]),
                value.len()
            )
        }
        _ => super::checksum::hex(value),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn shows_text_or_hex() {
        assert_eq!(show(b"https://example.org\0"), "https://example.org");
        assert_eq!(show(b"\x01\x02"), "0102");
        assert!(show(&[0xff; 100]).ends_with("… (100 bytes)"));
    }

    #[test]
    fn missing_files_have_none() {
        assert!(read(std::path::Path::new("/no/such/file")).is_empty());
        assert!(read(&std::env::temp_dir()).len() < 100);
    }
}

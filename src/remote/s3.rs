// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Files in S3 storage. There are no real folders: a file is called `folder/name`, and an empty
//! folder is an empty file called `folder/`. Files appear only when they are complete.

use std::io::{Read, Write};
use std::time::{Duration, SystemTime};

use s3::creds::Credentials;
use s3::error::S3Error;
use s3::serde_types::Part;
use s3::{Bucket, Region};
use tokio::io::AsyncReadExt;

use super::runtime::{PATIENCE, block_on, go_on, patient, timely};
use super::secrets::Secret;
use super::sftp::{describe, local};
use super::{Error, Item, Listing, Result, SecretKind, Server, Source, Step, Wanted};

const PART: usize = 8 * 1024 * 1024;
/// The storage takes at most 10000 parts.
const MOST_PARTS: u64 = 9_000;
/// One part over a slow line.
const LONG: Duration = Duration::from_secs(600);
const BYTES: &str = "application/octet-stream";

pub struct S3 {
    bucket: Bucket,
}

pub fn connect(server: &Server, secret: Option<&Secret>) -> Result<S3> {
    let Some(secret) = secret else {
        return Err(Error::Secret(Wanted {
            what: SecretKind::SecretKey,
            was_wrong: false,
        }));
    };
    let wrong = |_| Error::other("the settings of this storage cannot be used");
    let keys = (Some(server.access_key.as_str()), Some(secret.reveal()));
    let keys = Credentials::new(keys.0, keys.1, None, None, None);
    let keys = keys.map_err(|_| Error::other("the access key cannot be used"))?;
    let region = Region::Custom {
        region: server.region.clone(),
        endpoint: server.endpoint.trim_end_matches('/').to_string(),
    };
    let mut bucket = Bucket::new(&server.user, region, keys).map_err(wrong)?;
    if server.path_style {
        bucket = bucket.with_path_style();
    }
    // A large file takes as long as it takes. Every step here has its own limit.
    bucket.set_request_timeout(None);
    let storage = S3 { bucket: *bucket };
    // Tells at once whether the keys fit.
    block_on(timely(storage.page("", true, None, 1)))?;
    Ok(storage)
}

/// The answers of the storage repeat the access key, so they are never shown.
fn describe_s3(error: &S3Error) -> Error {
    match error {
        S3Error::HttpFailWithBody(status, body) => describe_status(*status, body),
        S3Error::Reqwest(error) if error.is_connect() || error.is_timeout() => {
            let text = format!("{error:?}");
            if text.contains("certificate") || text.contains("Certificate") {
                Error::other("the certificate of the server is not valid")
            } else if text.contains("dns") || text.contains("lookup") {
                Error::Offline("there is no server with this name".into())
            } else {
                Error::Offline("no server answers at this address and port".into())
            }
        }
        S3Error::Reqwest(_) => Error::Offline("the connection was lost".into()),
        S3Error::Io(error) => describe(error),
        S3Error::DotSegmentInObjectKey | S3Error::ObjectKeyOutsideBucket => {
            Error::other("this name cannot be used")
        }
        _ => Error::other("this does not answer like S3 storage"),
    }
}

fn describe_status(status: u16, body: &str) -> Error {
    let says = |code: &str| body.contains(&format!("<Code>{code}</Code>"));
    if says("InvalidAccessKeyId") || says("SignatureDoesNotMatch") || status == 401 {
        return Error::Secret(Wanted {
            what: SecretKind::SecretKey,
            was_wrong: true,
        });
    }
    if says("NoSuchBucket") {
        return Error::other("there is no bucket with this name");
    }
    if says("RequestTimeTooSkewed") {
        return Error::other("the clock of this computer is wrong");
    }
    if says("AuthorizationHeaderMalformed") || says("PermanentRedirect") || status == 301 {
        return Error::other("the bucket is in another region");
    }
    match status {
        403 => Error::Denied,
        404 => Error::NotFound,
        500..=599 => Error::other("the storage has a problem at the moment. Try again later"),
        _ => Error::Other(format!("the storage refused this (error {status})")),
    }
}

/// The name in the storage, which has no slash at its start.
fn key(path: &str) -> &str {
    path.trim_start_matches('/')
}

/// The start of all names in a folder.
fn prefix(dir: &str) -> String {
    match key(dir) {
        "" => String::new(),
        key => format!("{}/", key.trim_end_matches('/')),
    }
}

struct Page {
    files: Vec<(String, u64, Option<SystemTime>)>,
    folders: Vec<String>,
    next: Option<String>,
}

impl S3 {
    async fn page(
        &self,
        prefix: &str,
        in_folder: bool,
        next: Option<String>,
        most: usize,
    ) -> Result<Page> {
        let split = in_folder.then(|| "/".to_string());
        let page = self
            .bucket
            .list_page(prefix.into(), split, next, None, Some(most));
        let (page, _) = page.await.map_err(|error| describe_s3(&error))?;
        let files = page.contents.into_iter();
        let folders = page.common_prefixes.unwrap_or_default().into_iter();
        Ok(Page {
            files: files
                .map(|file| (file.key, file.size, time(&file.last_modified)))
                .collect(),
            folders: folders.map(|folder| folder.prefix).collect(),
            next: page.next_continuation_token.filter(|_| page.is_truncated),
        })
    }

    async fn copy(&self, from: &str, to: &str) -> Result<()> {
        let copied = self.bucket.copy_object_internal(from, to).await;
        copied.map(|_| ()).map_err(|error| describe_s3(&error))
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let deleted = self.bucket.delete_object(key).await;
        deleted.map(|_| ()).map_err(|error| describe_s3(&error))
    }

    /// Everything in a folder and in the folders in it, with the folder itself.
    async fn all_keys(&self, dir: &str) -> Result<Vec<String>> {
        let mut keys = Vec::new();
        let mut next = None;
        loop {
            let page = timely(self.page(&prefix(dir), false, next, 1000)).await?;
            keys.extend(page.files.into_iter().map(|(key, ..)| key));
            next = page.next;
            if next.is_none() {
                return Ok(keys);
            }
        }
    }

    async fn write_parts(
        &self,
        key: &str,
        upload: &str,
        first: Vec<u8>,
        from: &mut dyn Read,
        step: Step<'_>,
    ) -> Result<()> {
        let size = first.capacity();
        let mut parts = Vec::<Part>::new();
        let mut part = first;
        while !part.is_empty() {
            let count = part.len() as u64;
            let number = u32::try_from(parts.len() + 1).unwrap_or(u32::MAX);
            let send = async {
                let sent = self
                    .bucket
                    .put_multipart_chunk(part, key, number, upload, BYTES);
                sent.await.map_err(|error| describe_s3(&error))
            };
            parts.push(patient(send, LONG, step).await?);
            go_on(step, count)?;
            part = read_part(from, size)?;
        }
        let finish = async {
            let done = self.bucket.complete_multipart_upload(key, upload, parts);
            done.await.map_err(|error| describe_s3(&error))
        };
        patient(finish, LONG, step).await.map(|_| ())
    }
}

fn read_part(from: &mut dyn Read, size: usize) -> Result<Vec<u8>> {
    let mut part = Vec::with_capacity(size);
    let mut rest = from.take(size as u64);
    rest.read_to_end(&mut part).map_err(|error| local(&error))?;
    Ok(part)
}

impl Source for S3 {
    fn home(&self) -> Result<String> {
        Ok("/".into())
    }

    fn list(&self, dir: &str) -> Result<Listing> {
        let prefix = prefix(dir);
        let read = async {
            let mut listing = Listing::default();
            let mut is_there = prefix.is_empty();
            let mut next = None;
            loop {
                let page = timely(self.page(&prefix, true, next, 1000)).await?;
                is_there |= !page.files.is_empty() || !page.folders.is_empty();
                for folder in page.folders {
                    let name = folder.strip_prefix(&prefix).unwrap_or(&folder);
                    listing.add(Item {
                        name: name.strip_suffix('/').unwrap_or(name).to_string(),
                        is_dir: true,
                        is_link: false,
                        size: 0,
                        modified: None,
                    });
                }
                for (key, size, modified) in page.files {
                    // The folder itself.
                    if key == prefix {
                        continue;
                    }
                    listing.add(Item {
                        name: key.strip_prefix(&prefix).unwrap_or(&key).to_string(),
                        is_dir: false,
                        is_link: false,
                        size,
                        modified,
                    });
                }
                next = page.next;
                if next.is_none() {
                    break;
                }
            }
            if is_there {
                Ok(listing)
            } else {
                Err(Error::NotFound)
            }
        };
        block_on(patient(read, LONG, &mut |_| true))
    }

    fn look(&self, path: &str) -> Result<Option<Item>> {
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        let folder = |name| Item {
            name,
            is_dir: true,
            is_link: false,
            size: 0,
            modified: None,
        };
        if key(path).is_empty() {
            return Ok(Some(folder(name)));
        }
        block_on(timely(async {
            // One page tells both: the file itself comes first among the names that start alike.
            let page = self.page(key(path), true, None, 1).await?;
            if let Some((found, size, modified)) = page.files.into_iter().next()
                && found == key(path)
            {
                return Ok(Some(Item {
                    is_dir: false,
                    size,
                    modified,
                    ..folder(name)
                }));
            }
            let page = self.page(&prefix(path), false, None, 1).await?;
            Ok((!page.files.is_empty()).then(|| folder(name)))
        }))
    }

    fn read(&self, path: &str, to: &mut dyn Write, step: Step) -> Result<()> {
        block_on(async {
            let open = async {
                let data = self.bucket.get_object_stream(key(path)).await;
                data.map_err(|error| describe_s3(&error))
            };
            let mut data = patient(open, PATIENCE, step).await?;
            let mut part = vec![0; 256 * 1024];
            loop {
                let read = async { data.read(&mut part).await.map_err(|_| lost()) };
                let count = patient(read, PATIENCE, step).await?;
                if count == 0 {
                    return Ok(());
                }
                to.write_all(&part[..count])
                    .map_err(|error| local(&error))?;
                go_on(step, count as u64)?;
            }
        })
    }

    fn write(&self, path: &str, from: &mut dyn Read, size: u64, step: Step) -> Result<()> {
        let key = key(path);
        let part = PART.max(usize::try_from(size / MOST_PARTS + 1).unwrap_or(PART));
        let first = read_part(from, part)?;
        block_on(async {
            if first.len() < part {
                let count = first.len() as u64;
                let put = async {
                    let put = self.bucket.put_object(key, &first).await;
                    put.map_err(|error| describe_s3(&error))
                };
                patient(put, LONG, step).await?;
                return go_on(step, count);
            }
            let begin = async {
                let begun = self.bucket.initiate_multipart_upload(key, BYTES).await;
                begun.map_err(|error| describe_s3(&error))
            };
            let upload = patient(begin, PATIENCE, step).await?.upload_id;
            let written = self.write_parts(key, &upload, first, from, step).await;
            if written.is_err() {
                // Or the parts stay in the storage and cost money.
                let abort = async {
                    self.bucket.abort_upload(key, &upload).await.ok();
                    Ok(())
                };
                timely(abort).await.ok();
            }
            written
        })
    }

    fn writes_whole(&self) -> bool {
        true
    }

    /// The storage cannot rename, so everything is copied there and the old ones are deleted.
    fn rename(&self, from: &str, to: &str, step: Step) -> Result<()> {
        let is_dir = self.look(from)?.ok_or(Error::NotFound)?.is_dir;
        block_on(async {
            if !is_dir {
                patient(self.copy(key(from), key(to)), LONG, step).await?;
                return timely(self.delete(key(from))).await;
            }
            let (old, new) = (prefix(from), prefix(to));
            let keys = patient(self.all_keys(from), LONG, step).await?;
            let new_key = |key: &str| format!("{new}{}", key.strip_prefix(&old).unwrap_or(key));
            for (done, key) in keys.iter().enumerate() {
                let copied = patient(self.copy(key, &new_key(key)), LONG, step).await;
                if let Err(error) = copied {
                    for key in &keys[..=done] {
                        timely(self.delete(&new_key(key))).await.ok();
                    }
                    return Err(error);
                }
            }
            // From here on everything exists twice, so nothing is lost when this fails.
            for key in &keys {
                timely(self.delete(key)).await?;
            }
            Ok(())
        })
    }

    fn replace(&self, from: &str, to: &str) -> Result<()> {
        self.rename(from, to, &mut |_| true)
    }

    fn remove(&self, path: &str, is_dir: bool) -> Result<()> {
        let key = if is_dir {
            prefix(path)
        } else {
            key(path).into()
        };
        block_on(timely(self.delete(&key)))
    }

    fn make_folder(&self, path: &str) -> Result<()> {
        block_on(timely(async {
            let made = self.bucket.put_object(prefix(path), b"").await;
            made.map(|_| ()).map_err(|error| describe_s3(&error))
        }))
    }
}

fn lost() -> Error {
    Error::Offline("the connection was lost".into())
}

/// Reads `2026-01-31T12:30:00.000Z`.
fn time(text: &str) -> Option<SystemTime> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    // Days since 1970, with years that start in March so the leap day is the last one.
    let years = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = 365 * years + years / 4 - years / 100 + years / 400 + day_of_year - 719_468;
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds).ok()?))
}

#[cfg(test)]
#[test]
fn reads_times() {
    let seconds = |text| {
        let since = time(text)?.duration_since(SystemTime::UNIX_EPOCH);
        since.ok().map(|since| since.as_secs())
    };
    assert_eq!(seconds("1970-01-01T00:00:00.000Z"), Some(0));
    assert_eq!(seconds("2024-02-29T12:30:01.000Z"), Some(1_709_209_801));
    assert_eq!(seconds("2026-12-26T00:00:00Z"), Some(1_798_243_200));
    assert_eq!(seconds("no time"), None);
}

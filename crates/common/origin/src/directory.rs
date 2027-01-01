//! The directory backend: one host's directory as an origin, for tests and single-host drills,
//! never a cell's durability.
//!
//! A key is a path under the root (`objects/<name>.<copy>`, `roots/sha256:<hex>.<copy>`). A store
//! writes a staging file, syncs it, links it under its key (an existing key answers already
//! present: no store ever overwrites) and syncs the directory, because another node depends on
//! the bytes. A multipart upload keeps its parts under `.uploads/<upload>/`, each written whole
//! and renamed into place, so an upload resumes after a crash. Every operation runs on a blocking
//! thread.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use agentrun_identity::Uuid;
use bytes::Bytes;
use snafu::ResultExt;

use crate::error::{IoSnafu, OriginError, Result, StatusSnafu, TaskSnafu, config, refused};
use crate::key::check_origin_id;
use crate::metrics::{METRICS, RequestOutcome};
use crate::origin::{
    CompleteOutcome, DeleteOutcome, ListFrom, ListPage, ListedObject, Metadata, ObjectMeta,
    PartInfo, PutOutcome, RangeStream, ReadBounds, UploadSettings,
};

/// The directory of open uploads.
const UPLOADS: &str = ".uploads";
/// The directory of staging files.
const STAGING: &str = ".staging";
/// Keys per listing page.
const LIST_PAGE: usize = 1000;
/// The part size of a directory origin: uploads to it follow the same protocol.
const PART_BYTES: u64 = 16 << 20;

#[derive(Debug)]
struct DirInner {
    id: String,
    root: PathBuf,
    part_bytes: u64,
}

/// A directory origin.
#[derive(Clone, Debug)]
pub struct DirectoryOrigin {
    inner: Arc<DirInner>,
}

impl DirInner {
    fn make_dirs(&self) -> Result<()> {
        for dir in [
            self.root.clone(),
            self.root.join(STAGING),
            self.root.join(UPLOADS),
        ] {
            fs::create_dir_all(&dir).context(IoSnafu {
                what: "make",
                path: dir.display().to_string(),
            })?;
        }
        Ok(())
    }
}

impl DirectoryOrigin {
    /// The origin `id` over `root`, made if absent.
    pub fn new(id: &str, root: &Path) -> Result<Self> {
        let origin = Self::over(id, root)?;
        origin.inner.make_dirs()?;
        Ok(origin)
    }

    /// The same, for a process that serves without its origin too: a root that cannot be made is
    /// named in the log, and made by the first write that finds it possible.
    pub fn late(id: &str, root: &Path) -> Result<Self> {
        let origin = Self::over(id, root)?;
        if let Err(error) = origin.inner.make_dirs() {
            tracing::error!(%error, "the origin's directories are not made yet; a write makes them");
        }
        Ok(origin)
    }

    fn over(id: &str, root: &Path) -> Result<Self> {
        check_origin_id(id)?;
        Ok(DirectoryOrigin {
            inner: Arc::new(DirInner {
                id: id.to_owned(),
                root: root.to_path_buf(),
                part_bytes: PART_BYTES,
            }),
        })
    }

    /// The same origin with another multipart part size (drills of the upload protocol).
    pub fn with_part_bytes(self, part_bytes: u64) -> Self {
        DirectoryOrigin {
            inner: Arc::new(DirInner {
                id: self.inner.id.clone(),
                root: self.inner.root.clone(),
                part_bytes: part_bytes.max(1),
            }),
        }
    }

    /// The origin's ID.
    pub fn id(&self) -> &str {
        &self.inner.id
    }

    /// The directory.
    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    /// The settings uploads follow.
    pub fn upload_settings(&self) -> UploadSettings {
        UploadSettings {
            part_bytes: self.inner.part_bytes,
            max_concurrent_parts: 4,
        }
    }

    /// The file that holds `key`.
    pub fn path_of(&self, key: &str) -> Result<PathBuf> {
        let mut path = self.inner.root.clone();
        for (index, segment) in key.split('/').enumerate() {
            let bad = segment.is_empty()
                || segment == "."
                || segment == ".."
                || (index == 0 && segment.starts_with('.'))
                || segment.bytes().any(|b| b == 0 || b == b'\\');
            if bad {
                return config(format!("{key:?} is not a key of a directory origin"));
            }
            path.push(segment);
        }
        Ok(path)
    }

    /// Runs one request of the origin and counts it, as those of a store are counted.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&DirInner) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let answered = self.on_thread(work).await;
        count(&answered);
        answered
    }

    async fn on_thread<T: Send + 'static>(
        &self,
        work: impl FnOnce(&DirInner) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || work(&inner))
            .await
            .context(TaskSnafu)?
    }

    /// What the origin holds under `key`.
    pub async fn head(&self, key: &str) -> Result<Option<ObjectMeta>> {
        let path = self.path_of(key)?;
        self.blocking(move |_| match fs::metadata(&path) {
            Ok(meta) if meta.is_file() => Ok(Some(meta_of(&meta))),
            Ok(_) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context(IoSnafu {
                what: "stat",
                path: path.display().to_string(),
            }),
        })
        .await
    }

    /// Reads the object at `key` whole; one of more than `most` bytes is refused.
    pub async fn read_whole(&self, key: &str, most: u64, _bounds: ReadBounds) -> Result<Bytes> {
        let path = self.path_of(key)?;
        self.blocking(move |_| {
            let io = |what| IoSnafu {
                what,
                path: path.display().to_string(),
            };
            let file = match File::open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return no_such("a whole read", "NoSuchKey");
                }
                Err(error) => return Err(error).context(io("open")),
            };
            // One byte past the bound tells an object that is too long, however it grows.
            let mut bytes = Vec::new();
            file.take(most.saturating_add(1))
                .read_to_end(&mut bytes)
                .context(io("read"))?;
            if bytes.len() as u64 > most {
                return refused("a whole read", format!("more than {most} bytes"));
            }
            Ok(Bytes::from(bytes))
        })
        .await
    }

    /// Reads `length` bytes at `offset` of `key`, whole.
    pub async fn read_range(
        &self,
        key: &str,
        offset: u64,
        length: u64,
        _bounds: ReadBounds,
    ) -> Result<RangeStream> {
        let path = self.path_of(key)?;
        let bytes = self
            .blocking(move |_| {
                let file = match File::open(&path) {
                    Ok(file) => file,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        return no_such("a ranged read", "NoSuchKey");
                    }
                    Err(error) => {
                        return Err(error).context(IoSnafu {
                            what: "open",
                            path: path.display().to_string(),
                        });
                    }
                };
                let size = file
                    .metadata()
                    .context(IoSnafu {
                        what: "stat",
                        path: path.display().to_string(),
                    })?
                    .len();
                if offset.checked_add(length).is_none_or(|end| end > size) || length == 0 {
                    return StatusSnafu {
                        what: "a ranged read",
                        status: 416u16,
                        code: Some("InvalidRange".to_owned()),
                        request: None::<String>,
                    }
                    .fail();
                }
                let mut buf = vec![0u8; usize::try_from(length).unwrap_or(usize::MAX)];
                file.read_exact_at(&mut buf, offset).context(IoSnafu {
                    what: "read",
                    path: path.display().to_string(),
                })?;
                Ok(Bytes::from(buf))
            })
            .await?;
        Ok(RangeStream::Local(Some(bytes)))
    }

    /// Stores `body` under `key`; an existing key answers already present.
    pub async fn put(&self, key: &str, body: Bytes) -> Result<PutOutcome> {
        let target = self.path_of(key)?;
        self.blocking(move |inner| {
            inner.make_dirs()?;
            let staging = write_staging(inner, |file| file.write_all(&body))?;
            publish(&staging, &target)
        })
        .await
    }

    /// Opens a multipart upload of `key`.
    pub async fn create_upload(&self, key: &str) -> Result<String> {
        self.path_of(key)?;
        let key = key.to_owned();
        self.blocking(move |inner| {
            inner.make_dirs()?;
            let id = Uuid::now_v7().to_string();
            let dir = inner.root.join(UPLOADS).join(&id);
            fs::create_dir(&dir).context(IoSnafu {
                what: "make",
                path: dir.display().to_string(),
            })?;
            write_atomically(&dir, "key", key.as_bytes())?;
            Ok(id)
        })
        .await
    }

    /// Sends part `number`; answers its tag (the part's CRC32C in hex).
    pub async fn upload_part(
        &self,
        key: &str,
        upload: &str,
        number: u32,
        body: Bytes,
    ) -> Result<String> {
        let dir = self.upload_dir(key, upload).await?;
        let Some(dir) = dir else {
            return no_such("a part", "NoSuchUpload");
        };
        if number == 0 || number > 10_000 {
            return StatusSnafu {
                what: "a part",
                status: 400u16,
                code: Some("InvalidArgument".to_owned()),
                request: None::<String>,
            }
            .fail();
        }
        self.blocking(move |_| {
            let tag = format!("{:08x}", crc32c_of(&body));
            // A part sent again replaces the earlier one of its number.
            remove_parts(&dir, number)?;
            write_atomically(&dir, &format!("{number:05}.{tag}.part"), &body)?;
            Ok(tag)
        })
        .await
    }

    /// The directory of an open upload. A request that finds none ends here, and is counted here.
    async fn upload_dir(&self, key: &str, upload: &str) -> Result<Option<PathBuf>> {
        self.path_of(key)?;
        if upload.is_empty() || !upload.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(None);
        }
        let dir = self.inner.root.join(UPLOADS).join(upload);
        let key = key.to_owned();
        let found = self
            .on_thread(move |_| match fs::read(dir.join("key")) {
                Ok(stored) if stored == key.as_bytes() => Ok(Some(dir)),
                Ok(_) => Ok(None),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error).context(IoSnafu {
                    what: "read",
                    path: dir.display().to_string(),
                }),
            })
            .await;
        if !matches!(found, Ok(Some(_))) {
            count(&found);
        }
        found
    }

    /// The parts an open upload holds, or `None` when it is gone.
    pub async fn list_parts(&self, key: &str, upload: &str) -> Result<Option<Vec<PartInfo>>> {
        let Some(dir) = self.upload_dir(key, upload).await? else {
            return Ok(None);
        };
        self.blocking(move |_| Ok(Some(read_parts(&dir)?))).await
    }

    /// Completes an upload from `parts`.
    pub async fn complete_upload(
        &self,
        key: &str,
        upload: &str,
        parts: &[(u32, String)],
    ) -> Result<CompleteOutcome> {
        let Some(dir) = self.upload_dir(key, upload).await? else {
            return Ok(CompleteOutcome::Vanished);
        };
        let target = self.path_of(key)?;
        let parts = parts.to_vec();
        self.blocking(move |inner| {
            let held = read_parts(&dir)?;
            let mut files = Vec::with_capacity(parts.len());
            let mut last = 0;
            for (number, tag) in &parts {
                let found = held
                    .iter()
                    .find(|p| p.number == *number && p.tag == *tag && *number > last);
                let Some(part) = found else {
                    return StatusSnafu {
                        what: "an upload's completion",
                        status: 400u16,
                        code: Some("InvalidPart".to_owned()),
                        request: None::<String>,
                    }
                    .fail();
                };
                last = *number;
                files.push(dir.join(format!("{:05}.{}.part", part.number, part.tag)));
            }
            let staging = write_staging(inner, |out| {
                for path in &files {
                    let mut part = File::open(path)?;
                    io::copy(&mut part, out)?;
                }
                Ok(())
            })?;
            let outcome = publish(&staging, &target)?;
            remove_dir(&dir)?;
            Ok(match outcome {
                PutOutcome::Stored => CompleteOutcome::Stored,
                PutOutcome::AlreadyPresent => CompleteOutcome::AlreadyPresent,
            })
        })
        .await
    }

    /// Aborts an upload; one already gone answers success.
    pub async fn abort_upload(&self, key: &str, upload: &str) -> Result<()> {
        let Some(dir) = self.upload_dir(key, upload).await? else {
            return Ok(());
        };
        self.blocking(move |_| remove_dir(&dir)).await
    }

    /// Deletes `key`; with `if_match`, only while its tag is that one.
    pub async fn delete(&self, key: &str, if_match: Option<&str>) -> Result<DeleteOutcome> {
        let path = self.path_of(key)?;
        let if_match = if_match.map(str::to_owned);
        self.blocking(move |_| {
            let meta = match fs::metadata(&path) {
                Ok(meta) => meta,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Ok(DeleteOutcome::Absent);
                }
                Err(error) => {
                    return Err(error).context(IoSnafu {
                        what: "stat",
                        path: path.display().to_string(),
                    });
                }
            };
            if let Some(tag) = if_match
                && meta_of(&meta).etag.as_deref() != Some(tag.as_str())
            {
                return Ok(DeleteOutcome::NotDeleted);
            }
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Ok(DeleteOutcome::Absent);
                }
                Err(error) => {
                    return Err(error).context(IoSnafu {
                        what: "remove",
                        path: path.display().to_string(),
                    });
                }
            }
            if let Some(parent) = path.parent() {
                sync_dir(parent)?;
            }
            Ok(DeleteOutcome::Deleted)
        })
        .await
    }

    /// One page of the keys under `prefix`, after `token` (the last key of the page before).
    pub async fn list(&self, prefix: &str, from: Option<ListFrom<'_>>) -> Result<ListPage> {
        let prefix = prefix.to_owned();
        // A page's token is the last key of the one before.
        let token = from.map(|(ListFrom::Page(key) | ListFrom::After(key))| key.to_owned());
        self.blocking(move |inner| {
            let mut keys = Vec::new();
            collect_keys(&inner.root, "", &mut keys)?;
            keys.retain(|(key, _)| {
                key.starts_with(&prefix) && token.as_ref().is_none_or(|t| key.as_str() > t.as_str())
            });
            keys.sort_by(|a, b| a.0.cmp(&b.0));
            let truncated = keys.len() > LIST_PAGE;
            keys.truncate(LIST_PAGE);
            let next = if truncated {
                keys.last().map(|(key, _)| key.clone())
            } else {
                None
            };
            let objects = keys
                .into_iter()
                .map(|(key, meta)| {
                    let meta = meta_of(&meta);
                    ListedObject {
                        key,
                        size: meta.size,
                        etag: meta.etag,
                        last_modified: meta.last_modified,
                    }
                })
                .collect();
            Ok(ListPage {
                objects,
                directories: Vec::new(),
                next,
            })
        })
        .await
    }
}

/// Counts a request by how it ended: a status is an answer, as a store's is.
fn count<T>(answered: &Result<T>) {
    let outcome = match answered {
        Err(OriginError::Io { .. } | OriginError::Task { .. }) => RequestOutcome::Failed,
        _ => RequestOutcome::Answered,
    };
    METRICS.requests_total.with(outcome).inc();
}

fn no_such<T>(what: &'static str, code: &str) -> Result<T> {
    StatusSnafu {
        what,
        status: 404u16,
        code: Some(code.to_owned()),
        request: None::<String>,
    }
    .fail()
}

fn meta_of(meta: &fs::Metadata) -> ObjectMeta {
    let modified = meta.modified().ok();
    let nanos = modified
        .and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    ObjectMeta {
        size: meta.len(),
        etag: Some(format!("\"{:x}-{:x}-{nanos:x}\"", meta.ino(), meta.len())),
        last_modified: modified,
        metadata: Metadata::new(),
    }
}

fn crc32c_of(bytes: &[u8]) -> u32 {
    agentrun_artifact_format::crc32c(bytes)
}

fn io_error(
    what: &'static str,
    path: &Path,
) -> impl FnOnce(&mut io::Error) -> IoSnafu<&'static str, String> {
    let path = path.display().to_string();
    move |_| IoSnafu { what, path }
}

/// Writes a staging file with `fill`, syncs it, and answers its path.
fn write_staging(
    inner: &DirInner,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<PathBuf> {
    let path = inner
        .root
        .join(STAGING)
        .join(format!("{}.tmp", Uuid::now_v7()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        fill(&mut file)?;
        // A filesystem origin syncs what it stores: another node depends on the bytes.
        #[allow(clippy::disallowed_methods)]
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&path);
        return Err(error).with_context(io_error("write", &path));
    }
    Ok(path)
}

/// Links a synced staging file under `target`; an existing target answers already present.
fn publish(staging: &Path, target: &Path) -> Result<PutOutcome> {
    let parent = target.parent().unwrap_or(target);
    fs::create_dir_all(parent).with_context(io_error("make", parent))?;
    let outcome = match fs::hard_link(staging, target) {
        Ok(()) => PutOutcome::Stored,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => PutOutcome::AlreadyPresent,
        Err(error) => {
            let _ = fs::remove_file(staging);
            return Err(error).with_context(io_error("link", target));
        }
    };
    let _ = fs::remove_file(staging);
    if outcome == PutOutcome::Stored {
        sync_dir(parent)?;
    }
    Ok(outcome)
}

/// Writes `name` in `dir` whole: a temporary file renamed over it.
fn write_atomically(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let temporary = dir.join(format!(".{name}.{}.tmp", Uuid::now_v7()));
    let target = dir.join(name);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        // An open upload's parts are the origin's bytes too: they survive a crash to resume.
        #[allow(clippy::disallowed_methods)]
        file.sync_all()?;
        fs::rename(&temporary, &target)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(error).with_context(io_error("write", &target));
    }
    sync_dir(dir)
}

fn sync_dir(dir: &Path) -> Result<()> {
    let handle = File::open(dir).with_context(io_error("open", dir))?;
    // The directory entry is what makes a stored object visible after a crash.
    #[allow(clippy::disallowed_methods)]
    handle.sync_all().with_context(io_error("sync", dir))
}

fn remove_dir(dir: &Path) -> Result<()> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(io_error("remove", dir)),
    }
}

fn parse_part_name(name: &str) -> Option<(u32, String)> {
    let rest = name.strip_suffix(".part")?;
    let (number, tag) = rest.split_once('.')?;
    if number.len() != 5 || tag.len() != 8 || !tag.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((number.parse().ok()?, tag.to_owned()))
}

fn read_parts(dir: &Path) -> Result<Vec<PartInfo>> {
    let mut parts = Vec::new();
    for entry in fs::read_dir(dir).with_context(io_error("list", dir))? {
        let entry = entry.with_context(io_error("list", dir))?;
        let name = entry.file_name();
        let Some((number, tag)) = name.to_str().and_then(parse_part_name) else {
            continue;
        };
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            // A part replaced meanwhile by a send of its number again.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(io_error("stat", dir)),
        };
        parts.push(PartInfo {
            number,
            size: meta.len(),
            tag,
        });
    }
    parts.sort_by_key(|p| p.number);
    Ok(parts)
}

fn remove_parts(dir: &Path, number: u32) -> Result<()> {
    for part in read_parts(dir)? {
        if part.number == number {
            let path = dir.join(format!("{:05}.{}.part", part.number, part.tag));
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error).with_context(io_error("remove", &path)),
            }
        }
    }
    Ok(())
}

/// Every stored key under `dir` (relative to the root), skipping the upload and staging trees.
fn collect_keys(dir: &Path, relative: &str, out: &mut Vec<(String, fs::Metadata)>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).with_context(io_error("list", dir)),
    };
    for entry in entries {
        let entry = entry.with_context(io_error("list", dir))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if relative.is_empty() && name.starts_with('.') {
            continue;
        }
        let key = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        let meta = entry.metadata().with_context(io_error("stat", dir))?;
        if meta.is_dir() {
            collect_keys(&entry.path(), &key, out)?;
        } else if meta.is_file() {
            out.push((key, meta));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "directory.test.rs"]
mod tests;

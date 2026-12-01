//! The records the remote process keeps and the control process reads: JSON files, each naming
//! the channel version that wrote it, written in place by a rename and never synced.
//!
//! - A record of the same major is read, skipping fields it does not know; one of another major
//!   is kept and not read ([`Loaded::OtherMajor`]); one that does not decode stays where it is
//!   ([`Loaded::Unreadable`]): no record is authority to delete anything.
//! - A record a successor reads (a backing's) is written before the backing answers ready, so a
//!   new process finds every backing an earlier one served.
//! - Publishing a record the control process waits on wakes its waiter ([`RecordWaker`]): one
//!   byte on the backing's connection for each rename.

pub mod backing;
pub mod jobs;
pub mod peer;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_node_channel::ContractVersion;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;
use tokio::sync::watch;

use crate::error::{IoSnafu, JsonSnafu, Result};

/// The largest record a reader takes.
pub const MAX_RECORD_BYTES: u64 = 16 << 20;

/// The channel version a record names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RecordVersion {
    pub major: u32,
    pub minor: u32,
}

impl RecordVersion {
    /// The version this build writes.
    pub const CURRENT: RecordVersion = RecordVersion {
        major: ContractVersion::REMOTE.major,
        minor: ContractVersion::REMOTE.minor,
    };
}

impl Default for RecordVersion {
    fn default() -> Self {
        RecordVersion::CURRENT
    }
}

impl From<RecordVersion> for ContractVersion {
    fn from(version: RecordVersion) -> Self {
        ContractVersion {
            major: version.major,
            minor: version.minor,
        }
    }
}

/// What a read of a record found.
#[derive(Debug)]
pub enum Loaded<T> {
    /// No such file.
    Absent,
    /// The record, of this build's major.
    Record(T),
    /// A record of another major: kept, not read.
    OtherMajor(RecordVersion),
    /// A record that does not decode, and why: it stays.
    Unreadable(String),
}

impl<T> Loaded<T> {
    /// The record, if one was read.
    pub fn record(self) -> Option<T> {
        match self {
            Loaded::Record(record) => Some(record),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    version: Option<RecordVersion>,
}

/// Reads the record at `path` by the version rule.
pub fn load<T: DeserializeOwned>(path: &Path) -> Loaded<T> {
    let bytes = match read_bounded(path) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Loaded::Absent,
        Err(error) => return Loaded::Unreadable(error.to_string()),
    };
    match serde_json::from_slice::<Probe>(&bytes) {
        Ok(Probe {
            version: Some(version),
        }) if version.major != RecordVersion::CURRENT.major => Loaded::OtherMajor(version),
        Ok(Probe { version: None }) => Loaded::Unreadable("the record names no version".into()),
        Ok(_) => match serde_json::from_slice::<T>(&bytes) {
            Ok(record) => Loaded::Record(record),
            Err(error) => Loaded::Unreadable(error.to_string()),
        },
        Err(error) => Loaded::Unreadable(error.to_string()),
    }
}

fn read_bounded(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if meta.len() > MAX_RECORD_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a record of {} bytes is over its bound", meta.len()),
        ));
    }
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Writes `record` at `path` whole: a temporary file beside it, then a rename over it. Never
/// synced: a record outlives the process, not the host.
pub fn store<T: Serialize>(path: &Path, record: &T) -> Result<()> {
    let bytes = serde_json::to_vec(record).context(JsonSnafu { what: "a record" })?;
    store_bytes(path, &bytes)
}

/// Writes `bytes` at `path` whole by a rename.
pub fn store_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = path.with_file_name(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written.context(IoSnafu {
        what: "write the record",
        path,
    })
}

/// Removes the record at `path`; one already gone is removed.
pub fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context(IoSnafu {
            what: "remove the record",
            path,
        }),
    }
}

/// Removes a record directory and everything in it; one already gone is removed.
pub fn remove_dir(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context(IoSnafu {
            what: "remove the records of",
            path,
        }),
    }
}

/// Wakes a record's waiter each time a record it waits on is published. Clones share the count.
#[derive(Clone, Debug)]
pub struct RecordWaker {
    published: std::sync::Arc<watch::Sender<u64>>,
}

/// The waiting end of a [`RecordWaker`]: how many records were published since it last looked.
#[derive(Debug)]
pub struct RecordWakes {
    published: watch::Receiver<u64>,
    seen: u64,
}

impl RecordWaker {
    /// A waker and its waiting end.
    pub fn new() -> (RecordWaker, RecordWakes) {
        let (sender, receiver) = watch::channel(0);
        (
            RecordWaker {
                published: std::sync::Arc::new(sender),
            },
            RecordWakes {
                published: receiver,
                seen: 0,
            },
        )
    }

    /// One record was published.
    pub fn wake(&self) {
        self.published.send_modify(|n| *n += 1);
    }

    /// Another waiting end, which counts from now.
    pub fn subscribe(&self) -> RecordWakes {
        let published = self.published.subscribe();
        let seen = *published.borrow();
        RecordWakes { published, seen }
    }
}

impl RecordWakes {
    /// Waits for records published since the last call and answers how many; `None` once every
    /// waker is gone and nothing is left to count.
    pub async fn next(&mut self) -> Option<u64> {
        loop {
            let now = *self.published.borrow_and_update();
            if now > self.seen {
                let woken = now - self.seen;
                self.seen = now;
                return Some(woken);
            }
            if self.published.changed().await.is_err() {
                let now = *self.published.borrow();
                if now > self.seen {
                    let woken = now - self.seen;
                    self.seen = now;
                    return Some(woken);
                }
                return None;
            }
        }
    }
}

/// A directory of records that publishes each one by a rename and wakes its waiter.
#[derive(Clone, Debug)]
pub struct RecordDir {
    dir: PathBuf,
    waker: RecordWaker,
}

impl RecordDir {
    /// The records of `dir`, waking `waker`.
    pub fn new(dir: PathBuf, waker: RecordWaker) -> Self {
        RecordDir { dir, waker }
    }

    /// The directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The path of record `name`.
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Publishes `record` as `name` and wakes the waiter.
    pub fn publish<T: Serialize>(&self, name: &str, record: &T) -> Result<()> {
        store(&self.path(name), record)?;
        self.waker.wake();
        Ok(())
    }

    /// Writes `record` as `name` and wakes nobody.
    pub fn write<T: Serialize>(&self, name: &str, record: &T) -> Result<()> {
        store(&self.path(name), record)
    }

    /// The waker.
    pub fn waker(&self) -> &RecordWaker {
        &self.waker
    }
}

/// A change of a file as a reload sees it: its inode, length and modification time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileStamp {
    inode: u64,
    len: u64,
    modified_nanos: u128,
}

impl FileStamp {
    /// The stamp of `path` now; the default where it is absent.
    pub fn of(path: &Path) -> FileStamp {
        use std::os::unix::fs::MetadataExt;
        match fs::metadata(path) {
            Ok(meta) => FileStamp {
                inode: meta.ino(),
                len: meta.len(),
                modified_nanos: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos()),
            },
            Err(_) => FileStamp::default(),
        }
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;

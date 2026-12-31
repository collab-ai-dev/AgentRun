//! The roots the node read for its restores, as files: after a restart of the control process the
//! restores of the checkpoints it knew ask the origin for none of them again, all in one moment.
//!
//! 1. A root lies under its digest, which the location a restore names it by carries. A file that
//!    does not hash to its name, as after a stop of the host, is none, and is written again.
//! 2. The files are a copy of what the origin holds. Past [`READ_ROOTS_BYTES`] the ones written
//!    first go, and one that cannot be written costs a later read, never the restore.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentrun_artifact_format::root_name;
use agentrun_identity::{ObjectDigest, Uuid};
use parking_lot::Mutex;

/// The most bytes of roots kept as files.
pub(crate) const READ_ROOTS_BYTES: u64 = 256 << 20;

/// The roots kept in one directory.
#[derive(Debug)]
pub(crate) struct ReadRoots {
    dir: PathBuf,
    limit: u64,
    /// The bytes the directory holds, once they were counted.
    bytes: Mutex<Option<u64>>,
}

/// The digest of the root `location` names: the last part of its path, without the copy.
fn digest_of(location: &str) -> Option<ObjectDigest> {
    let (_, name) = location.rsplit_once('/')?;
    let (digest, _) = name.split_once('.')?;
    ObjectDigest::parse(digest).ok()
}

impl ReadRoots {
    /// The roots kept in `dir`, at most `limit` bytes of them.
    pub(crate) fn new(dir: PathBuf, limit: u64) -> Self {
        ReadRoots {
            dir,
            limit,
            bytes: Mutex::new(None),
        }
    }

    /// The root at `location`, where it is kept whole.
    pub(crate) fn get(&self, location: &str) -> Option<Vec<u8>> {
        let digest = digest_of(location)?;
        let bytes = std::fs::read(self.dir.join(digest.to_string())).ok()?;
        (root_name(&bytes) == digest).then_some(bytes)
    }

    /// Keeps `bytes`, the root at `location`.
    pub(crate) fn keep(&self, location: &str, bytes: &[u8]) {
        let Some(digest) = digest_of(location).filter(|digest| root_name(bytes) == *digest) else {
            return;
        };
        if let Err(error) = self.write(&digest, bytes) {
            tracing::debug!(%digest, %error, "a root that was read is not kept as a file");
        }
    }

    fn write(&self, digest: &ObjectDigest, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let staged = self.dir.join(format!(".{}.pending", Uuid::now_v7()));
        let written = std::fs::write(&staged, bytes)
            .and_then(|()| std::fs::rename(&staged, self.dir.join(digest.to_string())));
        if written.is_err() {
            let _ = std::fs::remove_file(&staged);
            return written;
        }
        let mut held = self.bytes.lock();
        let now = match *held {
            Some(held) => held + bytes.len() as u64,
            None => files_of(&self.dir)?.iter().map(|file| file.size).sum(),
        };
        *held = Some(match now > self.limit {
            true => self.make_room()?,
            false => now,
        });
        Ok(())
    }

    /// Removes the files written first until three quarters of the bound are left; answers the
    /// bytes that stay.
    fn make_room(&self) -> std::io::Result<u64> {
        let mut files = files_of(&self.dir)?;
        files.sort_by_key(|file| file.written);
        let mut held: u64 = files.iter().map(|file| file.size).sum();
        for file in files {
            if held <= self.limit / 4 * 3 {
                break;
            }
            std::fs::remove_file(&file.path)?;
            held -= file.size;
        }
        Ok(held)
    }
}

struct KeptFile {
    path: PathBuf,
    size: u64,
    written: SystemTime,
}

fn files_of(dir: &Path) -> std::io::Result<Vec<KeptFile>> {
    let file = |entry: std::io::Result<std::fs::DirEntry>| {
        let entry = entry?;
        let meta = entry.metadata()?;
        Ok(KeptFile {
            path: entry.path(),
            size: meta.len(),
            written: meta.modified()?,
        })
    };
    std::fs::read_dir(dir)?.map(file).collect()
}

#[cfg(test)]
#[path = "read_roots.test.rs"]
mod tests;

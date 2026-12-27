//! The objects of one kind that the catalog keeps on disk, by the digest in their file names.
//!
//! - A start reads the **names** alone, so it does not grow with what the node ever saw. An
//!   object is read at its first use and judged against its name by its reader.
//! - An object that does not read, or is not what its name says, is **not held** from then on: it
//!   comes from its source again, and is written over then.
//! - An object is written whole, to a pending file that is renamed, once for each digest: the
//!   callers that want the same one wait for the one that writes it.

use std::collections::VecDeque;
use std::path::PathBuf;

use agentrun_network_policy::PolicyDigest;
use ahash::AHashSet;
use parking_lot::Mutex;

use super::{PolicyError, Result, hex_of, write_whole};

/// The objects of one kind under one directory; none keeps nothing.
#[derive(Debug, Default)]
pub(super) struct KeptObjects {
    dir: Option<PathBuf>,
    /// What follows the digest in a file's name.
    suffix: &'static str,
    names: Mutex<AHashSet<PolicyDigest>>,
    /// The objects that wait for the maintenance pass.
    owed: Mutex<VecDeque<PolicyDigest>>,
    /// Held while an object is written.
    writing: Mutex<()>,
}

impl KeptObjects {
    /// The objects under `dir`, which is made where it is absent. Files with other names are not
    /// this catalog's and stay as they are.
    pub(super) fn open(dir: PathBuf, suffix: &'static str) -> Result<Self> {
        std::fs::create_dir_all(&dir).map_err(PolicyError::io("create", &dir))?;
        let entries = std::fs::read_dir(&dir).map_err(PolicyError::io("read", &dir))?;
        let names = entries.flatten().filter_map(|entry| {
            let name = entry.file_name();
            let digits = name.to_str()?.strip_suffix(suffix)?;
            PolicyDigest::parse(&format!("sha256:{digits}")).ok()
        });
        Ok(KeptObjects {
            names: Mutex::new(names.collect()),
            dir: Some(dir),
            suffix,
            ..KeptObjects::default()
        })
    }

    /// Whether the object of `digest` is kept, as far as its name tells.
    pub(super) fn holds(&self, digest: &PolicyDigest) -> bool {
        self.names.lock().contains(digest)
    }

    fn path(&self, digest: &PolicyDigest) -> Option<PathBuf> {
        let name = format!("{}{}", hex_of(digest.as_bytes()), self.suffix);
        Some(self.dir.as_ref()?.join(name))
    }

    /// The object of `digest` as `judge` reads it from its bytes, where it is kept and is what its
    /// name says.
    pub(super) fn read<T>(
        &self,
        digest: &PolicyDigest,
        judge: impl FnOnce(&[u8]) -> std::result::Result<T, String>,
    ) -> Option<T> {
        if !self.holds(digest) {
            return None;
        }
        let path = self.path(digest)?;
        let read = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| judge(&bytes));
        match read {
            Ok(object) => Some(object),
            Err(why) => {
                tracing::warn!(path = %path.display(), %why, "a kept policy object does not read: it comes from its source again");
                self.names.lock().remove(digest);
                None
            }
        }
    }

    /// Queues the object of `digest` for the maintenance pass where it is not kept.
    pub(super) fn owe(&self, digest: PolicyDigest) {
        if self.dir.is_some() && !self.holds(&digest) {
            self.owed.lock().push_back(digest);
        }
    }

    /// Takes up to `most` objects that wait.
    pub(super) fn take_owed(&self, most: usize) -> Vec<PolicyDigest> {
        let mut owed = self.owed.lock();
        let take = most.min(owed.len());
        owed.drain(..take).collect()
    }

    /// Whether an object waits.
    pub(super) fn owes(&self) -> bool {
        !self.owed.lock().is_empty()
    }

    /// Keeps the object of `digest` where it is not kept yet. Answers whether it was written now;
    /// one that cannot be written waits for the maintenance pass.
    pub(super) fn keep(
        &self,
        digest: &PolicyDigest,
        bytes: impl FnOnce() -> Option<Vec<u8>>,
    ) -> bool {
        if self.dir.is_none() || self.holds(digest) {
            return false;
        }
        let _writing = self.writing.lock();
        if self.holds(digest) {
            return false;
        }
        let (Some(path), Some(bytes)) = (self.path(digest), bytes()) else {
            return false;
        };
        match write_whole(&path, &bytes) {
            Ok(()) => self.names.lock().insert(*digest),
            Err(error) => {
                tracing::warn!(%error, "a policy object was not kept: it is tried again");
                self.owed.lock().push_back(*digest);
                false
            }
        }
    }

    /// The names of the objects kept.
    pub(super) fn names(&self) -> Vec<PolicyDigest> {
        self.names.lock().iter().copied().collect()
    }

    /// Lets go of the object of `digest`: it is not held any more, and one that comes again is
    /// written again. Its file goes with [`KeptObjects::unlink`]. Answers whether it was kept.
    pub(super) fn forget(&self, digest: &PolicyDigest) -> bool {
        self.names.lock().remove(digest)
    }

    /// Removes the file of an object that was let go, unless it was written again meanwhile.
    pub(super) fn unlink(&self, digest: &PolicyDigest) {
        let _writing = self.writing.lock();
        if !self.holds(digest)
            && let Some(path) = self.path(digest)
            && let Err(error) = std::fs::remove_file(&path)
        {
            tracing::warn!(path = %path.display(), %error, "an unused policy object was not removed");
        }
    }
}

//! The journal of a session's cache: what the cache owes the store, one entry for each key, as a
//! [`crate::log`]. It is removed when nothing is owed. Nothing that a journal which cannot be
//! trusted names is sent to the store.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::log::{self, Log};

/// The journal's name in a session's cache.
pub const FILE: &str = "journal.log";

/// What the cache owes the store under one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "owed", rename_all = "snake_case", deny_unknown_fields)]
pub enum Entry {
    /// A file to upload.
    Upload {
        /// The cache file that holds it whole.
        blob: u64,
        /// The store holds an object under the key, which the upload replaces.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        replaces: bool,
        /// That object's tag.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        etag: Option<String>,
        /// The upload whose bytes that object holds: it goes first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
        /// The store holds the file's bytes only under a key the file was renamed from.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        moved: bool,
    },
    /// An object to delete.
    Delete {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        etag: Option<String>,
        /// The upload whose bytes the object holds: it goes first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
    },
    /// A directory's marker to store.
    Marker,
}

/// What each key owes, in key order.
pub type Entries = BTreeMap<String, Entry>;

/// What a cache's journal says: an entry for each change that the cache owes its store.
pub type Found = log::Found<String, Entry>;

/// The journal as the daemon that serves the cache writes it.
pub type Journal = Log<String, Entry>;

/// Reads the journal of the cache at `cache`, written in the host's boot `boot`.
pub fn read(cache: &Path, boot: &str) -> Result<Found> {
    log::read(&cache.join(FILE), boot)
}

/// The journal of the cache at `cache`, to write.
pub fn open(cache: &Path, boot: &str) -> Journal {
    Log::new(cache.join(FILE), boot)
}

#[cfg(test)]
#[path = "journal.test.rs"]
mod tests;

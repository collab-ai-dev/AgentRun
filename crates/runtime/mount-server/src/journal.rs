//! The journal of a session's cache: what the cache owes the store, one entry for each key, as a
//! [`crate::log`]. It is removed when nothing is owed. Nothing that a journal which cannot be
//! trusted names is sent to the store.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::log::{self, Log};
use crate::stated::Stated;

/// The journal's name in a session's cache.
pub const FILE: &str = "journal.log";

/// The object that has the bytes of a file which its cache file lacks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct From {
    /// Its key, where that is not the file's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    pub size: u64,
    /// How many of its bytes are the file's.
    pub limit: u64,
}

/// What the cache owes the store under one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "owed", rename_all = "snake_case", deny_unknown_fields)]
pub enum Entry {
    /// A file to upload.
    Upload {
        /// The cache file that holds it.
        blob: u64,
        /// Where the bytes are that the cache file lacks: a map beside it says which parts it
        /// has. Without this it holds the file whole.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<From>,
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
        /// The file's mode and owner, and the times that a client gave it. What this leaves out
        /// its object says.
        #[serde(default)]
        stated: Stated,
    },
    /// An object to delete.
    Delete {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        etag: Option<String>,
        /// The upload whose bytes the object holds: it goes first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
        /// An upload to the key ended without an answer: the object may be that one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        doubt: bool,
        /// Without that upload there is no object.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        absent: bool,
    },
    /// A directory's marker to store.
    Marker {
        /// The marker whose metadata say what `stated` leaves out: the directory's own, under the
        /// name that it had.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default)]
        stated: Stated,
    },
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

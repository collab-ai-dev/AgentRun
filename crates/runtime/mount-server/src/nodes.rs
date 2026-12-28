//! What a session's server knows of its files and directories and the store does not: the ID of
//! each one that its name does not give, the place of each directory that a client knows, and the
//! mode and the owner of one that no object keeps them of, as a [`crate::log`] in the session's
//! cache.
//!
//! A client names a file by a handle, which holds the node's ID and the directory in which it got
//! that. A server that starts again under a running client gives every node the ID it had, so the
//! client's mount and its open files go on. The ID of what the store lists follows from the
//! directory's ID and the name; of the files only what a client made or moved has a line here, and
//! a directory that moves has one for all that is below it. A directory has a line too once a
//! client has its handle: a server lists no directory before it is asked for one, and finds a file
//! by the lines of the directories above it.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::Result;
use crate::log::{self, Log};

/// The log's name in a session's cache.
pub const FILE: &str = "nodes.log";

/// The lowest ID of a node other than the root: the numbers below it are the root's, and the
/// cookies of `.` and `..` in a listing.
const FIRST_ID: u64 = 16;

/// A node's place: its directory's ID, and its name there.
pub type Place = (u64, String);

/// What the store does not know of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    /// Its ID.
    pub id: u64,
    /// Whether it is a directory: a file that has its place since then is another node.
    pub dir: bool,
    /// The directory whose listing gave it its ID, 0 where none did. It is left out where it
    /// follows from the ID: the ID that the place gives comes from the place's directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<u64>,
    /// Its mode and owner, where its object does not say them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Own>,
}

impl Kept {
    /// The directory whose listing gave the node at `place` its ID.
    pub fn home(&self, place: &Place) -> u64 {
        self.home.unwrap_or_else(|| usual_home(self.id, place))
    }
}

/// The home of node `id` at `place` that its line leaves out.
pub fn usual_home(id: u64, place: &Place) -> u64 {
    if id == id_of(place.0, &place.1) {
        place.0
    } else {
        0
    }
}

/// A node's mode and owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Own {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}

/// What is kept of each node, by its place.
pub type Nodes = BTreeMap<Place, Kept>;

/// What a cache's log says.
pub type Found = log::Found<Place, Kept>;

/// The log as the daemon that serves the cache writes it.
pub type NodesLog = Log<Place, Kept>;

/// Reads the log of the cache at `cache`, written in the host's boot `boot`.
pub fn read(cache: &Path, boot: &str) -> Result<Found> {
    log::read(&cache.join(FILE), boot)
}

/// The log of the cache at `cache`, to write.
pub fn open(cache: &Path, boot: &str) -> NodesLog {
    Log::new(cache.join(FILE), boot)
}

/// The ID that follows from the directory `dir` and the name `name` in it.
pub fn id_of(dir: u64, name: &str) -> u64 {
    let digest = Sha256::new()
        .chain_update(dir.to_be_bytes())
        .chain_update(name)
        .finalize();
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    // A guest reads it as a signed number too, as the offset of an entry.
    (u64::from_be_bytes(head) >> 1).max(FIRST_ID)
}

#[cfg(test)]
#[path = "nodes.test.rs"]
mod tests;

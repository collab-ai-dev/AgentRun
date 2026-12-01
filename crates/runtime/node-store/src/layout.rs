//! Layout numbers and the incarnation file.
//!
//! `PRAGMA user_version` holds the layout number of each database. A populated database of
//! another number refuses the open: a node store is never migrated across a layout change; the
//! node is drained and its directories are emptied.

use std::path::{Path, PathBuf};

use agentrun_identity::InstanceId;
use serde::{Deserialize, Serialize};
use snafu::{IntoError, ResultExt};

use crate::config::StoreIdentity;
use crate::error::{IoSnafu, LayoutMismatchSnafu, Result, StoreError, UnreadableSnafu};

/// The node database's layout number.
pub const NODE_LAYOUT: u32 = 1;
/// The shards' layout number. A change of the body dictionary moves it.
pub const SHARD_LAYOUT: u32 = 1;

/// The metadata key of the roster sequence floor.
pub const SEQUENCE_FLOOR: &str = "sequence_floor";
/// The metadata key of the layout number, beside `user_version`.
pub const LAYOUT: &str = "layout";
/// The metadata key of a shard's count of shards.
pub const SHARD_COUNT: &str = "shard_count";
/// The metadata key of a shard's index.
pub const SHARD_INDEX: &str = "shard_index";
/// The metadata key of the write probe.
pub const WRITE_PROBE: &str = "write_probe";

/// What a database's layout check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutState {
    /// The database holds no table: its schema is made now.
    Empty,
    /// The database holds this build's layout.
    Current,
}

/// Checks a database's layout: an empty database is made; a populated one of another number
/// refuses the open.
pub(crate) fn check(
    path: &Path,
    found: u32,
    populated: bool,
    expected: u32,
) -> Result<LayoutState> {
    if !populated {
        return Ok(LayoutState::Empty);
    }
    if found != expected {
        return LayoutMismatchSnafu {
            path: path.to_path_buf(),
            found,
            expected,
        }
        .fail();
    }
    Ok(LayoutState::Current)
}

/// The incarnation file: what the shards belong to. The store writes it last, after every shard
/// is declared and the mark ledger begun, and reads it before any shard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incarnation {
    /// The host's boot incarnation.
    pub instance: InstanceId,
    /// The host's boot ID.
    pub boot_id: String,
    /// The count of shards.
    pub shards: usize,
}

impl Incarnation {
    /// Whether the shards of this file belong to `identity`.
    pub fn belongs_to(&self, identity: &StoreIdentity) -> bool {
        self.instance == identity.instance && self.boot_id == identity.boot_id
    }
}

/// What the incarnation file says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IncarnationRead {
    /// No file: no shard was made, or the shards were made only in part.
    Missing,
    /// A file that does not read as an incarnation.
    Unreadable,
    /// The file.
    Found(Incarnation),
}

/// Reads the incarnation file.
pub(crate) fn read_incarnation(path: &Path) -> Result<IncarnationRead> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)
            .map(IncarnationRead::Found)
            .unwrap_or(IncarnationRead::Unreadable)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(IncarnationRead::Missing),
        Err(error) => Err(IoSnafu {
            what: "read",
            path: path.to_path_buf(),
        }
        .into_error(error)),
    }
}

/// Writes the incarnation file: a temporary file renamed into place. Nothing is synced.
pub(crate) fn write_incarnation(path: &Path, incarnation: &Incarnation) -> Result<()> {
    let bytes = serde_json::to_vec(incarnation).map_err(|error| {
        UnreadableSnafu {
            path: path.to_path_buf(),
            detail: error.to_string(),
        }
        .build()
    })?;
    let temporary = temporary_path(path);
    std::fs::write(&temporary, bytes).context(IoSnafu {
        what: "write",
        path: temporary.clone(),
    })?;
    std::fs::rename(&temporary, path).context(IoSnafu {
        what: "rename into place",
        path: path.to_path_buf(),
    })
}

/// Removes the incarnation file, where it exists.
pub(crate) fn remove_incarnation(path: &Path) -> Result<()> {
    remove_if_present(path)?;
    remove_if_present(&temporary_path(path))
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Removes a file, where it exists.
pub(crate) fn remove_if_present(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(IoSnafu {
            what: "remove",
            path: path.to_path_buf(),
        }
        .into_error(error)),
    }
}

/// Removes every shard file of the live directory, unread.
pub(crate) fn remove_shards(live_dir: &Path) -> Result<usize> {
    let entries = match std::fs::read_dir(live_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(IoSnafu {
                what: "list",
                path: live_dir.to_path_buf(),
            }
            .into_error(error));
        }
    };
    let mut removed = 0;
    for entry in entries {
        let entry = entry.context(IoSnafu {
            what: "list",
            path: live_dir.to_path_buf(),
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with("live-") && name.contains(".sqlite") {
            remove_if_present(&entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// An error for a database that does not open as one of the store's.
pub(crate) fn unreadable(path: &Path, detail: impl Into<String>) -> StoreError {
    UnreadableSnafu {
        path: path.to_path_buf(),
        detail: detail.into(),
    }
    .build()
}

#[cfg(test)]
#[path = "layout.test.rs"]
mod tests;

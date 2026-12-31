//! The remote channel's records: what the remote process keeps verbatim and the control process
//! reads or sends as JSON. A backing's specification, owner and device; a fill's and a
//! flatten's job and outcome; the reads of one named peer; the discovery records the remote
//! process states. Both ends of the channel decode one definition of each.
//!
//! Each record that carries a version names the channel version that wrote it
//! ([`RecordVersion`]); a reader of one major reads a record of its own major, skipping fields
//! it does not know.

pub mod backing;
pub mod discovery;
pub mod jobs;
mod object_name;
pub mod peer;

use serde::{Deserialize, Serialize};

use crate::ContractVersion;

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

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;

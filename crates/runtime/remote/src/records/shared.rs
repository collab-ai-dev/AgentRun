//! The records of the shared devices: `<run_dir>/shared/<kind>/<name>/`, one directory for each
//! device, which outlives the backings that use it and the process that serves it.
//!
//! - `spec.json` ([`SharedSpec`]): what the device serves and under whose grants. It is written
//!   before the device is started, and is all that a new process needs to serve the same bytes.
//! - `device.json` ([`crate::records::backing::DeviceRecord`]): the started device. A directory
//!   with none names no device.
//!
//! The run directory is in memory: no record outlives the host's devices.

use serde::{Deserialize, Serialize};

use super::RecordVersion;
use super::backing::{Grant, MemoryBackingSpec, RootfsBackingSpec};

/// What a shared device serves.
pub const SHARED_SPEC: &str = "spec.json";
/// The started device.
pub const SHARED_DEVICE: &str = "device.json";
/// The shared devices' directories, under the run directory.
pub const SHARED_DIR: &str = "shared";

/// `spec.json`: what a shared device serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedSpec {
    #[serde(default)]
    pub version: RecordVersion,
    /// The backing whose open started the device. Its flush publishes the device's first reads.
    pub founder: u64,
    /// What the device serves the same bytes as: the key by which an open finds it.
    pub key: String,
    /// Whether an open of the key may join it.
    pub shares: bool,
    /// Where its bytes come from.
    pub source: SharedSource,
}

/// Where a shared device's bytes come from: the founder's specification, without what only the
/// founder itself needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedSource {
    /// A memory chain, or a part of it.
    Memory {
        spec: Box<MemoryBackingSpec>,
        /// The device is the base below the part that the specification names, which is of the
        /// generations before this one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        below: Option<u32>,
    },
    /// A disk chain.
    Disk { spec: Box<RootfsBackingSpec> },
    /// The one lower image that the specification names.
    Image { spec: Box<RootfsBackingSpec> },
}

impl SharedSource {
    /// The copies that whoever founds the device reads under.
    pub fn grants(&self) -> Vec<Grant> {
        match self {
            SharedSource::Memory { spec, .. } => spec.grants.clone(),
            SharedSource::Disk { spec } => spec.grants.clone(),
            SharedSource::Image { spec } => (spec.lowers.iter())
                .flat_map(|lower| lower.grants.iter().cloned())
                .collect(),
        }
    }
}

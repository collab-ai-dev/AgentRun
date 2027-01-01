//! The records of background work: a fill's job and outcome, the ranges a hot fill brought in,
//! a flatten's job and outcome. Each crosses the remote channel as its JSON bytes.

use std::path::PathBuf;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ArtifactId, CopyId, TenantId};
use serde::{Deserialize, Serialize};

use super::RecordVersion;
use super::backing::{Grant, LogicalExtent};

/// The most bytes of a job key.
pub const MAX_KEY_BYTES: usize = 256;

/// Checks a job's key: 1 to 256 printable ASCII bytes with no path separator.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_BYTES
        && key.bytes().all(|b| (0x21..=0x7e).contains(&b) && b != b'/')
        && key != "."
        && key != ".."
}

/// What a fill fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Memory,
    Rootfs,
    #[serde(other)]
    Unknown,
}

/// One object of a fill: whole, or only `extents` of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobObject {
    /// The digest a holder of the object is found by.
    pub source: String,
    /// Its content's digest, or the name its writer gave it.
    #[serde(with = "super::object_name")]
    pub name: ObjectName,
    pub copy: CopyId,
    pub size: u64,
    /// Empty: the whole object.
    #[serde(default)]
    pub extents: Vec<LogicalExtent>,
}

/// A hot fill's chain: blocks of a disk chain's read record, or the pages a restore of a memory
/// chain plays back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotJob {
    Disk {
        source: String,
        manifest: String,
        grants: Vec<Grant>,
        #[serde(default)]
        hint: Vec<LogicalExtent>,
        cap_bytes: u64,
    },
    Memory {
        source: String,
        manifest: String,
        grants: Vec<Grant>,
        cap_bytes: u64,
    },
}

/// A fill's job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HydrationJob {
    #[serde(default)]
    pub version: RecordVersion,
    pub key: String,
    pub kind: JobKind,
    pub tenant_id: TenantId,
    /// The checkpoint the job fills for, where one alone is: the peers its reads find are those
    /// that bind it to the objects' source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<ArtifactId>,
    pub objects: Vec<JobObject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hot: Option<HotJob>,
}

/// What became of one object of a fill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fate", rename_all = "snake_case")]
pub enum Fate {
    /// The fill brought it in whole.
    Filled,
    /// The store held it whole already.
    Held,
    /// Its extents are in the sparse cache.
    Warmed {
        fetched_bytes: u64,
    },
    /// Another job's fill holds it.
    Busy,
    Failed {
        reason: String,
    },
}

/// One object's fate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectFate {
    #[serde(with = "super::object_name")]
    pub name: ObjectName,
    #[serde(flatten)]
    pub fate: Fate,
}

/// A range a hot fill brought into the sparse cache; also what `Forget` withdraws.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotRange {
    pub kind: JobKind,
    pub source: String,
    #[serde(with = "super::object_name")]
    pub name: ObjectName,
    pub size: u64,
    pub extents: Vec<LogicalExtent>,
}

/// What a hot fill came to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotOutcome {
    pub ranges: Vec<HotRange>,
    pub held_bytes: u64,
    pub fetched_bytes: u64,
    /// The bytes of the job's plan that its cap left out.
    #[serde(default)]
    pub cut_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

/// What a fill came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HydratorOutcome {
    #[serde(default)]
    pub version: RecordVersion,
    pub objects: Vec<ObjectFate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hot: Option<HotOutcome>,
}

/// The ranges `Forget` withdraws.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetRanges {
    #[serde(default)]
    pub version: RecordVersion,
    pub ranges: Vec<HotRange>,
}

/// A flatten that places later generations onto an existing file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Onto {
    /// The generations to place, counted from the chain's base.
    pub generations: Vec<u32>,
}

/// A flatten into an empty layer the node made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntoLayer {
    pub payload: PathBuf,
    pub chain: String,
    /// The layer is filled in steps, each placing the generations `onto` names: none fills it
    /// and seals it at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<LayerSteps>,
}

/// A layer filled in steps. Each step but the last leaves the layer unsealed, its map written
/// whole, and the next loads that map; the last seals it as the part from `first` to its own last
/// generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerSteps {
    /// The part's first generation: the first the first step placed.
    pub first: u32,
    /// This step is the last, and seals the layer.
    pub seal: bool,
}

/// A flatten's job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlattenJob {
    #[serde(default)]
    pub version: RecordVersion,
    pub key: String,
    /// The frozen memory chain document, as its canonical text.
    pub manifest: String,
    pub source: String,
    pub tenant_id: TenantId,
    pub grants: Vec<Grant>,
    /// The only directories read.
    pub roots: Vec<PathBuf>,
    /// The node's sparse cache is read too, for the objects that no root holds whole.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chunks: bool,
    pub output: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onto: Option<Onto>,
    #[serde(default)]
    pub keep_writable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<IntoLayer>,
}

/// How a flatten ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum FlattenEnd {
    Flattened {
        image_bytes: u64,
        data_pages: u64,
        zero_pages: u64,
        written_bytes: u64,
        verified_bytes: u64,
    },
    Failed {
        reason: String,
        /// False for a digest failure.
        retryable: bool,
        out_of_space: bool,
    },
    Cancelled,
}

/// A flatten's outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlattenOutcome {
    #[serde(default)]
    pub version: RecordVersion,
    pub key: String,
    #[serde(flatten)]
    pub end: FlattenEnd,
}

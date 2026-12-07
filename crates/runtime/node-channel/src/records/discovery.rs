//! The discovery records the remote process states for the control process, as node-local files
//! under its run directory, each written whole and renamed: its provider inventory (the manifests
//! it holds any object of complete, the publication roots and chain documents it holds, the
//! manifest each held root binds its artifact to, and its room to serve) and its interests (the
//! digests it reads without a hint). The control process carries the inventory in its facts and posts the
//! interests to its cell.

use std::collections::BTreeMap;

use agentrun_identity::{ArtifactId, ObjectDigest, TenantId};
use serde::{Deserialize, Serialize};

/// The file of the provider inventory.
pub const INVENTORY_RECORD: &str = "remote.provider-inventory.json";

/// The file of the interests.
pub const INTERESTS_RECORD: &str = "remote.range-interests.json";

/// The most digests an inventory lists.
pub const MAX_INVENTORY_MANIFESTS: usize = 1_024;

/// The longest an inventory is valid after it is sampled.
pub const MAX_INVENTORY_VALID_SECS: u32 = 120;

/// The most interests the record lists.
pub const MAX_INTERESTS: usize = 64;

/// What the remote process holds for its peers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInventoryRecord {
    /// The process's incarnation: its start time, in Unix milliseconds.
    pub generation: u64,
    /// Raised by one at each statement of this incarnation.
    pub sequence: u64,
    /// The manifests it holds any object of complete, in order; at most 1,024.
    pub manifests: Vec<ObjectDigest>,
    /// More manifests, roots or documents are held than the lists name.
    pub truncated: bool,
    /// The publication roots it holds, in order; at most 1,024.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roots: Vec<ObjectDigest>,
    /// The chain documents it holds, in order; at most 1,024.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<ObjectDigest>,
    /// The manifest each held root binds its artifact to, by artifact; at most 1,024.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<ArtifactId, ObjectDigest>,
    /// The peer reads it admits now.
    pub read_permits: u32,
    /// The buffer bytes its peer reads may take now.
    pub buffer_bytes: u64,
    /// The node drains: it serves no new reader.
    pub draining: bool,
    /// When the inventory was sampled, in Unix milliseconds.
    pub sampled_at_ms: i64,
    /// How long it is valid from then, at most 120 s.
    pub valid_for_secs: u32,
}

/// A digest read without a hint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interest {
    /// The manifest, publication root or chain document the read finds holders by.
    pub digest: ObjectDigest,
    /// The digest is a publication root's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub publication_root: bool,
    /// The digest is a canonical chain document's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blob_document: bool,
    /// The object the read asked for.
    pub blob: String,
    /// The tenant the read is for, where known.
    pub tenant: Option<TenantId>,
    /// The artifact the read is for, where known; never a document's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<ArtifactId>,
}

/// The interests, oldest first; at most 64.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterestsRecord {
    pub interests: Vec<Interest>,
}

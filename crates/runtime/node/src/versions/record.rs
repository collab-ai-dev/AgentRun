//! The record of one disk version, as its store holds it: one small JSON file.

use std::collections::BTreeMap;

use agentrun_chains::versions::VersionSource;
use agentrun_identity::DiskVersionId;
use serde::{Deserialize, Serialize};

use super::error::{RecordSnafu, Result};

/// A disk that a version can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Disk {
    /// The root disk.
    Root,
    /// The data disk.
    Data,
}

impl Disk {
    /// Both, the root first: the order of every pass over the disks of a store.
    pub const ALL: [Disk; 2] = [Disk::Root, Disk::Data];

    /// Its name in the store's file names.
    pub const fn name(self) -> &'static str {
        match self {
            Disk::Root => "root",
            Disk::Data => "data",
        }
    }

    /// The name the store keeps its base by.
    pub fn base_name(self) -> String {
        format!("{}.base", self.name())
    }
}

/// One disk of a version: the file that heads its chain, and the disk's size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutRecord {
    /// The head's file name in the store.
    pub head: String,
    /// The disk's size.
    pub size_bytes: u64,
}

/// One layer of a durable version's chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableLayer {
    /// Its fold level.
    pub level: u8,
    /// Which blocks it owns, by the name of its block set; absent where this node did not
    /// encode it and cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<String>,
}

/// The chain of a durable version at the origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableChain {
    /// The name of its document.
    pub document: String,
    /// Its layers, the oldest first; none where only the document is known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<DurableLayer>,
}

impl DurableChain {
    /// The names of the files that a store keeps of it: its document, and the block set of each
    /// layer that has one.
    pub fn files(&self) -> Vec<String> {
        let sets = self.layers.iter().filter_map(|layer| layer.blocks.as_ref());
        std::iter::once(document_name(&self.document))
            .chain(sets.map(|blocks| blocks_name(blocks)))
            .collect()
    }
}

/// The file name of the document `document`, a digest, in a store.
pub fn document_name(document: &str) -> String {
    format!("{document}{DOCUMENT_SUFFIX}")
}

/// The file name of the block set `blocks`, a digest, in a store.
pub fn blocks_name(blocks: &str) -> String {
    format!("{blocks}.blocks")
}

/// What the name of a chain document ends with in a store.
pub const DOCUMENT_SUFFIX: &str = ".document";

/// Where a version is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase", deny_unknown_fields)]
pub enum Durability {
    /// On this node alone.
    Local {},
    /// On its way to the origin.
    Uploading {},
    /// At the origin.
    Durable {
        /// What the origin holds of it.
        chain: DurableChain,
    },
}

impl Durability {
    /// On this node alone.
    pub const LOCAL: Durability = Durability::Local {};
    /// On its way to the origin.
    pub const UPLOADING: Durability = Durability::Uploading {};
}

/// Why a version that was to be durable is local.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadRefused {
    /// The tenant's quota at the origin has no room for it.
    OverQuota,
    /// The upload failed for good.
    Failed,
}

/// The record of one version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionRecord {
    /// Its ID.
    pub id: DiskVersionId,
    /// Its place in the list, never used twice in the life of its sandbox.
    pub sequence: u64,
    /// For each disk it has: the head of its chain and the disk's size.
    pub cuts: BTreeMap<Disk, CutRecord>,
    /// Who asked for it: decides which rules count it.
    pub source: VersionSource,
    /// When it was taken: never before the version under it, whatever the clock did.
    pub taken_at_ms: u64,
    /// The tenant's labels, which hold nothing.
    pub labels: BTreeMap<String, String>,
    /// Whether the tenant marked it to keep, which holds.
    pub keep: bool,
    /// Where it is kept.
    pub durability: Durability,
    /// When it ends; absent where nothing ends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    /// Why it is local though it was to be durable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_refused: Option<UploadRefused>,
    /// How often a call changed it. Two answers about it may arrive elsewhere in either order.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub amendments: u64,
}

pub(crate) fn is_zero(count: &u64) -> bool {
    *count == 0
}

impl VersionRecord {
    /// Its bytes as the store holds them.
    pub fn encode(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(|error| {
            RecordSnafu {
                file: agentrun_chains::versions::record_name(self.sequence),
                reason: error.to_string(),
            }
            .build()
        })
    }

    /// The record that the file `file` holds. A field nobody knows is refused: a record that
    /// cannot be read fails the open of its store, and nobody guesses what a version was.
    pub fn decode(file: &str, bytes: &[u8]) -> Result<Self> {
        serde_json::from_slice(bytes).map_err(|error| {
            RecordSnafu {
                file,
                reason: error.to_string(),
            }
            .build()
        })
    }

    /// Whether it is on its way to the origin.
    pub fn uploading(&self) -> bool {
        matches!(self.durability, Durability::Uploading {})
    }
}

#[cfg(test)]
#[path = "record.test.rs"]
mod tests;

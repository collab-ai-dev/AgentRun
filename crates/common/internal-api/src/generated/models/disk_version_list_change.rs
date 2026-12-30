// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// DiskVersionListChange : What changed of the disk versions of one sandbox.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionListChange {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    /// The digest of the list that the store was told before. Absent: `versions` is the whole list, or its first part.
    #[serde(rename = "base", skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// The digest of the list after this change.
    #[serde(rename = "digest")]
    pub digest: String,
    /// The size of the disks that keep versions.
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    /// What the versions take on the node.
    #[serde(rename = "held_bytes")]
    pub held_bytes: u64,
    /// Nothing is left of the store: the sandbox ended. Its versions that are not durable end with it.
    #[serde(rename = "gone", skip_serializing_if = "Option::is_none")]
    pub gone: Option<bool>,
    /// Taken or changed since.
    #[serde(rename = "versions", skip_serializing_if = "Option::is_none")]
    pub versions: Option<Vec<models::DiskVersion>>,
    /// Ended by a delete or by their end time. None is durable, since the record of a durable one says when it ended.
    #[serde(rename = "ended", skip_serializing_if = "Option::is_none")]
    pub ended: Option<Vec<models::EndedDiskVersion>>,
    /// Dropped by a rule. Only versions that the store was told of.
    #[serde(rename = "dropped", skip_serializing_if = "Option::is_none")]
    pub dropped: Option<Vec<String>>,
}

impl DiskVersionListChange {
    /// What changed of the disk versions of one sandbox.
    pub fn new(
        sandbox_id: String,
        digest: String,
        size_bytes: u64,
        held_bytes: u64,
    ) -> DiskVersionListChange {
        DiskVersionListChange {
            sandbox_id,
            base: None,
            digest,
            size_bytes,
            held_bytes,
            gone: None,
            versions: None,
            ended: None,
            dropped: None,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionUsage : What the disk versions of one sandbox take on its node. An estimate, and never less than before.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionUsage {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "held_bytes")]
    pub held_bytes: u64,
    #[serde(rename = "held_mib_seconds")]
    pub held_mib_seconds: u64,
    #[serde(rename = "dropped_versions")]
    pub dropped_versions: u64,
    #[serde(rename = "ended_at_ms", skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
}

impl DiskVersionUsage {
    /// What the disk versions of one sandbox take on its node. An estimate, and never less than before.
    pub fn new(
        sandbox_id: String,
        size_bytes: u64,
        held_bytes: u64,
        held_mib_seconds: u64,
        dropped_versions: u64,
    ) -> DiskVersionUsage {
        DiskVersionUsage {
            sandbox_id,
            size_bytes,
            held_bytes,
            held_mib_seconds,
            dropped_versions,
            ended_at_ms: None,
        }
    }
}

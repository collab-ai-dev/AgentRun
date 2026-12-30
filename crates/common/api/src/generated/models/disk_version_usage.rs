// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionUsage : What the disk versions of one sandbox take on its node.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiskVersionUsage {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    /// The sizes of the disks that keep versions, together.
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    /// What the versions hold as measured last; 0 once the sandbox ended.
    #[serde(rename = "held_bytes")]
    pub held_bytes: u64,
    /// The held MiB times the seconds that they were held, since the first version.
    #[serde(rename = "held_mib_seconds")]
    pub held_mib_seconds: u64,
    /// How many versions the rules dropped.
    #[serde(rename = "dropped_versions")]
    pub dropped_versions: u64,
    /// When the sandbox ended; absent while it is there.
    #[serde(rename = "ended_at_ms", skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
}

impl DiskVersionUsage {
    /// What the disk versions of one sandbox take on its node.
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

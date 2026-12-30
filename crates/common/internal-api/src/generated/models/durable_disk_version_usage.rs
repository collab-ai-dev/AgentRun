// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DurableDiskVersionUsage : What the durable versions of a tenant take at the origin, an object that several share counted once, and the bounds of its policy.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableDiskVersionUsage {
    #[serde(rename = "versions")]
    pub versions: u64,
    #[serde(rename = "stored_bytes")]
    pub stored_bytes: u64,
    #[serde(rename = "versions_max")]
    pub versions_max: u64,
    #[serde(rename = "bytes_max")]
    pub bytes_max: u64,
}

impl DurableDiskVersionUsage {
    /// What the durable versions of a tenant take at the origin, an object that several share counted once, and the bounds of its policy.
    pub fn new(
        versions: u64,
        stored_bytes: u64,
        versions_max: u64,
        bytes_max: u64,
    ) -> DurableDiskVersionUsage {
        DurableDiskVersionUsage {
            versions,
            stored_bytes,
            versions_max,
            bytes_max,
        }
    }
}

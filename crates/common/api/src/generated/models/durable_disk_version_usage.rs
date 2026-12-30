// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DurableDiskVersionUsage : What all the tenant's durable disk versions take, a part that several share counted once, and what its policy allows.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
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
    /// What all the tenant's durable disk versions take, a part that several share counted once, and what its policy allows.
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

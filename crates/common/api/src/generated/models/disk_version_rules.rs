// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionRules : Which disk versions stay. A version stays while `keep_last_count` or `keep_last_secs` holds it, or it is marked `keep`; with neither rule every version stays until the space is needed. Over `max_bytes` the oldest versions that nothing holds go first.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRules {
    /// The newest this many versions stay.
    #[serde(rename = "keep_last_count", skip_serializing_if = "Option::is_none")]
    pub keep_last_count: Option<u64>,
    /// Versions younger than this stay.
    #[serde(rename = "keep_last_secs", skip_serializing_if = "Option::is_none")]
    pub keep_last_secs: Option<u64>,
    /// The space of the versions. Absent: the size of the disks that keep versions. It is charged to the sandbox beside its disks.
    #[serde(rename = "max_bytes", skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

impl DiskVersionRules {
    /// Which disk versions stay. A version stays while `keep_last_count` or `keep_last_secs` holds it, or it is marked `keep`; with neither rule every version stays until the space is needed. Over `max_bytes` the oldest versions that nothing holds go first.
    pub fn new() -> DiskVersionRules {
        DiskVersionRules {
            keep_last_count: None,
            keep_last_secs: None,
            max_bytes: None,
        }
    }
}

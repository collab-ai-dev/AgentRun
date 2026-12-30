// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionRecordAlone : What the tenant asked for, where no node holds the version or the node is silent. The store counts the time by its own clock.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRecordAlone {
    #[serde(rename = "expires_after_secs", skip_serializing_if = "Option::is_none")]
    pub expires_after_secs: Option<u64>,
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "keep", skip_serializing_if = "Option::is_none")]
    pub keep: Option<bool>,
    /// Refuse an earlier end time: the node may still hold the version and would keep it past that.
    #[serde(rename = "only_later")]
    pub only_later: bool,
}

impl DiskVersionRecordAlone {
    /// What the tenant asked for, where no node holds the version or the node is silent. The store counts the time by its own clock.
    pub fn new(only_later: bool) -> DiskVersionRecordAlone {
        DiskVersionRecordAlone {
            expires_after_secs: None,
            labels: None,
            keep: None,
            only_later,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRules {
    #[serde(rename = "keep_last_count", skip_serializing_if = "Option::is_none")]
    pub keep_last_count: Option<u64>,
    #[serde(rename = "keep_last_secs", skip_serializing_if = "Option::is_none")]
    pub keep_last_secs: Option<u64>,
    #[serde(rename = "max_bytes", skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

impl DiskVersionRules {
    pub fn new() -> DiskVersionRules {
        DiskVersionRules {
            keep_last_count: None,
            keep_last_secs: None,
            max_bytes: None,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionAmend {
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "keep", skip_serializing_if = "Option::is_none")]
    pub keep: Option<bool>,
    #[serde(rename = "durable", skip_serializing_if = "Option::is_none")]
    pub durable: Option<bool>,
    #[serde(rename = "expires_after_secs", skip_serializing_if = "Option::is_none")]
    pub expires_after_secs: Option<u64>,
}

impl DiskVersionAmend {
    pub fn new() -> DiskVersionAmend {
        DiskVersionAmend {
            labels: None,
            keep: None,
            durable: None,
            expires_after_secs: None,
        }
    }
}

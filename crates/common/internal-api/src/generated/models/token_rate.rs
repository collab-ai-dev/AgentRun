// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenRate {
    #[serde(rename = "bytes_per_sec", skip_serializing_if = "Option::is_none")]
    pub bytes_per_sec: Option<u64>,
    #[serde(rename = "operations_per_sec", skip_serializing_if = "Option::is_none")]
    pub operations_per_sec: Option<u64>,
    #[serde(rename = "burst_secs")]
    pub burst_secs: u32,
}

impl TokenRate {
    pub fn new(burst_secs: u32) -> TokenRate {
        TokenRate {
            bytes_per_sec: None,
            operations_per_sec: None,
            burst_secs,
        }
    }
}

// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateRequest {
    #[serde(rename = "bytes_per_sec", skip_serializing_if = "Option::is_none")]
    pub bytes_per_sec: Option<u64>,
    #[serde(rename = "operations_per_sec", skip_serializing_if = "Option::is_none")]
    pub operations_per_sec: Option<u64>,
}

impl RateRequest {
    pub fn new() -> RateRequest {
        RateRequest {
            bytes_per_sec: None,
            operations_per_sec: None,
        }
    }
}

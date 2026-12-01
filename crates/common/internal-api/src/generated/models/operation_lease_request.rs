// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationLeaseRequest {
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "ttl_secs")]
    pub ttl_secs: u64,
}

impl OperationLeaseRequest {
    pub fn new(holder: String, ttl_secs: u64) -> OperationLeaseRequest {
        OperationLeaseRequest { holder, ttl_secs }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorPruneRequest {
    #[serde(rename = "retention_secs")]
    pub retention_secs: u64,
    #[serde(rename = "limit")]
    pub limit: u32,
}

impl AnchorPruneRequest {
    pub fn new(retention_secs: u64, limit: u32) -> AnchorPruneRequest {
        AnchorPruneRequest {
            retention_secs,
            limit,
        }
    }
}

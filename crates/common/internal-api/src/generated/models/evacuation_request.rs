// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvacuationRequest {
    #[serde(rename = "node_id")]
    pub node_id: String,
    #[serde(rename = "deadline_secs")]
    pub deadline_secs: u64,
}

impl EvacuationRequest {
    pub fn new(node_id: String, deadline_secs: u64) -> EvacuationRequest {
        EvacuationRequest {
            node_id,
            deadline_secs,
        }
    }
}

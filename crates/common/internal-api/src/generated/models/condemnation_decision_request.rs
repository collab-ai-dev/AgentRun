// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondemnationDecisionRequest {
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "acknowledged")]
    pub acknowledged: Vec<models::NodeInstanceKey>,
    #[serde(rename = "claimed")]
    pub claimed: Vec<String>,
}

impl CondemnationDecisionRequest {
    pub fn new(
        holder: String,
        fence: u64,
        acknowledged: Vec<models::NodeInstanceKey>,
        claimed: Vec<String>,
    ) -> CondemnationDecisionRequest {
        CondemnationDecisionRequest {
            holder,
            fence,
            acknowledged,
            claimed,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeTakeResponse {
    #[serde(rename = "outcome")]
    pub outcome: models::NodeTakeOutcome,
    #[serde(rename = "sandbox", deserialize_with = "Option::deserialize")]
    pub sandbox: Option<models::NodeSandboxRecord>,
    #[serde(rename = "stock", skip_serializing_if = "Option::is_none")]
    pub stock: Option<models::NodeTakeLostStock>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::InternalError>,
}

impl NodeTakeResponse {
    pub fn new(
        outcome: models::NodeTakeOutcome,
        sandbox: Option<models::NodeSandboxRecord>,
        error: Option<models::InternalError>,
    ) -> NodeTakeResponse {
        NodeTakeResponse {
            outcome,
            sandbox,
            stock: None,
            error,
        }
    }
}

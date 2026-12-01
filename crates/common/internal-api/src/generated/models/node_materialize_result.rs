// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeMaterializeResult {
    #[serde(rename = "outcome")]
    pub outcome: models::NodeMaterializeOutcome,
    #[serde(rename = "slot")]
    pub slot: u32,
    #[serde(rename = "sandbox", deserialize_with = "Option::deserialize")]
    pub sandbox: Option<models::NodeSandboxRecord>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::InternalError>,
}

impl NodeMaterializeResult {
    pub fn new(
        outcome: models::NodeMaterializeOutcome,
        slot: u32,
        sandbox: Option<models::NodeSandboxRecord>,
        error: Option<models::InternalError>,
    ) -> NodeMaterializeResult {
        NodeMaterializeResult {
            outcome,
            slot,
            sandbox,
            error,
        }
    }
}

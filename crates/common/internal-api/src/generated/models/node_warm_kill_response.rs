// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWarmKillResponse {
    #[serde(rename = "outcome")]
    pub outcome: models::NodeWarmKillOutcome,
    #[serde(rename = "sandbox", deserialize_with = "Option::deserialize")]
    pub sandbox: Option<models::NodeSandboxRecord>,
}

impl NodeWarmKillResponse {
    pub fn new(
        outcome: models::NodeWarmKillOutcome,
        sandbox: Option<models::NodeSandboxRecord>,
    ) -> NodeWarmKillResponse {
        NodeWarmKillResponse { outcome, sandbox }
    }
}

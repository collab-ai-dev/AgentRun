// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCancelCreateAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::NodeCancelCreateOutcome,
    #[serde(rename = "sandbox", deserialize_with = "Option::deserialize")]
    pub sandbox: Option<models::NodeSandboxRecord>,
}

impl NodeCancelCreateAnswer {
    pub fn new(
        outcome: models::NodeCancelCreateOutcome,
        sandbox: Option<models::NodeSandboxRecord>,
    ) -> NodeCancelCreateAnswer {
        NodeCancelCreateAnswer { outcome, sandbox }
    }
}

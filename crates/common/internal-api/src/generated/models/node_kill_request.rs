// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeKillRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "run", deserialize_with = "Option::deserialize")]
    pub run: Option<models::NodeRunFence>,
}

impl NodeKillRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        run: Option<models::NodeRunFence>,
    ) -> NodeKillRequest {
        NodeKillRequest { mutation, run }
    }
}

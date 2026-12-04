// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeUpdateEnvironmentRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "expected_instance")]
    pub expected_instance: models::NodeInstanceKey,
    #[serde(rename = "run")]
    pub run: models::NodeRunFence,
    #[serde(rename = "update")]
    pub update: models::UpdateEnvironmentRequest,
}

impl NodeUpdateEnvironmentRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        expected_instance: models::NodeInstanceKey,
        run: models::NodeRunFence,
        update: models::UpdateEnvironmentRequest,
    ) -> NodeUpdateEnvironmentRequest {
        NodeUpdateEnvironmentRequest {
            mutation,
            expected_instance,
            run,
            update,
        }
    }
}

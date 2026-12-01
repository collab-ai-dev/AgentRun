// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeUpdateNetworkPolicyRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "expected_instance")]
    pub expected_instance: models::NodeInstanceKey,
    #[serde(rename = "run")]
    pub run: models::NodeRunFence,
    #[serde(rename = "expected_revision")]
    pub expected_revision: u64,
    #[serde(rename = "network")]
    pub network: models::NodeNetworkInput,
    #[serde(rename = "budget_ms")]
    pub budget_ms: u32,
}

impl NodeUpdateNetworkPolicyRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        expected_instance: models::NodeInstanceKey,
        run: models::NodeRunFence,
        expected_revision: u64,
        network: models::NodeNetworkInput,
        budget_ms: u32,
    ) -> NodeUpdateNetworkPolicyRequest {
        NodeUpdateNetworkPolicyRequest {
            mutation,
            expected_instance,
            run,
            expected_revision,
            network,
            budget_ms,
        }
    }
}

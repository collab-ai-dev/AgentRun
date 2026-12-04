// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// UpdateNetworkPolicyRequest : Change the policy selection live. The DNS servers never change on a live update.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateNetworkPolicyRequest {
    #[serde(rename = "expected_revision")]
    pub expected_revision: u64,
    #[serde(rename = "policy")]
    pub policy: models::NetworkPolicySelection,
}

impl UpdateNetworkPolicyRequest {
    /// Change the policy selection live. The DNS servers never change on a live update.
    pub fn new(
        expected_revision: u64,
        policy: models::NetworkPolicySelection,
    ) -> UpdateNetworkPolicyRequest {
        UpdateNetworkPolicyRequest {
            expected_revision,
            policy,
        }
    }
}

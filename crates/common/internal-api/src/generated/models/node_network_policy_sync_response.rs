// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNetworkPolicySyncResponse {
    #[serde(rename = "catalog")]
    pub catalog: models::NetworkPolicySyncResponse,
    /// Never moves backwards.
    #[serde(rename = "mandatory_epoch")]
    pub mandatory_epoch: u64,
    #[serde(rename = "revoked")]
    pub revoked: bool,
    #[serde(rename = "ceiling", skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<models::NetworkPolicyPin>,
}

impl NodeNetworkPolicySyncResponse {
    pub fn new(
        catalog: models::NetworkPolicySyncResponse,
        mandatory_epoch: u64,
        revoked: bool,
    ) -> NodeNetworkPolicySyncResponse {
        NodeNetworkPolicySyncResponse {
            catalog,
            mandatory_epoch,
            revoked,
            ceiling: None,
        }
    }
}

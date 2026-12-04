// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNetworkPolicyPrepareRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "required")]
    pub required: Vec<models::NetworkPolicyReference>,
}

impl NodeNetworkPolicyPrepareRequest {
    pub fn new(
        tenant_id: String,
        required: Vec<models::NetworkPolicyReference>,
    ) -> NodeNetworkPolicyPrepareRequest {
        NodeNetworkPolicyPrepareRequest {
            tenant_id,
            required,
        }
    }
}

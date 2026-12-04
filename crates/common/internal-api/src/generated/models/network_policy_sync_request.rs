// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicySyncRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "cursor", skip_serializing_if = "Option::is_none")]
    pub cursor: Option<models::NetworkPolicyCursor>,
    #[serde(rename = "limit")]
    pub limit: u64,
    #[serde(rename = "required")]
    pub required: Vec<models::NetworkPolicyReference>,
}

impl NetworkPolicySyncRequest {
    pub fn new(
        tenant_id: String,
        limit: u64,
        required: Vec<models::NetworkPolicyReference>,
    ) -> NetworkPolicySyncRequest {
        NetworkPolicySyncRequest {
            tenant_id,
            cursor: None,
            limit,
            required,
        }
    }
}

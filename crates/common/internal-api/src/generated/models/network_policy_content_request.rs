// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyContentRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "digest")]
    pub digest: String,
}

impl NetworkPolicyContentRequest {
    pub fn new(tenant_id: String, digest: String) -> NetworkPolicyContentRequest {
        NetworkPolicyContentRequest { tenant_id, digest }
    }
}

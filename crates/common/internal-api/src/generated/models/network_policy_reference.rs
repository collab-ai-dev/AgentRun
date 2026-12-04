// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyReference {
    #[serde(rename = "policy_id")]
    pub policy_id: String,
    #[serde(rename = "version")]
    pub version: String,
}

impl NetworkPolicyReference {
    pub fn new(policy_id: String, version: String) -> NetworkPolicyReference {
        NetworkPolicyReference { policy_id, version }
    }
}

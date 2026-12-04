// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyPortRange {
    #[serde(rename = "first")]
    pub first: u32,
    #[serde(rename = "last")]
    pub last: u32,
}

impl NetworkPolicyPortRange {
    pub fn new(first: u32, last: u32) -> NetworkPolicyPortRange {
        NetworkPolicyPortRange { first, last }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyMissing {
    #[serde(rename = "reference")]
    pub reference: models::NetworkPolicyReference,
    #[serde(rename = "reason")]
    pub reason: models::NetworkPolicyMissingReason,
}

impl NetworkPolicyMissing {
    pub fn new(
        reference: models::NetworkPolicyReference,
        reason: models::NetworkPolicyMissingReason,
    ) -> NetworkPolicyMissing {
        NetworkPolicyMissing { reference, reason }
    }
}

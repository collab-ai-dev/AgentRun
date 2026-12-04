// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkPolicyAllow : Rules must be present and nonempty only when mode is rules.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyAllow {
    #[serde(rename = "mode")]
    pub mode: models::NetworkPolicyAllowMode,
    #[serde(rename = "rules", skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<models::NetworkPolicyRule>>,
}

impl NetworkPolicyAllow {
    /// Rules must be present and nonempty only when mode is rules.
    pub fn new(mode: models::NetworkPolicyAllowMode) -> NetworkPolicyAllow {
        NetworkPolicyAllow { mode, rules: None }
    }
}

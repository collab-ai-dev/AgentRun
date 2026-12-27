// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxLimits {
    #[serde(rename = "disk", skip_serializing_if = "Option::is_none")]
    pub disk: Option<models::TokenRate>,
    #[serde(rename = "egress", skip_serializing_if = "Option::is_none")]
    pub egress: Option<models::TokenRate>,
    #[serde(rename = "flows", skip_serializing_if = "Option::is_none")]
    pub flows: Option<models::FlowLimits>,
}

impl SandboxLimits {
    pub fn new() -> SandboxLimits {
        SandboxLimits {
            disk: None,
            egress: None,
            flows: None,
        }
    }
}

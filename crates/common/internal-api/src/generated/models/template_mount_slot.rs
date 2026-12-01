// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateMountSlot {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "guest_path", skip_serializing_if = "Option::is_none")]
    pub guest_path: Option<String>,
    #[serde(rename = "provider")]
    pub provider: String,
    #[serde(rename = "volume", skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    #[serde(rename = "access")]
    pub access: models::SandboxMountAccess,
    #[serde(rename = "required", skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

impl TemplateMountSlot {
    pub fn new(
        name: String,
        provider: String,
        access: models::SandboxMountAccess,
    ) -> TemplateMountSlot {
        TemplateMountSlot {
            name,
            guest_path: None,
            provider,
            volume: None,
            access,
            required: None,
        }
    }
}

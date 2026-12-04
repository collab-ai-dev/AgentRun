// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateHook {
    #[serde(rename = "action")]
    pub action: models::TemplateHookAction,
    #[serde(rename = "mode")]
    pub mode: models::TemplateHookMode,
    #[serde(rename = "on_failure")]
    pub on_failure: models::TemplateHookFailure,
    #[serde(rename = "timeout_ms")]
    pub timeout_ms: u32,
    #[serde(rename = "on_expiry_abort", skip_serializing_if = "Option::is_none")]
    pub on_expiry_abort: Option<models::TemplateExpiryHookAbort>,
}

impl TemplateHook {
    pub fn new(
        action: models::TemplateHookAction,
        mode: models::TemplateHookMode,
        on_failure: models::TemplateHookFailure,
        timeout_ms: u32,
    ) -> TemplateHook {
        TemplateHook {
            action,
            mode,
            on_failure,
            timeout_ms,
            on_expiry_abort: None,
        }
    }
}

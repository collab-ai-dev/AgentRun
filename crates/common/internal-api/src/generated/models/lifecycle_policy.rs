// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecyclePolicy {
    #[serde(rename = "ttl_secs", skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
    #[serde(rename = "on_expiry", skip_serializing_if = "Option::is_none")]
    pub on_expiry: Option<models::ExpiryAction>,
    #[serde(rename = "auto_resume", skip_serializing_if = "Option::is_none")]
    pub auto_resume: Option<bool>,
    #[serde(rename = "expiry_pause_kind", skip_serializing_if = "Option::is_none")]
    pub expiry_pause_kind: Option<models::PauseKind>,
    #[serde(rename = "idle_timeout_secs", skip_serializing_if = "Option::is_none")]
    pub idle_timeout_secs: Option<u64>,
}

impl LifecyclePolicy {
    pub fn new() -> LifecyclePolicy {
        LifecyclePolicy {
            ttl_secs: None,
            on_expiry: None,
            auto_resume: None,
            expiry_pause_kind: None,
            idle_timeout_secs: None,
        }
    }
}

// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// LifecycleRequest : A lifecycle input; absent fields take the deployment's default at acceptance.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleRequest {
    #[serde(rename = "ttl_secs", skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
    #[serde(rename = "on_expiry", skip_serializing_if = "Option::is_none")]
    pub on_expiry: Option<models::ExpiryAction>,
    #[serde(rename = "expiry_pause_kind", skip_serializing_if = "Option::is_none")]
    pub expiry_pause_kind: Option<models::PauseKind>,
    #[serde(rename = "auto_resume", skip_serializing_if = "Option::is_none")]
    pub auto_resume: Option<bool>,
    #[serde(rename = "idle_timeout_secs", skip_serializing_if = "Option::is_none")]
    pub idle_timeout_secs: Option<u64>,
}

impl LifecycleRequest {
    /// A lifecycle input; absent fields take the deployment's default at acceptance.
    pub fn new() -> LifecycleRequest {
        LifecycleRequest {
            ttl_secs: None,
            on_expiry: None,
            expiry_pause_kind: None,
            auto_resume: None,
            idle_timeout_secs: None,
        }
    }
}

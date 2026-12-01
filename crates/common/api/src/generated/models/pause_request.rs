// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PauseRequest {
    #[serde(rename = "kind", skip_serializing_if = "Option::is_none")]
    pub kind: Option<models::PauseKind>,
    #[serde(rename = "retention", skip_serializing_if = "Option::is_none")]
    pub retention: Option<models::PauseRetention>,
    /// A local pause the node archives this many seconds after the seal. Needs the tenant's archive target and no `retention`.
    #[serde(rename = "archive_after_secs", skip_serializing_if = "Option::is_none")]
    pub archive_after_secs: Option<u64>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    /// The `before_checkpoint` hook's bound.
    #[serde(rename = "hook_timeout_ms", skip_serializing_if = "Option::is_none")]
    pub hook_timeout_ms: Option<u64>,
    #[serde(rename = "drop_page_cache", skip_serializing_if = "Option::is_none")]
    pub drop_page_cache: Option<bool>,
}

impl PauseRequest {
    pub fn new() -> PauseRequest {
        PauseRequest {
            kind: None,
            retention: None,
            archive_after_secs: None,
            memory_compression: None,
            hook_timeout_ms: None,
            drop_page_cache: None,
        }
    }
}

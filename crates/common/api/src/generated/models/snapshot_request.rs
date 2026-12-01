// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotRequest {
    /// Store the checkpoint durably. A standalone node refuses true; a cell defaults to true and refuses false.
    #[serde(rename = "publish", skip_serializing_if = "Option::is_none")]
    pub publish: Option<bool>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    #[serde(rename = "hook_timeout_ms", skip_serializing_if = "Option::is_none")]
    pub hook_timeout_ms: Option<u64>,
    #[serde(rename = "drop_page_cache", skip_serializing_if = "Option::is_none")]
    pub drop_page_cache: Option<bool>,
}

impl SnapshotRequest {
    pub fn new() -> SnapshotRequest {
        SnapshotRequest {
            publish: None,
            memory_compression: None,
            hook_timeout_ms: None,
            drop_page_cache: None,
        }
    }
}

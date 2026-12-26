// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForkRequest {
    /// At most the tenant's `fork_max`.
    #[serde(rename = "count")]
    pub count: u32,
    /// At most 128 string labels, and 16,384 bytes of names and values.
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "publish", skip_serializing_if = "Option::is_none")]
    pub publish: Option<bool>,
    #[serde(rename = "spread", skip_serializing_if = "Option::is_none")]
    pub spread: Option<models::ForkSpread>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    #[serde(rename = "remote_memory", skip_serializing_if = "Option::is_none")]
    pub remote_memory: Option<Vec<models::RemoteMemoryBackend>>,
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<Vec<models::RootfsRealization>>,
    #[serde(rename = "hook_timeout_ms", skip_serializing_if = "Option::is_none")]
    pub hook_timeout_ms: Option<u64>,
    #[serde(rename = "drop_page_cache", skip_serializing_if = "Option::is_none")]
    pub drop_page_cache: Option<bool>,
}

impl ForkRequest {
    pub fn new(count: u32) -> ForkRequest {
        ForkRequest {
            count,
            labels: None,
            publish: None,
            spread: None,
            memory_compression: None,
            remote_memory: None,
            root: None,
            hook_timeout_ms: None,
            drop_page_cache: None,
        }
    }
}

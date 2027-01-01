// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePauseRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "kind")]
    pub kind: models::PauseKind,
    #[serde(rename = "retention")]
    pub retention: models::PauseRetention,
    #[serde(rename = "reuse", skip_serializing_if = "Option::is_none")]
    pub reuse: Option<models::SnapshotReuse>,
    #[serde(rename = "archive_after_secs", skip_serializing_if = "Option::is_none")]
    pub archive_after_secs: Option<u64>,
    /// `archive_after_secs` is the tenant's delay, which the caller did not ask for: a guest that no archive can hold rests on its node without it. One that the caller asked for is refused there.
    #[serde(rename = "tenant_delay", skip_serializing_if = "Option::is_none")]
    pub tenant_delay: Option<bool>,
    #[serde(rename = "archive_target", skip_serializing_if = "Option::is_none")]
    pub archive_target: Option<models::ArchiveTarget>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    #[serde(rename = "handoff", skip_serializing_if = "Option::is_none")]
    pub handoff: Option<models::HandoffPlan>,
    #[serde(rename = "hook_timeout_ms", skip_serializing_if = "Option::is_none")]
    pub hook_timeout_ms: Option<u32>,
    #[serde(rename = "drop_page_cache", skip_serializing_if = "Option::is_none")]
    pub drop_page_cache: Option<bool>,
}

impl NodePauseRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        kind: models::PauseKind,
        retention: models::PauseRetention,
    ) -> NodePauseRequest {
        NodePauseRequest {
            mutation,
            kind,
            retention,
            reuse: None,
            archive_after_secs: None,
            tenant_delay: None,
            archive_target: None,
            memory_compression: None,
            handoff: None,
            hook_timeout_ms: None,
            drop_page_cache: None,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalOperationChild {
    #[serde(rename = "slot")]
    pub slot: u32,
    #[serde(rename = "state")]
    pub state: models::OperationChildState,
    #[serde(rename = "sandbox_id", deserialize_with = "Option::deserialize")]
    pub sandbox_id: Option<String>,
    #[serde(rename = "node_operation_id", deserialize_with = "Option::deserialize")]
    pub node_operation_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "nodes")]
    pub nodes: Vec<models::NodeInstanceKey>,
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::InternalError>,
    #[serde(rename = "archive_target")]
    pub archive_target: models::ArchiveTarget,
    /// How long after a pause of its own the node archives the sandbox: 0 at once, absent never.
    #[serde(rename = "archive_after_secs", skip_serializing_if = "Option::is_none")]
    pub archive_after_secs: Option<u64>,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
}

impl InternalOperationChild {
    pub fn new(
        slot: u32,
        state: models::OperationChildState,
        sandbox_id: Option<String>,
        node_operation_id: Option<agentrun_identity::Uuid>,
        nodes: Vec<models::NodeInstanceKey>,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        error: Option<models::InternalError>,
        archive_target: models::ArchiveTarget,
    ) -> InternalOperationChild {
        InternalOperationChild {
            slot,
            state,
            sandbox_id,
            node_operation_id,
            nodes,
            labels: None,
            remote_memory,
            rootfs,
            error,
            archive_target,
            archive_after_secs: None,
            replica_period_secs: None,
        }
    }
}

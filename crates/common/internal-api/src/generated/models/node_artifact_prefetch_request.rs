// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeArtifactPrefetchRequest {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "memory_chain")]
    pub memory_chain: String,
    #[serde(rename = "holders")]
    pub holders: Vec<models::PeerHolder>,
    #[serde(rename = "deadline_at")]
    pub deadline_at: u64,
    #[serde(rename = "rootfs_chain", skip_serializing_if = "Option::is_none")]
    pub rootfs_chain: Option<String>,
    #[serde(rename = "rootfs_base", skip_serializing_if = "Option::is_none")]
    pub rootfs_base: Option<models::RootfsChainBase>,
    #[serde(rename = "rootfs_drive", skip_serializing_if = "Option::is_none")]
    pub rootfs_drive: Option<u32>,
}

impl NodeArtifactPrefetchRequest {
    pub fn new(
        migration_id: agentrun_identity::Uuid,
        sandbox_id: String,
        memory_chain: String,
        holders: Vec<models::PeerHolder>,
        deadline_at: u64,
    ) -> NodeArtifactPrefetchRequest {
        NodeArtifactPrefetchRequest {
            migration_id,
            sandbox_id,
            memory_chain,
            holders,
            deadline_at,
            rootfs_chain: None,
            rootfs_base: None,
            rootfs_drive: None,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffRoundRequest {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "round")]
    pub round: u32,
    #[serde(rename = "memory_chain")]
    pub memory_chain: String,
    #[serde(rename = "deadline_at")]
    pub deadline_at: u64,
    #[serde(rename = "rootfs_chain", skip_serializing_if = "Option::is_none")]
    pub rootfs_chain: Option<String>,
    #[serde(rename = "rootfs_base", skip_serializing_if = "Option::is_none")]
    pub rootfs_base: Option<models::RootfsChainBase>,
    #[serde(rename = "rootfs_drive", skip_serializing_if = "Option::is_none")]
    pub rootfs_drive: Option<u32>,
}

impl HandoffRoundRequest {
    pub fn new(
        migration_id: agentrun_identity::Uuid,
        sandbox_id: String,
        artifact_id: String,
        round: u32,
        memory_chain: String,
        deadline_at: u64,
    ) -> HandoffRoundRequest {
        HandoffRoundRequest {
            migration_id,
            sandbox_id,
            artifact_id,
            round,
            memory_chain,
            deadline_at,
            rootfs_chain: None,
            rootfs_base: None,
            rootfs_drive: None,
        }
    }
}

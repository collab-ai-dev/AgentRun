// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteAnchorCommand {
    #[serde(rename = "command")]
    pub command: Command,
    #[serde(rename = "expect")]
    pub expect: models::AnchorExpectation,
    #[serde(rename = "reason")]
    pub reason: models::DeletedReason,
    #[serde(rename = "operation_id", deserialize_with = "Option::deserialize")]
    pub operation_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "source", deserialize_with = "Option::deserialize")]
    pub source: Option<models::NodeInstanceKey>,
    #[serde(rename = "restore_spec", deserialize_with = "Option::deserialize")]
    pub restore_spec: Option<models::SandboxRestoreSpec>,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
    #[serde(rename = "node_fence", skip_serializing_if = "Option::is_none")]
    pub node_fence: Option<models::NodeAnchorFence>,
}

impl DeleteAnchorCommand {
    pub fn new(
        command: Command,
        expect: models::AnchorExpectation,
        reason: models::DeletedReason,
        operation_id: Option<agentrun_identity::Uuid>,
        source: Option<models::NodeInstanceKey>,
        restore_spec: Option<models::SandboxRestoreSpec>,
        expires_at: i64,
    ) -> DeleteAnchorCommand {
        DeleteAnchorCommand {
            command,
            expect,
            reason,
            operation_id,
            source,
            restore_spec,
            expires_at,
            node_fence: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Command {
    #[serde(rename = "delete")]
    Delete,
}

impl Default for Command {
    fn default() -> Command {
        Self::Delete
    }
}

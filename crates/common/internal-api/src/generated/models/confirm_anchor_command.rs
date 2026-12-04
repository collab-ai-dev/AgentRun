// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmAnchorCommand {
    #[serde(rename = "command")]
    pub command: Command,
    #[serde(rename = "owner")]
    pub owner: models::NodeInstanceKey,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
}

impl ConfirmAnchorCommand {
    pub fn new(
        command: Command,
        owner: models::NodeInstanceKey,
        tenancy: String,
        operation_id: agentrun_identity::Uuid,
    ) -> ConfirmAnchorCommand {
        ConfirmAnchorCommand {
            command,
            owner,
            tenancy,
            operation_id,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Command {
    #[serde(rename = "confirm")]
    Confirm,
}

impl Default for Command {
    fn default() -> Command {
        Self::Confirm
    }
}

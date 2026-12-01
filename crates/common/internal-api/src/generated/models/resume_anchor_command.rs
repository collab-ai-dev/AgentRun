// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResumeAnchorCommand {
    #[serde(rename = "command")]
    pub command: Command,
    #[serde(rename = "expect_artifact_id")]
    pub expect_artifact_id: String,
    #[serde(rename = "expect_tenancy")]
    pub expect_tenancy: String,
    #[serde(rename = "target")]
    pub target: models::NodeInstanceKey,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "lease_until")]
    pub lease_until: i64,
    #[serde(rename = "replica_of", skip_serializing_if = "Option::is_none")]
    pub replica_of: Option<models::NodeInstanceKey>,
}

impl ResumeAnchorCommand {
    pub fn new(
        command: Command,
        expect_artifact_id: String,
        expect_tenancy: String,
        target: models::NodeInstanceKey,
        operation_id: agentrun_identity::Uuid,
        lease_until: i64,
    ) -> ResumeAnchorCommand {
        ResumeAnchorCommand {
            command,
            expect_artifact_id,
            expect_tenancy,
            target,
            operation_id,
            lease_until,
            replica_of: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Command {
    #[serde(rename = "resume")]
    Resume,
}

impl Default for Command {
    fn default() -> Command {
        Self::Resume
    }
}

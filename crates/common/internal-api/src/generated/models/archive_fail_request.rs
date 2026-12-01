// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveFailRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "failure")]
    pub failure: models::ArchiveFailure,
    #[serde(rename = "outcome", deserialize_with = "Option::deserialize")]
    pub outcome: Option<models::HandoffOutcome>,
    #[serde(rename = "message")]
    pub message: String,
}

impl ArchiveFailRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        sandbox_id: String,
        failure: models::ArchiveFailure,
        outcome: Option<models::HandoffOutcome>,
        message: String,
    ) -> ArchiveFailRequest {
        ArchiveFailRequest {
            operation_id,
            sandbox_id,
            failure,
            outcome,
            message,
        }
    }
}

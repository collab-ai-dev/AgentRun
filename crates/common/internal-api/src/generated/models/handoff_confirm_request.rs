// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffConfirmRequest {
    #[serde(rename = "owner")]
    pub owner: models::NodeInstanceKey,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "mode")]
    pub mode: models::HandoffAdoptedMode,
    #[serde(rename = "execution_id", deserialize_with = "Option::deserialize")]
    pub execution_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "activated_at_ms")]
    pub activated_at_ms: i64,
    #[serde(rename = "after_commit_ms", deserialize_with = "Option::deserialize")]
    pub after_commit_ms: Option<u64>,
}

impl HandoffConfirmRequest {
    pub fn new(
        owner: models::NodeInstanceKey,
        tenancy: String,
        operation_id: agentrun_identity::Uuid,
        mode: models::HandoffAdoptedMode,
        execution_id: Option<agentrun_identity::Uuid>,
        activated_at_ms: i64,
        after_commit_ms: Option<u64>,
    ) -> HandoffConfirmRequest {
        HandoffConfirmRequest {
            owner,
            tenancy,
            operation_id,
            mode,
            execution_id,
            activated_at_ms,
            after_commit_ms,
        }
    }
}

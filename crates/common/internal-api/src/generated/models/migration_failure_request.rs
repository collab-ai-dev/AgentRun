// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationFailureRequest {
    #[serde(rename = "caller", skip_serializing_if = "Option::is_none")]
    pub caller: Option<models::NodeInstanceKey>,
    #[serde(rename = "reason")]
    pub reason: models::MigrationReason,
    #[serde(rename = "outcome", deserialize_with = "Option::deserialize")]
    pub outcome: Option<models::HandoffOutcome>,
    #[serde(rename = "message")]
    pub message: String,
}

impl MigrationFailureRequest {
    pub fn new(
        reason: models::MigrationReason,
        outcome: Option<models::HandoffOutcome>,
        message: String,
    ) -> MigrationFailureRequest {
        MigrationFailureRequest {
            caller: None,
            reason,
            outcome,
            message,
        }
    }
}

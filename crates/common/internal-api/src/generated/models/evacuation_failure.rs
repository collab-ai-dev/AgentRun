// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvacuationFailure {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "state")]
    pub state: models::NodeSandboxLifecycle,
    #[serde(rename = "reason")]
    pub reason: models::MigrationReason,
    #[serde(rename = "migration_id", deserialize_with = "Option::deserialize")]
    pub migration_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "outcome", deserialize_with = "Option::deserialize")]
    pub outcome: Option<models::HandoffOutcome>,
    #[serde(rename = "at")]
    pub at: i64,
}

impl EvacuationFailure {
    pub fn new(
        sandbox_id: String,
        state: models::NodeSandboxLifecycle,
        reason: models::MigrationReason,
        migration_id: Option<agentrun_identity::Uuid>,
        outcome: Option<models::HandoffOutcome>,
        at: i64,
    ) -> EvacuationFailure {
        EvacuationFailure {
            sandbox_id,
            state,
            reason,
            migration_id,
            outcome,
            at,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffPlan {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "target")]
    pub target: models::NodeInstanceKey,
    #[serde(rename = "restore_operation_id")]
    pub restore_operation_id: agentrun_identity::Uuid,
    #[serde(rename = "mode")]
    pub mode: models::HandoffMode,
    #[serde(rename = "restore_lease_secs")]
    pub restore_lease_secs: u32,
    #[serde(rename = "retry_attempts")]
    pub retry_attempts: u32,
    #[serde(rename = "retry_window_secs")]
    pub retry_window_secs: u32,
    #[serde(rename = "restore_plan")]
    pub restore_plan: models::HandoffRestorePlan,
}

impl HandoffPlan {
    pub fn new(
        migration_id: agentrun_identity::Uuid,
        target: models::NodeInstanceKey,
        restore_operation_id: agentrun_identity::Uuid,
        mode: models::HandoffMode,
        restore_lease_secs: u32,
        retry_attempts: u32,
        retry_window_secs: u32,
        restore_plan: models::HandoffRestorePlan,
    ) -> HandoffPlan {
        HandoffPlan {
            migration_id,
            target,
            restore_operation_id,
            mode,
            restore_lease_secs,
            retry_attempts,
            retry_window_secs,
            restore_plan,
        }
    }
}

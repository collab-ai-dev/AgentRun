// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationView {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "status")]
    pub status: models::OperationStatus,
    #[serde(rename = "step", deserialize_with = "Option::deserialize")]
    pub step: Option<models::MigrationStep>,
    #[serde(rename = "source_node_id", deserialize_with = "Option::deserialize")]
    pub source_node_id: Option<String>,
    #[serde(rename = "target_node_id", deserialize_with = "Option::deserialize")]
    pub target_node_id: Option<String>,
    #[serde(rename = "outcome", deserialize_with = "Option::deserialize")]
    pub outcome: Option<models::HandoffOutcome>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::MigrationError>,
    #[serde(rename = "stop", deserialize_with = "Option::deserialize")]
    pub stop: Option<models::MigrationStop>,
    #[serde(rename = "started_at")]
    pub started_at: i64,
    #[serde(rename = "deadline_at")]
    pub deadline_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
}

impl MigrationView {
    pub fn new(
        migration_id: agentrun_identity::Uuid,
        sandbox_id: String,
        status: models::OperationStatus,
        step: Option<models::MigrationStep>,
        source_node_id: Option<String>,
        target_node_id: Option<String>,
        outcome: Option<models::HandoffOutcome>,
        error: Option<models::MigrationError>,
        stop: Option<models::MigrationStop>,
        started_at: i64,
        deadline_at: i64,
        updated_at: i64,
    ) -> MigrationView {
        MigrationView {
            migration_id,
            sandbox_id,
            status,
            step,
            source_node_id,
            target_node_id,
            outcome,
            error,
            stop,
            started_at,
            deadline_at,
            updated_at,
        }
    }
}

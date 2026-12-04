// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkBindingStatus {
    #[serde(rename = "run_id")]
    pub run_id: agentrun_identity::Uuid,
    #[serde(rename = "operation_id", skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "desired_revision")]
    pub desired_revision: u64,
    #[serde(rename = "prepared_revision", skip_serializing_if = "Option::is_none")]
    pub prepared_revision: Option<u64>,
    #[serde(rename = "active_revision", skip_serializing_if = "Option::is_none")]
    pub active_revision: Option<u64>,
    #[serde(rename = "last_applied_revision")]
    pub last_applied_revision: u64,
    #[serde(rename = "recorded_revision")]
    pub recorded_revision: u64,
    #[serde(rename = "phase")]
    pub phase: models::NetworkBindingPhase,
    #[serde(rename = "active_digest", skip_serializing_if = "Option::is_none")]
    pub active_digest: Option<String>,
    #[serde(rename = "observed_at_ms")]
    pub observed_at_ms: i64,
    #[serde(rename = "failure", skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

impl NetworkBindingStatus {
    pub fn new(
        run_id: agentrun_identity::Uuid,
        desired_revision: u64,
        last_applied_revision: u64,
        recorded_revision: u64,
        phase: models::NetworkBindingPhase,
        observed_at_ms: i64,
    ) -> NetworkBindingStatus {
        NetworkBindingStatus {
            run_id,
            operation_id: None,
            desired_revision,
            prepared_revision: None,
            active_revision: None,
            last_applied_revision,
            recorded_revision,
            phase,
            active_digest: None,
            observed_at_ms,
            failure: None,
        }
    }
}

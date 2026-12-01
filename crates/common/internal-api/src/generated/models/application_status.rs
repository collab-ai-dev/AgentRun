// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationStatus {
    #[serde(rename = "generation")]
    pub generation: u64,
    #[serde(rename = "phase")]
    pub phase: models::ApplicationPhase,
    #[serde(rename = "environment_epoch")]
    pub environment_epoch: String,
    #[serde(rename = "environment_revision")]
    pub environment_revision: u64,
    #[serde(rename = "execution_id", skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<u64>,
    #[serde(rename = "failure", skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(rename = "operation_id", skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

impl ApplicationStatus {
    pub fn new(
        generation: u64,
        phase: models::ApplicationPhase,
        environment_epoch: String,
        environment_revision: u64,
    ) -> ApplicationStatus {
        ApplicationStatus {
            generation,
            phase,
            environment_epoch,
            environment_revision,
            execution_id: None,
            failure: None,
            operation_id: None,
        }
    }
}

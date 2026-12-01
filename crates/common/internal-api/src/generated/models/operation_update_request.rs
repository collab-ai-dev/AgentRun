// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationUpdateRequest {
    #[serde(rename = "expected_revision")]
    pub expected_revision: u64,
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "lease_fence")]
    pub lease_fence: u64,
    #[serde(rename = "status")]
    pub status: models::OperationStatus,
    #[serde(rename = "phase")]
    pub phase: models::OperationPhase,
    #[serde(rename = "artifact_progress", deserialize_with = "Option::deserialize")]
    pub artifact_progress: Option<models::ArtifactProgress>,
    #[serde(rename = "sandbox_progress", deserialize_with = "Option::deserialize")]
    pub sandbox_progress: Option<models::SandboxProgress>,
    #[serde(rename = "children")]
    pub children: Vec<models::InternalOperationChild>,
    #[serde(rename = "result", deserialize_with = "Option::deserialize")]
    pub result: Option<std::collections::HashMap<String, serde_json::Value>>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::InternalError>,
}

impl OperationUpdateRequest {
    pub fn new(
        expected_revision: u64,
        holder: String,
        lease_fence: u64,
        status: models::OperationStatus,
        phase: models::OperationPhase,
        artifact_progress: Option<models::ArtifactProgress>,
        sandbox_progress: Option<models::SandboxProgress>,
        children: Vec<models::InternalOperationChild>,
        result: Option<std::collections::HashMap<String, serde_json::Value>>,
        error: Option<models::InternalError>,
    ) -> OperationUpdateRequest {
        OperationUpdateRequest {
            expected_revision,
            holder,
            lease_fence,
            status,
            phase,
            artifact_progress,
            sandbox_progress,
            children,
            result,
            error,
        }
    }
}

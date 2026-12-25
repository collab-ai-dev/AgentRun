// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalOperationView {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "idempotency_key")]
    pub idempotency_key: String,
    #[serde(rename = "request_digest")]
    pub request_digest: String,
    #[serde(rename = "sandbox_id", deserialize_with = "Option::deserialize")]
    pub sandbox_id: Option<String>,
    #[serde(rename = "kind")]
    pub kind: models::OperationKind,
    #[serde(rename = "status")]
    pub status: models::OperationStatus,
    #[serde(rename = "phase")]
    pub phase: models::OperationPhase,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "requested_completion")]
    pub requested_completion: models::RequestedCompletion,
    #[serde(rename = "coordinator_plan", deserialize_with = "Option::deserialize")]
    pub coordinator_plan: Option<models::CoordinatorPlan>,
    #[serde(rename = "artifact_stage", deserialize_with = "Option::deserialize")]
    pub artifact_stage: Option<models::ArtifactStageRequest>,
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
    #[serde(rename = "deadline", deserialize_with = "Option::deserialize")]
    pub deadline: Option<i64>,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
    #[serde(rename = "template_write", skip_serializing_if = "Option::is_none")]
    pub template_write: Option<models::StoreTemplateWrite>,
}

impl InternalOperationView {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        tenant_id: String,
        idempotency_key: String,
        request_digest: String,
        sandbox_id: Option<String>,
        kind: models::OperationKind,
        status: models::OperationStatus,
        phase: models::OperationPhase,
        revision: u64,
        requested_completion: models::RequestedCompletion,
        coordinator_plan: Option<models::CoordinatorPlan>,
        artifact_stage: Option<models::ArtifactStageRequest>,
        artifact_progress: Option<models::ArtifactProgress>,
        sandbox_progress: Option<models::SandboxProgress>,
        children: Vec<models::InternalOperationChild>,
        result: Option<std::collections::HashMap<String, serde_json::Value>>,
        error: Option<models::InternalError>,
        deadline: Option<i64>,
        created_at: i64,
        updated_at: i64,
    ) -> InternalOperationView {
        InternalOperationView {
            operation_id,
            tenant_id,
            idempotency_key,
            request_digest,
            sandbox_id,
            kind,
            status,
            phase,
            revision,
            requested_completion,
            coordinator_plan,
            artifact_stage,
            artifact_progress,
            sandbox_progress,
            children,
            result,
            error,
            deadline,
            created_at,
            updated_at,
            template_write: None,
        }
    }
}

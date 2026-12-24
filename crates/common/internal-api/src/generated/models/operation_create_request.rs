// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationCreateRequest {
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
    #[serde(rename = "requested_completion")]
    pub requested_completion: models::RequestedCompletion,
    #[serde(rename = "coordinator_plan", deserialize_with = "Option::deserialize")]
    pub coordinator_plan: Option<models::CoordinatorPlan>,
    #[serde(rename = "artifact_stage", deserialize_with = "Option::deserialize")]
    pub artifact_stage: Option<models::ArtifactStageRequest>,
    #[serde(rename = "children")]
    pub children: Vec<models::InternalOperationChild>,
    /// When the operation ends if nothing ended it before, in Unix milliseconds. Every operation has one.
    #[serde(rename = "deadline")]
    pub deadline: i64,
}

impl OperationCreateRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        tenant_id: String,
        idempotency_key: String,
        request_digest: String,
        sandbox_id: Option<String>,
        kind: models::OperationKind,
        requested_completion: models::RequestedCompletion,
        coordinator_plan: Option<models::CoordinatorPlan>,
        artifact_stage: Option<models::ArtifactStageRequest>,
        children: Vec<models::InternalOperationChild>,
        deadline: i64,
    ) -> OperationCreateRequest {
        OperationCreateRequest {
            operation_id,
            tenant_id,
            idempotency_key,
            request_digest,
            sandbox_id,
            kind,
            requested_completion,
            coordinator_plan,
            artifact_stage,
            children,
            deadline,
        }
    }
}

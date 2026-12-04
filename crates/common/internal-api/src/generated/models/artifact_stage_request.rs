// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactStageRequest {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "created_by")]
    pub created_by: String,
    #[serde(rename = "kind")]
    pub kind: models::ArtifactKind,
    #[serde(rename = "parent_id", deserialize_with = "Option::deserialize")]
    pub parent_id: Option<String>,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "toolkit", skip_serializing_if = "Option::is_none")]
    pub toolkit: Option<models::ToolkitStage>,
}

impl ArtifactStageRequest {
    pub fn new(
        artifact_id: String,
        tenant_id: String,
        created_by: String,
        kind: models::ArtifactKind,
        parent_id: Option<String>,
        operation_id: agentrun_identity::Uuid,
    ) -> ArtifactStageRequest {
        ArtifactStageRequest {
            artifact_id,
            tenant_id,
            created_by,
            kind,
            parent_id,
            operation_id,
            toolkit: None,
        }
    }
}

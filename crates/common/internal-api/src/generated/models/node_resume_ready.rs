// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeResumeReady {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "seq")]
    pub seq: String,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "effective_lifecycle")]
    pub effective_lifecycle: models::LifecyclePolicy,
    #[serde(rename = "effective_network")]
    pub effective_network: models::NodeEffectiveNetwork,
    #[serde(rename = "data_plane")]
    pub data_plane: models::DataPlaneEndpoint,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
    #[serde(rename = "application_start")]
    pub application_start: models::ApplicationStart,
    #[serde(rename = "resources", skip_serializing_if = "Option::is_none")]
    pub resources: Option<models::ResourceRequest>,
}

impl NodeResumeReady {
    pub fn new(
        sandbox_id: String,
        execution_id: agentrun_identity::Uuid,
        tenancy: String,
        seq: String,
        resume_mode: models::ResumeMode,
        effective_lifecycle: models::LifecyclePolicy,
        effective_network: models::NodeEffectiveNetwork,
        data_plane: models::DataPlaneEndpoint,
        expires_at: i64,
        application_start: models::ApplicationStart,
    ) -> NodeResumeReady {
        NodeResumeReady {
            sandbox_id,
            execution_id,
            tenancy,
            seq,
            resume_mode,
            effective_lifecycle,
            effective_network,
            data_plane,
            expires_at,
            application_start,
            resources: None,
        }
    }
}

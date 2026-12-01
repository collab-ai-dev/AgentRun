// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedArtifactDescriptor {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "compatibility_fingerprint")]
    pub compatibility_fingerprint: String,
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    #[serde(rename = "agent_wire")]
    pub agent_wire: String,
    #[serde(rename = "memory_base", skip_serializing_if = "Option::is_none")]
    pub memory_base: Option<String>,
    #[serde(rename = "boot_fingerprint")]
    pub boot_fingerprint: String,
    #[serde(rename = "origin")]
    pub origin: models::NodeInstanceKey,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
}

impl SealedArtifactDescriptor {
    pub fn new(
        artifact_id: String,
        tenant_id: String,
        compatibility_fingerprint: String,
        cpu_template: String,
        restore_format: models::RestoreFormat,
        agent_wire: String,
        boot_fingerprint: String,
        origin: models::NodeInstanceKey,
        operation_id: agentrun_identity::Uuid,
    ) -> SealedArtifactDescriptor {
        SealedArtifactDescriptor {
            artifact_id,
            tenant_id,
            compatibility_fingerprint,
            cpu_template,
            restore_format,
            agent_wire,
            memory_base: None,
            boot_fingerprint,
            origin,
            operation_id,
        }
    }
}

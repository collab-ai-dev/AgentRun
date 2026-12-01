// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactSealRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "compatibility_fingerprint")]
    pub compatibility_fingerprint: String,
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    #[serde(rename = "agent_wire")]
    pub agent_wire: String,
    #[serde(rename = "memory_base", deserialize_with = "Option::deserialize")]
    pub memory_base: Option<String>,
    #[serde(rename = "boot_fingerprint")]
    pub boot_fingerprint: String,
    #[serde(rename = "origin")]
    pub origin: models::NodeInstanceKey,
}

impl ArtifactSealRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        compatibility_fingerprint: String,
        cpu_template: String,
        restore_format: models::RestoreFormat,
        agent_wire: String,
        memory_base: Option<String>,
        boot_fingerprint: String,
        origin: models::NodeInstanceKey,
    ) -> ArtifactSealRequest {
        ArtifactSealRequest {
            operation_id,
            compatibility_fingerprint,
            cpu_template,
            restore_format,
            agent_wire,
            memory_base,
            boot_fingerprint,
            origin,
        }
    }
}

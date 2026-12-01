// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredTemplateRef {
    #[serde(rename = "runtime")]
    pub runtime: std::collections::HashMap<String, serde_json::Value>,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "backend")]
    pub backend: models::NodeBackend,
    #[serde(rename = "startups")]
    pub startups: Vec<models::RegisteredStartupRef>,
    #[serde(rename = "level")]
    pub level: models::DistributionLevel,
    #[serde(rename = "flat_disk")]
    pub flat_disk: bool,
    #[serde(rename = "flat_memory")]
    pub flat_memory: bool,
    #[serde(rename = "tools", skip_serializing_if = "Option::is_none")]
    pub tools: Option<models::ToolsImage>,
    #[serde(rename = "kernel", skip_serializing_if = "Option::is_none")]
    pub kernel: Option<models::ToolsKernel>,
}

impl RegisteredTemplateRef {
    pub fn new(
        runtime: std::collections::HashMap<String, serde_json::Value>,
        artifact_id: String,
        manifest_digest: String,
        origin: String,
        backend: models::NodeBackend,
        startups: Vec<models::RegisteredStartupRef>,
        level: models::DistributionLevel,
        flat_disk: bool,
        flat_memory: bool,
    ) -> RegisteredTemplateRef {
        RegisteredTemplateRef {
            runtime,
            artifact_id,
            manifest_digest,
            origin,
            backend,
            startups,
            level,
            flat_disk,
            flat_memory,
            tools: None,
            kernel: None,
        }
    }
}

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
    /// The template's durable location as the registration recorded it, `origin://<origin>/<key>`: the copy of its disk chain document (or of its disk image).
    #[serde(rename = "durable_location", skip_serializing_if = "Option::is_none")]
    pub durable_location: Option<String>,
    /// The copy of each object the template's manifests name, as its registration bound it; a pulling node reads each object at that copy; the store binds each, inserting a `present` row for a new one and refusing a reused one that is not `present`. Absent binds no copy.
    #[serde(rename = "copies", skip_serializing_if = "Option::is_none")]
    pub copies: Option<Vec<models::ObjectCopyRef>>,
    /// The manifests of the images the template's root names (its layers and its image of metadata), as its registration carried them; a node takes each by the digest its root's chain document names, and refuses a root one of whose images none of them is.
    #[serde(rename = "lower_manifests", skip_serializing_if = "Option::is_none")]
    pub lower_manifests: Option<Vec<std::collections::HashMap<String, serde_json::Value>>>,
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
            durable_location: None,
            copies: None,
            lower_manifests: None,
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

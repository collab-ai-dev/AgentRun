// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeTemplatePublished {
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "manifest")]
    pub manifest: std::collections::HashMap<String, serde_json::Value>,
    #[serde(rename = "lower_manifests")]
    pub lower_manifests: Vec<std::collections::HashMap<String, serde_json::Value>>,
    #[serde(rename = "images")]
    pub images: Vec<models::PublishedImage>,
    #[serde(rename = "tools_drive_digest", skip_serializing_if = "Option::is_none")]
    pub tools_drive_digest: Option<String>,
}

impl NodeTemplatePublished {
    pub fn new(
        manifest_digest: String,
        manifest: std::collections::HashMap<String, serde_json::Value>,
        lower_manifests: Vec<std::collections::HashMap<String, serde_json::Value>>,
        images: Vec<models::PublishedImage>,
    ) -> NodeTemplatePublished {
        NodeTemplatePublished {
            manifest_digest,
            manifest,
            lower_manifests,
            images,
            tools_drive_digest: None,
        }
    }
}

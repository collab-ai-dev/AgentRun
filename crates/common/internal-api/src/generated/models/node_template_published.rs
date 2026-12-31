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
    /// The copy of each object the manifests name at the publication's origin; `new` where the publication stored it, else the source version's copy it keeps.
    #[serde(rename = "copies")]
    pub copies: Vec<models::ObjectCopyRef>,
    /// The root's durable location, `origin://<origin>/objects/<name>.<copy>`: the copy of its disk chain document.
    #[serde(rename = "durable_location")]
    pub durable_location: String,
    /// The root disk's bytes.
    #[serde(rename = "virtual_size")]
    pub virtual_size: u64,
    #[serde(rename = "startup", skip_serializing_if = "Option::is_none")]
    pub startup: Option<models::SealedArtifactDescriptor>,
    /// Stated where the startup checkpoint is a capture of the source. Whether its guest discarded every block it had freed before the capture; where false, the checkpoint's disk may hold blocks of files that were deleted.
    #[serde(rename = "source_disk_swept", skip_serializing_if = "Option::is_none")]
    pub source_disk_swept: Option<bool>,
}

impl NodeTemplatePublished {
    pub fn new(
        manifest_digest: String,
        manifest: std::collections::HashMap<String, serde_json::Value>,
        lower_manifests: Vec<std::collections::HashMap<String, serde_json::Value>>,
        images: Vec<models::PublishedImage>,
        copies: Vec<models::ObjectCopyRef>,
        durable_location: String,
        virtual_size: u64,
    ) -> NodeTemplatePublished {
        NodeTemplatePublished {
            manifest_digest,
            manifest,
            lower_manifests,
            images,
            tools_drive_digest: None,
            copies,
            durable_location,
            virtual_size,
            startup: None,
            source_disk_swept: None,
        }
    }
}

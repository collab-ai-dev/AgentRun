// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactManifest {
    #[serde(rename = "version")]
    pub version: u32,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "kind")]
    pub kind: models::ArtifactKind,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "parent", deserialize_with = "Option::deserialize")]
    pub parent: Option<String>,
    #[serde(rename = "blobs")]
    pub blobs: Vec<models::ArtifactBlob>,
}

impl ArtifactManifest {
    pub fn new(
        version: u32,
        artifact_id: String,
        kind: models::ArtifactKind,
        tenant_id: String,
        parent: Option<String>,
        blobs: Vec<models::ArtifactBlob>,
    ) -> ArtifactManifest {
        ArtifactManifest {
            version,
            artifact_id,
            kind,
            tenant_id,
            parent,
            blobs,
        }
    }
}

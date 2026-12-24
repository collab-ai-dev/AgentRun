// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LostArtifact {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    /// How many of its objects are lost
    #[serde(rename = "objects")]
    pub objects: u64,
}

impl LostArtifact {
    pub fn new(artifact_id: String, tenant_id: String, objects: u64) -> LostArtifact {
        LostArtifact {
            artifact_id,
            tenant_id,
            objects,
        }
    }
}

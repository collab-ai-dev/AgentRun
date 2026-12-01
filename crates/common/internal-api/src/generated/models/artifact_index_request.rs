// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactIndexRequest {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "object_digests")]
    pub object_digests: Vec<String>,
}

impl ArtifactIndexRequest {
    pub fn new(sandbox_id: String, object_digests: Vec<String>) -> ArtifactIndexRequest {
        ArtifactIndexRequest {
            sandbox_id,
            object_digests,
        }
    }
}

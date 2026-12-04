// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeArtifactReleaseResult {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "dropped")]
    pub dropped: bool,
}

impl NodeArtifactReleaseResult {
    pub fn new(artifact_id: String, dropped: bool) -> NodeArtifactReleaseResult {
        NodeArtifactReleaseResult {
            artifact_id,
            dropped,
        }
    }
}

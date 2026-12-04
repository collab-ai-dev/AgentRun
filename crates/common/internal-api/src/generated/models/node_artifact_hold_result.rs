// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeArtifactHoldResult {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "already_held")]
    pub already_held: bool,
    #[serde(rename = "objects")]
    pub objects: u64,
    #[serde(rename = "bytes")]
    pub bytes: u64,
}

impl NodeArtifactHoldResult {
    pub fn new(
        artifact_id: String,
        already_held: bool,
        objects: u64,
        bytes: u64,
    ) -> NodeArtifactHoldResult {
        NodeArtifactHoldResult {
            artifact_id,
            already_held,
            objects,
            bytes,
        }
    }
}

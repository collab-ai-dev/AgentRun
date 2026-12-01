// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeArtifactPrefetchResult {
    #[serde(rename = "objects")]
    pub objects: u64,
    #[serde(rename = "bytes")]
    pub bytes: u64,
    #[serde(rename = "fetched_bytes")]
    pub fetched_bytes: u64,
}

impl NodeArtifactPrefetchResult {
    pub fn new(objects: u64, bytes: u64, fetched_bytes: u64) -> NodeArtifactPrefetchResult {
        NodeArtifactPrefetchResult {
            objects,
            bytes,
            fetched_bytes,
        }
    }
}

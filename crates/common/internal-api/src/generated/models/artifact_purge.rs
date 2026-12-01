// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactPurge {
    #[serde(rename = "origin_id")]
    pub origin_id: String,
    #[serde(rename = "condemnation_id")]
    pub condemnation_id: u64,
    #[serde(rename = "purged")]
    pub purged: bool,
}

impl ArtifactPurge {
    pub fn new(origin_id: String, condemnation_id: u64, purged: bool) -> ArtifactPurge {
        ArtifactPurge {
            origin_id,
            condemnation_id,
            purged,
        }
    }
}

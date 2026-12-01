// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreArtifactIndex {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "index")]
    pub index: models::ArtifactIndexRequest,
}

impl StoreArtifactIndex {
    pub fn new(
        caller: models::NodeInstanceKey,
        index: models::ArtifactIndexRequest,
    ) -> StoreArtifactIndex {
        StoreArtifactIndex { caller, index }
    }
}

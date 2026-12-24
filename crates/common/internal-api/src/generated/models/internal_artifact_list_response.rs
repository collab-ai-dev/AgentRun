// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalArtifactListResponse {
    #[serde(rename = "artifacts")]
    pub artifacts: Vec<models::InternalArtifactRecord>,
}

impl InternalArtifactListResponse {
    pub fn new(artifacts: Vec<models::InternalArtifactRecord>) -> InternalArtifactListResponse {
        InternalArtifactListResponse { artifacts }
    }
}

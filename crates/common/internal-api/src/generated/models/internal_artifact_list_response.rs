// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalArtifactListResponse {
    /// The `after` of the page that follows; null where this page is the last.
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
    #[serde(rename = "artifacts")]
    pub artifacts: Vec<models::InternalArtifactRecord>,
}

impl InternalArtifactListResponse {
    pub fn new(
        next: Option<String>,
        artifacts: Vec<models::InternalArtifactRecord>,
    ) -> InternalArtifactListResponse {
        InternalArtifactListResponse { next, artifacts }
    }
}

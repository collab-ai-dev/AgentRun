// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactQueryRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "kind", deserialize_with = "Option::deserialize")]
    pub kind: Option<models::ArtifactKind>,
    /// The artifact after which the page starts, in the order of the IDs.
    #[serde(rename = "after", skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(rename = "limit")]
    pub limit: u32,
}

impl ArtifactQueryRequest {
    pub fn new(
        tenant_id: String,
        kind: Option<models::ArtifactKind>,
        limit: u32,
    ) -> ArtifactQueryRequest {
        ArtifactQueryRequest {
            tenant_id,
            kind,
            after: None,
            limit,
        }
    }
}

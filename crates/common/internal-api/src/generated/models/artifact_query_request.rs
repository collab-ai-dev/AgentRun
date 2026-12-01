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
}

impl ArtifactQueryRequest {
    pub fn new(tenant_id: String, kind: Option<models::ArtifactKind>) -> ArtifactQueryRequest {
        ArtifactQueryRequest { tenant_id, kind }
    }
}

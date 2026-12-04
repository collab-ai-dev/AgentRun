// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeArtifactReleaseRequest {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
}

impl NodeArtifactReleaseRequest {
    pub fn new(tenant_id: String) -> NodeArtifactReleaseRequest {
        NodeArtifactReleaseRequest { tenant_id }
    }
}

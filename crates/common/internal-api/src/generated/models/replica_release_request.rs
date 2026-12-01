// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplicaReleaseRequest {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
}

impl ReplicaReleaseRequest {
    pub fn new(sandbox_id: String, tenancy: String) -> ReplicaReleaseRequest {
        ReplicaReleaseRequest {
            sandbox_id,
            tenancy,
        }
    }
}

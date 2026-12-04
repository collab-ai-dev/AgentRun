// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyRecord {
    #[serde(rename = "metadata")]
    pub metadata: models::NetworkPolicyMetadata,
    #[serde(rename = "document")]
    pub document: models::NetworkPolicyDocument,
}

impl NetworkPolicyRecord {
    pub fn new(
        metadata: models::NetworkPolicyMetadata,
        document: models::NetworkPolicyDocument,
    ) -> NetworkPolicyRecord {
        NetworkPolicyRecord { metadata, document }
    }
}

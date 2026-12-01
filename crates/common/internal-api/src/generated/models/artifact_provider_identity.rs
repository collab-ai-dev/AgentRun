// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactProviderIdentity {
    #[serde(rename = "node_instance_key")]
    pub node_instance_key: String,
    #[serde(rename = "endpoint_id")]
    pub endpoint_id: String,
}

impl ArtifactProviderIdentity {
    pub fn new(node_instance_key: String, endpoint_id: String) -> ArtifactProviderIdentity {
        ArtifactProviderIdentity {
            node_instance_key,
            endpoint_id,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerHolder {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    #[serde(rename = "endpoint_id")]
    pub endpoint_id: String,
    #[serde(rename = "direct_addresses")]
    pub direct_addresses: Vec<String>,
}

impl PeerHolder {
    pub fn new(
        instance: models::NodeInstanceKey,
        endpoint_id: String,
        direct_addresses: Vec<String>,
    ) -> PeerHolder {
        PeerHolder {
            instance,
            endpoint_id,
            direct_addresses,
        }
    }
}

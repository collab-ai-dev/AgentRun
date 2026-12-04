// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCondemnationAck {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    #[serde(rename = "claimed")]
    pub claimed: Vec<String>,
}

impl NodeCondemnationAck {
    pub fn new(instance: models::NodeInstanceKey, claimed: Vec<String>) -> NodeCondemnationAck {
        NodeCondemnationAck { instance, claimed }
    }
}

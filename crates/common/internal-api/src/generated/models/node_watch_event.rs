// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWatchEvent {
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "node")]
    pub node: models::NodeRecord,
}

impl NodeWatchEvent {
    pub fn new(revision: u64, node: models::NodeRecord) -> NodeWatchEvent {
        NodeWatchEvent { revision, node }
    }
}

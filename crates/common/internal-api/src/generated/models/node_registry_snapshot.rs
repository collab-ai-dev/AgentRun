// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRegistrySnapshot {
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "nodes")]
    pub nodes: Vec<models::NodeRecord>,
}

impl NodeRegistrySnapshot {
    pub fn new(revision: u64, nodes: Vec<models::NodeRecord>) -> NodeRegistrySnapshot {
        NodeRegistrySnapshot { revision, nodes }
    }
}

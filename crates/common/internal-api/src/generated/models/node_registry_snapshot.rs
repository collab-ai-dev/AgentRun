// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRegistrySnapshot {
    /// One history of the store's database. The revisions of two epochs do not compare. A database that was loaded from a backup, and one that went on after a failover, have another epoch than before.
    #[serde(rename = "epoch")]
    pub epoch: String,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "nodes")]
    pub nodes: Vec<models::NodeRecord>,
}

impl NodeRegistrySnapshot {
    pub fn new(
        epoch: String,
        revision: u64,
        nodes: Vec<models::NodeRecord>,
    ) -> NodeRegistrySnapshot {
        NodeRegistrySnapshot {
            epoch,
            revision,
            nodes,
        }
    }
}

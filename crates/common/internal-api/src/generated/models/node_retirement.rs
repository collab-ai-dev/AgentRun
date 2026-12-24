// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeRetirement : What a retirement does to the sandboxes that the store holds at the incarnation, as it was written. An archived sandbox is at no node and stays as it is.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRetirement {
    #[serde(rename = "node")]
    pub node: models::NodeRecord,
    /// Sandboxes that nothing is left of. The admin worker ends them.
    #[serde(rename = "ends")]
    pub ends: u64,
    /// Sandboxes with a replica, which is restored on another node.
    #[serde(rename = "restores")]
    pub restores: u64,
    /// Sandboxes whose restore on this incarnation had not been confirmed. It is taken back, and they are archived again.
    #[serde(rename = "pending")]
    pub pending: u64,
}

impl NodeRetirement {
    /// What a retirement does to the sandboxes that the store holds at the incarnation, as it was written. An archived sandbox is at no node and stays as it is.
    pub fn new(node: models::NodeRecord, ends: u64, restores: u64, pending: u64) -> NodeRetirement {
        NodeRetirement {
            node,
            ends,
            restores,
            pending,
        }
    }
}

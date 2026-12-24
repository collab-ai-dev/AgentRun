// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// ForkProgress : The children of a cell's fork by what became of them.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForkProgress {
    #[serde(rename = "requested")]
    pub requested: u64,
    #[serde(rename = "ready")]
    pub ready: u64,
    /// The children that will not start.
    #[serde(rename = "failed")]
    pub failed: u64,
    /// The children whose outcome is not known yet.
    #[serde(rename = "pending")]
    pub pending: u64,
    /// The nodes that run the ready children.
    #[serde(rename = "ready_nodes")]
    pub ready_nodes: u64,
    /// The most ready children that one node runs.
    #[serde(rename = "max_ready_per_node")]
    pub max_ready_per_node: u64,
    /// The failed children by why they failed, in the order of the codes.
    #[serde(rename = "failures")]
    pub failures: Vec<models::ForkFailure>,
}

impl ForkProgress {
    /// The children of a cell's fork by what became of them.
    pub fn new(
        requested: u64,
        ready: u64,
        failed: u64,
        pending: u64,
        ready_nodes: u64,
        max_ready_per_node: u64,
        failures: Vec<models::ForkFailure>,
    ) -> ForkProgress {
        ForkProgress {
            requested,
            ready,
            failed,
            pending,
            ready_nodes,
            max_ready_per_node,
            failures,
        }
    }
}

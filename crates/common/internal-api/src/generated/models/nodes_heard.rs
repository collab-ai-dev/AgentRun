// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodesHeard {
    /// One entry for each incarnation asked for.
    #[serde(rename = "nodes")]
    pub nodes: Vec<models::NodeHeard>,
}

impl NodesHeard {
    pub fn new(nodes: Vec<models::NodeHeard>) -> NodesHeard {
        NodesHeard { nodes }
    }
}

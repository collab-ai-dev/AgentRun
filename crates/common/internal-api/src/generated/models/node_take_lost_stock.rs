// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeTakeLostStock {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    /// Whether the sandbox ended for certain, so its tenant's charge for it may go back. One that did not is quarantined, holds the node's memory and keeps its charge.
    #[serde(rename = "ended")]
    pub ended: bool,
}

impl NodeTakeLostStock {
    pub fn new(sandbox_id: String, ended: bool) -> NodeTakeLostStock {
        NodeTakeLostStock { sandbox_id, ended }
    }
}

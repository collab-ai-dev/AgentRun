// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSandboxQueryResponse {
    #[serde(rename = "sandboxes")]
    pub sandboxes: Vec<models::NodeSandboxRecord>,
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl NodeSandboxQueryResponse {
    pub fn new(
        sandboxes: Vec<models::NodeSandboxRecord>,
        next_cursor: Option<String>,
    ) -> NodeSandboxQueryResponse {
        NodeSandboxQueryResponse {
            sandboxes,
            next_cursor,
        }
    }
}

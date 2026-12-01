// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct SandboxList {
    #[serde(rename = "sandboxes")]
    pub sandboxes: Vec<models::Sandbox>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
    /// The nodes whose answer the list did not get.
    #[serde(rename = "unreached_nodes")]
    pub unreached_nodes: Vec<String>,
    /// Whether archived sandboxes could not be read.
    #[serde(rename = "anchors_unread")]
    pub anchors_unread: bool,
}

impl SandboxList {
    pub fn new(
        sandboxes: Vec<models::Sandbox>,
        next_cursor: Option<String>,
        unreached_nodes: Vec<String>,
        anchors_unread: bool,
    ) -> SandboxList {
        SandboxList {
            sandboxes,
            next_cursor,
            unreached_nodes,
            anchors_unread,
        }
    }
}

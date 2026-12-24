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
    /// How many nodes did not answer the list in time. Their sandboxes may be missing from this page; the next page asks them again.
    #[serde(rename = "unreached_nodes")]
    pub unreached_nodes: u32,
    /// Whether archived sandboxes could not be read.
    #[serde(rename = "anchors_unread")]
    pub anchors_unread: bool,
}

impl SandboxList {
    pub fn new(
        sandboxes: Vec<models::Sandbox>,
        next_cursor: Option<String>,
        unreached_nodes: u32,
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

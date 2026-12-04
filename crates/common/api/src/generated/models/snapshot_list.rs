// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapshotList {
    #[serde(rename = "snapshots")]
    pub snapshots: Vec<models::Snapshot>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl SnapshotList {
    pub fn new(snapshots: Vec<models::Snapshot>, next_cursor: Option<String>) -> SnapshotList {
        SnapshotList {
            snapshots,
            next_cursor,
        }
    }
}

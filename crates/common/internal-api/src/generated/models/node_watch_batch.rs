// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWatchBatch {
    /// One history of the store's database. The revisions of two epochs do not compare. A database that was loaded from a backup, and one that went on after a failover, have another epoch than before.
    #[serde(rename = "epoch")]
    pub epoch: String,
    /// The revision asked after is of another history of the database than `epoch`. The answer holds no row, and the feed is read again from its beginning.
    #[serde(rename = "reset")]
    pub reset: bool,
    /// The page was cut at its limit. The next one starts after `current_revision`.
    #[serde(rename = "more")]
    pub more: bool,
    #[serde(rename = "requested_after")]
    pub requested_after: u64,
    #[serde(rename = "current_revision")]
    pub current_revision: u64,
    #[serde(rename = "events")]
    pub events: Vec<models::NodeWatchEvent>,
}

impl NodeWatchBatch {
    pub fn new(
        epoch: String,
        reset: bool,
        more: bool,
        requested_after: u64,
        current_revision: u64,
        events: Vec<models::NodeWatchEvent>,
    ) -> NodeWatchBatch {
        NodeWatchBatch {
            epoch,
            reset,
            more,
            requested_after,
            current_revision,
            events,
        }
    }
}

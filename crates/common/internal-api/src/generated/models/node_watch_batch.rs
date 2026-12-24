// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWatchBatch {
    #[serde(rename = "requested_after")]
    pub requested_after: u64,
    #[serde(rename = "current_revision")]
    pub current_revision: u64,
    #[serde(rename = "events")]
    pub events: Vec<models::NodeWatchEvent>,
}

impl NodeWatchBatch {
    pub fn new(
        requested_after: u64,
        current_revision: u64,
        events: Vec<models::NodeWatchEvent>,
    ) -> NodeWatchBatch {
        NodeWatchBatch {
            requested_after,
            current_revision,
            events,
        }
    }
}

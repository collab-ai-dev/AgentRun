// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationEventBatch {
    #[serde(rename = "current_revision")]
    pub current_revision: u64,
    #[serde(rename = "events")]
    pub events: Vec<models::OperationEvent>,
    /// The `after` of the page that follows; null where this page is the last of the sweep.
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<i64>,
}

impl OperationEventBatch {
    pub fn new(
        current_revision: u64,
        events: Vec<models::OperationEvent>,
        next: Option<i64>,
    ) -> OperationEventBatch {
        OperationEventBatch {
            current_revision,
            events,
            next,
        }
    }
}

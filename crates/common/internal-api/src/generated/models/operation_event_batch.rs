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
}

impl OperationEventBatch {
    pub fn new(current_revision: u64, events: Vec<models::OperationEvent>) -> OperationEventBatch {
        OperationEventBatch {
            current_revision,
            events,
        }
    }
}

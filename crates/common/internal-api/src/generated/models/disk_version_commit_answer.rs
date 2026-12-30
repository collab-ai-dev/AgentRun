// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionCommitAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::DiskVersionCommitOutcome,
    #[serde(rename = "document", skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// With `late` only: the store's clock.
    #[serde(rename = "store_time_ms", skip_serializing_if = "Option::is_none")]
    pub store_time_ms: Option<u64>,
    /// With `stale_copies` only, the objects to store again.
    #[serde(rename = "stale", skip_serializing_if = "Option::is_none")]
    pub stale: Option<Vec<String>>,
}

impl DiskVersionCommitAnswer {
    pub fn new(outcome: models::DiskVersionCommitOutcome) -> DiskVersionCommitAnswer {
        DiskVersionCommitAnswer {
            outcome,
            document: None,
            store_time_ms: None,
            stale: None,
        }
    }
}

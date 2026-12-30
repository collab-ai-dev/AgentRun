// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionIndexEntry {
    #[serde(rename = "version")]
    pub version: models::DiskVersion,
    #[serde(rename = "state")]
    pub state: models::DiskVersionState,
    #[serde(rename = "ended_at_ms", skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
}

impl DiskVersionIndexEntry {
    pub fn new(
        version: models::DiskVersion,
        state: models::DiskVersionState,
    ) -> DiskVersionIndexEntry {
        DiskVersionIndexEntry {
            version,
            state,
            ended_at_ms: None,
        }
    }
}

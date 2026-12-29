// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndedDiskVersion {
    #[serde(rename = "version")]
    pub version: models::DiskVersion,
    #[serde(rename = "ended_at_ms")]
    pub ended_at_ms: u64,
}

impl EndedDiskVersion {
    pub fn new(version: models::DiskVersion, ended_at_ms: u64) -> EndedDiskVersion {
        EndedDiskVersion {
            version,
            ended_at_ms,
        }
    }
}

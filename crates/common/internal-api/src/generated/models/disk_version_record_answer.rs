// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRecordAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::DiskVersionRecordOutcome,
    #[serde(rename = "version", skip_serializing_if = "Option::is_none")]
    pub version: Option<models::DiskVersion>,
    /// The call was applied before, under the same operation.
    #[serde(rename = "replayed", skip_serializing_if = "Option::is_none")]
    pub replayed: Option<bool>,
}

impl DiskVersionRecordAnswer {
    pub fn new(outcome: models::DiskVersionRecordOutcome) -> DiskVersionRecordAnswer {
        DiskVersionRecordAnswer {
            outcome,
            version: None,
            replayed: None,
        }
    }
}

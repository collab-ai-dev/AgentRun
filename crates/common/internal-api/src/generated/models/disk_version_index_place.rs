// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionIndexPlace {
    #[serde(rename = "taken_at_ms")]
    pub taken_at_ms: u64,
    #[serde(rename = "version")]
    pub version: String,
}

impl DiskVersionIndexPlace {
    pub fn new(taken_at_ms: u64, version: String) -> DiskVersionIndexPlace {
        DiskVersionIndexPlace {
            taken_at_ms,
            version,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemResize {
    #[serde(rename = "mode")]
    pub mode: models::MemResizeMode,
    #[serde(rename = "max_mib")]
    pub max_mib: u64,
}

impl MemResize {
    pub fn new(mode: models::MemResizeMode, max_mib: u64) -> MemResize {
        MemResize { mode, max_mib }
    }
}

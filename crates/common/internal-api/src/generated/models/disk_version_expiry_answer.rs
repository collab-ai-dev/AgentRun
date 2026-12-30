// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionExpiryAnswer {
    #[serde(rename = "ended")]
    pub ended: u64,
    /// Versions that could not be ended: the store's log names each, and the next round tries them again.
    #[serde(rename = "failed")]
    pub failed: u64,
    #[serde(rename = "next", skip_serializing_if = "Option::is_none")]
    pub next: Option<models::DiskVersionExpiryPlace>,
}

impl DiskVersionExpiryAnswer {
    pub fn new(ended: u64, failed: u64) -> DiskVersionExpiryAnswer {
        DiskVersionExpiryAnswer {
            ended,
            failed,
            next: None,
        }
    }
}

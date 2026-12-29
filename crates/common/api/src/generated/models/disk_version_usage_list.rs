// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiskVersionUsageList {
    #[serde(rename = "disks")]
    pub disks: Vec<models::DiskVersionUsage>,
    #[serde(rename = "durable")]
    pub durable: models::DurableDiskVersionUsage,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl DiskVersionUsageList {
    pub fn new(
        disks: Vec<models::DiskVersionUsage>,
        durable: models::DurableDiskVersionUsage,
        next_cursor: Option<String>,
    ) -> DiskVersionUsageList {
        DiskVersionUsageList {
            disks,
            durable,
            next_cursor,
        }
    }
}

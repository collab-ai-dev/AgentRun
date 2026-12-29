// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionUsagePage {
    #[serde(rename = "disks")]
    pub disks: Vec<models::DiskVersionUsage>,
    #[serde(rename = "durable")]
    pub durable: models::DurableDiskVersionUsage,
    #[serde(rename = "next", skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

impl DiskVersionUsagePage {
    pub fn new(
        disks: Vec<models::DiskVersionUsage>,
        durable: models::DurableDiskVersionUsage,
    ) -> DiskVersionUsagePage {
        DiskVersionUsagePage {
            disks,
            durable,
            next: None,
        }
    }
}

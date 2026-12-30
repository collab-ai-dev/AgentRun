// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiskVersionList {
    #[serde(rename = "versions")]
    pub versions: Vec<models::TenantDiskVersion>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl DiskVersionList {
    pub fn new(
        versions: Vec<models::TenantDiskVersion>,
        next_cursor: Option<String>,
    ) -> DiskVersionList {
        DiskVersionList {
            versions,
            next_cursor,
        }
    }
}

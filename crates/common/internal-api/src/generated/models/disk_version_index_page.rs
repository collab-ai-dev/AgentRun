// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionIndexPage {
    #[serde(rename = "versions")]
    pub versions: Vec<models::DiskVersionIndexEntry>,
    #[serde(rename = "next", skip_serializing_if = "Option::is_none")]
    pub next: Option<models::DiskVersionIndexPlace>,
}

impl DiskVersionIndexPage {
    pub fn new(versions: Vec<models::DiskVersionIndexEntry>) -> DiskVersionIndexPage {
        DiskVersionIndexPage {
            versions,
            next: None,
        }
    }
}

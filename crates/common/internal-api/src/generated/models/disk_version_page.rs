// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionPage {
    #[serde(rename = "versions")]
    pub versions: Vec<models::DiskVersion>,
    /// The cursor of the next page; absent at the end.
    #[serde(rename = "next_cursor", skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    #[serde(rename = "rules")]
    pub rules: models::DiskVersionRules,
    #[serde(rename = "versions_bytes")]
    pub versions_bytes: u64,
    #[serde(rename = "layers")]
    pub layers: u64,
}

impl DiskVersionPage {
    pub fn new(
        versions: Vec<models::DiskVersion>,
        rules: models::DiskVersionRules,
        versions_bytes: u64,
        layers: u64,
    ) -> DiskVersionPage {
        DiskVersionPage {
            versions,
            next_cursor: None,
            rules,
            versions_bytes,
            layers,
        }
    }
}

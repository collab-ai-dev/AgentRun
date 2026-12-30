// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiskVersionPage {
    #[serde(rename = "versions")]
    pub versions: Vec<models::DiskVersion>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
    #[serde(rename = "rules")]
    pub rules: models::DiskVersionRules,
    /// The bytes that the sandbox's disk versions hold on the node.
    #[serde(rename = "versions_bytes")]
    pub versions_bytes: u64,
    /// The layers below the running disk that keeps versions.
    #[serde(rename = "layers")]
    pub layers: u64,
}

impl DiskVersionPage {
    pub fn new(
        versions: Vec<models::DiskVersion>,
        next_cursor: Option<String>,
        rules: models::DiskVersionRules,
        versions_bytes: u64,
        layers: u64,
    ) -> DiskVersionPage {
        DiskVersionPage {
            versions,
            next_cursor,
            rules,
            versions_bytes,
            layers,
        }
    }
}

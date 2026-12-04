// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreToolkitBody {
    #[serde(rename = "description", skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "owner")]
    pub owner: models::NodeToolkitOwner,
    #[serde(rename = "pushed")]
    pub pushed: bool,
    #[serde(rename = "digest", skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(rename = "size_bytes", skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(rename = "origin", skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(rename = "error", skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl StoreToolkitBody {
    pub fn new(owner: models::NodeToolkitOwner, pushed: bool) -> StoreToolkitBody {
        StoreToolkitBody {
            description: None,
            owner,
            pushed,
            digest: None,
            size_bytes: None,
            origin: None,
            error: None,
        }
    }
}

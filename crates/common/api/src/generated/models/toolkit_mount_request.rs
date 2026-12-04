// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitMountRequest {
    #[serde(rename = "toolkit")]
    pub toolkit: String,
    #[serde(rename = "path")]
    pub path: String,
    #[serde(rename = "mode", skip_serializing_if = "Option::is_none")]
    pub mode: Option<models::ToolkitMountMode>,
}

impl ToolkitMountRequest {
    pub fn new(toolkit: String, path: String) -> ToolkitMountRequest {
        ToolkitMountRequest {
            toolkit,
            path,
            mode: None,
        }
    }
}

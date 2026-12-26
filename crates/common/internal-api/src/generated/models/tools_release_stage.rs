// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsReleaseStage {
    #[serde(rename = "origin_id", skip_serializing_if = "Option::is_none")]
    pub origin_id: Option<String>,
    #[serde(rename = "images")]
    pub images: Vec<models::ToolsImage>,
    #[serde(rename = "kernels", skip_serializing_if = "Option::is_none")]
    pub kernels: Option<Vec<models::ToolsKernel>>,
}

impl ToolsReleaseStage {
    pub fn new(images: Vec<models::ToolsImage>) -> ToolsReleaseStage {
        ToolsReleaseStage {
            origin_id: None,
            images,
            kernels: None,
        }
    }
}

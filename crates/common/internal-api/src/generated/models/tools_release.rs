// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsRelease {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "state")]
    pub state: models::ToolsReleaseState,
    #[serde(rename = "images")]
    pub images: Vec<models::ToolsImage>,
    #[serde(rename = "kernels", skip_serializing_if = "Option::is_none")]
    pub kernels: Option<Vec<models::ToolsKernel>>,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(rename = "activated", skip_serializing_if = "Option::is_none")]
    pub activated: Option<u64>,
}

impl ToolsRelease {
    pub fn new(
        name: String,
        state: models::ToolsReleaseState,
        images: Vec<models::ToolsImage>,
        created_at: i64,
    ) -> ToolsRelease {
        ToolsRelease {
            name,
            state,
            images,
            kernels: None,
            created_at,
            activated: None,
        }
    }
}

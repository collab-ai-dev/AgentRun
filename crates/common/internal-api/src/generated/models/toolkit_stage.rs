// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitStage {
    #[serde(rename = "description", skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "owner")]
    pub owner: models::NodeToolkitOwner,
    #[serde(rename = "pushed")]
    pub pushed: bool,
}

impl ToolkitStage {
    pub fn new(owner: models::NodeToolkitOwner, pushed: bool) -> ToolkitStage {
        ToolkitStage {
            description: None,
            owner,
            pushed,
        }
    }
}

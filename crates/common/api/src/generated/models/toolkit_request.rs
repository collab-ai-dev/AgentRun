// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitRequest {
    #[serde(rename = "source")]
    pub source: models::ToolkitSource,
    #[serde(rename = "format")]
    pub format: models::ToolkitFormat,
    #[serde(rename = "extract", skip_serializing_if = "Option::is_none")]
    pub extract: Option<bool>,
    #[serde(rename = "owner", skip_serializing_if = "Option::is_none")]
    pub owner: Option<models::ToolkitOwner>,
    #[serde(rename = "pushed", skip_serializing_if = "Option::is_none")]
    pub pushed: Option<bool>,
    #[serde(rename = "description", skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl ToolkitRequest {
    pub fn new(source: models::ToolkitSource, format: models::ToolkitFormat) -> ToolkitRequest {
        ToolkitRequest {
            source,
            format,
            extract: None,
            owner: None,
            pushed: None,
            description: None,
        }
    }
}

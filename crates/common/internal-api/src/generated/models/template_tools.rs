// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateTools {
    #[serde(rename = "release")]
    pub release: String,
    #[serde(rename = "image")]
    pub image: models::ToolsImage,
    #[serde(rename = "kernel", skip_serializing_if = "Option::is_none")]
    pub kernel: Option<models::ToolsKernel>,
}

impl TemplateTools {
    pub fn new(release: String, image: models::ToolsImage) -> TemplateTools {
        TemplateTools {
            release,
            image,
            kernel: None,
        }
    }
}

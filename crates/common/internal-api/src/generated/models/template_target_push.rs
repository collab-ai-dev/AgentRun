// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateTargetPush {
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "templates")]
    pub templates: Vec<models::RegisteredTemplateRef>,
    #[serde(rename = "toolkits", skip_serializing_if = "Option::is_none")]
    pub toolkits: Option<Vec<models::PushedToolkit>>,
    #[serde(rename = "tools", skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<models::ToolsImage>>,
    #[serde(rename = "kernels", skip_serializing_if = "Option::is_none")]
    pub kernels: Option<Vec<models::ToolsKernel>>,
}

impl TemplateTargetPush {
    pub fn new(
        fence: u64,
        revision: u64,
        templates: Vec<models::RegisteredTemplateRef>,
    ) -> TemplateTargetPush {
        TemplateTargetPush {
            fence,
            revision,
            templates,
            toolkits: None,
            tools: None,
            kernels: None,
        }
    }
}

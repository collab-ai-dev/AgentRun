// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCpuLabel {
    #[serde(rename = "vendor")]
    pub vendor: String,
    #[serde(rename = "family")]
    pub family: String,
    #[serde(rename = "model")]
    pub model: String,
    #[serde(rename = "meltdown", skip_serializing_if = "Option::is_none")]
    pub meltdown: Option<String>,
    #[serde(rename = "current_template")]
    pub current_template: String,
    #[serde(rename = "qualified_templates")]
    pub qualified_templates: Vec<String>,
}

impl NodeCpuLabel {
    pub fn new(
        vendor: String,
        family: String,
        model: String,
        current_template: String,
        qualified_templates: Vec<String>,
    ) -> NodeCpuLabel {
        NodeCpuLabel {
            vendor,
            family,
            model,
            meltdown: None,
            current_template,
            qualified_templates,
        }
    }
}

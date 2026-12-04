// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeClass {
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
}

impl NodeClass {
    pub fn new(restore_format: models::RestoreFormat, cpu_template: String) -> NodeClass {
        NodeClass {
            restore_format,
            cpu_template,
        }
    }
}

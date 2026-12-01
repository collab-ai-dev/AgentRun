// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSandboxExports {
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
    #[serde(rename = "exports")]
    pub exports: Vec<models::NodeExport>,
}

impl NodeSandboxExports {
    pub fn new(exports: Vec<models::NodeExport>) -> NodeSandboxExports {
        NodeSandboxExports {
            export_path: None,
            exports,
        }
    }
}

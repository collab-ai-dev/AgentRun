// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct SandboxExports {
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
    #[serde(rename = "exports")]
    pub exports: Vec<models::Export>,
}

impl SandboxExports {
    pub fn new(exports: Vec<models::Export>) -> SandboxExports {
        SandboxExports {
            export_path: None,
            exports,
        }
    }
}

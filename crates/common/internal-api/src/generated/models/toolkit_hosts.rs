// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitHosts {
    #[serde(rename = "hosts")]
    pub hosts: Vec<String>,
}

impl ToolkitHosts {
    pub fn new(hosts: Vec<String>) -> ToolkitHosts {
        ToolkitHosts { hosts }
    }
}

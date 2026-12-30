// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionReportAnswer {
    /// The sandboxes whose whole list the node is to send, with no `base`.
    #[serde(rename = "whole")]
    pub whole: Vec<String>,
}

impl DiskVersionReportAnswer {
    pub fn new(whole: Vec<String>) -> DiskVersionReportAnswer {
        DiskVersionReportAnswer { whole }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VcpusResize {
    #[serde(rename = "max_vcpus")]
    pub max_vcpus: u32,
}

impl VcpusResize {
    pub fn new(max_vcpus: u32) -> VcpusResize {
        VcpusResize { max_vcpus }
    }
}

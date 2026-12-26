// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateVmShape {
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "memory_mib")]
    pub memory_mib: u64,
}

impl TemplateVmShape {
    pub fn new(vcpus: u32, memory_mib: u64) -> TemplateVmShape {
        TemplateVmShape { vcpus, memory_mib }
    }
}

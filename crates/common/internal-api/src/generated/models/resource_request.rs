// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceRequest {
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "disk_mib")]
    pub disk_mib: u64,
    /// What the scratch disks are charged beside the root's disk, each rounded up to whole GiB. Absent where the sandbox has none.
    #[serde(rename = "scratch_mib", skip_serializing_if = "Option::is_none")]
    pub scratch_mib: Option<u64>,
}

impl ResourceRequest {
    pub fn new(vcpus: u32, mem_mib: u64, disk_mib: u64) -> ResourceRequest {
        ResourceRequest {
            vcpus,
            mem_mib,
            disk_mib,
            scratch_mib: None,
        }
    }
}

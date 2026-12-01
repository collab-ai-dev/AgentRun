// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// SandboxDiagnosticsInstance : What the sandbox was sold as when its node stored the sample. It stays with the sample, because a sandbox's own record is gone soon after it ends.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxDiagnosticsInstance {
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "disk_mib")]
    pub disk_mib: u64,
    #[serde(rename = "class")]
    pub class: models::SandboxClass,
    #[serde(rename = "template_ref")]
    pub template_ref: String,
}

impl SandboxDiagnosticsInstance {
    /// What the sandbox was sold as when its node stored the sample. It stays with the sample, because a sandbox's own record is gone soon after it ends.
    pub fn new(
        vcpus: u32,
        mem_mib: u64,
        disk_mib: u64,
        class: models::SandboxClass,
        template_ref: String,
    ) -> SandboxDiagnosticsInstance {
        SandboxDiagnosticsInstance {
            vcpus,
            mem_mib,
            disk_mib,
            class,
            template_ref,
        }
    }
}

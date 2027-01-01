// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsKernel {
    #[serde(rename = "architecture")]
    pub architecture: Architecture,
    #[serde(rename = "backend")]
    pub backend: Backend,
    #[serde(rename = "virt")]
    pub virt: models::Virt,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "release")]
    pub release: String,
    #[serde(rename = "switcher_revision", skip_serializing_if = "Option::is_none")]
    pub switcher_revision: Option<u32>,
    /// The physical copy the release's upload wrote at the cell's durable origin (`objects/<digest>.<copy>`): a node that does not hold the kernel fetches it there. Absent, a node boots the kernel only from its own pool.
    #[serde(rename = "copy", skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
}

impl ToolsKernel {
    pub fn new(
        architecture: Architecture,
        backend: Backend,
        virt: models::Virt,
        digest: String,
        size_bytes: u64,
        release: String,
    ) -> ToolsKernel {
        ToolsKernel {
            architecture,
            backend,
            virt,
            digest,
            size_bytes,
            release,
            switcher_revision: None,
            copy: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Architecture {
    #[serde(rename = "x86_64")]
    X8664,
    #[serde(rename = "aarch64")]
    Aarch64,
}

impl Default for Architecture {
    fn default() -> Architecture {
        Self::X8664
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Backend {
    #[serde(rename = "firecracker")]
    Firecracker,
    #[serde(rename = "cloud-hv")]
    CloudHv,
}

impl Default for Backend {
    fn default() -> Backend {
        Self::Firecracker
    }
}

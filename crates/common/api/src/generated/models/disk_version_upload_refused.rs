// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionUploadRefused : Why the durable copy of a version was not made: the version stays `local`.
/// Why the durable copy of a version was not made: the version stays `local`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiskVersionUploadRefused {
    #[serde(rename = "over_quota")]
    OverQuota,
    #[serde(rename = "failed")]
    Failed,
}

impl std::fmt::Display for DiskVersionUploadRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::OverQuota => write!(f, "over_quota"),
            Self::Failed => write!(f, "failed"),
        }
    }
}

impl Default for DiskVersionUploadRefused {
    fn default() -> DiskVersionUploadRefused {
        Self::OverQuota
    }
}

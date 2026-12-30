// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArtifactKind {
    #[serde(rename = "rootfs")]
    Rootfs,
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "toolkit")]
    Toolkit,
    #[serde(rename = "disk_version")]
    DiskVersion,
}

impl std::fmt::Display for ArtifactKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Rootfs => write!(f, "rootfs"),
            Self::Snapshot => write!(f, "snapshot"),
            Self::Toolkit => write!(f, "toolkit"),
            Self::DiskVersion => write!(f, "disk_version"),
        }
    }
}

impl Default for ArtifactKind {
    fn default() -> ArtifactKind {
        Self::Rootfs
    }
}

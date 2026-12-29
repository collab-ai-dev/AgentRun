// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionState : `lost`: no run of the version's node is admitted, and the version is not durable. It is computed as the row is read.
/// `lost`: no run of the version's node is admitted, and the version is not durable. It is computed as the row is read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiskVersionState {
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "uploading")]
    Uploading,
    #[serde(rename = "durable")]
    Durable,
    #[serde(rename = "ended")]
    Ended,
    #[serde(rename = "lost")]
    Lost,
}

impl std::fmt::Display for DiskVersionState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Local => write!(f, "local"),
            Self::Uploading => write!(f, "uploading"),
            Self::Durable => write!(f, "durable"),
            Self::Ended => write!(f, "ended"),
            Self::Lost => write!(f, "lost"),
        }
    }
}

impl Default for DiskVersionState {
    fn default() -> DiskVersionState {
        Self::Local
    }
}

// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DiskVersionState : The durability of a version that is there; `ended`: a delete, an end time or the end of its sandbox took it; `lost`: its node left the cell and had the only copy.
/// The durability of a version that is there; `ended`: a delete, an end time or the end of its sandbox took it; `lost`: its node left the cell and had the only copy.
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

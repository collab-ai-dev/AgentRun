// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum MountSnapshotPolicy {
    #[serde(rename = "excluded")]
    Excluded,
    #[serde(rename = "read_only")]
    ReadOnly,
}

impl std::fmt::Display for MountSnapshotPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Excluded => write!(f, "excluded"),
            Self::ReadOnly => write!(f, "read_only"),
        }
    }
}

impl Default for MountSnapshotPolicy {
    fn default() -> MountSnapshotPolicy {
        Self::Excluded
    }
}

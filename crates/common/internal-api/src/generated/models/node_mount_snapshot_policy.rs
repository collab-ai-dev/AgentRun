// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeMountSnapshotPolicy {
    #[serde(rename = "excluded")]
    Excluded,
    #[serde(rename = "read_only")]
    ReadOnly,
}

impl std::fmt::Display for NodeMountSnapshotPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Excluded => write!(f, "excluded"),
            Self::ReadOnly => write!(f, "read_only"),
        }
    }
}

impl Default for NodeMountSnapshotPolicy {
    fn default() -> NodeMountSnapshotPolicy {
        Self::Excluded
    }
}

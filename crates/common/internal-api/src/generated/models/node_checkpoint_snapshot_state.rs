// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeCheckpointSnapshotState {
    #[serde(rename = "not_created")]
    NotCreated,
    #[serde(rename = "created")]
    Created,
    #[serde(rename = "indeterminate")]
    Indeterminate,
}

impl std::fmt::Display for NodeCheckpointSnapshotState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NotCreated => write!(f, "not_created"),
            Self::Created => write!(f, "created"),
            Self::Indeterminate => write!(f, "indeterminate"),
        }
    }
}

impl Default for NodeCheckpointSnapshotState {
    fn default() -> NodeCheckpointSnapshotState {
        Self::NotCreated
    }
}

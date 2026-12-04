// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeCheckpointParentState {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "stopped")]
    Stopped,
    #[serde(rename = "indeterminate")]
    Indeterminate,
}

impl std::fmt::Display for NodeCheckpointParentState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Running => write!(f, "running"),
            Self::Stopped => write!(f, "stopped"),
            Self::Indeterminate => write!(f, "indeterminate"),
        }
    }
}

impl Default for NodeCheckpointParentState {
    fn default() -> NodeCheckpointParentState {
        Self::Running
    }
}

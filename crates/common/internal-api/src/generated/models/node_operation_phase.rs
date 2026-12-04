// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeOperationPhase {
    #[serde(rename = "prepared")]
    Prepared,
    #[serde(rename = "checkpointing")]
    Checkpointing,
    #[serde(rename = "sealed")]
    Sealed,
    #[serde(rename = "restoring")]
    Restoring,
    #[serde(rename = "applied")]
    Applied,
    #[serde(rename = "failed")]
    Failed,
}

impl std::fmt::Display for NodeOperationPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Prepared => write!(f, "prepared"),
            Self::Checkpointing => write!(f, "checkpointing"),
            Self::Sealed => write!(f, "sealed"),
            Self::Restoring => write!(f, "restoring"),
            Self::Applied => write!(f, "applied"),
            Self::Failed => write!(f, "failed"),
        }
    }
}

impl Default for NodeOperationPhase {
    fn default() -> NodeOperationPhase {
        Self::Prepared
    }
}

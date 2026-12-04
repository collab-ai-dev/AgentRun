// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum OperationPhase {
    #[serde(rename = "validating")]
    Validating,
    #[serde(rename = "checkpointing")]
    Checkpointing,
    #[serde(rename = "distributing")]
    Distributing,
    #[serde(rename = "finalizing")]
    Finalizing,
}

impl std::fmt::Display for OperationPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Validating => write!(f, "validating"),
            Self::Checkpointing => write!(f, "checkpointing"),
            Self::Distributing => write!(f, "distributing"),
            Self::Finalizing => write!(f, "finalizing"),
        }
    }
}

impl Default for OperationPhase {
    fn default() -> OperationPhase {
        Self::Validating
    }
}

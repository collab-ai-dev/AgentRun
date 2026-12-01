// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkBindingPhase {
    #[serde(rename = "preparing")]
    Preparing,
    #[serde(rename = "transferring")]
    Transferring,
    #[serde(rename = "applied")]
    Applied,
    #[serde(rename = "closing")]
    Closing,
    #[serde(rename = "closed")]
    Closed,
}

impl std::fmt::Display for NetworkBindingPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Preparing => write!(f, "preparing"),
            Self::Transferring => write!(f, "transferring"),
            Self::Applied => write!(f, "applied"),
            Self::Closing => write!(f, "closing"),
            Self::Closed => write!(f, "closed"),
        }
    }
}

impl Default for NetworkBindingPhase {
    fn default() -> NetworkBindingPhase {
        Self::Preparing
    }
}

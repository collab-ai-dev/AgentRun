// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeCreateOutcome {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "rejected")]
    Rejected,
}

impl std::fmt::Display for NodeCreateOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ready => write!(f, "ready"),
            Self::Rejected => write!(f, "rejected"),
        }
    }
}

impl Default for NodeCreateOutcome {
    fn default() -> NodeCreateOutcome {
        Self::Ready
    }
}

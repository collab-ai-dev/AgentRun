// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeCancelCreateOutcome {
    #[serde(rename = "ended")]
    Ended,
    #[serde(rename = "ready")]
    Ready,
}

impl std::fmt::Display for NodeCancelCreateOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ended => write!(f, "ended"),
            Self::Ready => write!(f, "ready"),
        }
    }
}

impl Default for NodeCancelCreateOutcome {
    fn default() -> NodeCancelCreateOutcome {
        Self::Ended
    }
}

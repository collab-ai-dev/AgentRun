// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeMaterializeOutcome {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "rejected")]
    Rejected,
    #[serde(rename = "indeterminate")]
    Indeterminate,
}

impl std::fmt::Display for NodeMaterializeOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ready => write!(f, "ready"),
            Self::Rejected => write!(f, "rejected"),
            Self::Indeterminate => write!(f, "indeterminate"),
        }
    }
}

impl Default for NodeMaterializeOutcome {
    fn default() -> NodeMaterializeOutcome {
        Self::Ready
    }
}

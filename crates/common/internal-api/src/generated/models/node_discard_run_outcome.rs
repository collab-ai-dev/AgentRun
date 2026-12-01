// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeDiscardRunOutcome {
    #[serde(rename = "discarded")]
    Discarded,
    #[serde(rename = "already_ended")]
    AlreadyEnded,
    #[serde(rename = "stale")]
    Stale,
}

impl std::fmt::Display for NodeDiscardRunOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Discarded => write!(f, "discarded"),
            Self::AlreadyEnded => write!(f, "already_ended"),
            Self::Stale => write!(f, "stale"),
        }
    }
}

impl Default for NodeDiscardRunOutcome {
    fn default() -> NodeDiscardRunOutcome {
        Self::Discarded
    }
}

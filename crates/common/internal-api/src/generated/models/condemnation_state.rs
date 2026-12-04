// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CondemnationState {
    #[serde(rename = "recorded")]
    Recorded,
    #[serde(rename = "decided")]
    Decided,
    #[serde(rename = "purged")]
    Purged,
}

impl std::fmt::Display for CondemnationState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Recorded => write!(f, "recorded"),
            Self::Decided => write!(f, "decided"),
            Self::Purged => write!(f, "purged"),
        }
    }
}

impl Default for CondemnationState {
    fn default() -> CondemnationState {
        Self::Recorded
    }
}

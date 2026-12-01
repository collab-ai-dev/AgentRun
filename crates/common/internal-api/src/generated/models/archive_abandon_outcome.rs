// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArchiveAbandonOutcome {
    #[serde(rename = "committed")]
    Committed,
    #[serde(rename = "abandoned")]
    Abandoned,
}

impl std::fmt::Display for ArchiveAbandonOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Committed => write!(f, "committed"),
            Self::Abandoned => write!(f, "abandoned"),
        }
    }
}

impl Default for ArchiveAbandonOutcome {
    fn default() -> ArchiveAbandonOutcome {
        Self::Committed
    }
}

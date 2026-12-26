// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArchiveCommitOutcome {
    #[serde(rename = "committed")]
    Committed,
    #[serde(rename = "superseded")]
    Superseded,
    #[serde(rename = "deleted")]
    Deleted,
    #[serde(rename = "abandoned")]
    Abandoned,
    #[serde(rename = "expired")]
    Expired,
    #[serde(rename = "refused")]
    Refused,
    #[serde(rename = "stale_copies")]
    StaleCopies,
}

impl std::fmt::Display for ArchiveCommitOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Committed => write!(f, "committed"),
            Self::Superseded => write!(f, "superseded"),
            Self::Deleted => write!(f, "deleted"),
            Self::Abandoned => write!(f, "abandoned"),
            Self::Expired => write!(f, "expired"),
            Self::Refused => write!(f, "refused"),
            Self::StaleCopies => write!(f, "stale_copies"),
        }
    }
}

impl Default for ArchiveCommitOutcome {
    fn default() -> ArchiveCommitOutcome {
        Self::Committed
    }
}

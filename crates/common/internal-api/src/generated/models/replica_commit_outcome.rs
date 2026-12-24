// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ReplicaCommitOutcome {
    #[serde(rename = "committed")]
    Committed,
    #[serde(rename = "stale")]
    Stale,
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "superseded")]
    Superseded,
    #[serde(rename = "deleted")]
    Deleted,
    #[serde(rename = "stale_copies")]
    StaleCopies,
}

impl std::fmt::Display for ReplicaCommitOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Committed => write!(f, "committed"),
            Self::Stale => write!(f, "stale"),
            Self::Pending => write!(f, "pending"),
            Self::Superseded => write!(f, "superseded"),
            Self::Deleted => write!(f, "deleted"),
            Self::StaleCopies => write!(f, "stale_copies"),
        }
    }
}

impl Default for ReplicaCommitOutcome {
    fn default() -> ReplicaCommitOutcome {
        Self::Committed
    }
}

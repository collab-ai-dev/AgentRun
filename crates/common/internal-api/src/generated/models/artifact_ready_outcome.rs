// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArtifactReadyOutcome {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "stale_copies")]
    StaleCopies,
}

impl std::fmt::Display for ArtifactReadyOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ready => write!(f, "ready"),
            Self::StaleCopies => write!(f, "stale_copies"),
        }
    }
}

impl Default for ArtifactReadyOutcome {
    fn default() -> ArtifactReadyOutcome {
        Self::Ready
    }
}

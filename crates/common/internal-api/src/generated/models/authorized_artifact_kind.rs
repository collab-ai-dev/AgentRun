// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum AuthorizedArtifactKind {
    #[serde(rename = "sealed")]
    Sealed,
    #[serde(rename = "committed")]
    Committed,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "held")]
    Held,
}

impl std::fmt::Display for AuthorizedArtifactKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Sealed => write!(f, "sealed"),
            Self::Committed => write!(f, "committed"),
            Self::Ready => write!(f, "ready"),
            Self::Held => write!(f, "held"),
        }
    }
}

impl Default for AuthorizedArtifactKind {
    fn default() -> AuthorizedArtifactKind {
        Self::Sealed
    }
}

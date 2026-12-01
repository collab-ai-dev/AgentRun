// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArtifactState {
    #[serde(rename = "staging")]
    Staging,
    #[serde(rename = "sealed")]
    Sealed,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "deleting")]
    Deleting,
    #[serde(rename = "purging")]
    Purging,
    #[serde(rename = "purged")]
    Purged,
}

impl std::fmt::Display for ArtifactState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Staging => write!(f, "staging"),
            Self::Sealed => write!(f, "sealed"),
            Self::Ready => write!(f, "ready"),
            Self::Deleting => write!(f, "deleting"),
            Self::Purging => write!(f, "purging"),
            Self::Purged => write!(f, "purged"),
        }
    }
}

impl Default for ArtifactState {
    fn default() -> ArtifactState {
        Self::Staging
    }
}

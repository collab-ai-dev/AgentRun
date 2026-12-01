// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArtifactProgressState {
    #[serde(rename = "building")]
    Building,
    #[serde(rename = "sealed")]
    Sealed,
    #[serde(rename = "publishing")]
    Publishing,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "publication_failed")]
    PublicationFailed,
}

impl std::fmt::Display for ArtifactProgressState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Building => write!(f, "building"),
            Self::Sealed => write!(f, "sealed"),
            Self::Publishing => write!(f, "publishing"),
            Self::Ready => write!(f, "ready"),
            Self::PublicationFailed => write!(f, "publication_failed"),
        }
    }
}

impl Default for ArtifactProgressState {
    fn default() -> ArtifactProgressState {
        Self::Building
    }
}

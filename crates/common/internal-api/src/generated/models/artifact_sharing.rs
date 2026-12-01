// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArtifactSharing {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "grants")]
    Grants,
    #[serde(rename = "publish")]
    Publish,
}

impl std::fmt::Display for ArtifactSharing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::None => write!(f, "none"),
            Self::Grants => write!(f, "grants"),
            Self::Publish => write!(f, "publish"),
        }
    }
}

impl Default for ArtifactSharing {
    fn default() -> ArtifactSharing {
        Self::None
    }
}

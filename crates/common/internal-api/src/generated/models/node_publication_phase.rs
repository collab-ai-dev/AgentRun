// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodePublicationPhase {
    #[serde(rename = "local_checkpoint_sealed")]
    LocalCheckpointSealed,
    #[serde(rename = "encoding")]
    Encoding,
    #[serde(rename = "encoded")]
    Encoded,
    #[serde(rename = "uploading")]
    Uploading,
    #[serde(rename = "published")]
    Published,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "cancelled")]
    Cancelled,
}

impl std::fmt::Display for NodePublicationPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::LocalCheckpointSealed => write!(f, "local_checkpoint_sealed"),
            Self::Encoding => write!(f, "encoding"),
            Self::Encoded => write!(f, "encoded"),
            Self::Uploading => write!(f, "uploading"),
            Self::Published => write!(f, "published"),
            Self::Failed => write!(f, "failed"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl Default for NodePublicationPhase {
    fn default() -> NodePublicationPhase {
        Self::LocalCheckpointSealed
    }
}

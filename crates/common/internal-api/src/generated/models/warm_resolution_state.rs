// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum WarmResolutionState {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "snapshot_not_ready")]
    SnapshotNotReady,
    #[serde(rename = "snapshot_not_restorable")]
    SnapshotNotRestorable,
    #[serde(rename = "template_unavailable")]
    TemplateUnavailable,
}

impl std::fmt::Display for WarmResolutionState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ready => write!(f, "ready"),
            Self::SnapshotNotReady => write!(f, "snapshot_not_ready"),
            Self::SnapshotNotRestorable => write!(f, "snapshot_not_restorable"),
            Self::TemplateUnavailable => write!(f, "template_unavailable"),
        }
    }
}

impl Default for WarmResolutionState {
    fn default() -> WarmResolutionState {
        Self::Ready
    }
}

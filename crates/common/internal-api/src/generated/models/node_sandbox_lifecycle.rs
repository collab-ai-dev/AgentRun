// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeSandboxLifecycle {
    #[serde(rename = "creating")]
    Creating,
    #[serde(rename = "creating_from_artifact")]
    CreatingFromArtifact,
    #[serde(rename = "warm")]
    Warm,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "snapshotting")]
    Snapshotting,
    #[serde(rename = "pausing")]
    Pausing,
    #[serde(rename = "paused_local_ready")]
    PausedLocalReady,
    #[serde(rename = "resuming")]
    Resuming,
    #[serde(rename = "forking")]
    Forking,
    #[serde(rename = "rolling_back")]
    RollingBack,
    #[serde(rename = "killing")]
    Killing,
    #[serde(rename = "archiving")]
    Archiving,
    #[serde(rename = "quarantined")]
    Quarantined,
    #[serde(rename = "terminal_local")]
    TerminalLocal,
}

impl std::fmt::Display for NodeSandboxLifecycle {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Creating => write!(f, "creating"),
            Self::CreatingFromArtifact => write!(f, "creating_from_artifact"),
            Self::Warm => write!(f, "warm"),
            Self::Running => write!(f, "running"),
            Self::Snapshotting => write!(f, "snapshotting"),
            Self::Pausing => write!(f, "pausing"),
            Self::PausedLocalReady => write!(f, "paused_local_ready"),
            Self::Resuming => write!(f, "resuming"),
            Self::Forking => write!(f, "forking"),
            Self::RollingBack => write!(f, "rolling_back"),
            Self::Killing => write!(f, "killing"),
            Self::Archiving => write!(f, "archiving"),
            Self::Quarantined => write!(f, "quarantined"),
            Self::TerminalLocal => write!(f, "terminal_local"),
        }
    }
}

impl Default for NodeSandboxLifecycle {
    fn default() -> NodeSandboxLifecycle {
        Self::Creating
    }
}

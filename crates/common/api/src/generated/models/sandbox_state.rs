// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxState : One public state of a sandbox.
/// One public state of a sandbox.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SandboxState {
    #[serde(rename = "creating")]
    Creating,
    #[serde(rename = "restoring")]
    Restoring,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "snapshotting")]
    Snapshotting,
    #[serde(rename = "forking")]
    Forking,
    #[serde(rename = "pausing")]
    Pausing,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "archiving")]
    Archiving,
    #[serde(rename = "resuming")]
    Resuming,
    #[serde(rename = "rolling_back")]
    RollingBack,
    #[serde(rename = "killing")]
    Killing,
    #[serde(rename = "quarantined")]
    Quarantined,
}

impl std::fmt::Display for SandboxState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Creating => write!(f, "creating"),
            Self::Restoring => write!(f, "restoring"),
            Self::Running => write!(f, "running"),
            Self::Snapshotting => write!(f, "snapshotting"),
            Self::Forking => write!(f, "forking"),
            Self::Pausing => write!(f, "pausing"),
            Self::Paused => write!(f, "paused"),
            Self::Archiving => write!(f, "archiving"),
            Self::Resuming => write!(f, "resuming"),
            Self::RollingBack => write!(f, "rolling_back"),
            Self::Killing => write!(f, "killing"),
            Self::Quarantined => write!(f, "quarantined"),
        }
    }
}

impl Default for SandboxState {
    fn default() -> SandboxState {
        Self::Creating
    }
}

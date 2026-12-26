// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ArchiveFailure {
    #[serde(rename = "publication_failed")]
    PublicationFailed,
    #[serde(rename = "resumed")]
    Resumed,
    #[serde(rename = "sandbox_ended")]
    SandboxEnded,
    #[serde(rename = "expired")]
    Expired,
    #[serde(rename = "not_converging")]
    NotConverging,
    #[serde(rename = "target_failed")]
    TargetFailed,
}

impl std::fmt::Display for ArchiveFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::PublicationFailed => write!(f, "publication_failed"),
            Self::Resumed => write!(f, "resumed"),
            Self::SandboxEnded => write!(f, "sandbox_ended"),
            Self::Expired => write!(f, "expired"),
            Self::NotConverging => write!(f, "not_converging"),
            Self::TargetFailed => write!(f, "target_failed"),
        }
    }
}

impl Default for ArchiveFailure {
    fn default() -> ArchiveFailure {
        Self::PublicationFailed
    }
}

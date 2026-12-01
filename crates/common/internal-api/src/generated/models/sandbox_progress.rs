// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SandboxProgress {
    #[serde(rename = "running_source")]
    RunningSource,
    #[serde(rename = "archive_committed")]
    ArchiveCommitted,
}

impl std::fmt::Display for SandboxProgress {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::RunningSource => write!(f, "running_source"),
            Self::ArchiveCommitted => write!(f, "archive_committed"),
        }
    }
}

impl Default for SandboxProgress {
    fn default() -> SandboxProgress {
        Self::RunningSource
    }
}

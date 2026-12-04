// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum MigrationStep {
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "restoring")]
    Restoring,
    #[serde(rename = "done")]
    Done,
}

impl std::fmt::Display for MigrationStep {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Queued => write!(f, "queued"),
            Self::Restoring => write!(f, "restoring"),
            Self::Done => write!(f, "done"),
        }
    }
}

impl Default for MigrationStep {
    fn default() -> MigrationStep {
        Self::Queued
    }
}

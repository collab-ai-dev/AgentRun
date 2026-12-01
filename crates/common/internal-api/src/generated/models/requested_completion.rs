// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum RequestedCompletion {
    #[serde(rename = "archive_committed")]
    ArchiveCommitted,
    #[serde(rename = "children_terminal")]
    ChildrenTerminal,
    #[serde(rename = "children_terminal_and_artifact_ready")]
    ChildrenTerminalAndArtifactReady,
    #[serde(rename = "artifact_ready")]
    ArtifactReady,
    #[serde(rename = "template_registered")]
    TemplateRegistered,
    #[serde(rename = "migration_settled")]
    MigrationSettled,
}

impl std::fmt::Display for RequestedCompletion {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::ArchiveCommitted => write!(f, "archive_committed"),
            Self::ChildrenTerminal => write!(f, "children_terminal"),
            Self::ChildrenTerminalAndArtifactReady => {
                write!(f, "children_terminal_and_artifact_ready")
            }
            Self::ArtifactReady => write!(f, "artifact_ready"),
            Self::TemplateRegistered => write!(f, "template_registered"),
            Self::MigrationSettled => write!(f, "migration_settled"),
        }
    }
}

impl Default for RequestedCompletion {
    fn default() -> RequestedCompletion {
        Self::ArchiveCommitted
    }
}

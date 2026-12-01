// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum PauseKind {
    #[serde(rename = "memory")]
    Memory,
    #[serde(rename = "filesystem_only")]
    FilesystemOnly,
}

impl std::fmt::Display for PauseKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Memory => write!(f, "memory"),
            Self::FilesystemOnly => write!(f, "filesystem_only"),
        }
    }
}

impl Default for PauseKind {
    fn default() -> PauseKind {
        Self::Memory
    }
}

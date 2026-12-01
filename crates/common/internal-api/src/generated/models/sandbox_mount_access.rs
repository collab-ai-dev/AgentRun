// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SandboxMountAccess {
    #[serde(rename = "read_only")]
    ReadOnly,
    #[serde(rename = "exclusive")]
    Exclusive,
    #[serde(rename = "shared_write")]
    SharedWrite,
}

impl std::fmt::Display for SandboxMountAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::ReadOnly => write!(f, "read_only"),
            Self::Exclusive => write!(f, "exclusive"),
            Self::SharedWrite => write!(f, "shared_write"),
        }
    }
}

impl Default for SandboxMountAccess {
    fn default() -> SandboxMountAccess {
        Self::ReadOnly
    }
}

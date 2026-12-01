// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SandboxSentryLauncher {
    #[serde(rename = "agent")]
    Agent,
    #[serde(rename = "oci")]
    Oci,
}

impl std::fmt::Display for SandboxSentryLauncher {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Agent => write!(f, "agent"),
            Self::Oci => write!(f, "oci"),
        }
    }
}

impl Default for SandboxSentryLauncher {
    fn default() -> SandboxSentryLauncher {
        Self::Agent
    }
}

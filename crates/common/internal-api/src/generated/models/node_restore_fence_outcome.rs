// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeRestoreFenceOutcome {
    #[serde(rename = "restoring")]
    Restoring,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "fenced")]
    Fenced,
}

impl std::fmt::Display for NodeRestoreFenceOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Restoring => write!(f, "restoring"),
            Self::Running => write!(f, "running"),
            Self::Failed => write!(f, "failed"),
            Self::Fenced => write!(f, "fenced"),
        }
    }
}

impl Default for NodeRestoreFenceOutcome {
    fn default() -> NodeRestoreFenceOutcome {
        Self::Restoring
    }
}

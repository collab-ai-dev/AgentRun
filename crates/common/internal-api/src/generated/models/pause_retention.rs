// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum PauseRetention {
    #[serde(rename = "archived")]
    Archived,
    #[serde(rename = "node_local")]
    NodeLocal,
}

impl std::fmt::Display for PauseRetention {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Archived => write!(f, "archived"),
            Self::NodeLocal => write!(f, "node_local"),
        }
    }
}

impl Default for PauseRetention {
    fn default() -> PauseRetention {
        Self::Archived
    }
}

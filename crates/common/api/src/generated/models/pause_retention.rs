// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum PauseRetention {
    #[serde(rename = "node_local")]
    NodeLocal,
    #[serde(rename = "archived")]
    Archived,
}

impl std::fmt::Display for PauseRetention {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NodeLocal => write!(f, "node_local"),
            Self::Archived => write!(f, "archived"),
        }
    }
}

impl Default for PauseRetention {
    fn default() -> PauseRetention {
        Self::NodeLocal
    }
}

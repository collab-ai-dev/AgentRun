// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum WarmTemplateKind {
    #[serde(rename = "latest")]
    Latest,
    #[serde(rename = "ready_snapshot")]
    ReadySnapshot,
}

impl std::fmt::Display for WarmTemplateKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Latest => write!(f, "latest"),
            Self::ReadySnapshot => write!(f, "ready_snapshot"),
        }
    }
}

impl Default for WarmTemplateKind {
    fn default() -> WarmTemplateKind {
        Self::Latest
    }
}

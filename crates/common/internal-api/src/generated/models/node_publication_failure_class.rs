// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodePublicationFailureClass {
    #[serde(rename = "retryable")]
    Retryable,
    #[serde(rename = "blocked")]
    Blocked,
    #[serde(rename = "terminal")]
    Terminal,
}

impl std::fmt::Display for NodePublicationFailureClass {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Retryable => write!(f, "retryable"),
            Self::Blocked => write!(f, "blocked"),
            Self::Terminal => write!(f, "terminal"),
        }
    }
}

impl Default for NodePublicationFailureClass {
    fn default() -> NodePublicationFailureClass {
        Self::Retryable
    }
}

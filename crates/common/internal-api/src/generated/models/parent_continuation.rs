// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ParentContinuation {
    #[serde(rename = "continued")]
    Continued,
    #[serde(rename = "replaced")]
    Replaced,
}

impl std::fmt::Display for ParentContinuation {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Continued => write!(f, "continued"),
            Self::Replaced => write!(f, "replaced"),
        }
    }
}

impl Default for ParentContinuation {
    fn default() -> ParentContinuation {
        Self::Continued
    }
}

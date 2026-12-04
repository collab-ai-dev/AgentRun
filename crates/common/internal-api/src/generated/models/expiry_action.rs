// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ExpiryAction {
    #[serde(rename = "kill")]
    Kill,
    #[serde(rename = "pause")]
    Pause,
}

impl std::fmt::Display for ExpiryAction {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Kill => write!(f, "kill"),
            Self::Pause => write!(f, "pause"),
        }
    }
}

impl Default for ExpiryAction {
    fn default() -> ExpiryAction {
        Self::Kill
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum EgressMode {
    #[serde(rename = "native")]
    Native,
}

impl std::fmt::Display for EgressMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Native => write!(f, "native"),
        }
    }
}

impl Default for EgressMode {
    fn default() -> EgressMode {
        Self::Native
    }
}

// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ResumePlacement {
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "any")]
    Any,
}

impl std::fmt::Display for ResumePlacement {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Local => write!(f, "local"),
            Self::Any => write!(f, "any"),
        }
    }
}

impl Default for ResumePlacement {
    fn default() -> ResumePlacement {
        Self::Local
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ApplicationStart {
    #[serde(rename = "restored")]
    Restored,
    #[serde(rename = "started")]
    Started,
    #[serde(rename = "none")]
    None,
}

impl std::fmt::Display for ApplicationStart {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Restored => write!(f, "restored"),
            Self::Started => write!(f, "started"),
            Self::None => write!(f, "none"),
        }
    }
}

impl Default for ApplicationStart {
    fn default() -> ApplicationStart {
        Self::Restored
    }
}

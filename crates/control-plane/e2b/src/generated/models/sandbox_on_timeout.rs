// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SandboxOnTimeout {
    #[serde(rename = "kill")]
    Kill,
    #[serde(rename = "pause")]
    Pause,
}

impl std::fmt::Display for SandboxOnTimeout {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Kill => write!(f, "kill"),
            Self::Pause => write!(f, "pause"),
        }
    }
}

impl Default for SandboxOnTimeout {
    fn default() -> SandboxOnTimeout {
        Self::Kill
    }
}

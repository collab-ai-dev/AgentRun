// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SandboxClass {
    #[serde(rename = "latency_sensitive")]
    LatencySensitive,
    #[serde(rename = "best_effort")]
    BestEffort,
}

impl std::fmt::Display for SandboxClass {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::LatencySensitive => write!(f, "latency_sensitive"),
            Self::BestEffort => write!(f, "best_effort"),
        }
    }
}

impl Default for SandboxClass {
    fn default() -> SandboxClass {
        Self::LatencySensitive
    }
}

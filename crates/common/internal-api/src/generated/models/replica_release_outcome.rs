// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ReplicaReleaseOutcome {
    #[serde(rename = "released")]
    Released,
    #[serde(rename = "superseded")]
    Superseded,
}

impl std::fmt::Display for ReplicaReleaseOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Released => write!(f, "released"),
            Self::Superseded => write!(f, "superseded"),
        }
    }
}

impl Default for ReplicaReleaseOutcome {
    fn default() -> ReplicaReleaseOutcome {
        Self::Released
    }
}

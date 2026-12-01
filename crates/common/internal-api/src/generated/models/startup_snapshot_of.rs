// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum StartupSnapshotOf {
    #[serde(rename = "source")]
    Source,
    #[serde(rename = "version")]
    Version,
}

impl std::fmt::Display for StartupSnapshotOf {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Source => write!(f, "source"),
            Self::Version => write!(f, "version"),
        }
    }
}

impl Default for StartupSnapshotOf {
    fn default() -> StartupSnapshotOf {
        Self::Source
    }
}

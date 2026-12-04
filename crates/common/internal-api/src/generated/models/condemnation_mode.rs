// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CondemnationMode {
    #[serde(rename = "dry_run")]
    DryRun,
    #[serde(rename = "observe")]
    Observe,
    #[serde(rename = "enforce")]
    Enforce,
}

impl std::fmt::Display for CondemnationMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::DryRun => write!(f, "dry_run"),
            Self::Observe => write!(f, "observe"),
            Self::Enforce => write!(f, "enforce"),
        }
    }
}

impl Default for CondemnationMode {
    fn default() -> CondemnationMode {
        Self::DryRun
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum HandoffOutcome {
    #[serde(rename = "running_on_target")]
    RunningOnTarget,
    #[serde(rename = "paused_on_target")]
    PausedOnTarget,
    #[serde(rename = "running_on_source")]
    RunningOnSource,
    #[serde(rename = "paused_on_source")]
    PausedOnSource,
    #[serde(rename = "archived")]
    Archived,
    #[serde(rename = "ended")]
    Ended,
}

impl std::fmt::Display for HandoffOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::RunningOnTarget => write!(f, "running_on_target"),
            Self::PausedOnTarget => write!(f, "paused_on_target"),
            Self::RunningOnSource => write!(f, "running_on_source"),
            Self::PausedOnSource => write!(f, "paused_on_source"),
            Self::Archived => write!(f, "archived"),
            Self::Ended => write!(f, "ended"),
        }
    }
}

impl Default for HandoffOutcome {
    fn default() -> HandoffOutcome {
        Self::RunningOnTarget
    }
}

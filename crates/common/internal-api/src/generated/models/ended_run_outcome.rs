// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// EndedRunOutcome : `settled`: no anchor names the run any more. `pending`: a restore of the sandbox is assigned and decides first; the node asks again.
/// `settled`: no anchor names the run any more. `pending`: a restore of the sandbox is assigned and decides first; the node asks again.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum EndedRunOutcome {
    #[serde(rename = "settled")]
    Settled,
    #[serde(rename = "pending")]
    Pending,
}

impl std::fmt::Display for EndedRunOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Settled => write!(f, "settled"),
            Self::Pending => write!(f, "pending"),
        }
    }
}

impl Default for EndedRunOutcome {
    fn default() -> EndedRunOutcome {
        Self::Settled
    }
}

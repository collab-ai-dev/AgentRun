// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// NodeTakeOutcome : `taken`: a sandbox was handed over. `no_warm`: no idle stock of the key served the take. `rejected`: the take was refused, and nothing was picked. `failed`: the take had picked its stock and failed, and that stock is gone with it: `stock` names it and says whether it ended. A repeat of the take answers the same and picks no other.
/// `taken`: a sandbox was handed over. `no_warm`: no idle stock of the key served the take. `rejected`: the take was refused, and nothing was picked. `failed`: the take had picked its stock and failed, and that stock is gone with it: `stock` names it and says whether it ended. A repeat of the take answers the same and picks no other.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeTakeOutcome {
    #[serde(rename = "taken")]
    Taken,
    #[serde(rename = "no_warm")]
    NoWarm,
    #[serde(rename = "rejected")]
    Rejected,
    #[serde(rename = "failed")]
    Failed,
}

impl std::fmt::Display for NodeTakeOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Taken => write!(f, "taken"),
            Self::NoWarm => write!(f, "no_warm"),
            Self::Rejected => write!(f, "rejected"),
            Self::Failed => write!(f, "failed"),
        }
    }
}

impl Default for NodeTakeOutcome {
    fn default() -> NodeTakeOutcome {
        Self::Taken
    }
}

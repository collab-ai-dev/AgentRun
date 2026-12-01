// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum WarmStockKillOutcome {
    #[serde(rename = "killed")]
    Killed,
    #[serde(rename = "taken")]
    Taken,
    #[serde(rename = "held_for_offer")]
    HeldForOffer,
    #[serde(rename = "busy")]
    Busy,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "unavailable")]
    Unavailable,
}

impl std::fmt::Display for WarmStockKillOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Killed => write!(f, "killed"),
            Self::Taken => write!(f, "taken"),
            Self::HeldForOffer => write!(f, "held_for_offer"),
            Self::Busy => write!(f, "busy"),
            Self::NotFound => write!(f, "not_found"),
            Self::Unavailable => write!(f, "unavailable"),
        }
    }
}

impl Default for WarmStockKillOutcome {
    fn default() -> WarmStockKillOutcome {
        Self::Killed
    }
}

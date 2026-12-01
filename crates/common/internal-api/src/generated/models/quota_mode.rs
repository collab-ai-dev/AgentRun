// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum QuotaMode {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "approx")]
    Approx,
}

impl std::fmt::Display for QuotaMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Off => write!(f, "off"),
            Self::Approx => write!(f, "approx"),
        }
    }
}

impl Default for QuotaMode {
    fn default() -> QuotaMode {
        Self::Off
    }
}

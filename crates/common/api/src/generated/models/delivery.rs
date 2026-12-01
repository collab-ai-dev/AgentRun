// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    /// The only control over warm stock.
    #[serde(rename = "warm", skip_serializing_if = "Option::is_none")]
    pub warm: Option<Warm>,
}

impl Delivery {
    pub fn new() -> Delivery {
        Delivery { warm: None }
    }
}
/// The only control over warm stock.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Warm {
    #[serde(rename = "prefer")]
    Prefer,
    #[serde(rename = "never")]
    Never,
}

impl Default for Warm {
    fn default() -> Warm {
        Self::Prefer
    }
}

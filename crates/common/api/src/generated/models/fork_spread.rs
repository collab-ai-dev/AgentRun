// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForkSpread {
    #[serde(rename = "max_per_node")]
    pub max_per_node: u32,
    #[serde(rename = "when_unsatisfiable")]
    pub when_unsatisfiable: WhenUnsatisfiable,
}

impl ForkSpread {
    pub fn new(max_per_node: u32, when_unsatisfiable: WhenUnsatisfiable) -> ForkSpread {
        ForkSpread {
            max_per_node,
            when_unsatisfiable,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum WhenUnsatisfiable {
    #[serde(rename = "reject")]
    Reject,
    #[serde(rename = "relax")]
    Relax,
}

impl Default for WhenUnsatisfiable {
    fn default() -> WhenUnsatisfiable {
        Self::Reject
    }
}

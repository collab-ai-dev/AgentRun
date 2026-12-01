// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeProbe {
    #[serde(rename = "probed_at")]
    pub probed_at: i64,
    #[serde(rename = "outcome")]
    pub outcome: Outcome,
}

impl NodeProbe {
    pub fn new(probed_at: i64, outcome: Outcome) -> NodeProbe {
        NodeProbe { probed_at, outcome }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Outcome {
    #[serde(rename = "unreachable")]
    Unreachable,
}

impl Default for Outcome {
    fn default() -> Outcome {
        Self::Unreachable
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWarmListed {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "ready_age_secs")]
    pub ready_age_secs: u64,
    #[serde(rename = "held_for_offer")]
    pub held_for_offer: bool,
}

impl NodeWarmListed {
    pub fn new(sandbox_id: String, ready_age_secs: u64, held_for_offer: bool) -> NodeWarmListed {
        NodeWarmListed {
            sandbox_id,
            ready_age_secs,
            held_for_offer,
        }
    }
}

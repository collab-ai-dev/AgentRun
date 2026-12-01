// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeBootMarks {
    #[serde(rename = "agent_start_uptime_us")]
    pub agent_start_uptime_us: u64,
    #[serde(rename = "ready_uptime_us")]
    pub ready_uptime_us: u64,
}

impl NodeBootMarks {
    pub fn new(agent_start_uptime_us: u64, ready_uptime_us: u64) -> NodeBootMarks {
        NodeBootMarks {
            agent_start_uptime_us,
            ready_uptime_us,
        }
    }
}

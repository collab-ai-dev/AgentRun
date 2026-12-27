// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// FlowLimits : The flows of a sandbox's guest. A value left out is the node's own.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowLimits {
    /// How many new TCP connections it opens a second and, apart from them, how many new flows of any other protocol. Four seconds of it may come at once.
    #[serde(rename = "new_per_sec", skip_serializing_if = "Option::is_none")]
    pub new_per_sec: Option<u32>,
    /// How many flows through the node's egress worker it has open at once.
    #[serde(rename = "open", skip_serializing_if = "Option::is_none")]
    pub open: Option<u32>,
}

impl FlowLimits {
    /// The flows of a sandbox's guest. A value left out is the node's own.
    pub fn new() -> FlowLimits {
        FlowLimits {
            new_per_sec: None,
            open: None,
        }
    }
}

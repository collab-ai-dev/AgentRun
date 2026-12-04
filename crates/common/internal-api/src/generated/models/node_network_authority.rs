// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeNetworkAuthority : Current tenant authority for a resumed run; optional session pins remain unchanged.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNetworkAuthority {
    #[serde(rename = "mandatory_epoch")]
    pub mandatory_epoch: u64,
    #[serde(rename = "ceiling", skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<models::NetworkPolicyPin>,
}

impl NodeNetworkAuthority {
    /// Current tenant authority for a resumed run; optional session pins remain unchanged.
    pub fn new(mandatory_epoch: u64) -> NodeNetworkAuthority {
        NodeNetworkAuthority {
            mandatory_epoch,
            ceiling: None,
        }
    }
}

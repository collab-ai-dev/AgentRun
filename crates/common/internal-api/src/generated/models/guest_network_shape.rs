// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestNetworkShape {
    #[serde(rename = "egress_mode")]
    pub egress_mode: models::EgressMode,
    #[serde(rename = "adapter_profile_version")]
    pub adapter_profile_version: u32,
}

impl GuestNetworkShape {
    pub fn new(egress_mode: models::EgressMode, adapter_profile_version: u32) -> GuestNetworkShape {
        GuestNetworkShape {
            egress_mode,
            adapter_profile_version,
        }
    }
}

// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkCapability {
    #[serde(rename = "egress_connect_v4")]
    pub egress_connect_v4: bool,
    #[serde(rename = "egress_connect_v6")]
    pub egress_connect_v6: bool,
    #[serde(rename = "nat64")]
    pub nat64: bool,
    #[serde(rename = "native_guest_families")]
    pub native_guest_families: std::collections::HashSet<NativeGuestFamilies>,
    #[serde(rename = "dns")]
    pub dns: bool,
    #[serde(rename = "mtu")]
    pub mtu: u32,
    #[serde(rename = "probe_generation")]
    pub probe_generation: u64,
    #[serde(rename = "observed_at")]
    pub observed_at: i64,
    #[serde(rename = "valid_until")]
    pub valid_until: i64,
}

impl NetworkCapability {
    pub fn new(
        egress_connect_v4: bool,
        egress_connect_v6: bool,
        nat64: bool,
        native_guest_families: std::collections::HashSet<NativeGuestFamilies>,
        dns: bool,
        mtu: u32,
        probe_generation: u64,
        observed_at: i64,
        valid_until: i64,
    ) -> NetworkCapability {
        NetworkCapability {
            egress_connect_v4,
            egress_connect_v6,
            nat64,
            native_guest_families,
            dns,
            mtu,
            probe_generation,
            observed_at,
            valid_until,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NativeGuestFamilies {
    #[serde(rename = "ipv4")]
    Ipv4,
    #[serde(rename = "ipv6")]
    Ipv6,
}

impl Default for NativeGuestFamilies {
    fn default() -> NativeGuestFamilies {
        Self::Ipv4
    }
}

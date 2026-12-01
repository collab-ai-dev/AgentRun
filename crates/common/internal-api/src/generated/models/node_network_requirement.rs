// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NodeNetworkRequirement {
    #[serde(rename = "egress_connect_v4")]
    EgressConnectV4,
    #[serde(rename = "egress_connect_v6")]
    EgressConnectV6,
    #[serde(rename = "nat64")]
    Nat64,
    #[serde(rename = "dns")]
    Dns,
    #[serde(rename = "native_ipv4")]
    NativeIpv4,
    #[serde(rename = "native_ipv6")]
    NativeIpv6,
    #[serde(rename = "native_udp")]
    NativeUdp,
}

impl std::fmt::Display for NodeNetworkRequirement {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::EgressConnectV4 => write!(f, "egress_connect_v4"),
            Self::EgressConnectV6 => write!(f, "egress_connect_v6"),
            Self::Nat64 => write!(f, "nat64"),
            Self::Dns => write!(f, "dns"),
            Self::NativeIpv4 => write!(f, "native_ipv4"),
            Self::NativeIpv6 => write!(f, "native_ipv6"),
            Self::NativeUdp => write!(f, "native_udp"),
        }
    }
}

impl Default for NodeNetworkRequirement {
    fn default() -> NodeNetworkRequirement {
        Self::EgressConnectV4
    }
}

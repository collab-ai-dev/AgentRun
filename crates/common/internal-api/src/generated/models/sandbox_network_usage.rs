// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxNetworkUsage : The guest's network interface, as the node's network process counts it: every frame the guest sent or received, intercepted or not, since since_ms. A restart of the node's network process starts this count again, with a later since_ms.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxNetworkUsage {
    #[serde(rename = "to_guest_bytes")]
    pub to_guest_bytes: u64,
    #[serde(rename = "to_guest_packets")]
    pub to_guest_packets: u64,
    #[serde(rename = "from_guest_bytes")]
    pub from_guest_bytes: u64,
    #[serde(rename = "from_guest_packets")]
    pub from_guest_packets: u64,
    #[serde(rename = "since_ms")]
    pub since_ms: u64,
}

impl SandboxNetworkUsage {
    /// The guest's network interface, as the node's network process counts it: every frame the guest sent or received, intercepted or not, since since_ms. A restart of the node's network process starts this count again, with a later since_ms.
    pub fn new(
        to_guest_bytes: u64,
        to_guest_packets: u64,
        from_guest_bytes: u64,
        from_guest_packets: u64,
        since_ms: u64,
    ) -> SandboxNetworkUsage {
        SandboxNetworkUsage {
            to_guest_bytes,
            to_guest_packets,
            from_guest_bytes,
            from_guest_packets,
            since_ms,
        }
    }
}

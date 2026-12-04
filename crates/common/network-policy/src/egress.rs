//! The egress mode and the inspection profile of a sandbox's network.

use std::fmt;

use serde::{Deserialize, Serialize};

/// How a sandbox's traffic leaves the host: a native NIC with the policy enforced on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EgressMode {
    /// A native virtio-net NIC; the host judges every flow.
    Native,
}

impl EgressMode {
    /// The mode's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            EgressMode::Native => "native",
        }
    }
}

impl fmt::Display for EgressMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What the host reads of a flow, fixed for one run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionProfile {
    /// Addresses, transport and ports only: a domain selector cannot be enforced, and no flow
    /// is recorded.
    Packet,
    /// Also the HTTP authority and the TLS ClientHello name.
    HttpTlsSni,
}

impl InspectionProfile {
    /// Whether the profile inspects flows (reads names).
    pub const fn inspects(self) -> bool {
        matches!(self, InspectionProfile::HttpTlsSni)
    }

    /// The profile's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            InspectionProfile::Packet => "packet",
            InspectionProfile::HttpTlsSni => "http_tls_sni",
        }
    }
}

impl fmt::Display for InspectionProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
#[path = "egress.test.rs"]
mod tests;

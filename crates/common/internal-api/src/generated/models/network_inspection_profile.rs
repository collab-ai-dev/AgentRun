// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// NetworkInspectionProfile : Fixed for one run. Packet enforcement uses IP, transport and port only. HTTP inspection validates request authority and trusted DNS destinations. Opaque TLS inspection validates SNI and destinations, not encrypted Host.
/// Fixed for one run. Packet enforcement uses IP, transport and port only. HTTP inspection validates request authority and trusted DNS destinations. Opaque TLS inspection validates SNI and destinations, not encrypted Host.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkInspectionProfile {
    #[serde(rename = "packet")]
    Packet,
    #[serde(rename = "http_tls_sni")]
    HttpTlsSni,
}

impl std::fmt::Display for NetworkInspectionProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Packet => write!(f, "packet"),
            Self::HttpTlsSni => write!(f, "http_tls_sni"),
        }
    }
}

impl Default for NetworkInspectionProfile {
    fn default() -> NetworkInspectionProfile {
        Self::Packet
    }
}

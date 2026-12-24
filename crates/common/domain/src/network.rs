//! The guest-visible network shape: what a guest, its checkpoints and its warm stock are built
//! for.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::str::FromStr;

use agentrun_network_policy::EgressMode;
use serde::{Deserialize, Serialize};

use crate::error::{DomainError, Result, invalid, invalid_member};
use crate::text::parse_u32;

/// Every egress mode, for parsing its text.
const EGRESS_MODES: [EgressMode; 1] = [EgressMode::Native];

/// Parses an egress mode's text.
pub fn parse_egress_mode(text: &str) -> Result<EgressMode> {
    match EGRESS_MODES.into_iter().find(|mode| mode.as_str() == text) {
        Some(mode) => Ok(mode),
        None => invalid("egress mode", "not a known egress mode"),
    }
}

/// The most DNS servers a network names.
pub const DNS_SERVERS_MAX: usize = 3;

/// The port of a DNS server that names none.
const DNS_PORT: u32 = 53;

/// Checks a network's DNS servers, each an address and its port (53 where it names none): one to
/// three, none twice, each an address some node may ask. An IPv4 address that is written as a
/// mapped IPv6 one is the IPv4 address: its packets are. A node refuses more: what lies inside its
/// own deny set, and its own addresses.
pub fn check_dns_servers<'a>(
    servers: impl IntoIterator<Item = (&'a str, Option<u32>)>,
) -> Result<Vec<SocketAddr>> {
    const WHAT: &str = "network.dns.servers";
    let mut checked: Vec<SocketAddr> = Vec::with_capacity(DNS_SERVERS_MAX);
    for (address, port) in servers {
        if checked.len() == DNS_SERVERS_MAX {
            return invalid(WHAT, "a network names at most 3 DNS servers");
        }
        let Ok(ip) = address.parse::<IpAddr>() else {
            return invalid_member(WHAT, address, "not an IP address");
        };
        let ip = ip.to_canonical();
        let unreachable = match ip {
            IpAddr::V4(v4) => {
                v4.is_unspecified()
                    || v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_multicast()
                    || v4 == Ipv4Addr::BROADCAST
            }
            IpAddr::V6(v6) => {
                v6.is_unspecified()
                    || v6.is_loopback()
                    || v6.is_unicast_link_local()
                    || v6.is_multicast()
            }
        };
        if unreachable {
            return invalid_member(WHAT, address, "no node asks a server at this address");
        }
        let port = match u16::try_from(port.unwrap_or(DNS_PORT)) {
            Ok(port) if port > 0 => port,
            _ => return invalid_member(WHAT, address, "a port is 1 to 65,535"),
        };
        let server = SocketAddr::new(ip, port);
        if checked.contains(&server) {
            return invalid_member(WHAT, address, "a server is named twice");
        }
        checked.push(server);
    }
    if checked.is_empty() {
        return invalid(WHAT, "a network that names DNS servers names at least one");
    }
    Ok(checked)
}

/// The adapter profile version there is: every guest network is made by it, with IPv4 and IPv6.
pub const ADAPTER_PROFILE_VERSION: u32 = 1;

/// An egress mode and an adapter profile version (from 1). A checkpoint restores only under the
/// shape it was captured with, and warm stock serves only a create of its own shape. Its text is
/// `{egress mode}.{adapter profile version}`, as a warm key spells it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawShape", into = "RawShape")]
pub struct GuestNetworkShape {
    egress_mode: EgressMode,
    adapter_profile_version: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShape {
    egress_mode: EgressMode,
    adapter_profile_version: u32,
}

impl GuestNetworkShape {
    /// A shape of this mode and adapter profile version; version 0 is refused.
    pub fn new(egress_mode: EgressMode, adapter_profile_version: u32) -> Result<Self> {
        if adapter_profile_version == 0 {
            return invalid("adapter_profile_version", "at least 1");
        }
        Ok(GuestNetworkShape {
            egress_mode,
            adapter_profile_version,
        })
    }

    /// The shape a request asks for: of an adapter profile version there is. A record may name
    /// another, which an earlier build took, and still reads ([`Self::new`]).
    pub fn requested(egress_mode: EgressMode, adapter_profile_version: u32) -> Result<Self> {
        if adapter_profile_version != ADAPTER_PROFILE_VERSION {
            return invalid("adapter_profile_version", "1 is the only one");
        }
        GuestNetworkShape::new(egress_mode, adapter_profile_version)
    }

    /// Parses `{egress mode}.{adapter profile version}`.
    pub fn parse(text: &str) -> Result<Self> {
        let Some((mode, version)) = text.split_once('.') else {
            return invalid("guest network shape", "no `.` between mode and version");
        };
        GuestNetworkShape::new(
            parse_egress_mode(mode)?,
            parse_u32("adapter profile version", version)?,
        )
    }

    /// The egress mode.
    pub const fn egress_mode(&self) -> EgressMode {
        self.egress_mode
    }

    /// The adapter profile version, from 1.
    pub const fn adapter_profile_version(&self) -> u32 {
        self.adapter_profile_version
    }
}

impl fmt::Display for GuestNetworkShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}",
            self.egress_mode.as_str(),
            self.adapter_profile_version
        )
    }
}

impl fmt::Debug for GuestNetworkShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestNetworkShape({self})")
    }
}

impl FromStr for GuestNetworkShape {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        GuestNetworkShape::parse(text)
    }
}

impl TryFrom<RawShape> for GuestNetworkShape {
    type Error = DomainError;

    fn try_from(raw: RawShape) -> Result<Self> {
        GuestNetworkShape::new(raw.egress_mode, raw.adapter_profile_version)
    }
}

impl From<GuestNetworkShape> for RawShape {
    fn from(shape: GuestNetworkShape) -> Self {
        RawShape {
            egress_mode: shape.egress_mode,
            adapter_profile_version: shape.adapter_profile_version,
        }
    }
}

#[cfg(test)]
#[path = "network.test.rs"]
mod tests;

//! The native network a bootstrap or a resume applies through IP Helper: the plan checked from
//! the wire's settings, and the choice of the one NIC it applies to.
//!
//! The NIC is the present Ethernet adapter with the MAC that the node gives every guest: a
//! tenant's own adapters, a VPN's for one, are left alone. None yet is a retryable refusal the
//! node retries on the same connection within its boot deadline; entries of removed NICs with the
//! same MAC are stale and left out, as are the filters over the NIC; two adapters are ambiguous
//! and refused. The prepared image has the DHCP client disabled, which the agent verifies before
//! it removes the earlier addresses and default routes and installs the profile: the MTU, each
//! family's address, its gateway as a permanent neighbour, the default route via it, and the
//! resolver, or none.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_guest_wire::operations::{GuestAddress, GuestNativeNetwork};
use agentrun_guest_wire::{AgentError, AgentErrorCode, GUEST_MAC};

use crate::refusal::{conflict, invalid, retryable};

/// One family's address, prefix and gateway.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressPlan<A> {
    /// The guest's address.
    pub address: A,
    /// Its prefix length.
    pub prefix_len: u8,
    /// The gateway, the next hop of the default route.
    pub gateway: A,
}

/// The network to apply, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkPlan {
    /// The link MTU.
    pub mtu: u32,
    /// The gateway's MAC, held as a permanent neighbour.
    pub gateway_mac: [u8; 6],
    /// The IPv4 address.
    pub ipv4: Option<AddressPlan<Ipv4Addr>>,
    /// The IPv6 address.
    pub ipv6: Option<AddressPlan<Ipv6Addr>>,
    /// The resolver.
    pub dns: Option<IpAddr>,
}

/// Parses a MAC written as six hexadecimal pairs joined by `:` or `-`.
pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let mut mac = [0u8; 6];
    let mut parts = text.split([':', '-']);
    for byte in &mut mac {
        let part = parts.next()?;
        if part.len() != 2 {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    parts.next().is_none().then_some(mac)
}

fn address<A>(
    family: &str,
    max_prefix: u32,
    wire: &GuestAddress,
) -> Result<AddressPlan<A>, AgentError>
where
    A: std::str::FromStr + Copy + PartialEq + Into<IpAddr>,
{
    let parse = |text: &str, what: &str| {
        text.parse::<A>()
            .map_err(|_| invalid(format!("the {family} {what} `{text}` is not an address")))
    };
    let plan = AddressPlan {
        address: parse(&wire.address, "address")?,
        prefix_len: u8::try_from(wire.prefix_len)
            .ok()
            .filter(|&prefix| u32::from(prefix) <= max_prefix)
            .ok_or_else(|| invalid(format!("the {family} prefix is 0 to {max_prefix}")))?,
        gateway: parse(&wire.gateway, "gateway")?,
    };
    if plan.address == plan.gateway {
        return Err(invalid(format!(
            "the {family} gateway is the guest's own address"
        )));
    }
    for (what, given) in [("address", plan.address), ("gateway", plan.gateway)] {
        let given: IpAddr = given.into();
        if given.is_unspecified() || given.is_multicast() {
            return Err(invalid(format!(
                "the {family} {what} {given} is no host's address"
            )));
        }
    }
    Ok(plan)
}

impl NetworkPlan {
    /// Checks the wire's settings.
    pub fn of(network: &GuestNativeNetwork) -> Result<NetworkPlan, AgentError> {
        let gateway_mac = parse_mac(&network.gateway_mac).ok_or_else(|| {
            invalid(format!(
                "the gateway MAC `{}` is not six hexadecimal pairs",
                network.gateway_mac
            ))
        })?;
        if gateway_mac[0] & 0b11 != 0b10 {
            return Err(invalid(format!(
                "the gateway MAC `{}` is not a locally administered unicast one",
                network.gateway_mac
            )));
        }
        let ipv4 = network
            .ipv4
            .as_ref()
            .map(|wire| address::<Ipv4Addr>("IPv4", 32, wire))
            .transpose()?;
        let ipv6 = network
            .ipv6
            .as_ref()
            .map(|wire| address::<Ipv6Addr>("IPv6", 128, wire))
            .transpose()?;
        if ipv4.is_none() && ipv6.is_none() {
            return Err(invalid("a native network carries an address"));
        }
        let floor = if ipv6.is_some() { 1280 } else { 576 };
        if !(floor..=65_535).contains(&network.mtu) {
            return Err(invalid(format!(
                "the MTU {} is outside {floor} to 65,535",
                network.mtu
            )));
        }
        let dns = match &network.dns {
            None => None,
            Some(text) => {
                let dns: IpAddr = text
                    .parse()
                    .map_err(|_| invalid(format!("the resolver `{text}` is not an address")))?;
                let carried = match dns {
                    IpAddr::V4(_) => ipv4.is_some(),
                    IpAddr::V6(_) => ipv6.is_some(),
                };
                if !carried {
                    return Err(invalid(
                        "the resolver's family is not one the network carries",
                    ));
                }
                Some(dns)
            }
        };
        Ok(NetworkPlan {
            mtu: network.mtu,
            gateway_mac,
            ipv4,
            ipv6,
            dns,
        })
    }
}

/// One adapter as IP Helper enumerates it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    /// The interface index.
    pub index: u32,
    /// The interface LUID.
    pub luid: u64,
    /// Its MAC.
    pub mac: Vec<u8>,
    /// Whether it is an Ethernet adapter.
    pub ethernet: bool,
    /// Whether it is a filter interface over another.
    pub filter: bool,
    /// Whether its device is present: a removed NIC's entry is not.
    pub present: bool,
}

/// The one NIC to apply the network to.
pub fn choose_adapter(adapters: &[Adapter]) -> Result<&Adapter, AgentError> {
    let candidates: Vec<&Adapter> = adapters
        .iter()
        .filter(|adapter| adapter.ethernet && !adapter.filter && adapter.present)
        .filter(|adapter| adapter.mac == GUEST_MAC)
        .collect();
    match candidates.as_slice() {
        [] => Err(retryable(
            AgentErrorCode::NotFound,
            "the node's NIC is not enumerated yet",
        )),
        [one] => Ok(one),
        _ => Err(conflict(format!(
            "{} adapters have the MAC of the node's NIC; the network applies to exactly one",
            candidates.len()
        ))),
    }
}

/// The DHCP client's service, as the service manager answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DhcpClient {
    /// Whether its start type is disabled.
    pub disabled: bool,
    /// Whether it is stopped.
    pub stopped: bool,
}

/// Refuses a guest whose DHCP client runs or may start later on an event of the network: it would
/// take the addresses away. The adapter's own DHCP flag says nothing here: it is on for every NIC
/// that Windows meets for the first time, as the node's is after the image's preparation.
pub fn check_dhcp_client(client: DhcpClient) -> Result<(), AgentError> {
    let state = match client {
        DhcpClient {
            disabled: true,
            stopped: true,
        } => return Ok(()),
        DhcpClient { stopped: false, .. } => "runs",
        DhcpClient { .. } => "is stopped but not disabled",
    };
    Err(conflict(format!(
        "the DHCP client {state}; the prepared image disables and stops it"
    )))
}

/// The resolver that each family of the interface is set to, an empty text for none: a guest of
/// another network must not go on asking the one it was captured with.
pub fn resolvers(plan: &NetworkPlan) -> [(IpFamily, String); 2] {
    let of = |family: IpFamily| {
        let given = plan
            .dns
            .filter(|dns| dns.is_ipv6() == (family == IpFamily::V6));
        (family, given.map(|dns| dns.to_string()).unwrap_or_default())
    };
    [of(IpFamily::V4), of(IpFamily::V6)]
}

/// An address family of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpFamily {
    V4,
    V6,
}

#[cfg(test)]
#[path = "network.test.rs"]
mod tests;

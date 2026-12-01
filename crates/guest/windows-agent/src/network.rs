//! The native network a bootstrap or a resume applies through IP Helper: the plan checked from
//! the wire's settings, and the choice of the one NIC it applies to.
//!
//! The NIC is the one present Ethernet adapter that is not a filter: none yet is a retryable
//! refusal the node retries on the same connection within its boot deadline; entries of removed
//! NICs with the same MAC are stale and left out; two adapters are ambiguous and refused. The
//! prepared image has DHCP disabled, which the agent verifies before it removes the earlier
//! addresses and default routes and installs the profile: the MTU, each family's address, its
//! gateway as a permanent neighbour, the default route via it, and the resolver.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_guest_wire::operations::{GuestAddress, GuestNativeNetwork};
use agentrun_guest_wire::{AgentError, AgentErrorCode};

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

fn address<A: std::str::FromStr + Copy + PartialEq>(
    family: &str,
    max_prefix: u32,
    wire: &GuestAddress,
) -> Result<AddressPlan<A>, AgentError> {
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
    /// Whether DHCPv4 is enabled on it.
    pub dhcp: bool,
}

/// The one NIC to apply the network to.
pub fn choose_adapter(adapters: &[Adapter]) -> Result<&Adapter, AgentError> {
    let candidates: Vec<&Adapter> = adapters
        .iter()
        .filter(|adapter| adapter.ethernet && !adapter.filter && adapter.present)
        .collect();
    match candidates.as_slice() {
        [] => Err(retryable(
            AgentErrorCode::NotFound,
            "no Ethernet adapter is enumerated yet",
        )),
        [one] => Ok(one),
        _ => Err(conflict(format!(
            "{} Ethernet adapters are present; the network applies to exactly one",
            candidates.len()
        ))),
    }
}

/// Refuses an adapter with DHCP enabled: the prepared image disables it.
pub fn check_dhcp_disabled(adapter: &Adapter) -> Result<(), AgentError> {
    if adapter.dhcp {
        return Err(conflict(format!(
            "DHCP is enabled on interface {}; the prepared image disables it",
            adapter.index
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "network.test.rs"]
mod tests;

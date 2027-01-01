//! The host's routes beside the node's transit pools. A pool is routed through the node's uplink;
//! a route of anyone else's inside one, or around one, would take the answers to some guests
//! elsewhere, or the host's own traffic into the hub. The start reads the routes of every table
//! before it adds one, refuses such a pool, and removes what an earlier pool of this node left.
//! On the links that the node made it removes the addresses and the routes of its earlier
//! configuration too: the site may use them now.

use std::collections::BTreeSet;
use std::net::IpAddr;

use agentrun_network_policy::{Cidr, Family};
use agentrun_rtnl::Request;

use crate::names::hub_of_uplink;
use crate::nft::netlink::attrs;
use crate::plan::{PlannedAddress, PlannedRoute};

const NLM_F_REQUEST: u16 = 0x1;
const NLM_F_ACK: u16 = 0x4;
const NLM_F_DUMP: u16 = 0x300;

const RTM_DELADDR: u16 = 21;
const RTM_GETADDR: u16 = 22;
const RTM_DELROUTE: u16 = 25;
const RTM_GETROUTE: u16 = 26;

const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;

const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_MULTIPATH: u16 = 9;
const RTA_TABLE: u16 = 15;

const AF_INET: u8 = 2;
const AF_INET6: u8 = 10;

/// `rtmsg`: family, destination length, source length, TOS, table, protocol, scope, type, flags.
const RTMSG: usize = 12;
/// `ifaddrmsg`: family, prefix length, flags, scope, the link.
const IFADDRMSG: usize = 8;
/// A copy the kernel made of a route for one destination.
const RTM_F_CLONED: u32 = 0x200;
/// The routes the node adds say they come from the system's setup.
const RTPROT_BOOT: u8 = 3;
const RT_TABLE_MAIN: u32 = 254;
const RT_TABLE_LOCAL: u32 = 255;

/// One route of the host with a destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRoute {
    /// Where it leads.
    pub destination: Cidr,
    /// The table it is in.
    pub table: u32,
    /// Its type: a unicast one, a local one, a blackhole.
    pub kind: u8,
    /// Who says it made it.
    pub protocol: u8,
    /// The links it leaves by, each next hop's; none for one that drops.
    pub links: Vec<u32>,
}

/// One address of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkAddress {
    /// The link.
    pub index: u32,
    /// The address.
    pub address: IpAddr,
    /// Its prefix length.
    pub prefix: u8,
}

/// What the host's routes say of the node's pools.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoutesBeside {
    /// The routes of others that overlap a pool, as an operator reads them.
    pub conflicts: Vec<String>,
    /// The hubs of other nodes whose uplinks such routes leave by.
    pub hubs: BTreeSet<String>,
    /// The routes on the node's own uplink that lead to no pool of its.
    pub stale: Vec<HostRoute>,
}

/// The request for every route of `family`, in every table.
pub fn route_dump_request(family: Family, sequence: u32) -> Vec<u8> {
    let mut header = [0u8; RTMSG];
    header[0] = number_of(family);
    message(RTM_GETROUTE, NLM_F_DUMP, sequence, &header)
}

/// The request for every address of `family`.
pub fn address_dump_request(family: Family, sequence: u32) -> Vec<u8> {
    let mut header = [0u8; IFADDRMSG];
    header[0] = number_of(family);
    message(RTM_GETADDR, NLM_F_DUMP, sequence, &header)
}

fn number_of(family: Family) -> u8 {
    match family {
        Family::V4 => AF_INET,
        Family::V6 => AF_INET6,
    }
}

/// The address a dump's message holds. Of a link with an address at its other end, `IFA_LOCAL` is
/// its own.
pub fn parse_address(payload: &[u8]) -> Option<LinkAddress> {
    let header = payload.get(..IFADDRMSG)?;
    let (mut local, mut other) = (None, None);
    for attr in attrs(&payload[IFADDRMSG..])? {
        match attr.kind {
            IFA_LOCAL => local = address(attr.value),
            IFA_ADDRESS => other = address(attr.value),
            _ => {}
        }
    }
    Some(LinkAddress {
        index: u32::from_ne_bytes(header[4..8].try_into().ok()?),
        address: local.or(other)?,
        prefix: header[1],
    })
}

/// The addresses of `found` that an earlier configuration left: those on the node's own links
/// `own`, each its index and its name, that `planned` does not hold. A link-local one is the
/// kernel's.
pub fn earlier_addresses(
    found: &[LinkAddress],
    own: &[(u32, &str)],
    planned: &[PlannedAddress],
) -> Vec<LinkAddress> {
    let is_planned = |link: &str, held: &LinkAddress| {
        planned.iter().any(|plan| {
            plan.link == link && plan.address == held.address && plan.prefix == held.prefix
        })
    };
    let of_kernel =
        |address: IpAddr| matches!(address, IpAddr::V6(v6) if v6.is_unicast_link_local());
    let mut earlier = found.to_vec();
    earlier.retain(|held| {
        own.iter().any(|(index, link)| {
            *index == held.index && !of_kernel(held.address) && !is_planned(link, held)
        })
    });
    earlier
}

/// The routes of `found` that an earlier configuration left: those the node made over one of its
/// own links `own`, each its index and its name, that `planned` does not hold.
pub fn earlier_routes(
    found: &[HostRoute],
    own: &[(u32, &str)],
    planned: &[PlannedRoute],
) -> Vec<HostRoute> {
    let is_planned = |link: &str, held: &HostRoute| {
        let destination = Some((held.destination.network(), held.destination.prefix()));
        planned
            .iter()
            .any(|plan| plan.link == link && plan.destination == destination)
    };
    let mut earlier = found.to_vec();
    earlier.retain(|held| {
        held.protocol == RTPROT_BOOT
            && own
                .iter()
                .any(|(index, link)| held.links == [*index] && !is_planned(link, held))
    });
    earlier
}

/// The route a dump's message holds; none for a default route, which gives way to every other,
/// and for a copy the kernel keeps for one destination.
pub fn parse_route(payload: &[u8]) -> Option<HostRoute> {
    let header = payload.get(..RTMSG)?;
    let flags = u32::from_ne_bytes(header[8..12].try_into().ok()?);
    if header[1] == 0 || flags & RTM_F_CLONED != 0 {
        return None;
    }
    let mut route = (None, u32::from(header[4]), Vec::new());
    for attr in attrs(&payload[RTMSG..])? {
        match attr.kind {
            RTA_DST => route.0 = address(attr.value),
            RTA_TABLE => route.1 = attr.ne32()?,
            RTA_OIF => route.2.push(attr.ne32()?),
            RTA_MULTIPATH => route.2.extend(next_hops(attr.value)?),
            _ => {}
        }
    }
    let (destination, table, links) = route;
    Some(HostRoute {
        destination: Cidr::new(destination?, header[1]).ok()?,
        table,
        kind: header[7],
        protocol: header[5],
        links,
    })
}

fn address(bytes: &[u8]) -> Option<IpAddr> {
    if let Ok(v4) = <[u8; 4]>::try_from(bytes) {
        return Some(IpAddr::from(v4));
    }
    <[u8; 16]>::try_from(bytes).ok().map(IpAddr::from)
}

/// The links of a route's next hops: each an `rtnexthop` (its length, two bytes, its link) with
/// its attributes.
fn next_hops(mut bytes: &[u8]) -> Option<Vec<u32>> {
    let mut links = Vec::new();
    while bytes.len() >= 8 {
        let length = usize::from(u16::from_ne_bytes(bytes[..2].try_into().ok()?));
        links.push(u32::from_ne_bytes(bytes[4..8].try_into().ok()?));
        if length < 8 {
            return None;
        }
        bytes = bytes.get(length.next_multiple_of(4)..).unwrap_or_default();
    }
    Some(links)
}

fn overlaps(a: Cidr, b: Cidr) -> bool {
    a.contains(b.network()) || b.contains(a.network())
}

/// Judges the host's `routes` beside the node's `pools`: `uplink` is the root end of the node's
/// own uplink, where it is there, and `name_of` a link's name, none for one that went while the
/// routes were read.
pub fn judge_routes(
    routes: &[HostRoute],
    pools: &[Cidr],
    uplink: Option<u32>,
    name_of: impl Fn(u32) -> Option<String>,
) -> RoutesBeside {
    let mut beside = RoutesBeside::default();
    for route in routes {
        let own = uplink.is_some_and(|uplink| {
            !route.links.is_empty() && route.links.iter().all(|link| *link == uplink)
        });
        if own {
            if route.protocol == RTPROT_BOOT && !pools.contains(&route.destination) {
                beside.stale.push(route.clone());
            }
            continue;
        }
        if !pools.iter().any(|pool| overlaps(*pool, route.destination)) {
            continue;
        }
        let names: Vec<String> = route
            .links
            .iter()
            .filter_map(|link| name_of(*link))
            .collect();
        if names.is_empty() && !route.links.is_empty() {
            continue;
        }
        beside
            .hubs
            .extend(names.iter().filter_map(|name| hub_of_uplink(name)));
        beside.conflicts.push(said(route, &names));
    }
    beside
}

fn said(route: &HostRoute, names: &[String]) -> String {
    let mut said = route.destination.to_string();
    if names.is_empty() {
        said.push_str(&format!(" with no link (type {})", route.kind));
    } else {
        said.push_str(&format!(" by {}", names.join(" and ")));
    }
    if ![RT_TABLE_MAIN, RT_TABLE_LOCAL].contains(&route.table) {
        said.push_str(&format!(" in table {}", route.table));
    }
    said
}

/// Deletes a route the node made itself (`RTM_DELROUTE`): on this link, to this destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteRoute {
    /// The link.
    pub index: u32,
    /// The destination.
    pub destination: Cidr,
    /// The table.
    pub table: u32,
}

impl Request for DeleteRoute {
    const NAME: &'static str = "a route's deletion";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        let mut body = vec![0u8; RTMSG];
        body[0] = match self.destination.family() {
            Family::V4 => AF_INET,
            Family::V6 => AF_INET6,
        };
        body[1] = self.destination.prefix();
        body[4] = u8::try_from(self.table).unwrap_or(0);
        // Of the system's setup and of any scope: a route of the kernel's own is no match.
        body[5] = RTPROT_BOOT;
        body[6] = u8::MAX;
        put(&mut body, RTA_DST, &self.destination.address_bytes());
        put(&mut body, RTA_OIF, &self.index.to_ne_bytes());
        put(&mut body, RTA_TABLE, &self.table.to_ne_bytes());
        Ok(message(RTM_DELROUTE, NLM_F_ACK, sequence, &body))
    }
}

/// Deletes an address of a link (`RTM_DELADDR`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteAddress(pub LinkAddress);

impl Request for DeleteAddress {
    const NAME: &'static str = "an address's deletion";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        let LinkAddress {
            index,
            address,
            prefix,
        } = self.0;
        let (family, octets) = match address {
            IpAddr::V4(v4) => (AF_INET, v4.octets().to_vec()),
            IpAddr::V6(v6) => (AF_INET6, v6.octets().to_vec()),
        };
        let mut body = vec![family, prefix, 0, 0];
        body.extend_from_slice(&index.to_ne_bytes());
        put(&mut body, IFA_LOCAL, &octets);
        put(&mut body, IFA_ADDRESS, &octets);
        Ok(message(RTM_DELADDR, NLM_F_ACK, sequence, &body))
    }
}

/// Adds one attribute of an address's or a number's length: both are multiples of 4.
fn put(body: &mut Vec<u8>, kind: u16, value: &[u8]) {
    body.extend_from_slice(&((4 + value.len()) as u16).to_ne_bytes());
    body.extend_from_slice(&kind.to_ne_bytes());
    body.extend_from_slice(value);
}

fn message(kind: u16, flags: u16, sequence: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + body.len());
    // These requests are tens of bytes.
    out.extend_from_slice(&((16 + body.len()) as u32).to_ne_bytes());
    out.extend_from_slice(&kind.to_ne_bytes());
    out.extend_from_slice(&(flags | NLM_F_REQUEST).to_ne_bytes());
    out.extend_from_slice(&sequence.to_ne_bytes());
    out.extend_from_slice(&0u32.to_ne_bytes());
    out.extend_from_slice(body);
    out
}

#[cfg(test)]
#[path = "routes.test.rs"]
mod tests;

//! Rules: their selectors, normalization and matching against a flow.

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize};
use snafu::ensure;

use crate::cidr::{self, Cidr};
use crate::domain::{self, DomainName, DomainPattern};
use crate::error::{
    EmptyListSnafu, InvalidPortRangeSnafu, ListTooLongSnafu, NoDestinationSnafu, PolicyError,
    PortsTransportSnafu, Result,
};

/// The most domain patterns one rule names.
pub const MAX_DOMAINS: usize = 16_384;

/// The most CIDRs one rule names.
pub const MAX_CIDRS: usize = 16_384;

/// The most port ranges one rule names.
pub const MAX_PORT_RANGES: usize = 1_024;

/// The transport a rule selects. The discriminant is the transport's tag in the canonical bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    /// Every transport.
    Any = 0,
    /// TCP.
    Tcp = 1,
    /// UDP.
    Udp = 2,
    /// ICMP.
    Icmp = 3,
    /// ICMPv6.
    Icmpv6 = 4,
}

impl Transport {
    /// The transport's tag in the canonical bytes.
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// The transport of a tag, if any.
    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Transport::Any),
            1 => Some(Transport::Tcp),
            2 => Some(Transport::Udp),
            3 => Some(Transport::Icmp),
            4 => Some(Transport::Icmpv6),
            _ => None,
        }
    }

    /// The transport's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            Transport::Any => "any",
            Transport::Tcp => "tcp",
            Transport::Udp => "udp",
            Transport::Icmp => "icmp",
            Transport::Icmpv6 => "icmpv6",
        }
    }

    /// Whether `ports` may restrict this transport.
    pub const fn has_ports(self) -> bool {
        matches!(self, Transport::Tcp | Transport::Udp)
    }
}

impl fmt::Display for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A range of ports, `first..=last`, with `1 <= first <= last`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct PortRange {
    first: u16,
    last: u16,
}

impl PortRange {
    /// The range `first..=last`; port 0 and an inverted range are refused.
    pub fn new(first: u16, last: u16) -> Result<Self> {
        PortRange::checked(i64::from(first), i64::from(last))
    }

    /// The range of one port.
    pub fn single(port: u16) -> Result<Self> {
        PortRange::new(port, port)
    }

    fn checked(first: i64, last: i64) -> Result<Self> {
        match (u16::try_from(first), u16::try_from(last)) {
            (Ok(low), Ok(high)) if 1 <= low && low <= high => Ok(PortRange {
                first: low,
                last: high,
            }),
            _ => InvalidPortRangeSnafu { first, last }.fail(),
        }
    }

    /// The first port of the range.
    pub fn first(&self) -> u16 {
        self.first
    }

    /// The last port of the range.
    pub fn last(&self) -> u16 {
        self.last
    }

    /// Whether the range holds `port`.
    pub fn contains(&self, port: u16) -> bool {
        self.first <= port && port <= self.last
    }
}

impl<'de> Deserialize<'de> for PortRange {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            first: i64,
            last: i64,
        }
        let wire = Wire::deserialize(deserializer)?;
        PortRange::checked(wire.first, wire.last).map_err(serde::de::Error::custom)
    }
}

/// Merges overlapping and adjacent ranges, sorted by first and last port.
pub(crate) fn merge_ports(mut ports: Vec<PortRange>) -> Vec<PortRange> {
    ports.sort_unstable();
    let mut merged: Vec<PortRange> = Vec::with_capacity(ports.len());
    for range in ports {
        match merged.last_mut() {
            Some(previous) if u32::from(range.first) <= u32::from(previous.last) + 1 => {
                previous.last = previous.last.max(range.last);
            }
            _ => merged.push(range),
        }
    }
    merged
}

/// The transport of a flow, with its destination port where it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlowTransport {
    /// TCP to a port.
    Tcp(u16),
    /// UDP to a port.
    Udp(u16),
    /// ICMP.
    Icmp,
    /// ICMPv6.
    Icmpv6,
}

impl FlowTransport {
    /// The rule transport that names this flow's transport.
    pub const fn transport(self) -> Transport {
        match self {
            FlowTransport::Tcp(_) => Transport::Tcp,
            FlowTransport::Udp(_) => Transport::Udp,
            FlowTransport::Icmp => Transport::Icmp,
            FlowTransport::Icmpv6 => Transport::Icmpv6,
        }
    }

    /// The destination port of a TCP or UDP flow.
    pub const fn port(self) -> Option<u16> {
        match self {
            FlowTransport::Tcp(port) | FlowTransport::Udp(port) => Some(port),
            FlowTransport::Icmp | FlowTransport::Icmpv6 => None,
        }
    }
}

/// A flow as a policy judges it: its transport and port, its destination address, and the name
/// the proxy authenticated for it, if any (the HTTP authority or the TLS ClientHello name, checked
/// against the destination address). A guest-supplied name that was not verified is never a
/// flow's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Flow<'a> {
    /// The transport and destination port.
    pub transport: FlowTransport,
    /// The destination address; judged in its canonical form.
    pub address: IpAddr,
    /// The authenticated name of the destination, if the flow proves one.
    pub verified_name: Option<&'a DomainName>,
}

impl<'a> Flow<'a> {
    /// A flow with no authenticated name (opaque TCP, UDP, ICMP).
    pub fn new(transport: FlowTransport, address: IpAddr) -> Self {
        Flow {
            transport,
            address,
            verified_name: None,
        }
    }

    /// The same flow with the name the proxy authenticated for it.
    pub fn with_verified_name(self, name: &'a DomainName) -> Self {
        Flow {
            verified_name: Some(name),
            ..self
        }
    }
}

/// A normalized rule: a transport and conjunctive selectors, each a list of alternatives.
///
/// The domain patterns are sorted (exact before suffixes, then by name) and deduplicated; the
/// CIDRs are aggregated, disjoint and sorted; the port ranges are merged and sorted. Rules order
/// by transport tag, then domain list, CIDR list and port list, each compared entry by entry.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatchRule {
    transport: Transport,
    domains: Box<[DomainPattern]>,
    cidrs: Box<[Cidr]>,
    ports: Box<[PortRange]>,
}

impl MatchRule {
    /// A rule from its selectors, normalized. A rule must name a domain or a CIDR, each list
    /// stays within its bound, and ports restrict TCP and UDP only.
    pub fn new(
        transport: Transport,
        domains: Vec<DomainPattern>,
        cidrs: Vec<Cidr>,
        ports: Vec<PortRange>,
    ) -> Result<Self> {
        check_bounds(domains.len(), cidrs.len(), ports.len())?;
        ensure!(!domains.is_empty() || !cidrs.is_empty(), NoDestinationSnafu);
        ensure!(
            ports.is_empty() || transport.has_ports(),
            PortsTransportSnafu { transport }
        );
        let mut domains = domains;
        domains.sort_unstable();
        domains.dedup();
        Ok(MatchRule {
            transport,
            domains: domains.into_boxed_slice(),
            cidrs: cidr::aggregate(&cidrs).into_boxed_slice(),
            ports: merge_ports(ports).into_boxed_slice(),
        })
    }

    /// The rule's transport.
    pub fn transport(&self) -> Transport {
        self.transport
    }

    /// The domain patterns, normalized.
    pub fn domains(&self) -> &[DomainPattern] {
        &self.domains
    }

    /// The CIDRs, aggregated.
    pub fn cidrs(&self) -> &[Cidr] {
        &self.cidrs
    }

    /// The port ranges, merged; empty means every port.
    pub fn ports(&self) -> &[PortRange] {
        &self.ports
    }

    /// Whether the rule names a domain.
    pub fn has_domains(&self) -> bool {
        !self.domains.is_empty()
    }

    /// Whether the rule selects `flow`: its transport, its port, its authenticated name and its
    /// destination address each satisfy the rule's selector, where the rule has one. A rule with
    /// domains never selects a flow that proves no name.
    pub fn matches(&self, flow: &Flow<'_>) -> bool {
        self.matches_transport(flow.transport)
            && self.matches_destination(flow.verified_name, flow.address)
    }

    /// Whether the rule's transport and ports select `transport`.
    pub fn matches_transport(&self, transport: FlowTransport) -> bool {
        if self.transport != Transport::Any && self.transport != transport.transport() {
            return false;
        }
        if self.ports.is_empty() {
            return true;
        }
        transport.port().is_some_and(|port| {
            let index = self.ports.partition_point(|range| range.first <= port);
            index
                .checked_sub(1)
                .and_then(|index| self.ports.get(index))
                .is_some_and(|range| port <= range.last)
        })
    }

    /// Whether a domain of the rule matches `name`; false for a rule without domains.
    pub fn matches_name(&self, name: &DomainName) -> bool {
        domain::matches_any(&self.domains, name)
    }

    /// Whether a CIDR of the rule holds `address`; false for a rule without CIDRs.
    pub fn matches_address(&self, address: IpAddr) -> bool {
        cidr::contains_any(&self.cidrs, address)
    }

    /// Whether the rule's destination selectors (domains, CIDRs) select a destination, ignoring
    /// transport and ports.
    pub fn matches_destination(&self, name: Option<&DomainName>, address: IpAddr) -> bool {
        (self.domains.is_empty() || name.is_some_and(|name| self.matches_name(name)))
            && (self.cidrs.is_empty() || self.matches_address(address))
    }

    /// The rule's length in the canonical bytes.
    pub(crate) fn encoded_len(&self) -> usize {
        let domains: usize = self
            .domains
            .iter()
            .map(|pattern| 1 + 4 + pattern.name().len())
            .sum();
        let cidrs: usize = self
            .cidrs
            .iter()
            .map(|cidr| 1 + cidr.family().address_len() + 1)
            .sum();
        1 + 4 + domains + 4 + cidrs + 4 + 4 * self.ports.len()
    }

    /// The bytes the rule holds in memory.
    pub(crate) fn footprint(&self) -> usize {
        /// What the allocator adds to a short name on average.
        const ROUNDING: usize = 8;
        let names = self.domains.iter();
        let names: usize = names.map(|pattern| pattern.name().len() + ROUNDING).sum();
        size_of::<MatchRule>()
            + size_of_val(&*self.domains)
            + names
            + size_of_val(&*self.cidrs)
            + size_of_val(&*self.ports)
    }
}

fn check_bounds(domains: usize, cidrs: usize, ports: usize) -> Result<()> {
    for (field, count, limit) in [
        ("domains", domains, MAX_DOMAINS),
        ("cidrs", cidrs, MAX_CIDRS),
        ("ports", ports, MAX_PORT_RANGES),
    ] {
        ensure!(
            count <= limit,
            ListTooLongSnafu {
                field,
                count,
                limit
            }
        );
    }
    Ok(())
}

/// A rule as the document spells it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WireRule {
    transport: Transport,
    #[serde(default, deserialize_with = "present")]
    domains: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    cidrs: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    ports: Option<Vec<PortRange>>,
}

impl TryFrom<WireRule> for MatchRule {
    type Error = PolicyError;

    fn try_from(wire: WireRule) -> Result<Self> {
        let domains = listed("domains", wire.domains)?;
        let cidrs = listed("cidrs", wire.cidrs)?;
        let ports = listed("ports", wire.ports)?;
        // The bounds are checked before any entry is parsed.
        check_bounds(domains.len(), cidrs.len(), ports.len())?;
        let domains = domains
            .iter()
            .map(|text| DomainPattern::parse(text))
            .collect::<Result<Vec<_>>>()?;
        let cidrs = cidrs
            .iter()
            .map(|text| Cidr::parse(text))
            .collect::<Result<Vec<_>>>()?;
        MatchRule::new(wire.transport, domains, cidrs, ports)
    }
}

/// A list field: absent is empty; present must hold an entry.
fn listed<T>(field: &'static str, list: Option<Vec<T>>) -> Result<Vec<T>> {
    match list {
        None => Ok(Vec::new()),
        Some(list) => {
            ensure!(!list.is_empty(), EmptyListSnafu { field });
            Ok(list)
        }
    }
}

/// Deserializes a field that may be absent but, when present, is not `null`.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// A rule as the document spells it, borrowed from a normalized rule.
#[derive(Serialize)]
pub(crate) struct WireRuleView<'a> {
    transport: Transport,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    domains: &'a [DomainPattern],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    cidrs: &'a [Cidr],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    ports: &'a [PortRange],
}

impl<'a> From<&'a MatchRule> for WireRuleView<'a> {
    fn from(rule: &'a MatchRule) -> Self {
        WireRuleView {
            transport: rule.transport,
            domains: &rule.domains,
            cidrs: &rule.cidrs,
            ports: &rule.ports,
        }
    }
}

impl FromStr for Transport {
    type Err = UnknownTransport;

    fn from_str(text: &str) -> std::result::Result<Self, Self::Err> {
        match text {
            "any" => Ok(Transport::Any),
            "tcp" => Ok(Transport::Tcp),
            "udp" => Ok(Transport::Udp),
            "icmp" => Ok(Transport::Icmp),
            "icmpv6" => Ok(Transport::Icmpv6),
            _ => Err(UnknownTransport),
        }
    }
}

/// A transport text that names no transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownTransport;

impl fmt::Display for UnknownTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown transport")
    }
}

impl std::error::Error for UnknownTransport {}

#[cfg(test)]
#[path = "rule.test.rs"]
mod tests;

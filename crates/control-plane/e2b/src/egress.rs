//! The egress translation: a create's `allow_internet_access`, `network.allowOut` and `network.denyOut` as
//! one inline egress policy, or no change to the default policy.
//!
//! | Request | Policy |
//! |---|---|
//! | No deny entry, and `allow_internet_access` not `false` | The default policy, unchanged |
//! | A deny of `0.0.0.0/0`, or `allow_internet_access: false` | Only `allowOut` is allowed, both families closed: one rule of any transport over the aggregated CIDRs and one over the sorted domains, or `allow.mode none` |
//! | A partial CIDR deny | `unrestricted` with one deny rule: the aggregated denied CIDRs less the aggregated allowed ones |

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_api::models::{
    NetworkInput, NetworkInspectionProfile, NetworkPolicyAllow, NetworkPolicyAllowMode,
    NetworkPolicyDocument, NetworkPolicyRule, NetworkPolicyTransport,
};
use agentrun_error::BoxError;
use agentrun_network_policy::{
    Allow, Audit, Cidr, DomainPattern, Family, MatchRule, PolicyDocument, Transport,
    canonical_address,
};
use snafu::{IntoError, ResultExt};

use crate::error::{DeriveSnafu, InvalidEgressSnafu, Result, invalid};
use crate::wire::models::SandboxNetworkConfig;

/// The most entries of `allowOut`, and of `denyOut` (where `allow_internet_access: false` counts as one).
pub const MAX_ENTRIES: usize = 256;

/// The one entry that names every address: E2B's "all traffic".
pub const ALL_TRAFFIC: &str = "0.0.0.0/0";

/// E2B's own refusal of an allowed domain without a deny of all traffic.
pub const DOMAIN_NEEDS_DENY_ALL: &str = "When specifying allowed domains in allow out, you must include 'ALL_TRAFFIC' in deny out to block all other traffic.";

/// One entry of `allowOut` or `denyOut`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EgressEntry {
    /// `0.0.0.0/0`, an address (a host prefix) or a CIDR (its host bits cleared).
    Cidr(Cidr),
    /// A domain pattern.
    Domain(DomainPattern),
}

impl EgressEntry {
    /// Parses an entry of `field`. Text that reads as an address (it holds `/` or `:`, or parses as one) is an
    /// address or a CIDR; anything else is a domain pattern. The unspecified address of a family is refused under
    /// every prefix but [`ALL_TRAFFIC`], as E2B refuses it: `::/0` alone would leave IPv4 open, and `0.0.0.0/1` is
    /// half of the internet by a typing error.
    pub fn parse(field: &'static str, text: &str) -> Result<Self> {
        let address_like =
            text.contains('/') || text.contains(':') || text.parse::<IpAddr>().is_ok();
        if !address_like {
            return DomainPattern::parse(text)
                .map(EgressEntry::Domain)
                .context(InvalidEgressSnafu { field });
        }
        let cidr = Cidr::parse(text).context(InvalidEgressSnafu { field })?;
        if text != ALL_TRAFFIC && names_no_address(text) {
            return invalid(format!("{field}: {text} names an unspecified address"));
        }
        Ok(EgressEntry::Cidr(cidr))
    }

    /// Whether the entry is `0.0.0.0/0`, E2B's "all traffic".
    pub fn is_all_traffic(&self) -> bool {
        matches!(self, EgressEntry::Cidr(cidr) if cidr.family() == Family::V4 && cidr.prefix() == 0)
    }
}

/// Whether the address that `text` names, apart from its prefix, is its family's unspecified one.
fn names_no_address(text: &str) -> bool {
    let address = text.split_once('/').map_or(text, |(address, _)| address);
    address
        .parse::<IpAddr>()
        .is_ok_and(|address| canonical_address(address).is_unspecified())
}

/// What a create's egress fields ask of the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Egress {
    /// The default policy, unchanged: the create names no network.
    Default,
    /// One inline policy over the default network.
    Inline(PolicyDocument),
}

/// Translates a create's egress fields.
pub fn translate(
    allow_internet_access: Option<bool>,
    network: Option<&SandboxNetworkConfig>,
) -> Result<Egress> {
    let allow_out = network
        .and_then(|n| n.allow_out.as_deref())
        .unwrap_or_default();
    let deny_out = network
        .and_then(|n| n.deny_out.as_deref())
        .unwrap_or_default();
    let closed = allow_internet_access == Some(false);
    if allow_out.len() > MAX_ENTRIES {
        return invalid("network.allowOut: more than 256 entries");
    }
    if deny_out.len() + usize::from(closed) > MAX_ENTRIES {
        return invalid(
            "network.denyOut: more than 256 entries (allow_internet_access false counts as one)",
        );
    }

    let mut deny_all = closed;
    let mut denied = Vec::new();
    for text in deny_out {
        let entry = EgressEntry::parse("network.denyOut", text)?;
        if entry.is_all_traffic() {
            deny_all = true;
            continue;
        }
        match entry {
            EgressEntry::Cidr(cidr) => denied.push(cidr),
            EgressEntry::Domain(_) => {
                return invalid(format!(
                    "network.denyOut: {text} is a domain; a deny names an address or a CIDR only"
                ));
            }
        }
    }
    let mut allowed_cidrs = Vec::new();
    let mut allowed_domains = Vec::new();
    for text in allow_out {
        match EgressEntry::parse("network.allowOut", text)? {
            EgressEntry::Cidr(cidr) => allowed_cidrs.push(cidr),
            EgressEntry::Domain(domain) => allowed_domains.push(domain),
        }
    }

    if deny_all {
        let mut rules = Vec::new();
        if !allowed_cidrs.is_empty() {
            rules.push(rule(Vec::new(), allowed_cidrs)?);
        }
        if !allowed_domains.is_empty() {
            rules.push(rule(allowed_domains, Vec::new())?);
        }
        let allow = if rules.is_empty() {
            Allow::None
        } else {
            Allow::Rules(rules)
        };
        return document(allow, Vec::new());
    }
    if !allowed_domains.is_empty() {
        return invalid(DOMAIN_NEEDS_DENY_ALL);
    }
    let remaining = subtract(&denied, &allowed_cidrs)?;
    if remaining.is_empty() {
        return Ok(Egress::Default);
    }
    document(Allow::Unrestricted, vec![rule(Vec::new(), remaining)?])
}

/// The default network with `policy` as its inline policy. A default network with an inline policy of its
/// own takes no restriction, and one that inspects packets only cannot allow a domain.
pub fn network_input(default: NetworkInput, policy: &PolicyDocument) -> Result<NetworkInput> {
    if default.policy.inline.is_some() {
        return invalid(
            "network: the default network carries an inline policy of its own, so an egress restriction cannot be added",
        );
    }
    if default.inspection == NetworkInspectionProfile::Packet && policy.has_domain_rules() {
        return invalid(
            "network.allowOut: the default network inspects packets only, which cannot allow a domain",
        );
    }
    let mut input = default;
    input.policy.inline = Some(wire_document(policy));
    Ok(input)
}

/// A policy document in the native wire's spelling.
pub fn wire_document(policy: &PolicyDocument) -> NetworkPolicyDocument {
    let allow = match policy.allow() {
        Allow::Unrestricted => NetworkPolicyAllow::new(NetworkPolicyAllowMode::Unrestricted),
        Allow::None => NetworkPolicyAllow::new(NetworkPolicyAllowMode::None),
        Allow::Rules(rules) => NetworkPolicyAllow {
            mode: NetworkPolicyAllowMode::Rules,
            rules: Some(rules.iter().map(wire_rule).collect()),
        },
    };
    NetworkPolicyDocument::new(allow, policy.deny().iter().map(wire_rule).collect())
}

fn wire_rule(rule: &MatchRule) -> NetworkPolicyRule {
    let listed = |items: Vec<String>| (!items.is_empty()).then_some(items);
    NetworkPolicyRule {
        domains: listed(rule.domains().iter().map(ToString::to_string).collect()),
        cidrs: listed(rule.cidrs().iter().map(ToString::to_string).collect()),
        transport: match rule.transport() {
            Transport::Any => NetworkPolicyTransport::Any,
            Transport::Tcp => NetworkPolicyTransport::Tcp,
            Transport::Udp => NetworkPolicyTransport::Udp,
            Transport::Icmp => NetworkPolicyTransport::Icmp,
            Transport::Icmpv6 => NetworkPolicyTransport::Icmpv6,
        },
        // The facade's rules restrict no port.
        ports: None,
    }
}

fn rule(domains: Vec<DomainPattern>, cidrs: Vec<Cidr>) -> Result<MatchRule> {
    MatchRule::new(Transport::Any, domains, cidrs, Vec::new())
        .context(InvalidEgressSnafu { field: "network" })
}

fn document(allow: Allow, deny: Vec<MatchRule>) -> Result<Egress> {
    PolicyDocument::new(allow, deny, Audit::None)
        .map(Egress::Inline)
        .context(InvalidEgressSnafu { field: "network" })
}

/// The networks `from` covers that `less` does not, as the fewest aligned networks, sorted by family and
/// address.
pub fn subtract(from: &[Cidr], less: &[Cidr]) -> Result<Vec<Cidr>> {
    let mut out = Vec::new();
    for family in [Family::V4, Family::V6] {
        let cut = merged(less, family);
        for (start, last) in merged(from, family) {
            let mut first = start;
            let mut alive = true;
            for &(cut_first, cut_last) in &cut {
                if cut_last < first || cut_first > last {
                    continue;
                }
                if cut_first > first {
                    split(family, first, cut_first - 1, &mut out)?;
                }
                if cut_last >= last {
                    alive = false;
                    break;
                }
                first = cut_last + 1;
            }
            if alive {
                split(family, first, last, &mut out)?;
            }
        }
    }
    Ok(out)
}

/// The ranges of `cidrs` of one family, sorted, with covered and adjacent ranges merged.
fn merged(cidrs: &[Cidr], family: Family) -> Vec<(u128, u128)> {
    let mut ranges: Vec<(u128, u128)> = cidrs
        .iter()
        .filter(|cidr| cidr.family() == family)
        .map(|cidr| {
            let first = bits(cidr.network());
            (first, first | host_mask(family, cidr.prefix()))
        })
        .collect();
    ranges.sort_unstable();
    let mut out: Vec<(u128, u128)> = Vec::with_capacity(ranges.len());
    for (first, last) in ranges {
        match out.last_mut() {
            Some((_, end)) if *end == u128::MAX || first <= *end + 1 => *end = (*end).max(last),
            _ => out.push((first, last)),
        }
    }
    out
}

/// Splits `first..=last` into the fewest aligned networks, in address order.
fn split(family: Family, mut first: u128, last: u128, out: &mut Vec<Cidr>) -> Result<()> {
    let width = u32::from(family.width());
    loop {
        let aligned = if first == 0 {
            width
        } else {
            first.trailing_zeros().min(width)
        };
        let span = last - first;
        // The largest k with 2^k - 1 <= span.
        let fits = if span == u128::MAX {
            128
        } else {
            127 - (span + 1).leading_zeros()
        };
        let host = aligned.min(fits).min(width);
        // `host` is at most the width, so the prefix fits a byte.
        let prefix = (width - host) as u8;
        let cidr = Cidr::new(address(family, first), prefix).map_err(|e| {
            DeriveSnafu {
                what: "denied CIDR",
            }
            .into_error(BoxError::new(e))
        })?;
        out.push(cidr);
        if host >= 128 {
            return Ok(());
        }
        let end = first + ((1u128 << host) - 1);
        if end >= last {
            return Ok(());
        }
        first = end + 1;
    }
}

fn bits(address: IpAddr) -> u128 {
    match address {
        IpAddr::V4(v4) => u128::from(u32::from(v4)),
        IpAddr::V6(v6) => u128::from(v6),
    }
}

fn address(family: Family, bits: u128) -> IpAddr {
    match family {
        // The bits of an IPv4 range never exceed 32 bits.
        Family::V4 => IpAddr::V4(Ipv4Addr::from(bits as u32)),
        Family::V6 => IpAddr::V6(Ipv6Addr::from(bits)),
    }
}

/// The host bits of a prefix: the low `width - prefix` bits set.
fn host_mask(family: Family, prefix: u8) -> u128 {
    let host = u32::from(family.width().saturating_sub(prefix));
    if host >= 128 {
        u128::MAX
    } else {
        (1u128 << host) - 1
    }
}

#[cfg(test)]
#[path = "egress.test.rs"]
mod tests;

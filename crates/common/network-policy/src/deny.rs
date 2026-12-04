//! The deny set: what no guest reaches whatever its policy allows, merged into the fewest
//! non-overlapping ranges, and the NAT64 prefixes under which a destination also names the IPv4
//! address it embeds. Each process reads the operator's two lists once, at its start, and
//! builds the set from their text ([`parse_list`], [`DenySet::new`]); nothing here reads a file.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use sha2::{Digest, Sha256};
use snafu::ensure;

use crate::cidr::{Cidr, Family, canonical_address};
use crate::error::{InvalidDenySetSnafu, Result};

/// The node's own ranges: opened by nothing.
pub const NODE_RANGES: [&str; 6] = [
    "0.0.0.0/8",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "::/128",
    "::1/128",
    "fe80::/10",
];

/// The private ranges: opened only in the parts the internal allow file names.
pub const PRIVATE_RANGES: [&str; 5] = [
    "10.0.0.0/8",
    "100.64.0.0/10",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "fc00::/7",
];

/// Multicast and broadcast: opened by nothing.
pub const MULTICAST_RANGES: [&str; 3] = ["224.0.0.0/4", "255.255.255.255/32", "ff00::/8"];

/// An inclusive range of one family's addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AddressRange {
    /// The family.
    pub family: Family,
    /// The first address's bits.
    pub first: u128,
    /// The last address's bits.
    pub last: u128,
}

impl AddressRange {
    /// The range a network covers.
    pub fn of(cidr: Cidr) -> Self {
        let (family, first) = bits(cidr.network());
        let host = u32::from(cidr.family().width() - cidr.prefix());
        let mask = if host >= 128 {
            u128::MAX
        } else {
            (1u128 << host) - 1
        };
        AddressRange {
            family,
            first,
            last: first | mask,
        }
    }

    /// The first address.
    pub fn first_address(&self) -> IpAddr {
        address(self.family, self.first)
    }

    /// The last address.
    pub fn last_address(&self) -> IpAddr {
        address(self.family, self.last)
    }

    /// The fewest networks that cover the range, in address order.
    pub fn networks(&self) -> Vec<Cidr> {
        let width = u32::from(self.family.width());
        let mut out = Vec::new();
        let mut first = self.first;
        loop {
            let aligned = if first == 0 {
                width
            } else {
                first.trailing_zeros().min(width)
            };
            let span = self.last - first;
            let fits = if span == u128::MAX {
                128
            } else {
                127 - (span + 1).leading_zeros()
            };
            let host = aligned.min(fits).min(width);
            // `host` is at most the width, so the prefix fits a byte.
            let prefix = (width - host) as u8;
            if let Ok(cidr) = Cidr::new(address(self.family, first), prefix) {
                out.push(cidr);
            }
            if host >= 128 {
                return out;
            }
            let end = first + ((1u128 << host) - 1);
            if end >= self.last {
                return out;
            }
            first = end + 1;
        }
    }
}

/// The bits of an address in its canonical form.
pub fn bits(address: IpAddr) -> (Family, u128) {
    match canonical_address(address) {
        IpAddr::V4(v4) => (Family::V4, u128::from(u32::from(v4))),
        IpAddr::V6(v6) => (Family::V6, u128::from(v6)),
    }
}

fn address(family: Family, bits: u128) -> IpAddr {
    match family {
        // IPv4 bits never exceed 32 bits.
        Family::V4 => IpAddr::V4(Ipv4Addr::from(bits as u32)),
        Family::V6 => IpAddr::V6(Ipv6Addr::from(bits)),
    }
}

/// Merges ranges: sorted, with covered and adjacent ranges joined.
pub fn merge(mut ranges: Vec<AddressRange>) -> Vec<AddressRange> {
    ranges.sort_unstable();
    let mut merged: Vec<AddressRange> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last)
                if last.family == range.family
                    && (last.last == u128::MAX || range.first <= last.last + 1) =>
            {
                last.last = last.last.max(range.last);
            }
            _ => merged.push(range),
        }
    }
    merged
}

/// `ranges` without the addresses of `holes`; both merged.
fn subtract(ranges: &[AddressRange], holes: &[AddressRange]) -> Vec<AddressRange> {
    let mut out = Vec::new();
    for range in ranges {
        let mut pieces = vec![*range];
        for hole in holes.iter().filter(|hole| hole.family == range.family) {
            pieces = pieces
                .into_iter()
                .flat_map(|piece| {
                    let mut kept = Vec::with_capacity(2);
                    if hole.last < piece.first || hole.first > piece.last {
                        kept.push(piece);
                        return kept;
                    }
                    if hole.first > piece.first {
                        kept.push(AddressRange {
                            last: hole.first - 1,
                            ..piece
                        });
                    }
                    if hole.last < piece.last {
                        kept.push(AddressRange {
                            first: hole.last + 1,
                            ..piece
                        });
                    }
                    kept
                })
                .collect();
        }
        out.extend(pieces);
    }
    merge(out)
}

fn ranges_of(texts: &[&str]) -> Vec<AddressRange> {
    texts
        .iter()
        .filter_map(|text| Cidr::parse(text).ok())
        .map(AddressRange::of)
        .collect()
}

/// The node's deny set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DenySet {
    ranges: Vec<AddressRange>,
}

impl DenySet {
    /// The deny set of the operator's lists: `allowed` opens parts of the private ranges (a
    /// range outside them is refused), `denied` adds ranges and wins over `allowed`.
    pub fn new(allowed: &[Cidr], denied: &[Cidr]) -> Result<Self> {
        let private = merge(ranges_of(&PRIVATE_RANGES));
        let allowed: Vec<AddressRange> =
            allowed.iter().map(|cidr| AddressRange::of(*cidr)).collect();
        for range in &allowed {
            let inside = private.iter().any(|p| {
                p.family == range.family && p.first <= range.first && range.last <= p.last
            });
            ensure!(
                inside,
                InvalidDenySetSnafu {
                    reason: format!(
                        "the internal allow list names {}-{}, outside the private ranges",
                        range.first_address(),
                        range.last_address()
                    ),
                }
            );
        }
        let mut ranges = ranges_of(&NODE_RANGES);
        ranges.extend(ranges_of(&MULTICAST_RANGES));
        ranges.extend(subtract(&private, &merge(allowed)));
        ranges.extend(denied.iter().map(|cidr| AddressRange::of(*cidr)));
        Ok(DenySet {
            ranges: merge(ranges),
        })
    }

    /// The merged, sorted, non-overlapping ranges.
    pub fn ranges(&self) -> &[AddressRange] {
        &self.ranges
    }

    /// The ranges as the fewest networks.
    pub fn networks(&self) -> Vec<Cidr> {
        self.ranges
            .iter()
            .flat_map(AddressRange::networks)
            .collect()
    }

    /// The ranges of one family.
    pub fn family(&self, family: Family) -> impl Iterator<Item = &AddressRange> {
        self.ranges
            .iter()
            .filter(move |range| range.family == family)
    }

    /// Whether the set denies `destination`: a deny of either address it names wins.
    pub fn denies(&self, destination: &Destination) -> bool {
        destination
            .addresses()
            .any(|address| self.contains(address))
    }

    /// Whether the set holds `address`, in its canonical form.
    pub fn contains(&self, address: IpAddr) -> bool {
        let (family, bits) = bits(address);
        let index = self
            .ranges
            .partition_point(|range| (range.family, range.first) <= (family, bits));
        index
            .checked_sub(1)
            .and_then(|index| self.ranges.get(index))
            .is_some_and(|range| range.family == family && bits <= range.last)
    }

    /// The deny set's digest: SHA-256 over `agentrun-deny-set`, a NUL, format 1, the count of
    /// ranges (u32 big-endian), then each range's family tag and its first and last address
    /// bytes. A change of the set is a change of every effective digest.
    pub fn digest(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(b"agentrun-deny-set\x00\x01");
        hash.update((self.ranges.len() as u32).to_be_bytes());
        for range in &self.ranges {
            hash.update([range.family.tag()]);
            for value in [range.first, range.last] {
                match range.family {
                    // IPv4 bits never exceed 32 bits.
                    Family::V4 => hash.update((value as u32).to_be_bytes()),
                    Family::V6 => hash.update(value.to_be_bytes()),
                }
            }
        }
        hash.finalize().into()
    }
}

/// Parses an operator's list of networks: one address or network a line; `#` begins a comment;
/// blank lines are skipped.
pub fn parse_list(text: &str) -> Result<Vec<Cidr>> {
    let mut out = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let cidr = Cidr::parse(line).map_err(|_| {
            InvalidDenySetSnafu {
                reason: format!(
                    "line {} is not an address or a network: {line:?}",
                    number + 1
                ),
            }
            .build()
        })?;
        out.push(cidr);
    }
    Ok(out)
}

/// A NAT64 prefix of length 32, 40, 48, 56, 64 or 96 (RFC 6052).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Nat64Prefix(Cidr);

impl Nat64Prefix {
    /// The well-known prefix (RFC 6052).
    pub const WELL_KNOWN: &str = "64:ff9b::/96";

    /// Checks a prefix.
    pub fn new(prefix: Cidr) -> Result<Self> {
        ensure!(
            prefix.family() == Family::V6 && [32, 40, 48, 56, 64, 96].contains(&prefix.prefix()),
            InvalidDenySetSnafu {
                reason: format!(
                    "{prefix} is no NAT64 prefix (an IPv6 /32, /40, /48, /56, /64 or /96)"
                ),
            }
        );
        Ok(Nat64Prefix(prefix))
    }

    /// Checks a list: no prefix overlaps another.
    pub fn list(prefixes: &[Cidr]) -> Result<Vec<Nat64Prefix>> {
        let checked: Vec<Nat64Prefix> = prefixes
            .iter()
            .map(|prefix| Nat64Prefix::new(*prefix))
            .collect::<Result<_>>()?;
        for (index, a) in checked.iter().enumerate() {
            for b in &checked[index + 1..] {
                ensure!(
                    !overlaps(a.0, b.0),
                    InvalidDenySetSnafu {
                        reason: format!("the NAT64 prefixes {} and {} overlap", a.0, b.0),
                    }
                );
            }
        }
        Ok(checked)
    }

    /// The prefix.
    pub fn cidr(&self) -> Cidr {
        self.0
    }

    /// The IPv4 address `address` embeds, where it lies under the prefix.
    pub fn embedded(&self, address: Ipv6Addr) -> Option<Ipv4Addr> {
        if !self.0.contains(IpAddr::V6(address)) {
            return None;
        }
        let b = address.octets();
        // Bits 64 to 71 (byte 8) are the reserved octet, never part of the address.
        let v4 = match self.0.prefix() {
            32 => [b[4], b[5], b[6], b[7]],
            40 => [b[5], b[6], b[7], b[9]],
            48 => [b[6], b[7], b[9], b[10]],
            56 => [b[7], b[9], b[10], b[11]],
            64 => [b[9], b[10], b[11], b[12]],
            _ => [b[12], b[13], b[14], b[15]],
        };
        Some(Ipv4Addr::from(v4))
    }
}

/// Whether two networks share an address.
pub fn overlaps(a: Cidr, b: Cidr) -> bool {
    let (a, b) = (AddressRange::of(a), AddressRange::of(b));
    a.family == b.family && a.first <= b.last && b.first <= a.last
}

/// A destination in its canonical form: the address with an IPv4-mapped address unmapped, and
/// the IPv4 address a NAT64 prefix embeds in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Destination {
    /// The canonical address.
    pub address: IpAddr,
    /// The IPv4 address a NAT64 prefix embeds, if one does.
    pub embedded: Option<Ipv4Addr>,
}

impl Destination {
    /// The canonical form of `address` under `nat64`.
    pub fn of(address: IpAddr, nat64: &[Nat64Prefix]) -> Self {
        let address = canonical_address(address);
        let embedded = match address {
            IpAddr::V6(v6) => nat64.iter().find_map(|prefix| prefix.embedded(v6)),
            IpAddr::V4(_) => None,
        };
        Destination { address, embedded }
    }

    /// Every address the destination names: a deny of either wins, an allow may match either.
    pub fn addresses(&self) -> impl Iterator<Item = IpAddr> {
        std::iter::once(self.address).chain(self.embedded.map(IpAddr::V4))
    }
}

#[cfg(test)]
#[path = "deny.test.rs"]
mod tests;

//! The deny set: what no guest reaches whatever its policy allows, merged into the fewest
//! non-overlapping ranges, with the NAT64 prefixes under which a destination also names the IPv4
//! address it embeds. Each process reads the operator's two lists once, at its start, and
//! builds the set from their text ([`DenySet::of_lists`]); nothing here reads a file.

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

/// The source address of the connections an egress worker opens to the node's own servers of a
/// guest's live mounts, and of no other: the kernel lets a worker reach loopback from it alone.
pub const FORWARD_SOURCE: Ipv4Addr = Ipv4Addr::new(127, 77, 0, 2);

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
    /// The range of one address.
    pub fn one(address: IpAddr) -> Self {
        let (family, bits) = bits(address);
        AddressRange {
            family,
            first: bits,
            last: bits,
        }
    }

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
    /// Sorted, the well-known one among them.
    nat64: Vec<Nat64Prefix>,
}

impl DenySet {
    /// The deny set of the text of the operator's two lists (see [`parse_list`]) and the
    /// NAT64 prefixes the operator names.
    pub fn of_lists(allowed: &str, denied: &str, nat64: &[Cidr]) -> Result<Self> {
        DenySet::new(&parse_list(allowed)?, &parse_list(denied)?, nat64)
    }

    /// The deny set of the operator's lists: `allowed` opens parts of the private ranges (a
    /// range outside them is refused), `denied` adds ranges and wins over `allowed`. A
    /// destination is judged under each prefix of `nat64` and under the well-known one.
    pub fn new(allowed: &[Cidr], denied: &[Cidr], nat64: &[Cidr]) -> Result<Self> {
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
            nat64: Nat64Prefix::with_well_known(nat64)?,
        })
    }

    /// The NAT64 prefixes, the well-known one among them.
    pub fn nat64(&self) -> &[Nat64Prefix] {
        &self.nat64
    }

    /// The canonical form of `address` under the set's NAT64 prefixes.
    pub fn destination(&self, address: IpAddr) -> Destination {
        Destination::of(address, &self.nat64)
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

    /// The ranges of one family as a host that knows no NAT64 meets them in its packets: the
    /// IPv6 ones hold each denied IPv4 network under each prefix too.
    pub fn on_the_wire(&self, family: Family) -> Vec<AddressRange> {
        let mut ranges: Vec<AddressRange> = self.family(family).copied().collect();
        if family == Family::V6 {
            let denied: Vec<Cidr> = self
                .family(Family::V4)
                .flat_map(AddressRange::networks)
                .collect();
            for prefix in &self.nat64 {
                let embedding = denied
                    .iter()
                    .filter_map(|network| prefix.embedding(*network));
                ranges.extend(embedding.map(AddressRange::of));
            }
        }
        merge(ranges)
    }

    /// Whether a flow to `address` is denied: a deny of either address it names wins.
    pub fn denies(&self, address: IpAddr) -> bool {
        self.destination(address)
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
    /// bytes, then the count of NAT64 prefixes (u32 big-endian) and each one's address bytes and
    /// length. A change of the set is a change of every effective digest.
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
        hash.update((self.nat64.len() as u32).to_be_bytes());
        for Nat64Prefix(prefix) in &self.nat64 {
            hash.update(prefix.address_bytes());
            hash.update([prefix.prefix()]);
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    /// Checks the prefixes an operator names and adds the well-known one, sorted: none overlaps
    /// another.
    pub fn with_well_known(prefixes: &[Cidr]) -> Result<Vec<Nat64Prefix>> {
        let mut checked = vec![Nat64Prefix::new(Cidr::parse(Nat64Prefix::WELL_KNOWN)?)?];
        for prefix in prefixes {
            let prefix = Nat64Prefix::new(*prefix)?;
            // The operator may name the well-known one.
            if checked.first() != Some(&prefix) {
                checked.push(prefix);
            }
        }
        checked.sort_unstable();
        // Networks that overlap are one inside the other, so side by side once sorted.
        for pair in checked.windows(2) {
            if let [a, b] = pair {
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

    /// The network of the addresses that embed one of the IPv4 `network`. Where the IPv4 bits go
    /// past the reserved octet it is the one with that octet zero, as a translator writes it; an
    /// address with another value there is told by [`Nat64Prefix::embedded`] alone.
    pub fn embedding(&self, network: Cidr) -> Option<Cidr> {
        let IpAddr::V4(v4) = network.network() else {
            return None;
        };
        let IpAddr::V6(base) = self.0.network() else {
            return None;
        };
        let mut octets = base.octets();
        let places = (usize::from(self.0.prefix() / 8)..).filter(|place| *place != 8);
        for (place, octet) in places.zip(v4.octets()) {
            *octets.get_mut(place)? = octet;
        }
        let end = self.0.prefix() + network.prefix();
        let skipped = self.0.prefix() < 96 && end > 64;
        let end = if skipped { end + 8 } else { end };
        Cidr::new(IpAddr::V6(Ipv6Addr::from(octets)), end).ok()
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

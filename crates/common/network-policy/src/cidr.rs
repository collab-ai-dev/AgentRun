//! Address ranges: parsing, the canonical form of an address, aggregation and lookup.

use std::borrow::Cow;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{InvalidCidrSnafu, Result};

/// An address family. The discriminant is the family's tag in the canonical bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    /// IPv4.
    V4 = 4,
    /// IPv6.
    V6 = 6,
}

impl Family {
    /// The family's tag in the canonical bytes.
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// The family of a tag, if any.
    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            4 => Some(Family::V4),
            6 => Some(Family::V6),
            _ => None,
        }
    }

    /// The address width in bits.
    pub const fn width(self) -> u8 {
        match self {
            Family::V4 => 32,
            Family::V6 => 128,
        }
    }

    /// The address length in bytes.
    pub const fn address_len(self) -> usize {
        match self {
            Family::V4 => 4,
            Family::V6 => 16,
        }
    }
}

/// A network: an address with its host bits cleared and a prefix length. An IPv4-mapped IPv6
/// network is held as the IPv4 network it maps.
///
/// Networks order by family, then address, then prefix length.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cidr {
    family: Family,
    bits: u128,
    prefix: u8,
}

impl Cidr {
    /// The network of `address` with `prefix` bits: host bits are cleared and an IPv4-mapped
    /// address is unmapped. A prefix longer than the family's width, or an IPv4-mapped prefix
    /// shorter than 96 bits, is refused.
    pub fn new(address: IpAddr, prefix: u8) -> Result<Self> {
        Cidr::build(address, prefix).map_err(|reason| {
            InvalidCidrSnafu {
                cidr: format!("{address}/{prefix}"),
                reason,
            }
            .build()
        })
    }

    /// Parses `address/prefix`, or a bare address as a network of one address.
    pub fn parse(text: &str) -> Result<Self> {
        Cidr::parse_text(text).map_err(|reason| InvalidCidrSnafu { cidr: text, reason }.build())
    }

    fn parse_text(text: &str) -> std::result::Result<Self, &'static str> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (text, None),
        };
        let address: IpAddr = address.parse().map_err(|_| "not an IP address")?;
        let width = match address {
            IpAddr::V4(_) => Family::V4.width(),
            IpAddr::V6(_) => Family::V6.width(),
        };
        let prefix = match prefix {
            None => width,
            Some(digits) => {
                if digits.is_empty()
                    || digits.len() > 3
                    || !digits.bytes().all(|byte| byte.is_ascii_digit())
                {
                    return Err("the prefix length is not a decimal number");
                }
                digits
                    .parse::<u8>()
                    .map_err(|_| "the prefix length is out of range")?
            }
        };
        Cidr::build(address, prefix)
    }

    fn build(address: IpAddr, prefix: u8) -> std::result::Result<Self, &'static str> {
        match address {
            IpAddr::V4(address) => {
                if prefix > Family::V4.width() {
                    return Err("the prefix length is out of range");
                }
                Ok(Cidr::from_bits(
                    Family::V4,
                    u128::from(u32::from(address)),
                    prefix,
                ))
            }
            IpAddr::V6(address) => {
                if prefix > Family::V6.width() {
                    return Err("the prefix length is out of range");
                }
                if let Some(mapped) = address.to_ipv4_mapped() {
                    if prefix < 96 {
                        return Err("an IPv4-mapped prefix is shorter than 96 bits");
                    }
                    return Ok(Cidr::from_bits(
                        Family::V4,
                        u128::from(u32::from(mapped)),
                        prefix - 96,
                    ));
                }
                Ok(Cidr::from_bits(Family::V6, u128::from(address), prefix))
            }
        }
    }

    /// A network from address bits, clearing the host bits. `prefix` is at most the width.
    fn from_bits(family: Family, bits: u128, prefix: u8) -> Self {
        Cidr {
            family,
            bits: bits & !host_mask(family, prefix),
            prefix,
        }
    }

    /// The network's family.
    pub fn family(&self) -> Family {
        self.family
    }

    /// The network address.
    pub fn network(&self) -> IpAddr {
        address_of(self.family, self.bits)
    }

    /// The prefix length.
    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    /// The network address's bytes in network order: 4 for IPv4, 16 for IPv6.
    pub fn address_bytes(&self) -> Vec<u8> {
        match self.network() {
            IpAddr::V4(address) => address.octets().to_vec(),
            IpAddr::V6(address) => address.octets().to_vec(),
        }
    }

    /// Whether the network holds `address`, in its canonical form.
    pub fn contains(&self, address: IpAddr) -> bool {
        let (family, bits) = canonical_bits(address);
        family == self.family && bits >= self.bits && bits <= self.last()
    }

    fn last(&self) -> u128 {
        self.bits | host_mask(self.family, self.prefix)
    }
}

impl fmt::Display for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network(), self.prefix)
    }
}

impl fmt::Debug for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Cidr {
    type Err = crate::PolicyError;

    fn from_str(text: &str) -> Result<Self> {
        Cidr::parse(text)
    }
}

impl Serialize for Cidr {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Cidr {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <Cow<'de, str>>::deserialize(deserializer)?;
        Cidr::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// The canonical form of a destination: an IPv4-mapped IPv6 address (`::ffff:a.b.c.d`) is the
/// IPv4 address; every other address is itself.
pub fn canonical_address(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => address,
        },
        IpAddr::V4(_) => address,
    }
}

fn canonical_bits(address: IpAddr) -> (Family, u128) {
    match canonical_address(address) {
        IpAddr::V4(v4) => (Family::V4, u128::from(u32::from(v4))),
        IpAddr::V6(v6) => (Family::V6, u128::from(v6)),
    }
}

fn address_of(family: Family, bits: u128) -> IpAddr {
    match family {
        // The bits of an IPv4 network never exceed 32 bits.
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

/// The fewest networks that cover exactly the union of `cidrs`: covered and adjacent ranges are
/// merged, then the union is split into aligned blocks. The result is sorted by family, address
/// and prefix length, and its networks are disjoint.
pub(crate) fn aggregate(cidrs: &[Cidr]) -> Vec<Cidr> {
    let mut out = Vec::new();
    for family in [Family::V4, Family::V6] {
        let mut ranges: Vec<(u128, u128)> = cidrs
            .iter()
            .filter(|cidr| cidr.family == family)
            .map(|cidr| (cidr.bits, cidr.last()))
            .collect();
        ranges.sort_unstable();
        let mut merged: Vec<(u128, u128)> = Vec::with_capacity(ranges.len());
        for (first, last) in ranges {
            match merged.last_mut() {
                Some((_, end)) if *end == u128::MAX || first <= *end + 1 => {
                    *end = (*end).max(last);
                }
                _ => merged.push((first, last)),
            }
        }
        for (first, last) in merged {
            split(family, first, last, &mut out);
        }
    }
    out
}

/// Splits the range `first..=last` into the fewest aligned blocks, in address order.
fn split(family: Family, mut first: u128, last: u128, out: &mut Vec<Cidr>) {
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
        out.push(Cidr {
            family,
            bits: first,
            prefix,
        });
        if host >= 128 {
            return;
        }
        let end = first + ((1u128 << host) - 1);
        if end >= last {
            return;
        }
        first = end + 1;
    }
}

/// The networks of `cidrs` that share an address with `cidr`: one that holds it, or those that lie
/// in it. `cidrs` is sorted and disjoint, as [`aggregate`] gives them.
pub(crate) fn sharing(cidrs: &[Cidr], cidr: Cidr) -> &[Cidr] {
    let from = cidrs.partition_point(|one| (one.family, one.last()) < (cidr.family, cidr.bits));
    let to = cidrs.partition_point(|one| (one.family, one.bits) <= (cidr.family, cidr.last()));
    cidrs.get(from..to).unwrap_or_default()
}

/// Whether `address`, in its canonical form, lies in one of `cidrs`. `cidrs` is sorted and
/// disjoint, as [`aggregate`] gives them.
pub(crate) fn contains_any(cidrs: &[Cidr], address: IpAddr) -> bool {
    let (family, bits) = canonical_bits(address);
    let index = cidrs.partition_point(|cidr| (cidr.family, cidr.bits) <= (family, bits));
    index
        .checked_sub(1)
        .and_then(|index| cidrs.get(index))
        .is_some_and(|cidr| cidr.family == family && bits <= cidr.last())
}

#[cfg(test)]
#[path = "cidr.test.rs"]
mod tests;

//! ICMP messages: a guest's echo request as the hub's raw socket hands it over, the reply it gets,
//! and the errors a guest's packet met on its way, which quote the packet as the guest sent it.

use std::net::{IpAddr, Ipv6Addr};
use std::ops::Range;

use crate::sys::IcmpError;

/// The bytes of an echo message's header.
pub const HEADER: usize = 8;
/// The IP protocol numbers of what an error quotes.
const ICMP: u8 = 1;
pub(crate) const UDP: u8 = 17;
const ICMPV6: u8 = 58;

/// The type of an echo request, and of its reply, to `address`.
const fn echo_types(address: IpAddr) -> (u8, u8) {
    match address {
        IpAddr::V4(_) => (8, 0),
        IpAddr::V6(_) => (128, 129),
    }
}

/// The Internet checksum of `bytes`.
pub fn checksum(bytes: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for pair in bytes.chunks(2) {
        let word = match pair {
            [high, low] => u16::from_be_bytes([*high, *low]),
            [high] => u16::from_be_bytes([*high, 0]),
            _ => 0,
        };
        sum += u32::from(word);
    }
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !u16::try_from(sum).unwrap_or(u16::MAX)
}

/// Where the ICMP message of the IPv4 packet `packet` is in it, with the packet's sender, its
/// destination and its hop limit. `None` for what is no whole packet.
pub fn parts_of_v4(packet: &[u8]) -> Option<(IpAddr, IpAddr, u8, Range<usize>)> {
    let header = usize::from(packet.first()? & 0x0f) * 4;
    let total = usize::from(u16::from_be_bytes([*packet.get(2)?, *packet.get(3)?]));
    if packet[0] >> 4 != 4 || header < 20 || total < header || total > packet.len() {
        return None;
    }
    // A fragment is no message: the more-fragments bit, or an offset.
    if u16::from_be_bytes([packet[6], packet[7]]) & 0x3fff != 0 || packet[9] != ICMP {
        return None;
    }
    let address = |at: usize| {
        let octets = <[u8; 4]>::try_from(&packet[at..at + 4]).ok()?;
        Some(IpAddr::from(octets))
    };
    Some((address(12)?, address(16)?, packet[8], header..total))
}

/// A guest's echo request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EchoRequest {
    /// Its hop limit.
    pub hops: u8,
    /// The message, from its type on.
    pub message: Vec<u8>,
}

impl EchoRequest {
    /// The request to `destination` that `message` is, if it is a whole one with a hop to go.
    pub fn of(destination: IpAddr, hops: u8, message: Vec<u8>) -> Option<Self> {
        let (request, _) = echo_types(destination);
        let whole = message.len() >= HEADER && message[..2] == [request, 0] && hops > 0;
        // The kernel has checked an ICMPv6 message, whose sum covers its addresses.
        let sound = destination.is_ipv6() || checksum(&message) == 0;
        (whole && sound).then_some(EchoRequest { hops, message })
    }

    /// The identifier, which the guest tells the replies of its programs apart by.
    pub fn identifier(&self) -> u16 {
        u16::from_be_bytes([self.message[4], self.message[5]])
    }

    /// Its header.
    pub fn header(&self) -> [u8; HEADER] {
        let mut header = [0; HEADER];
        header.copy_from_slice(&self.message[..HEADER]);
        header
    }
}

/// Makes `message`, a reply that came from `source`, the reply to a guest's request with
/// `identifier`. Whether it is a reply at all.
pub fn address_reply(message: &mut [u8], source: IpAddr, identifier: u16) -> bool {
    let (_, reply) = echo_types(source);
    if message.len() < HEADER || message[..2] != [reply, 0] {
        return false;
    }
    message[2..4].fill(0);
    message[4..6].copy_from_slice(&identifier.to_be_bytes());
    // The kernel fills ICMPv6's sum.
    if source.is_ipv4() {
        let sum = checksum(message);
        message[2..4].copy_from_slice(&sum.to_be_bytes());
    }
    true
}

/// A packet of a guest, as an ICMP error quotes it: its IP header, and the first bytes of what the
/// packet carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    /// The IP protocol it carried.
    pub protocol: u8,
    /// Its sender, as the hub translated it.
    pub from: IpAddr,
    /// The destination the guest named.
    pub to: IpAddr,
    /// The first bytes of what it carried: a transport's header.
    pub head: [u8; 8],
    /// The bytes it carried.
    pub length: usize,
}

impl Quote {
    /// The quote of an echo request from `from` to `to` whose header is `head`, of `length` bytes,
    /// that an error is about. The error names the request by its sequence number: an earlier
    /// request than the last has the same header but for that and its sum.
    pub fn of_echo(
        from: IpAddr,
        to: IpAddr,
        mut head: [u8; 8],
        length: usize,
        error: &IcmpError,
    ) -> Self {
        if head[6..] != error.head[6..] {
            head[6..].copy_from_slice(&error.head[6..]);
            head[2..4].fill(0);
        }
        Quote {
            protocol: if to.is_ipv4() { ICMP } else { ICMPV6 },
            from,
            to,
            head,
            length,
        }
    }
}

/// The ICMP message that carries `error` to the guest: its header, then the quote of the guest's
/// packet, none of whose payload is in it. ICMPv4 is checksummed here; the kernel fills ICMPv6's.
pub fn error_message(error: &IcmpError, quote: &Quote) -> Vec<u8> {
    let length = u16::try_from(quote.length).unwrap_or(u16::MAX);
    match (quote.from, quote.to) {
        (IpAddr::V4(from), IpAddr::V4(to)) => {
            let mut message = Vec::with_capacity(8 + 20 + 8);
            message.extend_from_slice(&[error.kind, error.code, 0, 0, 0, 0]);
            message.extend_from_slice(&u16::try_from(error.info).unwrap_or(u16::MAX).to_be_bytes());
            let mut header = [0u8; 20];
            header[0] = 0x45;
            header[2..4].copy_from_slice(&length.saturating_add(20).to_be_bytes());
            header[8] = 64;
            header[9] = quote.protocol;
            header[12..16].copy_from_slice(&from.octets());
            header[16..20].copy_from_slice(&to.octets());
            let sum = checksum(&header);
            header[10..12].copy_from_slice(&sum.to_be_bytes());
            message.extend_from_slice(&header);
            message.extend_from_slice(&quote.head);
            let sum = checksum(&message);
            message[2..4].copy_from_slice(&sum.to_be_bytes());
            message
        }
        (from, to) => {
            let mut message = Vec::with_capacity(8 + 40 + 8);
            message.extend_from_slice(&[error.kind, error.code, 0, 0]);
            message.extend_from_slice(&error.info.to_be_bytes());
            let mut header = [0u8; 40];
            header[0] = 0x60;
            header[4..6].copy_from_slice(&length.to_be_bytes());
            header[6] = quote.protocol;
            header[7] = 64;
            header[8..24].copy_from_slice(&v6_of(from).octets());
            header[24..40].copy_from_slice(&v6_of(to).octets());
            message.extend_from_slice(&header);
            message.extend_from_slice(&quote.head);
            message
        }
    }
}

fn v6_of(address: IpAddr) -> Ipv6Addr {
    match address {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    }
}

#[cfg(test)]
#[path = "icmp.test.rs"]
mod tests;

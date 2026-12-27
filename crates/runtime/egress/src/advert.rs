//! The answer to a guest's router solicitation. A guest that has IPv6 alone and takes its resolver
//! from the network, as Android does, solicits a router once at its start; where the node's
//! resolver is an IPv6 address the worker answers for the gateway, with the resolver and nothing
//! else. The gateway is no router that this way becomes known: the guest has its address and its
//! route already.
//!
//! The solicitation comes by the admission's raw socket on the guest's TAP, which takes echo
//! requests too, so no other guest's worker has one to look at.

use std::net::Ipv6Addr;
use std::time::Duration;

use tokio::time::Instant;

/// The gateway's link-local address: that of the MAC every TAP answers for.
pub const GATEWAY: Ipv6Addr = Ipv6Addr::new(0xfe80, 0, 0, 0, 0x0053, 0x42ff, 0xfe00, 0x0001);
/// Every router of a link, which a solicitation goes to.
pub const ALL_ROUTERS: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 2);
/// Every node of a link, which an advertisement goes to.
pub const ALL_NODES: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);

/// The ICMPv6 types of a solicitation and of an advertisement.
pub(crate) const SOLICITATION: u8 = 133;
const ADVERTISEMENT: u8 = 134;
/// The hop limit of both: a packet with another one has passed a router.
pub(crate) const HOPS: u8 = 255;
/// The time between two answers to one guest.
const APART: Duration = Duration::from_secs(1);

/// Whether an ICMPv6 message to `destination` is a router solicitation of the guest on the link.
pub(crate) fn is_solicitation(destination: std::net::IpAddr, hops: u8, message: &[u8]) -> bool {
    destination == ALL_ROUTERS
        && hops == HOPS
        && message.len() >= 8
        && message[..2] == [SOLICITATION, 0]
}

/// An advertisement that names `resolver` for good. Its router lifetime is 0, so the guest takes no
/// default route from it, and it names no prefix, so the guest makes no address. The kernel fills
/// its sum.
pub fn advertisement(resolver: Ipv6Addr) -> [u8; 40] {
    /// The option of recursive DNS servers, in units of 8 bytes with one address.
    const RESOLVERS: [u8; 2] = [25, 3];
    let mut message = [0; 40];
    message[0] = ADVERTISEMENT;
    message[16..18].copy_from_slice(&RESOLVERS);
    message[20..24].copy_from_slice(&u32::MAX.to_be_bytes());
    message[24..].copy_from_slice(&resolver.octets());
    message
}

/// When a guest was answered last.
#[derive(Debug, Default)]
pub(crate) struct Answers(Option<Instant>);

impl Answers {
    /// Whether a solicitation that comes `now` is answered: one in a second is.
    pub(crate) fn take(&mut self, now: Instant) -> bool {
        let due = self.0.is_none_or(|last| now - last >= APART);
        if due {
            self.0 = Some(now);
        }
        due
    }
}

#[cfg(test)]
#[path = "advert.test.rs"]
mod tests;

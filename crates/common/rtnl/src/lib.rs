//! The rtnetlink requests that set a link, an address, a neighbour and a route, with no `ip`
//! process: [`LinkRequest`], [`AddressRequest`], [`NeighbourRequest`], [`RouteRequest`], and the
//! [`NetlinkSocket`] that sends them and waits for the kernel's acknowledgement.
//!
//! Each request encodes to one netlink message in the host's byte order, so the encoding is
//! tested on every platform. The socket's exchange runs over [`Datagrams`]: the kernel's
//! [`KernelSocket`] opens only on Linux and answers a typed `unsupported` elsewhere, and a fake
//! stands in for it in tests on any system.

#![forbid(unsafe_code)]

mod error;
mod message;
mod socket;

pub use error::Error;
pub use message::{
    AddressRequest, Ipv6AddrGenMode, LinkQuery, LinkRequest, NeighbourRequest, Reply, Request,
    RouteOrigin, RouteRequest, parse_reply,
};
pub use socket::{Datagrams, KernelSocket, NetlinkSocket};

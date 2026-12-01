//! The rtnetlink requests that set a link, an address, a neighbour and a route, with no `ip`
//! process: [`LinkRequest`], [`AddressRequest`], [`NeighbourRequest`], [`RouteRequest`], and the
//! [`NetlinkSocket`] that sends them and waits for the kernel's acknowledgement.
//!
//! Each request encodes to one netlink message in the host's byte order, so the encoding is
//! tested on every platform; the socket opens only on Linux and answers a typed `unsupported`
//! elsewhere.

#![forbid(unsafe_code)]

mod error;
mod message;
mod socket;

pub use error::Error;
pub use message::{
    AddressRequest, Ipv6AddrGenMode, LinkQuery, LinkRequest, NeighbourRequest, Reply, Request,
    RouteRequest, parse_reply,
};
pub use socket::NetlinkSocket;

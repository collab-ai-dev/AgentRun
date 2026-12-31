//! The netlink messages: a 16-byte header, the family's fixed header, then attributes, each
//! padded to 4 bytes, all in the host's byte order.

use std::net::IpAddr;

use snafu::ensure;

use crate::error::{Error, InvalidSnafu, ReplySnafu};

const NLMSG_HEADER: usize = 16;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
/// The answer to a refused request repeats no more of it than its header.
const NLM_F_CAPPED: u16 = 0x100;
/// The answer to a refused request carries attributes after what it repeats.
const NLM_F_ACK_TLVS: u16 = 0x200;
/// The kernel's sentence on a refusal.
const NLMSGERR_ATTR_MSG: u16 = 1;

const NLM_F_REQUEST: u16 = 0x1;
const NLM_F_ACK: u16 = 0x4;
const NLM_F_REPLACE: u16 = 0x100;
const NLM_F_EXCL: u16 = 0x200;
const NLM_F_CREATE: u16 = 0x400;

const RTM_NEWLINK: u16 = 16;
const RTM_GETLINK: u16 = 18;
const RTM_NEWADDR: u16 = 20;
const RTM_NEWROUTE: u16 = 24;
const RTM_NEWNEIGH: u16 = 28;

const AF_UNSPEC: u8 = 0;
const AF_INET: u8 = 2;
const AF_INET6: u8 = 10;

const IFF_UP: u32 = 0x1;
const IFLA_IFNAME: u16 = 3;
const IFLA_MTU: u16 = 4;
const IFLA_AF_SPEC: u16 = 26;
const IFLA_INET6_ADDR_GEN_MODE: u16 = 8;
const NLA_F_NESTED: u16 = 0x8000;

const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;
const IFA_FLAGS: u16 = 8;
const IFA_F_NODAD: u32 = 0x02;
const IFA_F_PERMANENT: u32 = 0x80;
const RT_SCOPE_UNIVERSE: u8 = 0;

const NDA_DST: u16 = 1;
const NDA_LLADDR: u16 = 2;
const NUD_PERMANENT: u16 = 0x80;

const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_GATEWAY: u16 = 5;
const RT_TABLE_MAIN: u8 = 254;
const RTPROT_BOOT: u8 = 3;
const RTPROT_RA: u8 = 9;
const RTN_UNICAST: u8 = 1;

/// The longest interface name, without its NUL.
const IFNAMSIZ: usize = 15;

/// A request the kernel acknowledges: it encodes to one message with `NLM_F_ACK`.
pub trait Request {
    /// The request's name in errors.
    const NAME: &'static str;

    /// The message with sequence number `sequence`.
    fn encode(&self, sequence: u32) -> Result<Vec<u8>, Error>;
}

/// How an IPv6 link generates its link-local address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ipv6AddrGenMode {
    /// From the link's MAC address (`addr_gen_mode=0`).
    Eui64,
    /// No link-local address.
    None,
    /// A stable private address.
    StablePrivacy,
    /// A random address.
    Random,
}

impl Ipv6AddrGenMode {
    fn value(self) -> u8 {
        match self {
            Ipv6AddrGenMode::Eui64 => 0,
            Ipv6AddrGenMode::None => 1,
            Ipv6AddrGenMode::StablePrivacy => 2,
            Ipv6AddrGenMode::Random => 3,
        }
    }
}

/// Sets a link's state, MTU and IPv6 address generation (`RTM_NEWLINK` on an existing index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkRequest {
    /// The link's index.
    pub index: u32,
    /// Bring the link up or down; `None` leaves it.
    pub up: Option<bool>,
    /// The MTU to set.
    pub mtu: Option<u32>,
    /// The IPv6 address generation mode to set.
    pub ipv6_addr_gen_mode: Option<Ipv6AddrGenMode>,
}

/// Adds or replaces an address on a link (`RTM_NEWADDR`), permanent, with no duplicate
/// detection where asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressRequest {
    /// The link's index.
    pub index: u32,
    /// The address.
    pub address: IpAddr,
    /// Its prefix length: at most 32 for IPv4, 128 for IPv6.
    pub prefix_len: u8,
    /// Mark the address `nodad`, so it is not tentative.
    pub no_dad: bool,
}

/// Holds a permanent neighbour (`RTM_NEWNEIGH`, `NUD_PERMANENT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeighbourRequest {
    /// The link's index.
    pub index: u32,
    /// The neighbour's address.
    pub address: IpAddr,
    /// Its MAC address.
    pub link_address: [u8; 6],
}

/// Who a route says it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteOrigin {
    /// The system's own setup (`RTPROT_BOOT`).
    Boot,
    /// A router's advertisement (`RTPROT_RA`): a system that takes its IPv6 routes from routers
    /// alone takes this one for its own.
    RouterAdvertisement,
}

impl RouteOrigin {
    fn value(self) -> u8 {
        match self {
            RouteOrigin::Boot => RTPROT_BOOT,
            RouteOrigin::RouterAdvertisement => RTPROT_RA,
        }
    }
}

/// Adds a route in the main table via a gateway (`RTM_NEWROUTE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteRequest {
    /// The output link's index.
    pub index: u32,
    /// The gateway.
    pub gateway: IpAddr,
    /// The destination and its prefix length; `None` is the default route.
    pub destination: Option<(IpAddr, u8)>,
    /// Who it says it comes from.
    pub origin: RouteOrigin,
    /// Whether it takes the place of a route to the same destination: else the kernel answers
    /// `EEXIST` and keeps that one.
    pub replaces: bool,
}

/// Asks for a link by name (`RTM_GETLINK`); the reply's index is [`Reply::Link`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkQuery {
    /// The interface name: 1 to 15 bytes.
    pub name: String,
}

/// One message of the kernel's reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The acknowledgement of the request with this sequence number.
    Ack {
        /// The request's sequence number.
        sequence: u32,
    },
    /// The kernel refused the request of `sequence`.
    Refused {
        /// The request's sequence number.
        sequence: u32,
        /// The kernel's errno.
        errno: i32,
        /// What the kernel says of it, where it does.
        reason: Option<String>,
    },
    /// A link's description, for a query: its index.
    Link {
        /// The request's sequence number.
        sequence: u32,
        /// The link's index.
        index: u32,
    },
    /// The end of a dump.
    Done {
        /// The request's sequence number.
        sequence: u32,
    },
    /// Another message, skipped.
    Other,
}

/// A message under construction.
struct Message {
    bytes: Vec<u8>,
}

impl Message {
    fn new(kind: u16, flags: u16, sequence: u32) -> Message {
        let mut bytes = Vec::with_capacity(64);
        bytes.extend_from_slice(&0u32.to_ne_bytes());
        bytes.extend_from_slice(&kind.to_ne_bytes());
        bytes.extend_from_slice(&(flags | NLM_F_REQUEST).to_ne_bytes());
        bytes.extend_from_slice(&sequence.to_ne_bytes());
        bytes.extend_from_slice(&0u32.to_ne_bytes());
        Message { bytes }
    }

    fn put(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn attribute(&mut self, kind: u16, payload: &[u8]) -> Result<(), Error> {
        let length = u16::try_from(4 + payload.len()).map_err(|_| {
            InvalidSnafu {
                reason: "an attribute is longer than 65,535 bytes",
            }
            .build()
        })?;
        self.bytes.extend_from_slice(&length.to_ne_bytes());
        self.bytes.extend_from_slice(&kind.to_ne_bytes());
        self.bytes.extend_from_slice(payload);
        self.pad();
        Ok(())
    }

    /// Opens a nested attribute; [`Message::close`] writes its length.
    fn open(&mut self, kind: u16) -> usize {
        let start = self.bytes.len();
        self.bytes.extend_from_slice(&0u16.to_ne_bytes());
        self.bytes
            .extend_from_slice(&(kind | NLA_F_NESTED).to_ne_bytes());
        start
    }

    fn close(&mut self, start: usize) -> Result<(), Error> {
        let length = u16::try_from(self.bytes.len() - start).map_err(|_| {
            InvalidSnafu {
                reason: "a nested attribute is longer than 65,535 bytes",
            }
            .build()
        })?;
        self.bytes[start..start + 2].copy_from_slice(&length.to_ne_bytes());
        Ok(())
    }

    fn pad(&mut self) {
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
    }

    fn finish(mut self) -> Result<Vec<u8>, Error> {
        self.pad();
        let length = u32::try_from(self.bytes.len()).map_err(|_| {
            InvalidSnafu {
                reason: "a message is longer than 4 GiB",
            }
            .build()
        })?;
        self.bytes[..4].copy_from_slice(&length.to_ne_bytes());
        Ok(self.bytes)
    }
}

fn family(address: IpAddr) -> u8 {
    match address {
        IpAddr::V4(_) => AF_INET,
        IpAddr::V6(_) => AF_INET6,
    }
}

fn octets(address: IpAddr) -> Vec<u8> {
    match address {
        IpAddr::V4(v4) => v4.octets().to_vec(),
        IpAddr::V6(v6) => v6.octets().to_vec(),
    }
}

fn check_prefix(address: IpAddr, prefix_len: u8) -> Result<(), Error> {
    let max = if address.is_ipv4() { 32 } else { 128 };
    ensure!(
        prefix_len <= max,
        InvalidSnafu {
            reason: "the prefix length is longer than the address",
        }
    );
    Ok(())
}

fn index_i32(index: u32) -> Result<[u8; 4], Error> {
    ensure!(
        index > 0 && i32::try_from(index).is_ok(),
        InvalidSnafu {
            reason: "a link index is 1 to 2,147,483,647",
        }
    );
    Ok(index.to_ne_bytes())
}

impl Request for LinkRequest {
    const NAME: &'static str = "a link change";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, Error> {
        let mut message = Message::new(RTM_NEWLINK, NLM_F_ACK, sequence);
        let (flags, change) = match self.up {
            Some(true) => (IFF_UP, IFF_UP),
            Some(false) => (0, IFF_UP),
            None => (0, 0),
        };
        // struct ifinfomsg: family, pad, type, index, flags, change.
        message.put(&[AF_UNSPEC, 0]);
        message.put(&0u16.to_ne_bytes());
        message.put(&index_i32(self.index)?);
        message.put(&flags.to_ne_bytes());
        message.put(&change.to_ne_bytes());
        if let Some(mtu) = self.mtu {
            message.attribute(IFLA_MTU, &mtu.to_ne_bytes())?;
        }
        if let Some(mode) = self.ipv6_addr_gen_mode {
            let spec = message.open(IFLA_AF_SPEC);
            let inet6 = message.open(u16::from(AF_INET6));
            message.attribute(IFLA_INET6_ADDR_GEN_MODE, &[mode.value()])?;
            message.close(inet6)?;
            message.close(spec)?;
        }
        message.finish()
    }
}

impl Request for AddressRequest {
    const NAME: &'static str = "an address";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, Error> {
        check_prefix(self.address, self.prefix_len)?;
        let mut flags = IFA_F_PERMANENT;
        if self.no_dad {
            flags |= IFA_F_NODAD;
        }
        let mut message = Message::new(
            RTM_NEWADDR,
            NLM_F_ACK | NLM_F_CREATE | NLM_F_REPLACE,
            sequence,
        );
        // struct ifaddrmsg: family, prefix length, flags (the low byte), scope, index.
        message.put(&[
            family(self.address),
            self.prefix_len,
            (flags & 0xff) as u8,
            RT_SCOPE_UNIVERSE,
        ]);
        message.put(&index_i32(self.index)?);
        let address = octets(self.address);
        message.attribute(IFA_LOCAL, &address)?;
        message.attribute(IFA_ADDRESS, &address)?;
        message.attribute(IFA_FLAGS, &flags.to_ne_bytes())?;
        message.finish()
    }
}

impl Request for NeighbourRequest {
    const NAME: &'static str = "a neighbour";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, Error> {
        let mut message = Message::new(
            RTM_NEWNEIGH,
            NLM_F_ACK | NLM_F_CREATE | NLM_F_REPLACE,
            sequence,
        );
        // struct ndmsg: family, pad, pad, ifindex, state, flags, type.
        message.put(&[family(self.address), 0]);
        message.put(&0u16.to_ne_bytes());
        message.put(&index_i32(self.index)?);
        message.put(&NUD_PERMANENT.to_ne_bytes());
        message.put(&[0, 0]);
        message.attribute(NDA_DST, &octets(self.address))?;
        message.attribute(NDA_LLADDR, &self.link_address)?;
        message.finish()
    }
}

impl Request for RouteRequest {
    const NAME: &'static str = "a route";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, Error> {
        let (destination, destination_len) = match self.destination {
            Some((address, prefix_len)) => {
                check_prefix(address, prefix_len)?;
                ensure!(
                    address.is_ipv4() == self.gateway.is_ipv4(),
                    InvalidSnafu {
                        reason: "the destination and the gateway are of two families",
                    }
                );
                (Some(address), prefix_len)
            }
            None => (None, 0),
        };
        let over = if self.replaces {
            NLM_F_REPLACE
        } else {
            NLM_F_EXCL
        };
        let mut message = Message::new(RTM_NEWROUTE, NLM_F_ACK | NLM_F_CREATE | over, sequence);
        // struct rtmsg: family, dst_len, src_len, tos, table, protocol, scope, type, flags.
        message.put(&[
            family(self.gateway),
            destination_len,
            0,
            0,
            RT_TABLE_MAIN,
            self.origin.value(),
            RT_SCOPE_UNIVERSE,
            RTN_UNICAST,
        ]);
        message.put(&0u32.to_ne_bytes());
        if let Some(address) = destination {
            message.attribute(RTA_DST, &octets(address))?;
        }
        message.attribute(RTA_GATEWAY, &octets(self.gateway))?;
        message.attribute(RTA_OIF, &index_i32(self.index)?)?;
        message.finish()
    }
}

impl LinkQuery {
    /// The query with sequence number `sequence`.
    pub fn encode(&self, sequence: u32) -> Result<Vec<u8>, Error> {
        ensure!(
            (1..=IFNAMSIZ).contains(&self.name.len()) && !self.name.contains('\0'),
            InvalidSnafu {
                reason: "an interface name is 1 to 15 bytes with no NUL",
            }
        );
        let mut message = Message::new(RTM_GETLINK, 0, sequence);
        message.put(&[AF_UNSPEC, 0]);
        message.put(&0u16.to_ne_bytes());
        message.put(&0i32.to_ne_bytes());
        message.put(&0u32.to_ne_bytes());
        message.put(&0u32.to_ne_bytes());
        let mut name = self.name.as_bytes().to_vec();
        name.push(0);
        message.attribute(IFLA_IFNAME, &name)?;
        message.finish()
    }
}

/// What the kernel says of a refusal in `body`, the answer after its header: an attribute after
/// the request it repeats, whole or its header alone, as `flags` tells.
fn refusal_text(flags: u16, body: &[u8]) -> Option<String> {
    if flags & NLM_F_ACK_TLVS == 0 {
        return None;
    }
    // The error, then the request.
    let request = body.get(4..)?;
    let repeated = if flags & NLM_F_CAPPED != 0 {
        NLMSG_HEADER
    } else {
        u32_at(request.get(..4)?, 0) as usize
    };
    let mut attributes = request.get(repeated.checked_add(3)? & !3..)?;
    while let Some(header) = attributes.get(..4) {
        let length = usize::from(u16_at(header, 0));
        let value = attributes.get(4..length)?;
        if u16_at(header, 2) == NLMSGERR_ATTR_MSG {
            let end = value.iter().position(|byte| *byte == 0);
            let text = &value[..end.unwrap_or(value.len())];
            return Some(String::from_utf8_lossy(text).into_owned());
        }
        attributes = attributes.get((length + 3) & !3..)?;
    }
    None
}

/// Parses the messages of one datagram of the kernel's reply.
pub fn parse_reply(mut datagram: &[u8]) -> Result<Vec<Reply>, Error> {
    let mut replies = Vec::new();
    while !datagram.is_empty() {
        let header = datagram.get(..NLMSG_HEADER).ok_or_else(|| {
            ReplySnafu {
                reason: "a message shorter than its header",
            }
            .build()
        })?;
        let length = u32_at(header, 0) as usize;
        ensure!(
            (NLMSG_HEADER..=datagram.len()).contains(&length),
            ReplySnafu {
                reason: "a message length outside the datagram",
            }
        );
        let kind = u16_at(header, 4);
        let flags = u16_at(header, 6);
        let sequence = u32_at(header, 8);
        let body = &datagram[NLMSG_HEADER..length];
        replies.push(match kind {
            NLMSG_ERROR => {
                let errno = body
                    .get(..4)
                    .map(|code| i32::from_ne_bytes([code[0], code[1], code[2], code[3]]));
                match errno {
                    Some(0) => Reply::Ack { sequence },
                    Some(code) => Reply::Refused {
                        sequence,
                        errno: code.saturating_neg(),
                        reason: refusal_text(flags, body),
                    },
                    None => {
                        return ReplySnafu {
                            reason: "an error message with no code",
                        }
                        .fail();
                    }
                }
            }
            NLMSG_DONE => Reply::Done { sequence },
            RTM_NEWLINK => {
                let index = body
                    .get(4..8)
                    .map(|b| i32::from_ne_bytes([b[0], b[1], b[2], b[3]]));
                match index.and_then(|i| u32::try_from(i).ok()) {
                    Some(index) => Reply::Link { sequence, index },
                    None => {
                        return ReplySnafu {
                            reason: "a link message with no index",
                        }
                        .fail();
                    }
                }
            }
            _ => Reply::Other,
        });
        let aligned = (length + 3) & !3;
        datagram = datagram.get(aligned..).unwrap_or_default();
    }
    Ok(replies)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_ne_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

#[cfg(test)]
#[path = "message.test.rs"]
mod tests;

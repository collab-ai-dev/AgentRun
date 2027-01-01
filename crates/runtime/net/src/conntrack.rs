//! The kernel's connection and socket tables as the sweep reads and cuts them: conntrack dumps
//! and deletes over ctnetlink, TCP and UDP socket dumps (of every socket, or of a mark range) and
//! destroys over sock_diag. Encoding and parsing are pure; only their sockets are Linux's.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_network_policy::Family;

use crate::nft::netlink::{
    AF_INET, AF_INET6, Attr, Attrs, NFNL_SUBSYS_CTNETLINK, NLM_F_ACK, NLM_F_DUMP, NLM_F_REQUEST,
    attrs, find, message, raw_message,
};

/// `IPCTNL_MSG_CT_NEW`: a dumped entry.
pub const IPCTNL_MSG_CT_NEW: u16 = 0;
/// `IPCTNL_MSG_CT_GET`.
pub const IPCTNL_MSG_CT_GET: u16 = 1;
/// `IPCTNL_MSG_CT_DELETE`.
pub const IPCTNL_MSG_CT_DELETE: u16 = 2;
/// `IPCTNL_MSG_CT_GET_STATS`: how full the table is.
pub const IPCTNL_MSG_CT_GET_STATS: u16 = 5;

const CTA_STATS_GLOBAL_ENTRIES: u16 = 1;
const CTA_STATS_GLOBAL_MAX_ENTRIES: u16 = 2;

const CTA_TUPLE_ORIG: u16 = 1;
const CTA_PROTOINFO: u16 = 4;
const CTA_PROTOINFO_TCP: u16 = 1;
const CTA_PROTOINFO_TCP_STATE: u16 = 1;
const CTA_MARK: u16 = 8;
const CTA_ID: u16 = 12;
const CTA_ZONE: u16 = 18;
const CTA_TUPLE_REPLY: u16 = 2;
/// Inside a tuple: the zone of its direction.
const CTA_TUPLE_ZONE: u16 = 3;
const CTA_TUPLE_IP: u16 = 1;
const CTA_IP_V4_SRC: u16 = 1;
const CTA_IP_V4_DST: u16 = 2;
const CTA_IP_V6_SRC: u16 = 3;
const CTA_IP_V6_DST: u16 = 4;
const CTA_TUPLE_PROTO: u16 = 2;
const CTA_PROTO_NUM: u16 = 1;
const CTA_PROTO_SRC_PORT: u16 = 2;
const CTA_PROTO_DST_PORT: u16 = 3;

/// `SOCK_DIAG_BY_FAMILY`.
pub const SOCK_DIAG_BY_FAMILY: u16 = 20;
/// `SOCK_DESTROY`.
pub const SOCK_DESTROY: u16 = 21;
/// `IPPROTO_TCP`.
pub const IPPROTO_TCP: u8 = 6;
/// `IPPROTO_UDP`.
pub const IPPROTO_UDP: u8 = 17;
const INET_DIAG_REQ_BYTECODE: u16 = 1;
const INET_DIAG_BC_MARK_COND: u8 = 10;
const INET_DIAG_REQ_LEN: usize = 56;
const INET_DIAG_MSG_LEN: usize = 72;

fn family_number(family: Family) -> u8 {
    match family {
        Family::V4 => AF_INET,
        Family::V6 => AF_INET6,
    }
}

/// The conntrack zones of an entry, 0 where it is in none: the kernel states the zone of one
/// direction in that direction's tuple, and a zone of both directions beside the tuples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CtZones {
    /// The zone of the original direction, which the hub's rules set.
    pub original: u16,
    /// The zone of the reply direction.
    pub reply: u16,
    /// The zone of both directions.
    pub both: u16,
}

impl CtZones {
    /// The first of the entry's zones that `wanted` holds for.
    pub fn find(&self, wanted: impl Fn(u16) -> bool) -> Option<u16> {
        [self.original, self.reply, self.both]
            .into_iter()
            .find(|zone| *zone != 0 && wanted(*zone))
    }
}

/// A conntrack entry as a dump gives it: what the sweep judges and what a delete names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CtEntry {
    /// The family.
    pub family: Family,
    /// The original direction's source.
    pub source: IpAddr,
    /// The zones the entry is in.
    pub zones: CtZones,
    /// The entry's mark.
    pub mark: u32,
    /// The state of a TCP connection; `None` for an entry with no connection.
    pub tcp_state: Option<u8>,
    /// The entry's ID, where the kernel gave one.
    pub id: Option<u32>,
    /// The original tuple's attribute as the kernel sent it, its zone included, which a delete
    /// names again.
    pub tuple: Vec<u8>,
    /// The flow as the next namespace knows it, where it is a TCP connection that left this one
    /// from another address than its source's.
    pub onward: Option<OnwardFlow>,
}

/// A flow as the namespace after this one knows it: what comes back to this one, the other way
/// round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnwardFlow {
    family: Family,
    /// The original tuple's attribute, as a delete names it.
    tuple: Vec<u8>,
}

impl OnwardFlow {
    /// The flow whose answers carry the tuple `reply`, where that goes to another address than
    /// `source` and is of TCP.
    fn of(family: Family, source: IpAddr, reply: &[Attr<'_>]) -> Option<OnwardFlow> {
        let (from, to) = match family {
            Family::V4 => (CTA_IP_V4_SRC, CTA_IP_V4_DST),
            Family::V6 => (CTA_IP_V6_SRC, CTA_IP_V6_DST),
        };
        let ip = attrs(find(reply, CTA_TUPLE_IP)?.value)?;
        let (server, own) = (find(&ip, from)?.value, find(&ip, to)?.value);
        let source = match &source {
            IpAddr::V4(v4) => &v4.octets()[..],
            IpAddr::V6(v6) => &v6.octets()[..],
        };
        if own == source {
            return None;
        }
        let proto = attrs(find(reply, CTA_TUPLE_PROTO)?.value)?;
        if find(&proto, CTA_PROTO_NUM)?.u8()? != IPPROTO_TCP {
            return None;
        }
        let server_port = find(&proto, CTA_PROTO_SRC_PORT)?.be16()?;
        let own_port = find(&proto, CTA_PROTO_DST_PORT)?.be16()?;
        let mut tuple = Attrs::new();
        tuple.begin(CTA_TUPLE_ORIG);
        tuple.begin(CTA_TUPLE_IP);
        tuple.bytes(from, own).bytes(to, server);
        tuple.end();
        tuple.begin(CTA_TUPLE_PROTO);
        tuple
            .u8(CTA_PROTO_NUM, IPPROTO_TCP)
            .be16(CTA_PROTO_SRC_PORT, own_port)
            .be16(CTA_PROTO_DST_PORT, server_port);
        tuple.end();
        tuple.end();
        Some(OnwardFlow {
            family,
            tuple: tuple.into_bytes(),
        })
    }
}

/// A delete of the entry that the next namespace has of a flow.
pub fn ct_delete_onward(flow: &OnwardFlow, sequence: u32) -> Vec<u8> {
    message(
        NFNL_SUBSYS_CTNETLINK,
        IPCTNL_MSG_CT_DELETE,
        NLM_F_REQUEST | NLM_F_ACK,
        sequence,
        family_number(flow.family),
        0,
        &flow.tuple,
    )
}

/// How full a namespace's connection tracking table is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableFill {
    /// Its entries.
    pub entries: u64,
    /// The most it holds; 0 where nothing bounds it.
    pub maximum: u64,
}

/// A request for the table's [`TableFill`], which walks nothing. The kernel marks the one answer
/// as a part and ends it with none, so the acknowledgement asked for ends it.
pub fn ct_stats_request(sequence: u32) -> Vec<u8> {
    message(
        NFNL_SUBSYS_CTNETLINK,
        IPCTNL_MSG_CT_GET_STATS,
        NLM_F_REQUEST | NLM_F_ACK,
        sequence,
        0,
        0,
        &[],
    )
}

/// Parses the answer to [`ct_stats_request`].
pub fn parse_ct_stats(payload: &[u8]) -> Option<TableFill> {
    let top = attrs(payload.get(4..)?)?;
    let number = |kind| find(&top, kind).and_then(|a| a.be32()).map(u64::from);
    Some(TableFill {
        entries: number(CTA_STATS_GLOBAL_ENTRIES)?,
        maximum: number(CTA_STATS_GLOBAL_MAX_ENTRIES)?,
    })
}

/// A conntrack dump request: the table of `family`, or of both with none, which costs one walk of
/// the table as each family alone does.
pub fn ct_dump_request(family: Option<Family>, sequence: u32) -> Vec<u8> {
    message(
        NFNL_SUBSYS_CTNETLINK,
        IPCTNL_MSG_CT_GET,
        NLM_F_REQUEST | NLM_F_DUMP,
        sequence,
        family.map_or(0, family_number),
        0,
        &[],
    )
}

/// A conntrack delete of one dumped entry: its original tuple, with the zone of its direction in
/// it, and its ID. Only a zone of both directions stands beside the tuple: the kernel refuses a
/// request that names a zone in both places.
pub fn ct_delete_request(entry: &CtEntry, sequence: u32) -> Vec<u8> {
    let mut attrs = Attrs::new();
    attrs.raw(&entry.tuple);
    if entry.zones.both != 0 {
        attrs.be16(CTA_ZONE, entry.zones.both);
    }
    if let Some(id) = entry.id {
        attrs.be32(CTA_ID, id);
    }
    message(
        NFNL_SUBSYS_CTNETLINK,
        IPCTNL_MSG_CT_DELETE,
        NLM_F_REQUEST | NLM_F_ACK,
        sequence,
        family_number(entry.family),
        0,
        &attrs.into_bytes(),
    )
}

/// Parses one dumped conntrack entry: the payload after the netlink header.
pub fn parse_ct_entry(payload: &[u8]) -> Option<CtEntry> {
    let family = match *payload.first()? {
        AF_INET => Family::V4,
        AF_INET6 => Family::V6,
        _ => return None,
    };
    let top = attrs(payload.get(4..)?)?;
    let tuple_attr = find(&top, CTA_TUPLE_ORIG)?;
    let tuple = attrs(tuple_attr.value)?;
    let ip = attrs(find(&tuple, CTA_TUPLE_IP)?.value)?;
    let source = match family {
        Family::V4 => {
            let bytes: [u8; 4] = find(&ip, CTA_IP_V4_SRC)?.value.get(..4)?.try_into().ok()?;
            IpAddr::V4(Ipv4Addr::from(bytes))
        }
        Family::V6 => {
            let bytes: [u8; 16] = find(&ip, CTA_IP_V6_SRC)?.value.get(..16)?.try_into().ok()?;
            IpAddr::V6(Ipv6Addr::from(bytes))
        }
    };
    let reply = find(&top, CTA_TUPLE_REPLY).and_then(|tuple| attrs(tuple.value));
    let zone = |attr: Option<Attr<'_>>| attr.and_then(|a| a.be16()).unwrap_or(0);
    // The tuple attribute as sent, re-framed: header, value, padding.
    let mut raw = Attrs::new();
    raw.begin(CTA_TUPLE_ORIG);
    raw.raw(tuple_attr.value);
    raw.end();
    let raw = raw.into_bytes();
    Some(CtEntry {
        family,
        source,
        zones: CtZones {
            original: zone(find(&tuple, CTA_TUPLE_ZONE)),
            reply: zone(
                reply
                    .as_deref()
                    .and_then(|tuple| find(tuple, CTA_TUPLE_ZONE)),
            ),
            both: zone(find(&top, CTA_ZONE)),
        },
        mark: find(&top, CTA_MARK).and_then(|a| a.be32()).unwrap_or(0),
        tcp_state: find(&top, CTA_PROTOINFO)
            .and_then(|info| find(&attrs(info.value)?, CTA_PROTOINFO_TCP))
            .and_then(|tcp| find(&attrs(tcp.value)?, CTA_PROTOINFO_TCP_STATE))
            .and_then(|state| state.u8()),
        id: find(&top, CTA_ID).and_then(|a| a.be32()),
        tuple: raw,
        onward: (reply.as_deref()).and_then(|reply| OnwardFlow::of(family, source, reply)),
    })
}

/// A TCP or UDP socket as sock_diag gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SockEntry {
    /// The family.
    pub family: Family,
    /// The protocol the dump asked for: [`IPPROTO_TCP`] or [`IPPROTO_UDP`].
    pub protocol: u8,
    /// The TCP state.
    pub state: u8,
    /// The local address.
    pub local: IpAddr,
    /// The local port.
    pub local_port: u16,
    /// The remote address.
    pub remote: IpAddr,
    /// The remote port.
    pub remote_port: u16,
    /// The socket's identity: the 48-byte `inet_diag_sockid` as the kernel sent it.
    pub id: [u8; 48],
}

fn diag_request(family: Family, protocol: u8, id: &[u8; 48]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(INET_DIAG_REQ_LEN + 16);
    payload.push(family_number(family));
    payload.push(protocol);
    payload.push(0);
    payload.push(0);
    payload.extend_from_slice(&u32::MAX.to_ne_bytes());
    payload.extend_from_slice(id);
    payload
}

/// A dump of every TCP socket of a family, in any state.
pub fn sock_dump_request(family: Family, sequence: u32) -> Vec<u8> {
    sock_dump_request_of(family, IPPROTO_TCP, None, sequence)
}

/// A dump of the `protocol` sockets of a family, in any state: every one, or with `marks`
/// `(value, mask)` only those whose mark is `value` under `mask` (the kernel's filter, which
/// needs `CAP_NET_ADMIN`).
pub fn sock_dump_request_of(
    family: Family,
    protocol: u8,
    marks: Option<(u32, u32)>,
    sequence: u32,
) -> Vec<u8> {
    let mut payload = diag_request(family, protocol, &[0; 48]);
    if let Some((value, mask)) = marks {
        // One condition: on a match, jump past it (the end: kept); else past the end (dropped).
        const CONDITION: u16 = 12;
        payload.extend_from_slice(&(4 + CONDITION).to_ne_bytes());
        payload.extend_from_slice(&INET_DIAG_REQ_BYTECODE.to_ne_bytes());
        payload.push(INET_DIAG_BC_MARK_COND);
        payload.push(12);
        payload.extend_from_slice(&(CONDITION + 4).to_ne_bytes());
        payload.extend_from_slice(&value.to_ne_bytes());
        payload.extend_from_slice(&mask.to_ne_bytes());
    }
    raw_message(
        SOCK_DIAG_BY_FAMILY,
        NLM_F_REQUEST | NLM_F_DUMP,
        sequence,
        &payload,
    )
}

/// A destroy of one dumped socket (`SOCK_DESTROY`).
pub fn sock_destroy_request(entry: &SockEntry, sequence: u32) -> Vec<u8> {
    raw_message(
        SOCK_DESTROY,
        NLM_F_REQUEST | NLM_F_ACK,
        sequence,
        &diag_request(entry.family, entry.protocol, &entry.id),
    )
}

/// Parses one dumped TCP socket: the payload after the netlink header.
pub fn parse_sock_entry(payload: &[u8]) -> Option<SockEntry> {
    parse_sock_entry_of(IPPROTO_TCP, payload)
}

/// Parses one dumped socket of a dump of `protocol`.
pub fn parse_sock_entry_of(protocol: u8, payload: &[u8]) -> Option<SockEntry> {
    if payload.len() < INET_DIAG_MSG_LEN {
        return None;
    }
    let family = match payload[0] {
        AF_INET => Family::V4,
        AF_INET6 => Family::V6,
        _ => return None,
    };
    let mut id = [0u8; 48];
    id.copy_from_slice(&payload[4..52]);
    let address = |bytes: &[u8]| -> Option<IpAddr> {
        Some(match family {
            Family::V4 => IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(bytes.get(..4)?).ok()?)),
            Family::V6 => IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(bytes.get(..16)?).ok()?)),
        })
    };
    Some(SockEntry {
        family,
        protocol,
        state: payload[1],
        local_port: u16::from_be_bytes([id[0], id[1]]),
        remote_port: u16::from_be_bytes([id[2], id[3]]),
        local: address(&id[4..20])?,
        remote: address(&id[20..36])?,
        id,
    })
}

#[cfg(test)]
#[path = "conntrack.test.rs"]
mod tests;

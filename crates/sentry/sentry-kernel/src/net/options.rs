//! The one table of the options the sentry passes to the guest, with the size of each value.
//! `setsockopt`, `getsockopt` and the sentry's own filter are all built from it.

use super::consts::{IPPROTO_IP, IPPROTO_IPV6, IPPROTO_TCP, IPPROTO_UDP, SOL_NETLINK, SOL_SOCKET};
use super::features::Features;

/// One row: level, option, size of the value.
pub type Row = (i32, i32, usize);

/// The table: 115 rows.
pub const TABLE: [Row; 115] = [
    // SOL_SOCKET.
    (SOL_SOCKET, 2, 4),   // SO_REUSEADDR
    (SOL_SOCKET, 15, 4),  // SO_REUSEPORT
    (SOL_SOCKET, 9, 4),   // SO_KEEPALIVE
    (SOL_SOCKET, 8, 4),   // SO_RCVBUF
    (SOL_SOCKET, 7, 4),   // SO_SNDBUF
    (SOL_SOCKET, 4, 4),   // SO_ERROR
    (SOL_SOCKET, 3, 4),   // SO_TYPE
    (SOL_SOCKET, 6, 4),   // SO_BROADCAST
    (SOL_SOCKET, 30, 4),  // SO_ACCEPTCONN
    (SOL_SOCKET, 39, 4),  // SO_DOMAIN
    (SOL_SOCKET, 38, 4),  // SO_PROTOCOL
    (SOL_SOCKET, 16, 4),  // SO_PASSCRED
    (SOL_SOCKET, 1, 4),   // SO_DEBUG
    (SOL_SOCKET, 5, 4),   // SO_DONTROUTE
    (SOL_SOCKET, 10, 4),  // SO_OOBINLINE
    (SOL_SOCKET, 12, 4),  // SO_PRIORITY
    (SOL_SOCKET, 18, 4),  // SO_RCVLOWAT
    (SOL_SOCKET, 19, 4),  // SO_SNDLOWAT
    (SOL_SOCKET, 29, 4),  // SO_TIMESTAMP
    (SOL_SOCKET, 35, 4),  // SO_TIMESTAMPNS
    (SOL_SOCKET, 63, 4),  // SO_TIMESTAMP_NEW
    (SOL_SOCKET, 64, 4),  // SO_TIMESTAMPNS_NEW
    (SOL_SOCKET, 11, 4),  // SO_NO_CHECK
    (SOL_SOCKET, 27, 4),  // SO_DETACH_FILTER
    (SOL_SOCKET, 44, 4),  // SO_LOCK_FILTER
    (SOL_SOCKET, 68, 4),  // SO_DETACH_REUSEPORT_BPF
    (SOL_SOCKET, 62, 4),  // SO_BINDTOIFINDEX
    (SOL_SOCKET, 40, 4),  // SO_RXQ_OVFL
    (SOL_SOCKET, 48, 4),  // SO_BPF_EXTENSIONS
    (SOL_SOCKET, 36, 4),  // SO_MARK
    (SOL_SOCKET, 55, 36), // SO_MEMINFO
    (SOL_SOCKET, 25, 16), // SO_BINDTODEVICE
    (SOL_SOCKET, 13, 8),  // SO_LINGER
    (SOL_SOCKET, 20, 16), // SO_RCVTIMEO
    (SOL_SOCKET, 21, 16), // SO_SNDTIMEO
    // IPPROTO_TCP.
    (IPPROTO_TCP, 1, 4),    // TCP_NODELAY
    (IPPROTO_TCP, 3, 4),    // TCP_CORK
    (IPPROTO_TCP, 18, 4),   // TCP_USER_TIMEOUT
    (IPPROTO_TCP, 4, 4),    // TCP_KEEPIDLE
    (IPPROTO_TCP, 5, 4),    // TCP_KEEPINTVL
    (IPPROTO_TCP, 6, 4),    // TCP_KEEPCNT
    (IPPROTO_TCP, 2, 4),    // TCP_MAXSEG
    (IPPROTO_TCP, 12, 4),   // TCP_QUICKACK
    (IPPROTO_TCP, 7, 4),    // TCP_SYNCNT
    (IPPROTO_TCP, 8, 4),    // TCP_LINGER2
    (IPPROTO_TCP, 9, 4),    // TCP_DEFER_ACCEPT
    (IPPROTO_TCP, 10, 4),   // TCP_WINDOW_CLAMP
    (IPPROTO_TCP, 25, 4),   // TCP_NOTSENT_LOWAT
    (IPPROTO_TCP, 36, 4),   // TCP_INQ
    (IPPROTO_TCP, 11, 512), // TCP_INFO
    (IPPROTO_TCP, 13, 16),  // TCP_CONGESTION
    // IPPROTO_IP.
    (IPPROTO_IP, 11, 4),   // IP_RECVERR
    (IPPROTO_IP, 1, 4),    // IP_TOS
    (IPPROTO_IP, 2, 4),    // IP_TTL
    (IPPROTO_IP, 10, 4),   // IP_MTU_DISCOVER
    (IPPROTO_IP, 8, 4),    // IP_PKTINFO
    (IPPROTO_IP, 12, 4),   // IP_RECVTTL
    (IPPROTO_IP, 13, 4),   // IP_RECVTOS
    (IPPROTO_IP, 14, 4),   // IP_MTU
    (IPPROTO_IP, 20, 4),   // IP_RECVORIGDSTADDR
    (IPPROTO_IP, 33, 4),   // IP_MULTICAST_TTL
    (IPPROTO_IP, 34, 4),   // IP_MULTICAST_LOOP
    (IPPROTO_IP, 15, 4),   // IP_FREEBIND
    (IPPROTO_IP, 19, 4),   // IP_TRANSPARENT
    (IPPROTO_IP, 24, 4),   // IP_BIND_ADDRESS_NO_PORT
    (IPPROTO_IP, 49, 4),   // IP_MULTICAST_ALL
    (IPPROTO_IP, 32, 12),  // IP_MULTICAST_IF
    (IPPROTO_IP, 35, 12),  // IP_ADD_MEMBERSHIP
    (IPPROTO_IP, 36, 12),  // IP_DROP_MEMBERSHIP
    (IPPROTO_IP, 37, 12),  // IP_UNBLOCK_SOURCE
    (IPPROTO_IP, 38, 12),  // IP_BLOCK_SOURCE
    (IPPROTO_IP, 39, 12),  // IP_ADD_SOURCE_MEMBERSHIP
    (IPPROTO_IP, 40, 12),  // IP_DROP_SOURCE_MEMBERSHIP
    (IPPROTO_IP, 42, 136), // MCAST_JOIN_GROUP
    (IPPROTO_IP, 45, 136), // MCAST_LEAVE_GROUP
    (IPPROTO_IP, 43, 264), // MCAST_BLOCK_SOURCE
    (IPPROTO_IP, 44, 264), // MCAST_UNBLOCK_SOURCE
    (IPPROTO_IP, 46, 264), // MCAST_JOIN_SOURCE_GROUP
    (IPPROTO_IP, 47, 264), // MCAST_LEAVE_SOURCE_GROUP
    // IPPROTO_IPV6.
    (IPPROTO_IPV6, 26, 4),   // IPV6_V6ONLY
    (IPPROTO_IPV6, 67, 4),   // IPV6_TCLASS
    (IPPROTO_IPV6, 25, 4),   // IPV6_RECVERR
    (IPPROTO_IPV6, 23, 4),   // IPV6_MTU_DISCOVER
    (IPPROTO_IPV6, 16, 4),   // IPV6_UNICAST_HOPS
    (IPPROTO_IPV6, 17, 4),   // IPV6_MULTICAST_IF
    (IPPROTO_IPV6, 18, 4),   // IPV6_MULTICAST_HOPS
    (IPPROTO_IPV6, 19, 4),   // IPV6_MULTICAST_LOOP
    (IPPROTO_IPV6, 49, 4),   // IPV6_RECVPKTINFO
    (IPPROTO_IPV6, 51, 4),   // IPV6_RECVHOPLIMIT
    (IPPROTO_IPV6, 66, 4),   // IPV6_RECVTCLASS
    (IPPROTO_IPV6, 74, 4),   // IPV6_RECVORIGDSTADDR
    (IPPROTO_IPV6, 11, 4),   // IPV6_FLOWINFO
    (IPPROTO_IPV6, 78, 4),   // IPV6_FREEBIND
    (IPPROTO_IPV6, 75, 4),   // IPV6_TRANSPARENT
    (IPPROTO_IPV6, 29, 4),   // IPV6_MULTICAST_ALL
    (IPPROTO_IPV6, 20, 20),  // IPV6_JOIN_GROUP
    (IPPROTO_IPV6, 21, 20),  // IPV6_LEAVE_GROUP
    (IPPROTO_IPV6, 50, 20),  // IPV6_PKTINFO
    (IPPROTO_IPV6, 42, 136), // MCAST_JOIN_GROUP
    (IPPROTO_IPV6, 45, 136), // MCAST_LEAVE_GROUP
    (IPPROTO_IPV6, 43, 264), // MCAST_BLOCK_SOURCE
    (IPPROTO_IPV6, 44, 264), // MCAST_UNBLOCK_SOURCE
    (IPPROTO_IPV6, 46, 264), // MCAST_JOIN_SOURCE_GROUP
    (IPPROTO_IPV6, 47, 264), // MCAST_LEAVE_SOURCE_GROUP
    // SOL_NETLINK.
    (SOL_NETLINK, 1, 4),    // NETLINK_ADD_MEMBERSHIP
    (SOL_NETLINK, 2, 4),    // NETLINK_DROP_MEMBERSHIP
    (SOL_NETLINK, 3, 4),    // NETLINK_PKTINFO
    (SOL_NETLINK, 4, 4),    // NETLINK_BROADCAST_ERROR
    (SOL_NETLINK, 5, 4),    // NETLINK_NO_ENOBUFS
    (SOL_NETLINK, 10, 4),   // NETLINK_CAP_ACK
    (SOL_NETLINK, 11, 4),   // NETLINK_EXT_ACK
    (SOL_NETLINK, 12, 4),   // NETLINK_GET_STRICT_CHK
    (SOL_NETLINK, 9, 1024), // NETLINK_LIST_MEMBERSHIPS
    // IPPROTO_UDP.
    (IPPROTO_UDP, 103, 4), // UDP_SEGMENT
    (IPPROTO_UDP, 104, 4), // UDP_GRO
];

/// The size of an option's value, if the table holds it.
pub fn size_of(level: i32, name: i32) -> Option<usize> {
    TABLE
        .iter()
        .find(|&&(l, n, _)| l == level && n == name)
        .map(|&(_, _, s)| s)
}

/// What an IPv6 socket is asked to keep of each packet it receives.
pub const IPV6_PER_PACKET: [i32; 5] = [
    49, // IPV6_RECVPKTINFO
    51, // IPV6_RECVHOPLIMIT
    66, // IPV6_RECVTCLASS
    74, // IPV6_RECVORIGDSTADDR
    11, // IPV6_FLOWINFO
];

/// The options that need `CAP_NET_ADMIN` (or `CAP_NET_RAW`), which no sentry thread holds.
pub const NEEDS_ADMIN: [(i32, i32); 9] = [
    (SOL_SOCKET, 33),   // SO_RCVBUFFORCE
    (SOL_SOCKET, 32),   // SO_SNDBUFFORCE
    (SOL_SOCKET, 69),   // SO_PREFER_BUSY_POLL
    (IPPROTO_TCP, 19),  // TCP_REPAIR
    (IPPROTO_IP, 16),   // IP_IPSEC_POLICY
    (IPPROTO_IP, 17),   // IP_XFRM_POLICY
    (IPPROTO_IPV6, 34), // IPV6_IPSEC_POLICY
    (IPPROTO_IPV6, 54), // IPV6_HOPOPTS
    (IPPROTO_IPV6, 59), // IPV6_DSTOPTS
];

/// Which call a filter list is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Get,
    Set,
}

/// The sentry's filter's allowed pairs of a call, by level in ascending order, each level's
/// options ascending: what the start leaves open of the table, plus `SO_PEERCRED` for
/// `getsockopt`, which the sentry uses itself.
pub fn filter_pairs(call: Call, features: &Features) -> Vec<(i32, Vec<i32>)> {
    let mut rows: Vec<(i32, i32)> = TABLE
        .iter()
        .map(|&(l, n, _)| (l, n))
        .filter(|&(l, n)| features.closed(call, l, n).is_none())
        .collect();
    if call == Call::Get {
        rows.push((SOL_SOCKET, 17));
    }
    rows.sort_unstable();
    rows.dedup();
    let mut out: Vec<(i32, Vec<i32>)> = Vec::new();
    for (l, n) in rows {
        match out.last_mut() {
            Some((level, names)) if *level == l => names.push(n),
            _ => out.push((l, vec![n])),
        }
    }
    out
}

#[cfg(test)]
#[path = "options.test.rs"]
mod tests;

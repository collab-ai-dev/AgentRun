//! What a start may close of the guest's sockets: each is open unless the start closes it, and a
//! closed one answers as a kernel that was built without it. The socket calls, the requests of a
//! socket and the sentry's own filter all read it here.
//!
//! What only sets a field of a socket stays (`IP_MULTICAST_TTL`, `IP_MULTICAST_ALL`,
//! `SO_OOBINLINE` and their kin): language runtimes set such options on every socket they make,
//! and fail on an error.

use super::consts::{
    AF_INET, AF_INET6, AF_UNSPEC, IPPROTO_IP, IPPROTO_IPV6, IPPROTO_TCP, MSG_OOB, RECV_FLAGS,
    SEND_FLAGS, SOL_SOCKET,
};
use super::options::Call;
use crate::platform::Errno;

/// The most network namespaces beside the first that a start may allow: the maker has no more
/// helpers.
pub const NETWORK_NAMESPACES: u32 = 64;

/// `TCP_CONGESTION`.
pub const TCP_CONGESTION: i32 = 13;

/// What is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Features {
    /// A join of a multicast group, and a send and a connect to one.
    pub multicast: bool,
    /// `MSG_OOB` and `SIOCATMARK`.
    pub urgent_data: bool,
    /// Another congestion control of a TCP socket than the one it has.
    pub congestion_control: bool,
    /// `SO_TIMESTAMP`, `SO_TIMESTAMPNS` and `SIOCGSTAMP`.
    pub socket_timestamps: bool,
    /// The most network namespaces at once beside the first; with 0 none is made.
    pub network_namespaces: u32,
}

impl Default for Features {
    fn default() -> Features {
        Features {
            multicast: true,
            urgent_data: true,
            congestion_control: true,
            socket_timestamps: true,
            network_namespaces: NETWORK_NAMESPACES,
        }
    }
}

impl Features {
    /// Closes what `list` names, by the names of a start's argument with a comma between two;
    /// answers the first name that is none of them.
    pub fn close(&mut self, list: &str) -> Result<(), String> {
        for name in list.split(',') {
            let open = match name {
                "multicast" => &mut self.multicast,
                "urgent_data" => &mut self.urgent_data,
                "congestion_control" => &mut self.congestion_control,
                "socket_timestamps" => &mut self.socket_timestamps,
                _ => return Err(name.to_owned()),
            };
            *open = false;
        }
        Ok(())
    }

    /// The flags a send takes.
    pub const fn send_flags(&self) -> i32 {
        match self.urgent_data {
            true => SEND_FLAGS,
            false => SEND_FLAGS & !MSG_OOB,
        }
    }

    /// The flags a receive takes.
    pub const fn receive_flags(&self) -> i32 {
        match self.urgent_data {
            true => RECV_FLAGS,
            false => RECV_FLAGS & !MSG_OOB,
        }
    }

    /// What a call on an option answers where the start closed it; `None` for an open one. No
    /// group was ever joined, so none is left and no source of one changes.
    pub fn closed(&self, call: Call, level: i32, name: i32) -> Option<Errno> {
        let set = match (level, name) {
            // IP_ADD_MEMBERSHIP, IP_ADD_SOURCE_MEMBERSHIP, IPV6_JOIN_GROUP, MCAST_JOIN_GROUP,
            // MCAST_JOIN_SOURCE_GROUP.
            (IPPROTO_IP, 35 | 39 | 42 | 46) | (IPPROTO_IPV6, 20 | 42 | 46) if !self.multicast => {
                Errno::ENODEV
            }
            // IP_DROP_MEMBERSHIP, IPV6_LEAVE_GROUP, MCAST_LEAVE_GROUP.
            (IPPROTO_IP, 36 | 45) | (IPPROTO_IPV6, 21 | 45) if !self.multicast => {
                Errno::EADDRNOTAVAIL
            }
            // IP_UNBLOCK_SOURCE, IP_BLOCK_SOURCE, IP_DROP_SOURCE_MEMBERSHIP, MCAST_BLOCK_SOURCE,
            // MCAST_UNBLOCK_SOURCE, MCAST_LEAVE_SOURCE_GROUP.
            (IPPROTO_IP, 37 | 38 | 40 | 43 | 44 | 47) | (IPPROTO_IPV6, 43 | 44 | 47)
                if !self.multicast =>
            {
                Errno::EINVAL
            }
            // The name of the one a socket has may still be read.
            (IPPROTO_TCP, TCP_CONGESTION) if !self.congestion_control && call == Call::Set => {
                Errno::ENOENT
            }
            // SO_TIMESTAMP, SO_TIMESTAMPNS, SO_TIMESTAMP_NEW, SO_TIMESTAMPNS_NEW.
            (SOL_SOCKET, 29 | 35 | 63 | 64) if !self.socket_timestamps => Errno::ENOPROTOOPT,
            _ => return None,
        };
        // Of what is closed for a read, nothing was ever set.
        Some(match call {
            Call::Get => Errno::ENOPROTOOPT,
            Call::Set => set,
        })
    }
}

/// Whether `addr` names a multicast group, where an address of no family is one of `unnamed`.
pub fn names_group(addr: &[u8], unnamed: i32) -> bool {
    let of_v4 = |first: u8| first & 0xF0 == 0xE0;
    let family = match addr {
        [a, b, ..] => i32::from(u16::from_ne_bytes([*a, *b])),
        _ => return false,
    };
    match if family == AF_UNSPEC { unnamed } else { family } {
        AF_INET => addr.get(4).copied().is_some_and(of_v4),
        AF_INET6 => addr.get(8..24).is_some_and(|ip| {
            let mapped = ip[..10] == [0; 10] && ip[10..12] == [0xFF; 2];
            ip[0] == 0xFF || (mapped && of_v4(ip[12]))
        }),
        _ => false,
    }
}

#[cfg(test)]
#[path = "features.test.rs"]
mod tests;

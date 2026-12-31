//! The checks of `socket` and `socketpair`, in order: the kind of socket a call makes, or its
//! errno.

use super::consts::*;
use crate::platform::{Errno, SysResult};

/// What a socket is, as `socket` made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    pub family: i32,
    /// The type the guest makes (`SOCK_RAW` of a Unix socket is made datagram).
    pub ty: i32,
    pub protocol: i32,
    /// A device-event socket, served as a route socket that joins no group.
    pub uevent: bool,
}

impl Kind {
    /// A Unix socket of a byte stream.
    pub fn is_unix_stream(&self) -> bool {
        self.family == AF_UNIX && self.ty == SOCK_STREAM
    }

    /// A byte stream, of either kind.
    pub fn is_stream(&self) -> bool {
        self.is_unix_stream() || self.is_tcp()
    }

    /// A ping socket.
    pub fn is_ping(&self) -> bool {
        self.is_ip()
            && self.ty == SOCK_DGRAM
            && matches!(self.protocol, IPPROTO_ICMP | IPPROTO_ICMPV6)
    }

    /// Whether the socket is connection-oriented Unix (stream or sequenced packet).
    pub fn is_unix_connected(&self) -> bool {
        self.family == AF_UNIX && (self.ty == SOCK_STREAM || self.ty == SOCK_SEQPACKET)
    }

    pub fn is_ip(&self) -> bool {
        self.family == AF_INET || self.family == AF_INET6
    }

    pub fn is_netlink(&self) -> bool {
        self.family == AF_NETLINK
    }

    /// A TCP stream.
    pub fn is_tcp(&self) -> bool {
        self.is_ip() && self.ty == SOCK_STREAM
    }
}

/// The flags of a type argument.
pub fn split_type(ty: i32) -> SysResult<(i32, i32)> {
    if ty & !(SOCK_TYPE_MASK | SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 {
        return Err(Errno::EINVAL);
    }
    Ok((ty & SOCK_TYPE_MASK, ty & (SOCK_NONBLOCK | SOCK_CLOEXEC)))
}

/// `socket`'s checks. `in_ping_range` tells whether the caller's effective or a supplementary
/// group lies in the namespace's ping range.
pub fn check_socket(
    family: i32,
    ty: i32,
    protocol: i32,
    in_ping_range: impl FnOnce() -> bool,
) -> SysResult<Kind> {
    let (ty, _) = split_type(ty)?;
    if !(0..AF_MAX).contains(&family) {
        return Err(Errno::EAFNOSUPPORT);
    }
    if ty >= SOCK_MAX {
        return Err(Errno::EINVAL);
    }
    let kind = |ty, uevent| Kind {
        family,
        ty,
        protocol,
        uevent,
    };
    match family {
        AF_INET | AF_INET6 => {
            if !(0..IPPROTO_MAX).contains(&protocol) {
                return Err(Errno::EINVAL);
            }
            let icmp = if family == AF_INET {
                IPPROTO_ICMP
            } else {
                IPPROTO_ICMPV6
            };
            match ty {
                SOCK_RAW => Err(Errno::EPERM),
                SOCK_STREAM if protocol == 0 || protocol == IPPROTO_TCP => Ok(kind(ty, false)),
                SOCK_DGRAM if protocol == 0 || protocol == IPPROTO_UDP => Ok(kind(ty, false)),
                SOCK_DGRAM if protocol == icmp => {
                    if in_ping_range() {
                        Ok(kind(ty, false))
                    } else {
                        Err(Errno::EACCES)
                    }
                }
                _ => Err(Errno::EPROTONOSUPPORT),
            }
        }
        AF_UNIX => match ty {
            SOCK_STREAM | SOCK_DGRAM | SOCK_SEQPACKET => Ok(kind(ty, false)),
            SOCK_RAW => Ok(kind(SOCK_DGRAM, false)),
            _ => Err(Errno::ESOCKTNOSUPPORT),
        },
        AF_NETLINK => {
            if ty != SOCK_RAW && ty != SOCK_DGRAM {
                return Err(Errno::ESOCKTNOSUPPORT);
            }
            match protocol {
                NETLINK_ROUTE => Ok(kind(ty, false)),
                NETLINK_KOBJECT_UEVENT => Ok(Kind {
                    protocol: NETLINK_ROUTE,
                    ..kind(ty, true)
                }),
                _ => Err(Errno::EPROTONOSUPPORT),
            }
        }
        _ => Err(Errno::EAFNOSUPPORT),
    }
}

/// `socketpair`'s checks: Unix sockets only; another family answers as the kernel does after it
/// made the first socket.
pub fn check_socketpair(family: i32, ty: i32, protocol: i32) -> SysResult<Kind> {
    let (ty, _) = split_type(ty)?;
    if family != AF_UNIX {
        if !(0..AF_MAX).contains(&family) {
            return Err(Errno::EAFNOSUPPORT);
        }
        if ty >= SOCK_MAX {
            return Err(Errno::EINVAL);
        }
        if family != AF_INET && family != AF_INET6 && family != AF_NETLINK {
            return Err(Errno::EAFNOSUPPORT);
        }
        if family != AF_NETLINK && !(0..IPPROTO_MAX).contains(&protocol) {
            return Err(Errno::EINVAL);
        }
        return Err(if (1..=3).contains(&ty) {
            Errno::EOPNOTSUPP
        } else {
            Errno::ESOCKTNOSUPPORT
        });
    }
    if ty >= SOCK_MAX {
        return Err(Errno::EINVAL);
    }
    if protocol != 0 && protocol != 1 {
        return Err(Errno::EPROTONOSUPPORT);
    }
    match ty {
        SOCK_STREAM | SOCK_DGRAM | SOCK_SEQPACKET => Ok(Kind {
            family,
            ty,
            protocol,
            uevent: false,
        }),
        SOCK_RAW => Ok(Kind {
            family,
            ty: SOCK_DGRAM,
            protocol,
            uevent: false,
        }),
        _ => Err(Errno::ESOCKTNOSUPPORT),
    }
}

#[cfg(test)]
#[path = "create.test.rs"]
mod tests;

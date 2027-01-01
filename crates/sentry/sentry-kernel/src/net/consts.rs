//! The socket constants of x86_64 Linux the sentry checks.

pub const AF_UNSPEC: i32 = 0;
pub const AF_UNIX: i32 = 1;
pub const AF_INET: i32 = 2;
pub const AF_INET6: i32 = 10;
pub const AF_NETLINK: i32 = 16;
/// Families from this up do not exist.
pub const AF_MAX: i32 = 46;

pub const SOCK_STREAM: i32 = 1;
pub const SOCK_DGRAM: i32 = 2;
pub const SOCK_RAW: i32 = 3;
pub const SOCK_RDM: i32 = 4;
pub const SOCK_SEQPACKET: i32 = 5;
/// Types from this up do not exist.
pub const SOCK_MAX: i32 = 11;
pub const SOCK_TYPE_MASK: i32 = 0xf;
pub const SOCK_NONBLOCK: i32 = 0o4000;
pub const SOCK_CLOEXEC: i32 = 0o2000000;

pub const IPPROTO_IP: i32 = 0;
pub const IPPROTO_ICMP: i32 = 1;
pub const IPPROTO_TCP: i32 = 6;
pub const IPPROTO_UDP: i32 = 17;
pub const IPPROTO_IPV6: i32 = 41;
pub const IPPROTO_ICMPV6: i32 = 58;
/// IP protocols from this up do not exist.
pub const IPPROTO_MAX: i32 = 263;

pub const NETLINK_ROUTE: i32 = 0;
pub const NETLINK_KOBJECT_UEVENT: i32 = 15;

pub const SOL_SOCKET: i32 = 1;
pub const SOL_NETLINK: i32 = 270;

pub const SO_DEBUG: i32 = 1;
pub const SO_REUSEADDR: i32 = 2;
pub const SO_TYPE: i32 = 3;
pub const SO_ERROR: i32 = 4;
pub const SO_DONTROUTE: i32 = 5;
pub const SO_BROADCAST: i32 = 6;
pub const SO_SNDBUF: i32 = 7;
pub const SO_RCVBUF: i32 = 8;
pub const SO_KEEPALIVE: i32 = 9;
pub const SO_OOBINLINE: i32 = 10;
pub const SO_NO_CHECK: i32 = 11;
pub const SO_PRIORITY: i32 = 12;
pub const SO_LINGER: i32 = 13;
pub const SO_REUSEPORT: i32 = 15;
pub const SO_PASSCRED: i32 = 16;
pub const SO_PEERCRED: i32 = 17;
pub const SO_RCVLOWAT: i32 = 18;
pub const SO_SNDLOWAT: i32 = 19;
pub const SO_RCVTIMEO: i32 = 20;
pub const SO_SNDTIMEO: i32 = 21;
pub const SO_RCVTIMEO_NEW: i32 = 66;
pub const SO_SNDTIMEO_NEW: i32 = 67;
pub const SO_BINDTODEVICE: i32 = 25;
pub const SO_ATTACH_FILTER: i32 = 26;
pub const SO_DETACH_FILTER: i32 = 27;
pub const SO_TIMESTAMP: i32 = 29;
pub const SO_ACCEPTCONN: i32 = 30;
pub const SO_SNDBUFFORCE: i32 = 32;
pub const SO_RCVBUFFORCE: i32 = 33;
pub const SO_TIMESTAMPNS: i32 = 35;
pub const SO_MARK: i32 = 36;
pub const SO_PROTOCOL: i32 = 38;
pub const SO_DOMAIN: i32 = 39;
pub const SO_RXQ_OVFL: i32 = 40;
pub const SO_LOCK_FILTER: i32 = 44;
pub const SO_BPF_EXTENSIONS: i32 = 48;
pub const SO_ATTACH_REUSEPORT_CBPF: i32 = 51;
pub const SO_MEMINFO: i32 = 55;
pub const SO_BINDTOIFINDEX: i32 = 62;
pub const SO_DETACH_REUSEPORT_BPF: i32 = 68;
pub const SO_PREFER_BUSY_POLL: i32 = 69;

pub const TCP_INFO: i32 = 11;
/// The state of `TCP_INFO`'s first byte in which a connection has ended or was never made.
pub const TCP_CLOSE: u8 = 7;
pub const IP_RECVERR: i32 = 11;
pub const IPV6_RECVERR: i32 = 25;
pub const IPV6_V6ONLY: i32 = 26;
pub const TCP_REPAIR: i32 = 19;
pub const TCP_ULP: i32 = 31;
pub const TCP_FASTOPEN: i32 = 23;
pub const TCP_FASTOPEN_CONNECT: i32 = 30;

pub const NETLINK_ADD_MEMBERSHIP: i32 = 1;
pub const NETLINK_DROP_MEMBERSHIP: i32 = 2;
pub const NETLINK_LIST_MEMBERSHIPS: i32 = 9;

pub const MSG_OOB: i32 = 0x1;
pub const MSG_PEEK: i32 = 0x2;
pub const MSG_DONTROUTE: i32 = 0x4;
pub const MSG_CTRUNC: i32 = 0x8;
pub const MSG_TRUNC: i32 = 0x20;
pub const MSG_DONTWAIT: i32 = 0x40;
pub const MSG_EOR: i32 = 0x80;
pub const MSG_WAITALL: i32 = 0x100;
pub const MSG_CONFIRM: i32 = 0x800;
pub const MSG_ERRQUEUE: i32 = 0x2000;
pub const MSG_NOSIGNAL: i32 = 0x4000;
pub const MSG_MORE: i32 = 0x8000;
pub const MSG_WAITFORONE: i32 = 0x10000;
pub const MSG_CMSG_CLOEXEC: i32 = 0x4000_0000;
pub const MSG_CMSG_COMPAT: i32 = 0x8000_0000u32 as i32;

/// The flags a send takes.
pub const SEND_FLAGS: i32 =
    MSG_DONTWAIT | MSG_NOSIGNAL | MSG_MORE | MSG_CONFIRM | MSG_OOB | MSG_EOR;
/// The flags a receive takes (`MSG_WAITFORONE` for `recvmmsg` only).
pub const RECV_FLAGS: i32 = MSG_CTRUNC
    | MSG_OOB
    | MSG_ERRQUEUE
    | MSG_DONTWAIT
    | MSG_PEEK
    | MSG_TRUNC
    | MSG_WAITALL
    | MSG_CMSG_CLOEXEC
    | MSG_NOSIGNAL;

pub const SCM_RIGHTS: i32 = 1;
pub const SCM_CREDENTIALS: i32 = 2;

pub const SHUT_RD: i32 = 0;
pub const SHUT_WR: i32 = 1;
pub const SHUT_RDWR: i32 = 2;

/// The longest address a call reads.
pub const MAX_ADDR: usize = 128;
/// The longest Unix address.
pub const UNIX_ADDR_MAX: usize = 110;
/// The room of a Unix path in the guest's address.
pub const UNIX_PATH_MAX: usize = 108;
/// Descriptors in all `SCM_RIGHTS` messages of one send.
pub const MAX_RIGHTS: usize = 253;
/// The control of a send, and the room of a receive.
pub const MAX_CONTROL: usize = 4096;
/// Vectors of one message.
pub const MAX_IOV: usize = 1024;
/// The total a call moves.
pub const MAX_RW_COUNT: u64 = (1 << 31) - 4096;
/// The largest copy of one message.
pub const MAX_COPY: usize = 8 << 20;
/// Messages of one `sendmmsg` or `recvmmsg`.
pub const MAX_MMSG: u32 = 1024;

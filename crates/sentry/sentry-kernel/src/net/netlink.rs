//! Route netlink: every send is copied and written anew, so no message a tenant chose reaches the
//! guest as given; the bind and membership checks; device-event sockets.

use crate::platform::{Errno, SysResult};

/// The netlink family.
pub const AF_NETLINK: u16 = 16;
/// The size of `struct sockaddr_nl`.
pub const ADDR_SIZE: usize = 12;
/// The route groups a socket may join: link, IPv4 and IPv6 address, IPv4 and IPv6 route.
pub const GROUP_MASK: u32 = 0x551;
/// The groups of the guest kernel; a later one is refused.
pub const LAST_GROUP: u32 = 39;
/// The groups a device-event socket keeps.
pub const UEVENT_GROUPS: u32 = 32;
/// A send above this reads the socket's send buffer.
pub const SMALL_SEND: usize = 4576;

pub const NLMSG_HDRLEN: usize = 16;
pub const NLMSG_NOOP: u16 = 1;
/// The type of a refused read.
pub const REFUSED: u16 = 0xFFFF;
pub const NLM_F_REQUEST: u16 = 0x1;
/// The flags a read keeps: request, ack, echo, root, match.
pub const READ_FLAGS: u16 = 0x30D;

pub const RTM_NEWLINK: u16 = 16;
pub const RTM_GETLINK: u16 = 18;
pub const RTM_NEWADDR: u16 = 20;
pub const RTM_GETADDR: u16 = 22;
pub const RTM_GETROUTE: u16 = 26;
pub const RTM_GETNEIGH: u16 = 30;
pub const RTM_GETRULE: u16 = 34;

const IFF_UP: u32 = 1;
const IFLA_IFNAME: u16 = 3;
const IFLA_INFO_KIND: u16 = 1;
const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;
const IFA_LABEL: u16 = 3;
const IFA_F_PERMANENT: u8 = 0x80;
const RT_SCOPE_HOST: u8 = 254;

/// The bound of a number or an address attribute, and of a name.
const VALUE_MAX: usize = 32;
const NAME_MAX: usize = 128;

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// What the rewrite made of a send.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rewritten {
    pub bytes: Vec<u8>,
    /// Reads refused (each counted).
    pub reads_refused: u32,
    /// Changes refused (each counted).
    pub changes_refused: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bound {
    Value,
    Name,
    LinkInfo,
}

/// The fixed part, the families and the attributes of a listed read.
/// A listed read's fixed part, families and attributes.
type Shape = (usize, &'static [u8], &'static [(u16, Bound)]);

fn shape(ty: u16) -> Option<Shape> {
    use Bound::{LinkInfo, Name, Value};
    Some(match ty {
        RTM_GETLINK => (
            16,
            &[0, 2, 10, 17],
            &[
                (3, Name),
                (53, Name),
                (29, Value),
                (10, Value),
                (18, LinkInfo),
            ],
        ),
        RTM_GETADDR => (8, &[0, 2, 10], &[(1, Value), (2, Value)]),
        RTM_GETROUTE => (
            12,
            &[0, 2, 10],
            &[
                (1, Value),
                (2, Value),
                (4, Value),
                (15, Value),
                (16, Value),
                (25, Value),
                (27, Value),
                (28, Value),
                (29, Value),
                (31, Value),
            ],
        ),
        RTM_GETNEIGH => (12, &[0, 2, 10], &[(1, Value), (8, Value), (9, Value)]),
        RTM_GETRULE => (12, &[0, 2, 10], &[]),
        _ => return None,
    })
}

/// Rebuilds a listed read's body from its shape; `None` refuses it.
fn rebuild_read(ty: u16, body: &[u8]) -> Option<Vec<u8>> {
    let (fixed, families, attrs) = shape(ty)?;
    let family = *body.first()?;
    if !families.contains(&family) {
        return None;
    }
    let mut out = Vec::with_capacity(body.len());
    let rest = if body.len() < fixed {
        out.push(family);
        out.resize(body.len().min(4), 0);
        body.get(4..).unwrap_or(&[])
    } else {
        out.extend_from_slice(&body[..fixed]);
        &body[fixed..]
    };
    walk_attrs(rest, |kind, attr| {
        let value = &attr[4..];
        let bound = attrs.iter().find(|(t, _)| *t == kind).map(|(_, b)| *b)?;
        match bound {
            Bound::Value if value.len() <= VALUE_MAX => push_attr(&mut out, attr),
            Bound::Name if value.len() <= NAME_MAX => push_attr(&mut out, attr),
            Bound::LinkInfo => {
                let inner = rebuild_linkinfo(value)?;
                let len = 4 + inner.len();
                if len > 65_535 {
                    return None;
                }
                out.extend_from_slice(&(len as u16).to_le_bytes());
                out.extend_from_slice(&attr[2..4]);
                out.extend_from_slice(&inner);
                out.resize(align4(out.len()), 0);
            }
            _ => return None,
        }
        Some(())
    })?;
    Some(out)
}

fn push_attr(out: &mut Vec<u8>, attr: &[u8]) {
    out.extend_from_slice(attr);
    out.resize(align4(out.len()), 0);
}

/// `IFLA_LINKINFO` written anew: each inner attribute must be `IFLA_INFO_KIND` of at most 128
/// bytes.
fn rebuild_linkinfo(value: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    walk_attrs(value, |kind, attr| {
        if kind != IFLA_INFO_KIND || attr.len() - 4 > NAME_MAX {
            return None;
        }
        push_attr(&mut out, attr);
        Some(())
    })?;
    Some(out)
}

/// Walks attributes as the kernel's liberal parse: it ends at a length below 4 or past the end;
/// the type is compared without its two flag bits. `f` answers `None` to refuse.
fn walk_attrs(mut b: &[u8], mut f: impl FnMut(u16, &[u8]) -> Option<()>) -> Option<()> {
    while b.len() >= 4 {
        let len = u16_at(b, 0) as usize;
        if len < 4 || len > b.len() {
            break;
        }
        f(u16_at(b, 2) & 0x3FFF, &b[..len])?;
        b = b.get(align4(len)..).unwrap_or(&[]);
    }
    Some(())
}

fn header(out: &mut Vec<u8>, len: usize, ty: u16, flags: u16, seq_pid: &[u8]) {
    out.extend_from_slice(&(len as u32).to_le_bytes());
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(seq_pid);
}

/// Writes a send anew. The walk takes messages while 16 bytes remain and stops at a length below
/// 16 or past the end; the bytes from there never reach the guest.
pub fn rewrite(send: &[u8]) -> Rewritten {
    let mut r = Rewritten::default();
    let mut b = send;
    while b.len() >= NLMSG_HDRLEN {
        let len = u32_at(b, 0) as usize;
        if len < NLMSG_HDRLEN || len > b.len() {
            break;
        }
        let ty = u16_at(b, 4);
        let flags = u16_at(b, 6);
        let seq_pid = &b[8..16];
        let body = &b[16..len];
        if ty < 16 || flags & NLM_F_REQUEST == 0 || body.is_empty() {
            header(&mut r.bytes, NLMSG_HDRLEN, ty, flags, seq_pid);
        } else if (ty - 16) & 3 != 2 {
            r.changes_refused += 1;
            header(&mut r.bytes, NLMSG_HDRLEN + 1, ty, flags, seq_pid);
            r.bytes.push(body[0]);
            r.bytes.resize(align4(r.bytes.len()), 0);
        } else {
            let read_flags = flags & READ_FLAGS;
            match rebuild_read(ty, body) {
                Some(new) => {
                    header(
                        &mut r.bytes,
                        NLMSG_HDRLEN + new.len(),
                        ty,
                        read_flags,
                        seq_pid,
                    );
                    r.bytes.extend_from_slice(&new);
                    r.bytes.resize(align4(r.bytes.len()), 0);
                }
                None => {
                    r.reads_refused += 1;
                    header(&mut r.bytes, NLMSG_HDRLEN, REFUSED, read_flags, seq_pid);
                }
            }
        }
        b = b.get(align4(len)..).unwrap_or(&[]);
    }
    r
}

/// In a made namespace, bubblewrap's two loopback requests become `NLMSG_NOOP`: the helper set
/// `lo` up already, and the process holds no right to. Answers the no-op, or `None`.
pub fn loopback_noop(send: &[u8]) -> Option<Vec<u8>> {
    if send.len() < NLMSG_HDRLEN {
        return None;
    }
    let len = u32_at(send, 0) as usize;
    if len != send.len() && align4(len) != send.len() {
        return None;
    }
    let ty = u16_at(send, 4);
    let flags = u16_at(send, 6);
    if flags & NLM_F_REQUEST == 0 || len < NLMSG_HDRLEN || len > send.len() {
        return None;
    }
    let body = &send[16..len];
    let ok = match ty {
        RTM_NEWLINK => newlink_is_lo_up(body),
        RTM_NEWADDR => newaddr_is_lo(body),
        _ => false,
    };
    if !ok {
        return None;
    }
    let mut out = Vec::with_capacity(NLMSG_HDRLEN);
    header(&mut out, NLMSG_HDRLEN, NLMSG_NOOP, flags, &send[8..16]);
    Some(out)
}

fn newlink_is_lo_up(body: &[u8]) -> bool {
    if body.len() < 16 {
        return false;
    }
    let index = u32_at(body, 4) as i32;
    let flags = u32_at(body, 8);
    let change = match u32_at(body, 12) {
        0 => u32::MAX,
        c => c,
    };
    if change & IFF_UP == 0 || flags & change != IFF_UP {
        return false;
    }
    let mut attrs = Vec::new();
    let _ = walk_attrs(&body[16..], |kind, attr| {
        attrs.push((kind, attr[4..].to_vec()));
        Some(())
    });
    match attrs.as_slice() {
        [] => index == 1,
        [(IFLA_IFNAME, name)] => (index == 0 || index == 1) && is_lo(name),
        _ => false,
    }
}

fn is_lo(name: &[u8]) -> bool {
    name == b"lo" || name == b"lo\0"
}

fn newaddr_is_lo(body: &[u8]) -> bool {
    if body.len() < 8 {
        return false;
    }
    let (family, prefix, flags, scope) = (body[0], body[1], body[2], body[3]);
    if family != 2
        || prefix != 8
        || flags & !IFA_F_PERMANENT != 0
        || scope != RT_SCOPE_HOST
        || u32_at(body, 4) != 1
    {
        return false;
    }
    let mut count = 0;
    let all = walk_attrs(&body[8..], |kind, attr| {
        count += 1;
        let v = &attr[4..];
        let ok = match kind {
            IFA_ADDRESS | IFA_LOCAL => v == [127, 0, 0, 1],
            IFA_LABEL => is_lo(v),
            _ => false,
        };
        ok.then_some(())
    });
    all.is_some() && count > 0
}

/// A route socket's bind address, checked in order: shorter than 12 bytes or of another family
/// `EINVAL`; groups outside the five `EPERM` (the caller counts it). Answers (port, groups).
pub fn check_route_bind(addr: &[u8]) -> SysResult<(u32, u32)> {
    if addr.len() < ADDR_SIZE || u16_at(addr, 0) != AF_NETLINK {
        return Err(Errno::EINVAL);
    }
    let port = u32_at(addr, 4);
    let groups = u32_at(addr, 8);
    if groups & !GROUP_MASK != 0 {
        return Err(Errno::EPERM);
    }
    Ok((port, groups))
}

/// A netlink address.
pub fn address(port: u32, groups: u32) -> [u8; ADDR_SIZE] {
    let mut a = [0u8; ADDR_SIZE];
    a[..2].copy_from_slice(&AF_NETLINK.to_le_bytes());
    a[4..8].copy_from_slice(&port.to_le_bytes());
    a[8..12].copy_from_slice(&groups.to_le_bytes());
    a
}

/// A route socket's `NETLINK_ADD_MEMBERSHIP`: a group that names none (0, a value shorter than 4
/// bytes, above 39) `EINVAL`; outside the five `EPERM` (counted by the caller).
pub fn check_route_group(value: &[u8]) -> SysResult<u32> {
    let group = if value.len() < 4 { 0 } else { u32_at(value, 0) };
    if group == 0 || group > LAST_GROUP {
        return Err(Errno::EINVAL);
    }
    if (u64::from(GROUP_MASK) >> (group - 1)) & 1 == 0 {
        return Err(Errno::EPERM);
    }
    Ok(group)
}

/// A device-event socket's membership: groups 1 to 32 (a value shorter than 4 bytes reads as 0).
pub fn check_uevent_group(value: &[u8]) -> SysResult<u32> {
    let group = if value.len() < 4 { 0 } else { u32_at(value, 0) };
    if group == 0 || group > UEVENT_GROUPS {
        return Err(Errno::EINVAL);
    }
    Ok(group)
}

/// A device-event socket's send address: shorter than 12 bytes or of another family `EINVAL`; a
/// destination with a port or groups `EPERM`.
pub fn check_uevent_dest(addr: &[u8]) -> SysResult<()> {
    if addr.len() < ADDR_SIZE || u16_at(addr, 0) != AF_NETLINK {
        return Err(Errno::EINVAL);
    }
    if u32_at(addr, 4) != 0 || u32_at(addr, 8) != 0 {
        return Err(Errno::EPERM);
    }
    Ok(())
}

#[cfg(test)]
#[path = "netlink.test.rs"]
mod tests;

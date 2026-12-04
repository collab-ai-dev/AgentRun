//! Control messages: the checks of a send's control, and the build of a receive's within its room
//! as the kernel cuts it.

use super::consts::{
    IPPROTO_IP, IPPROTO_IPV6, IPPROTO_UDP, MAX_CONTROL, MAX_RIGHTS, MSG_CTRUNC, SCM_CREDENTIALS,
    SCM_RIGHTS, SOL_SOCKET,
};
use crate::platform::{Errno, SysResult};

/// The size of a control message header.
pub const HDR: usize = 16;
/// The room the guest gets beyond the tenant's for a token.
pub const TOKEN_ROOM: usize = 56;

/// The control messages a send may carry beside rights and credentials.
const ALLOWED: [(i32, i32); 8] = [
    (IPPROTO_IP, 1),    // IP_TOS
    (IPPROTO_IP, 2),    // IP_TTL
    (IPPROTO_IP, 8),    // IP_PKTINFO
    (IPPROTO_IPV6, 50), // IPV6_PKTINFO
    (IPPROTO_IPV6, 52), // IPV6_HOPLIMIT
    (IPPROTO_IPV6, 67), // IPV6_TCLASS
    (IPPROTO_IPV6, 11), // IPV6_FLOWINFO
    (IPPROTO_UDP, 103), // UDP_SEGMENT
];

pub const fn align(n: usize) -> usize {
    (n + 7) & !7
}

/// The space of a message of `len` data bytes.
pub const fn space(len: usize) -> usize {
    HDR + align(len)
}

/// A send's control, checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendControl {
    /// The tenant's descriptor numbers of every `SCM_RIGHTS` message, in order.
    pub rights: Vec<i32>,
    /// Named credentials: PID, uid, gid.
    pub creds: Option<(i32, u32, u32)>,
    /// The other messages, which reach the guest as given.
    pub other: Vec<(i32, i32, Vec<u8>)>,
}

/// Checks a send's control: above 4,096 bytes `ENOBUFS`; a message length below 16 or past the
/// end `EINVAL`; a message off the list `EINVAL`; credentials of another size than 12 bytes
/// `EINVAL`; more than 253 descriptors in all `EINVAL`.
pub fn parse_send(control: &[u8]) -> SysResult<SendControl> {
    if control.len() > MAX_CONTROL {
        return Err(Errno::ENOBUFS);
    }
    let mut out = SendControl::default();
    let mut at = 0;
    while control.len() - at >= HDR {
        let len = u64::from_le_bytes(control[at..at + 8].try_into().unwrap_or([0; 8]));
        let level = i32::from_le_bytes(control[at + 8..at + 12].try_into().unwrap_or([0; 4]));
        let ty = i32::from_le_bytes(control[at + 12..at + 16].try_into().unwrap_or([0; 4]));
        if len < HDR as u64 || len > (control.len() - at) as u64 {
            return Err(Errno::EINVAL);
        }
        let len = len as usize;
        let data = &control[at + HDR..at + len];
        match (level, ty) {
            (SOL_SOCKET, SCM_RIGHTS) => {
                for c in data.chunks_exact(4) {
                    out.rights
                        .push(i32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                }
                if out.rights.len() > MAX_RIGHTS {
                    return Err(Errno::EINVAL);
                }
            }
            (SOL_SOCKET, SCM_CREDENTIALS) => {
                if data.len() != 12 {
                    return Err(Errno::EINVAL);
                }
                let v =
                    |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
                out.creds = Some((v(0) as i32, v(4), v(8)));
            }
            (l, t) if ALLOWED.contains(&(l, t)) => out.other.push((l, t, data.to_vec())),
            _ => return Err(Errno::EINVAL),
        }
        at += align(len).min(control.len() - at);
    }
    Ok(out)
}

/// Appends one control message.
pub fn push(out: &mut Vec<u8>, level: i32, ty: i32, data: &[u8]) {
    out.extend_from_slice(&((HDR + data.len()) as u64).to_le_bytes());
    out.extend_from_slice(&level.to_le_bytes());
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(data);
    out.resize(out.len() + align(data.len()) - data.len(), 0);
}

/// The control the guest's receive answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Received {
    /// Real descriptors of every `SCM_RIGHTS` message.
    pub rights: Vec<i32>,
    /// The guest's credentials: PID, uid, gid.
    pub creds: Option<(i32, u32, u32)>,
    pub other: Vec<(i32, i32, Vec<u8>)>,
}

/// Parses the guest's receive control.
pub fn parse_received(control: &[u8]) -> Received {
    let mut out = Received::default();
    let mut at = 0;
    while control.len().saturating_sub(at) >= HDR {
        let len = u64::from_le_bytes(control[at..at + 8].try_into().unwrap_or([0; 8])) as usize;
        if len < HDR || len > control.len() - at {
            break;
        }
        let level = i32::from_le_bytes(control[at + 8..at + 12].try_into().unwrap_or([0; 4]));
        let ty = i32::from_le_bytes(control[at + 12..at + 16].try_into().unwrap_or([0; 4]));
        let data = &control[at + HDR..at + len];
        match (level, ty) {
            (SOL_SOCKET, SCM_RIGHTS) => {
                for c in data.chunks_exact(4) {
                    out.rights
                        .push(i32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                }
            }
            (SOL_SOCKET, SCM_CREDENTIALS) if data.len() >= 12 => {
                let v =
                    |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
                out.creds = Some((v(0) as i32, v(4), v(8)));
            }
            _ => out.other.push((level, ty, data.to_vec())),
        }
        at += align(len).min(control.len() - at);
    }
    out
}

/// A receive's control, built within its room as the kernel cuts it.
#[derive(Debug)]
pub struct Builder {
    room: usize,
    pub out: Vec<u8>,
    pub flags: i32,
}

impl Builder {
    pub fn new(room: usize) -> Builder {
        Builder {
            room,
            out: Vec::new(),
            flags: 0,
        }
    }

    fn left(&self) -> usize {
        self.room - self.out.len()
    }

    /// One message, its data cut to the room (`MSG_CTRUNC`).
    pub fn put(&mut self, level: i32, ty: i32, data: &[u8]) {
        if self.left() < HDR {
            self.flags |= MSG_CTRUNC;
            return;
        }
        let mut len = HDR + data.len();
        if len > self.left() {
            self.flags |= MSG_CTRUNC;
            len = self.left();
        }
        let start = self.out.len();
        self.out.extend_from_slice(&(len as u64).to_le_bytes());
        self.out.extend_from_slice(&level.to_le_bytes());
        self.out.extend_from_slice(&ty.to_le_bytes());
        self.out.extend_from_slice(&data[..len - HDR]);
        let end = (start + align(len)).min(self.room);
        self.out.resize(end, 0);
    }

    /// How many descriptors fit an `SCM_RIGHTS` message in the room left.
    pub fn rights_room(&self) -> usize {
        self.left().saturating_sub(HDR) / 4
    }

    /// The `SCM_RIGHTS` message of the descriptors that fit; the caller closed the rest and the
    /// message is cut (`MSG_CTRUNC`) when some did not.
    pub fn put_rights(&mut self, fds: &[i32], cut: bool) {
        if cut {
            self.flags |= MSG_CTRUNC;
        }
        if fds.is_empty() {
            return;
        }
        let data: Vec<u8> = fds.iter().flat_map(|f| f.to_le_bytes()).collect();
        self.put(SOL_SOCKET, SCM_RIGHTS, &data);
    }
}

#[cfg(test)]
#[path = "cmsg.test.rs"]
mod tests;

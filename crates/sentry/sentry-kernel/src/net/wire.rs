//! The wire of the maker (the broker, or a launcher's factory) and of each helper:
//! little-endian, one message a request or an answer, descriptors beside it with `SCM_RIGHTS`.
//! A sender encodes nothing a receiver would refuse.

use crate::platform::{Errno, SysResult};

/// `MAKE`, sentry to broker.
pub const MAKE: &[u8; 4] = b"mkns";
/// The operations of a tmpfs request.
pub const TMPFS_MOUNT: &[u8; 4] = b"mktm";
pub const TMPFS_UNMOUNT: &[u8; 4] = b"umtm";
pub const TMPFS_RECONFIGURE: &[u8; 4] = b"rctm";
/// The operations of a mount request.
pub const MOUNT_COPY: &[u8; 4] = b"cpmt";
pub const MOUNT_CHANGE: &[u8; 4] = b"atmt";
/// The socket request's operation.
pub const SOCKET_REQUEST: u32 = 1;

/// The largest message.
pub const MAX_MESSAGE: usize = 4096;
/// Descriptors a sender puts beside a message at most.
pub const MAX_SENT_FDS: usize = 3;
/// Descriptors a receiver keeps room for.
pub const RECEIVE_FDS: usize = 16;

/// Mount attributes: read-only and noexec.
pub const ATTR_RDONLY: u32 = 0x1;
pub const ATTR_NOEXEC: u32 = 0x8;
/// The time modes a mount takes.
pub const TIME_MODES: [u32; 6] = [0, 0x10, 0x20, 0x80, 0x90, 0xA0];

/// The keys of tmpfs options.
pub const TMPFS_KEYS: [&str; 18] = [
    "size",
    "nr_blocks",
    "nr_inodes",
    "mode",
    "uid",
    "gid",
    "huge",
    "mpol",
    "inode32",
    "inode64",
    "noswap",
    "quota",
    "usrquota",
    "grpquota",
    "usrquota_block_hardlimit",
    "usrquota_inode_hardlimit",
    "grpquota_block_hardlimit",
    "grpquota_inode_hardlimit",
];

/// A status: 0 or a positive errno.
pub fn status(errno: Option<Errno>) -> [u8; 4] {
    errno.map_or(0, |e| e.0).to_le_bytes()
}

/// Reads a status answer: 4 bytes exactly (else `EINVAL`); `Ok(None)` for 0.
pub fn parse_status(b: &[u8]) -> SysResult<Option<Errno>> {
    let s: [u8; 4] = b.try_into().map_err(|_| Errno::EINVAL)?;
    match i32::from_le_bytes(s) {
        0 => Ok(None),
        e if e > 0 => Ok(Some(Errno(e))),
        _ => Err(Errno::EINVAL),
    }
}

/// A socket request to a helper.
pub fn socket_request(family: i32, ty: i32, protocol: i32) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&SOCKET_REQUEST.to_le_bytes());
    b[4..8].copy_from_slice(&(family as u32).to_le_bytes());
    b[8..12].copy_from_slice(&(ty as u32).to_le_bytes());
    b[12..].copy_from_slice(&(protocol as u32).to_le_bytes());
    b
}

/// Reads a socket request: (family, type, protocol).
pub fn parse_socket_request(b: &[u8]) -> SysResult<(i32, i32, i32)> {
    if b.len() != 16 || b[..4] != SOCKET_REQUEST.to_le_bytes() {
        return Err(Errno::EINVAL);
    }
    let v = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    Ok((v(4), v(8), v(12)))
}

/// What a tmpfs request asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TmpfsRequest {
    pub op: [u8; 4],
    pub attrs: u32,
    pub name: String,
    pub options: String,
}

fn valid_attrs(attrs: u32) -> bool {
    TIME_MODES.contains(&(attrs & !(ATTR_RDONLY | ATTR_NOEXEC)))
}

fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_options(op: &[u8; 4], options: &str) -> bool {
    options.split(',').filter(|p| !p.is_empty()).all(|p| {
        let key = p.split('=').next().unwrap_or("");
        TMPFS_KEYS.contains(&key) || (op == TMPFS_RECONFIGURE && (p == "ro" || p == "rw"))
    })
}

impl TmpfsRequest {
    /// The checks both sides make: a known operation; a mount's attributes one time mode with any
    /// of read-only and noexec, an unmount's and a reconfigure's 0; a name of 1 to 64 of
    /// `[A-Za-z0-9_-]`; options of the listed keys.
    pub fn valid(&self) -> bool {
        let attrs_ok = if &self.op == TMPFS_MOUNT {
            valid_attrs(self.attrs)
        } else {
            self.attrs == 0
        };
        [TMPFS_MOUNT, TMPFS_UNMOUNT, TMPFS_RECONFIGURE].contains(&&self.op)
            && attrs_ok
            && valid_name(&self.name)
            && valid_options(&self.op, &self.options)
    }

    /// Encodes a valid request (else `EINVAL`).
    pub fn encode(&self) -> SysResult<Vec<u8>> {
        if !self.valid() {
            return Err(Errno::EINVAL);
        }
        let mut b = Vec::with_capacity(10 + self.name.len() + self.options.len());
        b.extend_from_slice(&self.op);
        b.extend_from_slice(&self.attrs.to_le_bytes());
        b.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        b.extend_from_slice(self.name.as_bytes());
        b.extend_from_slice(self.options.as_bytes());
        if b.len() > MAX_MESSAGE {
            return Err(Errno::EINVAL);
        }
        Ok(b)
    }

    /// Decodes a request: fewer than 10 or more than 4,096 bytes, a name past the end, or a
    /// request a sender would not encode, is none (`EINVAL`).
    pub fn decode(b: &[u8]) -> SysResult<TmpfsRequest> {
        if b.len() < 10 || b.len() > MAX_MESSAGE {
            return Err(Errno::EINVAL);
        }
        let n = u16::from_le_bytes([b[8], b[9]]) as usize;
        let name = b.get(10..10 + n).ok_or(Errno::EINVAL)?;
        let r = TmpfsRequest {
            op: [b[0], b[1], b[2], b[3]],
            attrs: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            name: String::from_utf8(name.to_vec()).map_err(|_| Errno::EINVAL)?,
            options: String::from_utf8(b[10 + n..].to_vec()).map_err(|_| Errno::EINVAL)?,
        };
        if !r.valid() {
            return Err(Errno::EINVAL);
        }
        Ok(r)
    }
}

/// A mount request: a copy or a change of the read-only and noexec attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountRequest {
    pub op: [u8; 4],
    pub set: u32,
    pub clear: u32,
}

impl MountRequest {
    /// Each set a subset of `0x9`, and no bit in both.
    pub fn valid(&self) -> bool {
        let mask = ATTR_RDONLY | ATTR_NOEXEC;
        (&self.op == MOUNT_COPY || &self.op == MOUNT_CHANGE)
            && self.set & !mask == 0
            && self.clear & !mask == 0
            && self.set & self.clear == 0
    }

    /// The descriptors beside it, besides the mount namespace: two for a copy, one for a change.
    pub fn fds(&self) -> usize {
        if &self.op == MOUNT_COPY { 2 } else { 1 }
    }

    pub fn encode(&self) -> SysResult<[u8; 12]> {
        if !self.valid() {
            return Err(Errno::EINVAL);
        }
        let mut b = [0u8; 12];
        b[..4].copy_from_slice(&self.op);
        b[4..8].copy_from_slice(&self.set.to_le_bytes());
        b[8..].copy_from_slice(&self.clear.to_le_bytes());
        Ok(b)
    }

    pub fn decode(b: &[u8]) -> SysResult<MountRequest> {
        if b.len() != 12 {
            return Err(Errno::EINVAL);
        }
        let r = MountRequest {
            op: [b[0], b[1], b[2], b[3]],
            set: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            clear: u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
        };
        if !r.valid() {
            return Err(Errno::EINVAL);
        }
        Ok(r)
    }
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;

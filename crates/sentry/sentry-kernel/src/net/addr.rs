//! Unix addresses: their bounds, and the tags that keep the abstract names of each network
//! namespace apart.

use super::consts::{AF_UNIX, MAX_ADDR, UNIX_ADDR_MAX};
use crate::platform::{Errno, SysResult};

/// The mark of a tag; the namespace's number follows, six bits in each byte.
pub const MARK: [u8; 4] = [0xff, b'n', b's', 0xff];
/// The size of a tag.
pub const TAG_SIZE: usize = 8;
/// The offset of `sun_path`.
pub const PATH_OFFSET: usize = 2;

/// A Unix address as a call names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnixAddr {
    /// The family alone: an autobind.
    Autobind,
    /// A path, up to its first NUL.
    Path(Vec<u8>),
    /// An abstract name, the bytes after the leading NUL.
    Abstract(Vec<u8>),
}

/// The length bound every address call checks before it reads: above 128 bytes `EINVAL`.
pub fn check_len(len: i64) -> SysResult<usize> {
    if !(0..=MAX_ADDR as i64).contains(&len) {
        return Err(Errno::EINVAL);
    }
    Ok(len as usize)
}

/// Parses a Unix address: above 110 bytes, of another family, or (but for a bind's autobind)
/// with no byte of path `EINVAL`.
pub fn parse_unix(addr: &[u8], for_bind: bool) -> SysResult<UnixAddr> {
    if addr.len() > UNIX_ADDR_MAX || addr.len() < PATH_OFFSET {
        return Err(Errno::EINVAL);
    }
    if u16::from_le_bytes([addr[0], addr[1]]) != AF_UNIX as u16 {
        return Err(Errno::EINVAL);
    }
    let path = &addr[PATH_OFFSET..];
    if path.is_empty() {
        return if for_bind {
            Ok(UnixAddr::Autobind)
        } else {
            Err(Errno::EINVAL)
        };
    }
    if path[0] == 0 {
        return Ok(UnixAddr::Abstract(path[1..].to_vec()));
    }
    let end = path.iter().position(|&b| b == 0).unwrap_or(path.len());
    Ok(UnixAddr::Path(path[..end].to_vec()))
}

/// The tag of the namespace with tag number `n`. Every byte of the number is 0x80 or above: the
/// guest prints a name's bytes as they are in its tables, a NUL as `@`, so a tag may hold no line
/// end, no NUL and no `@`.
pub fn tag(n: u32) -> [u8; TAG_SIZE] {
    let mut t = [0u8; TAG_SIZE];
    t[..4].copy_from_slice(&MARK);
    for (i, b) in t[4..].iter_mut().enumerate() {
        *b = 0x80 | (n >> (6 * i) & 0x3f) as u8;
    }
    t
}

/// The name the guest takes for an abstract name: a name of a made namespace carries the tag
/// after the leading NUL (past 110 bytes then `EINVAL`); in the first namespace a name that
/// starts with the mark is tagged too.
pub fn guest_abstract(name: &[u8], ns_tag: u32, made: bool) -> SysResult<Vec<u8>> {
    let mut out = Vec::with_capacity(PATH_OFFSET + 1 + TAG_SIZE + name.len());
    out.extend_from_slice(&(AF_UNIX as u16).to_le_bytes());
    out.push(0);
    if made || name.starts_with(&MARK) {
        out.extend_from_slice(&tag(ns_tag));
    }
    out.extend_from_slice(name);
    if out.len() > UNIX_ADDR_MAX {
        return Err(Errno::EINVAL);
    }
    Ok(out)
}

/// A guest address as a tenant sees it: a name that starts with the mark is a tagged one, since a
/// tenant's own name with the mark is tagged too, so the tag goes whichever namespace it is of. A
/// name of another namespace then names nothing here, as in the kernel.
pub fn tenant_address(guest: &[u8]) -> Vec<u8> {
    let abstract_start = PATH_OFFSET + 1;
    if guest.len() >= abstract_start + TAG_SIZE
        && guest[PATH_OFFSET] == 0
        && u16::from_le_bytes([guest[0], guest[1]]) == AF_UNIX as u16
        && guest[abstract_start..].starts_with(&MARK)
    {
        let mut out = guest[..abstract_start].to_vec();
        out.extend_from_slice(&guest[abstract_start + TAG_SIZE..]);
        return out;
    }
    guest.to_vec()
}

/// The guest's room for a path, its terminating NUL counted (`sun_path`).
pub const PATH_MAX_GUEST: usize = 108;

/// A Unix path address.
pub fn path_address(path: &[u8]) -> Vec<u8> {
    let mut out = (AF_UNIX as u16).to_le_bytes().to_vec();
    out.extend_from_slice(path);
    out.push(0);
    out
}

/// The name of an autobind of a made namespace: the tag and 5 hexadecimal digits of the low 20
/// bits of `n`.
pub fn autobind_name(ns_tag: u32, n: u32) -> Vec<u8> {
    let mut out = (AF_UNIX as u16).to_le_bytes().to_vec();
    out.push(0);
    out.extend_from_slice(&tag(ns_tag));
    out.extend_from_slice(format!("{:05x}", n & 0xf_ffff).as_bytes());
    out
}

#[cfg(test)]
#[path = "addr.test.rs"]
mod tests;

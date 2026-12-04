//! A process's `net` directory of `/proc`: the guest's texts of the first network namespace,
//! read through the sentry thread's own process directory, and the Unix table written anew. A namespace a process
//! made has no `net` file (a helper's own procfs would let magic links reach the guest's files).

use super::addr::{MARK, TAG_SIZE};
use super::netns::{FIRST_ID, NetNamespace};
use super::unix::Registry;
use crate::kernel::Kernel;
use crate::platform::{Errno, SysResult};

/// The files the guest renders that pass through as they are.
pub const PASSED: [&str; 21] = [
    "arp",
    "dev",
    "if_inet6",
    "igmp",
    "igmp6",
    "ipv6_route",
    "netlink",
    "netstat",
    "packet",
    "protocols",
    "raw",
    "raw6",
    "route",
    "snmp",
    "snmp6",
    "sockstat",
    "sockstat6",
    "tcp",
    "tcp6",
    "udp",
    "udp6",
];

/// The Unix table, written anew.
pub const UNIX: &str = "unix";

/// The names of the directory: none in a namespace a process made.
pub fn names(ns: &NetNamespace) -> Vec<&'static str> {
    if ns.is_made() {
        return Vec::new();
    }
    let mut out: Vec<&'static str> = PASSED.to_vec();
    out.push(UNIX);
    out.sort_unstable();
    out
}

/// The name of the directory a lookup names: `ENOENT` for any other, and for every name of a
/// namespace a process made.
pub fn find(ns: &NetNamespace, name: &[u8]) -> SysResult<&'static str> {
    if ns.is_made() {
        return Err(Errno::ENOENT);
    }
    if name == UNIX.as_bytes() {
        return Ok(UNIX);
    }
    PASSED
        .iter()
        .find(|n| n.as_bytes() == name)
        .copied()
        .ok_or(Errno::ENOENT)
}

/// Renders a file of the directory.
pub fn render(kernel: &Kernel, ns: &NetNamespace, name: &str) -> SysResult<Vec<u8>> {
    if ns.is_made() {
        return Err(Errno::ENOENT);
    }
    let text = kernel.host().guest_net(name.as_bytes())?;
    if name == UNIX {
        return Ok(rewrite_unix(&text, &kernel.net.listeners));
    }
    Ok(text)
}

/// The fields of a line of the Unix table before its path: the slot, the reference count, the
/// protocol, the flags, the type, the state and the inode.
const FIELDS: usize = 7;

/// The Unix table as the first namespace shows it: the header; each socket with no name; each
/// path a tenant bound, shown by the name the tenant gave; each abstract name of the first
/// namespace, a tagged one without its tag. Every other path (the sentry's own, or of a process
/// outside the sentry) and every abstract name of a namespace a process made leave the table.
pub fn rewrite_unix(text: &[u8], registry: &Registry) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut lines = text.split_inclusive(|&b| b == b'\n');
    if let Some(header) = lines.next() {
        out.extend_from_slice(header);
    }
    for line in lines {
        let body = line.strip_suffix(b"\n").unwrap_or(line);
        let Some((fixed, path)) = split_path(body) else {
            out.extend_from_slice(line);
            continue;
        };
        let shown = match path.first() {
            None => None,
            Some(b'@') => abstract_shown(&path[1..]).map(|name| {
                let mut v = vec![b'@'];
                v.extend_from_slice(&name);
                v
            }),
            Some(_) => registry.given(path),
        };
        let Some(shown) = shown else {
            continue;
        };
        out.extend_from_slice(fixed);
        out.push(b' ');
        out.extend_from_slice(&shown);
        out.push(b'\n');
    }
    out
}

/// A line's fixed fields and its path: the text after the space that follows the seventh
/// field, or `None` for a line with no path.
fn split_path(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut fields = 0;
    let mut in_field = false;
    for (i, &b) in line.iter().enumerate() {
        if b == b' ' {
            if in_field {
                in_field = false;
                fields += 1;
                if fields == FIELDS {
                    return Some((&line[..i], &line[i + 1..]));
                }
            }
        } else {
            in_field = true;
        }
    }
    None
}

/// An abstract name as the first namespace shows it (the bytes after the `@`, the guest having
/// shown each NUL as `@`): an untagged name as it is, a name with the first namespace's tag
/// without it; `None` for a name of a namespace a process made.
fn abstract_shown(name: &[u8]) -> Option<Vec<u8>> {
    if name.len() < TAG_SIZE || name[..MARK.len()] != MARK {
        return Some(name.to_vec());
    }
    let first = shown_tag(FIRST_ID);
    (name[..TAG_SIZE] == first).then(|| name[TAG_SIZE..].to_vec())
}

/// A namespace's tag as the guest's table shows it: each NUL as `@`.
fn shown_tag(id: u32) -> [u8; TAG_SIZE] {
    let mut t = super::addr::tag(id);
    for b in &mut t {
        if *b == 0 {
            *b = b'@';
        }
    }
    t
}

#[cfg(test)]
#[path = "procnet.test.rs"]
mod tests;

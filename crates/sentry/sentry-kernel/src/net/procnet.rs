//! A process's `net` directory of `/proc`: the guest's texts of the first network namespace,
//! read through the sentry thread's own process directory, and the Unix table written anew from
//! the sentry's own records. A namespace a process
//! made has no `net` file (a helper's own procfs would let magic links reach the guest's files).
//!
//! No table shows where the guest kernel keeps a socket: each address column reads as zeros, and
//! the lines of the two tables the kernel prints in the order of a hash of its own are sorted.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use super::addr::{PATH_OFFSET, tenant_address};
use super::consts::AF_UNIX;
use super::netns::NetNamespace;
use super::tokens::socket_of;
use super::unix::Registry;
use crate::fs::fd::OpenFile;
use crate::kernel::Kernel;
use crate::platform::{Errno, SysResult};
use crate::task::Process;

/// The files the guest renders that pass through, but for the addresses in some of them.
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
    Ok(match name {
        // The records are read after the text, so each line of a tenant's socket finds its own.
        UNIX => unix_table(&text, &unix_sockets(kernel, ns)),
        // The socket, its protocol, ..., its inode.
        "netlink" => sorted(&text, 1, 9),
        "packet" => sorted(&text, 3, 8),
        "tcp" | "tcp6" | "udp" | "udp6" | "raw" | "raw6" => {
            let mut text = text;
            zero_addresses(&mut text, 11);
            text
        }
        _ => text,
    })
}

/// The place of a line's field `n`, counted from 0; fields stand apart by spaces.
fn field(line: &[u8], n: usize) -> Option<Range<usize>> {
    let mut at = 0;
    let mut seen = 0;
    while at < line.len() {
        if line[at] == b' ' || line[at] == b'\n' {
            at += 1;
            continue;
        }
        let end = line[at..]
            .iter()
            .position(|&b| b == b' ' || b == b'\n')
            .map_or(line.len(), |len| at + len);
        if seen == n {
            return Some(at..end);
        }
        seen += 1;
        at = end;
    }
    None
}

/// Writes zeros over the hexadecimal digits of a line's field `n`.
fn zero_address(line: &mut [u8], n: usize) {
    if let Some(place) = field(line, n) {
        for b in line[place].iter_mut().filter(|b| b.is_ascii_hexdigit()) {
            *b = b'0';
        }
    }
}

/// Writes zeros over field `n` of every line below the header.
fn zero_addresses(text: &mut [u8], n: usize) {
    for line in text.split_inclusive_mut(|&b| b == b'\n').skip(1) {
        zero_address(line, n);
    }
}

/// A table whose first field is an address: zeros in its place, and the lines below the header by
/// the number of field `kind`, then of field `inode`, then by their bytes. A line that lacks one
/// of the two comes last.
fn sorted(text: &[u8], kind: usize, inode: usize) -> Vec<u8> {
    let mut text = text.to_vec();
    zero_addresses(&mut text, 0);
    let number = |line: &[u8], n: usize, radix: u32| -> Option<u64> {
        let digits = std::str::from_utf8(&line[field(line, n)?]).ok()?;
        u64::from_str_radix(digits, radix).ok()
    };
    let mut lines = text.split_inclusive(|&b| b == b'\n');
    let header = lines.next().unwrap_or(&[]);
    let mut rows: Vec<_> = lines
        .map(|line| {
            // One table prints the kind as decimal digits and one as hexadecimal ones; both keep
            // their order read as the second.
            let key = number(line, kind, 16).zip(number(line, inode, 10));
            (key.is_none(), key, line)
        })
        .collect();
    rows.sort_unstable();
    let mut out = Vec::with_capacity(text.len());
    out.extend_from_slice(header);
    for (_, _, line) in rows {
        out.extend_from_slice(line);
    }
    out
}

/// The fields of a line of the Unix table before its name: the slot, the reference count, the
/// protocol, the flags, the type, the state and the inode.
const FIELDS: usize = 7;

/// A Unix socket of the sentry's own records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct UnixSocket {
    /// Its name as the guest's table prints it; empty for a socket without one.
    printed: Vec<u8>,
    /// Its name as the tenant gave it, the table's way; none where the tenant may not see it.
    shown: Option<Vec<u8>>,
}

/// The Unix sockets of namespace `ns` that a process holds or a message carries, by inode.
fn unix_sockets(kernel: &Kernel, ns: &NetNamespace) -> BTreeMap<u64, UnixSocket> {
    let mut out = BTreeMap::new();
    let mut take = |file: &OpenFile| {
        let Some(s) = socket_of(file) else { return };
        if s.kind.family != AF_UNIX || !std::ptr::eq(&*s.ns, ns) {
            return;
        }
        let host = kernel.host();
        let Some(raw) = file.raw() else { return };
        let (Ok(stat), Ok(name)) = (host.net_file_stat(raw), host.net_getsockname(raw)) else {
            return;
        };
        out.insert(stat.ino, unix_socket(&name, &kernel.net.listeners));
    };
    let processes: Vec<Arc<Process>> = kernel.table.lock().processes().cloned().collect();
    for p in processes {
        for table in crate::fs::holders::fd_tables(&p) {
            for file in table.numbers().into_iter().filter_map(|n| table.get(n)) {
                take(&file);
            }
        }
    }
    let carried = kernel.net.flight.lock().files();
    for file in carried {
        take(&file);
    }
    out
}

/// The record of a socket with the guest address `name`.
fn unix_socket(name: &[u8], registry: &Registry) -> UnixSocket {
    let print = |name: &[u8]| -> Vec<u8> {
        let name = name.iter().map(|&b| if b == 0 { b'@' } else { b });
        name.collect()
    };
    let path = name.get(PATH_OFFSET..).unwrap_or(&[]);
    match path.first() {
        None => UnixSocket {
            shown: Some(Vec::new()),
            ..UnixSocket::default()
        },
        Some(0) => UnixSocket {
            printed: print(path),
            shown: tenant_address(name).get(PATH_OFFSET..).map(print),
        },
        Some(_) => {
            let path = path.strip_suffix(&[0]).unwrap_or(path);
            UnixSocket {
                printed: print(path),
                shown: registry.given(path),
            }
        }
    }
}

/// The Unix table of a namespace with the sockets of `held`: the guest's header, then a line for
/// each of them that the guest's table has too, in the guest's order. The sentry gives the name,
/// the guest what the sentry does not know: the counts, the flags and the state. A socket the
/// sentry has no record of (its own, one of a namespace a process made, a connection no `accept`
/// took) has no line, and neither has one whose path the tenant did not give.
///
/// The guest prints a name's bytes as they are, line ends too, so what follows one could read as
/// lines that a tenant wrote. The text is therefore passed by the length of each known name, and
/// a line end inside a name a tenant sees is written as `\012`.
fn unix_table(text: &[u8], held: &BTreeMap<u64, UnixSocket>) -> Vec<u8> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(text.len());
    let line_end = |from: usize| {
        let end = text[from..].iter().position(|&b| b == b'\n');
        end.map_or(text.len(), |n| from + n)
    };
    let mut at = line_end(0);
    out.extend_from_slice(&text[..at]);
    out.push(b'\n');
    at += 1;
    // The names of more than one line, for a line whose socket is not known.
    let broken: Vec<&[u8]> = held
        .values()
        .map(|s| &s.printed[..])
        .filter(|name| name.contains(&b'\n'))
        .collect();
    while at < text.len() {
        let line = &text[at..line_end(at)];
        let inode = field(line, FIELDS - 1);
        let socket = inode.clone().and_then(|place| {
            let digits = std::str::from_utf8(&line[place]).ok()?;
            held.get(&digits.parse().ok()?)
        });
        let fixed = inode.map_or(line.len(), |place| place.end);
        let name_at = at + fixed + 1;
        let name = text.get(name_at..).unwrap_or(&[]);
        let passed = match socket {
            Some(s) if name.starts_with(&s.printed) => s.printed.len(),
            _ => {
                let of_known = broken.iter().filter(|b| name.starts_with(b));
                of_known.map(|b| b.len()).max().unwrap_or(0)
            }
        };
        if let Some(UnixSocket {
            shown: Some(shown), ..
        }) = socket
        {
            let from = out.len();
            out.extend_from_slice(&line[..fixed]);
            zero_address(&mut out[from..], 0);
            if !shown.is_empty() {
                out.push(b' ');
            }
            for &b in shown {
                match b {
                    b'\n' => out.extend_from_slice(b"\\012"),
                    b => out.push(b),
                }
            }
            out.push(b'\n');
        }
        let read = match passed {
            0 => at + fixed,
            n => name_at + n,
        };
        at = line_end(read.min(text.len())) + 1;
    }
    out
}

#[cfg(test)]
#[path = "procnet.test.rs"]
mod tests;

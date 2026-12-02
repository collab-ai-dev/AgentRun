//! The sysctls of `/proc/sys` beyond the fixed values: the ones the sentry computes at each
//! render (`random/uuid`, `aio-nr`, `file-nr`, `ping_group_range`), the writable ones (the host and
//! domain names of the reader's UTS namespace, the descriptor, mount and map bounds, the key
//! limits, the user namespaces' limit), the guest's own (read from its `/proc/sys`), and the
//! guest's network sysctls below `net/`.
//!
//! **Opening for writing.** The host and domain names, the three bounds and the key limits open
//! only for effective uid 0, whatever the capabilities (`EACCES`); `max_user_namespaces` needs
//! `CAP_SYS_RESOURCE`. Every other sysctl has no write mode, which no capability overrides. The
//! same test answers `EPERM` at each write.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::task::cred::CAP_SYS_RESOURCE;

/// The sysctls whose content is the guest's.
pub const GUEST: [&str; 17] = [
    "kernel/threads-max",
    "kernel/random/boot_id",
    "kernel/random/entropy_avail",
    "kernel/random/poolsize",
    "vm/overcommit_ratio",
    "vm/swappiness",
    "fs/file-max",
    "fs/protected_fifos",
    "fs/protected_hardlinks",
    "fs/protected_regular",
    "fs/protected_symlinks",
    "fs/pipe-max-size",
    "fs/pipe-user-pages-hard",
    "fs/pipe-user-pages-soft",
    "fs/inotify/max_queued_events",
    "fs/inotify/max_user_instances",
    "fs/inotify/max_user_watches",
];

/// The sysctls the sentry computes at each render.
pub const DYNAMIC: [&str; 4] = [
    "kernel/random/uuid",
    "fs/aio-nr",
    "fs/file-nr",
    "net/ipv4/ping_group_range",
];

/// The key limits: name below `kernel/keys`, default, least value.
pub const KEYS: [(&str, u64, u64); 6] = [
    ("gc_delay", 300, 0),
    ("maxbytes", 20_000, 1),
    ("maxkeys", 200, 1),
    ("persistent_keyring_expiry", 259_200, 0),
    ("root_maxbytes", 25_000_000, 1),
    ("root_maxkeys", 1_000_000, 1),
];

/// The user namespaces' limit.
pub const MAX_USER_NAMESPACES: &str = "user/max_user_namespaces";

/// The sysctls that open for writing only for effective uid 0.
pub const UID_ZERO_WRITABLE: [&str; 5] = [
    "kernel/hostname",
    "kernel/domainname",
    "fs/nr_open",
    "fs/mount-max",
    "vm/max_map_count",
];

/// The most bytes a guest network sysctl shows.
pub const NET_BYTES: usize = 4096;

/// The writable values the sentry keeps beyond the bounds: the key limits and the user
/// namespaces' limit (unset until a read or a write: the guest's thread bound halved).
#[derive(Debug)]
pub struct Values {
    keys: [AtomicU64; 6],
    max_user_namespaces: AtomicU64,
}

impl Default for Values {
    fn default() -> Values {
        Values {
            keys: std::array::from_fn(|i| AtomicU64::new(KEYS[i].1)),
            max_user_namespaces: AtomicU64::new(u64::MAX),
        }
    }
}

fn key_index(path: &[u8]) -> Option<usize> {
    let name = path.strip_prefix(b"kernel/keys/".as_slice())?;
    KEYS.iter().position(|(n, _, _)| n.as_bytes() == name)
}

/// Whether every name of a path below `net/` is of `[A-Za-z0-9_.-]` and not `.` or `..`.
fn net_names_ok(rest: &[u8]) -> bool {
    rest.split(|&b| b == b'/').all(|n| {
        !n.is_empty()
            && n != b"."
            && n != b".."
            && n.iter()
                .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    })
}

/// What a path of `/proc/sys` names, past the fixed values: `Some(true)` a directory,
/// `Some(false)` a file, `None` nothing.
pub fn lookup(ctx: &ThreadContext, path: &[u8]) -> Option<bool> {
    if writable(path)
        || GUEST.iter().any(|g| g.as_bytes() == path)
        || DYNAMIC.iter().any(|g| g.as_bytes() == path)
    {
        return Some(false);
    }
    let rest = path.strip_prefix(b"net/".as_slice())?;
    if !net_names_ok(rest) {
        return None;
    }
    let mut guest = b"sys/".to_vec();
    guest.extend_from_slice(path);
    match ctx.kernel.host().guest_proc(&guest) {
        Ok(_) => Some(false),
        Err(e) if e == Errno::EISDIR => Some(true),
        Err(_) => None,
    }
}

/// Whether a sysctl has a write mode.
pub fn writable(path: &[u8]) -> bool {
    UID_ZERO_WRITABLE.iter().any(|w| w.as_bytes() == path)
        || key_index(path).is_some()
        || path == MAX_USER_NAMESPACES.as_bytes()
}

/// The test of an open for writing, and of each write (`EPERM` there).
pub fn may_write(ctx: &ThreadContext, path: &[u8]) -> bool {
    let creds = ctx.thread.creds.get();
    if path == MAX_USER_NAMESPACES.as_bytes() {
        return creds.has_own(CAP_SYS_RESOURCE);
    }
    writable(path) && creds.euid == 0
}

/// The caller's user namespace's own limit of descendants: a made namespace's own (`INT_MAX`
/// until a write in it), the first's the sentry's bound of live namespaces until a write sets it.
fn max_user_namespaces(ctx: &ThreadContext) -> u64 {
    match &ctx.thread.creds.get().userns {
        Some(ns) => ns.max(),
        None => first_max_user_namespaces(&ctx.kernel),
    }
}

/// The first user namespace's limit of descendants.
pub fn first_max_user_namespaces(kernel: &crate::kernel::Kernel) -> u64 {
    let now = kernel
        .pseudo
        .values
        .max_user_namespaces
        .load(Ordering::Acquire);
    if now != u64::MAX {
        return now;
    }
    crate::task::userns::MAX_LIVE as u64
}

/// A new version 4 UUID from 16 random bytes.
pub fn uuid_text(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: Vec<String> = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}\n",
        h[..4].concat(),
        h[4..6].concat(),
        h[6..8].concat(),
        h[8..10].concat(),
        h[10..].concat()
    )
}

/// The open descriptors of every table, each table once.
fn open_descriptors(ctx: &ThreadContext) -> usize {
    let processes: Vec<Arc<crate::task::Process>> =
        ctx.kernel.table.lock().processes().cloned().collect();
    let mut seen: Vec<Arc<crate::fs::FdTable>> = Vec::new();
    let mut n = 0;
    for p in &processes {
        if let Some(t) = super::proc::table_of(p)
            && !seen.iter().any(|s| Arc::ptr_eq(s, &t))
        {
            n += t.len();
            seen.push(t);
        }
    }
    n
}

/// Renders a sysctl past the fixed values and the bounds.
pub fn render(ctx: &ThreadContext, path: &[u8]) -> SysResult<Vec<u8>> {
    let line = |v: String| Ok(format!("{v}\n").into_bytes());
    if let Some(i) = key_index(path) {
        return line(
            ctx.kernel.pseudo.values.keys[i]
                .load(Ordering::Relaxed)
                .to_string(),
        );
    }
    match path {
        b"kernel/hostname" | b"kernel/domainname" => {
            let (host, domain) = crate::proc::ns::uts_names(&ctx.kernel, &ctx.thread);
            let name = if path == b"kernel/hostname" {
                host
            } else {
                domain
            };
            // A name up to its first NUL.
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            let mut v = name[..end].to_vec();
            v.push(b'\n');
            return Ok(v);
        }
        b"user/max_user_namespaces" => return line(max_user_namespaces(ctx).to_string()),
        b"kernel/random/uuid" => {
            let mut b = [0u8; 16];
            ctx.kernel.host().io_random(&mut b)?;
            return Ok(uuid_text(b).into_bytes());
        }
        b"fs/aio-nr" => return line(ctx.kernel.io.aio.0.load(Ordering::Acquire).to_string()),
        b"fs/file-nr" => {
            let max = ctx
                .kernel
                .host()
                .guest_proc(b"sys/fs/file-max")
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .map_or_else(|| "0".to_owned(), |s| s.trim().to_owned());
            return line(format!("{}\t0\t{max}", open_descriptors(ctx)));
        }
        b"net/ipv4/ping_group_range" => {
            let (lo, hi) = crate::net::namespace_of(&ctx.kernel, &ctx.thread).ping_range();
            return line(format!("{lo}\t{hi}"));
        }
        _ => {}
    }
    if let Some(v) = super::proc::sysctl(path) {
        return Ok(v);
    }
    let mut guest = b"sys/".to_vec();
    guest.extend_from_slice(path);
    if GUEST.iter().any(|g| g.as_bytes() == path) {
        return ctx.kernel.host().guest_proc(&guest);
    }
    if path.starts_with(b"net/") {
        let mut v = ctx.kernel.host().guest_proc(&guest)?;
        v.truncate(NET_BYTES);
        return Ok(v);
    }
    Err(Errno::ENOENT)
}

/// Writes a sysctl the sentry keeps beyond the bounds: a key limit, a decimal `int` of at least
/// its least value, the first word of the write; the user namespaces' limit, the whole write with
/// the space around it stripped, 0 to `INT_MAX`. Answers the count written; `None` for a path
/// this module does not write.
pub fn write(ctx: &ThreadContext, path: &[u8], data: &[u8]) -> Option<SysResult<usize>> {
    if let Some(i) = key_index(path) {
        return Some((|| {
            if !may_write(ctx, path) {
                return Err(Errno::EPERM);
            }
            let text = std::str::from_utf8(data).map_err(|_| Errno::EINVAL)?;
            let word = text.split_whitespace().next().ok_or(Errno::EINVAL)?;
            let v: i64 = word.parse().map_err(|_| Errno::EINVAL)?;
            if v < KEYS[i].2 as i64 || v > i64::from(i32::MAX) {
                return Err(Errno::EINVAL);
            }
            ctx.kernel.pseudo.values.keys[i].store(v as u64, Ordering::Relaxed);
            Ok(data.len())
        })());
    }
    if path == MAX_USER_NAMESPACES.as_bytes() {
        return Some((|| {
            if !may_write(ctx, path) {
                return Err(Errno::EPERM);
            }
            let text = std::str::from_utf8(data).map_err(|_| Errno::EINVAL)?;
            let v: i64 = text.trim().parse().map_err(|_| Errno::EINVAL)?;
            if !(0..=i64::from(i32::MAX)).contains(&v) {
                return Err(Errno::EINVAL);
            }
            // The limit of the writer's own user namespace.
            match &ctx.thread.creds.get().userns {
                Some(ns) => ns.set_max(v as u64),
                None => ctx
                    .kernel
                    .pseudo
                    .values
                    .max_user_namespaces
                    .store(v as u64, Ordering::Release),
            }
            Ok(data.len())
        })());
    }
    if path == b"kernel/hostname" || path == b"kernel/domainname" {
        return Some((|| {
            if !may_write(ctx, path) {
                return Err(Errno::EPERM);
            }
            let end = data
                .iter()
                .position(|&b| b == b'\n' || b == 0)
                .unwrap_or(data.len())
                .min(64);
            crate::proc::ns::set_uts_name(
                &ctx.kernel,
                &ctx.thread,
                path == b"kernel/hostname",
                data[..end].to_vec(),
            );
            Ok(data.len())
        })());
    }
    None
}

#[cfg(test)]
#[path = "sysctl.test.rs"]
mod tests;

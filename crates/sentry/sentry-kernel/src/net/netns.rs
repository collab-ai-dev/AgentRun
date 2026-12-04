//! Network namespaces: the first, and those a process made, each with its helper (a channel and a
//! cached query socket), its ping range, and its list of shared ports.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use super::consts::SOCK_DGRAM;
use crate::fs::fd::OpenFile;
use crate::lock::Lock;
use crate::platform::{Errno, Host, HostFd, SysResult};

/// The first namespace's ID.
pub const FIRST_ID: u32 = 0xF000_0000;
/// The first namespace's ping range: every group.
pub const FIRST_PING_RANGE: (u32, u32) = (0, 2_147_483_647);

static NEXT_ID: AtomicU32 = AtomicU32::new(FIRST_ID + 1);

/// A made namespace's helper: its channel, failed for good after its first failure.
struct Helper {
    channel: Lock<Option<HostFd>>,
    failed: AtomicBool,
    query: OnceLock<HostFd>,
}

/// One entry of the shared ports of a made namespace.
#[derive(Debug)]
struct SharedPort {
    family: i32,
    ty: i32,
    /// The bound address without its port, empty for the wildcard.
    addr: Vec<u8>,
    port: u16,
    owner: u32,
    sockets: Vec<Weak<OpenFile>>,
}

/// A bind of a shared port: the family, the socket type, the bound address without its port
/// (empty or zero for the wildcard), the port and the owner (the binder's filesystem uid).
#[derive(Clone, Copy, Debug)]
pub struct PortBind<'a> {
    pub family: i32,
    pub ty: i32,
    pub addr: &'a [u8],
    pub port: u16,
    pub owner: u32,
}

/// A network namespace.
pub struct NetNamespace {
    id: u32,
    helper: Option<Helper>,
    ping_range: Lock<(u32, u32)>,
    ports: Lock<Vec<SharedPort>>,
    owner: std::sync::OnceLock<crate::task::userns::NsRef>,
}

impl NetNamespace {
    /// The user namespace that owns it (unset: the first).
    pub fn owner(&self) -> crate::task::userns::NsRef {
        self.owner.get().cloned().unwrap_or(None)
    }

    /// Records the owner of a namespace a process made, once.
    pub fn set_owner(&self, owner: crate::task::userns::NsRef) {
        let _ = self.owner.set(owner);
    }

    /// The first namespace: the guest's own.
    pub fn first() -> Arc<NetNamespace> {
        Arc::new(NetNamespace {
            id: FIRST_ID,
            helper: None,
            ping_range: Lock::new(FIRST_PING_RANGE),
            ports: Lock::new(Vec::new()),
            owner: std::sync::OnceLock::new(),
        })
    }

    /// A namespace a process made, over its helper's channel: an empty ping range.
    pub fn made(channel: HostFd) -> Arc<NetNamespace> {
        Arc::new(NetNamespace {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            helper: Some(Helper {
                channel: Lock::new(Some(channel)),
                failed: AtomicBool::new(false),
                query: OnceLock::new(),
            }),
            ping_range: Lock::new((1, 0)),
            ports: Lock::new(Vec::new()),
            owner: std::sync::OnceLock::new(),
        })
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    /// Whether a process made it.
    pub fn is_made(&self) -> bool {
        self.helper.is_some()
    }

    /// The ping range (an empty one when the first is above the last).
    pub fn ping_range(&self) -> (u32, u32) {
        *self.ping_range.lock()
    }

    /// Sets the ping range (the sentry widens the first namespace's at start).
    pub fn set_ping_range(&self, range: (u32, u32)) {
        *self.ping_range.lock() = range;
    }

    /// Whether a group lies in the ping range.
    pub fn in_ping_range(&self, gid: u32) -> bool {
        let (lo, hi) = self.ping_range();
        lo <= gid && gid <= hi
    }

    /// A socket of the namespace: a made one asks its helper under the channel's lock; a helper
    /// that failed once answers `ENETDOWN` from then on. Unix sockets never come here.
    pub fn socket(
        &self,
        host: &Arc<dyn Host>,
        family: i32,
        ty: i32,
        protocol: i32,
    ) -> SysResult<HostFd> {
        let Some(helper) = &self.helper else {
            let fd = host.net_socket(family, ty, protocol)?;
            return Ok(HostFd::new(fd, Arc::clone(host)));
        };
        if helper.failed.load(Ordering::Acquire) {
            return Err(Errno::ENETDOWN);
        }
        let channel = helper.channel.lock();
        let Some(ch) = channel.as_ref() else {
            return Err(Errno::ENETDOWN);
        };
        match host.net_netns_socket(ch.raw(), family, ty, protocol) {
            Ok(fd) => Ok(HostFd::new(fd, Arc::clone(host))),
            Err(e) if e == Errno::ENETDOWN => {
                helper.failed.store(true, Ordering::Release);
                Err(Errno::ENETDOWN)
            }
            Err(e) => Err(e),
        }
    }

    /// The namespace's query socket (an IPv4 datagram socket the helper makes once), for the
    /// socket ioctls of a Unix socket of a made namespace.
    pub fn query_socket(&self, host: &Arc<dyn Host>) -> SysResult<HostFd> {
        let Some(helper) = &self.helper else {
            return Err(Errno::EINVAL);
        };
        if let Some(q) = helper.query.get() {
            return Ok(q.clone());
        }
        let fd = self.socket(host, super::consts::AF_INET, SOCK_DGRAM, 0)?;
        Ok(helper.query.get_or_init(|| fd).clone())
    }

    /// A bind of a shared port: the entries with no live socket go; an entry of the same family,
    /// type and port whose address meets the new one (equal, or either the wildcard) with another
    /// owner answers `EADDRINUSE`; else `bind` runs under the lock and the socket joins the entry
    /// of its address or starts one.
    pub fn bind_shared(
        &self,
        b: PortBind<'_>,
        file: &Arc<OpenFile>,
        bind: impl FnOnce() -> SysResult<()>,
    ) -> SysResult<()> {
        let mut ports = self.ports.lock();
        ports.retain_mut(|e| {
            e.sockets.retain(|w| w.strong_count() > 0);
            !e.sockets.is_empty()
        });
        let wild = |a: &[u8]| a.iter().all(|&x| x == 0);
        let meets = |a: &[u8]| a == b.addr || wild(a) || wild(b.addr);
        let same = |e: &SharedPort| e.family == b.family && e.ty == b.ty && e.port == b.port;
        if ports
            .iter()
            .any(|e| same(e) && meets(&e.addr) && e.owner != b.owner)
        {
            return Err(Errno::EADDRINUSE);
        }
        bind()?;
        let weak = Arc::downgrade(file);
        match ports.iter_mut().find(|e| same(e) && e.addr == b.addr) {
            Some(e) => e.sockets.push(weak),
            None => ports.push(SharedPort {
                family: b.family,
                ty: b.ty,
                addr: b.addr.to_vec(),
                port: b.port,
                owner: b.owner,
                sockets: vec![weak],
            }),
        }
        Ok(())
    }
}

impl fmt::Debug for NetNamespace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetNamespace")
            .field("id", &format_args!("{:#x}", self.id))
            .field("made", &self.is_made())
            .finish()
    }
}

#[cfg(test)]
#[path = "netns.test.rs"]
mod tests;

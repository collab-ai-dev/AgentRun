//! Network namespaces: the first, and those a process made, each with its helper (a channel and a
//! cached query socket), its ping range, and its list of shared ports.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use super::consts::SOCK_DGRAM;
use crate::fs::fd::OpenFile;
use crate::lock::Lock;
use crate::platform::{Errno, Host, HostFd, SysResult};
use crate::task::nsnum::{NsNumber, TagNumber};

/// The first namespace's ping range: every group.
pub const FIRST_PING_RANGE: (u32, u32) = (0, 2_147_483_647);

/// The most made namespaces one user without `CAP_SYS_ADMIN` holds: a quarter of the helpers the
/// maker keeps for the whole sandbox.
pub const USER_PLACES: u32 = 16;

/// The places of the made namespaces: as many as the start allows, and a part of them for each
/// user.
#[derive(Debug)]
pub struct Places {
    most: u32,
    held: Lock<Held>,
}

/// The places that are held: all of them, and those of each user without `CAP_SYS_ADMIN`.
#[derive(Debug, Default)]
struct Held {
    all: u32,
    of_users: BTreeMap<u32, u32>,
}

impl Places {
    pub fn new(most: u32) -> Places {
        Places {
            most,
            held: Lock::new(Held::default()),
        }
    }

    /// The most namespaces at once.
    pub fn most(&self) -> u32 {
        self.most
    }

    /// The namespaces that hold a place.
    pub fn held(&self) -> u32 {
        self.held.lock().all
    }

    /// A place, of `user` where the maker of the namespace is one: `ENOSPC` while all are held,
    /// or the user holds [`USER_PLACES`].
    pub fn take(self: &Arc<Places>, user: Option<u32>) -> SysResult<Place> {
        let mut held = self.held.lock();
        let of_user = user.map(|u| held.of_users.get(&u).copied().unwrap_or(0));
        if held.all >= self.most || of_user.is_some_and(|n| n >= USER_PLACES) {
            return Err(Errno::ENOSPC);
        }
        held.all += 1;
        if let Some(user) = user {
            *held.of_users.entry(user).or_insert(0) += 1;
        }
        Ok(Place {
            places: Arc::clone(self),
            user,
        })
    }
}

/// A place, given back when it drops.
#[derive(Debug)]
pub struct Place {
    places: Arc<Places>,
    user: Option<u32>,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut held = self.places.held.lock();
        held.all -= 1;
        if let Some(user) = self.user
            && let Some(of_user) = held.of_users.get_mut(&user)
        {
            *of_user -= 1;
            if *of_user == 0 {
                held.of_users.remove(&user);
            }
        }
    }
}

/// A made namespace's helper: its channel, failed for good after its first failure, and the place
/// its maker holds.
struct Helper {
    channel: Lock<Option<HostFd>>,
    failed: AtomicBool,
    query: OnceLock<HostFd>,
    _place: Option<Place>,
}

/// The addresses a bound socket covers in each family, all zeros for the wildcard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Covered {
    v4: Option<[u8; 4]>,
    v6: Option<[u8; 16]>,
}

impl Covered {
    /// The IPv4 address `addr`.
    pub fn v4(addr: [u8; 4]) -> Covered {
        Covered {
            v4: Some(addr),
            v6: None,
        }
    }

    /// The IPv6 address `addr`: a mapped one is IPv4's, and the wildcard is both families' unless
    /// the socket is of IPv6 alone.
    pub fn v6(addr: [u8; 16], v6only: bool) -> Covered {
        const MAPPED: [u8; 12] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff];
        let [head @ .., a, b, c, d] = addr;
        if head == MAPPED {
            return Covered::v4([a, b, c, d]);
        }
        Covered {
            v4: (addr == [0; 16] && !v6only).then_some([0; 4]),
            v6: Some(addr),
        }
    }

    /// Whether both cover one address.
    fn meets(&self, other: &Covered) -> bool {
        fn one<const N: usize>(a: Option<[u8; N]>, b: Option<[u8; N]>) -> bool {
            let (Some(a), Some(b)) = (a, b) else {
                return false;
            };
            a == b || a == [0; N] || b == [0; N]
        }
        one(self.v4, other.v4) || one(self.v6, other.v6)
    }
}

/// A bound socket that shares its port: the socket type, what it covers, the port and the owner
/// (the binder's filesystem uid).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortBind {
    pub ty: i32,
    pub covered: Covered,
    pub port: u16,
    pub owner: u32,
}

/// The shared ports of a made namespace, each with its live sockets.
#[derive(Debug, Default)]
pub struct SharedPorts(Vec<(PortBind, Vec<Weak<OpenFile>>)>);

impl SharedPorts {
    /// Whether the bind `b` meets a live socket of another owner. The entries with no live socket
    /// go.
    pub fn others(&mut self, b: &PortBind) -> bool {
        self.0.retain_mut(|(_, sockets)| {
            sockets.retain(|w| w.strong_count() > 0);
            !sockets.is_empty()
        });
        self.0.iter().any(|(e, _)| {
            (e.ty, e.port) == (b.ty, b.port) && e.owner != b.owner && e.covered.meets(&b.covered)
        })
    }

    /// The bound socket `file` shares its port.
    pub fn enter(&mut self, b: PortBind, file: &Arc<OpenFile>) {
        let weak = Arc::downgrade(file);
        match self.0.iter_mut().find(|(e, _)| *e == b) {
            Some((_, sockets)) if sockets.iter().any(|w| w.ptr_eq(&weak)) => {}
            Some((_, sockets)) => sockets.push(weak),
            None => self.0.push((b, vec![weak])),
        }
    }
}

/// A network namespace.
pub struct NetNamespace {
    number: NsNumber,
    tag: TagNumber,
    helper: Option<Helper>,
    ping_range: Lock<(u32, u32)>,
    ports: Lock<SharedPorts>,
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
            number: NsNumber::default(),
            tag: TagNumber::default(),
            helper: None,
            ping_range: Lock::new(FIRST_PING_RANGE),
            ports: Lock::default(),
            owner: std::sync::OnceLock::new(),
        })
    }

    /// A namespace a process made, over its helper's channel, with the place it takes of its
    /// maker's: an empty ping range.
    pub fn made(channel: HostFd, place: Option<Place>) -> Arc<NetNamespace> {
        Arc::new(NetNamespace {
            number: NsNumber::default(),
            tag: TagNumber::default(),
            helper: Some(Helper {
                channel: Lock::new(Some(channel)),
                failed: AtomicBool::new(false),
                query: OnceLock::new(),
                _place: place,
            }),
            ping_range: Lock::new((1, 0)),
            ports: Lock::default(),
            owner: std::sync::OnceLock::new(),
        })
    }

    /// The number `/proc/<pid>/ns/net` shows of a namespace a process made.
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    /// The number in the tag of its abstract names: 0 for the first.
    pub fn tag(&self) -> u32 {
        match self.is_made() {
            true => self.tag.get(),
            false => 0,
        }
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
    /// that ended answers `ENETDOWN` from then on. Unix sockets never come here.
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

    /// The shared ports, locked: held over a bind, and over every change of an option that says
    /// whether and with whom a socket shares its port.
    #[track_caller]
    pub fn ports(&self) -> crate::lock::Guard<'_, SharedPorts> {
        self.ports.lock()
    }
}

impl fmt::Debug for NetNamespace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetNamespace")
            .field("number", &self.number)
            .field("made", &self.is_made())
            .finish()
    }
}

#[cfg(test)]
#[path = "netns.test.rs"]
mod tests;

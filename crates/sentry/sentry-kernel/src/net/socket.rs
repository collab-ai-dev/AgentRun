//! The sentry's record of a socket, kept in its open file: the family, the namespace, the
//! device-event mark, a Unix half, the timeouts, the shut mark of a datagram socket, and netlink
//! state. Every record is set before the socket takes a descriptor number.

use std::any::Any;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use super::create::Kind;
use super::netns::NetNamespace;
use super::unix::{ListenKey, Listener, Registry};
use crate::fs::fd::{FileObject, OpenFile};
use crate::lock::Lock;
use crate::platform::Errno;

/// A process's identity as a peer or a sender: its table ID and effective IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    pub pid: i32,
    pub uid: u32,
    pub gid: u32,
}

/// A socket timeout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timeout {
    /// Nanoseconds.
    After(u64),
    /// A negative second count: it expires at once.
    Now,
}

/// The sentry's half of a Unix socket.
#[derive(Debug, Default)]
pub struct UnixHalf {
    /// `SO_PASSCRED`.
    pub passcred: AtomicBool,
    /// The recorded peer.
    pub peer: Lock<Option<Identity>>,
    /// The paired half in the sentry (a connection, or a datagram connect's listener half).
    pub paired: Lock<Weak<UnixHalf>>,
    /// The tokens that name this socket or wait in its queue.
    pub tokens: AtomicUsize,
    /// The open file of this half's socket, set at its install.
    pub file: OnceLock<Weak<OpenFile>>,
    /// The sender of the unread rest of a part that came with a credential token, and how many
    /// of its bytes are left (unknown: `u64::MAX`).
    pub unread_sender: Lock<Option<(Identity, u64)>>,
    /// The length of each part a sender of the sentry wrote to this end with a credential token,
    /// in the stream's order: a read that takes a token takes its length, so the rest of the
    /// part keeps its sender whatever the guest shows of it.
    pub token_parts: Lock<std::collections::VecDeque<Arc<AtomicU64>>>,
    /// The sentry's count of ends with `SO_PASSCRED`, which this half is in while its flag is on.
    ends: OnceLock<Arc<AtomicU32>>,
}

impl UnixHalf {
    pub fn new(passcred: bool) -> Arc<UnixHalf> {
        let h = UnixHalf::default();
        h.passcred.store(passcred, Ordering::Relaxed);
        Arc::new(h)
    }

    /// Sets `SO_PASSCRED` of the half and keeps the sentry's count of such ends.
    pub fn set_passcred(&self, on: bool, ends: &Arc<AtomicU32>) {
        let ends = self.ends.get_or_init(|| Arc::clone(ends));
        let was = self.passcred.swap(on, Ordering::AcqRel);
        if on && !was {
            ends.fetch_add(1, Ordering::AcqRel);
            PASSCRED_ENDS.fetch_add(1, Ordering::AcqRel);
        } else if was && !on {
            ends.fetch_sub(1, Ordering::AcqRel);
            PASSCRED_ENDS.fetch_sub(1, Ordering::AcqRel);
        }
    }

    /// Whether the paired half has `SO_PASSCRED` on: one load while no end of any kernel has it,
    /// with no lock and no upgrade.
    pub fn paired_passcred(&self) -> bool {
        PASSCRED_ENDS.load(Ordering::Acquire) != 0
            && self
                .paired()
                .is_some_and(|p| p.passcred.load(Ordering::Acquire))
    }

    /// Pairs two halves.
    pub fn pair(a: &Arc<UnixHalf>, b: &Arc<UnixHalf>) {
        *a.paired.lock() = Arc::downgrade(b);
        *b.paired.lock() = Arc::downgrade(a);
    }

    /// The paired half, while it lives.
    pub fn paired(&self) -> Option<Arc<UnixHalf>> {
        self.paired.lock().upgrade()
    }

    pub fn peer(&self) -> Option<Identity> {
        *self.peer.lock()
    }

    pub fn set_peer(&self, id: Option<Identity>) {
        *self.peer.lock() = id;
    }
}

impl Drop for UnixHalf {
    fn drop(&mut self) {
        if *self.passcred.get_mut()
            && let Some(ends) = self.ends.get()
        {
            ends.fetch_sub(1, Ordering::AcqRel);
            PASSCRED_ENDS.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// The Unix ends with `SO_PASSCRED` on, over every kernel of the process: the static gate of the
/// looks that ask a paired half.
static PASSCRED_ENDS: AtomicU32 = AtomicU32::new(0);

/// The state of a socket that changes after its install.
#[derive(Debug, Default)]
pub struct SockState {
    pub rcvtimeo: Option<Timeout>,
    pub sndtimeo: Option<Timeout>,
    /// The options of an IPv6 stream that only a datagram socket has a use for.
    pub kept: std::collections::BTreeMap<i32, bool>,
    /// A netlink socket that holds a port.
    pub has_port: bool,
    /// A device-event socket's groups, kept by the sentry only.
    pub uevent_groups: u32,
    /// A device-event socket took a filter, with no effect.
    pub uevent_filter: bool,
    /// The name a Unix socket was bound to, as the tenant gave it.
    pub bound: Option<Vec<u8>>,
    /// The path the guest bound for it (`/proc/self/fd/<dir>/<name>`), forgotten at its end.
    pub guest_path: Option<Vec<u8>>,
    /// The directory of that path, held so its number names no other directory meanwhile.
    pub guest_dir: Option<crate::platform::HostFd>,
    /// The listener this socket registered.
    pub listener: Option<(ListenKey, Arc<Listener>)>,
}

/// A socket's record.
pub struct Socket {
    pub kind: Kind,
    pub ns: Arc<NetNamespace>,
    /// The Unix half, for a Unix socket of the sentry.
    pub half: Option<Arc<UnixHalf>>,
    /// The sentry made it (else a message or a spawn carried it in).
    pub made: bool,
    /// A datagram socket shut for reading.
    pub shut_read: AtomicBool,
    /// A `connect` was refused by an ICMP report, which the guest kernel left in the error queue
    /// too, whether the program asked for such reports or not.
    pub refusal_queued: AtomicBool,
    /// A Unix socket of a made namespace is known to have a name. Held while it gets one, so that
    /// two threads give it one name.
    pub named: Lock<bool>,
    /// `SO_RCVLOWAT` as the guest took it: the bytes a blocking receive of a stream waits for.
    pub low_mark: AtomicU32,
    /// `SO_LINGER` with a time above 0.
    pub lingers: AtomicBool,
    /// The error of a receive that had messages to answer, for the next call; 0 for none.
    pub late_error: AtomicI32,
    pub state: Lock<SockState>,
    registry: Option<Arc<Registry>>,
}

impl Socket {
    pub fn new(
        kind: Kind,
        ns: Arc<NetNamespace>,
        half: Option<Arc<UnixHalf>>,
        made: bool,
    ) -> Socket {
        Socket {
            kind,
            ns,
            half,
            made,
            shut_read: AtomicBool::new(false),
            refusal_queued: AtomicBool::new(false),
            named: Lock::new(false),
            low_mark: AtomicU32::new(1),
            lingers: AtomicBool::new(false),
            late_error: AtomicI32::new(0),
            state: Lock::new(SockState::default()),
            registry: None,
        }
    }

    /// The registry a listener of this socket leaves at its end.
    pub fn with_registry(mut self, registry: &Arc<Registry>) -> Socket {
        self.registry = Some(Arc::clone(registry));
        self
    }

    /// The error an earlier call left for this one, once.
    pub fn take_late_error(&self) -> Option<Errno> {
        if self.late_error.load(Ordering::Acquire) == 0 {
            return None;
        }
        match self.late_error.swap(0, Ordering::AcqRel) {
            0 => None,
            e => Some(Errno(e)),
        }
    }

    /// The receive timeout.
    pub fn rcvtimeo(&self) -> Option<Timeout> {
        self.state.lock().rcvtimeo
    }

    /// The send timeout.
    pub fn sndtimeo(&self) -> Option<Timeout> {
        self.state.lock().sndtimeo
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // The end of a socket takes the registry's locks and closes a real descriptor.
        #[cfg(test)]
        if !std::thread::panicking() {
            let held = crate::lockorder::held_classes();
            assert!(held.is_empty(), "a socket ended under {held:?}");
        }
        let listener = self.state.get_mut().listener.take();
        let path = self.state.get_mut().guest_path.take();
        if let Some(reg) = &self.registry {
            if let Some((key, l)) = listener {
                reg.forget(&key, &l);
            }
            if let Some(p) = path {
                reg.forget_path(&p);
            }
        }
    }
}

impl fmt::Debug for Socket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Socket")
            .field("kind", &self.kind)
            .field("ns", &self.ns)
            .finish_non_exhaustive()
    }
}

impl FileObject for Socket {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn typed(self: Arc<Self>) -> crate::fs::fd::Typed {
        crate::fs::fd::Typed::Socket(self)
    }
}

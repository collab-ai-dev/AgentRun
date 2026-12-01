//! Peer identity of Unix sockets: the listeners keyed by the socket's device and inode or by its
//! abstract name, each with its owner and a queue of (identity, server half) in the guest's
//! accept order.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Weak};

use super::socket::{Identity, UnixHalf};
use crate::lock::{Guard, Lock};
use crate::map::{FastMap, fast_map};

/// What names a listener.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ListenKey {
    /// The socket file's device and inode.
    Inode(u64, u64),
    /// The abstract name as the guest takes it (tagged).
    Abstract(Vec<u8>),
}

/// A listener: its owner, its own half and the identities of the connections it has not taken.
pub struct Listener {
    pub owner: Lock<Identity>,
    pub half: Weak<UnixHalf>,
    queue: Lock<VecDeque<(Identity, Arc<UnixHalf>)>>,
}

impl Listener {
    pub fn new(owner: Identity, half: &Arc<UnixHalf>) -> Arc<Listener> {
        Arc::new(Listener {
            owner: Lock::new(owner),
            half: Arc::downgrade(half),
            queue: Lock::with_class(VecDeque::new(), "net::unix::listener_queue"),
        })
    }

    pub fn owner(&self) -> Identity {
        *self.owner.lock()
    }

    /// The queue lock, which a connect holds around the guest's `connect` and an accept around
    /// the guest's `accept4`, so the two queues keep one order.
    #[track_caller]
    pub fn queue(&self) -> Guard<'_, VecDeque<(Identity, Arc<UnixHalf>)>> {
        self.queue.lock()
    }
}

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listener")
            .field("owner", &self.owner())
            .finish_non_exhaustive()
    }
}

/// The listeners of the sentry, and the paths the guest bound with the names the tenant gave.
#[derive(Debug)]
pub struct Registry {
    map: Lock<FastMap<ListenKey, Arc<Listener>>>,
    paths: Lock<FastMap<Vec<u8>, Vec<u8>>>,
}

impl Default for Registry {
    fn default() -> Registry {
        Registry {
            map: Lock::with_class(fast_map(), "net::unix::registry"),
            paths: Lock::with_class(fast_map(), "net::unix::paths"),
        }
    }
}

impl Registry {
    /// Records the path the guest bound for a name the tenant gave.
    #[track_caller]
    pub fn add_path(&self, guest: Vec<u8>, given: Vec<u8>) {
        self.paths.lock().insert(guest, given);
    }

    /// The name the tenant gave for a path the guest bound.
    #[track_caller]
    pub fn given(&self, guest: &[u8]) -> Option<Vec<u8>> {
        self.paths.lock().get(guest).cloned()
    }

    /// Forgets a path at its socket's end.
    #[track_caller]
    pub fn forget_path(&self, guest: &[u8]) {
        self.paths.lock().remove(guest);
    }

    /// Registers a listener; answers the one it replaced.
    pub fn register(&self, key: ListenKey, listener: Arc<Listener>) -> Option<Arc<Listener>> {
        self.map.lock().insert(key, listener)
    }

    pub fn find(&self, key: &ListenKey) -> Option<Arc<Listener>> {
        self.map.lock().get(key).cloned()
    }

    /// Takes a listener out, only while the key still names it.
    pub fn forget(&self, key: &ListenKey, listener: &Arc<Listener>) {
        let mut m = self.map.lock();
        if m.get(key).is_some_and(|l| Arc::ptr_eq(l, listener)) {
            m.remove(key);
        }
    }

    pub fn len(&self) -> usize {
        self.map.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

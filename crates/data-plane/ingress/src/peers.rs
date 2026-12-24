//! What this replica remembers of nodes that did not answer it.
//!
//! A node that no connection reaches, or that takes a request and never answers, stays the best
//! guess for its sandboxes, and each request would pay its bound again. The mark puts a question
//! to an API server in front of the next attempt. **It changes the order of the steps and never
//! refuses a request**: one lost packet must not make every sandbox of a healthy node
//! unreachable. While every node is well the map is empty and a look at it is one load.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::time::Instant;

use crate::metrics::METRICS;

/// How long a node that opened no connection is marked.
pub const UNREACHABLE_MEMORY: Duration = Duration::from_secs(1);

/// How long a node that took a request and gave no answer is marked, and how long a question
/// asked for a sandbox because of that mark stands.
pub const SILENT_MEMORY: Duration = Duration::from_secs(5);

/// How a node last behaved, as far as it is marked now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerMark {
    /// Nothing is held against it.
    Well,
    /// It took a request and gave no answer.
    Silent,
    /// It opened no connection.
    Unreachable,
}

#[derive(Clone, Copy, Debug)]
struct PeerState {
    unreachable_until: Option<Instant>,
    silent_until: Option<Instant>,
}

impl PeerState {
    fn mark(&self, now: Instant) -> PeerMark {
        if self.unreachable_until.is_some_and(|until| until > now) {
            PeerMark::Unreachable
        } else if self.silent_until.is_some_and(|until| until > now) {
            PeerMark::Silent
        } else {
            PeerMark::Well
        }
    }
}

/// The marks of this replica's owners, by origin.
#[derive(Debug, Default)]
pub struct PeerHealth {
    marked: AtomicUsize,
    peers: Mutex<ahash::AHashMap<Arc<str>, PeerState>>,
}

impl PeerHealth {
    fn change(&self, change: impl FnOnce(&mut ahash::AHashMap<Arc<str>, PeerState>)) {
        let mut peers = self.peers.lock();
        change(&mut peers);
        self.marked.store(peers.len(), Ordering::Release);
        METRICS
            .peers_unreachable
            .set(i64::try_from(peers.len()).unwrap_or(i64::MAX));
    }

    /// No connection to `origin` opened.
    pub fn unreachable(&self, origin: &Arc<str>) {
        let until = Instant::now() + UNREACHABLE_MEMORY;
        self.change(|peers| {
            let state = peers.entry(Arc::clone(origin)).or_insert(PeerState {
                unreachable_until: None,
                silent_until: None,
            });
            state.unreachable_until = Some(until);
        });
    }

    /// `origin` took a request and no answer head came.
    pub fn silent(&self, origin: &Arc<str>) {
        let until = Instant::now() + SILENT_MEMORY;
        self.change(|peers| {
            let state = peers.entry(Arc::clone(origin)).or_insert(PeerState {
                unreachable_until: None,
                silent_until: None,
            });
            state.silent_until = Some(until);
        });
    }

    /// `origin` answered: whatever the answer says, the node is there.
    pub fn answered(&self, origin: &str) {
        if self.marked.load(Ordering::Acquire) != 0 && self.peers.lock().contains_key(origin) {
            self.change(|peers| {
                peers.remove(origin);
            });
        }
    }

    /// The mark of `origin` now; a mark whose time passed goes.
    pub fn mark(&self, origin: &str) -> PeerMark {
        if self.marked.load(Ordering::Acquire) == 0 {
            return PeerMark::Well;
        }
        let Some(state) = self.peers.lock().get(origin).copied() else {
            return PeerMark::Well;
        };
        let mark = state.mark(Instant::now());
        if mark == PeerMark::Well {
            self.sweep(|_| true);
        }
        mark
    }

    /// Drops the marks whose time passed, and those of an origin `keep` does not hold of. The node
    /// table's refresh calls it, so a mark no request reads again goes too: one left behind would
    /// send every request of the replica through the lock.
    pub fn sweep(&self, keep: impl Fn(&str) -> bool) {
        if self.marked.load(Ordering::Acquire) == 0 {
            return;
        }
        let now = Instant::now();
        self.change(|peers| {
            peers.retain(|origin, state| state.mark(now) != PeerMark::Well && keep(origin));
        });
    }

    /// The nodes marked now.
    pub fn len(&self) -> usize {
        self.marked.load(Ordering::Acquire)
    }

    /// Whether nothing is held against any node.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
#[path = "peers.test.rs"]
mod tests;

//! Change notification: a change source (a sysctl, the host name, the domain name, a view's mounts)
//! is a counter and a list of weak watches. A change adds 1 and signals each live watch. A watch
//! keeps the count it saw and an eventfd made at its first wait; a look swaps in the current count
//! and tells whether a change came since.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use crate::lock::Lock;
use crate::platform::{Host, HostFd};

/// The events a watched file answers once a change: `POLLIN | POLLPRI | POLLERR | POLLRDNORM`.
pub const CHANGED: i16 = 0x1 | 0x2 | 0x8 | 0x40;

/// The length of the list of watches from which an add first drops the watches that went.
const PRUNE_FROM: usize = 16;

/// A change source.
pub struct ChangeSource {
    count: AtomicU64,
    watches: Lock<Vec<Weak<ChangeWatch>>>,
}

impl Default for ChangeSource {
    fn default() -> ChangeSource {
        ChangeSource {
            count: AtomicU64::new(0),
            watches: Lock::with_class(Vec::new(), "change watches"),
        }
    }
}

impl fmt::Debug for ChangeSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangeSource")
            .field("count", &self.count())
            .finish_non_exhaustive()
    }
}

impl ChangeSource {
    /// The changes so far.
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Acquire)
    }

    /// A change: the count rises and each live watch's eventfd is signalled; the watches that
    /// went leave the list.
    pub fn changed(&self) {
        self.count.fetch_add(1, Ordering::AcqRel);
        let live: Vec<Arc<ChangeWatch>> = {
            let mut w = self.watches.lock();
            if w.is_empty() {
                return;
            }
            w.retain(|x| x.strong_count() > 0);
            w.iter().filter_map(Weak::upgrade).collect()
        };
        for w in live {
            w.signal();
        }
    }

    /// A new watch that has seen every change so far. A full list first drops the watches that
    /// went, so a source that never changes holds about twice its live watches at most.
    pub fn watch(self: &Arc<Self>, host: &Arc<dyn Host>) -> Arc<ChangeWatch> {
        let w = Arc::new(ChangeWatch {
            source: Arc::clone(self),
            seen: AtomicU64::new(self.count()),
            host: Arc::clone(host),
            eventfd: OnceLock::new(),
        });
        let mut watches = self.watches.lock();
        if watches.len() >= watches.capacity().max(PRUNE_FROM) {
            watches.retain(|x| x.strong_count() > 0);
            let live = watches.len();
            watches.shrink_to((live * 2).max(PRUNE_FROM));
        }
        watches.push(Arc::downgrade(&w));
        drop(watches);
        w
    }
}

/// One watch of a source: an open file's.
pub struct ChangeWatch {
    source: Arc<ChangeSource>,
    seen: AtomicU64,
    host: Arc<dyn Host>,
    eventfd: OnceLock<Option<HostFd>>,
}

impl fmt::Debug for ChangeWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangeWatch")
            .field("seen", &self.seen.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl ChangeWatch {
    /// Whether a change came that the watch has not taken.
    pub fn pending(&self) -> bool {
        self.seen.load(Ordering::Acquire) != self.source.count()
    }

    /// Takes the changes so far: answers whether one came since the last take, and empties the
    /// eventfd.
    pub fn take(&self) -> bool {
        let now = self.source.count();
        let old = self.seen.swap(now, Ordering::AcqRel);
        if old != now
            && let Some(Some(fd)) = self.eventfd.get()
        {
            let mut b = [0u8; 8];
            let _ = self.host.read(fd.raw(), &mut b);
        }
        old != now
    }

    /// The eventfd a wait sleeps on, made at the first wait: readable while a change is not
    /// taken. `None` when the host makes none.
    pub fn eventfd(&self) -> Option<i32> {
        let fd = self.eventfd.get_or_init(|| {
            let raw = self.host.eventfd(0, false).ok()?;
            Some(HostFd::new(raw, Arc::clone(&self.host)))
        });
        let fd = fd.as_ref()?;
        if self.pending() {
            self.signal();
        }
        Some(fd.raw())
    }

    fn signal(&self) {
        if let Some(Some(fd)) = self.eventfd.get() {
            let _ = self.host.write(fd.raw(), &1u64.to_ne_bytes());
        }
    }
}

#[cfg(test)]
#[path = "change.test.rs"]
mod tests;

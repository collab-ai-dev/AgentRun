//! The old address space an exec keeps off its path until the first of three events: the new
//! program's first sleep in a wait, the thread's end, or the sweep. The lock makes one of the
//! thread and the sweep the last holder; the teardown runs there with no lock held.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::lock::Lock;
use crate::platform::Space;

/// The slot's content: a type of its own, so the lock-order record gives it a class of its own.
#[derive(Default)]
pub struct OldSpaceContent(pub Option<Arc<dyn Space>>);

impl fmt::Debug for OldSpaceContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("OldSpaceContent")
            .field(&self.0.is_some())
            .finish()
    }
}

/// A thread's old-space slot.
#[derive(Debug, Default)]
pub struct OldSpace {
    content: Lock<OldSpaceContent>,
    /// The exec's monotonic time, 0 for none; an exec at time 0 records 1.
    time: AtomicU64,
}

impl OldSpace {
    /// Keeps `space`, the space an exec left at monotonic time `now`. A space kept before goes
    /// back to the caller, to drop unlocked.
    #[track_caller]
    pub fn keep(&self, space: Arc<dyn Space>, now: u64) -> Option<Arc<dyn Space>> {
        let old = self.content.swap(OldSpaceContent(Some(space)));
        self.time.store(now.max(1), Ordering::Release);
        old.0
    }

    /// When the kept space was left, or `None` when the slot is empty: one load.
    pub fn kept_at(&self) -> Option<u64> {
        match self.time.load(Ordering::Acquire) {
            0 => None,
            t => Some(t),
        }
    }

    /// Lets the kept space go, if any: the teardown runs here, with no lock held. One word read
    /// for a thread that keeps none.
    #[track_caller]
    pub fn let_go(&self) {
        if self.time.load(Ordering::Acquire) == 0 {
            return;
        }
        let old = self.content.swap(OldSpaceContent(None));
        self.time.store(0, Ordering::Release);
        drop(old);
    }

    /// The sweep's look: lets the space go when it was left at or before `cutoff`.
    #[track_caller]
    pub fn sweep(&self, cutoff: u64) -> bool {
        match self.kept_at() {
            Some(t) if t <= cutoff => {
                self.let_go();
                true
            }
            _ => false,
        }
    }
}

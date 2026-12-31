//! The guests that are told, each by a thread of its own, that they run on after a capture.
//!
//! An application that prepared for a checkpoint takes its state back when it is told so. That may
//! take it a while, and nobody who asked for the capture waits for it, nor does the sandbox's
//! lock. The next capture alone does, before it has the application prepare again: what was told
//! first reaches the guest first.

use std::time::{Duration, Instant};

use agentrun_identity::{OperationId, SandboxId};
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

/// How long a wait goes on after it was cut short, at most.
const TICK: Duration = Duration::from_millis(20);

/// Who is told now, and who is still to be told.
#[derive(Debug, Default)]
pub(crate) struct Counterparts {
    telling: Mutex<AHashMap<SandboxId, usize>>,
    told: Condvar,
    /// The guests that prepared for a capture of an earlier process, each with its operation.
    owed: Mutex<AHashMap<SandboxId, OperationId>>,
}

impl Counterparts {
    /// `sandbox` is being told from here on, until [`Counterparts::ends`].
    pub(crate) fn begins(&self, sandbox: SandboxId) {
        *self.telling.lock().entry(sandbox).or_default() += 1;
    }

    /// The end of one [`Counterparts::begins`].
    pub(crate) fn ends(&self, sandbox: &SandboxId) {
        let mut telling = self.telling.lock();
        if let Some(count) = telling.get_mut(sandbox) {
            *count -= 1;
            if *count == 0 {
                telling.remove(sandbox);
            }
        }
        drop(telling);
        self.told.notify_all();
    }

    /// Waits until `sandbox` was told all that it is being told, at most to `until` and until
    /// `cut` says so; whether it was.
    pub(crate) fn wait(&self, sandbox: &SandboxId, until: Instant, cut: &dyn Fn() -> bool) -> bool {
        let mut telling = self.telling.lock();
        while telling.contains_key(sandbox) {
            let now = Instant::now();
            if now >= until || cut() {
                return false;
            }
            self.told.wait_until(&mut telling, until.min(now + TICK));
        }
        true
    }

    /// `sandbox` prepared for the capture of `operation`, which an earlier process had under way:
    /// it is told that it runs on once it answers.
    pub(crate) fn owe(&self, sandbox: SandboxId, operation: OperationId) {
        self.owed.lock().insert(sandbox, operation);
    }

    /// Takes what `sandbox` is owed.
    pub(crate) fn take_owed(&self, sandbox: &SandboxId) -> Option<OperationId> {
        self.owed.lock().remove(sandbox)
    }
}

#[cfg(test)]
#[path = "counterparts.test.rs"]
mod tests;

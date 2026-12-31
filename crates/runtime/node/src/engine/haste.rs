//! What cuts short the waits of an operation that holds a sandbox's lock.
//!
//! A capture waits for the guest's hook, and a move of a running guest for the encode of each
//! round and for its target, all under the sandbox's lock and for seconds to minutes. A kill has
//! no use for what they wait for, nor has the end of a VMM that died. Each says so here before it
//! asks for the lock; the wait then ends, its operation lets the guest go, and the lock is free.
//!
//! What was waited for runs on by itself: its thread ends when it does, and its answer is nobody's.

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

use agentrun_identity::{BackendId, SandboxId};
use ahash::AHashMap;
use parking_lot::Mutex;

/// How long a wait goes on after it was cut short, at most.
const TICK: Duration = Duration::from_millis(20);

#[derive(Debug, Default)]
struct Asked {
    /// The kills under way of each sandbox.
    kills: AHashMap<SandboxId, usize>,
    /// The VMMs whose handle a move's rounds hold, and whether each is gone.
    rounds: AHashMap<SandboxId, (BackendId, bool)>,
}

/// The sandboxes whose waits are cut short.
#[derive(Debug, Default)]
pub(crate) struct Haste {
    asked: Mutex<Asked>,
}

/// The rounds of a move, which end where their VMM does.
#[derive(Debug)]
pub(crate) struct Rounds<'a> {
    haste: &'a Haste,
    sandbox: SandboxId,
}

impl Drop for Rounds<'_> {
    fn drop(&mut self) {
        self.haste.asked.lock().rounds.remove(&self.sandbox);
    }
}

impl Haste {
    /// A kill of `sandbox` begins, before it asks for the lock.
    pub(crate) fn kill_begins(&self, sandbox: SandboxId) {
        *self.asked.lock().kills.entry(sandbox).or_default() += 1;
    }

    /// The end of one [`Haste::kill_begins`].
    pub(crate) fn kill_ends(&self, sandbox: &SandboxId) {
        let mut asked = self.asked.lock();
        if let Some(kills) = asked.kills.get_mut(sandbox) {
            *kills -= 1;
            if *kills == 0 {
                asked.kills.remove(sandbox);
            }
        }
    }

    /// The rounds of a move of `sandbox` begin over the VMM `backend`, until the answer is dropped.
    pub(crate) fn rounds(&self, sandbox: SandboxId, backend: BackendId) -> Rounds<'_> {
        self.asked.lock().rounds.insert(sandbox, (backend, false));
        Rounds {
            haste: self,
            sandbox,
        }
    }

    /// The VMM `backend` of `sandbox` is gone.
    pub(crate) fn exited(&self, sandbox: &SandboxId, backend: BackendId) {
        if let Some((of, gone)) = self.asked.lock().rounds.get_mut(sandbox)
            && *of == backend
        {
            *gone = true;
        }
    }

    /// Whether the waits of `sandbox` are cut short now.
    pub(crate) fn cuts(&self, sandbox: &SandboxId) -> bool {
        let asked = self.asked.lock();
        asked.kills.contains_key(sandbox)
            || asked.rounds.get(sandbox).is_some_and(|(_, gone)| *gone)
    }

    /// Runs `work` on a thread of its own and answers what it answers; none where the wait of
    /// `sandbox` is cut short first, and `work` is then left to end by itself.
    pub(crate) fn unless_cut<T: Send + 'static>(
        &self,
        sandbox: &SandboxId,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        unless(sandbox, &|| self.cuts(sandbox), work)
    }
}

/// Runs `work` for `sandbox` on a thread of its own and answers what it answers; none once `cut`
/// says so, which is asked every few milliseconds, and `work` is then left to end by itself.
pub(crate) fn unless<T: Send + 'static>(
    sandbox: &SandboxId,
    cut: &dyn Fn() -> bool,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    if cut() {
        return None;
    }
    let (tell, told) = sync_channel(1);
    let work = Arc::new(Mutex::new(Some(work)));
    let given = Arc::clone(&work);
    let spawned = std::thread::Builder::new()
        .name("engine-wait".to_owned())
        .spawn(move || {
            let work = given.lock().take();
            if let Some(work) = work {
                let _ = tell.send(work());
            }
        });
    let thread = match spawned {
        Ok(thread) => thread,
        Err(error) => {
            tracing::warn!(%sandbox, %error, "no thread for a wait: a kill waits for it");
            let work = work.lock().take();
            return work.map(|work| work());
        }
    };
    loop {
        match told.recv_timeout(TICK) {
            Ok(answer) => return Some(answer),
            Err(RecvTimeoutError::Timeout) if cut() => return None,
            Err(RecvTimeoutError::Timeout) => {}
            // The work panicked: the caller does too, as if it had run it itself.
            Err(RecvTimeoutError::Disconnected) => match thread.join() {
                Err(panic) => std::panic::resume_unwind(panic),
                Ok(()) => return None,
            },
        }
    }
}

#[cfg(test)]
#[path = "haste.test.rs"]
mod tests;

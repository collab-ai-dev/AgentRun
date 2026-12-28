//! The write-backs of one disk: at most one runs, the calls that came meanwhile wait and share
//! the next one, and an unmount of the disk waits for them all.
//!
//! A call never takes the result of a write-back that ran when it came: that one began earlier
//! and may miss what the caller wrote since.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_guest_wire::AgentError;
use parking_lot::{Condvar, Mutex};

#[derive(Default)]
struct State {
    /// Calls that run or wait.
    calls: usize,
    /// Whether a write-back runs.
    running: bool,
    /// The number of the write-back that began last, from 1.
    begun: u64,
    /// The number of the write-back that ended last.
    ended: u64,
    /// What the write-back that ended last answered.
    last: Option<Result<(), AgentError>>,
    /// An unmount waits for the calls to end: no new call is taken.
    closing: bool,
}

/// The write-backs of one mounted disk.
#[derive(Default)]
pub(crate) struct WriteBacks {
    state: Mutex<State>,
    changed: Condvar,
}

impl std::fmt::Debug for WriteBacks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.lock();
        f.debug_struct("WriteBacks")
            .field("calls", &state.calls)
            .field("running", &state.running)
            .field("closing", &state.closing)
            .finish()
    }
}

/// One call that was counted: it runs or waits until it is dropped.
pub(crate) struct Call {
    backs: Arc<WriteBacks>,
}

impl WriteBacks {
    /// Counts one call, under the lock of the table that names the disk. `None` while an
    /// unmount of the disk waits.
    pub(crate) fn enter(self: &Arc<Self>) -> Option<Call> {
        let mut state = self.state.lock();
        if state.closing {
            return None;
        }
        state.calls += 1;
        Some(Call {
            backs: Arc::clone(self),
        })
    }

    /// Waits until no call runs or waits, at most `wait`, and takes no new call from here on.
    /// False where calls were left: new calls are taken again.
    pub(crate) fn close(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        let mut state = self.state.lock();
        state.closing = true;
        while state.calls > 0 {
            if self.changed.wait_until(&mut state, until).timed_out() && state.calls > 0 {
                state.closing = false;
                return false;
            }
        }
        true
    }

    /// Takes calls again, after an unmount that did not happen.
    pub(crate) fn reopen(&self) {
        self.state.lock().closing = false;
    }

    /// The calls that run or wait.
    #[cfg(test)]
    pub(crate) fn calls(&self) -> usize {
        self.state.lock().calls
    }
}

impl Call {
    /// The answer of a write-back that began after this call came: `work` where none runs, or
    /// the next one's after the running one, which this call runs itself where no other call
    /// that waited did.
    pub(crate) fn run(
        &self,
        work: impl FnOnce() -> Result<(), AgentError>,
    ) -> Result<(), AgentError> {
        let backs = &self.backs;
        let mut state = backs.state.lock();
        let mine = state.begun + 1;
        while state.running {
            backs.changed.wait(&mut state);
        }
        if state.ended >= mine
            && let Some(answer) = &state.last
        {
            return answer.clone();
        }
        state.begun += 1;
        let number = state.begun;
        state.running = true;
        drop(state);
        let answer = work();
        let mut state = backs.state.lock();
        state.running = false;
        state.ended = number;
        state.last = Some(answer.clone());
        backs.changed.notify_all();
        answer
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut state = self.backs.state.lock();
        state.calls = state.calls.saturating_sub(1);
        self.backs.changed.notify_all();
    }
}

#[cfg(test)]
#[path = "write_back.test.rs"]
mod tests;

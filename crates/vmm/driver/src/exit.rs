//! A VMM's exit: the status it ended with, and a watch that any number of parties may wait on.
//!
//! The backend holds the [`ExitSignal`] and fires it once when it sees the process end; the node
//! holds [`ExitWatch`]es, waits on one with a bound, or registers a callback that bridges the
//! exit to its runtime.

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

/// How a VMM process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExitStatus {
    /// It exited with this code.
    Exited(i32),
    /// A signal ended it (`SIGKILL` is 9).
    Signaled(i32),
}

impl ExitStatus {
    /// The status of a process `SIGKILL` ended.
    pub const KILLED: ExitStatus = ExitStatus::Signaled(9);
}

impl fmt::Display for ExitStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExitStatus::Exited(code) => write!(f, "exited with {code}"),
            ExitStatus::Signaled(signal) => write!(f, "ended by signal {signal}"),
        }
    }
}

type Callback = Box<dyn FnOnce(ExitStatus) + Send>;

#[derive(Default)]
struct State {
    status: Option<ExitStatus>,
    callbacks: Vec<Callback>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    ended: Condvar,
}

/// The backend's side of an exit: fired once, when the process is seen to end.
pub struct ExitSignal {
    shared: Arc<Shared>,
}

impl ExitSignal {
    /// A signal and the first watch of it.
    pub fn new() -> (ExitSignal, ExitWatch) {
        let shared = Arc::new(Shared::default());
        (
            ExitSignal {
                shared: Arc::clone(&shared),
            },
            ExitWatch { shared },
        )
    }

    /// Records the exit and wakes every waiter; a second fire keeps the first status. Each
    /// callback runs once, on this thread, outside the lock.
    pub fn fire(&self, status: ExitStatus) {
        let callbacks = {
            let mut state = self.shared.state.lock();
            if state.status.is_some() {
                return;
            }
            state.status = Some(status);
            std::mem::take(&mut state.callbacks)
        };
        self.shared.ended.notify_all();
        for callback in callbacks {
            callback(status);
        }
    }

    /// A new watch of this exit.
    pub fn watch(&self) -> ExitWatch {
        ExitWatch {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Whether the exit was fired.
    pub fn fired(&self) -> bool {
        self.shared.state.lock().status.is_some()
    }
}

impl fmt::Debug for ExitSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExitSignal")
            .field("status", &self.shared.state.lock().status)
            .finish()
    }
}

/// A watch of a VMM's exit.
#[derive(Clone)]
pub struct ExitWatch {
    shared: Arc<Shared>,
}

impl ExitWatch {
    /// The exit status, once the process ended.
    pub fn status(&self) -> Option<ExitStatus> {
        self.shared.state.lock().status
    }

    /// Waits up to `timeout` for the exit; answers the status, or none if the process still
    /// runs.
    pub fn wait(&self, timeout: Duration) -> Option<ExitStatus> {
        // A bound past the clock's range waits until the exit.
        let deadline = Instant::now().checked_add(timeout);
        let mut state = self.shared.state.lock();
        while state.status.is_none() {
            match deadline {
                Some(deadline) => {
                    if self
                        .shared
                        .ended
                        .wait_until(&mut state, deadline)
                        .timed_out()
                    {
                        break;
                    }
                }
                None => self.shared.ended.wait(&mut state),
            }
        }
        state.status
    }

    /// Runs `callback` once the process ends: at once where it already ended.
    pub fn on_exit(&self, callback: impl FnOnce(ExitStatus) + Send + 'static) {
        let status = {
            let mut state = self.shared.state.lock();
            match state.status {
                Some(status) => status,
                None => {
                    state.callbacks.push(Box::new(callback));
                    return;
                }
            }
        };
        callback(status);
    }
}

impl fmt::Debug for ExitWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExitWatch")
            .field("status", &self.status())
            .finish()
    }
}

#[cfg(test)]
#[path = "exit.test.rs"]
mod tests;

//! The VMM exit watch's queues. Every exit of a VMM a row holds arrives in the first, from the
//! backend's notifier, and the chore threads take it: the release of the VMM's launch and of what
//! it kept charged. An exit that may be a death that ends a run goes on into the second, whose
//! threads wait for the sandbox's lock.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, ExecutionGeneration, SandboxId};
use agentrun_vmm_driver::ExitStatus;
use parking_lot::{Condvar, Mutex};

/// A VMM's exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    /// The sandbox whose run the VMM served.
    pub sandbox: SandboxId,
    /// The VMM.
    pub backend_id: BackendId,
    /// The run the VMM was launched (or adopted) for.
    pub generation: ExecutionGeneration,
    /// How it ended.
    pub status: ExitStatus,
    /// Whether a backing that its guest read through had ended by then.
    pub backing_ended: bool,
}

#[derive(Debug, Default)]
struct Queue {
    exits: VecDeque<Exit>,
    stopped: bool,
}

/// The queue of exits.
#[derive(Debug, Default)]
pub struct Chores {
    queue: Mutex<Queue>,
    ready: Condvar,
}

impl Chores {
    /// An empty queue.
    pub fn new() -> Self {
        Chores::default()
    }

    /// Queues an exit and wakes a chore thread.
    pub fn push(&self, exit: Exit) {
        let mut queue = self.queue.lock();
        if queue.stopped {
            return;
        }
        queue.exits.push_back(exit);
        drop(queue);
        self.ready.notify_one();
    }

    /// Takes the next exit, waiting up to `wait`; none once stopped or after the wait.
    pub fn next(&self, wait: Duration) -> Option<Exit> {
        let until = Instant::now() + wait;
        let mut queue = self.queue.lock();
        loop {
            if queue.stopped {
                return None;
            }
            if let Some(exit) = queue.exits.pop_front() {
                return Some(exit);
            }
            if self.ready.wait_until(&mut queue, until).timed_out() {
                return queue.exits.pop_front();
            }
        }
    }

    /// Takes every exit queued now.
    pub fn take_all(&self) -> Vec<Exit> {
        self.queue.lock().exits.drain(..).collect()
    }

    /// Stops the queue: it takes no more exits and wakes every chore thread.
    pub fn stop(&self) {
        self.queue.lock().stopped = true;
        self.ready.notify_all();
    }
}

#[cfg(test)]
#[path = "chores.test.rs"]
mod tests;

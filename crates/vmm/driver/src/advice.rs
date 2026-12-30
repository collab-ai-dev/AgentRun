//! The VMMs of a burst that read their memory a page at a time, told to read normally again once
//! the burst is over.
//!
//! A restore inside a burst is advised to read a page at a time, so that hundreds of guests do not
//! each read around every fault. For good that advice makes a guest's later reads slow, so each
//! VMM is told `normal` once its guest has answered for [`NORMAL_AFTER`] and the node is out of the
//! burst: while it is not, the guests that still start need the disk more. One VMM is told each
//! [`NORMAL_PACE`], in the order of their answers. A node that never leaves the burst tells each
//! after [`HELD_AT_MOST`] all the same.
//!
//! The thread lives while a VMM waits. A VMM that ends leaves the queue, and one that ended before
//! it could be told is no failure.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::BackendId;
use parking_lot::{Condvar, Mutex};

use crate::exit::ExitWatch;

/// How long after its guest answered a VMM keeps reading a page at a time, at least.
pub const NORMAL_AFTER: Duration = Duration::from_secs(30);
/// The pace: one VMM is told in each interval.
pub const NORMAL_PACE: Duration = Duration::from_millis(10);
/// How often a queue held back by a burst looks whether it is over.
pub const HELD_LOOK: Duration = Duration::from_secs(1);
/// How long after it was due a VMM is told although the burst runs on.
pub const HELD_AT_MOST: Duration = Duration::from_secs(300);

/// Whether so many restores are unanswered that no VMM is told yet.
pub type InBurst = Box<dyn Fn() -> bool + Send + Sync>;
/// Tells one VMM to read normally: whether it was told. It logs why not.
pub type Tell<A> = Box<dyn Fn(BackendId, &A) -> bool + Send + Sync>;

struct Waiting<A> {
    backend_id: BackendId,
    api: A,
    exit: ExitWatch,
    due: Instant,
}

struct State<A> {
    /// In the order of the answers, so the first is due first.
    queue: VecDeque<Waiting<A>>,
    told_at: Option<Instant>,
    running: bool,
    stopping: bool,
}

/// The queue of the VMMs still to be told, and its thread.
pub struct NormalAdvice<A> {
    name: &'static str,
    state: Mutex<State<A>>,
    wake: Condvar,
    in_burst: InBurst,
    tell: Tell<A>,
    /// Counts a VMM that keeps reading a page at a time for its life.
    failed: Box<dyn Fn() + Send + Sync>,
}

impl<A> fmt::Debug for NormalAdvice<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NormalAdvice")
            .field("waiting", &self.waiting())
            .finish_non_exhaustive()
    }
}

impl<A> NormalAdvice<A> {
    /// The VMMs waiting to be told.
    pub fn waiting(&self) -> usize {
        self.state.lock().queue.len()
    }

    /// A VMM that ended before it was told leaves the queue.
    pub fn forget(&self, backend_id: BackendId) {
        let mut state = self.state.lock();
        state
            .queue
            .retain(|waiting| waiting.backend_id != backend_id);
    }

    /// Tells at most one VMM, the first, where its time has come at `now` and no burst holds it
    /// back. Answers when to look again; none where nobody waits.
    pub fn pass(&self, now: Instant) -> Option<Instant> {
        let waiting = {
            let mut state = self.state.lock();
            let due = state.queue.front()?.due;
            let paced = state
                .told_at
                .map_or(due, |told| due.max(told + NORMAL_PACE));
            if paced > now {
                return Some(paced);
            }
            if now < due + HELD_AT_MOST && (self.in_burst)() {
                return Some(now + HELD_LOOK);
            }
            state.told_at = Some(now);
            state.queue.pop_front()?
        };
        // Outside the lock: a VMM that does not answer holds back neither an answer nor an end.
        let told = (self.tell)(waiting.backend_id, &waiting.api);
        if !told && waiting.exit.status().is_none() {
            (self.failed)();
        }
        let next = self.state.lock().queue.front()?.due;
        Some(next.max(now + NORMAL_PACE))
    }
}

impl<A: Send + 'static> NormalAdvice<A> {
    /// A queue whose thread is named `name`: it asks `in_burst` before it tells a VMM with `tell`,
    /// and `failed` counts the VMMs that could not be told.
    pub fn new(
        name: &'static str,
        in_burst: InBurst,
        tell: Tell<A>,
        failed: Box<dyn Fn() + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(NormalAdvice {
            name,
            state: Mutex::new(State {
                queue: VecDeque::new(),
                told_at: None,
                running: false,
                stopping: false,
            }),
            wake: Condvar::new(),
            in_burst,
            tell,
            failed,
        })
    }

    /// The guest of a VMM that reads a page at a time answered at `now`: the VMM is told once its
    /// time comes. The first to wait starts the thread.
    pub fn answered(
        self: &Arc<Self>,
        backend_id: BackendId,
        api: A,
        exit: ExitWatch,
        now: Instant,
    ) {
        let starts = {
            let mut state = self.state.lock();
            state.queue.push_back(Waiting {
                backend_id,
                api,
                exit,
                due: now + NORMAL_AFTER,
            });
            !std::mem::replace(&mut state.running, true)
        };
        if !starts {
            return;
        }
        let advice = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name(self.name.to_owned())
            .spawn(move || advice.serve());
        if let Err(error) = started {
            // The next answer tries again; until then those that wait read a page at a time.
            self.state.lock().running = false;
            tracing::warn!(%error, "the thread that ends the read advice of a burst did not start");
        }
    }

    fn serve(&self) {
        loop {
            let next = self.pass(Instant::now());
            let mut state = self.state.lock();
            if state.stopping || state.queue.is_empty() {
                state.running = false;
                return;
            }
            let until = next.unwrap_or_else(Instant::now);
            self.wake.wait_until(&mut state, until);
        }
    }

    /// Ends the thread: the VMMs that wait are told nothing.
    pub fn stop(&self) {
        self.state.lock().stopping = true;
        self.wake.notify_all();
    }
}

#[cfg(test)]
#[path = "advice.test.rs"]
mod tests;

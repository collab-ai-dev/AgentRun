//! The wake-up of a background loop: who has work for the loop names it here, and the loop
//! takes the names at once instead of at its next tick. A name stays until the loop takes it, so
//! a wake between the loop's look and its wait is not lost.

use std::hash::Hash;
use std::time::{Duration, Instant};

use ahash::AHashSet;
use parking_lot::{Condvar, Mutex};

#[derive(Debug)]
struct State<K> {
    names: AHashSet<K>,
    woken: bool,
    closed: bool,
}

/// What ended a loop's wait.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Woken<K: Eq + Hash> {
    /// The names given since the last wait.
    pub(crate) names: AHashSet<K>,
    /// Whether something woke the loop; false where its wait ran out.
    pub(crate) by_event: bool,
}

/// A loop's wake-up, with the names of what it is woken for.
#[derive(Debug)]
pub(crate) struct Wake<K> {
    state: Mutex<State<K>>,
    signal: Condvar,
}

impl<K: Eq + Hash> Wake<K> {
    /// Nothing named, the loop asleep.
    pub(crate) fn new() -> Self {
        Wake {
            state: Mutex::new(State {
                names: AHashSet::new(),
                woken: false,
                closed: false,
            }),
            signal: Condvar::new(),
        }
    }

    /// Names `name` and wakes the loop.
    pub(crate) fn notify(&self, name: K) {
        let mut state = self.state.lock();
        state.names.insert(name);
        state.woken = true;
        self.signal.notify_all();
    }

    /// Wakes the loop with no name: what it waits for may have come nearer.
    pub(crate) fn nudge(&self) {
        self.state.lock().woken = true;
        self.signal.notify_all();
    }

    /// Gives a name back that the loop could not act on yet. It wakes nothing.
    pub(crate) fn keep(&self, name: K) {
        self.state.lock().names.insert(name);
    }

    /// The names given since they were last taken.
    pub(crate) fn take(&self) -> AHashSet<K> {
        std::mem::take(&mut self.state.lock().names)
    }

    /// Waits until something wakes the loop or `period` passes, and takes the names: none once
    /// the wake-up is closed, which ends the loop.
    pub(crate) fn wait(&self, period: Duration) -> Option<Woken<K>> {
        let until = Instant::now() + period;
        let mut state = self.state.lock();
        while !state.woken && !state.closed {
            if self.signal.wait_until(&mut state, until).timed_out() {
                break;
            }
        }
        if state.closed {
            return None;
        }
        Some(Woken {
            by_event: std::mem::take(&mut state.woken),
            names: std::mem::take(&mut state.names),
        })
    }

    /// Ends the loop at its next wait.
    pub(crate) fn close(&self) {
        self.state.lock().closed = true;
        self.signal.notify_all();
    }

    /// Lets a loop run on the wake-up again.
    pub(crate) fn open(&self) {
        self.state.lock().closed = false;
    }
}

#[cfg(test)]
#[path = "wake.test.rs"]
mod tests;

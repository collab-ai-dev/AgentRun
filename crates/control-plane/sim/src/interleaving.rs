//! The interleaving: a seeded queue of timed events. Events run in time order and, at one
//! instant, in the order they were scheduled; every delay a run draws comes from the run's
//! generator. The queue is the only scheduler of a run, so one seed is one interleaving.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

use agentrun_scheduling::UnixMs;

use crate::rng::SimRng;

struct Scheduled<E> {
    at: u64,
    seq: u64,
    event: E,
}

impl<E> PartialEq for Scheduled<E> {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at && self.seq == other.seq
    }
}

impl<E> Eq for Scheduled<E> {}

impl<E> PartialOrd for Scheduled<E> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<E> Ord for Scheduled<E> {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.at, self.seq).cmp(&(other.at, other.seq))
    }
}

/// The run's event queue and its generator.
pub struct Interleaving<E> {
    heap: BinaryHeap<Reverse<Scheduled<E>>>,
    seq: u64,
    rng: SimRng,
    trace: Trace,
}

impl<E> std::fmt::Debug for Interleaving<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Interleaving")
            .field("pending", &self.heap.len())
            .field("scheduled", &self.seq)
            .field("trace", &self.trace)
            .finish()
    }
}

impl<E> Interleaving<E> {
    /// An empty queue whose draws come from `seed`.
    pub fn new(seed: u64) -> Self {
        Interleaving {
            heap: BinaryHeap::new(),
            seq: 0,
            rng: SimRng::new(seed),
            trace: Trace::default(),
        }
    }

    /// Schedules `event` at `at`.
    pub fn at(&mut self, at: UnixMs, event: E) {
        self.seq += 1;
        self.heap.push(Reverse(Scheduled {
            at: at.0,
            seq: self.seq,
            event,
        }));
    }

    /// The next event and its instant, earliest first.
    pub fn pop(&mut self) -> Option<(UnixMs, E)> {
        self.heap
            .pop()
            .map(|Reverse(scheduled)| (UnixMs(scheduled.at), scheduled.event))
    }

    /// The instant of the next event.
    pub fn peek_at(&self) -> Option<UnixMs> {
        self.heap
            .peek()
            .map(|Reverse(scheduled)| UnixMs(scheduled.at))
    }

    /// Events waiting.
    pub fn pending(&self) -> usize {
        self.heap.len()
    }

    /// Events scheduled since the start.
    pub fn scheduled(&self) -> u64 {
        self.seq
    }

    /// The run's generator.
    pub fn rng(&mut self) -> &mut SimRng {
        &mut self.rng
    }

    /// The trace of what ran.
    pub fn trace(&mut self) -> &mut Trace {
        &mut self.trace
    }

    /// The trace's digest so far.
    pub fn digest(&self) -> u64 {
        self.trace.digest
    }
}

/// A digest of everything a run did, in order: two runs of one seed fold the same bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trace {
    digest: u64,
    steps: u64,
}

impl Default for Trace {
    fn default() -> Self {
        Trace {
            digest: 0xcbf2_9ce4_8422_2325,
            steps: 0,
        }
    }
}

impl Trace {
    /// Folds `bytes` into the digest (FNV-1a, 64 bits).
    pub fn fold(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.digest ^= u64::from(*b);
            self.digest = self.digest.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    /// Folds one step: its instant and a label.
    pub fn step(&mut self, at: UnixMs, label: &str) {
        self.steps += 1;
        self.fold(&at.0.to_le_bytes());
        self.fold(label.as_bytes());
    }

    /// Folds a number.
    pub fn number(&mut self, value: u64) {
        self.fold(&value.to_le_bytes());
    }

    /// The digest.
    pub fn digest(&self) -> u64 {
        self.digest
    }

    /// The steps folded.
    pub fn steps(&self) -> u64 {
        self.steps
    }
}

#[cfg(test)]
#[path = "interleaving.test.rs"]
mod tests;

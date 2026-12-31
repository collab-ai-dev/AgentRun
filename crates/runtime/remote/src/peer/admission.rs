//! A provider's admission and fair-share grants.
//!
//! A provider grants each consumer its **fair share**: `max_requests` divided by the consumers
//! with a read in flight (the asking one counted), never below `concurrency_limit`. Admission
//! refuses a read past the consumer's share, past `max_requests`, or past the buffer bound, as
//! busy. A background read is admitted only while background reads hold less than
//! `background_percent` of `max_requests` (and at least one). A draining provider grants 0.
//! Root and document reads count as reads something waits on.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;

/// A provider's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdmissionLimits {
    /// Serves in flight, each on a blocking thread.
    pub max_requests: u32,
    /// The fewest reads in flight a provider grants one consumer.
    pub concurrency_limit: u32,
    /// The share of serves background reads may hold, in percent.
    pub background_percent: u32,
    /// Buffered response bytes.
    pub max_buffered_bytes: u64,
    /// Tracked consumers.
    pub max_consumers: usize,
}

impl Default for AdmissionLimits {
    fn default() -> Self {
        AdmissionLimits {
            max_requests: 32,
            concurrency_limit: 8,
            background_percent: 50,
            max_buffered_bytes: 256 << 20,
            max_consumers: 4096,
        }
    }
}

#[derive(Debug, Default)]
struct State {
    total: u32,
    background: u32,
    buffered: u64,
    consumers: HashMap<String, u32>,
    leaving: bool,
    draining: bool,
}

/// Why a read was not admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// Past the consumer's share.
    Share,
    /// Past `max_requests`.
    Serves,
    /// Past the buffer bound.
    Buffer,
    /// Past the background share.
    Background,
    /// Past the tracked consumers.
    Consumers,
    /// The provider drains.
    Draining,
}

/// What admission answered.
#[derive(Debug)]
pub enum Admitted {
    /// A serve place, held until the answer's last byte is sent or the stream ends.
    Place(ServePlace),
    /// Not now: the share to state.
    Busy { reason: Busy, granted: u32 },
}

/// A provider's admission of reads.
#[derive(Debug, Clone)]
pub struct ProviderAdmission {
    limits: AdmissionLimits,
    state: Arc<Mutex<State>>,
}

impl ProviderAdmission {
    /// Admission under `limits`.
    pub fn new(limits: AdmissionLimits) -> Self {
        ProviderAdmission {
            limits,
            state: Arc::new(Mutex::new(State::default())),
        }
    }

    /// The limits.
    pub fn limits(&self) -> AdmissionLimits {
        self.limits
    }

    /// The room to serve now: the reads it admits, the buffer bytes they may take, and whether
    /// no reader is to be sent here: it leaves or drains.
    pub fn room(&self) -> (u32, u64, bool) {
        let state = self.state.lock();
        (
            self.limits.max_requests.saturating_sub(state.total),
            self.limits
                .max_buffered_bytes
                .saturating_sub(state.buffered),
            state.leaving || state.draining,
        )
    }

    /// Starts or stops leaving: a leaving provider says in its statements that it drains, so no
    /// hint names it, and serves whoever is sent to it by name: the target of a move of its own.
    pub fn set_leaving(&self, leaving: bool) {
        self.state.lock().leaving = leaving;
    }

    /// Starts or stops draining: a draining provider admits nothing and grants 0.
    pub fn set_draining(&self, draining: bool) {
        self.state.lock().draining = draining;
    }

    fn share(&self, state: &State, consumer: &str) -> u32 {
        if state.draining {
            return 0;
        }
        let mut active = state.consumers.values().filter(|n| **n > 0).count() as u32;
        if state.consumers.get(consumer).is_none_or(|n| *n == 0) {
            active += 1;
        }
        (self.limits.max_requests / active.max(1)).max(self.limits.concurrency_limit)
    }

    /// The share `consumer` is granted now.
    pub fn granted(&self, consumer: &str) -> u32 {
        let state = self.state.lock();
        self.share(&state, consumer)
    }

    fn background_cap(&self) -> u32 {
        let cap =
            u64::from(self.limits.max_requests) * u64::from(self.limits.background_percent) / 100;
        u32::try_from(cap).unwrap_or(u32::MAX).max(1)
    }

    /// Admits a read of `consumer` that will buffer `bytes`.
    pub fn admit(&self, consumer: &str, background: bool, bytes: u64) -> Admitted {
        let mut state = self.state.lock();
        let granted = self.share(&state, consumer);
        let busy = |reason| Admitted::Busy { reason, granted };
        if state.draining {
            return busy(Busy::Draining);
        }
        let held = state.consumers.get(consumer).copied();
        if held.is_none() && state.consumers.len() >= self.limits.max_consumers {
            return busy(Busy::Consumers);
        }
        if held.unwrap_or(0) >= granted {
            return busy(Busy::Share);
        }
        if state.total >= self.limits.max_requests {
            return busy(Busy::Serves);
        }
        if state.buffered.saturating_add(bytes) > self.limits.max_buffered_bytes {
            return busy(Busy::Buffer);
        }
        if background && state.background >= self.background_cap() {
            return busy(Busy::Background);
        }
        state.total += 1;
        if background {
            state.background += 1;
        }
        state.buffered += bytes;
        *state.consumers.entry(consumer.to_string()).or_insert(0) += 1;
        Admitted::Place(ServePlace {
            state: Arc::clone(&self.state),
            consumer: consumer.to_string(),
            background,
            bytes: AtomicU64::new(bytes),
            granted,
        })
    }

    /// Serves in flight now.
    pub fn in_flight(&self) -> u32 {
        self.state.lock().total
    }
}

/// One admitted serve; dropping it lets the place, the buffer and the consumer's share go.
#[derive(Debug)]
pub struct ServePlace {
    state: Arc<Mutex<State>>,
    consumer: String,
    background: bool,
    bytes: AtomicU64,
    granted: u32,
}

impl ServePlace {
    /// The share the consumer was granted when it was admitted.
    pub fn granted(&self) -> u32 {
        self.granted
    }

    /// Gives back `bytes` of the buffer it held: the part already sent.
    pub fn release_bytes(&self, bytes: u64) {
        let mut state = self.state.lock();
        let held = self.bytes.load(Ordering::Relaxed);
        let bytes = bytes.min(held);
        self.bytes.store(held - bytes, Ordering::Relaxed);
        state.buffered = state.buffered.saturating_sub(bytes);
    }
}

impl Drop for ServePlace {
    fn drop(&mut self) {
        let mut state = self.state.lock();
        state.total = state.total.saturating_sub(1);
        if self.background {
            state.background = state.background.saturating_sub(1);
        }
        state.buffered = (state.buffered).saturating_sub(self.bytes.load(Ordering::Relaxed));
        if let Some(n) = state.consumers.get_mut(&self.consumer) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                state.consumers.remove(&self.consumer);
            }
        }
    }
}

#[cfg(test)]
#[path = "admission.test.rs"]
mod tests;

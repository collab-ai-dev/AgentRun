//! Provider choice: which peer a read asks.
//!
//! A read draws two distinct candidates from a splitmix64 sequence of its own and takes the one of
//! lower cost, the first on a tie. A provider's cost is
//! `(1 + active_bytes / 64 KiB) × max(latency_µs, 1,000) / weight`, where `active_bytes` are this
//! node's bytes in flight to it and `latency_µs` an average updated as `old − old / 8 + new / 8`
//! (unknown latency starts neutral at 1 ms). A failed read cools the provider down for 1 s,
//! doubling to 30 s; reads that fail together count once. One that began to answer none of 8 reads
//! in a row before another source had brought them whole is *outrun*: for as long, a guest's read asks
//! it only once the other source is silent or fails. A provider that answers busy is passed over for
//! 100 ms and counts as no failure; a busy answer to a background read passes it over for background
//! reads only. One that lacks an object is not asked for that object for 10 s and serves its others
//! meanwhile. One whose bytes of an object failed their format's check, where another source's
//! passed, is not asked for that object for 60 s, and with a second object in 10 minutes for none for
//! 10 minutes. A node has at most the reads in flight to one provider that the provider last granted it, and 8 before
//! the first answer; a read past it is answered busy by the node itself, with no round trip. A
//! background read that leads with a provider waits for its place there: 250 ms from the last read
//! the provider served, and 1 s in all.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::metrics::METRICS;
use crate::source::ProviderKey;

/// Reads in flight to a provider before its first answer.
pub const INITIAL_CONCURRENCY: u32 = 8;
/// The first cool-down after a failure.
pub const FIRST_COOLDOWN: Duration = Duration::from_secs(1);
/// The longest cool-down.
pub const MAX_COOLDOWN: Duration = Duration::from_secs(30);
/// The reads in a row that a provider did not begin to answer before another source had brought them
/// whole, after which no guest's read asks it at once.
pub const OUTRUN_AFTER: u32 = 8;
/// How long a busy provider is passed over.
pub const BUSY_PASS: Duration = Duration::from_millis(100);
/// How long a background read waits for a place at the provider it leads with while that serves no
/// read. A restore names a whole memory at once: with no wait all but the first eight of its reads
/// would go to the origin.
pub const PLACE_WAIT: Duration = Duration::from_millis(250);
/// How long it waits in all, at a provider that serves on. It holds a place of the scheduler's
/// background budget meanwhile.
pub const MAX_PLACE_WAIT: Duration = Duration::from_secs(1);
/// How long a provider that answered it lacks an object is not asked for it again: a node that
/// fills has it within seconds.
pub const LACKS_FOR: Duration = Duration::from_secs(10);
/// How long a provider whose bytes of an object were damaged is not asked for that object.
pub const DAMAGED_FOR: Duration = Duration::from_secs(60);
/// A provider that served two objects damaged within this time is passed over for as long.
pub const DISTRUSTED_FOR: Duration = Duration::from_secs(600);
/// The objects remembered that one provider lacks.
pub const LACKS_MOST: usize = 32;
/// A provider asked nothing for this long is forgotten.
pub const FORGOTTEN_AFTER: Duration = Duration::from_secs(600);
/// The neutral latency of a provider never measured.
pub const NEUTRAL_LATENCY_US: u64 = 1000;

/// A sequence of draws a read makes on its own.
#[derive(Clone, Copy, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// A sequence from `seed`.
    pub fn new(seed: u64) -> Self {
        SplitMix64 { state: seed }
    }

    /// The next draw.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A draw below `bound` (at least 1).
    pub fn below(&mut self, bound: u64) -> u64 {
        self.next_u64() % bound.max(1)
    }
}

#[derive(Debug)]
struct RecordState {
    active_bytes: u64,
    in_flight: u32,
    latency_us: Option<u64>,
    failures: u32,
    cooled_until: Option<Instant>,
    /// The reads since its last answer that another source brought whole before it answered.
    outrun: u32,
    outrun_until: Option<Instant>,
    busy_until: Option<Instant>,
    busy_background_until: Option<Instant>,
    served_at: Option<Instant>,
    granted: Option<u32>,
    /// The reads in flight a waiting background read may join: what the provider had admitted as
    /// it last answered one busy, and one more for each read served since.
    background_room: Option<u32>,
    weight: u32,
    /// What it answered it lacks, or served damaged, and until when it is not asked for it.
    lacks: VecDeque<(ObjectName, Instant)>,
    /// What it served damaged, and when it was found.
    damaged: Vec<(ObjectName, Instant)>,
    distrusted_until: Option<Instant>,
    /// When a read of it last started or ended.
    used_at: Instant,
}

impl RecordState {
    /// Until when it is passed over for what it did wrong, and not only for being busy.
    fn passed_until(&self) -> Option<Instant> {
        self.cooled_until.max(self.distrusted_until)
    }

    /// It is not asked for `object` for `long` from `now` on.
    fn pass_over(&mut self, object: ObjectName, now: Instant, long: Duration) {
        self.lacks
            .retain(|(name, until)| *name != object && now < *until);
        if self.lacks.len() >= LACKS_MOST {
            self.lacks.pop_front();
        }
        self.lacks.push_back((object, now + long));
    }
}

/// What this node knows of one provider, shared by every pool.
#[derive(Debug)]
pub struct ProviderRecord {
    key: ProviderKey,
    state: Mutex<RecordState>,
    /// Told as a read ends, which gives its place back and may change what is granted.
    ended: Notify,
}

/// One read in flight to a provider; it ends with [`ProviderRecord::finish`] or when dropped
/// (counted as neither success nor failure).
#[derive(Debug)]
pub struct InFlight {
    record: Arc<ProviderRecord>,
    bytes: u64,
    started: Instant,
    open: bool,
}

/// How a read from a provider ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderOutcome {
    /// It answered; `granted` is the reads in flight it grants this node, where it said so.
    Served { granted: Option<u32> },
    /// It answered busy, or this node held its grant spent and asked nothing.
    Busy {
        background: bool,
        granted: Option<u32>,
    },
    /// It answered that it does not hold the object. It is hinted for a manifest as soon as one
    /// of its objects is there, so this says nothing against its others.
    Lacks(ObjectName),
    /// It failed.
    Failed,
}

impl ProviderRecord {
    /// A record of `key` with `weight` headroom.
    pub fn new(key: ProviderKey, weight: u32) -> Self {
        ProviderRecord {
            key,
            state: Mutex::new(RecordState {
                active_bytes: 0,
                in_flight: 0,
                latency_us: None,
                failures: 0,
                cooled_until: None,
                outrun: 0,
                outrun_until: None,
                busy_until: None,
                busy_background_until: None,
                served_at: None,
                granted: None,
                background_room: None,
                weight: weight.max(1),
                lacks: VecDeque::new(),
                damaged: Vec::new(),
                distrusted_until: None,
                used_at: Instant::now(),
            }),
            ended: Notify::new(),
        }
    }

    /// The provider.
    pub fn key(&self) -> &ProviderKey {
        &self.key
    }

    /// Sets the provider's stated headroom.
    pub fn set_weight(&self, weight: u32) {
        self.state.lock().weight = weight.max(1);
    }

    /// The provider's cost now.
    pub fn cost(&self) -> f64 {
        let state = self.state.lock();
        let latency = state.latency_us.unwrap_or(NEUTRAL_LATENCY_US).max(1000);
        (1.0 + state.active_bytes as f64 / 65536.0) * latency as f64 / f64::from(state.weight)
    }

    /// The average latency, if measured.
    pub fn latency_us(&self) -> Option<u64> {
        self.state.lock().latency_us
    }

    /// Whether a read of the kind may ask it at `now`.
    pub fn available(&self, background: bool, now: Instant) -> bool {
        let state = self.state.lock();
        let after = |t: Option<Instant>| t.is_none_or(|t| now >= t);
        after(state.passed_until())
            && after(state.busy_until)
            && (!background || after(state.busy_background_until))
    }

    /// Whether it is not asked for `object` at `now`: it answered lately that it lacks it, or served
    /// it damaged.
    pub fn lacks(&self, object: &ObjectName, now: Instant) -> bool {
        let state = self.state.lock();
        state
            .lacks
            .iter()
            .any(|(name, until)| name == object && now < *until)
    }

    /// Whether it is passed over at `now` for a failure, and not only for being busy.
    pub fn cooled(&self, now: Instant) -> bool {
        self.state.lock().passed_until().is_some_and(|t| now < t)
    }

    /// Another source brought a read whole before this one began to answer it. A process that is
    /// stopped takes a request and never answers: no read of it fails while the other source is
    /// quick, and every read would ask it for nothing.
    pub fn outran(&self, now: Instant) {
        let mut state = self.state.lock();
        // Reads that were under way together say it once.
        if state.outrun_until.is_some_and(|until| now < until) {
            return;
        }
        state.outrun = state.outrun.saturating_add(1);
        let Some(passes) = state.outrun.checked_sub(OUTRUN_AFTER) else {
            return;
        };
        state.outrun_until = Some(now + cooldown(passes));
        drop(state);
        METRICS.peer_outrun_total.inc();
    }

    /// Whether guests' reads ask another source first at `now`.
    pub fn is_outrun(&self, now: Instant) -> bool {
        (self.state.lock().outrun_until).is_some_and(|until| now < until)
    }

    /// Its bytes of `object` failed their format's check, where those of another source passed.
    pub fn damaged(&self, object: ObjectName, now: Instant) {
        let mut state = self.state.lock();
        state.pass_over(object, now, DAMAGED_FOR);
        state.damaged.retain(|(name, at)| {
            *name != object && now.saturating_duration_since(*at) < DISTRUSTED_FOR
        });
        state.damaged.push((object, now));
        let is_distrusted = state.damaged.len() > 1;
        if is_distrusted {
            state.distrusted_until = Some(now + DISTRUSTED_FOR);
        }
        drop(state);
        tracing::warn!(%object, provider = %self.key.instance, is_distrusted, "a peer served damaged bytes");
        self.ended.notify_waiters();
    }

    /// Starts a background read of `bytes` as soon as a place is free and the provider is not
    /// passed over as busy. `None` where the provider served nothing for [`PLACE_WAIT`], where
    /// the read waited [`MAX_PLACE_WAIT`] or until `end`, or where the provider failed.
    pub async fn start_waiting(self: &Arc<Self>, bytes: u64, end: Instant) -> Option<InFlight> {
        let asked = Instant::now();
        let end = end.min(asked + MAX_PLACE_WAIT);
        loop {
            let ended = self.ended.notified();
            tokio::pin!(ended);
            // From here on an end is not missed, also one before the wait below.
            ended.as_mut().enable();
            let now = Instant::now();
            let (passed_over, room, served_at) = {
                let state = self.state.lock();
                if state.passed_until().is_some_and(|t| now < t) {
                    return None;
                }
                (
                    state.busy_until.max(state.busy_background_until),
                    state.background_room.is_none_or(|n| state.in_flight < n),
                    state.served_at,
                )
            };
            let until = end.min(served_at.map_or(asked, |t| t.max(asked)) + PLACE_WAIT);
            let again = match passed_over.filter(|t| *t > now) {
                Some(over) => over.min(until),
                None => {
                    if room && let Some(read) = self.start(bytes, now) {
                        return Some(read);
                    }
                    until
                }
            };
            if now >= until {
                return None;
            }
            tokio::select! {
                () = ended => {}
                () = tokio::time::sleep_until(again) => {}
            }
        }
    }

    /// Starts a read of `bytes`, or answers busy locally when the reads in flight reach what the
    /// provider granted (8 before its first answer). One that grants none is asked by one read at
    /// a time: its answer says when it grants again.
    pub fn start(self: &Arc<Self>, bytes: u64, now: Instant) -> Option<InFlight> {
        let mut state = self.state.lock();
        let limit = state.granted.unwrap_or(INITIAL_CONCURRENCY).max(1);
        if state.in_flight >= limit {
            return None;
        }
        state.in_flight += 1;
        state.active_bytes += bytes;
        state.used_at = now;
        Some(InFlight {
            record: Arc::clone(self),
            bytes,
            started: now,
            open: true,
        })
    }

    /// The provider answered: what failed before is held against it no more.
    fn answers_again(&self, state: &mut RecordState) {
        if state.cooled_until.take().is_some() {
            tracing::info!(
                peer = ?self.key,
                failures = state.failures,
                "a peer that was left out of reads answers again"
            );
        }
        state.failures = 0;
        state.outrun = 0;
        state.outrun_until = None;
    }

    /// Ends a read.
    pub fn finish(&self, mut read: InFlight, outcome: ProviderOutcome, now: Instant) {
        read.open = false;
        let mut state = self.state.lock();
        state.in_flight = state.in_flight.saturating_sub(1);
        state.active_bytes = state.active_bytes.saturating_sub(read.bytes);
        state.used_at = now;
        match outcome {
            ProviderOutcome::Lacks(object) => {
                self.answers_again(&mut state);
                state.pass_over(object, now, LACKS_FOR);
            }
            ProviderOutcome::Served { granted } => {
                let sample = u64::try_from(now.saturating_duration_since(read.started).as_micros())
                    .unwrap_or(u64::MAX);
                state.latency_us = Some(match state.latency_us {
                    None => sample,
                    Some(old) => old - old / 8 + sample / 8,
                });
                self.answers_again(&mut state);
                state.served_at = Some(now);
                state.granted = granted.or(state.granted);
                let most = state.granted.unwrap_or(INITIAL_CONCURRENCY);
                state.background_room =
                    (state.background_room.map(|n| n + 1)).filter(|n| *n < most);
            }
            ProviderOutcome::Busy {
                background,
                granted,
            } => {
                state.granted = granted.or(state.granted);
                if background {
                    state.busy_background_until = Some(now + BUSY_PASS);
                    state.background_room = Some(state.in_flight.max(1));
                } else {
                    state.busy_until = Some(now + BUSY_PASS);
                }
            }
            ProviderOutcome::Failed => {
                // A read that was under way as the cooldown began says nothing more: what fails
                // together counts once.
                if state.cooled_until.is_none_or(|until| until <= now) {
                    let cooldown = cooldown(state.failures);
                    state.failures = state.failures.saturating_add(1);
                    METRICS.peer_cooldowns_total.inc();
                    tracing::info!(
                        peer = ?self.key,
                        failures = state.failures,
                        cooldown_ms = u64::try_from(cooldown.as_millis()).unwrap_or(u64::MAX),
                        "a peer is left out of reads: its requests fail"
                    );
                    state.cooled_until = Some(now + cooldown);
                }
            }
        }
        drop(state);
        self.ended.notify_waiters();
    }
}

/// The cooldown after `before` others with no answer between them.
fn cooldown(before: u32) -> Duration {
    FIRST_COOLDOWN
        .saturating_mul(1u32 << before.min(16))
        .min(MAX_COOLDOWN)
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if self.open {
            let mut state = self.record.state.lock();
            state.in_flight = state.in_flight.saturating_sub(1);
            state.active_bytes = state.active_bytes.saturating_sub(self.bytes);
            drop(state);
            self.record.ended.notify_waiters();
        }
    }
}

/// One record per provider, shared by every pool of a process.
#[derive(Default)]
pub struct Providers {
    records: Mutex<AHashMap<ProviderKey, Arc<ProviderRecord>>>,
}

impl fmt::Debug for Providers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Providers")
            .field("records", &self.records.lock().len())
            .finish()
    }
}

impl Providers {
    /// No records yet.
    pub fn new() -> Self {
        Providers::default()
    }

    /// Forgets the providers that no read holds and none asked for [`FORGOTTEN_AFTER`].
    pub fn expire(&self, now: Instant) {
        self.records.lock().retain(|_, record| {
            Arc::strong_count(record) > 1 || {
                let used_at = record.state.lock().used_at;
                now.saturating_duration_since(used_at) < FORGOTTEN_AFTER
            }
        });
    }

    /// The record of `key`, whose headroom is `weight` as of now: each hint states it anew.
    pub fn record(&self, key: &ProviderKey, weight: u32) -> Arc<ProviderRecord> {
        let mut records = self.records.lock();
        if let Some(record) = records.get(key) {
            record.set_weight(weight);
            return Arc::clone(record);
        }
        let record = Arc::new(ProviderRecord::new(key.clone(), weight));
        records.insert(key.clone(), Arc::clone(&record));
        record
    }
}

/// A read's choice among its hints.
#[derive(Debug)]
pub struct ProviderChoice {
    rng: SplitMix64,
}

impl ProviderChoice {
    /// A choice drawing from `seed`.
    pub fn new(seed: u64) -> Self {
        ProviderChoice {
            rng: SplitMix64::new(seed),
        }
    }

    /// The index of the provider to ask among `candidates`, or `None` when none is available.
    pub fn choose(
        &mut self,
        candidates: &[Arc<ProviderRecord>],
        background: bool,
        now: Instant,
    ) -> Option<usize> {
        let available: Vec<usize> = (0..candidates.len())
            .filter(|&i| candidates[i].available(background, now))
            .collect();
        match available.len() {
            0 => None,
            1 => Some(available[0]),
            n => {
                let n = n as u64;
                let a = self.rng.below(n) as usize;
                let mut b = self.rng.below(n - 1) as usize;
                if b >= a {
                    b += 1;
                }
                // The first drawn wins a tie.
                let (first, second) = (available[a], available[b]);
                if candidates[second].cost() < candidates[first].cost() {
                    Some(second)
                } else {
                    Some(first)
                }
            }
        }
    }

    /// Every available candidate in the order the choice would ask them.
    pub fn order(
        &mut self,
        candidates: &[Arc<ProviderRecord>],
        background: bool,
        now: Instant,
    ) -> Vec<usize> {
        let mut left: Vec<(usize, Arc<ProviderRecord>)> =
            candidates.iter().cloned().enumerate().collect();
        let mut out = Vec::with_capacity(left.len());
        loop {
            let records: Vec<Arc<ProviderRecord>> =
                left.iter().map(|(_, r)| Arc::clone(r)).collect();
            let Some(pick) = self.choose(&records, background, now) else {
                return out;
            };
            out.push(left.remove(pick).0);
        }
    }
}

#[cfg(test)]
#[path = "provider.test.rs"]
mod tests;

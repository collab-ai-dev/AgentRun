//! The slot stock: ready slots kept for creates, the refill workers' choice of what to build,
//! recycle or destroy next, the build allowance that backs off a slow kernel, and the paced
//! destruction of every slot the stock does not keep.
//!
//! Everything here decides; the refill workers carry the decisions out and report back.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use snafu::ensure;

use crate::error::{InvalidSettingSnafu, Result};

/// How long a start keeps refills to one build after it ends.
pub const START_QUIET: Duration = Duration::from_millis(100);

/// The longest the stock makes way for starts that follow each other: a busy node has one
/// nearly always, and what waits for a quiet moment would wait without end.
pub const YIELD_MOST: Duration = Duration::from_secs(5);

/// How long a stock with no take keeps a raised target, and the ready slots past its low
/// watermark.
pub const TARGET_RELAX: Duration = Duration::from_secs(300);

/// How long a released slot may wait for its retirement and its VMM's exit.
pub const RELEASE_READY: Duration = Duration::from_secs(5);

/// The pace of destruction.
pub const DESTROY_PACE: Duration = Duration::from_millis(100);

/// Past this many waiting, destruction ignores the starts and the pace.
pub const DESTROY_URGENT: usize = 256;

/// A build is slow only above this, and above four times the fast baseline.
pub const SLOW_BUILD: Duration = Duration::from_millis(20);

/// The settings of the stock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StockSettings {
    /// Slots the refill builds up to; a create that finds none ready raises that target.
    pub low_watermark: usize,
    /// Slots the stock keeps, and the most its target grows to.
    pub high_watermark: usize,
    /// Refill workers: build, recycle and destroy; 1 to 256.
    pub refill_workers: usize,
    /// Creates that may build their own slot at once.
    pub inline_builds: usize,
}

impl Default for StockSettings {
    fn default() -> Self {
        StockSettings {
            low_watermark: 1_024,
            high_watermark: 2_048,
            refill_workers: 8,
            inline_builds: 8,
        }
    }
}

impl StockSettings {
    /// Checks the settings.
    pub fn check(&self) -> Result<()> {
        ensure!(
            self.low_watermark <= self.high_watermark,
            InvalidSettingSnafu {
                reason: "the slot stock's low watermark is above its high watermark"
            }
        );
        ensure!(
            (1..=256).contains(&self.refill_workers),
            InvalidSettingSnafu {
                reason: "the slot stock's refill workers are 1 to 256"
            }
        );
        Ok(())
    }

    /// The urgent floor: a sixteenth of the low watermark, 1 to 64.
    pub fn urgent_floor(&self) -> usize {
        (self.low_watermark / 16).clamp(1, 64)
    }
}

/// What a refill worker does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Work<T> {
    /// Build one slot, then report [`SlotStock::built`] or [`SlotStock::build_failed`].
    Build,
    /// Recycle this released slot into the stock, then report [`SlotStock::recycled`] or
    /// [`SlotStock::recycle_failed`].
    Recycle(T),
    /// Destroy this slot: its generation retires.
    Destroy(T),
    /// Nothing now; ask again after at most this long.
    Wait(Duration),
}

#[derive(Debug)]
struct Released<T> {
    slot: T,
    at: Instant,
    retired: bool,
    exited: bool,
    key: u64,
}

/// A released slot's ticket: the key its retirement and its VMM's exit are reported under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReleaseTicket(u64);

/// The starts of VMs that run now, each from its begin to its end: what the stock makes way
/// for. Counted beside the stock, so a start takes no lock of it.
#[derive(Debug, Default)]
pub struct RunningStarts {
    running: AtomicUsize,
    begun: AtomicU64,
}

impl RunningStarts {
    /// A start began.
    pub fn began(&self) {
        self.running.fetch_add(1, Ordering::Relaxed);
        self.begun.fetch_add(1, Ordering::Relaxed);
    }

    /// A start ended, however it did.
    pub fn ended(&self) {
        let less = |running: usize| running.checked_sub(1);
        let _ = self
            .running
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, less);
    }

    /// Starts that run now.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::Relaxed)
    }
}

/// The slot stock of a node.
#[derive(Debug)]
pub struct SlotStock<T> {
    settings: StockSettings,
    /// Slots the refill builds up to; the stock keeps more that come back.
    target: usize,
    ready: VecDeque<T>,
    building: usize,
    inline_running: usize,
    allowance: usize,
    held_until: Option<Instant>,
    baseline: Option<Duration>,
    starts: Arc<RunningStarts>,
    /// The starts begun by the last look.
    starts_seen: u64,
    /// The last look that found a start running, or one begun since the look before.
    last_start: Option<Instant>,
    /// Since when starts follow each other with no quiet time between them.
    busy_since: Option<Instant>,
    /// The last demand: a take, or the first step of a worker, which begins the first quiet spell.
    moved: Option<Instant>,
    released: VecDeque<Released<T>>,
    next_ticket: u64,
    doomed: VecDeque<T>,
    last_destroy: Option<Instant>,
}

impl<T> SlotStock<T> {
    /// An empty stock.
    pub fn new(settings: StockSettings) -> Result<Self> {
        settings.check()?;
        Ok(SlotStock {
            settings,
            target: settings.low_watermark,
            ready: VecDeque::new(),
            building: 0,
            inline_running: 0,
            allowance: settings.refill_workers,
            held_until: None,
            baseline: None,
            starts: Arc::default(),
            starts_seen: 0,
            last_start: None,
            busy_since: None,
            moved: None,
            released: VecDeque::new(),
            next_ticket: 0,
            doomed: VecDeque::new(),
            last_destroy: None,
        })
    }

    /// The target.
    pub fn target(&self) -> usize {
        self.target
    }

    /// Ready slots.
    pub fn ready(&self) -> usize {
        self.ready.len()
    }

    /// Builds running.
    pub fn building(&self) -> usize {
        self.building
    }

    /// The builds allowed at once now.
    pub fn allowance(&self) -> usize {
        self.allowance
    }

    /// Released slots waiting to be ready.
    pub fn released(&self) -> usize {
        self.released.len()
    }

    /// Slots waiting to be destroyed.
    pub fn doomed(&self) -> usize {
        self.doomed.len()
    }

    /// The starts the stock makes way for.
    pub fn starts(&self) -> Arc<RunningStarts> {
        Arc::clone(&self.starts)
    }

    /// Looks at the starts: one that began and ended since the last look counts as well.
    fn look(&mut self, now: Instant) {
        let begun = self.starts.begun.load(Ordering::Relaxed);
        if self.starts.running() > 0 || begun != self.starts_seen {
            self.starts_seen = begun;
            self.last_start = Some(now);
            self.busy_since.get_or_insert(now);
        } else if self
            .last_start
            .is_none_or(|at| now.saturating_duration_since(at) >= START_QUIET)
        {
            self.busy_since = None;
        }
    }

    /// How long the stock still makes way for starts: until [`START_QUIET`] after the last, and
    /// [`YIELD_MOST`] at most.
    fn yields(&self, now: Instant) -> Option<Duration> {
        let left = |since: Instant, most: Duration| {
            most.saturating_sub(now.saturating_duration_since(since))
        };
        let wait = left(self.last_start?, START_QUIET).min(left(self.busy_since?, YIELD_MOST));
        (!wait.is_zero()).then_some(wait)
    }

    /// A create takes a ready slot, oldest first. Finding none raises the target by one, up to
    /// the high watermark; the create then waits for a refill or an inline permit.
    pub fn take(&mut self, now: Instant) -> Option<T> {
        self.moved = Some(now);
        let slot = self.ready.pop_front();
        if slot.is_none() {
            self.target = (self.target + 1).min(self.settings.high_watermark);
        }
        slot
    }

    /// The process pool takes a ready slot, oldest first, for a pooled VMM process born holding
    /// its TAP queue. It moves no target: the refill builds the target again, the pooled jails
    /// sitting beside the stock.
    pub fn take_for_pool(&mut self) -> Option<T> {
        self.ready.pop_front()
    }

    /// A start took a pooled process with the slot it held: demand as any take's, though the
    /// stock gave the slot out before.
    pub fn taken_with_process(&mut self, now: Instant) {
        self.moved = Some(now);
    }

    /// A slot a pooled process gave back unused (no run took it, no guest used it): ready again
    /// as it was, up to the high watermark; past it the slot is queued for destruction. Answers
    /// whether it was kept. It is no demand.
    pub fn returned_unused(&mut self, slot: T) -> bool {
        self.adopt(slot)
    }

    /// Adds a slot adopted at a restart, up to the high watermark; past it the slot is queued for
    /// destruction. Answers whether it was kept.
    pub fn adopt(&mut self, slot: T) -> bool {
        if self.ready.len() < self.settings.high_watermark {
            self.ready.push_back(slot);
            true
        } else {
            self.doomed.push_back(slot);
            false
        }
    }

    /// Takes a permit for a create to build its own slot; `false` while all are in use.
    pub fn inline_permit(&mut self) -> bool {
        if self.inline_running < self.settings.inline_builds {
            self.inline_running += 1;
            true
        } else {
            false
        }
    }

    /// Returns an inline permit.
    pub fn inline_done(&mut self) {
        self.inline_running = self.inline_running.saturating_sub(1);
    }

    /// Releases a slot a sandbox held: it becomes ready once its retirement is confirmed and
    /// its VMM has exited.
    pub fn release(&mut self, slot: T, now: Instant) -> ReleaseTicket {
        self.next_ticket += 1;
        let key = self.next_ticket;
        self.released.push_back(Released {
            slot,
            at: now,
            retired: false,
            exited: false,
            key,
        });
        ReleaseTicket(key)
    }

    /// The egress worker said the slot's admission is retired.
    pub fn retired(&mut self, ticket: ReleaseTicket) {
        if let Some(entry) = self.released.iter_mut().find(|entry| entry.key == ticket.0) {
            entry.retired = true;
        }
    }

    /// The slot's VMM exited.
    pub fn exited(&mut self, ticket: ReleaseTicket) {
        if let Some(entry) = self.released.iter_mut().find(|entry| entry.key == ticket.0) {
            entry.exited = true;
        }
    }

    /// Queues a slot for paced destruction.
    pub fn doom(&mut self, slot: T) {
        self.doomed.push_back(slot);
    }

    /// What a refill worker does next.
    pub fn next_work(&mut self, now: Instant) -> Work<T> {
        self.look(now);
        self.relax(now);
        // Released slots: destroy the late, and the oldest past the waiting bound.
        let waiting_bound = self.settings.high_watermark.max(64);
        if self.released.len() > waiting_bound
            && let Some(entry) = self.released.pop_front()
        {
            return Work::Destroy(entry.slot);
        }
        if let Some(index) = self.released.iter().position(|entry| {
            now.saturating_duration_since(entry.at) >= RELEASE_READY
                && !(entry.retired && entry.exited)
        }) && let Some(entry) = self.released.remove(index)
        {
            return Work::Destroy(entry.slot);
        }
        if let Some(index) = self
            .released
            .iter()
            .position(|entry| entry.retired && entry.exited)
            && let Some(entry) = self.released.remove(index)
        {
            return if self.ready.len() + self.building < self.settings.high_watermark {
                self.building += 1;
                Work::Recycle(entry.slot)
            } else {
                Work::Destroy(entry.slot)
            };
        }
        // Builds, within the allowance and yielding to starts.
        let stocked = self.ready.len() + self.building;
        if stocked < self.target {
            let urgent = self.ready.len() < self.settings.urgent_floor();
            let held = self.held_until.is_some_and(|until| now < until) && !urgent;
            let limit = if self.yields(now).is_some() && !urgent {
                1
            } else {
                self.allowance
            };
            if !held && self.building < limit {
                self.building += 1;
                return Work::Build;
            }
        }
        // Paced destruction.
        if let Some(wait) = self.destroy_wait(now) {
            return Work::Wait(wait.min(DESTROY_PACE));
        }
        if let Some(slot) = self.doomed.pop_front() {
            self.last_destroy = Some(now);
            return Work::Destroy(slot);
        }
        Work::Wait(self.idle_wait(now))
    }

    /// Whether something of the stock's kind that no slot accounts for may be destroyed now, at
    /// the pace of the slots queued for destruction and after them; a yes counts as one.
    pub fn may_destroy(&mut self, now: Instant) -> bool {
        self.look(now);
        let due = self.doomed.is_empty() && self.pace_wait(now).is_none();
        if due {
            self.last_destroy = Some(now);
        }
        due
    }

    fn destroy_wait(&self, now: Instant) -> Option<Duration> {
        if self.doomed.is_empty() || self.doomed.len() > DESTROY_URGENT {
            return None;
        }
        self.pace_wait(now)
    }

    fn pace_wait(&self, now: Instant) -> Option<Duration> {
        let after_start = self.yields(now).unwrap_or_default();
        let after_destroy = self
            .last_destroy
            .map(|at| DESTROY_PACE.saturating_sub(now.saturating_duration_since(at)))
            .unwrap_or_default();
        let wait = after_start.max(after_destroy);
        (!wait.is_zero()).then_some(wait)
    }

    fn idle_wait(&self, now: Instant) -> Duration {
        let mut wait = DESTROY_PACE;
        if let Some(until) = self.held_until
            && until > now
        {
            wait = wait.min(until - now);
        }
        if let Some(oldest) = self.released.front() {
            wait = wait.min(RELEASE_READY.saturating_sub(now.saturating_duration_since(oldest.at)));
        }
        wait.max(Duration::from_millis(1))
    }

    /// After no take for [`TARGET_RELAX`], the target returns to the low watermark and ready
    /// slots past it are destroyed, oldest first. Until then what came back stays, up to the
    /// high watermark: the next create needs it.
    fn relax(&mut self, now: Instant) {
        let moved = *self.moved.get_or_insert(now);
        if now.saturating_duration_since(moved) < TARGET_RELAX {
            return;
        }
        self.target = self.settings.low_watermark;
        while self.ready.len() > self.target {
            match self.ready.pop_front() {
                Some(slot) => self.doomed.push_back(slot),
                None => break,
            }
        }
    }

    /// A build finished in `took`: the slot is stocked, and the allowance adapts. A build is
    /// slow only above 20 ms and four times the fast baseline; a slow build halves the allowance
    /// to half the builds running (at least 1) and holds new builds back for its lateness; every
    /// other build raises the allowance by one.
    pub fn built(&mut self, slot: T, took: Duration, now: Instant) {
        self.building = self.building.saturating_sub(1);
        self.ready.push_back(slot);
        self.observe(took, now);
    }

    /// A build failed.
    pub fn build_failed(&mut self) {
        self.building = self.building.saturating_sub(1);
    }

    /// A recycle stocked the slot again.
    pub fn recycled(&mut self, slot: T) {
        self.building = self.building.saturating_sub(1);
        self.ready.push_back(slot);
    }

    /// A recycle failed: the caller destroys the slot, and both its generations retire.
    pub fn recycle_failed(&mut self) {
        self.building = self.building.saturating_sub(1);
    }

    fn observe(&mut self, took: Duration, now: Instant) {
        let baseline = *self.baseline.get_or_insert(took);
        let threshold = SLOW_BUILD.max(baseline.saturating_mul(4));
        if took > threshold {
            // Those running, the slow build among them.
            let running = self.building + 1;
            self.allowance = (running / 2).max(1);
            let lateness = took - threshold;
            self.held_until = Some(now + lateness);
        } else {
            self.allowance = (self.allowance + 1).min(self.settings.refill_workers);
        }
        self.baseline = Some(if took < baseline {
            took
        } else {
            baseline + (took - baseline) / 64
        });
    }
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;

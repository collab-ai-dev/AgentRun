//! The memory read advice of a burst of restores, and the driver's metrics.
//!
//! A restore that maps its memory from local files is advised `random` before `vm.restore` while
//! at least `burst_restores_at` restores of this driver are unanswered, itself included: the guest
//! then reads a page at a time instead of around each fault. Each such VMM is told `normal` 30 s
//! after its guest answered, one VMM every 10 ms in answer order. A VMM that cannot be told keeps
//! `random` for its life and is counted. A threshold of 0 turns the advice off; a memory a device
//! serves takes none, nor does a layered memory with a device under it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use agentrun_identity::BackendId;
use agentrun_metrics::{Collection, Counter, LabelSet};
use parking_lot::Mutex;

use crate::api::ApiClient;

/// How long after its guest answered a VMM keeps `random`.
pub const NORMAL_AFTER: Duration = Duration::from_secs(30);
/// The pace of the `normal` advice: one VMM per interval.
pub const NORMAL_PACE: Duration = Duration::from_millis(10);

/// How a restore read until its guest answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "advice")]
pub enum AdviceLabel {
    Random,
    Normal,
}

/// The driver's metrics; the node registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct ChMetrics {
    /// How each restore read until its guest answered.
    vmm_restore_reads_total: Counter<AdviceLabel, { AdviceLabel::CARDINALITY }>,
    /// VMMs that could not be told `normal` and read a page at a time for life.
    vmm_read_advice_failures_total: Counter,
}

impl std::fmt::Debug for ChMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChMetrics")
            .field(
                "vmm_read_advice_failures_total",
                &self.vmm_read_advice_failures_total.value(),
            )
            .finish_non_exhaustive()
    }
}

impl ChMetrics {
    /// Counts a restore by how it read.
    pub fn restore_read(&self, random: bool) {
        let label = if random {
            AdviceLabel::Random
        } else {
            AdviceLabel::Normal
        };
        self.vmm_restore_reads_total.with(label).inc();
    }

    /// Counts a VMM that kept `random` for its life.
    pub fn advice_failed(&self) {
        self.vmm_read_advice_failures_total.inc();
    }

    /// The VMMs that kept `random` for life since the process started.
    pub fn advice_failures(&self) -> u64 {
        self.vmm_read_advice_failures_total.value()
    }

    /// The restores that read as `label` says since the process started.
    pub fn restore_reads(&self, label: AdviceLabel) -> u64 {
        self.vmm_restore_reads_total.get(label)
    }
}

/// The metrics of this process's Cloud Hypervisor driver.
pub static METRICS: ChMetrics = ChMetrics::new();

/// One VMM waiting to be told `normal`.
#[derive(Debug)]
pub struct PendingNormal {
    pub backend_id: BackendId,
    pub api: ApiClient,
    pub due: Instant,
}

/// The burst's count and the queue of VMMs to tell `normal`.
#[derive(Debug)]
pub struct ReadAdvice {
    threshold: u32,
    unanswered: AtomicU32,
    queue: Mutex<VecDeque<PendingNormal>>,
    last_sent: Mutex<Option<Instant>>,
}

/// A restore counted among the unanswered until it is dropped.
#[derive(Debug)]
pub struct BurstSlot<'a> {
    advice: &'a ReadAdvice,
    random: bool,
}

impl BurstSlot<'_> {
    /// Whether this restore is advised `random`.
    pub fn random(&self) -> bool {
        self.random
    }
}

impl Drop for BurstSlot<'_> {
    fn drop(&mut self) {
        self.advice.unanswered.fetch_sub(1, Ordering::AcqRel);
    }
}

impl ReadAdvice {
    /// The advice of a driver whose threshold is `burst_restores_at`.
    pub fn new(threshold: u32) -> Self {
        ReadAdvice {
            threshold,
            unanswered: AtomicU32::new(0),
            queue: Mutex::new(VecDeque::new()),
            last_sent: Mutex::new(None),
        }
    }

    /// Counts a restore until its answer; it is advised `random` where it maps local files and
    /// at least the threshold of restores are unanswered, itself included.
    pub fn begin(&self, local_files: bool) -> BurstSlot<'_> {
        let unanswered = self.unanswered.fetch_add(1, Ordering::AcqRel) + 1;
        BurstSlot {
            advice: self,
            random: local_files && self.threshold > 0 && unanswered >= self.threshold,
        }
    }

    /// The restores unanswered now.
    pub fn unanswered(&self) -> u32 {
        self.unanswered.load(Ordering::Acquire)
    }

    /// A VMM advised `random` whose guest answered at `now`: it is told `normal` 30 s later.
    pub fn answered(&self, backend_id: BackendId, api: ApiClient, now: Instant) {
        self.queue.lock().push_back(PendingNormal {
            backend_id,
            api,
            due: now + NORMAL_AFTER,
        });
    }

    /// A VMM that ended before it was told: it leaves the queue.
    pub fn forget(&self, backend_id: BackendId) {
        self.queue
            .lock()
            .retain(|pending| pending.backend_id != backend_id);
    }

    /// The next VMM to tell `normal` now, in answer order, at most one per 10 ms.
    pub fn next_due(&self, now: Instant) -> Option<PendingNormal> {
        let mut last = self.last_sent.lock();
        if last.is_some_and(|last| now.saturating_duration_since(last) < NORMAL_PACE) {
            return None;
        }
        let mut queue = self.queue.lock();
        if queue.front().is_some_and(|pending| pending.due <= now) {
            *last = Some(now);
            return queue.pop_front();
        }
        None
    }

    /// When the next VMM is due, where one waits.
    pub fn next_at(&self) -> Option<Instant> {
        self.queue.lock().front().map(|pending| pending.due)
    }

    /// The VMMs waiting.
    pub fn waiting(&self) -> usize {
        self.queue.lock().len()
    }
}

#[cfg(test)]
#[path = "advice.test.rs"]
mod tests;

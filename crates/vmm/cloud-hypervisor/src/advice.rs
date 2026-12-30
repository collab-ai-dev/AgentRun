//! The memory read advice of a burst of restores, and the driver's metrics.
//!
//! A restore that maps its memory from local files is advised `random` before `vm.restore` while
//! at least `burst_restores_at` restores of this driver are unanswered, itself included: the guest
//! then reads a page at a time instead of around each fault. Each such VMM is told `normal` once
//! its guest answered and the burst is over ([`NormalAdvice`]). A VMM that cannot be told keeps
//! `random` for its life and is counted. A threshold of 0 turns the advice off; a memory a device
//! serves takes none, nor does a layered memory with a device under it. A restore is unanswered
//! until its guest answers or its VM ends.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use agentrun_metrics::{Collection, Counter, LabelSet};
use agentrun_vmm_driver::advice::NormalAdvice;

use crate::api::model::{MemoryReadAdviceBody, ReadAdvice as Advice};
use crate::api::{ApiClient, endpoint};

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

/// The burst's count and the VMMs still to be told `normal`.
#[derive(Debug)]
pub struct ReadAdvice {
    threshold: u32,
    unanswered: Arc<AtomicU32>,
    normal: Arc<NormalAdvice<ApiClient>>,
}

/// A restore counted among the unanswered until it is dropped: its VM keeps it until the guest
/// answers, whose first faults are what the burst is counted for, or until the VM ends.
#[derive(Debug)]
pub struct BurstSlot {
    unanswered: Arc<AtomicU32>,
    random: bool,
}

impl BurstSlot {
    /// Whether this restore is advised `random`.
    pub fn random(&self) -> bool {
        self.random
    }
}

impl Drop for BurstSlot {
    fn drop(&mut self) {
        self.unanswered.fetch_sub(1, Ordering::AcqRel);
    }
}

impl ReadAdvice {
    /// The advice of a driver whose threshold is `burst_restores_at`; a VMM has `bound` to take
    /// it.
    pub fn new(threshold: u32, bound: Duration) -> Self {
        let unanswered: Arc<AtomicU32> = Arc::default();
        let count = Arc::clone(&unanswered);
        ReadAdvice {
            threshold,
            unanswered,
            normal: NormalAdvice::new(
                "ch-read-advice",
                Box::new(move || threshold > 0 && count.load(Ordering::Acquire) >= threshold),
                Box::new(move |backend_id, api: &ApiClient| {
                    let body = MemoryReadAdviceBody {
                        advice: Advice::Normal,
                    };
                    let deadline = Instant::now() + bound;
                    let told = api.put(endpoint::MEMORY_READ_ADVICE, &body, &[], deadline);
                    if let Err(error) = &told {
                        tracing::debug!(%backend_id, %error, "a VMM was not told to read normally");
                    }
                    told.is_ok()
                }),
                Box::new(|| METRICS.advice_failed()),
            ),
        }
    }

    /// Counts a restore until its answer; it is advised `random` where it maps local files and
    /// at least the threshold of restores are unanswered, itself included.
    pub fn begin(&self, local_files: bool) -> BurstSlot {
        let unanswered = self.unanswered.fetch_add(1, Ordering::AcqRel) + 1;
        BurstSlot {
            unanswered: Arc::clone(&self.unanswered),
            random: local_files && self.threshold > 0 && unanswered >= self.threshold,
        }
    }

    /// The restores unanswered now.
    pub fn unanswered(&self) -> u32 {
        self.unanswered.load(Ordering::Acquire)
    }

    /// The VMMs advised `random` that are still to be told `normal`.
    pub fn normal(&self) -> &Arc<NormalAdvice<ApiClient>> {
        &self.normal
    }
}

#[cfg(test)]
#[path = "advice.test.rs"]
mod tests;

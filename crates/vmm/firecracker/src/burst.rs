//! The count of a burst's restores and the driver's advice metrics.
//!
//! A restore is counted among the unanswered **from its start, itself included**: its count is
//! taken before its advice is decided, kept once the restore stands, and given back where it
//! fails. It is advised `random` (the guest reads a page at a time rather than around each
//! fault) only where the driver's own count reaches `burst_restores_at` **and** every block
//! device its memory maps is crowded ([`agentrun_vmm_driver::device_burst`]).

use std::sync::atomic::{AtomicU32, Ordering};

use agentrun_metrics::{Collection, Counter, LabelSet};

/// Counts a restore among the unanswered from its start. Begun before the advice is decided,
/// kept once the restore stands, given back where it fails.
#[derive(Debug)]
pub struct Counted<'a> {
    count: &'a AtomicU32,
    restores: u32,
    kept: bool,
}

impl<'a> Counted<'a> {
    /// Counts one more unanswered restore on `count`.
    pub fn begin(count: &'a AtomicU32) -> Self {
        let restores = count.fetch_add(1, Ordering::AcqRel).saturating_add(1);
        Counted {
            count,
            restores,
            kept: false,
        }
    }

    /// The unanswered restores when this one began, itself included.
    pub fn restores(&self) -> u32 {
        self.restores
    }

    /// The restore stands: its count stays until its guest answers or its VM ends.
    pub fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        if !self.kept {
            self.count.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// How a restore read until its guest answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "advice")]
pub enum AdviceLabel {
    Random,
    Normal,
}

/// The driver's advice metrics; the node registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct AdviceMetrics {
    /// How each restore read until its guest answered.
    vmm_restore_reads_total: Counter<AdviceLabel, { AdviceLabel::CARDINALITY }>,
    /// VMMs that could not be told `normal` and read a page at a time for life.
    vmm_read_advice_failures_total: Counter,
}

impl std::fmt::Debug for AdviceMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdviceMetrics")
            .field(
                "vmm_read_advice_failures_total",
                &self.vmm_read_advice_failures_total.value(),
            )
            .finish_non_exhaustive()
    }
}

impl AdviceMetrics {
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

    /// The restores that read as `label` says since the process started.
    pub fn restore_reads(&self, label: AdviceLabel) -> u64 {
        self.vmm_restore_reads_total.get(label)
    }

    /// The VMMs that kept `random` for life since the process started.
    pub fn advice_failures(&self) -> u64 {
        self.vmm_read_advice_failures_total.value()
    }
}

/// The advice metrics of this process's Firecracker driver.
pub static METRICS: AdviceMetrics = AdviceMetrics::new();

#[cfg(test)]
#[path = "burst.test.rs"]
mod tests;

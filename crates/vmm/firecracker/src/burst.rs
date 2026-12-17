//! The read advice of a burst of restores, counted by device, and the driver's advice metrics.
//!
//! A restore is counted among the unanswered **from its start, itself included**: its count is
//! taken before its advice is decided, kept once the restore stands, and given back where it
//! fails. It is advised `random` (the guest reads a page at a time rather than around each
//! fault) only where the driver's own count reaches `burst_restores_at` **and** every block
//! device its memory maps has at least [`DEVICE_BURST_RESTORES`] unanswered restores mapping it,
//! itself included; elsewhere the device's own read-ahead serves the faults. Every block device a
//! memory maps is counted, by its **number**: its base where the base is one, and each layer
//! that is one. Each VM maps a device through a node of its own, so the number, not the path,
//! says that two VMs map the same device. A memory of local files is held back by no device.

use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use agentrun_metrics::{Collection, Counter, LabelSet};
use parking_lot::Mutex;

/// The unanswered restores mapping each of a memory's devices before it reads a page at a time.
pub const DEVICE_BURST_RESTORES: u32 = 64;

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

/// The unanswered restores mapping each memory device, by device number.
#[derive(Debug, Default)]
pub struct DeviceBursts {
    mapping: Mutex<ahash::AHashMap<u64, u32>>,
}

impl DeviceBursts {
    /// No device mapped.
    pub fn new() -> Self {
        DeviceBursts::default()
    }

    /// Counts a restore that maps `devices` among each one's unanswered, from its start.
    pub fn begin(&self, devices: &[u64]) -> DeviceSlot<'_> {
        let mut mapping = self.mapping.lock();
        let mut least = u32::MAX;
        for device in devices {
            let count = mapping.entry(*device).or_default();
            *count = count.saturating_add(1);
            least = least.min(*count);
        }
        DeviceSlot {
            bursts: self,
            devices: devices.to_vec(),
            least,
            kept: false,
        }
    }

    /// A restore that mapped `devices` was answered, or its VM ended.
    pub fn end(&self, devices: &[u64]) {
        let mut mapping = self.mapping.lock();
        for device in devices {
            if let Some(count) = mapping.get_mut(device) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    mapping.remove(device);
                }
            }
        }
    }

    /// The unanswered restores mapping `device` now.
    pub fn mapping(&self, device: u64) -> u32 {
        self.mapping.lock().get(&device).copied().unwrap_or(0)
    }
}

/// A restore counted among its devices' unanswered: given back on drop unless kept.
#[derive(Debug)]
pub struct DeviceSlot<'a> {
    bursts: &'a DeviceBursts,
    devices: Vec<u64>,
    /// The fewest unanswered restores of any of its devices when it began, itself included.
    least: u32,
    kept: bool,
}

impl DeviceSlot<'_> {
    /// Whether every device of the memory has at least [`DEVICE_BURST_RESTORES`] unanswered
    /// restores mapping it, this one included: true of a memory of no device.
    pub fn crowded(&self) -> bool {
        self.devices.is_empty() || self.least >= DEVICE_BURST_RESTORES
    }

    /// The restore stands: its devices stay counted until its guest answers or its VM ends,
    /// which ends them by the numbers answered here.
    pub fn keep(mut self) -> Vec<u64> {
        self.kept = true;
        std::mem::take(&mut self.devices)
    }
}

impl Drop for DeviceSlot<'_> {
    fn drop(&mut self) {
        if !self.kept {
            self.bursts.end(&self.devices);
        }
    }
}

/// The numbers of the block devices among `paths`, each once and in order: the devices a memory
/// maps, whatever node or link names each. A path that is no block device (a local file) or does
/// not stat names none.
pub fn device_numbers<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<u64> {
    numbers_by(paths, number_of)
}

/// The number of the block device `path` names, following links; none for anything else.
fn number_of(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    meta.file_type().is_block_device().then(|| meta.rdev())
}

/// The numbers `number` gives the paths, each once and in order.
fn numbers_by<'a>(
    paths: impl IntoIterator<Item = &'a Path>,
    number: impl Fn(&Path) -> Option<u64>,
) -> Vec<u64> {
    let mut numbers: Vec<u64> = paths.into_iter().filter_map(number).collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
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

//! The unanswered restores of a driver, counted by the block devices that their memory maps.
//!
//! In a burst of restores over one device a guest reads its memory a page at a time: the device's
//! playback fills the page cache, and the guests' windows of read-ahead only queue on its lock. A
//! memory takes that advice only where **every** block device it maps has at least
//! [`DEVICE_BURST_RESTORES`] unanswered restores mapping it, itself included; elsewhere the
//! device's own read-ahead serves the faults. Every block device a memory maps is counted, by its
//! **number**: its base where the base is one, and each layer that is one. Each VM maps a device
//! through a node of its own, so the number, not the path, says that two VMs map the same device. A
//! memory of local files is held back by no device.

use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use parking_lot::Mutex;

/// The unanswered restores mapping each of a memory's devices before it reads a page at a time.
pub const DEVICE_BURST_RESTORES: u32 = 64;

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

#[cfg(test)]
#[path = "device_burst.test.rs"]
mod tests;

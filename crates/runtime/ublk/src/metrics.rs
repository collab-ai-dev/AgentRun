//! The device families the remote process exports.

use agentrun_metrics::{Collection, Counter, Gauge};

/// The devices' metrics; the remote process registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_remote_")]
pub struct UblkMetrics {
    /// Starts that took a stocked device.
    device_stock_hits_total: Counter,
    /// Starts that found no stocked device and added their own.
    device_stock_misses_total: Counter,
    /// Refill adds that failed.
    device_stock_refill_failures_total: Counter,
    /// `START_DEV`s asked again after `ENOMEM`.
    ublk_start_enomem_retries_total: Counter,
    /// The host's ublk devices at the last count.
    ublk_host_devices: Gauge,
    /// The driver's limit of devices.
    ublk_host_device_limit: Gauge,
    /// The devices this process holds.
    ublk_devices_held: Gauge,
}

impl std::fmt::Debug for UblkMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UblkMetrics")
            .field("hits", &self.device_stock_hits_total.value())
            .field("misses", &self.device_stock_misses_total.value())
            .finish()
    }
}

impl UblkMetrics {
    /// Counts a take of the stock.
    pub fn stock_take(&self, hit: bool) {
        if hit {
            self.device_stock_hits_total.inc();
        } else {
            self.device_stock_misses_total.inc();
        }
    }

    /// Counts a failed refill add.
    pub fn refill_failed(&self) {
        self.device_stock_refill_failures_total.inc();
    }

    /// Counts `START_DEV`s asked again.
    pub fn enomem_retries(&self, retries: u32) {
        self.ublk_start_enomem_retries_total.add(u64::from(retries));
    }

    /// Records the host's count and limit.
    pub fn host_room(&self, count: u32, limit: u32) {
        self.ublk_host_devices.set(i64::from(count));
        self.ublk_host_device_limit.set(i64::from(limit));
    }

    /// Records the devices this process holds.
    pub fn held(&self, devices: u32) {
        self.ublk_devices_held.set(i64::from(devices));
    }

    /// Takes that found a stocked device, since the process started.
    pub fn hits(&self) -> u64 {
        self.device_stock_hits_total.value()
    }
}

/// The metrics of this process's devices.
pub static METRICS: UblkMetrics = UblkMetrics::new();

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;

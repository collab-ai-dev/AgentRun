//! The host's room: how many ublk devices the host holds against the driver's limit.

use std::path::Path;
use std::time::Duration;

use snafu::ResultExt;

use crate::error::{IoSnafu, Result, SettingsSnafu};
use crate::mark::list_devices;

/// Where the driver's limit is read, once, at start.
pub const LIMIT_PATH: &str = "/sys/module/ublk_drv/parameters/ublks_max";
/// Where the host's devices are counted.
pub const CLASS_DIR: &str = "/sys/class/ublk-char";
/// The room is low within this many devices of the limit.
pub const LOW_MARGIN: u32 = 64;
/// The least reserve a refill leaves to starts.
pub const MIN_RESERVE: u32 = 256;
/// A refill reads the host's count at most this often.
pub const RECOUNT_EVERY: Duration = Duration::from_millis(250);
/// A driver limit below this is warned about at start.
pub const WARN_LIMIT_BELOW: u32 = 8192;

/// The host's count of ublk devices against the driver's limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostRoom {
    /// The driver's limit (`ublks_max`).
    pub limit: u32,
    /// The devices the host holds.
    pub count: u32,
}

impl HostRoom {
    /// The devices a refill leaves to starts: an eighth of the limit, at least 256.
    pub fn reserve(&self) -> u32 {
        (self.limit / 8).max(MIN_RESERVE)
    }

    /// Whether the room is low: the host holds its limit less 64 devices or more. While it is,
    /// the memory device leaves the facts placement reads.
    pub fn is_low(&self) -> bool {
        self.count.saturating_add(LOW_MARGIN) >= self.limit
    }

    /// Whether a refill may add: the host holds fewer than its limit less the reserve.
    pub fn refill_allowed(&self) -> bool {
        self.count < self.limit.saturating_sub(self.reserve())
    }

    /// Whether the host is within twice the reserve of its limit: a refill then reads the count
    /// again before each add.
    pub fn near_limit(&self) -> bool {
        self.count >= self.limit.saturating_sub(self.reserve().saturating_mul(2))
    }

    /// Whether stocks of `high_watermark` devices could take the reserve a refill leaves to
    /// starts, or the driver's limit is below 8,192: both are warned about at start.
    pub fn warnings(&self, high_watermark: u32) -> Vec<String> {
        let mut out = Vec::new();
        if high_watermark > self.limit.saturating_sub(self.reserve()) {
            out.push(format!(
                "stocks of {high_watermark} devices could take the reserve of {} the driver's limit of {} leaves to starts",
                self.reserve(),
                self.limit
            ));
        }
        if self.limit < WARN_LIMIT_BELOW {
            out.push(format!(
                "the ublk driver's limit of {} devices is below {WARN_LIMIT_BELOW}",
                self.limit
            ));
        }
        out
    }
}

/// Reads the driver's limit from `path` (the module parameter).
pub fn read_limit(path: &Path) -> Result<u32> {
    let text = std::fs::read_to_string(path).context(IoSnafu {
        op: format!("read {}", path.display()),
    })?;
    text.trim().parse().map_err(|_| {
        SettingsSnafu {
            reason: format!("{} holds `{}`, not a count", path.display(), text.trim()),
        }
        .build()
    })
}

/// Counts the host's ublk devices in `class_dir`.
pub fn count_devices(class_dir: &Path) -> Result<u32> {
    Ok(u32::try_from(list_devices(class_dir)?.len()).unwrap_or(u32::MAX))
}

#[cfg(test)]
#[path = "room.test.rs"]
mod tests;

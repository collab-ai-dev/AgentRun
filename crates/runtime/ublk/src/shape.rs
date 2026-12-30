//! A device's shape and the parameters it publishes before it starts.

use std::fmt;
use std::time::Duration;

use agentrun_ublk_sys::abi::{
    UBLK_ATTR_READ_ONLY, UBLK_ATTR_VOLATILE_CACHE, UBLK_MAX_NR_QUEUES, UBLK_MAX_QUEUE_DEPTH,
    UBLK_PARAM_TYPE_BASIC, UBLK_PARAM_TYPE_DISCARD, UBLK_PARAMS_LEN,
};
use agentrun_ublk_sys::{UblkDeviceInfo, UblkParamBasic, UblkParamDiscard, UblkParams};

use crate::error::{Result, SettingsSnafu};

/// The sector of the block layer.
pub const SECTOR: u64 = 512;

/// What a device's queues are: the stock is kept by it, and a recovery needs the one a device
/// was created with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceShape {
    /// Hardware queues.
    pub queues: u16,
    /// Tags a queue.
    pub queue_depth: u16,
    /// The largest transfer, in bytes.
    pub max_io_bytes: u32,
}

impl DeviceShape {
    /// The shape of the defaults: 4 queues of 64 tags, 256 KiB transfers.
    pub const DEFAULT: DeviceShape = DeviceShape {
        queues: 4,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
    };

    /// Refuses a shape the driver would refuse: 1 to 4,096 queues of 1 to 4,096 tags, and a
    /// largest transfer that is a power of two from 4 KiB to 1 GiB.
    pub fn validate(&self) -> Result<()> {
        if self.queues == 0 || u32::from(self.queues) > UBLK_MAX_NR_QUEUES {
            return SettingsSnafu {
                reason: format!("{} queues, not 1 to 4,096", self.queues),
            }
            .fail();
        }
        if self.queue_depth == 0 || self.queue_depth > UBLK_MAX_QUEUE_DEPTH {
            return SettingsSnafu {
                reason: format!("a queue depth of {}, not 1 to 4,096", self.queue_depth),
            }
            .fail();
        }
        if !self.max_io_bytes.is_power_of_two() || !(4096..=1 << 30).contains(&self.max_io_bytes) {
            return SettingsSnafu {
                reason: format!(
                    "a largest transfer of {} bytes, not a power of two from 4 KiB to 1 GiB",
                    self.max_io_bytes
                ),
            }
            .fail();
        }
        Ok(())
    }

    /// The shape a device's information reports.
    pub fn of_info(info: &UblkDeviceInfo) -> DeviceShape {
        DeviceShape {
            queues: info.nr_hw_queues,
            queue_depth: info.queue_depth,
            max_io_bytes: info.max_io_buf_bytes,
        }
    }

    /// Requests the device has in flight at most: queues times depth.
    pub fn tags(&self) -> u32 {
        u32::from(self.queues) * u32::from(self.queue_depth)
    }
}

impl fmt::Display for DeviceShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} queues of {} tags, {} KiB transfers",
            self.queues,
            self.queue_depth,
            self.max_io_bytes >> 10
        )
    }
}

/// What a started device is: its queues and the disk it presents. A kept device is kept under
/// it, and a start of the same disk shape takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DiskShape {
    pub device: DeviceShape,
    /// The disk's size in bytes, a multiple of its block size.
    pub size: u64,
    /// The block size: a power of two from 512 to 4,096 bytes.
    pub block_size: u32,
    pub read_only: bool,
    /// Whether the device takes discard and write-zeroes requests.
    pub discard: bool,
}

impl DiskShape {
    /// Refuses a disk shape the driver would refuse.
    pub fn validate(&self) -> Result<()> {
        self.device.validate()?;
        if !self.block_size.is_power_of_two() || !(512..=4096).contains(&self.block_size) {
            return SettingsSnafu {
                reason: format!("a block size of {}", self.block_size),
            }
            .fail();
        }
        if self.size == 0 || !self.size.is_multiple_of(u64::from(self.block_size)) {
            return SettingsSnafu {
                reason: format!(
                    "a disk of {} bytes, not whole blocks of {}",
                    self.size, self.block_size
                ),
            }
            .fail();
        }
        Ok(())
    }

    /// Whether `other` differs from this shape in its size alone.
    pub fn differs_only_in_size(&self, other: &DiskShape) -> bool {
        DiskShape {
            size: other.size,
            ..*self
        } == *other
    }

    /// The parameters the device publishes before it starts: every I/O size its block size,
    /// `max_sectors` its largest transfer, no chunk boundary, discard and write-zeroes of at
    /// most the largest transfer at the block's granularity and one segment a request; a
    /// read-only device carries `UBLK_ATTR_READ_ONLY`, any other `UBLK_ATTR_VOLATILE_CACHE`.
    pub fn parameters(&self) -> UblkParams {
        let shift = self.block_size.trailing_zeros() as u8;
        let transfer_sectors = (u64::from(self.device.max_io_bytes) / SECTOR) as u32;
        let attrs = if self.read_only {
            UBLK_ATTR_READ_ONLY
        } else {
            UBLK_ATTR_VOLATILE_CACHE
        };
        let mut types = UBLK_PARAM_TYPE_BASIC;
        let mut discard = UblkParamDiscard::default();
        if self.discard && !self.read_only {
            types |= UBLK_PARAM_TYPE_DISCARD;
            discard = UblkParamDiscard {
                discard_alignment: 0,
                discard_granularity: self.block_size,
                max_discard_sectors: transfer_sectors,
                max_write_zeroes_sectors: transfer_sectors,
                max_discard_segments: 1,
                reserved0: 0,
            };
        }
        UblkParams {
            len: UBLK_PARAMS_LEN as u32,
            types,
            basic: UblkParamBasic {
                attrs,
                logical_bs_shift: shift,
                physical_bs_shift: shift,
                io_opt_shift: shift,
                io_min_shift: shift,
                max_sectors: transfer_sectors,
                chunk_sectors: 0,
                dev_sectors: self.size / SECTOR,
                virt_boundary_mask: 0,
            },
            discard,
            ..UblkParams::default()
        }
    }
}

/// A memory device's read-ahead where the node's settings name none.
pub const MEMORY_READ_AHEAD_KIB: u64 = 128;

/// An image device's read-ahead where the node's settings name none: a guest reads its files
/// from the image, mostly in order, where it touches its memory here and there.
pub const IMAGE_READ_AHEAD_KIB: u64 = 4096;

/// `kib`, or `default` where it is 0, in 512-byte sectors.
fn sectors_of(kib: u64, default: u64) -> u64 {
    let kib = if kib == 0 { default } else { kib };
    kib * 1024 / SECTOR
}

/// When the read-ahead is set again after a device started for its restore is presented: the
/// host's tuning may still set a new disk's.
pub const READ_AHEAD_AGAIN: [Duration; 4] = [
    Duration::from_millis(25),
    Duration::from_millis(100),
    Duration::from_millis(400),
    Duration::from_millis(1600),
];

/// The settings of the devices a process serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSettings {
    /// A served disk's shape (`remote_block.device.*`).
    pub disk: DeviceShape,
    /// A shared image's device under user copy: deeper queues (`queue_depth` 256 by default).
    pub lower: DeviceShape,
    /// A memory device's shape (`remote_memory.device_queues` queues of the disk's depth and
    /// transfer).
    pub memory: DeviceShape,
    /// How long a queue may hold a request before the device is judged stuck (60 s to 1 h).
    pub worker_stall: Duration,
    /// A memory device's read-ahead in KiB (`remote.memory_read_ahead_kib`; 0 means 128).
    pub memory_read_ahead_kib: u64,
    /// An image device's read-ahead in KiB (`remote.image_read_ahead_kib`; 0 means 4,096).
    pub image_read_ahead_kib: u64,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        DeviceSettings {
            disk: DeviceShape::DEFAULT,
            lower: DeviceShape {
                queue_depth: 256,
                ..DeviceShape::DEFAULT
            },
            memory: DeviceShape::DEFAULT,
            worker_stall: Duration::from_secs(120),
            memory_read_ahead_kib: MEMORY_READ_AHEAD_KIB,
            image_read_ahead_kib: IMAGE_READ_AHEAD_KIB,
        }
    }
}

impl DeviceSettings {
    /// Refuses settings out of their bounds.
    pub fn validate(&self) -> Result<()> {
        self.disk.validate()?;
        self.lower.validate()?;
        self.memory.validate()?;
        let stall = self.worker_stall.as_secs();
        if !(60..=3600).contains(&stall) {
            return SettingsSnafu {
                reason: format!("a worker stall of {stall} s, not 60 to 3,600"),
            }
            .fail();
        }
        Ok(())
    }

    /// The memory devices' read-ahead in 512-byte sectors.
    pub fn memory_read_ahead_sectors(&self) -> u64 {
        sectors_of(self.memory_read_ahead_kib, MEMORY_READ_AHEAD_KIB)
    }

    /// The image devices' read-ahead in 512-byte sectors.
    pub fn image_read_ahead_sectors(&self) -> u64 {
        sectors_of(self.image_read_ahead_kib, IMAGE_READ_AHEAD_KIB)
    }
}

#[cfg(test)]
#[path = "shape.test.rs"]
mod tests;

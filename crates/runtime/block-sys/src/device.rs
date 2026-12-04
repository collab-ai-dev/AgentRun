//! The identity and size of a read-only block device.

use std::os::fd::AsFd;

use snafu::ensure;

use crate::error::{MismatchSnafu, Result, WritableSnafu};

/// A block device's size in bytes (`BLKGETSIZE64`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceSize(pub u64);

impl DeviceSize {
    /// The size of the block device `device` is open on.
    ///
    /// Linux only; elsewhere [`crate::BlockError::Unsupported`].
    pub fn read(device: &impl AsFd) -> Result<Self> {
        platform::check_block_device(device)?;
        platform::size(device).map(DeviceSize)
    }
}

/// What a descriptor says its device is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExpectedDevice {
    /// The block device's `dev_t`.
    pub device_number: u64,
    /// The device's size in bytes.
    pub size: u64,
    /// The kernel's disk sequence number of the device incarnation.
    pub disk_sequence: u64,
}

/// The identity of one incarnation of a block device: what a writer checks before it stands on
/// a device as its base.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockIdentity {
    /// The block device's `dev_t` (`st_rdev`).
    pub device_number: u64,
    /// Whether the device is read-only (`BLKROGET`).
    pub read_only: bool,
    /// The device's size (`BLKGETSIZE64`).
    pub size: DeviceSize,
    /// The kernel's disk sequence number (`BLKGETDISKSEQ`): a new incarnation of a device
    /// number gets a new one.
    pub disk_sequence: u64,
}

impl BlockIdentity {
    /// Reads the identity of the block device `device` is open on. Refuses a file that is not
    /// a block device.
    ///
    /// Linux only; elsewhere [`crate::BlockError::Unsupported`].
    pub fn read(device: &impl AsFd) -> Result<Self> {
        let device_number = platform::check_block_device(device)?;
        Ok(BlockIdentity {
            device_number,
            read_only: platform::read_only(device)?,
            size: DeviceSize(platform::size(device)?),
            disk_sequence: platform::disk_sequence(device)?,
        })
    }

    /// Refuses a device that is not the read-only incarnation `expected` names: another device
    /// number, a writable device, another size or another disk sequence.
    pub fn verify(&self, expected: &ExpectedDevice) -> Result<()> {
        ensure!(
            self.device_number == expected.device_number,
            MismatchSnafu {
                field: "device_number",
                expected: expected.device_number,
                actual: self.device_number,
            }
        );
        ensure!(self.read_only, WritableSnafu);
        ensure!(
            self.size.0 == expected.size,
            MismatchSnafu {
                field: "size",
                expected: expected.size,
                actual: self.size.0,
            }
        );
        ensure!(
            self.disk_sequence == expected.disk_sequence,
            MismatchSnafu {
                field: "disk_sequence",
                expected: expected.disk_sequence,
                actual: self.disk_sequence,
            }
        );
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    //! The block-device ioctls through rustix.

    use std::ffi::c_int;
    use std::os::fd::AsFd;

    use rustix::fs::FileType;
    use rustix::ioctl::{Getter, Opcode, opcode};
    use snafu::{ResultExt, ensure};

    use crate::error::{IoSnafu, NotBlockDeviceSnafu, Result, os};

    /// `BLKROGET`: `_IO(0x12, 94)`, which writes an `int`.
    const BLKROGET: Opcode = opcode::none(0x12, 94);
    /// `BLKGETSIZE64`: `_IOR(0x12, 114, size_t)`, which writes a `u64`.
    const BLKGETSIZE64: Opcode = opcode::read::<usize>(0x12, 114);
    /// `BLKGETDISKSEQ`: `_IOR(0x12, 128, __u64)`.
    const BLKGETDISKSEQ: Opcode = opcode::read::<u64>(0x12, 128);

    /// Refuses a file that is not a block device; returns its device number.
    pub(super) fn check_block_device(device: &impl AsFd) -> Result<u64> {
        let stat = rustix::fs::fstat(device)
            .map_err(os)
            .context(IoSnafu { op: "fstat" })?;
        ensure!(
            FileType::from_raw_mode(stat.st_mode) == FileType::BlockDevice,
            NotBlockDeviceSnafu
        );
        Ok(stat.st_rdev)
    }

    #[allow(unsafe_code)]
    pub(super) fn read_only(device: &impl AsFd) -> Result<bool> {
        // SAFETY: `BLKROGET` writes one `int` through its pointer argument, which is what the
        // getter holds.
        let flag =
            unsafe { rustix::ioctl::ioctl(device.as_fd(), Getter::<BLKROGET, c_int>::new()) }
                .map_err(os)
                .context(IoSnafu { op: "BLKROGET" })?;
        Ok(flag != 0)
    }

    #[allow(unsafe_code)]
    pub(super) fn size(device: &impl AsFd) -> Result<u64> {
        // SAFETY: `BLKGETSIZE64` writes one `u64` through its pointer argument, which is what
        // the getter holds.
        unsafe { rustix::ioctl::ioctl(device.as_fd(), Getter::<BLKGETSIZE64, u64>::new()) }
            .map_err(os)
            .context(IoSnafu { op: "BLKGETSIZE64" })
    }

    #[allow(unsafe_code)]
    pub(super) fn disk_sequence(device: &impl AsFd) -> Result<u64> {
        // SAFETY: `BLKGETDISKSEQ` writes one `u64` through its pointer argument, which is what
        // the getter holds.
        unsafe { rustix::ioctl::ioctl(device.as_fd(), Getter::<BLKGETDISKSEQ, u64>::new()) }
            .map_err(os)
            .context(IoSnafu {
                op: "BLKGETDISKSEQ",
            })
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use std::os::fd::AsFd;

    use crate::error::{Result, UnsupportedSnafu};

    pub(super) fn check_block_device(_device: &impl AsFd) -> Result<u64> {
        UnsupportedSnafu {
            what: "a block device base",
        }
        .fail()
    }

    pub(super) fn read_only(_device: &impl AsFd) -> Result<bool> {
        UnsupportedSnafu { what: "BLKROGET" }.fail()
    }

    pub(super) fn size(_device: &impl AsFd) -> Result<u64> {
        UnsupportedSnafu {
            what: "BLKGETSIZE64",
        }
        .fail()
    }

    pub(super) fn disk_sequence(_device: &impl AsFd) -> Result<u64> {
        UnsupportedSnafu {
            what: "BLKGETDISKSEQ",
        }
        .fail()
    }
}

#[cfg(test)]
#[path = "device.test.rs"]
mod tests;

//! The driver's capabilities, decided once at the process's start, and the flags a device is
//! added with.

use agentrun_capability::{HostCapabilities, HostCapability};
use agentrun_ublk_sys::abi::{
    UBLK_F_CMD_IOCTL_ENCODE, UBLK_F_NO_AUTO_PART_SCAN, UBLK_F_UPDATE_SIZE, UBLK_F_USER_COPY,
    UBLK_F_USER_RECOVERY, UBLK_F_USER_RECOVERY_REISSUE,
};

use crate::error::{Result, UnsupportedSnafu};
use crate::request::errno;

/// Whether `errno`, of the control file's open or of the first command on it, says that the host
/// has no ublk driver. Another one is a failure of the process, and says nothing of the devices
/// that an earlier process may have left to this one.
pub fn says_no_driver(errno: i32) -> bool {
    matches!(
        errno,
        errno::ENOENT | errno::ENXIO | errno::ENODEV | errno::EOPNOTSUPP
    )
}

/// What the process uses of the driver: the host's decisions over the driver's feature word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceCapabilities {
    /// The driver's feature word.
    pub features: u64,
    /// Recovery with reissue: a device survives its server.
    pub worker_recovery: bool,
    /// Data moves by `pread`/`pwrite` on the character device.
    pub user_copy: bool,
    /// A started device is resized.
    pub update_size: bool,
    /// Disk devices are kept started (`cachestat` proves a dropped page cache).
    pub cachestat: bool,
}

impl DeviceCapabilities {
    /// The capabilities the process decided, over the feature word `features`. A capability
    /// whose bits the word lacks is off whatever was decided.
    pub fn from_host(host: &HostCapabilities, features: u64) -> Self {
        let has = |bits: u64| features & bits == bits;
        DeviceCapabilities {
            features,
            worker_recovery: host.is_enabled(HostCapability::UblkWorkerRecovery)
                && has(UBLK_F_USER_RECOVERY | UBLK_F_USER_RECOVERY_REISSUE),
            user_copy: host.is_enabled(HostCapability::UblkUserCopy) && has(UBLK_F_USER_COPY),
            update_size: host.is_enabled(HostCapability::UblkUpdateSize) && has(UBLK_F_UPDATE_SIZE),
            cachestat: host.is_enabled(HostCapability::Cachestat),
        }
    }

    /// Whether the driver adds a disk without scanning its partitions when asked.
    pub fn no_auto_part_scan(&self) -> bool {
        self.features & UBLK_F_NO_AUTO_PART_SCAN != 0
    }

    /// Refuses what this build cannot serve: its queues move data only by user copy.
    pub fn check_serves(&self) -> Result<()> {
        if !self.user_copy {
            return UnsupportedSnafu {
                what: "a ublk driver without user copy (Linux has it from 6.5 on)",
            }
            .fail();
        }
        Ok(())
    }

    /// The flags every device is added with: recovery with reissue where the process recovers,
    /// user copy, the ioctl encoding and a start that scans no partition where offered.
    pub fn add_flags(&self) -> u64 {
        let mut flags = 0;
        if self.worker_recovery {
            flags |= UBLK_F_USER_RECOVERY | UBLK_F_USER_RECOVERY_REISSUE;
        }
        if self.user_copy {
            flags |= UBLK_F_USER_COPY;
        }
        flags |= self.features & (UBLK_F_CMD_IOCTL_ENCODE | UBLK_F_NO_AUTO_PART_SCAN);
        flags
    }

    /// Whether a device added with `flags` (as `GET_DEV_INFO` reports them) was added as this
    /// process adds its own: the same recovery, copy, encoding and partition-scan bits. A
    /// predecessor's stocked device is taken over only so.
    pub fn adds_alike(&self, flags: u64) -> bool {
        let compared = UBLK_F_USER_RECOVERY
            | UBLK_F_USER_RECOVERY_REISSUE
            | UBLK_F_USER_COPY
            | UBLK_F_CMD_IOCTL_ENCODE
            | UBLK_F_NO_AUTO_PART_SCAN;
        flags & compared == self.add_flags() & compared
    }

    /// Whether a ring thread must clear `CAP_SYS_ADMIN` around a queue's first fetch, so the
    /// driver counts no queue as privileged and skips the partition scan.
    pub fn clears_admin_to_arm(&self) -> bool {
        !self.no_auto_part_scan()
    }

    /// Whether devices are started ahead of demand: only where the driver resizes.
    pub fn starts_ahead(&self) -> bool {
        self.update_size
    }

    /// Whether disk devices are kept started after a disk: where the driver resizes or not, but
    /// only with `cachestat`.
    pub fn keeps_disks(&self) -> bool {
        self.cachestat
    }
}

#[cfg(test)]
#[path = "features.test.rs"]
mod tests;

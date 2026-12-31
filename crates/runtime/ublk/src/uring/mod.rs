//! The devices on Linux: the kernel's rings under the control thread and the ring threads, and
//! the block-layer calls on a started device.

mod control;
mod ring;

use std::fs::File;
use std::os::fd::AsFd;

use agentrun_ublk_sys::abi::block_device_path;
use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::metrics::ElevatorOutcome;
use crate::slots::BlockFile;

/// A started device's read-ahead, set on an open the device keeps until it stops: the open closes
/// with the hold, and must be the device's last. A device whose last open closes loses its page
/// cache, so the open is kept whether or not the read-ahead is taken.
#[derive(Debug)]
pub struct HeldReadAhead {
    file: BlockFile,
    sectors: u64,
    dev_id: u32,
}

impl HeldReadAhead {
    /// Opens block device `dev_id`, whose read-ahead [`HeldReadAhead::set`] sets to `sectors`
    /// 512-byte sectors.
    pub fn hold(dev_id: u32, sectors: u64) -> Result<Self> {
        let path = block_device_path(dev_id);
        let file = File::open(&path).context(IoSnafu {
            op: format!("open {path}"),
        })?;
        Ok(HeldReadAhead {
            file: BlockFile::hold(file),
            sectors,
            dev_id,
        })
    }

    /// Sets it on the open it keeps, with `BLKRASET`, which waits for nothing. Asked again later,
    /// since a host tuning rule may raise a new disk's.
    pub fn set(&self) -> Result<()> {
        agentrun_ublk_sys::set_read_ahead(self.file.as_fd(), self.sectors).context(IoSnafu {
            op: format!("BLKRASET on {}", block_device_path(self.dev_id)),
        })
    }

    /// The sectors it sets.
    pub fn sectors(&self) -> u64 {
        self.sectors
    }
}

/// Asks for no elevator on block device `dev_id` (a device of one hardware queue, the only kind
/// the block layer gives one); the switch freezes its queue.
pub fn switch_elevator(dev_id: u32) -> ElevatorOutcome {
    let path = format!("/sys/block/ublkb{dev_id}/queue/scheduler");
    if std::fs::read_to_string(&path).is_ok_and(|s| s.contains("[none]")) {
        return ElevatorOutcome::Already;
    }
    match std::fs::write(&path, "none") {
        Ok(()) => ElevatorOutcome::Removed,
        Err(_) => ElevatorOutcome::Unchanged,
    }
}

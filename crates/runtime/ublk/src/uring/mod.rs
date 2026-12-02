//! The devices on Linux: the kernel's rings under the control thread and the ring threads, and
//! the block-layer calls on a started device.

mod control;
mod ring;

use std::fs::File;
use std::os::fd::AsFd;

use agentrun_ublk_sys::abi::block_device_path;
use snafu::ResultExt;

use crate::error::{IoSnafu, Result};

/// Opens block device `dev_id` and sets its read-ahead to `sectors` 512-byte sectors with
/// `BLKRASET`, which waits for nothing; answers the open, which the caller keeps until the
/// device stops and closes as its last open.
pub fn set_read_ahead(dev_id: u32, sectors: u64) -> Result<File> {
    let path = block_device_path(dev_id);
    let file = File::open(&path).context(IoSnafu {
        op: format!("open {path}"),
    })?;
    agentrun_ublk_sys::set_read_ahead(file.as_fd(), sectors).context(IoSnafu {
        op: format!("BLKRASET on {path}"),
    })?;
    Ok(file)
}

/// What a switch to no elevator did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElevatorOutcome {
    /// The device had none.
    Already,
    /// Its elevator was removed.
    Removed,
    /// The write was refused; the device keeps its elevator.
    Unchanged,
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

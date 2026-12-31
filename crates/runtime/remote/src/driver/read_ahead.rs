//! The read-ahead of a memory or an image device: the window the kernel reads around a guest's
//! fault.
//!
//! A memory device is given `remote.memory_read_ahead_kib` and an image device
//! `remote.image_read_ahead_kib` as it is presented, before any VMM is told of it, on an open
//! the device keeps until it stops: a start's time does not depend on how the host tunes its
//! block devices. A device started for its restore
//! is set again a few times, because a host tuning rule can raise a new disk's read-ahead after
//! it appears. A refused set is logged and the device serves with the host's read-ahead: a
//! guest never fails for this. The open is kept all the same: a block device whose last open
//! closes loses its page cache, and with it all that was read ahead of the VMM's own open.

use std::fmt;
use std::sync::{Arc, Weak};
use std::time::Duration;

use agentrun_error::BoxError;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

/// Sets a block device's read-ahead: through the kernel's block device on Linux, a fake in
/// tests.
pub trait ReadAheadSetter: Send + Sync {
    /// Opens device `dev_id`; [`KeptReadAhead::set`] sets its read-ahead to `sectors` 512-byte
    /// sectors on that open.
    fn hold(&self, dev_id: u32, sectors: u64) -> Result<Arc<dyn KeptReadAhead>, BoxError>;
}

/// An open that a device keeps until it stops, and the read-ahead that is set on it.
pub trait KeptReadAhead: Send + Sync + fmt::Debug {
    /// Sets the read-ahead on that open, now or again.
    fn set(&self) -> Result<(), BoxError>;
}

/// A device's read-ahead while it serves: the open it was set on, and the task that sets it
/// again. Dropping it ends the task, then closes the open.
#[derive(Debug)]
pub struct Given {
    /// The open the read-ahead was set on, which the repeats hold weakly and which closes
    /// with this.
    #[allow(dead_code)]
    hold: Arc<dyn KeptReadAhead>,
    again: Option<JoinHandle<()>>,
}

impl Drop for Given {
    fn drop(&mut self) {
        // The task ends before the open closes, and the open closes before the device stops.
        if let Some(again) = self.again.take() {
            again.abort();
        }
    }
}

/// Sets block device `dev_id`'s read-ahead to `sectors` through `setter`, and again at each of
/// `again` (from now) on a task of `runtime` that holds the open only weakly. None where the
/// device does not open; one that refuses the read-ahead is kept open with the host's.
pub fn give_with(
    setter: &dyn ReadAheadSetter,
    dev_id: u32,
    sectors: u64,
    again: &'static [Duration],
    runtime: &Handle,
) -> Option<Given> {
    let hold = match setter.hold(dev_id, sectors) {
        Ok(hold) => hold,
        Err(error) => {
            tracing::warn!(dev_id, %error, "a device is not kept open and keeps the host's read-ahead");
            return None;
        }
    };
    if let Err(error) = hold.set() {
        tracing::warn!(dev_id, sectors, %error, "a device keeps the host's read-ahead");
    }
    let repeat = (!again.is_empty()).then(|| {
        let weak: Weak<dyn KeptReadAhead> = Arc::downgrade(&hold);
        runtime.spawn(async move {
            let mut before = Duration::ZERO;
            for at in again {
                tokio::time::sleep(at.saturating_sub(before)).await;
                before = *at;
                // The device may have stopped: its open is gone with it.
                let Some(hold) = weak.upgrade() else {
                    return;
                };
                if let Err(error) = hold.set() {
                    tracing::debug!(dev_id, %error, "the read-ahead was not set again");
                }
            }
        })
    });
    Some(Given {
        hold,
        again: repeat,
    })
}

/// The kernel's block devices, whose read-ahead `BLKRASET` sets.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, Default)]
pub struct BlockDevices;

#[cfg(target_os = "linux")]
impl ReadAheadSetter for BlockDevices {
    fn hold(&self, dev_id: u32, sectors: u64) -> Result<Arc<dyn KeptReadAhead>, BoxError> {
        let held = agentrun_ublk::HeldReadAhead::hold(dev_id, sectors).map_err(BoxError::new)?;
        Ok(Arc::new(held))
    }
}

#[cfg(target_os = "linux")]
impl KeptReadAhead for agentrun_ublk::HeldReadAhead {
    fn set(&self) -> Result<(), BoxError> {
        agentrun_ublk::HeldReadAhead::set(self).map_err(BoxError::new)
    }
}

/// Sets block device `dev_id`'s read-ahead to `sectors` 512-byte sectors, and again at each of
/// `again` on a task of `runtime` that holds the open only weakly. None where the device does not
/// open.
#[cfg(target_os = "linux")]
pub fn give(
    dev_id: u32,
    sectors: u64,
    again: &'static [Duration],
    runtime: &Handle,
) -> Option<Given> {
    give_with(&BlockDevices, dev_id, sectors, again, runtime)
}

/// Off Linux no plane sets a read-ahead.
#[cfg(not(target_os = "linux"))]
pub fn give(
    dev_id: u32,
    sectors: u64,
    again: &'static [Duration],
    runtime: &Handle,
) -> Option<Given> {
    let _ = (dev_id, sectors, again, runtime);
    None
}

#[cfg(test)]
#[path = "read_ahead.test.rs"]
mod tests;

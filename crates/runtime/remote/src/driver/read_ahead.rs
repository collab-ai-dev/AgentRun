//! A memory device's own read-ahead: the window the kernel reads around a guest's fault.
//!
//! A memory device is given `remote.memory_read_ahead_kib` as it is presented, before any VMM
//! is told of it, on an open the device keeps until it stops. A device started for its restore
//! is set again a few times, because a host tuning rule can raise a new disk's read-ahead after
//! it appears. A refused set is logged and the device serves with the host's read-ahead: a
//! guest never fails for this.

#[cfg(target_os = "linux")]
use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;

/// A device's read-ahead while it serves: the open it was set on, and the task that sets it
/// again. Dropping it ends the task, then closes the open.
#[derive(Debug)]
pub struct Given {
    /// The open the read-ahead was set on, which the repeats hold weakly and which closes
    /// with this.
    #[cfg(target_os = "linux")]
    #[allow(dead_code)]
    hold: Arc<agentrun_ublk::HeldReadAhead>,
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

/// Sets block device `dev_id`'s read-ahead to `sectors` 512-byte sectors, and again at each of
/// `again` on a task of `runtime` that holds the open only weakly. None where the set was
/// refused.
#[cfg(target_os = "linux")]
pub fn give(
    dev_id: u32,
    sectors: u64,
    again: &'static [Duration],
    runtime: &Handle,
) -> Option<Given> {
    let hold = match agentrun_ublk::HeldReadAhead::hold(dev_id, sectors) {
        Ok(hold) => Arc::new(hold),
        Err(error) => {
            tracing::warn!(dev_id, sectors, %error, "a device keeps the host's read-ahead");
            return None;
        }
    };
    let repeat = (!again.is_empty()).then(|| {
        let weak: Weak<agentrun_ublk::HeldReadAhead> = Arc::downgrade(&hold);
        runtime.spawn(async move {
            let mut before = Duration::ZERO;
            for at in again {
                tokio::time::sleep(at.saturating_sub(before)).await;
                before = *at;
                // The device may have stopped: its open is gone with it.
                let Some(hold) = weak.upgrade() else {
                    return;
                };
                if let Err(error) = hold.set_again() {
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

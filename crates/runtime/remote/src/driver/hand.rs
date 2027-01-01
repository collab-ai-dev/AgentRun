//! The host's ublk devices that this process has in hand, and the records of the started ones.
//!
//! The kernel gives a freed device ID to the next device it adds, and its commands name a device
//! by the ID alone. So each ID has one owner in the process ([`InHand`]): from before the first
//! command that can change its device until the device is deleted and its record here is gone.
//!
//! A started device that no process serves holds up every sync of the host. So from before
//! `START_DEV` until after `DEL_DEV` at least one record names it: the record by which a new
//! process takes a serving device back, or the one here ([`StartedRecord`]), by which the sweep
//! of a new process stops it. A device goes from one record to the other with the new one written
//! first.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_ublk::DeviceMark;
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

use crate::error::{RemoteError, Result};
use crate::records::{self, Loaded, RecordVersion};

/// The started devices' records, under the node's run directory: a full disk stops no recovery,
/// and nothing of them outlives the host's devices.
pub const STARTED_DIR: &str = "started-disks";
/// The longest that an ID's next owner waits for the last one, which has the kernel's answer that
/// the device is gone and one file to remove.
const HAND_WAIT: Duration = Duration::from_secs(5);

/// What a process was doing with a started device that no record of a served device names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartedState {
    /// It is started for a guest.
    Starting,
    /// It waits for a guest, serving nothing.
    Waiting,
    /// It is taken back from a gone process.
    Recovering,
    /// It is stopped and deleted.
    Stopping,
}

/// `started-disks/<device ID>`: a started device that no served device's record names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartedRecord {
    #[serde(default)]
    pub version: RecordVersion,
    /// The mark the device was added under.
    pub mark: u64,
    /// Its disk's sequence number; none before it is started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_sequence: Option<u64>,
    /// What was being done with it.
    pub state: StartedState,
}

/// The devices this process has in hand, by ID.
#[derive(Debug)]
pub struct DevicesInHand {
    records: PathBuf,
    ids: Mutex<BTreeSet<u32>>,
    freed: Condvar,
}

impl DevicesInHand {
    /// No device in hand, the started ones' records in `records`.
    pub fn new(records: PathBuf) -> Arc<Self> {
        if let Err(error) = std::fs::create_dir_all(&records) {
            tracing::warn!(
                dir = %records.display(),
                %error,
                "the started devices' records directory cannot be made; no device is started"
            );
        }
        Arc::new(DevicesInHand {
            records,
            ids: Mutex::new(BTreeSet::new()),
            freed: Condvar::new(),
        })
    }

    /// The started devices' records.
    pub fn records(&self) -> &Path {
        &self.records
    }

    /// Takes device `dev_id` in hand. The device's last owner may have to remove its record yet
    /// and is waited for.
    pub fn enter(self: &Arc<Self>, dev_id: u32) -> Result<InHand> {
        let mut ids = self.ids.lock();
        while !ids.insert(dev_id) {
            if self.freed.wait_for(&mut ids, HAND_WAIT).timed_out() && ids.contains(&dev_id) {
                return Err(RemoteError::refused(
                    format!("device {dev_id} is still in another's hands here"),
                    true,
                ));
            }
        }
        agentrun_ublk::METRICS.device_taken();
        Ok(self.hold(dev_id))
    }

    /// Takes device `dev_id` in hand; none where something here has it.
    pub fn try_enter(self: &Arc<Self>, dev_id: u32) -> Option<InHand> {
        self.ids.lock().insert(dev_id).then(|| {
            agentrun_ublk::METRICS.device_taken();
            self.hold(dev_id)
        })
    }

    /// Whether something here has device `dev_id`.
    pub fn holds(&self, dev_id: u32) -> bool {
        self.ids.lock().contains(&dev_id)
    }

    fn hold(self: &Arc<Self>, dev_id: u32) -> InHand {
        InHand {
            devices: Arc::clone(self),
            dev_id,
        }
    }

    /// The devices with a record, ascending.
    pub fn recorded(&self) -> Vec<u32> {
        let Ok(entries) = std::fs::read_dir(&self.records) else {
            return Vec::new();
        };
        let mut ids: Vec<u32> = entries
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
            .collect();
        ids.sort_unstable();
        ids
    }

    /// The record of device `dev_id`.
    pub fn record(&self, dev_id: u32) -> Loaded<StartedRecord> {
        records::load(&self.path(dev_id))
    }

    fn path(&self, dev_id: u32) -> PathBuf {
        self.records.join(dev_id.to_string())
    }
}

/// One device in this process's hands. Dropped, it stays there: nothing here touches a device
/// whose owner went without a word, and the next process's sweep finds its record.
#[derive(Debug)]
pub struct InHand {
    devices: Arc<DevicesInHand>,
    dev_id: u32,
}

impl InHand {
    /// The device's ID.
    pub fn dev_id(&self) -> u32 {
        self.dev_id
    }

    /// Records what is being done with the device, whole or not at all.
    pub fn note(
        &self,
        mark: DeviceMark,
        disk_sequence: Option<u64>,
        state: StartedState,
    ) -> Result<()> {
        records::store(
            &self.devices.path(self.dev_id),
            &StartedRecord {
                version: RecordVersion::CURRENT,
                mark: mark.value(),
                disk_sequence,
                state,
            },
        )
    }

    /// Removes the record: another one names the device, or there is no such device.
    pub fn forget(&self) -> Result<()> {
        records::remove(&self.devices.path(self.dev_id))
    }

    /// The device is gone: its record goes, then the ID is free for the next device.
    pub fn gone(self) {
        if let Err(error) = self.forget() {
            // A sweep reads it, finds another device or none, and removes it.
            tracing::warn!(dev_id = self.dev_id, %error, "a deleted device's record stays");
        }
        self.let_go();
    }

    /// Leaves the device as it is, with its record.
    pub fn let_go(self) {
        self.devices.ids.lock().remove(&self.dev_id);
        agentrun_ublk::METRICS.device_left();
        self.devices.freed.notify_all();
    }
}

#[cfg(test)]
#[path = "hand.test.rs"]
mod tests;

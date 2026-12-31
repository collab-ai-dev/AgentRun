//! What brings the driver's devices up, takes them back and stops them, as the driver asks it.
//!
//! No call here takes a device down on the way: a start or a recovery that failed answers with
//! the device as far as it came ([`Unserved`]), and whoever has the device decides about it and
//! stops it on a thread of its own. A stop waits for everything that has the device open.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_pager::PrefaultStop;
use agentrun_ublk::{BlockBacking, BlockFile, DeviceShape};
use tokio::runtime::Handle;

use crate::error::{RemoteError, Result};
use crate::records::backing::DeviceRecord;

/// Which disk a device is, beside its ID, which the kernel gives again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceIdentity {
    /// The mark it was added under.
    pub mark: u64,
    /// Its disk's sequence number.
    pub disk_sequence: u64,
}

/// A device in this process's hands: one that it started or took back, or one that it only stops.
pub trait PlaneDevice: Send + Sync + fmt::Debug {
    /// The device's ID.
    fn dev_id(&self) -> u32;

    /// Which disk it is.
    fn identity(&self) -> DeviceIdentity {
        DeviceIdentity::default()
    }

    /// Its block device.
    fn block_path(&self) -> PathBuf;

    /// Why the device serves no more: a queue failed or a read panicked. None while it serves.
    fn failure(&self) -> Option<String>;

    /// Opens its block device for the control process.
    fn open_block(&self) -> Result<BlockFile>;

    /// A prefault reads the device, or a playback fetches what it serves; the device's stop ends
    /// it first, through `stop`.
    fn plays_back(&self, stop: PrefaultStop) {
        let _ = stop;
    }

    /// Gives the device the read-ahead of `sectors` 512-byte sectors on an open it keeps until
    /// it stops, set again at each of `again` on a task of `runtime`; answers whether the device
    /// keeps such an open. A plane that serves no block device keeps none.
    fn give_read_ahead(
        &self,
        sectors: u64,
        again: &'static [std::time::Duration],
        runtime: &Handle,
    ) -> bool {
        let _ = (sectors, again, runtime);
        false
    }

    /// The record by which a new process takes the device back is written: the one that says it
    /// is being started goes.
    fn recorded(&self) -> Result<()> {
        Ok(())
    }

    /// Records that the device is being stopped, before the record by which a new process takes
    /// it back goes. The device is not stopped where this fails: ask again.
    fn begin_stop(&self) -> Result<()> {
        Ok(())
    }

    /// Takes the device down: stop while every queue serves, join, delete. An answer means that
    /// it is gone. Blocking.
    fn take_down(&self) -> Result<()>;

    /// Leaves the device started for the next process. Blocking.
    fn leave(&self);
}

/// Why a device does not serve, and the device as far as its start or its recovery came.
#[derive(Debug)]
pub struct Unserved {
    /// Why.
    pub error: RemoteError,
    /// The device, for its stop. None: there is nothing to stop.
    pub device: Option<Box<dyn PlaneDevice>>,
}

impl From<RemoteError> for Box<Unserved> {
    fn from(error: RemoteError) -> Self {
        Box::new(Unserved {
            error,
            device: None,
        })
    }
}

/// Whether the device that a gone process recorded is still there.
#[derive(Debug)]
pub enum Stands {
    /// It is, and it is in this process's hands now.
    Yes(Box<dyn LeftDevice>),
    /// It is gone: whatever has its ID now is somebody else's.
    No,
    /// It cannot be told, and why. Nothing is done to it.
    Unknown(String),
}

/// A started device that a gone process served.
pub trait LeftDevice: Send + Sync + fmt::Debug {
    /// Its block device.
    fn block_path(&self) -> PathBuf;

    /// Whether the gone process had begun to take it back or to stop it. Such a device is only
    /// stopped: a second recovery of one device can take the host's kernel down.
    fn unfinished(&self) -> bool;

    /// Takes the device back, serving `backing`. The device is quiesced already
    /// ([`DevicePlane::settled`]). One that fails stands still: the answer has it, or nobody would
    /// stop it. Blocking.
    fn take_back(
        self: Box<Self>,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>>;

    /// The device for its stop: it is not taken back.
    fn give_up(self: Box<Self>) -> Box<dyn PlaneDevice>;
}

/// What brings devices up and takes them back.
pub trait DevicePlane: Send + Sync + fmt::Debug {
    /// Adds and starts a device of `shape` presenting `size` read-only bytes of `backing`.
    /// Blocking.
    fn bring_up(
        &self,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>>;

    /// Looks for the started device that a gone process recorded as `record`. Never opens its
    /// block device: an open of one whose server died waits for the next server. Blocking, for a
    /// second at most.
    fn stands(&self, record: &DeviceRecord) -> Stands;

    /// Waits until the driver noticed that the server of `record`'s device died, which it must
    /// before the device is taken back. Blocking.
    fn settled(&self, record: &DeviceRecord) -> Result<()>;

    /// Every device that a gone process served is taken in hand or given up by now: what else
    /// gone processes left may be deleted.
    fn reopened(&self) {}

    /// What a device does when its server dies.
    fn recovery(&self) -> DeviceRecovery;

    /// Calls `tell` as a device that this plane serves fails, on a thread that may not wait. The
    /// device's [`PlaneDevice::failure`] says why by then.
    fn tell_failures(&self, tell: Box<dyn Fn() + Send + Sync>) {
        let _ = tell;
    }

    /// Whether this process can start, stop and take back no device any more: the next one can.
    fn is_lost(&self) -> bool {
        false
    }

    /// Whether the host holds nearly as many devices as its driver allows.
    fn room_low(&self) -> bool {
        false
    }

    /// The device stock the plane's starts take from, if it keeps one.
    fn stock(&self) -> Option<Arc<dyn crate::service::StockRelease>> {
        None
    }
}

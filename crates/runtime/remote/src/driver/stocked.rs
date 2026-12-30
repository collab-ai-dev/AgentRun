//! The [`DevicePlane`] over the device stock: every device it brings up, takes back or gives up
//! is in this process's hands, with a record on disk that names it, from before the first command
//! that can change it until it is deleted ([`super::hand`]).

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_pager::PrefaultStop;
use agentrun_ublk::{
    BlockBacking, BlockFile, DeviceMark, DeviceShape, DeviceTurns, DiskIdentity, MayDelete,
    SystemClock, TURN_WAIT, delete_device, teardown, wait_quiesced,
};
use agentrun_ublk_sys::UblkDeviceInfo;
use agentrun_ublk_sys::abi::block_device_path;
use parking_lot::Mutex;

use super::ahead::StartedAhead;
use super::hand::{InHand, StartedState};
use super::plane::{DeviceIdentity, DevicePlane, LeftDevice, PlaneDevice, Stands, Unserved};
use super::stock::{PlaneStock, StockParts, device_error};
use crate::error::{RemoteError, Result};
use crate::records::Loaded;
use crate::records::backing::{DeviceRecord, DeviceShapeRecord};
use crate::service::StockRelease;

/// How long a device that cannot be told apart is asked after again.
const LOOK_WAIT: Duration = Duration::from_secs(1);
/// How long between two of these questions.
const LOOK_STEP: Duration = Duration::from_millis(50);

type Brought = std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>>;

/// A plane that starts devices somebody else added, and takes started ones back.
pub trait AddedPlane: Send + Sync + fmt::Debug {
    /// The plane's starts and stops.
    fn turns(&self) -> &Arc<DeviceTurns>;

    /// Starts the added, unstarted device `info` of `shape`, presenting `size` read-only bytes
    /// of `backing`. A failure answers the device where its queues may be armed. Blocking.
    fn bring_up_added(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Brought;

    /// Takes the quiesced device `info` of `record` back, `begin` run right before the first
    /// command of the recovery. A failure answers the device where its queues may be armed.
    /// Blocking.
    fn recover(
        &self,
        info: UblkDeviceInfo,
        record: &DeviceRecord,
        begin: &mut dyn FnMut() -> Result<()>,
        backing: Box<dyn BlockBacking>,
    ) -> Brought;

    /// As [`DevicePlane::recovery`].
    fn recovery(&self) -> DeviceRecovery;

    /// As [`DevicePlane::tell_failures`].
    fn tell_failures(&self, tell: Box<dyn Fn() + Send + Sync>) {
        let _ = tell;
    }

    /// As [`DevicePlane::is_lost`].
    fn is_lost(&self) -> bool {
        false
    }
}

/// A device in this process's hands and what its stop needs.
#[derive(Debug)]
pub(super) struct Held {
    parts: Arc<StockParts>,
    device: Box<dyn PlaneDevice>,
    mark: DeviceMark,
    sequence: Option<u64>,
    /// None once the device is gone.
    hand: Mutex<Option<InHand>>,
    playback: Mutex<Playback>,
}

/// The prefault that reads a device.
#[derive(Debug)]
enum Playback {
    /// None that is known of.
    None,
    Reads(PrefaultStop),
    /// The device is stopped or left: none may go on.
    Over,
}

impl Held {
    /// `device`, added under `mark`, whose disk has the number `sequence`.
    pub(super) fn new(
        parts: &Arc<StockParts>,
        device: Box<dyn PlaneDevice>,
        mark: DeviceMark,
        sequence: Option<u64>,
        hand: InHand,
    ) -> Self {
        Held {
            parts: Arc::clone(parts),
            device,
            mark,
            sequence,
            hand: Mutex::new(Some(hand)),
            playback: Mutex::new(Playback::None),
        }
    }

    /// Ends the device's prefault, which may have most of its plan to read yet.
    fn end_playback(&self) {
        let playback = std::mem::replace(&mut *self.playback.lock(), Playback::Over);
        if let Playback::Reads(stop) = playback {
            stop.stop();
        }
    }
}

impl PlaneDevice for Held {
    fn dev_id(&self) -> u32 {
        self.device.dev_id()
    }

    fn identity(&self) -> DeviceIdentity {
        DeviceIdentity {
            mark: self.mark.value(),
            disk_sequence: self.sequence.unwrap_or(0),
        }
    }

    fn block_path(&self) -> PathBuf {
        self.device.block_path()
    }

    fn failure(&self) -> Option<String> {
        self.device.failure()
    }

    fn in_flight(&self) -> u64 {
        self.device.in_flight()
    }

    fn open_block(&self) -> Result<BlockFile> {
        let opened = self.device.open_block()?;
        let sequence = self.parts.host.opened(&opened).map_err(device_error)?;
        if sequence.is_some_and(|opened| Some(opened) != self.sequence) {
            return Err(RemoteError::refused(
                format!("device {} is another disk now", self.dev_id()),
                true,
            ));
        }
        Ok(opened)
    }

    fn give_read_ahead(
        &self,
        sectors: u64,
        again: &'static [Duration],
        runtime: &tokio::runtime::Handle,
    ) -> bool {
        self.device.give_read_ahead(sectors, again, runtime)
    }

    fn plays_back(&self, stop: PrefaultStop) {
        let mut playback = self.playback.lock();
        if matches!(*playback, Playback::Over) {
            stop.stop();
        } else {
            *playback = Playback::Reads(stop);
        }
    }

    fn recorded(&self) -> Result<()> {
        self.hand.lock().as_ref().map_or(Ok(()), InHand::forget)
    }

    fn begin_stop(&self) -> Result<()> {
        // Between its stop and its delete the device looks like one that was never started, which
        // another process deletes too where the mark's lock is free.
        let may = self.parts.marks.may_delete(self.mark, true);
        if may.map_err(device_error)? == MayDelete::NotNow {
            return Err(RemoteError::refused(
                format!(
                    "another process holds the mark of device {}",
                    self.device.dev_id()
                ),
                true,
            ));
        }
        let hand = self.hand.lock();
        hand.as_ref().map_or(Ok(()), |hand| {
            hand.note(self.mark, self.sequence, StartedState::Stopping)
        })
    }

    fn take_down(&self) -> Result<()> {
        self.end_playback();
        self.device.take_down()?;
        if let Some(hand) = self.hand.lock().take() {
            hand.gone();
        }
        Ok(())
    }

    fn leave(&self) {
        self.end_playback();
        self.device.leave();
    }
}

/// A device that no queue here serves, to stop: one that was added and not started, or one of a
/// gone process that is not taken back.
#[derive(Debug)]
struct Bare {
    parts: Arc<StockParts>,
    dev_id: u32,
    started: bool,
}

impl PlaneDevice for Bare {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }

    fn block_path(&self) -> PathBuf {
        PathBuf::from(block_device_path(self.dev_id))
    }

    fn failure(&self) -> Option<String> {
        None
    }

    fn in_flight(&self) -> u64 {
        0
    }

    fn open_block(&self) -> Result<BlockFile> {
        Err(RemoteError::refused(
            format!("nothing serves device {}", self.dev_id),
            false,
        ))
    }

    fn take_down(&self) -> Result<()> {
        let control = self.parts.control.as_ref();
        if !self.started {
            return delete_device(control, self.dev_id).map_err(device_error);
        }
        let _turn = self.parts.turns.stop_turn(TURN_WAIT);
        teardown(control, &SystemClock, self.dev_id, || ())
            .map(|_| ())
            .map_err(device_error)
    }

    fn leave(&self) {}
}

/// What became of the start of a device in `hand`: with its disk's number in its record, or with
/// the reason it does not serve. Either way the device stays in this process's hands.
pub(super) fn hold_started(
    parts: &Arc<StockParts>,
    (dev_id, mark): (u32, DeviceMark),
    hand: InHand,
    brought: Brought,
) -> std::result::Result<Held, Box<Unserved>> {
    let (device, mut error) = match brought {
        Ok(device) => (device, None),
        Err(unserved) => {
            let Unserved { error, device } = *unserved;
            let bare = || -> Box<dyn PlaneDevice> {
                Box::new(Bare {
                    parts: Arc::clone(parts),
                    dev_id,
                    started: false,
                })
            };
            (device.unwrap_or_else(bare), Some(error))
        }
    };
    let sequence = match started_disk(parts, dev_id) {
        Ok(disk) => Some(disk.sequence),
        Err(unread) => {
            error = error.or(Some(unread));
            None
        }
    };
    if error.is_none() {
        error = hand.note(mark, sequence, StartedState::Starting).err();
    }
    let held = Held::new(parts, device, mark, sequence, hand);
    match error {
        None => Ok(held),
        Some(error) => Err(Box::new(Unserved {
            error,
            device: Some(Box::new(held)),
        })),
    }
}

/// The disk of the device `dev_id`, which was just started.
pub(super) fn started_disk(parts: &StockParts, dev_id: u32) -> Result<DiskIdentity> {
    parts
        .host
        .disk(dev_id)
        .map_err(device_error)?
        .ok_or_else(|| RemoteError::refused(format!("device {dev_id} has no disk"), true))
}

/// Stops `device` on this thread, and says so where that fails: its record stays for the sweep of
/// the next process.
pub(super) fn stop_here(device: &dyn PlaneDevice) {
    let stopped = device.begin_stop().and_then(|()| device.take_down());
    if let Err(error) = stopped {
        tracing::warn!(dev_id = device.dev_id(), %error, "a device cannot be stopped");
    }
}

/// A started device of a gone process, in this process's hands.
#[derive(Debug)]
struct Left<P> {
    plane: Arc<P>,
    parts: Arc<StockParts>,
    record: DeviceRecord,
    info: UblkDeviceInfo,
    mark: DeviceMark,
    hand: InHand,
    unfinished: bool,
}

impl<P: AddedPlane> LeftDevice for Left<P> {
    fn block_path(&self) -> PathBuf {
        PathBuf::from(block_device_path(self.record.device_id))
    }

    fn unfinished(&self) -> bool {
        self.unfinished
    }

    fn take_back(
        self: Box<Self>,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        let sequence = Some(self.record.disk_sequence);
        let mut begin = || {
            self.hand
                .note(self.mark, sequence, StartedState::Recovering)
        };
        let brought = self
            .plane
            .recover(self.info, &self.record, &mut begin, backing);
        let (device, mut error) = match brought {
            Ok(device) => (device, None),
            Err(unserved) => (
                unserved.device.unwrap_or_else(|| self.bare()),
                Some(unserved.error),
            ),
        };
        let held = Held::new(&self.parts, device, self.mark, sequence, self.hand);
        if error.is_none() {
            // The record of its server names it still. Left there, the other one would have the
            // next process stop the device.
            error = held.recorded().err();
        }
        match error {
            None => Ok(Box::new(held)),
            Some(error) => Err(Box::new(Unserved {
                error,
                device: Some(Box::new(held)),
            })),
        }
    }

    fn give_up(self: Box<Self>) -> Box<dyn PlaneDevice> {
        let bare = self.bare();
        let sequence = Some(self.record.disk_sequence);
        Box::new(Held::new(&self.parts, bare, self.mark, sequence, self.hand))
    }
}

impl<P> Left<P> {
    fn bare(&self) -> Box<dyn PlaneDevice> {
        Box::new(Bare {
            parts: Arc::clone(&self.parts),
            dev_id: self.record.device_id,
            started: true,
        })
    }
}

/// The stock and the devices started ahead, released and closed together.
#[derive(Debug)]
struct Supplies {
    stock: Arc<PlaneStock>,
    ahead: Option<Arc<StartedAhead>>,
}

impl StockRelease for Supplies {
    fn release(&self) -> Result<u64> {
        let stopped = self.ahead.as_ref().map_or(0, |ahead| ahead.release());
        Ok(stopped + StockRelease::release(self.stock.as_ref())?)
    }

    fn close(&self) {
        if let Some(ahead) = &self.ahead {
            ahead.signal_stop();
        }
        self.stock.close();
        if let Some(ahead) = &self.ahead {
            ahead.close();
        }
    }
}

/// The [`DevicePlane`] whose starts take a device started ahead, else one from the stock; a
/// start counts as one for its whole length (the take or add, then `START_DEV` or the resize).
#[derive(Debug)]
pub struct StockedPlane<P: AddedPlane> {
    plane: Arc<P>,
    stock: Arc<PlaneStock>,
    ahead: Option<Arc<StartedAhead>>,
}

impl<P: AddedPlane> StockedPlane<P> {
    /// `plane`, its starts supplied by `ahead` (where it keeps devices started) and `stock`.
    pub fn new(plane: Arc<P>, stock: Arc<PlaneStock>, ahead: Option<Arc<StartedAhead>>) -> Self {
        StockedPlane {
            plane,
            stock,
            ahead,
        }
    }

    /// The plane under the stock.
    pub fn plane(&self) -> &P {
        &self.plane
    }

    /// What the driver and sysfs say of `record`'s device: none where it is gone. An error where
    /// they do not say.
    fn look(&self, record: &DeviceRecord) -> std::result::Result<Option<UblkDeviceInfo>, String> {
        let parts = self.stock.parts();
        let dev_id = record.device_id;
        let info = match parts.control.info(dev_id) {
            Ok(info) => info,
            Err(errno) if errno == rustix::io::Errno::NODEV.raw_os_error() => return Ok(None),
            Err(errno) => return Err(format!("GET_DEV_INFO answers errno {errno}")),
        };
        let shape = DeviceShapeRecord {
            queues: info.nr_hw_queues,
            queue_depth: info.queue_depth,
            max_io_bytes: info.max_io_buf_bytes,
        };
        if info.ublksrv_flags != record.mark || shape != record.shape {
            return Ok(None);
        }
        // One without a character device is deleted already, and goes with its last opener.
        let devices = parts.host.devices().map_err(|error| error.to_string())?;
        if !devices.contains(&dev_id) {
            return Ok(None);
        }
        let disk = parts.host.disk(dev_id).map_err(|error| error.to_string())?;
        let recorded = DiskIdentity {
            sequence: record.disk_sequence,
            bytes: record.size,
        };
        Ok((disk == Some(recorded)).then_some(info))
    }
}

impl<P: AddedPlane + 'static> DevicePlane for StockedPlane<P> {
    fn bring_up(
        &self,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        let _start = self.plane.turns().begin_start();
        if let Some(waiting) = self
            .ahead
            .as_ref()
            .and_then(|ahead| ahead.take(shape, size))
        {
            return Ok(Box::new(waiting.bind(backing)));
        }
        let added = self.stock.supply(shape)?;
        let device = (added.info.dev_id, self.stock.mark_of(&added.info));
        let brought = self.plane.bring_up_added(added.info, shape, size, backing);
        let held = hold_started(self.stock.parts(), device, added.hand, brought)?;
        Ok(Box::new(held))
    }

    fn stands(&self, record: &DeviceRecord) -> Stands {
        let deadline = Instant::now() + LOOK_WAIT;
        let info = loop {
            match self.look(record) {
                Ok(Some(info)) => break info,
                Ok(None) => return Stands::No,
                Err(reason) if Instant::now() >= deadline => return Stands::Unknown(reason),
                Err(_) => std::thread::sleep(LOOK_STEP),
            }
        };
        let parts = self.stock.parts();
        let (Some(mark), Some(hand)) = (
            DeviceMark::new(record.mark),
            parts.hands.try_enter(record.device_id),
        ) else {
            return Stands::Unknown(format!("device {} is in use here", record.device_id));
        };
        // A device whose own record does not say is as one that the last process began with.
        let unfinished = match parts.hands.record(record.device_id) {
            Loaded::Record(started) => {
                started.mark == record.mark
                    && started
                        .disk_sequence
                        .is_none_or(|sequence| sequence == record.disk_sequence)
                    && matches!(
                        started.state,
                        StartedState::Recovering | StartedState::Stopping
                    )
            }
            Loaded::Absent => false,
            Loaded::OtherMajor(_) | Loaded::Unreadable(_) => true,
        };
        // Taken now where it is free, for the stop later: that one asks again.
        if let Err(error) = parts.marks.may_delete(mark, true) {
            tracing::debug!(mark = %mark.file_name(), %error, "a gone process's mark cannot be read");
        }
        Stands::Yes(Box::new(Left {
            plane: Arc::clone(&self.plane),
            parts: Arc::clone(parts),
            record: record.clone(),
            info,
            mark,
            hand,
            unfinished,
        }))
    }

    fn settled(&self, record: &DeviceRecord) -> Result<()> {
        let parts = self.stock.parts();
        let most = parts.host.quiesce_wait(record.device_id);
        wait_quiesced(parts.control.as_ref(), &SystemClock, record.device_id, most)
            .map(|_| ())
            .map_err(device_error)
    }

    fn reopened(&self) {
        self.stock.start_sweep();
    }

    fn recovery(&self) -> DeviceRecovery {
        self.plane.recovery()
    }

    fn tell_failures(&self, tell: Box<dyn Fn() + Send + Sync>) {
        self.plane.tell_failures(tell);
    }

    fn is_lost(&self) -> bool {
        self.plane.is_lost()
    }

    fn room_low(&self) -> bool {
        self.stock.room_low()
    }

    fn stock(&self) -> Option<Arc<dyn StockRelease>> {
        Some(Arc::new(Supplies {
            stock: Arc::clone(&self.stock),
            ahead: self.ahead.clone(),
        }))
    }
}

#[cfg(test)]
#[path = "stocked.test.rs"]
mod tests;

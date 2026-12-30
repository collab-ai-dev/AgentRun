//! Devices started ahead of demand, where the driver resizes a started device: each is started
//! fenced (nothing reads it, so it holds no page cache) at a nominal size, and a start takes
//! one of its shape, resizes it to the size it needs and binds its backing, so no `START_DEV`
//! runs on a restore's path.
//!
//! - One thread a kind kept (memory; disk where disks are kept) starts one device at a time,
//!   and only while no start runs: a start ahead takes the lock a restore's `START_DEV` waits
//!   on. Each device is recorded under `<system_dir>/started-disks/<id>`, holding the mark it
//!   carries, before anything that can wait.
//! - A taken device whose resize fails is stopped, and its start adds its own.
//! - A release stops every kept device, 16 at once; a close leaves them with their records, and
//!   the next process's sweep stops each recorded device whose mark's holder is gone.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_node_config::UblkPoolSettings;
use agentrun_ublk::{
    BlockBacking, DeviceCapabilities, DeviceMark, DeviceShape, MarkState, TURN_WAIT, probe_mark,
};
use agentrun_ublk_sys::UblkDeviceInfo;
use parking_lot::{Condvar, Mutex};

use super::PlaneDevice;
use super::stock::{AddedPlane, PlaneStock, STOP_WAIT, StockSettings, mark_of};
use crate::error::Result;
use crate::metrics::METRICS;

/// The records of the devices started ahead, under the node's system directory.
pub const STARTED_DIR: &str = "started-disks";
/// The size a device is started at until a start of its shape names one.
pub const NOMINAL_BYTES: u64 = 1 << 30;
/// The block size a device is started with: a start's size must be a multiple of it.
pub const STARTED_BLOCK: u32 = 4096;
/// How often a thread with no shape short looks again.
const AHEAD_EVERY: Duration = Duration::from_secs(1);
/// How long a thread waits after a failed start ahead.
const AHEAD_RETRY: Duration = Duration::from_secs(10);
/// How long after the last start a thread waits before starting one ahead.
const HOT_LOOK: Duration = Duration::from_millis(100);
/// Devices a release stops at once.
const RELEASE_AT_ONCE: usize = 16;
/// The gap between two sweeps of a gone process's devices.
const SWEEP_GAP: Duration = Duration::from_secs(5);
/// The most sweeps.
const SWEEP_PASSES: u32 = 6;
/// How often a close looks at its threads ending.
const STOP_LOOK: Duration = Duration::from_millis(5);

/// A device started fenced, serving no backing yet.
pub trait FencedDevice: Send + fmt::Debug {
    /// The device's ID.
    fn dev_id(&self) -> u32;
    /// The bytes the device presents.
    fn size(&self) -> u64;
    /// Resizes the device to `size` bytes (`UPDATE_SIZE`). Blocking.
    fn resize(&mut self, size: u64) -> Result<()>;
    /// Binds `backing`: the device serves it from now on.
    fn bind(self: Box<Self>, backing: Box<dyn BlockBacking>) -> Box<dyn PlaneDevice>;
    /// Stops and deletes the device. Blocking.
    fn retire(self: Box<Self>) -> Result<()>;
}

/// A plane that also starts added devices fenced.
pub trait AheadPlane: AddedPlane {
    /// Starts the added device `info` of `shape`, fenced, presenting `size` bytes in
    /// [`STARTED_BLOCK`] blocks. Blocking.
    fn start_fenced(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
    ) -> Result<Box<dyn FencedDevice>>;
}

/// The kinds kept started and where they are recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AheadSettings {
    /// Each kind kept: its shape and its count. Two kinds of one shape share it, their counts
    /// summed.
    pub kinds: Vec<(DeviceShape, u32)>,
    /// The records' directory.
    pub records: PathBuf,
}

impl AheadSettings {
    /// The kinds `pool.ublk` keeps started where the driver resizes (`caps`): the memory
    /// devices, and the disks where disk devices are kept; none otherwise, and no kind of a
    /// count of 0 (a start of its shape then counts no miss).
    pub fn new(
        pool: &UblkPoolSettings,
        stock: &StockSettings,
        caps: &DeviceCapabilities,
        system_dir: &std::path::Path,
    ) -> Self {
        let mut kinds = Vec::new();
        if caps.starts_ahead() {
            kinds.push((stock.memory, pool.memory.low_watermark));
            if caps.keeps_disks() {
                kinds.push((stock.disk, pool.disk.low_watermark));
            }
        }
        kinds.retain(|&(_, count)| count > 0);
        AheadSettings {
            kinds,
            records: system_dir.join(STARTED_DIR),
        }
    }

    /// Each shape kept and its count.
    fn targets(&self) -> BTreeMap<DeviceShape, u32> {
        let mut targets = BTreeMap::new();
        for &(shape, count) in &self.kinds {
            let target: &mut u32 = targets.entry(shape).or_default();
            *target = target.saturating_add(count);
        }
        targets
    }

    /// Whether a device of `shape` is kept started.
    pub fn keeps(&self, shape: DeviceShape) -> bool {
        self.kinds
            .iter()
            .any(|&(kept, count)| kept == shape && count > 0)
    }
}

#[derive(Debug, Default)]
struct AheadState {
    kept: BTreeMap<DeviceShape, Vec<Box<dyn FencedDevice>>>,
    /// Starts ahead in progress, by shape.
    starting: BTreeMap<DeviceShape, u32>,
    /// The size each shape's next start ahead starts its device at: the size the most recent
    /// take of the shape named.
    sizes: BTreeMap<DeviceShape, u64>,
    stopped: bool,
    released: bool,
    /// The sweep of what gone processes left started is under way.
    sweeping: bool,
    /// The devices of gone processes that the sweep could not delete.
    unswept: Vec<u32>,
}

/// The devices this process keeps started ahead of demand.
pub struct StartedAhead {
    plane: Arc<dyn AheadPlane>,
    stock: Arc<PlaneStock>,
    settings: AheadSettings,
    targets: BTreeMap<DeviceShape, u32>,
    state: Mutex<AheadState>,
    wake: Condvar,
    /// One start ahead at a time, whatever its kind.
    one_at_a_time: Mutex<()>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl fmt::Debug for StartedAhead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StartedAhead")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl StartedAhead {
    /// [`StartedAhead::open`] where it has work: a kind kept, or devices a gone process started
    /// ahead and recorded, which only its sweep stops. None where neither: a node that keeps no
    /// kind still stops what a predecessor that kept one left started.
    pub fn open_where_needed(
        plane: Arc<dyn AheadPlane>,
        stock: Arc<PlaneStock>,
        settings: AheadSettings,
    ) -> Option<Arc<Self>> {
        let left = read_records(&settings.records);
        if settings.kinds.is_empty() && left.is_empty() {
            return None;
        }
        Some(Self::open_with(plane, stock, settings, left))
    }

    /// Starts keeping `settings`' kinds started over `plane`, their devices supplied by
    /// `stock`, and sweeps the devices a gone process started ahead.
    pub fn open(
        plane: Arc<dyn AheadPlane>,
        stock: Arc<PlaneStock>,
        settings: AheadSettings,
    ) -> Arc<Self> {
        let left = read_records(&settings.records);
        Self::open_with(plane, stock, settings, left)
    }

    /// [`StartedAhead::open`] with `left`, the records a gone process left.
    fn open_with(
        plane: Arc<dyn AheadPlane>,
        stock: Arc<PlaneStock>,
        settings: AheadSettings,
        left: Vec<(u32, DeviceMark)>,
    ) -> Arc<Self> {
        if let Err(error) = std::fs::create_dir_all(&settings.records) {
            tracing::warn!(
                dir = %settings.records.display(),
                %error,
                "the started devices' records directory cannot be made; none is started ahead"
            );
        }
        let targets = settings.targets();
        let this = Arc::new(StartedAhead {
            plane,
            stock,
            targets,
            settings,
            state: Mutex::new(AheadState::default()),
            wake: Condvar::new(),
            one_at_a_time: Mutex::new(()),
            threads: Mutex::new(Vec::new()),
        });
        let shapes: Vec<DeviceShape> = this
            .targets
            .iter()
            .filter(|(_, target)| **target > 0)
            .map(|(shape, _)| *shape)
            .collect();
        for shape in shapes {
            let ahead = Arc::downgrade(&this);
            this.spawn(
                format!("device-ahead-q{}d{}", shape.queues, shape.queue_depth),
                move || keep(&ahead, shape),
            );
        }
        if !left.is_empty() {
            let ahead = Arc::downgrade(&this);
            this.state.lock().sweeping = true;
            this.spawn("device-ahead-sweep".to_owned(), move || {
                let unswept = sweep(&ahead, left);
                if let Some(ahead) = ahead.upgrade() {
                    let mut state = ahead.state.lock();
                    state.sweeping = false;
                    state.unswept = unswept;
                    ahead.wake.notify_all();
                }
            });
        }
        this
    }

    fn spawn(&self, name: String, run: impl FnOnce() + Send + 'static) {
        match std::thread::Builder::new().name(name).spawn(run) {
            Ok(thread) => self.threads.lock().push(thread),
            Err(error) => {
                tracing::warn!(%error, "a thread of the devices started ahead cannot start")
            }
        }
    }

    /// The devices kept started of `shape`.
    pub fn kept(&self, shape: DeviceShape) -> u32 {
        self.state
            .lock()
            .kept
            .get(&shape)
            .map_or(0, |kept| u32::try_from(kept.len()).unwrap_or(u32::MAX))
    }

    /// The sizes of the devices kept started.
    pub fn sizes(&self) -> Vec<u64> {
        self.state
            .lock()
            .kept
            .values()
            .flatten()
            .map(|device| device.size())
            .collect()
    }

    /// A start's device of `shape`, resized to `size`: a kept device already of that size where
    /// there is one, else the newest kept; none where none is kept, `size` is not a whole number
    /// of started blocks, or the resize fails (the device is then stopped). Blocking.
    pub fn take(&self, shape: DeviceShape, size: u64) -> Option<Box<dyn FencedDevice>> {
        if size == 0 || !size.is_multiple_of(u64::from(STARTED_BLOCK)) {
            return None;
        }
        let mut device = {
            let mut state = self.state.lock();
            // Only a shape some kind keeps with a count is missed.
            if state.released || !self.targets.get(&shape).is_some_and(|&count| count > 0) {
                return None;
            }
            state.sizes.insert(shape, size);
            // A device already of the asked size first (the newest such), else the newest.
            let taken = state.kept.get_mut(&shape).and_then(|kept| {
                let at = kept
                    .iter()
                    .rposition(|device| device.size() == size)
                    .or_else(|| kept.len().checked_sub(1))?;
                Some(kept.remove(at))
            });
            let Some(device) = taken else {
                METRICS.device_ahead_misses_total.inc();
                return None;
            };
            METRICS.device_ahead_devices.dec();
            device
        };
        self.wake.notify_all();
        let dev_id = device.dev_id();
        if let Err(error) = remove_record(&self.settings.records, dev_id) {
            tracing::warn!(dev_id, %error, "a started device's record cannot be removed; it is stopped");
            self.retire(device);
            return None;
        }
        if device.size() != size {
            let resizing = Instant::now();
            let resized = device.resize(size);
            METRICS
                .device_ahead_resize_micros_total
                .add(u64::try_from(resizing.elapsed().as_micros()).unwrap_or(u64::MAX));
            if let Err(error) = resized {
                METRICS.device_ahead_resize_failures_total.inc();
                tracing::warn!(dev_id, size, %error, "a device started ahead cannot be resized; it is stopped");
                self.retire(device);
                return None;
            }
        }
        METRICS.device_ahead_takes_total.inc();
        Some(device)
    }

    /// Stops every kept device, [`RELEASE_AT_ONCE`] at once, and starts none again; answers the
    /// devices stopped. Blocking.
    pub fn release(&self) -> u64 {
        let devices: Vec<Box<dyn FencedDevice>> = {
            let mut state = self.state.lock();
            state.released = true;
            std::mem::take(&mut state.kept)
                .into_values()
                .flatten()
                .collect()
        };
        METRICS
            .device_ahead_devices
            .add(-i64::try_from(devices.len()).unwrap_or(i64::MAX));
        self.wake.notify_all();
        let mut stopped = 0u64;
        let mut devices = devices.into_iter();
        loop {
            let batch: Vec<Box<dyn FencedDevice>> =
                devices.by_ref().take(RELEASE_AT_ONCE).collect();
            if batch.is_empty() {
                break;
            }
            stopped += std::thread::scope(|scope| {
                let stops: Vec<_> = batch
                    .into_iter()
                    .map(|device| scope.spawn(move || self.retire_recorded(device)))
                    .collect();
                stops
                    .into_iter()
                    .map(|stop| u64::from(stop.join().unwrap_or(false)))
                    .sum::<u64>()
            });
        }
        tracing::info!(stopped, "the devices started ahead were released");
        // A release ends a node for good, and the records that prove whose a device was go with
        // it: the sweep of what earlier processes left runs to its end first.
        let unswept = self.wait_swept();
        if !unswept.is_empty() {
            tracing::warn!(
                devices = ?unswept,
                "devices that earlier processes started are still there after the release: something has them open"
            );
        }
        stopped
    }

    /// Waits for the sweep of what gone processes left to end, for as long as all its passes can
    /// take, and answers the devices that it could not delete.
    fn wait_swept(&self) -> Vec<u32> {
        let deadline = Instant::now() + SWEEP_GAP * SWEEP_PASSES;
        let mut state = self.state.lock();
        while state.sweeping && !state.stopped && Instant::now() < deadline {
            let _ = self.wake.wait_until(&mut state, deadline);
        }
        state.unswept.clone()
    }

    /// The devices of gone processes that the sweep could not delete: something still has each
    /// open. Empty while the sweep runs.
    pub fn unswept(&self) -> Vec<u32> {
        self.state.lock().unswept.clone()
    }

    /// Tells the threads to end; a take still hands out a kept device.
    pub fn signal_stop(&self) {
        self.state.lock().stopped = true;
        self.wake.notify_all();
    }

    /// Ends the threads within [`STOP_WAIT`] and leaves the kept devices started, with their
    /// records, for the next process to stop. Blocking.
    pub fn close(&self) {
        self.signal_stop();
        let deadline = Instant::now() + STOP_WAIT;
        let threads = std::mem::take(&mut *self.threads.lock());
        while threads.iter().any(|t| !t.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(STOP_LOOK);
        }
        for thread in threads {
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }

    fn retire(&self, device: Box<dyn FencedDevice>) -> bool {
        let dev_id = device.dev_id();
        match device.retire() {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(dev_id, %error, "a device started ahead cannot be stopped");
                false
            }
        }
    }

    fn retire_recorded(&self, device: Box<dyn FencedDevice>) -> bool {
        let dev_id = device.dev_id();
        let stopped = self.retire(device);
        if stopped {
            let _ = remove_record(&self.settings.records, dev_id);
        }
        stopped
    }

    /// One step of `shape`'s thread; false once it should end.
    fn keep_once(&self, shape: DeviceShape) -> bool {
        let target = self.targets.get(&shape).copied().unwrap_or(0);
        let mut state = self.state.lock();
        if state.stopped || state.released {
            return false;
        }
        let held = state.kept.get(&shape).map_or(0, Vec::len)
            + state.starting.get(&shape).copied().unwrap_or(0) as usize;
        if held >= target as usize {
            self.wake.wait_for(&mut state, AHEAD_EVERY);
            return true;
        }
        drop(state);
        // Only while no start runs: a start ahead takes the lock a start waits on.
        let turns = self.plane.turns();
        let hot = turns.starting() || turns.last_start().is_some_and(|at| at.elapsed() < HOT_LOOK);
        if hot {
            let mut state = self.state.lock();
            self.wake.wait_for(&mut state, HOT_LOOK);
            return true;
        }
        let _one = self.one_at_a_time.lock();
        let size = {
            let mut state = self.state.lock();
            *state.starting.entry(shape).or_default() += 1;
            state.sizes.get(&shape).copied().unwrap_or(NOMINAL_BYTES)
        };
        let started = self.start_one(shape, size);
        let mut state = self.state.lock();
        if let Some(starting) = state.starting.get_mut(&shape) {
            *starting = starting.saturating_sub(1);
        }
        match &started {
            Ok(_) => METRICS.device_ahead_starts_total.inc(),
            Err(_) => METRICS.device_ahead_start_failures_total.inc(),
        }
        match started {
            Ok(device) if state.released => {
                drop(state);
                self.retire_recorded(device);
            }
            Ok(device) => {
                state.kept.entry(shape).or_default().push(device);
                METRICS.device_ahead_devices.inc();
            }
            Err(error) => {
                drop(state);
                tracing::warn!(queues = shape.queues, %error, "a start ahead failed; the next waits 10 s");
                let mut state = self.state.lock();
                let deadline = Instant::now() + AHEAD_RETRY;
                while !state.stopped && !state.released && Instant::now() < deadline {
                    let _ = self.wake.wait_until(&mut state, deadline);
                }
            }
        }
        true
    }

    /// Starts one device of `shape` fenced at `size`: an added one from the stock (or one added
    /// now), recorded under its own mark before anything that can wait.
    fn start_one(&self, shape: DeviceShape, size: u64) -> Result<Box<dyn FencedDevice>> {
        let info = self.stock.supply_ahead(shape)?;
        let dev_id = info.dev_id;
        let mark = mark_of(&info, self.stock.parts().mark);
        if let Err(error) = write_record(&self.settings.records, dev_id, mark) {
            self.stock.discard_unstarted(dev_id, mark);
            return Err(crate::error::RemoteError::refused(
                format!("device {dev_id} cannot be recorded: {error}"),
                true,
            ));
        }
        // The device is deleted, and its record removed, only where it is still the unstarted
        // device of its mark: a record of a device left standing is the next sweep's.
        self.plane.start_fenced(info, shape, size).inspect_err(|_| {
            if self.stock.discard_unstarted(dev_id, mark) {
                let _ = remove_record(&self.settings.records, dev_id);
            }
        })
    }

    /// One sweep of the devices a gone process started ahead (`left`, its records at this
    /// process's start); answers those still to sweep (their mark's holder may live).
    fn sweep_once(&self, left: Vec<(u32, DeviceMark)>) -> Vec<(u32, DeviceMark)> {
        let parts = self.stock.parts();
        let mut by_mark: BTreeMap<DeviceMark, Vec<u32>> = BTreeMap::new();
        for (dev_id, mark) in left {
            by_mark.entry(mark).or_default().push(dev_id);
        }
        let mut again = Vec::new();
        for (mark, devices) in by_mark {
            // A predecessor's mark the stock took over is held here already.
            let file = if self.stock.keeps_mark(mark) {
                None
            } else {
                match probe_mark(&parts.mark_dir, mark) {
                    Ok(MarkState::Free(file)) => Some(file),
                    Ok(MarkState::Held) => {
                        again.extend(devices.into_iter().map(|dev_id| (dev_id, mark)));
                        continue;
                    }
                    Ok(MarkState::NoFile) | Err(_) => {
                        // No holder can be proven gone: the devices are never touched.
                        continue;
                    }
                }
            };
            for dev_id in devices {
                match parts.control.info(dev_id) {
                    Ok(info) if info.ublksrv_flags == mark.value() => {
                        let _turn = parts.turns.stop_turn(TURN_WAIT);
                        let _ = parts.control.stop(dev_id);
                        match parts.control.delete(dev_id) {
                            Ok(()) => {
                                let _ = remove_record(&self.settings.records, dev_id);
                                tracing::debug!(
                                    dev_id,
                                    "the sweep stopped a gone process's started device"
                                );
                            }
                            Err(errno) => {
                                tracing::debug!(
                                    dev_id,
                                    errno,
                                    "a gone process's started device cannot be deleted"
                                );
                                again.push((dev_id, mark));
                            }
                        }
                    }
                    // Gone, or another device now: the record is stale.
                    _ => {
                        let _ = remove_record(&self.settings.records, dev_id);
                    }
                }
            }
            if let Some(file) = file
                && !again.iter().any(|(_, m)| *m == mark)
                && parts.host.devices().is_ok_and(|devices| {
                    !devices.into_iter().any(|dev_id| {
                        parts
                            .control
                            .info(dev_id)
                            .is_ok_and(|info| info.ublksrv_flags == mark.value())
                    })
                })
            {
                let _ = file.remove();
            }
        }
        again
    }
}

/// `shape`'s thread: keeps it started until the keeper stops or is gone.
fn keep(ahead: &Weak<StartedAhead>, shape: DeviceShape) {
    while let Some(ahead) = ahead.upgrade() {
        if !ahead.keep_once(shape) {
            return;
        }
    }
}

/// The sweep thread: [`SWEEP_PASSES`] sweeps at most, [`SWEEP_GAP`] apart, while a device is
/// left. Answers the devices that are still there.
fn sweep(ahead: &Weak<StartedAhead>, mut left: Vec<(u32, DeviceMark)>) -> Vec<u32> {
    let ids = |left: &[(u32, DeviceMark)]| left.iter().map(|(dev_id, _)| *dev_id).collect();
    for pass in 0..SWEEP_PASSES {
        let Some(ahead) = ahead.upgrade() else {
            return ids(&left);
        };
        if ahead.state.lock().stopped {
            return ids(&left);
        }
        left = ahead.sweep_once(left);
        if left.is_empty() || pass + 1 == SWEEP_PASSES {
            return ids(&left);
        }
        let deadline = Instant::now() + SWEEP_GAP;
        let mut state = ahead.state.lock();
        while !state.stopped && Instant::now() < deadline {
            let _ = ahead.wake.wait_until(&mut state, deadline);
        }
    }
    ids(&left)
}

fn record_path(records: &std::path::Path, dev_id: u32) -> PathBuf {
    records.join(dev_id.to_string())
}

/// Writes a record whole: under another name, then renamed into place.
fn write_record(records: &std::path::Path, dev_id: u32, mark: DeviceMark) -> io::Result<()> {
    let staging = records.join(format!(".{dev_id}.tmp"));
    std::fs::write(&staging, mark.file_name())?;
    std::fs::rename(&staging, record_path(records, dev_id)).inspect_err(|_| {
        let _ = std::fs::remove_file(&staging);
    })
}

fn remove_record(records: &std::path::Path, dev_id: u32) -> io::Result<()> {
    match std::fs::remove_file(record_path(records, dev_id)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The records: each device and the mark it carries; a record holding no mark is removed.
fn read_records(records: &std::path::Path) -> Vec<(u32, DeviceMark)> {
    let Ok(entries) = std::fs::read_dir(records) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.filter_map(|entry| entry.ok()) {
        let Some(dev_id) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        match std::fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| DeviceMark::parse(text.trim()))
        {
            Some(mark) => out.push((dev_id, mark)),
            None => {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    out.sort_unstable();
    out
}

#[cfg(test)]
#[path = "ahead.test.rs"]
mod tests;

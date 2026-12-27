//! The device stock of the ublk plane: devices added ahead of demand under the process's mark
//! and never started, so a start takes one instead of waiting on the driver's add, which the
//! driver serves one at a time for the whole host.
//!
//! - [`PlaneStock`] keeps a [`DeviceStock`] of added devices. One refill thread a shape
//!   (`device-stock-q<N>d<D>`) keeps each shape at its target, yielding to starts through the
//!   plane's [`DeviceTurns`]. Each stocked device has a record `<system_dir>/device-stock/<id>`
//!   holding the mark it carries.
//! - At its opening the stock takes over the recorded devices of a predecessor that is gone,
//!   under its mark's lock, before any refill adds, of every valid shape; it keeps that lock for
//!   life.
//! - A `device-sweep` thread deletes what the opening did not keep, removes stale records and
//!   deletes the unstarted devices of every gone mark, each under the mark's lock, after reading
//!   the device again. Every deletion off a start's path (the sweep's, an idle shape's surplus)
//!   is paced as a refill is: it waits while a device starts and for the settle after the last.
//! - A release deletes every stocked device and stocks none again; a close ends the refills
//!   and leaves the stock in the kernel for the next process of the node.
//! - [`StockedPlane`] is the [`DevicePlane`] whose starts take from the stock.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_node_config::UblkPoolSettings;
use agentrun_ublk::{
    BlockBacking, CLASS_DIR, ControlCommands, DeviceCapabilities, DeviceMark, DeviceShape,
    DeviceStock, DeviceTurns, HostRoom, LIMIT_PATH, METRICS as UBLK_METRICS, MarkFile, MarkState,
    ObservedDevice, RefillContext, RefillDecision, SWEEP_RETRIES, SWEEP_RETRY_GAP, StockPolicy,
    StockShape, add_device, count_devices, delete_unstarted, list_devices, probe_mark, read_limit,
    take_mark,
};
use agentrun_ublk_sys::UblkDeviceInfo;
use parking_lot::{Condvar, Mutex};

use super::ahead::StartedAhead;
use super::{DevicePlane, PlaneDevice};
use crate::error::{RemoteError, Result};
use crate::records::backing::DeviceRecord;
use crate::service::StockRelease;
use crate::settings::ProcessSettings;

/// The stock's records, under the node's system directory.
pub const STOCK_DIR: &str = "device-stock";
/// How long a close waits for the refills to end.
pub const STOP_WAIT: Duration = Duration::from_secs(1);
/// How often an idle refill looks again (and falls quiet shapes back to their floors).
const IDLE_LOOK: Duration = Duration::from_secs(1);
/// A refill's failures are logged at most this often.
const FAILURE_LOG_EVERY: Duration = Duration::from_secs(60);
/// How often a close looks at its refills ending.
const STOP_LOOK: Duration = Duration::from_millis(5);

fn device_error(source: agentrun_ublk::UblkError) -> RemoteError {
    RemoteError::Device {
        source,
        location: snafu::location!(),
    }
}

/// Whether `info` is a device added and never started.
fn unstarted(info: &UblkDeviceInfo) -> bool {
    ObservedDevice {
        dev_id: info.dev_id,
        state: info.state,
        ublksrv_pid: info.ublksrv_pid,
        mark: info.ublksrv_flags,
    }
    .unstarted()
}

/// Deletes device `dev_id` where it is still unstarted and carries `mark`, read again first:
/// an ID a deletion freed may name another's device by now, and a device of another mark is
/// never this process's to delete. Answers whether it is gone: deleted, or no device has the ID.
pub(crate) fn delete_marked(
    control: &dyn ControlCommands,
    dev_id: u32,
    mark: DeviceMark,
) -> agentrun_ublk::Result<bool> {
    let info = match control.info(dev_id) {
        Ok(info) => info,
        Err(errno) if errno == rustix::io::Errno::NODEV.raw_os_error() => return Ok(true),
        Err(_) => return Ok(false),
    };
    if info.ublksrv_flags != mark.value() || !unstarted(&info) {
        return Ok(false);
    }
    delete_unstarted(control, dev_id, || Ok(())).map(|()| true)
}

/// The mark a supplied device carries; this process's own where it carries none.
pub(crate) fn mark_of(info: &UblkDeviceInfo, own: DeviceMark) -> DeviceMark {
    DeviceMark::new(info.ublksrv_flags).unwrap_or(own)
}

/// The shape a device was added with.
fn shape_of(info: &UblkDeviceInfo) -> DeviceShape {
    DeviceShape {
        queues: info.nr_hw_queues,
        queue_depth: info.queue_depth,
        max_io_bytes: info.max_io_buf_bytes,
    }
}

/// The host's ublk devices as the stock counts them.
pub trait HostDevices: Send + Sync + fmt::Debug {
    /// The IDs of the host's devices, ascending.
    fn devices(&self) -> agentrun_ublk::Result<Vec<u32>>;
    /// The driver's limit and the host's count.
    fn room(&self) -> agentrun_ublk::Result<HostRoom>;
}

/// The kernel's devices: its ublk character devices and the driver's limit.
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelHost;

impl HostDevices for KernelHost {
    fn devices(&self) -> agentrun_ublk::Result<Vec<u32>> {
        list_devices(Path::new(CLASS_DIR))
    }

    fn room(&self) -> agentrun_ublk::Result<HostRoom> {
        room_at(Path::new(LIMIT_PATH), Path::new(CLASS_DIR))
    }
}

/// The room of a host whose driver states its limit in `limit_file` and whose devices are listed
/// in `class_dir`. A driver without the limit's parameter states none: the host counts no limit
/// (warned about once). Any other failure fails, which a refill reads as a full host.
pub(crate) fn room_at(limit_file: &Path, class_dir: &Path) -> agentrun_ublk::Result<HostRoom> {
    let limit = match read_limit(limit_file) {
        Ok(limit) => limit,
        Err(error) if not_found(&error) => {
            if !NO_LIMIT_WARNED.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    %error,
                    "the ublk driver states no device limit; refills count no host limit"
                );
            }
            NO_LIMIT
        }
        Err(error) => return Err(error),
    };
    Ok(HostRoom {
        limit,
        count: count_devices(class_dir)?,
    })
}

/// The limit of a driver that states none: refills count no host limit.
pub(crate) const NO_LIMIT: u32 = u32::MAX;

/// Whether the driver's statement of no limit was warned about.
static NO_LIMIT_WARNED: AtomicBool = AtomicBool::new(false);

/// Whether `error` is a file that does not exist: a driver without the limit's parameter.
fn not_found(error: &agentrun_ublk::UblkError) -> bool {
    matches!(
        error,
        agentrun_ublk::UblkError::Io { error, .. } if error.kind() == io::ErrorKind::NotFound
    )
}

/// What the stock works with: the plane's control commands, turns, capabilities and mark.
pub struct StockParts {
    pub control: Arc<dyn ControlCommands>,
    pub turns: Arc<DeviceTurns>,
    pub caps: DeviceCapabilities,
    /// The mark this process adds its devices under.
    pub mark: DeviceMark,
    /// Where every process of the node holds its mark's file.
    pub mark_dir: PathBuf,
    pub host: Arc<dyn HostDevices>,
}

impl fmt::Debug for StockParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StockParts")
            .field("caps", &self.caps)
            .field("mark", &self.mark)
            .field("mark_dir", &self.mark_dir)
            .finish_non_exhaustive()
    }
}

/// The stock's rules and shapes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockSettings {
    pub policy: StockPolicy,
    /// A memory device's shape, and the devices kept ready of it.
    pub memory: DeviceShape,
    pub memory_floor: u32,
    /// A served disk's shape, and the devices kept ready of it.
    pub disk: DeviceShape,
    pub disk_floor: u32,
    /// The most shapes refilled: the refill threads' term of the thread bound.
    pub max_shapes: usize,
    /// How long one pass of deletions waits for the starts to pause.
    pub pass_yield: Duration,
    /// The records' directory.
    pub records: PathBuf,
}

/// How long one pass of deletions waits for the starts to pause, over all its devices.
pub const PASS_YIELD: Duration = Duration::from_secs(5);

/// How long each deletion still waits once its pass has waited that long.
pub const LATE_YIELD: Duration = Duration::from_millis(100);

impl StockSettings {
    /// The settings of `pool.ublk`, with memory devices of `memory_queues` queues of the disk's
    /// depth and transfer.
    pub fn new(pool: &UblkPoolSettings, memory_queues: u32, settings: &ProcessSettings) -> Self {
        let disk = settings.driver.disk;
        let memory = DeviceShape {
            queues: u16::try_from(memory_queues).unwrap_or(disk.queues),
            ..disk
        };
        StockSettings {
            policy: StockPolicy {
                high_watermark: pool.high_watermark,
                ..StockPolicy::default()
            },
            memory,
            memory_floor: pool.memory.low_watermark,
            disk,
            disk_floor: pool.disk.low_watermark,
            max_shapes: usize::try_from(crate::bound::refill_threads(
                settings.bounds.device_queues,
                settings.bounds.max_vcpus,
            ))
            .unwrap_or(usize::MAX),
            pass_yield: PASS_YIELD,
            records: settings.unit.system_dir.join(STOCK_DIR),
        }
    }

    /// No added device is stocked from the start for a kind `ahead` keeps started: its
    /// devices are started ahead instead.
    pub fn without_started(mut self, ahead: &super::ahead::AheadSettings) -> Self {
        if ahead.keeps(self.memory) {
            self.memory_floor = 0;
        }
        if ahead.keeps(self.disk) {
            self.disk_floor = 0;
        }
        self
    }
}

#[derive(Debug)]
struct State {
    stock: DeviceStock<UblkDeviceInfo>,
    /// The host's count and when it was read; none before the first read.
    room: Option<(HostRoom, Instant)>,
    stopped: bool,
    /// The shapes a refill thread keeps.
    refilled: BTreeSet<DeviceShape>,
    /// Whether the disks' floor was declared (at the opening where the shapes are one, else at
    /// the first disk start).
    disk_declared: bool,
    failure_logged: Option<Instant>,
}

/// The process's device stock.
pub struct PlaneStock {
    parts: StockParts,
    settings: StockSettings,
    state: Mutex<State>,
    /// Wakes the refills (a take, a stop) and the sweep (a stop).
    wake: Condvar,
    threads: Mutex<Vec<JoinHandle<()>>>,
    /// The marks of predecessors whose devices the opening took over: held for life, so no
    /// sweep deletes what this process stocks.
    kept: Mutex<Vec<MarkFile>>,
    /// The devices of kept marks the opening did not keep, for the sweep.
    unkept: Mutex<Vec<(u32, DeviceMark)>>,
}

impl fmt::Debug for PlaneStock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaneStock")
            .field("parts", &self.parts)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl PlaneStock {
    /// Opens the stock: declares the memory devices' floor (and the disks' where the two
    /// shapes are one), takes over a gone predecessor's recorded devices, then starts the
    /// refills and the sweep.
    pub fn open(parts: StockParts, settings: StockSettings) -> Arc<Self> {
        let mut stock = DeviceStock::new(settings.policy);
        stock.declare(settings.memory, settings.memory_floor);
        let disk_declared = settings.disk == settings.memory;
        if disk_declared {
            stock.declare(settings.disk, settings.disk_floor);
        }
        if let Err(error) = std::fs::create_dir_all(&settings.records) {
            tracing::warn!(
                dir = %settings.records.display(),
                %error,
                "the device stock's records directory cannot be made; refills record nothing"
            );
        }
        let this = Arc::new(PlaneStock {
            parts,
            settings,
            state: Mutex::new(State {
                stock,
                room: None,
                stopped: false,
                refilled: BTreeSet::new(),
                disk_declared,
                failure_logged: None,
            }),
            wake: Condvar::new(),
            threads: Mutex::new(Vec::new()),
            kept: Mutex::new(Vec::new()),
            unkept: Mutex::new(Vec::new()),
        });
        this.take_over();
        // The first count, before any refill: a driver's real limit is checked against the
        // stocks it could hold.
        if let Some(room) = this.recount().filter(|room| room.limit != NO_LIMIT) {
            for warning in room.warnings(this.settings.policy.high_watermark) {
                tracing::warn!("{warning}");
            }
        }
        let shapes: Vec<DeviceShape> = {
            let mut state = this.state.lock();
            this.publish(&state.stock);
            let shapes: Vec<DeviceShape> = state.stock.shapes().collect();
            state.refilled.extend(shapes.iter().copied());
            shapes
        };
        for shape in shapes {
            this.spawn_refill(shape);
        }
        this.spawn_sweep();
        this
    }

    /// A start's device of `shape`: a stocked one, its record removed first; or, where none is
    /// stocked or its record cannot be removed, one added now under the mark. A miss raises the
    /// shape's target, unless the shape is past the shapes the stock refills. Blocking.
    pub fn supply(self: &Arc<Self>, shape: DeviceShape) -> Result<UblkDeviceInfo> {
        let now = Instant::now();
        let (taken, refill) = {
            let mut state = self.state.lock();
            let known = state.stock.shapes().any(|s| s == shape);
            let room = state.stock.shapes().count() < self.settings.max_shapes;
            if known || (room && !state.stopped) {
                if shape == self.settings.disk && !state.disk_declared {
                    state.disk_declared = true;
                    state.stock.declare(shape, self.settings.disk_floor);
                }
                let taken = state.stock.take(shape, now);
                let refill = !state.stopped && state.refilled.insert(shape);
                self.publish(&state.stock);
                (taken, refill)
            } else {
                (None, false)
            }
        };
        UBLK_METRICS.stock_take(taken.is_some());
        self.wake.notify_all();
        if refill {
            self.spawn_refill(shape);
        }
        if let Some(info) = taken {
            match self.remove_record(info.dev_id) {
                Ok(()) => return Ok(info),
                Err(error) => {
                    tracing::warn!(
                        dev_id = info.dev_id,
                        %error,
                        "a stocked device's record cannot be removed; the start adds its own"
                    );
                    let _ = delete_unstarted(self.parts.control.as_ref(), info.dev_id, || Ok(()));
                }
            }
        }
        add_device(
            self.parts.control.as_ref(),
            shape,
            self.parts.caps.add_flags(),
            self.parts.mark,
        )
        .map_err(device_error)
    }

    /// A start ahead's device of `shape`: a stocked one (no demand counted, no target raised),
    /// its record removed first, or one added now under the mark. Blocking.
    pub fn supply_ahead(&self, shape: DeviceShape) -> Result<UblkDeviceInfo> {
        let taken = {
            let mut state = self.state.lock();
            let taken = state.stock.take_ahead(shape);
            self.publish(&state.stock);
            taken
        };
        self.wake.notify_all();
        if let Some(info) = taken {
            if self.remove_record(info.dev_id).is_ok() {
                return Ok(info);
            }
            let _ = delete_unstarted(self.parts.control.as_ref(), info.dev_id, || Ok(()));
        }
        add_device(
            self.parts.control.as_ref(),
            shape,
            self.parts.caps.add_flags(),
            self.parts.mark,
        )
        .map_err(device_error)
    }

    /// What the stock works with.
    pub fn parts(&self) -> &StockParts {
        &self.parts
    }

    /// Deletes `dev_id`, a supplied device its start did not start and which carried `mark`:
    /// only where this process holds `mark` and the device read again is still unstarted and
    /// carries it, since the ID a failed start's own take-down freed may name another process's
    /// device by now. Its record goes only once it is known gone. Answers whether it is gone.
    /// Blocking.
    pub fn discard_unstarted(&self, dev_id: u32, mark: DeviceMark) -> bool {
        if !self.keeps_mark(mark) {
            return false;
        }
        match delete_marked(self.parts.control.as_ref(), dev_id, mark) {
            Ok(true) => {
                let _ = self.remove_record(dev_id);
                true
            }
            Ok(false) => false,
            Err(error) => {
                tracing::warn!(dev_id, %error, "a device its start did not start cannot be deleted");
                false
            }
        }
    }

    /// The devices stocked of `shape`.
    pub fn available(&self, shape: DeviceShape) -> u32 {
        self.state.lock().stock.available(shape)
    }

    /// `shape`'s target.
    pub fn target(&self, shape: DeviceShape) -> u32 {
        self.state.lock().stock.target(shape)
    }

    /// Whether this process holds `mark`'s lock: its own, or a predecessor's it took over.
    pub fn keeps_mark(&self, mark: DeviceMark) -> bool {
        mark == self.parts.mark || self.kept.lock().iter().any(|file| file.mark() == mark)
    }

    /// Tells the refills and the sweep to end; a take still hands out a stocked device, and a
    /// new shape gets no refill.
    pub fn signal_stop(&self) {
        self.state.lock().stopped = true;
        self.wake.notify_all();
    }

    /// Ends the refills within [`STOP_WAIT`] and leaves the stock in the kernel, recorded, for
    /// the next process of the node. Blocking.
    pub fn close(&self) {
        self.signal_stop();
        let deadline = Instant::now() + STOP_WAIT;
        let threads = std::mem::take(&mut *self.threads.lock());
        while threads.iter().any(|t| !t.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(STOP_LOOK);
        }
        let mut left = 0usize;
        for thread in threads {
            if thread.is_finished() {
                let _ = thread.join();
            } else {
                left += 1;
            }
        }
        let stocked: u32 = {
            let state = self.state.lock();
            state.stock.shapes().map(|s| state.stock.available(s)).sum()
        };
        tracing::info!(
            stocked,
            left,
            "the device stock is closed and left in the kernel"
        );
    }

    /// Sets the stock's gauges.
    fn publish(&self, stock: &DeviceStock<UblkDeviceInfo>) {
        let memory = self.settings.memory;
        let disk = self.settings.disk;
        UBLK_METRICS.stock_level(
            StockShape::Memory,
            stock.available(memory),
            stock.target(memory),
        );
        if disk == memory {
            UBLK_METRICS.stock_level(StockShape::Disk, 0, 0);
        } else {
            UBLK_METRICS.stock_level(StockShape::Disk, stock.available(disk), stock.target(disk));
        }
        let (available, target) =
            stock
                .shapes()
                .filter(|&s| s != memory && s != disk)
                .fold((0u32, 0u32), |(a, t), s| {
                    (
                        a.saturating_add(stock.available(s)),
                        t.saturating_add(stock.target(s)),
                    )
                });
        UBLK_METRICS.stock_level(StockShape::Other, available, target);
    }

    fn record_path(&self, dev_id: u32) -> PathBuf {
        self.settings.records.join(dev_id.to_string())
    }

    /// Writes `dev_id`'s record whole: under another name, then renamed into place, so a sweep
    /// never reads a record half written.
    fn write_record(&self, dev_id: u32, mark: DeviceMark) -> io::Result<()> {
        let staging = self.settings.records.join(format!(".{dev_id}.tmp"));
        std::fs::write(&staging, mark.file_name())?;
        std::fs::rename(&staging, self.record_path(dev_id)).inspect_err(|_| {
            let _ = std::fs::remove_file(&staging);
        })
    }

    fn remove_record(&self, dev_id: u32) -> io::Result<()> {
        match std::fs::remove_file(self.record_path(dev_id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// The records: each device and the mark its record holds (none where it holds no mark).
    fn records(&self) -> Vec<(u32, Option<DeviceMark>)> {
        let Ok(entries) = std::fs::read_dir(&self.settings.records) else {
            return Vec::new();
        };
        let mut records: Vec<(u32, Option<DeviceMark>)> = entries
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let dev_id = entry.file_name().to_str()?.parse::<u32>().ok()?;
                let mark = std::fs::read_to_string(entry.path())
                    .ok()
                    .and_then(|text| DeviceMark::parse(text.trim()));
                Some((dev_id, mark))
            })
            .collect();
        records.sort_unstable();
        records
    }

    /// Takes over the recorded devices of every gone predecessor, under its mark's lock: each
    /// still carrying the mark, unstarted, added alike and of a valid shape, whatever shapes the
    /// stock keeps so far (an adopted shape is kept from then on, its refill spawned with the
    /// others'), while the shapes stay within those the stock refills. The records of a mark
    /// with no file go; its devices are never touched.
    fn take_over(&self) -> usize {
        let own = self.parts.mark;
        let mut by_mark: BTreeMap<DeviceMark, Vec<u32>> = BTreeMap::new();
        for (dev_id, mark) in self.records() {
            if let Some(mark) = mark.filter(|&mark| mark != own) {
                by_mark.entry(mark).or_default().push(dev_id);
            }
        }
        let mut taken = 0usize;
        for (mark, devices) in by_mark {
            let file = match take_mark(&self.parts.mark_dir, mark, std::thread::sleep) {
                Ok(MarkState::Free(file)) => file,
                Ok(MarkState::Held) => continue,
                Ok(MarkState::NoFile) => {
                    for dev_id in devices {
                        let _ = self.remove_record(dev_id);
                    }
                    continue;
                }
                Err(error) => {
                    tracing::debug!(mark = %mark.file_name(), %error, "a predecessor's mark cannot be read");
                    continue;
                }
            };
            let mut adopted = 0usize;
            let mut unkept = Vec::new();
            {
                let mut state = self.state.lock();
                for dev_id in devices {
                    let Ok(info) = self.parts.control.info(dev_id) else {
                        continue;
                    };
                    if info.ublksrv_flags != mark.value() || !unstarted(&info) {
                        continue;
                    }
                    let shape = shape_of(&info);
                    let refilled = state.stock.shapes().any(|s| s == shape)
                        || state.stock.shapes().count() < self.settings.max_shapes;
                    if self.parts.caps.adds_alike(info.flags)
                        && shape.validate().is_ok()
                        && refilled
                    {
                        state.stock.adopt(shape, info);
                        adopted += 1;
                    } else {
                        unkept.push((dev_id, mark));
                    }
                }
            }
            if adopted > 0 {
                self.kept.lock().push(file);
                self.unkept.lock().extend(unkept);
            }
            // Where none was kept, the lock goes with the file: the sweep takes it again.
            taken += adopted;
        }
        if taken > 0 {
            tracing::info!(
                devices = taken,
                "took the devices an earlier process stocked"
            );
        }
        taken
    }

    fn spawn_refill(self: &Arc<Self>, shape: DeviceShape) {
        let stock = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name(format!(
                "device-stock-q{}d{}",
                shape.queues, shape.queue_depth
            ))
            .spawn(move || refill(&stock, shape));
        match spawned {
            Ok(thread) => self.threads.lock().push(thread),
            Err(error) => {
                self.state.lock().refilled.remove(&shape);
                tracing::warn!(queues = shape.queues, %error, "a refill thread cannot start");
            }
        }
    }

    fn spawn_sweep(self: &Arc<Self>) {
        let stock = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name("device-sweep".to_owned())
            .spawn(move || sweep(&stock));
        match spawned {
            Ok(thread) => self.threads.lock().push(thread),
            Err(error) => tracing::warn!(%error, "the device sweep cannot start"),
        }
    }

    /// One step of `shape`'s refill; false once the stock stops.
    fn refill_once(&self, shape: DeviceShape) -> bool {
        let starting = self.parts.turns.starting();
        let last_start = self.parts.turns.last_start();
        let mut state = self.state.lock();
        if state.stopped {
            return false;
        }
        let now = Instant::now();
        let Some((room, room_read_at)) = state.room else {
            drop(state);
            self.recount();
            return true;
        };
        let ctx = RefillContext {
            now,
            room,
            room_read_at,
            starting,
            last_start,
        };
        match state.stock.refill(shape, &ctx) {
            RefillDecision::Add => {
                state.stock.begin_add(shape);
                drop(state);
                self.add(shape);
            }
            RefillDecision::Recount => {
                drop(state);
                self.recount();
            }
            RefillDecision::Wait(wait) => {
                self.wake.wait_for(&mut state, wait.min(IDLE_LOOK));
            }
            RefillDecision::Idle => {
                let surplus = state.stock.decay(now);
                if surplus.is_empty() {
                    self.wake.wait_for(&mut state, IDLE_LOOK);
                } else {
                    self.publish(&state.stock);
                    drop(state);
                    let yields_until = self.pass();
                    for info in surplus {
                        if self.paced(yields_until) {
                            self.delete_stocked(&info);
                        } else {
                            self.state.lock().stock.adopt(shape_of(&info), info);
                        }
                    }
                }
            }
        }
        true
    }

    /// A refill's add of `shape`: the device is added under the mark and recorded, or the
    /// shape backs off.
    fn add(&self, shape: DeviceShape) {
        let began = Instant::now();
        let added = add_device(
            self.parts.control.as_ref(),
            shape,
            self.parts.caps.add_flags(),
            self.parts.mark,
        );
        let took = began.elapsed();
        let added = match added {
            Ok(info) => match self.write_record(info.dev_id, self.parts.mark) {
                Ok(()) => Ok(info),
                Err(error) => {
                    let _ = delete_unstarted(self.parts.control.as_ref(), info.dev_id, || Ok(()));
                    Err(format!(
                        "device {} cannot be recorded: {error}",
                        info.dev_id
                    ))
                }
            },
            Err(error) => Err(error.to_string()),
        };
        let now = Instant::now();
        let mut state = self.state.lock();
        match added {
            Ok(info) => {
                let back = state.stock.added(shape, info, took, now);
                self.publish(&state.stock);
                drop(state);
                if let Some(info) = back {
                    self.delete_stocked(&info);
                }
            }
            Err(reason) => {
                state.stock.add_failed(shape, now);
                UBLK_METRICS.refill_failed();
                let log = state
                    .failure_logged
                    .is_none_or(|at| now.saturating_duration_since(at) >= FAILURE_LOG_EVERY);
                if log {
                    state.failure_logged = Some(now);
                }
                drop(state);
                if log {
                    tracing::warn!(
                        queues = shape.queues,
                        queue_depth = shape.queue_depth,
                        reason,
                        "a refill's add failed; the shape backs off"
                    );
                }
            }
        }
    }

    /// Reads the host's count, answering the room it read. A count that cannot be read lets no
    /// refill add.
    fn recount(&self) -> Option<HostRoom> {
        let room = self.parts.host.room();
        let now = Instant::now();
        let mut state = self.state.lock();
        state.stock.counted();
        match room {
            Ok(room) => {
                UBLK_METRICS.host_room(room.count, room.limit);
                state.room = Some((room, now));
                Some(room)
            }
            Err(error) => {
                state.room = Some((HostRoom { limit: 0, count: 0 }, now));
                let log = state
                    .failure_logged
                    .is_none_or(|at| now.saturating_duration_since(at) >= FAILURE_LOG_EVERY);
                if log {
                    state.failure_logged = Some(now);
                    drop(state);
                    tracing::warn!(%error, "the host's ublk devices cannot be counted; refills wait");
                }
                None
            }
        }
    }

    /// Until when a pass of deletions that begins now waits for the starts to pause.
    fn pass(&self) -> Instant {
        Instant::now() + self.settings.pass_yield
    }

    /// Waits while a device starts and for the settle after the last start, as a refill yields:
    /// the driver serves a deletion as it serves an add, one at a time for the whole host. Starts
    /// that never pause hold a pass up until `yields_until`, and each deletion after that for
    /// [`LATE_YIELD`]: the devices of a gone process count against the host's limit until they
    /// are deleted. Answers false where the stock stops first.
    fn paced(&self, yields_until: Instant) -> bool {
        let settle = self.settings.policy.yield_after_start;
        let until = yields_until.max(Instant::now() + LATE_YIELD);
        loop {
            let starting = self.parts.turns.starting();
            let since = self.parts.turns.last_start().map(|at| at.elapsed());
            let wait = if starting {
                settle
            } else {
                since.map_or(Duration::ZERO, |since| settle.saturating_sub(since))
            };
            let wait = wait.min(until.saturating_duration_since(Instant::now()));
            let mut state = self.state.lock();
            if state.stopped {
                return false;
            }
            if wait.is_zero() {
                return true;
            }
            let _ = self
                .wake
                .wait_for(&mut state, wait.max(Duration::from_millis(1)));
        }
    }

    /// Deletes a stocked device with its record, read again first: only where it is still the
    /// unstarted device of the mark it was stocked with.
    fn delete_stocked(&self, info: &UblkDeviceInfo) -> bool {
        let dev_id = info.dev_id;
        let _ = self.remove_record(dev_id);
        let mark = mark_of(info, self.parts.mark);
        match delete_marked(self.parts.control.as_ref(), dev_id, mark) {
            Ok(gone) => gone,
            Err(error) => {
                tracing::debug!(dev_id, %error, "a stocked device cannot be deleted");
                false
            }
        }
    }

    /// Deletes `dev_id` of the gone `mark`, whose lock the caller holds: paced against starts by
    /// its pass, and only where the device read again is still that mark's unstarted device. Answers
    /// whether the device needs nothing more (deleted, gone, or no longer that device).
    fn delete_gone(&self, dev_id: u32, mark: DeviceMark, yields_until: Instant) -> bool {
        if !self.paced(yields_until) {
            return false;
        }
        match self.parts.control.info(dev_id) {
            Ok(info) if info.ublksrv_flags == mark.value() && unstarted(&info) => {
                let _ = self.remove_record(dev_id);
                match delete_unstarted(self.parts.control.as_ref(), dev_id, || Ok(())) {
                    Ok(()) => {
                        tracing::debug!(dev_id, mark = %mark.file_name(), "the sweep deleted a gone process's device");
                        true
                    }
                    Err(error) => {
                        tracing::debug!(dev_id, %error, "the sweep cannot delete a device");
                        false
                    }
                }
            }
            _ => true,
        }
    }

    /// The marks the host's devices carry, the host read once: one `GET_DEV_INFO` a device.
    /// None where the host cannot be read.
    fn borne(&self) -> Option<BTreeSet<u64>> {
        let devices = self.parts.host.devices().ok()?;
        Some(
            devices
                .into_iter()
                .filter_map(|dev_id| self.parts.control.info(dev_id).ok())
                .map(|info| info.ublksrv_flags)
                .collect(),
        )
    }

    /// One sweep; answers whether it should run again (a predecessor named in the records is
    /// still held, or a deletion waited out a start).
    fn sweep_once(&self) -> bool {
        let mut again = false;
        let yields_until = self.pass();
        let unkept = std::mem::take(&mut *self.unkept.lock());
        for (dev_id, mark) in unkept {
            if !self.delete_gone(dev_id, mark, yields_until) {
                self.unkept.lock().push((dev_id, mark));
                again = true;
            }
        }
        // The records first, then the devices: a recorded device was added before its record.
        // The host's devices are read once here for every mark the pass looks at.
        let records = self.records();
        let devices = match self.parts.host.devices() {
            Ok(devices) => devices,
            Err(error) => {
                tracing::debug!(%error, "the sweep cannot list the host's devices");
                return true;
            }
        };
        let observed: BTreeMap<u32, UblkDeviceInfo> = devices
            .into_iter()
            .filter_map(|dev_id| {
                self.parts
                    .control
                    .info(dev_id)
                    .ok()
                    .map(|info| (dev_id, info))
            })
            .collect();
        for (dev_id, mark) in &records {
            let stale = match (observed.get(dev_id), mark) {
                (Some(info), Some(mark)) => info.ublksrv_flags != mark.value() || !unstarted(info),
                _ => true,
            };
            if stale {
                let _ = self.remove_record(*dev_id);
            }
        }
        let named: BTreeSet<DeviceMark> = records.iter().filter_map(|(_, mark)| *mark).collect();
        let mut by_mark: BTreeMap<DeviceMark, Vec<u32>> = BTreeMap::new();
        for (dev_id, info) in &observed {
            let Some(mark) = DeviceMark::new(info.ublksrv_flags) else {
                continue;
            };
            if unstarted(info) && !self.keeps_mark(mark) {
                by_mark.entry(mark).or_default().push(*dev_id);
            }
        }
        // Gone marks whose devices are all dealt with, their locks held: their files go below.
        let mut emptied: Vec<MarkFile> = Vec::new();
        for (mark, devices) in by_mark {
            match probe_mark(&self.parts.mark_dir, mark) {
                Ok(MarkState::Free(file)) => {
                    let mut left = false;
                    for dev_id in devices {
                        left |= !self.delete_gone(dev_id, mark, yields_until);
                    }
                    if left {
                        again = true;
                    } else {
                        emptied.push(file);
                    }
                }
                Ok(MarkState::Held) => again |= named.contains(&mark),
                Ok(MarkState::NoFile) => {}
                Err(error) => {
                    tracing::debug!(mark = %mark.file_name(), %error, "the sweep cannot read a mark");
                }
            }
        }
        emptied.extend(self.unborne_marks(&observed));
        // The host is read once more for all of them, after the deletions: a file goes only
        // where no device carries its mark, whatever its process added before it went.
        if !emptied.is_empty()
            && let Some(borne) = self.borne()
        {
            for file in emptied {
                if !borne.contains(&file.mark().value()) {
                    let _ = file.remove();
                }
            }
        }
        again
    }

    /// The gone marks no device of `observed` carries, their locks taken: their files go once
    /// the host read again says no device carries them either.
    fn unborne_marks(&self, observed: &BTreeMap<u32, UblkDeviceInfo>) -> Vec<MarkFile> {
        let mut unborne = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.parts.mark_dir) else {
            return unborne;
        };
        let borne: BTreeSet<u64> = observed.values().map(|info| info.ublksrv_flags).collect();
        for entry in entries.filter_map(|entry| entry.ok()) {
            let Some(mark) = entry.file_name().to_str().and_then(DeviceMark::parse) else {
                continue;
            };
            if self.keeps_mark(mark) || borne.contains(&mark.value()) {
                continue;
            }
            if let Ok(MarkState::Free(file)) = probe_mark(&self.parts.mark_dir, mark) {
                unborne.push(file);
            }
        }
        unborne
    }
}

/// `shape`'s refill thread: steps until the stock stops or is gone.
fn refill(stock: &Weak<PlaneStock>, shape: DeviceShape) {
    while let Some(stock) = stock.upgrade() {
        if !stock.refill_once(shape) {
            return;
        }
    }
}

/// The sweep thread: a sweep at the start, then again [`SWEEP_RETRY_GAP`] apart, at most
/// [`SWEEP_RETRIES`] times, while one asks to run again.
fn sweep(stock: &Weak<PlaneStock>) {
    for round in 0..=SWEEP_RETRIES {
        let Some(stock) = stock.upgrade() else {
            return;
        };
        if stock.state.lock().stopped || !stock.sweep_once() || round == SWEEP_RETRIES {
            return;
        }
        let deadline = Instant::now() + SWEEP_RETRY_GAP;
        let mut state = stock.state.lock();
        while !state.stopped && Instant::now() < deadline {
            let _ = stock.wake.wait_until(&mut state, deadline);
        }
    }
}

impl StockRelease for PlaneStock {
    fn release(&self) -> Result<u64> {
        let devices = {
            let mut state = self.state.lock();
            let devices = state.stock.release();
            self.publish(&state.stock);
            devices
        };
        self.wake.notify_all();
        let mut deleted = 0u64;
        for info in devices {
            if self.delete_stocked(&info) {
                deleted += 1;
            }
        }
        tracing::info!(deleted, "the device stock was released");
        Ok(deleted)
    }

    fn close(&self) {
        PlaneStock::close(self);
    }
}

/// A plane that brings up devices someone else added: the stock's.
pub trait AddedPlane: Send + Sync + fmt::Debug {
    /// The mark this process adds its devices under.
    fn mark(&self) -> u64;

    /// The plane's starts and stops.
    fn turns(&self) -> &Arc<DeviceTurns>;

    /// Starts the added, unstarted device `info` of `shape`, presenting `size` read-only bytes
    /// of `backing`. Blocking.
    fn bring_up_added(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>>;

    /// As [`DevicePlane::recover`].
    fn recover(
        &self,
        record: &DeviceRecord,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>>;

    /// As [`DevicePlane::recovery`].
    fn recovery(&self) -> DeviceRecovery;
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
}

impl<P: AddedPlane> DevicePlane for StockedPlane<P> {
    fn mark(&self) -> u64 {
        self.plane.mark()
    }

    fn bring_up(
        &self,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        let _start = self.plane.turns().begin_start();
        if let Some(device) = self
            .ahead
            .as_ref()
            .and_then(|ahead| ahead.take(shape, size))
        {
            return Ok(device.bind(backing));
        }
        let info = self.stock.supply(shape)?;
        let (dev_id, mark) = (info.dev_id, mark_of(&info, self.stock.parts().mark));
        self.plane
            .bring_up_added(info, shape, size, backing)
            .inspect_err(|_| {
                self.stock.discard_unstarted(dev_id, mark);
            })
    }

    fn recover(
        &self,
        record: &DeviceRecord,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        self.plane.recover(record, backing)
    }

    fn recovery(&self) -> DeviceRecovery {
        self.plane.recovery()
    }

    fn stock(&self) -> Option<Arc<dyn StockRelease>> {
        Some(Arc::new(Supplies {
            stock: Arc::clone(&self.stock),
            ahead: self.ahead.clone(),
        }))
    }
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;

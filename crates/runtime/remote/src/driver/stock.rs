//! The device stock of the ublk plane: devices added ahead of demand under the process's mark
//! and never started, so a start takes one instead of waiting on the driver's add, which the
//! driver serves one at a time for the whole host.
//!
//! - [`PlaneStock`] keeps a [`DeviceStock`] of added devices. One refill thread a shape
//!   (`device-stock-q<N>d<D>`) keeps each shape at its target, yielding to starts through the
//!   plane's [`DeviceTurns`]. Each stocked device has a record `<system_dir>/device-stock/<id>`
//!   holding the mark it carries, and is in this process's hands ([`super::hand`]).
//! - At its opening the stock takes over the recorded devices of a predecessor that is gone,
//!   under its mark's lock, before any refill adds, of every valid shape; it keeps that lock for
//!   life.
//! - What else gone processes left is the sweep's ([`super::sweep`]), which starts once every
//!   served device was taken back or given up. Every deletion off a start's path (the sweep's, an
//!   idle shape's surplus) is paced as a refill is: it waits while a device starts and for the
//!   settle after the last.
//! - A release deletes every stocked device and stocks none again; a close ends the refills
//!   and leaves the stock in the kernel for the next process of the node.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_node_config::UblkPoolSettings;
use agentrun_ublk::{
    BlockFile, CLASS_DIR, ControlCommands, DeviceCapabilities, DeviceMark, DeviceShape,
    DeviceStock, DeviceTurns, DiskIdentity, HeldMarks, HostRoom, KernelNodes, LIMIT_PATH,
    METRICS as UBLK_METRICS, MayDelete, ObservedDevice, RECOUNT_EVERY, RefillContext,
    RefillDecision, StockPolicy, StockShape, add_device, count_devices, delete_device,
    disk_identity, list_devices, quiesce_wait, read_limit,
};
use agentrun_ublk_sys::UblkDeviceInfo;
use parking_lot::{Condvar, Mutex};

use super::hand::{DevicesInHand, InHand, StartedState};
use crate::error::{RemoteError, Result};
use crate::service::StockRelease;
use crate::settings::ProcessSettings;

/// The stock's records, under the node's system directory.
pub const STOCK_DIR: &str = "device-stock";
/// How long a close waits for the refills to end.
pub const STOP_WAIT: Duration = Duration::from_secs(1);
/// How often an idle refill looks again (and falls quiet shapes back to their floors).
const IDLE_LOOK: Duration = Duration::from_secs(1);
/// How often the host's devices are counted for the beats while a device starts or the room is
/// low.
const ROOM_LOOK: Duration = Duration::from_secs(1);
/// A refill's failures are logged at most this often.
const FAILURE_LOG_EVERY: Duration = Duration::from_secs(60);
/// How often a close looks at its refills ending.
const STOP_LOOK: Duration = Duration::from_millis(5);
/// How long a release waits for the sweep of what gone processes left.
const RELEASE_SWEEP_WAIT: Duration = Duration::from_secs(30);

pub(crate) fn device_error(source: agentrun_ublk::UblkError) -> RemoteError {
    RemoteError::Device {
        source,
        location: snafu::location!(),
    }
}

/// Whether `info` is a device added and never started.
pub(super) fn unstarted(info: &UblkDeviceInfo) -> bool {
    ObservedDevice {
        dev_id: info.dev_id,
        state: info.state,
        ublksrv_pid: info.ublksrv_pid,
        mark: info.ublksrv_flags,
    }
    .unstarted()
}

/// The shape a device was added with.
fn shape_of(info: &UblkDeviceInfo) -> DeviceShape {
    DeviceShape {
        queues: info.nr_hw_queues,
        queue_depth: info.queue_depth,
        max_io_bytes: info.max_io_buf_bytes,
    }
}

/// The host's ublk devices as sysfs shows them.
pub trait HostDevices: Send + Sync + fmt::Debug {
    /// The IDs of the devices that have a character device, ascending. One that was deleted and
    /// that something still has open has none.
    fn devices(&self) -> agentrun_ublk::Result<Vec<u32>>;
    /// The disk of device `dev_id`; none where it has none.
    fn disk(&self, dev_id: u32) -> agentrun_ublk::Result<Option<DiskIdentity>>;
    /// The number of the disk that `device` is open on; none where that is not asked.
    fn opened(&self, device: &BlockFile) -> agentrun_ublk::Result<Option<u64>>;
    /// How long the driver may take to notice that the server of `dev_id` died.
    fn quiesce_wait(&self, dev_id: u32) -> Duration;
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

    fn disk(&self, dev_id: u32) -> agentrun_ublk::Result<Option<DiskIdentity>> {
        disk_identity(&KernelNodes, dev_id)
    }

    fn opened(&self, device: &BlockFile) -> agentrun_ublk::Result<Option<u64>> {
        agentrun_ublk::opened_sequence(device).map(Some)
    }

    fn quiesce_wait(&self, dev_id: u32) -> Duration {
        quiesce_wait(&KernelNodes, dev_id)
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

/// What the stock works with: the plane's control commands, turns, capabilities and marks, and
/// the devices in this process's hands.
pub struct StockParts {
    pub control: Arc<dyn ControlCommands>,
    pub turns: Arc<DeviceTurns>,
    pub caps: DeviceCapabilities,
    /// The mark this process adds its devices under, and those of gone processes it holds.
    pub marks: Arc<HeldMarks>,
    /// The devices in this process's hands.
    pub hands: Arc<DevicesInHand>,
    pub host: Arc<dyn HostDevices>,
}

impl fmt::Debug for StockParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StockParts")
            .field("caps", &self.caps)
            .field("marks", &self.marks)
            .field("hands", &self.hands)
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

/// A device that was added and not started, in this process's hands.
#[derive(Debug)]
pub struct Added {
    /// What the driver says of it.
    pub info: UblkDeviceInfo,
    pub(super) hand: InHand,
}

#[derive(Debug)]
struct State {
    stock: DeviceStock<Added>,
    /// The host's count and when it was read; none before the first read.
    room: Option<(HostRoom, Instant)>,
    stopped: bool,
    /// The shapes a refill thread keeps.
    refilled: BTreeSet<DeviceShape>,
    /// Whether the disks' floor was declared (at the opening where the shapes are one, else at
    /// the first disk start).
    disk_declared: bool,
    failure_logged: Option<Instant>,
    /// The sweep of what gone processes left is under way.
    sweeping: bool,
    /// A sweep's thread stays and looks for the devices of gone nodes from time to time.
    looks_for_gone_nodes: bool,
    /// The started devices of gone processes that the sweep came to and that are not deleted.
    left: BTreeSet<u32>,
}

/// The process's device stock.
pub struct PlaneStock {
    parts: Arc<StockParts>,
    settings: StockSettings,
    state: Mutex<State>,
    /// Wakes the refills (a take, a stop) and the sweep (a stop).
    wake: Condvar,
    /// Whether the host was nearly full at its last count.
    low: AtomicBool,
    threads: Mutex<Vec<JoinHandle<()>>>,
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
    /// refills.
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
            parts: Arc::new(parts),
            settings,
            state: Mutex::new(State {
                stock,
                room: None,
                stopped: false,
                refilled: BTreeSet::new(),
                disk_declared,
                failure_logged: None,
                sweeping: false,
                looks_for_gone_nodes: false,
                left: BTreeSet::new(),
            }),
            wake: Condvar::new(),
            low: AtomicBool::new(false),
            threads: Mutex::new(Vec::new()),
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
        this.spawn_room();
        this
    }

    /// Starts the thread that counts the host's devices while they may run out.
    fn spawn_room(self: &Arc<Self>) {
        let stock = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name("device-room".to_owned())
            .spawn(move || {
                while let Some(stock) = stock.upgrade() {
                    if stock.stopped_within(ROOM_LOOK) {
                        return;
                    }
                    let turns = &stock.parts.turns;
                    let last = turns.last_start().map(|at| at.elapsed());
                    let hot = turns.starting() || last.is_some_and(|since| since < 2 * ROOM_LOOK);
                    if hot || stock.room_low() {
                        stock.recount();
                    }
                }
            });
        match spawned {
            Ok(thread) => self.threads.lock().push(thread),
            Err(error) => {
                tracing::warn!(%error, "no thread counts the host's ublk devices for the beats");
            }
        }
    }

    /// Whether the host held nearly as many devices as its driver allows at its last count: a
    /// start that adds one may be refused by the driver.
    pub fn room_low(&self) -> bool {
        self.low.load(Ordering::Relaxed)
    }

    /// Whether a device that nobody waits for may be added: the host keeps its reserve for
    /// starts, as it does beside a refill.
    pub(super) fn may_add_ahead(&self) -> bool {
        let counted = self.state.lock().room;
        let fresh = counted.filter(|(_, at)| at.elapsed() < RECOUNT_EVERY);
        let room = fresh.map(|(room, _)| room).or_else(|| self.recount());
        room.is_some_and(|room| room.refill_allowed())
    }

    /// A start's device of `shape`: a stocked one, or where none is stocked one added now under
    /// the mark; recorded as one that is started, its record of the stock gone. A miss raises the
    /// shape's target, unless the shape is past the shapes the stock refills. Blocking.
    pub fn supply(self: &Arc<Self>, shape: DeviceShape) -> Result<Added> {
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
        self.claim(taken, shape, StartedState::Starting)
    }

    /// A start ahead's device of `shape`, as [`PlaneStock::supply`] answers one: no demand is
    /// counted and no target raised. Blocking.
    pub(super) fn supply_ahead(&self, shape: DeviceShape) -> Result<Added> {
        let taken = {
            let mut state = self.state.lock();
            let taken = state.stock.take_ahead(shape);
            self.publish(&state.stock);
            taken
        };
        self.wake.notify_all();
        self.claim(taken, shape, StartedState::Waiting)
    }

    /// `taken`, or a device of `shape` added now, about to be started: from here on its record
    /// says so, and no longer that it is stocked.
    fn claim(
        &self,
        taken: Option<Added>,
        shape: DeviceShape,
        state: StartedState,
    ) -> Result<Added> {
        let added = match taken {
            Some(added) => added,
            None => self.add_one(shape)?,
        };
        let mark = self.mark_of(&added.info);
        if let Err(error) = added.hand.note(mark, None, state) {
            self.discard(added);
            return Err(error);
        }
        // One that stays names a started device, which nothing stocks and the sweep removes.
        self.remove_record(added.info.dev_id);
        Ok(added)
    }

    /// Adds a device of `shape` under this process's mark and takes it in hand.
    fn add_one(&self, shape: DeviceShape) -> Result<Added> {
        let info = add_device(
            self.parts.control.as_ref(),
            shape,
            self.parts.caps.add_flags(),
            self.parts.marks.own(),
        )
        .map_err(device_error)?;
        let hand = self.parts.hands.enter(info.dev_id)?;
        Ok(Added { info, hand })
    }

    /// The mark a supplied device carries; this process's own where it carries none.
    pub(super) fn mark_of(&self, info: &UblkDeviceInfo) -> DeviceMark {
        DeviceMark::new(info.ublksrv_flags).unwrap_or(self.parts.marks.own())
    }

    /// What the stock works with.
    pub fn parts(&self) -> &Arc<StockParts> {
        &self.parts
    }

    /// Deletes an added device that nothing starts, then its records; answers whether it is gone.
    /// One that cannot be deleted stays in hand, and is the next process's. Blocking.
    fn discard(&self, added: Added) -> bool {
        let dev_id = added.info.dev_id;
        match delete_device(self.parts.control.as_ref(), dev_id) {
            Ok(()) => {
                self.remove_record(dev_id);
                added.hand.gone();
                true
            }
            Err(error) => {
                tracing::warn!(dev_id, %error, "an added device cannot be deleted");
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
        for thread in &threads {
            // The sweep's may be parked for an hour.
            thread.thread().unpark();
        }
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
    fn publish(&self, stock: &DeviceStock<Added>) {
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

    /// Removes the record of a stocked device. One that stays is stale: no process takes a device
    /// from it that is started or of another mark, and the sweep removes it.
    pub(super) fn remove_record(&self, dev_id: u32) {
        match std::fs::remove_file(self.record_path(dev_id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(dev_id, %error, "a stocked device's record cannot be removed");
            }
            _ => {}
        }
    }

    /// The records: each device and the mark its record holds (none where it holds no mark).
    pub(super) fn records(&self) -> Vec<(u32, Option<DeviceMark>)> {
        let Ok(entries) = std::fs::read_dir(&self.settings.records) else {
            return Vec::new();
        };
        let mut records: Vec<(u32, Option<DeviceMark>)> = entries
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let name = entry.file_name();
                let name = name.to_str()?;
                if name.starts_with('.') && name.ends_with(".tmp") {
                    // A process ended between the write of a record and its rename.
                    let _ = std::fs::remove_file(entry.path());
                }
                let dev_id = name.parse::<u32>().ok()?;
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
    /// others'), while the shapes stay within those the stock refills. What it does not take is
    /// the sweep's. The records of a mark with no file go; its devices are never touched.
    fn take_over(&self) {
        let own = self.parts.marks.own();
        let mut by_mark: BTreeMap<DeviceMark, Vec<u32>> = BTreeMap::new();
        for (dev_id, mark) in self.records() {
            if let Some(mark) = mark.filter(|&mark| mark != own) {
                by_mark.entry(mark).or_default().push(dev_id);
            }
        }
        let mut taken = 0usize;
        for (mark, devices) in by_mark {
            match self.parts.marks.may_delete(mark, true) {
                Ok(MayDelete::Yes) => {}
                Ok(MayDelete::NotNow) => continue,
                Ok(MayDelete::Never) => {
                    for dev_id in devices {
                        self.remove_record(dev_id);
                    }
                    continue;
                }
                Err(error) => {
                    tracing::debug!(mark = %mark.file_name(), %error, "a predecessor's mark cannot be read");
                    continue;
                }
            }
            taken += devices
                .into_iter()
                .filter(|dev_id| self.adopt(*dev_id, mark))
                .count();
        }
        if taken > 0 {
            tracing::info!(
                devices = taken,
                "took the devices an earlier process stocked"
            );
        }
    }

    /// Stocks device `dev_id` of the gone `mark`, where it is one that the stock takes.
    fn adopt(&self, dev_id: u32, mark: DeviceMark) -> bool {
        let Some(hand) = self.parts.hands.try_enter(dev_id) else {
            return false;
        };
        let mut state = self.state.lock();
        let told = self.parts.control.info(dev_id).ok();
        let taken = told.filter(|info| {
            let shape = shape_of(info);
            let is_kept = state.stock.shapes().any(|kept| kept == shape)
                || state.stock.shapes().count() < self.settings.max_shapes;
            info.ublksrv_flags == mark.value()
                && unstarted(info)
                && self.parts.caps.adds_alike(info.flags)
                && shape.validate().is_ok()
                && is_kept
        });
        let Some(info) = taken else {
            hand.let_go();
            return false;
        };
        // Its process was about to start it.
        if let Err(error) = hand.forget() {
            tracing::warn!(dev_id, %error, "a stocked device's record as a started one stays");
        }
        state.stock.adopt(shape_of(&info), Added { info, hand });
        true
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

    /// Starts the sweep of what gone processes left. Everything of theirs that this process
    /// serves on is in its hands by now.
    pub(crate) fn start_sweep(self: &Arc<Self>) {
        let stays = {
            let mut state = self.state.lock();
            if std::mem::replace(&mut state.sweeping, true) {
                return;
            }
            !std::mem::replace(&mut state.looks_for_gone_nodes, true)
        };
        let stock = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name("device-sweep".to_owned())
            .spawn(move || super::sweep::sweep(&stock, stays));
        match spawned {
            Ok(thread) => self.threads.lock().push(thread),
            Err(error) => {
                self.sweep_ended();
                tracing::warn!(%error, "the device sweep cannot start");
            }
        }
    }

    pub(super) fn sweep_ended(&self) {
        self.state.lock().sweeping = false;
        self.wake.notify_all();
    }

    /// The sweep came to the started device `dev_id` of a gone process, which `is_left`, or is
    /// deleted.
    pub(super) fn left_started(&self, dev_id: u32, is_left: bool) {
        let mut state = self.state.lock();
        if is_left {
            state.left.insert(dev_id);
        } else if state.left.remove(&dev_id) {
            self.wake.notify_all();
        }
    }

    /// The started devices of gone processes that the sweep did not delete: something has each
    /// open, or a living process holds its mark.
    pub fn unswept(&self) -> Vec<u32> {
        self.state.lock().left.iter().copied().collect()
    }

    /// Waits for the sweep and its stops to end, at most [`RELEASE_SWEEP_WAIT`]; answers what is
    /// left.
    fn wait_swept(&self) -> Vec<u32> {
        let deadline = Instant::now() + RELEASE_SWEEP_WAIT;
        let mut state = self.state.lock();
        while (state.sweeping || !state.left.is_empty())
            && !state.stopped
            && Instant::now() < deadline
        {
            let _ = self.wake.wait_until(&mut state, deadline);
        }
        state.left.iter().copied().collect()
    }

    /// Whether the stock stops.
    pub(super) fn stopped(&self) -> bool {
        self.state.lock().stopped
    }

    /// Whether the stock stops within `wait`, which this waits out where it does not.
    pub(super) fn stopped_within(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        let mut state = self.state.lock();
        while !state.stopped && Instant::now() < deadline {
            let _ = self.wake.wait_until(&mut state, deadline);
        }
        state.stopped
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
                    for added in surplus {
                        if self.paced(yields_until) {
                            self.discard(added);
                        } else {
                            let shape = shape_of(&added.info);
                            self.state.lock().stock.adopt(shape, added);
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
        let added = self.add_one(shape);
        let took = began.elapsed();
        let added = match added {
            Ok(added) => {
                let dev_id = added.info.dev_id;
                match self.write_record(dev_id, self.parts.marks.own()) {
                    Ok(()) => Ok(added),
                    Err(error) => {
                        self.discard(added);
                        Err(format!("device {dev_id} cannot be recorded: {error}"))
                    }
                }
            }
            Err(error) => Err(error.to_string()),
        };
        let now = Instant::now();
        let mut state = self.state.lock();
        match added {
            Ok(added) => {
                let back = state.stock.added(shape, added, took, now);
                self.publish(&state.stock);
                drop(state);
                if let Some(added) = back {
                    self.discard(added);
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
                if self.low.swap(room.is_low(), Ordering::Relaxed) != room.is_low() {
                    tracing::warn!(
                        count = room.count,
                        limit = room.limit,
                        low = room.is_low(),
                        "the host's room for ublk devices changed"
                    );
                }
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
    pub(super) fn pass(&self) -> Instant {
        Instant::now() + self.settings.pass_yield
    }

    /// Waits while a device starts and for the settle after the last start, as a refill yields:
    /// the driver serves a deletion as it serves an add, one at a time for the whole host. Starts
    /// that never pause hold a pass up until `yields_until`, and each deletion after that for
    /// [`LATE_YIELD`]: the devices of a gone process count against the host's limit until they
    /// are deleted. Answers false where the stock stops first.
    pub(super) fn paced(&self, yields_until: Instant) -> bool {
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
}

/// `shape`'s refill thread: steps until the stock stops or is gone.
fn refill(stock: &Weak<PlaneStock>, shape: DeviceShape) {
    while let Some(stock) = stock.upgrade() {
        if !stock.refill_once(shape) {
            return;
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
        for added in devices {
            if self.discard(added) {
                deleted += 1;
            }
        }
        tracing::info!(deleted, "the device stock was released");
        // A release ends a node for good, and the records that prove whose a device was go with
        // it: the sweep of what earlier processes left runs to its end first.
        let unswept = self.wait_swept();
        if !unswept.is_empty() {
            tracing::warn!(
                devices = ?unswept,
                "devices that earlier processes started are still there after the release: something has them open"
            );
        }
        Ok(deleted)
    }

    fn close(&self) {
        PlaneStock::close(self);
    }
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;

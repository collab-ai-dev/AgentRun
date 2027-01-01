//! Devices started ahead of demand, where the driver resizes a started device: each is started
//! fenced (nothing reads it, so it holds no page cache) at a nominal size, and a start takes
//! one of its shape, resizes it to the size it needs and binds its backing, so no `START_DEV`
//! runs on a restore's path.
//!
//! - One thread a kind kept (memory; disk where disks are kept) starts one device at a time,
//!   and while no start runs: a start ahead takes the lock a restore's `START_DEV` waits on. On
//!   a node whose starts never pause it goes beside them after [`AheadSettings::yields`], one a
//!   wait: a node that never rested would otherwise keep none. Each device is in this process's hands and recorded as one that waits
//!   ([`super::hand`]), before anything that can wait and until its server's record names it.
//! - A taken device whose resize fails is stopped, and its start adds its own.
//! - A release stops every kept device, 16 at once; a close leaves them with their records, and
//!   the sweep of the next process stops each.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_node_config::UblkPoolSettings;
use agentrun_ublk::{BlockBacking, DeviceCapabilities, DeviceMark, DeviceShape};
use agentrun_ublk_sys::UblkDeviceInfo;
use parking_lot::{Condvar, Mutex};

use super::hand::{InHand, StartedState};
use super::plane::{PlaneDevice, Unserved};
use super::stock::{Added, PlaneStock, STOP_WAIT, StockParts, StockSettings};
use super::stocked::{AddedPlane, Held, hold_started, started_disk, stop_here};
use crate::error::Result;
use crate::metrics::METRICS;

/// The size a device is started at until a start of its shape names one.
pub const NOMINAL_BYTES: u64 = 1 << 30;
/// The block size a device is started with: a start's size must be a multiple of it.
pub const STARTED_BLOCK: u32 = 4096;
/// How often a thread with no shape short looks again.
const AHEAD_EVERY: Duration = Duration::from_secs(1);
/// How long a thread waits after a failed start ahead, twice as long after each next one, and at
/// most: a failure of a burst is over soon, and one that stays is asked about seldom.
const AHEAD_AGAIN: Duration = Duration::from_millis(100);
const AHEAD_RETRY: Duration = Duration::from_secs(10);
/// How long after the last guest's start a thread waits before starting one ahead, and how long
/// a start ahead may take before the next one rests.
const HOT_LOOK: Duration = Duration::from_millis(100);
/// How long a thread waits for the starts to pause before it starts one device beside them.
pub const AHEAD_YIELD: Duration = Duration::from_secs(5);
/// Devices a release stops at once.
const RELEASE_AT_ONCE: usize = 16;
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
    /// Whether a queue of the device failed while it waited: it serves nobody.
    fn failed(&self) -> bool;
    /// Binds `backing`: the device serves it from now on.
    fn bind(self: Box<Self>, backing: Box<dyn BlockBacking>) -> Box<dyn PlaneDevice>;
    /// Stops and deletes the device. Blocking.
    fn retire(self: Box<Self>) -> Result<()>;
}

/// A plane that also starts added devices fenced.
pub trait AheadPlane: AddedPlane {
    /// Starts the added device `info` of `shape`, fenced, presenting `size` bytes in
    /// [`STARTED_BLOCK`] blocks. A failure answers the device where its queues may be armed.
    /// Blocking.
    fn start_fenced(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
    ) -> std::result::Result<Box<dyn FencedDevice>, Box<Unserved>>;
}

/// A device that waits for a start, in this process's hands.
#[derive(Debug)]
pub(super) struct Waiting {
    parts: Arc<StockParts>,
    device: Box<dyn FencedDevice>,
    mark: DeviceMark,
    sequence: u64,
    hand: InHand,
}

impl Waiting {
    /// `device`, which was just started, with its disk's number in its record. One that cannot be
    /// recorded so is stopped.
    fn new(stock: &PlaneStock, added: Added, device: Box<dyn FencedDevice>) -> Result<Self> {
        let parts = Arc::clone(stock.parts());
        let mark = stock.mark_of(&added.info);
        let recorded = started_disk(&parts, added.info.dev_id).and_then(|disk| {
            let sequence = Some(disk.sequence);
            added.hand.note(mark, sequence, StartedState::Waiting)?;
            Ok(disk.sequence)
        });
        let waiting = Waiting {
            parts,
            device,
            mark,
            sequence: *recorded.as_ref().unwrap_or(&0),
            hand: added.hand,
        };
        match recorded {
            Ok(_) => Ok(waiting),
            Err(error) => {
                waiting.retire();
                Err(error)
            }
        }
    }

    /// Binds `backing`: the device serves it from now on.
    pub(super) fn bind(self, backing: Box<dyn BlockBacking>) -> Held {
        let device = self.device.bind(backing);
        Held::new(
            &self.parts,
            device,
            self.mark,
            Some(self.sequence),
            self.hand,
        )
    }

    /// Stops and deletes the device; answers whether it is gone. Its record names it until then.
    fn retire(self) -> bool {
        let dev_id = self.hand.dev_id();
        match self.device.retire() {
            Ok(()) => {
                self.hand.gone();
                true
            }
            Err(error) => {
                tracing::warn!(dev_id, %error, "a device started ahead cannot be stopped");
                false
            }
        }
    }
}

/// The kinds kept started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AheadSettings {
    /// Each kind kept: its shape and its count. Two kinds of one shape share it, their counts
    /// summed.
    pub kinds: Vec<(DeviceShape, u32)>,
    /// How long a thread waits for the starts to pause before it starts one device beside them.
    pub yields: Duration,
}

impl AheadSettings {
    /// The kinds `pool.ublk` keeps started where the driver resizes (`caps`): the memory
    /// devices, and the disks where disk devices are kept; none otherwise, and no kind of a
    /// count of 0 (a start of its shape then counts no miss).
    pub fn new(pool: &UblkPoolSettings, stock: &StockSettings, caps: &DeviceCapabilities) -> Self {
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
            yields: AHEAD_YIELD,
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
    kept: BTreeMap<DeviceShape, Vec<Waiting>>,
    /// Starts ahead in progress, by shape.
    starting: BTreeMap<DeviceShape, u32>,
    /// The size each shape's next start ahead starts its device at: the size the most recent
    /// take of the shape named.
    sizes: BTreeMap<DeviceShape, u64>,
    /// Since when each shape's thread waits for the starts to pause.
    yielding: BTreeMap<DeviceShape, Instant>,
    /// Each shape's starts ahead that failed since one of it succeeded.
    failed: BTreeMap<DeviceShape, u32>,
    stopped: bool,
    released: bool,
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
    /// Starts keeping `settings`' kinds started over `plane`, their devices supplied by
    /// `stock`; none where no kind is kept.
    pub fn open(
        plane: Arc<dyn AheadPlane>,
        stock: Arc<PlaneStock>,
        settings: AheadSettings,
    ) -> Option<Arc<Self>> {
        if settings.kinds.is_empty() {
            return None;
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
        Some(this)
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
            .map(|waiting| waiting.device.size())
            .collect()
    }

    /// A start's device of `shape`, resized to `size`: a kept device already of that size where
    /// there is one, else the newest kept; none where none is kept, `size` is not a whole number
    /// of started blocks, a queue of the device failed while it waited, or the resize fails (the
    /// device is then stopped). Blocking.
    pub(super) fn take(&self, shape: DeviceShape, size: u64) -> Option<Waiting> {
        if size == 0 || !size.is_multiple_of(u64::from(STARTED_BLOCK)) {
            return None;
        }
        let mut waiting = {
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
                    .rposition(|waiting| waiting.device.size() == size)
                    .or_else(|| kept.len().checked_sub(1))?;
                Some(kept.remove(at))
            });
            let Some(waiting) = taken else {
                METRICS.device_ahead_misses_total.inc();
                return None;
            };
            METRICS.device_ahead_devices.dec();
            waiting
        };
        self.wake.notify_all();
        if waiting.device.failed() {
            METRICS.device_ahead_failed_total.inc();
            let dev_id = waiting.device.dev_id();
            tracing::warn!(
                dev_id,
                "a device started ahead failed while it waited; it is stopped"
            );
            waiting.retire();
            return None;
        }
        if waiting.device.size() != size {
            let dev_id = waiting.device.dev_id();
            let resizing = Instant::now();
            let resized = waiting.device.resize(size);
            METRICS
                .device_ahead_resize_micros_total
                .add(u64::try_from(resizing.elapsed().as_micros()).unwrap_or(u64::MAX));
            if let Err(error) = resized {
                METRICS.device_ahead_resize_failures_total.inc();
                tracing::warn!(dev_id, size, %error, "a device started ahead cannot be resized; it is stopped");
                waiting.retire();
                return None;
            }
        }
        METRICS.device_ahead_takes_total.inc();
        Some(waiting)
    }

    /// Stops every kept device, [`RELEASE_AT_ONCE`] at once, and starts none again; answers the
    /// devices stopped. Blocking.
    pub fn release(&self) -> u64 {
        let devices: Vec<Waiting> = {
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
            let batch: Vec<Waiting> = devices.by_ref().take(RELEASE_AT_ONCE).collect();
            if batch.is_empty() {
                break;
            }
            stopped += std::thread::scope(|scope| {
                let stops: Vec<_> = batch
                    .into_iter()
                    .map(|device| scope.spawn(move || device.retire()))
                    .collect();
                stops
                    .into_iter()
                    .map(|stop| u64::from(stop.join().unwrap_or(false)))
                    .sum::<u64>()
            });
        }
        tracing::info!(stopped, "the devices started ahead were released");
        stopped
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
        let one = self.one_at_a_time.lock();
        // Only while no guest's start runs, looked at once the turn is had: a start ahead takes
        // the lock such a start waits on. One ahead is no guest's, so the next follows at once.
        let turns = self.plane.turns();
        let hot = turns.starting() || turns.last_start().is_some_and(|at| at.elapsed() < HOT_LOOK);
        if hot {
            let mut state = self.state.lock();
            let since = *state.yielding.entry(shape).or_insert_with(Instant::now);
            if since.elapsed() < self.settings.yields {
                drop(one);
                self.wake.wait_for(&mut state, HOT_LOOK);
                return true;
            }
            // The starts never paused: one goes beside them, and the wait begins anew.
            state.yielding.insert(shape, Instant::now());
        } else {
            self.state.lock().yielding.remove(&shape);
        }
        if !self.stock.may_add_ahead() {
            drop(one);
            let mut state = self.state.lock();
            self.wake.wait_for(&mut state, AHEAD_EVERY);
            return true;
        }
        let size = {
            let mut state = self.state.lock();
            *state.starting.entry(shape).or_default() += 1;
            state.sizes.get(&shape).copied().unwrap_or(NOMINAL_BYTES)
        };
        let began = Instant::now();
        let started = self.start_one(shape, size);
        let took = began.elapsed();
        drop(one);
        let mut state = self.state.lock();
        if let Some(starting) = state.starting.get_mut(&shape) {
            *starting = starting.saturating_sub(1);
        }
        if hot {
            METRICS.device_ahead_beside_starts_total.inc();
        }
        match &started {
            Ok(_) => METRICS.device_ahead_starts_total.inc(),
            Err(_) => METRICS.device_ahead_start_failures_total.inc(),
        }
        match started {
            Ok(device) if state.released => {
                drop(state);
                device.retire();
            }
            Ok(device) => {
                state.failed.remove(&shape);
                state.kept.entry(shape).or_default().push(device);
                METRICS.device_ahead_devices.inc();
                // A slow start says that the kernel's locks are taken: it gets as long a rest.
                if took >= HOT_LOOK && !state.stopped && !state.released {
                    self.wake.wait_for(&mut state, took.min(AHEAD_RETRY));
                }
            }
            Err(error) => {
                let failed = state.failed.entry(shape).or_insert(0);
                let pause = AHEAD_AGAIN
                    .saturating_mul(1 << (*failed).min(16))
                    .min(AHEAD_RETRY);
                *failed = failed.saturating_add(1);
                drop(state);
                tracing::warn!(queues = shape.queues, %error, pause_ms = pause.as_millis(), "a start ahead failed; the next one waits");
                let mut state = self.state.lock();
                let deadline = Instant::now() + pause;
                while !state.stopped && !state.released && Instant::now() < deadline {
                    let _ = self.wake.wait_until(&mut state, deadline);
                }
            }
        }
        true
    }

    /// Starts one device of `shape` fenced at `size`: an added one from the stock (or one added
    /// now), recorded as one that waits before anything that can wait.
    fn start_one(&self, shape: DeviceShape, size: u64) -> Result<Waiting> {
        let added = self.stock.supply_ahead(shape)?;
        match self.plane.start_fenced(added.info, shape, size) {
            Ok(device) => Waiting::new(&self.stock, added, device),
            Err(unserved) => {
                let device = (added.info.dev_id, self.stock.mark_of(&added.info));
                let held = hold_started(self.stock.parts(), device, added.hand, Err(unserved));
                Err(match held {
                    Err(unserved) => {
                        if let Some(device) = &unserved.device {
                            stop_here(device.as_ref());
                        }
                        unserved.error
                    }
                    Ok(_) => crate::error::RemoteError::refused("a start ahead failed", true),
                })
            }
        }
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

#[cfg(test)]
#[path = "ahead.test.rs"]
mod tests;

//! The request scheduler: every broker of a process draws its source requests from one.
//!
//! | Class | Requests | Floor |
//! |---|---|---|
//! | Demand | A guest is blocked on the read | No budget; the demand ceiling |
//! | Startup | A restore's bootstrap and playback | 8 at start; follows the origin |
//! | Memory fill | Fills of memory chains | 64 |
//! | Disk fill | Every other fill: disks, images | 1 |
//! | Publish | Uploads of publication objects | 1 |
//!
//! 1. Demand never queues behind another class and counts against no budget. Every guest-blocking
//!    request takes a place under the demand ceiling; past it, demand waits for demand in order. A
//!    request a second guest joined (a promotion) starts outside it.
//! 2. The background classes share the budget of requests in flight.
//! 3. A class below its floor may always start one more, budget permitting.
//! 4. While any demand request is in flight or any guest is blocked on a read, no class starts
//!    past its floor.
//! 5. A freed slot goes to the highest waiting class, except the slots a waiting lower class's
//!    floor keeps.
//! 6. The floors together fit the budget: the startup floor rises no further than the others leave
//!    it, so each class gets its floor while guests read and every class waits.
//! 7. Inside a class a freed slot goes to the next requester, round robin: each broker is one, so a
//!    long playback of one restore makes no other restore wait for all of it. A request a start
//!    waits on goes first, in arrival order.
//!
//! A waiter wakes on the release that makes room, not on a timer. No request is cancelled to make
//! room.

use std::collections::VecDeque;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

use agentrun_metrics::LabelSet;
use agentrun_origin::FirstByteTimes;
use ahash::AHashMap;
use parking_lot::{Mutex, MutexGuard};
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::metrics::{EngineMetrics, METRICS};

/// The default ceiling of guest-blocking requests in flight.
pub const DEMAND_CEILING: usize = 1024;
/// The default budget of background requests in flight.
pub const BACKGROUND_BUDGET: usize = 128;
/// The startup floor at start.
pub const STARTUP_FLOOR: usize = 8;
/// The least startup floor.
pub const STARTUP_FLOOR_MIN: usize = 4;
/// The greatest startup floor.
pub const STARTUP_FLOOR_MAX: usize = 64;
/// The floor of the fills of memory chains: eight fills of eight requests. A guest on a memory
/// device faults on each page that its chain does not hold here yet, so in a burst, when some
/// guest always reads, these fills go on.
pub const MEMORY_FILL_FLOOR: usize = 64;
/// The background classes.
pub const BACKGROUND_CLASSES: usize = 4;
/// How often the startup floor follows the origin.
pub const FLOOR_INTERVAL: Duration = Duration::from_millis(200);

/// A request's class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "class")]
pub enum RequestClass {
    /// A guest is blocked on the read.
    Demand,
    /// A restore's bootstrap and playback, and origin fetches for a restore.
    Startup,
    /// Fills of memory chains.
    MemoryFill,
    /// Every other fill: of disks and of images.
    DiskFill,
    /// Uploads of publication objects.
    Publish,
}

impl RequestClass {
    fn background_index(self) -> Option<usize> {
        match self {
            RequestClass::Demand => None,
            RequestClass::Startup => Some(0),
            RequestClass::MemoryFill => Some(1),
            RequestClass::DiskFill => Some(2),
            RequestClass::Publish => Some(3),
        }
    }

    fn of_background(index: usize) -> RequestClass {
        match index {
            0 => RequestClass::Startup,
            1 => RequestClass::MemoryFill,
            2 => RequestClass::DiskFill,
            _ => RequestClass::Publish,
        }
    }
}

/// The scheduler's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulerSettings {
    /// Guest-blocking requests in flight under the ceiling.
    pub demand_ceiling: usize,
    /// Background requests in flight.
    pub background_budget: usize,
    /// The startup floor at start.
    pub startup_floor: usize,
    /// The startup floor's bounds.
    pub startup_floor_min: usize,
    pub startup_floor_max: usize,
    /// The floors of the fills of memory chains, of the other fills and of uploads.
    pub memory_fill_floor: usize,
    pub disk_fill_floor: usize,
    pub publish_floor: usize,
    /// How the startup floor follows the origin.
    pub floor_rules: FloorRules,
}

/// How the startup floor follows the origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloorRules {
    /// How far back the lowest p10 of the origin's first-byte times is read.
    pub window: Duration,
    /// How long a cut floor holds before it may rise again.
    pub hold: Duration,
    /// A raise, in percent of the floor (125: by a quarter).
    pub raise_percent: u32,
    /// The p50 past which, in percent of the lowest p10, the floor is cut (300: three times).
    pub queue_percent: u32,
    /// A cut, in percent of the floor (50: to half).
    pub cut_percent: u32,
}

impl Default for FloorRules {
    fn default() -> Self {
        FloorRules {
            window: Duration::from_secs(5),
            hold: Duration::from_secs(2),
            raise_percent: 125,
            queue_percent: 300,
            cut_percent: 50,
        }
    }
}

impl Default for SchedulerSettings {
    fn default() -> Self {
        SchedulerSettings {
            demand_ceiling: DEMAND_CEILING,
            background_budget: BACKGROUND_BUDGET,
            startup_floor: STARTUP_FLOOR,
            startup_floor_min: STARTUP_FLOOR_MIN,
            startup_floor_max: STARTUP_FLOOR_MAX,
            memory_fill_floor: MEMORY_FILL_FLOOR,
            disk_fill_floor: 1,
            publish_floor: 1,
            floor_rules: FloorRules::default(),
        }
    }
}

impl SchedulerSettings {
    /// The most the startup floor rises to: its own bound, and what the other floors leave of
    /// the budget; never less than its least.
    pub fn startup_floor_most(&self) -> usize {
        let others = self.memory_fill_floor + self.disk_fill_floor + self.publish_floor;
        self.startup_floor_max
            .min(self.background_budget.saturating_sub(others))
            .max(self.startup_floor_min.min(self.background_budget))
    }

    /// `floor` within the startup floor's bounds.
    fn startup_floor_of(&self, floor: usize) -> usize {
        let most = self.startup_floor_most();
        floor.clamp(self.startup_floor_min.min(most), most)
    }
}

/// The ceiling of guest-blocking requests, as a type the process names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemandCeiling(pub usize);

struct Waiter {
    id: u64,
    tx: oneshot::Sender<Permit>,
}

#[derive(Default)]
struct ClassQueue {
    urgent: VecDeque<Waiter>,
    by_key: AHashMap<u64, VecDeque<Waiter>>,
    ring: VecDeque<u64>,
    len: usize,
}

impl ClassQueue {
    fn push(&mut self, key: u64, urgent: bool, waiter: Waiter) {
        self.len += 1;
        if urgent {
            self.urgent.push_back(waiter);
            return;
        }
        let queue = self.by_key.entry(key).or_default();
        if queue.is_empty() {
            self.ring.push_back(key);
        }
        queue.push_back(waiter);
    }

    fn pop(&mut self) -> Option<Waiter> {
        if let Some(waiter) = self.urgent.pop_front() {
            self.len -= 1;
            return Some(waiter);
        }
        while let Some(key) = self.ring.pop_front() {
            let Some(queue) = self.by_key.get_mut(&key) else {
                continue;
            };
            let Some(waiter) = queue.pop_front() else {
                self.by_key.remove(&key);
                continue;
            };
            if queue.is_empty() {
                self.by_key.remove(&key);
            } else {
                self.ring.push_back(key);
            }
            self.len -= 1;
            return Some(waiter);
        }
        None
    }

    fn remove(&mut self, id: u64) -> bool {
        if let Some(at) = self.urgent.iter().position(|w| w.id == id) {
            self.urgent.remove(at);
            self.len -= 1;
            return true;
        }
        let held = self.by_key.iter_mut().find_map(|(key, queue)| {
            let at = queue.iter().position(|w| w.id == id)?;
            queue.remove(at);
            Some((*key, queue.is_empty()))
        });
        let Some((key, emptied)) = held else {
            return false;
        };
        if emptied {
            // Its turn goes with it: a turn left behind would be a second one once it asks again.
            self.by_key.remove(&key);
            self.ring.retain(|one| *one != key);
        }
        self.len -= 1;
        true
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Demand { outside: bool },
    Background(usize),
}

struct State {
    demand_in_flight: usize,
    demand_outside: usize,
    demand_queue: VecDeque<Waiter>,
    in_flight: [usize; BACKGROUND_CLASSES],
    queues: [ClassQueue; BACKGROUND_CLASSES],
    floors: [usize; BACKGROUND_CLASSES],
    blocked_guests: usize,
    next_id: u64,
    startup_held_back: bool,
    started: [u64; BACKGROUND_CLASSES + 1],
    promoted: u64,
    queued: u64,
    /// The families every change is published to.
    metrics: &'static EngineMetrics,
}

/// The scheduler's state, locked for a change: the places and floors are published to the
/// process's families as it unlocks, so the gauges follow every change under the lock that made
/// it.
struct Locked<'a> {
    state: MutexGuard<'a, State>,
}

impl Deref for Locked<'_> {
    type Target = State;

    fn deref(&self) -> &State {
        &self.state
    }
}

impl DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        self.state.publish();
    }
}

struct Inner {
    settings: SchedulerSettings,
    state: Mutex<State>,
}

/// What the scheduler holds now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchedulerSnapshot {
    /// Demand requests in flight under the ceiling.
    pub demand_in_flight: usize,
    /// Demand requests in flight outside the ceiling (promotions).
    pub demand_outside: usize,
    /// The requests in flight of each background class, highest first: startup, memory fill,
    /// disk fill, publish.
    pub in_flight: [usize; BACKGROUND_CLASSES],
    /// The requests waiting: demand, then each background class.
    pub waiting: [usize; BACKGROUND_CLASSES + 1],
    /// The floor of each background class.
    pub floors: [usize; BACKGROUND_CLASSES],
    /// Guests blocked on a read.
    pub blocked_guests: usize,
    /// Requests started: demand, then each background class.
    pub started: [u64; BACKGROUND_CLASSES + 1],
    /// Promotions.
    pub promoted: u64,
    /// Requests that waited for a place.
    pub queued: u64,
}

/// The process's one scheduler of source requests. Cheap to clone.
#[derive(Clone)]
pub struct RequestScheduler {
    inner: Arc<Inner>,
}

impl fmt::Debug for RequestScheduler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestScheduler")
            .field("settings", &self.inner.settings)
            .field("now", &self.snapshot())
            .finish()
    }
}

impl State {
    /// Counts a request of `class` given a place.
    fn count_start(&mut self, class: RequestClass) {
        let index = class.background_index().map_or(0, |index| index + 1);
        self.started[index] += 1;
        self.metrics.started(class);
    }

    /// Counts a background request promoted to demand.
    fn count_promoted(&mut self) {
        self.promoted += 1;
        self.metrics.promoted();
    }

    /// Counts a request that waits for a place.
    fn count_queued(&mut self) {
        self.queued += 1;
        self.metrics.queued();
    }

    /// Writes the places in flight and waiting, and the floors, to the process's families.
    fn publish(&self) {
        let metrics = self.metrics;
        metrics.places(
            RequestClass::Demand,
            self.demand_in_flight + self.demand_outside,
            self.demand_queue.len(),
        );
        for (index, queue) in self.queues.iter().enumerate() {
            metrics.places(
                RequestClass::of_background(index),
                self.in_flight[index],
                queue.len,
            );
        }
        metrics.floors(self.floors);
    }

    fn demand_active(&self) -> bool {
        self.demand_in_flight + self.demand_outside > 0 || self.blocked_guests > 0
    }

    /// Marks a waiting startup request held back while a guest reads, and counts it where its
    /// floor is what held it: budget was left and the floor's places were taken.
    fn hold_startup(&mut self, budget: usize) {
        if !self.demand_active() {
            return;
        }
        self.startup_held_back = true;
        let total: usize = self.in_flight.iter().sum();
        if total < budget && self.in_flight[0] >= self.floors[0] {
            self.metrics.startup_floor_held();
        }
    }

    fn can_start(&self, class: usize, budget: usize) -> bool {
        let total: usize = self.in_flight.iter().sum();
        if total >= budget {
            return false;
        }
        if self.in_flight[class] < self.floors[class] {
            return true;
        }
        if self.demand_active() {
            return false;
        }
        let reserved: usize = (class + 1..BACKGROUND_CLASSES)
            .filter(|&lower| !self.queues[lower].is_empty())
            .map(|lower| self.floors[lower].saturating_sub(self.in_flight[lower]))
            .sum();
        total + reserved < budget
    }

    /// The grants every free place allows now, highest class first.
    fn pump(&mut self, settings: &SchedulerSettings) -> Vec<(Waiter, Slot)> {
        let mut grants = Vec::new();
        while self.demand_in_flight < settings.demand_ceiling {
            let Some(waiter) = self.demand_queue.pop_front() else {
                break;
            };
            self.demand_in_flight += 1;
            self.count_start(RequestClass::Demand);
            grants.push((waiter, Slot::Demand { outside: false }));
        }
        // A startup request held back is marked and counted once a pump.
        let mut held = false;
        loop {
            let mut granted = false;
            for class in 0..BACKGROUND_CLASSES {
                if self.queues[class].is_empty() {
                    continue;
                }
                if self.can_start(class, settings.background_budget) {
                    if let Some(waiter) = self.queues[class].pop() {
                        self.in_flight[class] += 1;
                        self.count_start(RequestClass::of_background(class));
                        grants.push((waiter, Slot::Background(class)));
                        granted = true;
                        break;
                    }
                } else if class == 0 && !held {
                    held = true;
                    self.hold_startup(settings.background_budget);
                }
            }
            if !granted {
                return grants;
            }
        }
    }

    fn release(&mut self, slot: Slot) {
        match slot {
            Slot::Demand { outside: false } => {
                self.demand_in_flight = self.demand_in_flight.saturating_sub(1);
            }
            Slot::Demand { outside: true } => {
                self.demand_outside = self.demand_outside.saturating_sub(1);
            }
            Slot::Background(class) => {
                self.in_flight[class] = self.in_flight[class].saturating_sub(1);
            }
        }
    }
}

impl RequestScheduler {
    /// A scheduler with `settings`, publishing to the process's families.
    pub fn new(settings: SchedulerSettings) -> Self {
        Self::with_metrics(settings, &METRICS)
    }

    /// A scheduler with `settings`, publishing to `metrics`.
    pub fn with_metrics(settings: SchedulerSettings, metrics: &'static EngineMetrics) -> Self {
        let floors = [
            settings.startup_floor_of(settings.startup_floor),
            settings.memory_fill_floor,
            settings.disk_fill_floor,
            settings.publish_floor,
        ];
        metrics.scheduler_bounds(settings.background_budget, settings.demand_ceiling);
        let scheduler = RequestScheduler {
            inner: Arc::new(Inner {
                settings,
                state: Mutex::new(State {
                    demand_in_flight: 0,
                    demand_outside: 0,
                    demand_queue: VecDeque::new(),
                    in_flight: [0; BACKGROUND_CLASSES],
                    queues: Default::default(),
                    floors,
                    blocked_guests: 0,
                    next_id: 0,
                    startup_held_back: false,
                    started: [0; BACKGROUND_CLASSES + 1],
                    promoted: 0,
                    queued: 0,
                    metrics,
                }),
            }),
        };
        // The floors are published before any request.
        drop(scheduler.lock());
        scheduler
    }

    /// The state, locked for a change that is published as it unlocks.
    fn lock(&self) -> Locked<'_> {
        Locked {
            state: self.inner.state.lock(),
        }
    }

    /// The scheduler's settings.
    pub fn settings(&self) -> &SchedulerSettings {
        &self.inner.settings
    }

    /// What the scheduler holds now.
    pub fn snapshot(&self) -> SchedulerSnapshot {
        let state = self.inner.state.lock();
        let mut waiting = [state.demand_queue.len(); BACKGROUND_CLASSES + 1];
        for (waiting, queue) in waiting.iter_mut().skip(1).zip(&state.queues) {
            *waiting = queue.len;
        }
        SchedulerSnapshot {
            demand_in_flight: state.demand_in_flight,
            demand_outside: state.demand_outside,
            in_flight: state.in_flight,
            waiting,
            floors: state.floors,
            blocked_guests: state.blocked_guests,
            started: state.started,
            promoted: state.promoted,
            queued: state.queued,
        }
    }

    /// Waits for a place of `class` for a request of requester `key`. An `urgent` background
    /// request (a start waits on it) goes before the others of its class. A demand request
    /// `outside` the ceiling (one a second guest joined) starts at once.
    pub async fn acquire(
        &self,
        class: RequestClass,
        key: u64,
        urgent: bool,
        outside: bool,
    ) -> Permit {
        let (id, rx) = {
            let mut state = self.lock();
            match class.background_index() {
                None if outside => {
                    state.demand_outside += 1;
                    state.count_start(class);
                    drop(state);
                    return self.permit(Slot::Demand { outside: true });
                }
                None => {
                    if state.demand_queue.is_empty()
                        && state.demand_in_flight < self.inner.settings.demand_ceiling
                    {
                        state.demand_in_flight += 1;
                        state.count_start(class);
                        drop(state);
                        return self.permit(Slot::Demand { outside: false });
                    }
                }
                Some(index) => {
                    if state.queues[index].is_empty()
                        && state.can_start(index, self.inner.settings.background_budget)
                    {
                        state.in_flight[index] += 1;
                        state.count_start(class);
                        drop(state);
                        return self.permit(Slot::Background(index));
                    }
                    if index == 0 {
                        state.hold_startup(self.inner.settings.background_budget);
                    }
                }
            }
            let (tx, rx) = oneshot::channel();
            state.next_id += 1;
            state.count_queued();
            let id = state.next_id;
            let waiter = Waiter { id, tx };
            match class.background_index() {
                None => state.demand_queue.push_back(waiter),
                Some(index) => state.queues[index].push(key, urgent, waiter),
            }
            (id, rx)
        };
        let mut guard = WaitGuard {
            scheduler: self,
            id,
            class,
            done: false,
        };
        let permit = rx.await;
        guard.done = true;
        match permit {
            Ok(permit) => permit,
            // The waiter's sender is dropped only with the scheduler's state, which this future
            // keeps alive: an impossible state answered by a place outside the ceiling, so the
            // request still runs.
            Err(_) => {
                self.lock().demand_outside += 1;
                self.permit(Slot::Demand { outside: true })
            }
        }
    }

    fn permit(&self, slot: Slot) -> Permit {
        Permit {
            scheduler: self.clone(),
            slot: Mutex::new(Some(slot)),
        }
    }

    /// A guest is blocked on a read until the guard drops.
    pub fn guest_blocked(&self) -> GuestWait {
        self.lock().blocked_guests += 1;
        GuestWait {
            scheduler: self.clone(),
        }
    }

    /// Sets the startup floor, within its bounds and what the other floors leave of the budget;
    /// answers the floor set.
    pub fn set_startup_floor(&self, floor: usize) -> usize {
        let settings = self.inner.settings;
        let floor = settings.startup_floor_of(floor);
        let grants = {
            let mut state = self.lock();
            state.floors[0] = floor;
            state.pump(&settings)
        };
        self.send(grants);
        floor
    }

    /// Moves the startup floor after `times` (the origin's first-byte times) every 200 ms, by
    /// the settings' [`FloorRules`], publishing the times it read and counting each move in the
    /// process's families, and calling `on_change` with the move and the times so the process
    /// logs it. A tick the runtime could not run on time is not made up in a burst. Runs until
    /// dropped.
    pub async fn follow_origin(
        &self,
        times: &FirstByteTimes,
        mut on_change: impl FnMut(FloorChange, FloorTimes),
    ) {
        let settings = self.inner.settings;
        let metrics = self.inner.state.lock().metrics;
        let mut floor = StartupFloor::new(
            self.snapshot().floors[0],
            settings.startup_floor_min,
            settings.startup_floor_most(),
        )
        .with_rules(settings.floor_rules);
        let mut tick = tokio::time::interval(FLOOR_INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let held = self.take_startup_held_back();
            let (p10, p50) = (times.quantile(0.1), times.quantile(0.5));
            metrics.first_byte_times(p10, p50, times.quantile(0.95));
            if let Some(change) = floor.tick(Instant::now(), p10, p50, held) {
                self.set_startup_floor(change.floors().1);
                metrics.floor_changed(change);
                on_change(
                    change,
                    FloorTimes {
                        p10,
                        p50,
                        lowest: floor.lowest(),
                    },
                );
            }
        }
    }

    /// Counts a background request a guest came to join while it still waited for its place:
    /// it starts as demand, a promotion as one promoted in flight is.
    pub fn promoted_waiting(&self) {
        self.lock().count_promoted();
    }

    /// Whether a waiting startup request was held back while a guest read since the last call.
    pub fn take_startup_held_back(&self) -> bool {
        std::mem::take(&mut self.inner.state.lock().startup_held_back)
    }

    fn release(&self, slot: Slot) {
        let grants = {
            let mut state = self.lock();
            state.release(slot);
            state.pump(&self.inner.settings)
        };
        self.send(grants);
    }

    /// Hands each grant to its waiter; a waiter that left gives its place back.
    fn send(&self, mut grants: Vec<(Waiter, Slot)>) {
        while !grants.is_empty() {
            let mut returned = Vec::new();
            for (waiter, slot) in grants {
                let permit = Permit {
                    scheduler: self.clone(),
                    slot: Mutex::new(Some(slot)),
                };
                if let Err(permit) = waiter.tx.send(permit)
                    && let Some(slot) = permit.slot.lock().take()
                {
                    returned.push(slot);
                }
            }
            if returned.is_empty() {
                return;
            }
            let mut state = self.lock();
            for slot in returned {
                state.release(slot);
            }
            grants = state.pump(&self.inner.settings);
        }
    }
}

/// Removes a waiter whose acquire was dropped before its grant.
struct WaitGuard<'a> {
    scheduler: &'a RequestScheduler,
    id: u64,
    class: RequestClass,
    done: bool,
}

impl Drop for WaitGuard<'_> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let grants = {
            let mut state = self.scheduler.lock();
            match self.class.background_index() {
                None => {
                    if let Some(at) = state.demand_queue.iter().position(|w| w.id == self.id) {
                        state.demand_queue.remove(at);
                    }
                }
                Some(index) => {
                    state.queues[index].remove(self.id);
                }
            }
            // A waiter that leaves may unblock a class whose floor it reserved.
            state.pump(&self.scheduler.inner.settings)
        };
        self.scheduler.send(grants);
    }
}

/// A place in flight; it is given back when dropped.
pub struct Permit {
    scheduler: RequestScheduler,
    slot: Mutex<Option<Slot>>,
}

impl fmt::Debug for Permit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Permit")
            .field("class", &self.class())
            .finish()
    }
}

impl Permit {
    /// The class the place is held in.
    pub fn class(&self) -> Option<RequestClass> {
        match *self.slot.lock() {
            Some(Slot::Demand { .. }) => Some(RequestClass::Demand),
            Some(Slot::Background(index)) => Some(RequestClass::of_background(index)),
            None => None,
        }
    }

    /// A guest came to wait on this background request: it is promoted to demand, outside the
    /// ceiling, and its background place goes to the next waiter.
    pub fn promote(&self) {
        let mut slot = self.slot.lock();
        let Some(Slot::Background(index)) = *slot else {
            return;
        };
        *slot = Some(Slot::Demand { outside: true });
        drop(slot);
        let grants = {
            let mut state = self.scheduler.lock();
            state.in_flight[index] = state.in_flight[index].saturating_sub(1);
            state.demand_outside += 1;
            state.count_promoted();
            state.pump(&self.scheduler.inner.settings)
        };
        self.scheduler.send(grants);
    }

    /// Gives the place back now.
    pub fn release(self) {
        drop(self);
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.get_mut().take() {
            self.scheduler.release(slot);
        }
    }
}

/// A guest blocked on a read: while one is, no class starts past its floor.
pub struct GuestWait {
    scheduler: RequestScheduler,
}

impl fmt::Debug for GuestWait {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GuestWait")
    }
}

impl Drop for GuestWait {
    fn drop(&mut self) {
        let grants = {
            let mut state = self.scheduler.lock();
            state.blocked_guests = state.blocked_guests.saturating_sub(1);
            state.pump(&self.scheduler.inner.settings)
        };
        self.scheduler.send(grants);
    }
}

/// How the startup floor moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloorChange {
    /// Raised by a quarter.
    Raise { from: usize, to: usize },
    /// Cut to half: the origin's p50 passed three times its lowest recent p10.
    Cut { from: usize, to: usize },
}

impl FloorChange {
    /// The floor before and after the move.
    pub fn floors(&self) -> (usize, usize) {
        match *self {
            FloorChange::Raise { from, to } | FloorChange::Cut { from, to } => (from, to),
        }
    }
}

/// The origin's first-byte times a move of the startup floor read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FloorTimes {
    /// The p10 and p50 at the tick.
    pub p10: Option<Duration>,
    pub p50: Option<Duration>,
    /// The lowest p10 within the window, which a cut compares the p50 with.
    pub lowest: Option<Duration>,
}

/// The startup floor following the origin: every interval it reads the p10 and p50 of the
/// origin's times to a first byte, and moves the floor only where it held a waiting startup
/// request back while a guest read: a cut (to 50 %) where the p50 is past the queue share (300 %)
/// of the lowest p10 within the window (5 s), held (2 s); otherwise a raise (by 25 %, at least
/// one).
#[derive(Debug)]
pub struct StartupFloor {
    floor: usize,
    min: usize,
    max: usize,
    rules: FloorRules,
    held_until: Option<Instant>,
    p10s: VecDeque<(Instant, Duration)>,
}

impl StartupFloor {
    /// A floor at `floor`, kept within `[min, max]` (a `max` below `min` is `min`).
    pub fn new(floor: usize, min: usize, max: usize) -> Self {
        let max = max.max(min);
        StartupFloor {
            floor: floor.clamp(min, max),
            min,
            max,
            rules: FloorRules::default(),
            held_until: None,
            p10s: VecDeque::new(),
        }
    }

    /// The same floor moving by `rules`.
    pub fn with_rules(mut self, rules: FloorRules) -> Self {
        self.rules = rules;
        self
    }

    /// The floor now.
    pub fn floor(&self) -> usize {
        self.floor
    }

    /// The lowest p10 within the window.
    pub fn lowest(&self) -> Option<Duration> {
        self.p10s.iter().map(|(_, p10)| *p10).min()
    }

    /// One tick at `now`: `held_back` says whether a waiting startup request was held back
    /// while a guest read since the last tick.
    pub fn tick(
        &mut self,
        now: Instant,
        p10: Option<Duration>,
        p50: Option<Duration>,
        held_back: bool,
    ) -> Option<FloorChange> {
        if let Some(p10) = p10 {
            self.p10s.push_back((now, p10));
        }
        let window = self.rules.window;
        while self
            .p10s
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > window)
        {
            self.p10s.pop_front();
        }
        if !held_back {
            return None;
        }
        let from = self.floor;
        if let (Some(p50), Some(lowest)) = (p50, self.lowest())
            && p50.as_nanos() * 100 > lowest.as_nanos() * u128::from(self.rules.queue_percent)
        {
            let cut = from.saturating_mul(share(self.rules.cut_percent)) / 100;
            self.floor = cut.clamp(self.min, self.max);
            self.held_until = Some(now + self.rules.hold);
            return (self.floor != from).then_some(FloorChange::Cut {
                from,
                to: self.floor,
            });
        }
        if self.held_until.is_some_and(|until| now < until) {
            return None;
        }
        self.held_until = None;
        let raised = from
            .saturating_mul(share(self.rules.raise_percent))
            .div_ceil(100)
            .max(from.saturating_add(1));
        self.floor = raised.clamp(self.min, self.max);
        (self.floor != from).then_some(FloorChange::Raise {
            from,
            to: self.floor,
        })
    }
}

/// A percent as a multiplier.
fn share(percent: u32) -> usize {
    usize::try_from(percent).unwrap_or(usize::MAX)
}

#[cfg(test)]
#[path = "scheduler.test.rs"]
mod tests;

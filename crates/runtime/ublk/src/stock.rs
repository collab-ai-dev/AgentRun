//! The device stock: devices added ahead of demand and never started, one stock a shape, and
//! the refill policy that keeps each at its target without standing in a start's way.
//!
//! The stock is a state machine over a device handle `T` and an injected clock: it decides, a
//! refill thread acts (adds a device, counts the host, waits) and reports back.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::room::{HostRoom, RECOUNT_EVERY};
use crate::shape::DeviceShape;

/// The part of what an add took over the fast time by which that time follows it: one slow add
/// does not become usual, and a host that got slower for good is followed.
const FAST_ADD_DRIFT: u32 = 64;

/// The rules of the stock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StockPolicy {
    /// The stocks' total (`pool.ublk.high_watermark`, 4,096).
    pub high_watermark: u32,
    /// A shape no start asked for this long falls back to its floor (300 s).
    pub idle_after: Duration,
    /// Refills add one device at a time for this long after the last start (100 ms).
    pub yield_after_start: Duration,
    /// An add slower than this and than `slow_add_factor` fast adds holds the refills (20 ms).
    pub slow_add_floor: Duration,
    pub slow_add_factor: u32,
    /// A failed add backs off from this, doubling, to `backoff_most`.
    pub backoff_first: Duration,
    pub backoff_most: Duration,
}

impl Default for StockPolicy {
    fn default() -> Self {
        StockPolicy {
            high_watermark: 4096,
            idle_after: Duration::from_secs(300),
            yield_after_start: Duration::from_millis(100),
            slow_add_floor: Duration::from_millis(20),
            slow_add_factor: 4,
            backoff_first: Duration::from_millis(250),
            backoff_most: Duration::from_secs(30),
        }
    }
}

/// What a refill sees of the world beside the stock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefillContext {
    pub now: Instant,
    /// The host's count, and when it was read.
    pub room: HostRoom,
    pub room_read_at: Instant,
    /// Whether a device starts now.
    pub starting: bool,
    /// When the last start ended.
    pub last_start: Option<Instant>,
}

/// What a shape's refill thread does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefillDecision {
    /// Add one device under the process's mark, then report [`DeviceStock::added`] or
    /// [`DeviceStock::add_failed`].
    Add,
    /// Read the host's count, then decide again.
    Recount,
    /// Decide again after this long.
    Wait(Duration),
    /// The shape is at its target.
    Idle,
}

#[derive(Debug)]
struct ShapeStock<T> {
    floor: u32,
    target: u32,
    ready: Vec<T>,
    adding: u32,
    last_demand: Option<Instant>,
    backoff: Duration,
    retry_at: Option<Instant>,
}

impl<T> ShapeStock<T> {
    fn new() -> Self {
        ShapeStock {
            floor: 0,
            target: 0,
            ready: Vec::new(),
            adding: 0,
            last_demand: None,
            backoff: Duration::ZERO,
            retry_at: None,
        }
    }

    fn short(&self) -> u32 {
        self.target
            .saturating_sub(self.ready.len() as u32)
            .saturating_sub(self.adding)
    }

    /// A sixteenth of the floor, 1 to 64.
    fn urgent_floor(&self) -> u32 {
        (self.floor / 16).clamp(1, 64)
    }
}

/// The stocks of every shape a process serves.
#[derive(Debug)]
pub struct DeviceStock<T> {
    policy: StockPolicy,
    shapes: BTreeMap<DeviceShape, ShapeStock<T>>,
    /// What a fast add takes.
    fast_add: Option<Duration>,
    held_until: Option<Instant>,
    adds_since_count: u32,
    released: bool,
    hits: u64,
    misses: u64,
}

impl<T> DeviceStock<T> {
    /// An empty stock under `policy`.
    pub fn new(policy: StockPolicy) -> Self {
        DeviceStock {
            policy,
            shapes: BTreeMap::new(),
            fast_add: None,
            held_until: None,
            adds_since_count: 0,
            released: false,
            hits: 0,
            misses: 0,
        }
    }

    /// Declares `floor` more devices kept ready of `shape` (a kind's count less the devices kept
    /// started ahead for it); two kinds of one shape share its stock with the sum of their
    /// floors. A floor never takes more than the high watermark leaves.
    pub fn declare(&mut self, shape: DeviceShape, floor: u32) {
        let left = self
            .policy
            .high_watermark
            .saturating_sub(self.targets_total());
        let stock = self.shapes.entry(shape).or_insert_with(ShapeStock::new);
        let added = floor.min(left);
        stock.floor += added;
        // Devices already held of the shape (adopted at the start) count toward its new floor.
        stock.target = stock.target.max(stock.floor);
    }

    fn targets_total(&self) -> u32 {
        self.shapes.values().map(|s| s.target).sum()
    }

    /// A start's take: a stocked device of `shape`, counted a hit; or none, counted a miss, and
    /// the shape's target is raised by one where the other shapes' targets leave room. The
    /// caller then adds its own device under the process's mark.
    pub fn take(&mut self, shape: DeviceShape, now: Instant) -> Option<T> {
        if self.released {
            return None;
        }
        let total = self.targets_total();
        let high = self.policy.high_watermark;
        let stock = self.shapes.entry(shape).or_insert_with(ShapeStock::new);
        stock.last_demand = Some(now);
        match stock.ready.pop() {
            Some(device) => {
                self.hits += 1;
                Some(device)
            }
            None => {
                self.misses += 1;
                if total < high {
                    stock.target += 1;
                }
                None
            }
        }
    }

    /// A start ahead of demand's take: no demand, no hit or miss, no target raised.
    pub fn take_ahead(&mut self, shape: DeviceShape) -> Option<T> {
        if self.released {
            return None;
        }
        self.shapes.get_mut(&shape).and_then(|s| s.ready.pop())
    }

    /// Takes into the stock a device the process found at its start (a predecessor's, under a
    /// mark it took), or one a start did not use. A shape the stock did not keep is kept from now
    /// on with a floor of 0, and the shape's target covers every device it holds: what no start
    /// asks for falls back to the floor as an idle shape's surplus does.
    pub fn adopt(&mut self, shape: DeviceShape, device: T) {
        let stock = self.shapes.entry(shape).or_insert_with(ShapeStock::new);
        stock.ready.push(device);
        stock.target = stock
            .target
            .max(u32::try_from(stock.ready.len()).unwrap_or(u32::MAX));
    }

    /// What `shape`'s refill does next.
    pub fn refill(&self, shape: DeviceShape, ctx: &RefillContext) -> RefillDecision {
        let Some(stock) = self.shapes.get(&shape) else {
            return RefillDecision::Idle;
        };
        if self.released || stock.short() == 0 {
            return RefillDecision::Idle;
        }
        if let Some(at) = stock.retry_at.filter(|&at| at > ctx.now) {
            return RefillDecision::Wait(at - ctx.now);
        }
        if let Some(at) = self.held_until.filter(|&at| at > ctx.now) {
            return RefillDecision::Wait(at - ctx.now);
        }
        let age = ctx.now.saturating_duration_since(ctx.room_read_at);
        if !ctx.room.refill_allowed() {
            return if age >= RECOUNT_EVERY {
                RefillDecision::Recount
            } else {
                RefillDecision::Wait(RECOUNT_EVERY - age)
            };
        }
        if age >= RECOUNT_EVERY || (ctx.room.near_limit() && self.adds_since_count > 0) {
            return RefillDecision::Recount;
        }
        let since_start = ctx
            .last_start
            .map(|at| ctx.now.saturating_duration_since(at));
        let yielding =
            ctx.starting || since_start.is_some_and(|since| since < self.policy.yield_after_start);
        let urgent = (stock.ready.len() as u32) < stock.urgent_floor();
        if yielding && !urgent && self.adding_total() > 0 {
            let left = since_start
                .map_or(self.policy.yield_after_start, |since| {
                    self.policy.yield_after_start.saturating_sub(since)
                })
                .max(Duration::from_millis(1));
            return RefillDecision::Wait(left);
        }
        RefillDecision::Add
    }

    fn adding_total(&self) -> u32 {
        self.shapes.values().map(|s| s.adding).sum()
    }

    /// A refill starts an add of `shape`.
    pub fn begin_add(&mut self, shape: DeviceShape) {
        self.shapes
            .entry(shape)
            .or_insert_with(ShapeStock::new)
            .adding += 1;
        self.adds_since_count += 1;
    }

    /// The host's count was read.
    pub fn counted(&mut self) {
        self.adds_since_count = 0;
    }

    /// A refill's add of `shape` ended with `device` after `took`. An add over the slow floor
    /// and `slow_add_factor` times the fast ones holds the refills back for as long as it took.
    /// A device added after a release is handed back for deletion.
    pub fn added(
        &mut self,
        shape: DeviceShape,
        device: T,
        took: Duration,
        now: Instant,
    ) -> Option<T> {
        let slow = self.fast_add.is_some_and(|fast| {
            took > self.policy.slow_add_floor
                && took > fast.saturating_mul(self.policy.slow_add_factor)
        });
        if slow {
            self.held_until = Some(now + took);
        }
        // A fast add's time: the least one seen, which drifts to what the adds take now. The
        // first adds of a stock are those of a burst, and a mean of them would call every add
        // of a burst usual.
        self.fast_add = Some(self.fast_add.map_or(took, |fast| {
            if took <= fast {
                took
            } else {
                fast + (took - fast) / FAST_ADD_DRIFT
            }
        }));
        let released = self.released;
        let stock = self.shapes.entry(shape).or_insert_with(ShapeStock::new);
        stock.adding = stock.adding.saturating_sub(1);
        stock.backoff = Duration::ZERO;
        stock.retry_at = None;
        if released {
            return Some(device);
        }
        stock.ready.push(device);
        None
    }

    /// A refill's add of `shape` failed: the shape backs off, doubling.
    pub fn add_failed(&mut self, shape: DeviceShape, now: Instant) {
        let policy = self.policy;
        let stock = self.shapes.entry(shape).or_insert_with(ShapeStock::new);
        stock.adding = stock.adding.saturating_sub(1);
        stock.backoff = if stock.backoff.is_zero() {
            policy.backoff_first
        } else {
            stock.backoff.saturating_mul(2).min(policy.backoff_most)
        };
        stock.retry_at = Some(now + stock.backoff);
    }

    /// Falls each shape no start asked for `idle_after` back to its floor, and hands back the
    /// stocked devices above it for deletion. A shape no start ever asked for (one adopted at
    /// the process's start) is idle from the first look on.
    pub fn decay(&mut self, now: Instant) -> Vec<T> {
        let idle = self.policy.idle_after;
        let mut surplus = Vec::new();
        for stock in self.shapes.values_mut() {
            let asked = *stock.last_demand.get_or_insert(now);
            let quiet = now.saturating_duration_since(asked) >= idle;
            if quiet && stock.target > stock.floor {
                stock.target = stock.floor;
                while stock.ready.len() as u32 > stock.target {
                    if let Some(device) = stock.ready.pop() {
                        surplus.push(device);
                    }
                }
            }
        }
        surplus
    }

    /// `ReleaseStock`: every stocked device, for deletion at once; nothing is stocked again.
    pub fn release(&mut self) -> Vec<T> {
        self.released = true;
        let mut out = Vec::new();
        for stock in self.shapes.values_mut() {
            stock.target = 0;
            stock.floor = 0;
            out.append(&mut stock.ready);
        }
        out
    }

    /// The devices stocked of `shape`.
    pub fn available(&self, shape: DeviceShape) -> u32 {
        self.shapes.get(&shape).map_or(0, |s| s.ready.len() as u32)
    }

    /// `shape`'s target.
    pub fn target(&self, shape: DeviceShape) -> u32 {
        self.shapes.get(&shape).map_or(0, |s| s.target)
    }

    /// `shape`'s floor.
    pub fn floor(&self, shape: DeviceShape) -> u32 {
        self.shapes.get(&shape).map_or(0, |s| s.floor)
    }

    /// The shapes the stock keeps.
    pub fn shapes(&self) -> impl Iterator<Item = DeviceShape> + '_ {
        self.shapes.keys().copied()
    }

    /// Takes that found a stocked device.
    pub fn hits(&self) -> u64 {
        self.hits
    }

    /// Takes that found none.
    pub fn misses(&self) -> u64 {
        self.misses
    }
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;

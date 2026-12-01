//! The process pool: a stock of pre-spawned, unconfigured VMM processes with a listening API
//! socket, so a create or a restore never waits for a spawn.
//!
//! The pool is logic over slots of any type, with time as a parameter: the backend spawns, ends
//! and settles the units; the pool decides how many, of which shape, and which to end.
//!
//! - A pooled process serves only the jail shape it was spawned into, so a pool keeps one
//!   partition per shape it stocks. `high_watermark` is the node's total depth; `low_watermark`
//!   is the floor each non-resizable partition is guaranteed. A resizable partition's floor is
//!   `resizable_percent` of `low_watermark`, rounded up, and all resizable partitions together
//!   hold at most that share of `high_watermark`, rounded up.
//! - A partition's ceiling is `high_watermark` less the sum, over every other partition, of the
//!   larger of its target and its floor, never below its own floor: a partition under claim
//!   pressure grows into what its siblings' floors leave, and never takes a sibling's floor.
//! - A take never waits; one that finds no live slot raises its partition's target by one, up to
//!   its ceiling. A partition that no take reaches for `idle_fallback` falls back to its floor,
//!   and the oldest ready units past it are ended.
//! - Refill is bounded background work: `refill_concurrency` builds at once, split across the
//!   partitions; one at a time while hot work that shares a host-wide lock runs and for
//!   `hot_grace` after it; a build four times slower than the fastest halves the parallel builds;
//!   a failed build backs its partition off, `backoff_min` doubling to `backoff_max`.
//! - A unit is reserved before it is built and settled once; shutdown drains the pool.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_vmm_ir::JailShape;
use serde::{Deserialize, Serialize};

use crate::error::{DriverError, Result};

/// The file that marks a pooled process's run directory.
pub const POOL_MARKER_FILE: &str = "pool.json";

/// A pooled process's marker: what proves the process is the one that was stocked, and the jail
/// shape it was spawned into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolMarker {
    pub pid: u32,
    pub start_ticks: u64,
    pub jail: JailShape,
}

/// The pool's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolConfig {
    /// `pool.process.low_watermark`.
    pub low_watermark: usize,
    /// `pool.process.high_watermark`.
    pub high_watermark: usize,
    /// `pool.process.resizable_percent`.
    pub resizable_percent: usize,
    /// `pool.refill_concurrency`.
    pub refill_concurrency: usize,
    /// How long a partition no take reaches keeps a target above its floor.
    pub idle_fallback: Duration,
    pub backoff_min: Duration,
    pub backoff_max: Duration,
    /// How long refill stays at one build after hot work ends.
    pub hot_grace: Duration,
}

impl Default for PoolConfig {
    fn default() -> Self {
        PoolConfig {
            low_watermark: 1024,
            high_watermark: 2048,
            resizable_percent: 10,
            refill_concurrency: 16,
            idle_fallback: Duration::from_secs(300),
            backoff_min: Duration::from_millis(100),
            backoff_max: Duration::from_secs(5),
            hot_grace: Duration::from_millis(100),
        }
    }
}

impl PoolConfig {
    /// Checks the settings together.
    pub fn check(&self) -> Result<()> {
        let refuse = |reason: &str| {
            Err(DriverError::unsupported(
                "the process pool's settings",
                reason.to_string(),
            ))
        };
        if self.low_watermark > self.high_watermark {
            return refuse("low_watermark is above high_watermark");
        }
        if self.resizable_percent > 100 {
            return refuse("resizable_percent is above 100");
        }
        if !(1..=256).contains(&self.refill_concurrency) {
            return refuse("refill_concurrency is not 1 to 256");
        }
        if self.backoff_min.is_zero() || self.backoff_min > self.backoff_max {
            return refuse("the backoff is empty or its minimum above its maximum");
        }
        Ok(())
    }

    /// The floor of a resizable partition: `resizable_percent` of `low_watermark`, rounded up.
    pub fn resizable_floor(&self) -> usize {
        percent_up(self.low_watermark, self.resizable_percent)
    }

    /// What all resizable partitions together hold at most: `resizable_percent` of
    /// `high_watermark`, rounded up.
    pub fn resizable_share(&self) -> usize {
        percent_up(self.high_watermark, self.resizable_percent)
    }
}

fn percent_up(value: usize, percent: usize) -> usize {
    (value.saturating_mul(percent)).div_ceil(100)
}

/// What a take found.
#[derive(Debug, PartialEq, Eq)]
pub enum Take<S> {
    /// A live slot.
    Slot(S),
    /// None: the caller spawns inline.
    Miss,
}

/// A unit reserved before it is built; settled once.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Reservation {
    id: u64,
    shape: JailShape,
}

impl Reservation {
    /// The shape to build.
    pub fn shape(&self) -> JailShape {
        self.shape
    }
}

/// How a build ended.
#[derive(Debug)]
pub enum BuildOutcome<S> {
    /// A stocked unit, and how long its build took.
    Built { slot: S, took: Duration },
    /// The build failed; the backend already ended what it spawned.
    Failed,
}

#[derive(Debug)]
struct Ready<S> {
    slot: S,
}

#[derive(Debug)]
struct Partition<S> {
    shape: JailShape,
    floor: usize,
    target: usize,
    ready: VecDeque<Ready<S>>,
    building: usize,
    last_claim: Instant,
    failures: u32,
    retry_at: Option<Instant>,
}

impl<S> Partition<S> {
    fn held(&self) -> usize {
        self.target.max(self.floor)
    }

    fn deficit(&self) -> usize {
        self.target.saturating_sub(self.ready.len() + self.building)
    }
}

/// The process pool's state.
#[derive(Debug)]
pub struct ProcessPool<S> {
    config: PoolConfig,
    partitions: Vec<Partition<S>>,
    in_flight: HashMap<u64, JailShape>,
    next_id: u64,
    parallel: usize,
    fastest_build: Option<Duration>,
    hot_work: usize,
    hot_until: Option<Instant>,
    draining: bool,
}

impl<S> ProcessPool<S> {
    /// A pool that stocks these shapes, each at its floor.
    pub fn new(config: PoolConfig, shapes: &[JailShape], now: Instant) -> Result<Self> {
        config.check()?;
        let mut partitions: Vec<Partition<S>> = Vec::with_capacity(shapes.len());
        for &shape in shapes {
            if partitions.iter().any(|p| p.shape == shape) {
                return Err(DriverError::unsupported(
                    "the process pool",
                    format!("the shape {shape} is stocked twice"),
                ));
            }
            let floor = if shape.resizable {
                config.resizable_floor()
            } else {
                config.low_watermark
            };
            partitions.push(Partition {
                shape,
                floor,
                target: floor,
                ready: VecDeque::new(),
                building: 0,
                last_claim: now,
                failures: 0,
                retry_at: None,
            });
        }
        Ok(ProcessPool {
            config,
            partitions,
            in_flight: HashMap::new(),
            next_id: 1,
            parallel: config.refill_concurrency,
            fastest_build: None,
            hot_work: 0,
            hot_until: None,
            draining: false,
        })
    }

    fn index(&self, shape: JailShape) -> Option<usize> {
        self.partitions.iter().position(|p| p.shape == shape)
    }

    /// The shapes the pool stocks.
    pub fn shapes(&self) -> Vec<JailShape> {
        self.partitions.iter().map(|p| p.shape).collect()
    }

    /// A partition's floor.
    pub fn floor(&self, shape: JailShape) -> Option<usize> {
        self.index(shape).map(|i| self.partitions[i].floor)
    }

    /// A partition's target.
    pub fn target(&self, shape: JailShape) -> Option<usize> {
        self.index(shape).map(|i| self.partitions[i].target)
    }

    /// A partition's ready units.
    pub fn ready(&self, shape: JailShape) -> usize {
        self.index(shape)
            .map_or(0, |i| self.partitions[i].ready.len())
    }

    /// A partition's units being built.
    pub fn building(&self, shape: JailShape) -> usize {
        self.index(shape).map_or(0, |i| self.partitions[i].building)
    }

    /// A partition's ceiling.
    pub fn ceiling(&self, shape: JailShape) -> Option<usize> {
        self.index(shape).map(|i| self.ceiling_of(i))
    }

    fn ceiling_of(&self, index: usize) -> usize {
        let partition = &self.partitions[index];
        let others: usize = self
            .partitions
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, p)| p.held())
            .sum();
        let mut ceiling = self
            .config
            .high_watermark
            .saturating_sub(others)
            .max(partition.floor);
        if partition.shape.resizable {
            let other_resizable: usize = self
                .partitions
                .iter()
                .enumerate()
                .filter(|(i, p)| *i != index && p.shape.resizable)
                .map(|(_, p)| p.held())
                .sum();
            let share = self
                .config
                .resizable_share()
                .saturating_sub(other_resizable)
                .max(partition.floor);
            ceiling = ceiling.min(share);
        }
        ceiling
    }

    /// Takes the oldest ready slot of a shape. A take never waits: one that finds none raises
    /// the target by one, up to the ceiling, and the caller spawns inline. A shape the pool does
    /// not stock is always a miss.
    pub fn take(&mut self, shape: JailShape, now: Instant) -> Take<S> {
        let Some(index) = self.index(shape) else {
            return Take::Miss;
        };
        let ceiling = self.ceiling_of(index);
        let partition = &mut self.partitions[index];
        partition.last_claim = now;
        match partition.ready.pop_front() {
            Some(ready) => Take::Slot(ready.slot),
            None => {
                partition.target = (partition.target + 1).min(ceiling);
                Take::Miss
            }
        }
    }

    /// Marks the start of hot work that shares a host-wide lock with refill.
    pub fn begin_hot_work(&mut self) {
        self.hot_work += 1;
    }

    /// Marks the end of hot work; refill stays at one build for `hot_grace`.
    pub fn end_hot_work(&mut self, now: Instant) {
        self.hot_work = self.hot_work.saturating_sub(1);
        if self.hot_work == 0 {
            self.hot_until = Some(now + self.config.hot_grace);
        }
    }

    /// How many builds may run at once now.
    pub fn parallel_builds(&self, now: Instant) -> usize {
        if self.hot_work > 0 || self.hot_until.is_some_and(|until| now < until) {
            1
        } else {
            self.parallel
        }
    }

    /// Reserves the builds to start now: up to the parallel bound less the builds in flight,
    /// one partition at a time in turn, each up to its deficit, none while it backs off.
    pub fn plan_builds(&mut self, now: Instant) -> Vec<Reservation> {
        let mut out = Vec::new();
        if self.draining {
            return out;
        }
        let mut room = self
            .parallel_builds(now)
            .saturating_sub(self.in_flight.len());
        while room > 0 {
            let mut reserved = false;
            for partition in &mut self.partitions {
                if room == 0 {
                    break;
                }
                if partition.retry_at.is_some_and(|at| now < at) || partition.deficit() == 0 {
                    continue;
                }
                partition.building += 1;
                let id = self.next_id;
                self.next_id += 1;
                self.in_flight.insert(id, partition.shape);
                out.push(Reservation {
                    id,
                    shape: partition.shape,
                });
                room -= 1;
                reserved = true;
            }
            if !reserved {
                break;
            }
        }
        out
    }

    /// Settles a reservation once. A built unit joins the ready stock, or comes back to the
    /// caller to end where the pool drains; a failed build backs its partition off.
    pub fn settle(
        &mut self,
        reservation: Reservation,
        outcome: BuildOutcome<S>,
        now: Instant,
    ) -> Option<S> {
        let shape = self.in_flight.remove(&reservation.id);
        let index = shape.and_then(|shape| self.index(shape));
        match outcome {
            BuildOutcome::Built { slot, took } => {
                self.note_build_time(took);
                let Some(index) = index else {
                    return Some(slot);
                };
                let partition = &mut self.partitions[index];
                partition.building = partition.building.saturating_sub(1);
                partition.failures = 0;
                partition.retry_at = None;
                if self.draining {
                    return Some(slot);
                }
                partition.ready.push_back(Ready { slot });
                None
            }
            BuildOutcome::Failed => {
                if let Some(index) = index {
                    let config = self.config;
                    let partition = &mut self.partitions[index];
                    partition.building = partition.building.saturating_sub(1);
                    partition.failures = partition.failures.saturating_add(1);
                    let doubled = config
                        .backoff_min
                        .saturating_mul(1u32 << partition.failures.saturating_sub(1).min(20));
                    partition.retry_at = Some(now + doubled.min(config.backoff_max));
                }
                None
            }
        }
    }

    fn note_build_time(&mut self, took: Duration) {
        let fastest = match self.fastest_build {
            Some(fastest) if fastest <= took => fastest,
            _ => {
                self.fastest_build = Some(took);
                took
            }
        };
        if took >= fastest.saturating_mul(4) && !fastest.is_zero() {
            self.parallel = (self.parallel / 2).max(1);
        } else if took <= fastest.saturating_mul(2)
            && self.parallel < self.config.refill_concurrency
        {
            self.parallel += 1;
        }
    }

    /// The pool's periodic pass: a partition no take reached for `idle_fallback` falls back to
    /// its floor, and every ready unit past a partition's target is handed back, oldest first,
    /// for the caller to end (it starts every end before it waits for any).
    pub fn tick(&mut self, now: Instant) -> Vec<S> {
        let mut surplus = Vec::new();
        for partition in &mut self.partitions {
            if now.saturating_duration_since(partition.last_claim) >= self.config.idle_fallback {
                partition.target = partition.floor;
            }
            while partition.ready.len() + partition.building > partition.target {
                match partition.ready.pop_front() {
                    Some(ready) => surplus.push(ready.slot),
                    None => break,
                }
            }
        }
        surplus
    }

    /// Shutdown: every ready unit comes back to be ended, and every build in flight comes back
    /// when it settles.
    pub fn drain(&mut self) -> Vec<S> {
        self.draining = true;
        let mut out = Vec::new();
        for partition in &mut self.partitions {
            out.extend(partition.ready.drain(..).map(|ready| ready.slot));
        }
        out
    }

    /// Whether the pool drains.
    pub fn draining(&self) -> bool {
        self.draining
    }
}

/// A failed spawn wait: `not_applied`, retryable after the time waited.
pub fn spawn_wait_failed(waited: Duration, reason: impl Into<String>) -> DriverError {
    let error = DriverError::retry_after("the VMM's spawn", waited, reason);
    debug_assert_eq!(error.disposition(), Disposition::NotApplied);
    error
}

#[cfg(test)]
#[path = "pool.test.rs"]
mod tests;

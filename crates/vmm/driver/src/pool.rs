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
//! - A take never waits, and it passes over the units that ended while they waited: it takes the
//!   oldest live one. One that finds no live slot raises its partition's target by one, up to
//!   its ceiling. A partition that no take reaches for `idle_fallback` falls back to its floor,
//!   and the oldest ready units past it are ended.
//! - Refill is bounded background work: `refill_concurrency` builds at once, split across the
//!   partitions; one at a time while hot work that shares a host-wide lock runs and for
//!   `hot_grace` after it ([`HotPace::OneBuild`]), or on the CPUs hot work leaves where a build
//!   shares nothing with hot work but the CPUs ([`HotPace::FreeCpus`]). A partition with fewer
//!   ready units than a sixteenth of its floor (1 to 64) refills as if no hot work ran: a start
//!   that finds no unit builds its own, beside the same work and while it waits.
//! - A slow build (above 20 ms and four times the fast build time, which drifts toward slower
//!   builds) holds the parallel builds to half of those that ran beside it, and any other allows
//!   one more; a failed build backs its partition off, `backoff_min` doubling to `backoff_max`.
//! - A unit is reserved before it is built and settled once: a reservation dropped unsettled
//!   holds its place for good. A worker that builds one unit at a time plans one
//!   ([`ProcessPool::plan_build`]); shutdown drains the pool. [`crate::stock::Stock`] runs the
//!   workers, which sleep until [`ProcessPool::next_change`].
//! - The pool publishes its partitions and counts its takes in [`crate::pool_metrics::METRICS`].

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_vmm_ir::JailShape;
use serde::{Deserialize, Serialize};

use crate::error::{DriverError, Result};
use crate::pool_metrics::{BuildEnd, METRICS};

/// The file that marks a pooled process's run directory.
pub const POOL_MARKER_FILE: &str = "pool.json";
/// A build at most this long is never slow, however fast the fastest was.
pub const SLOW_BUILD: Duration = Duration::from_millis(20);
/// A build slower than the fast build time by this factor is slow.
const SLOW_FACTOR: u32 = 4;
/// The fast build time moves toward a slower build by this fraction of the difference.
const FAST_DRIFT: u32 = 64;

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
    /// Nothing to build with yet (a jailed partition found no ready network slot): the
    /// partition backs off [`DEFERRED_BACKOFF`], doubling to [`DEFERRED_BACKOFF_MAX`] while it
    /// finds nothing, and looks again; no failure is counted.
    Deferred,
}

/// How long a partition whose build found nothing to build with waits before it looks again.
pub const DEFERRED_BACKOFF: Duration = Duration::from_millis(50);
/// The longest such a wait.
pub const DEFERRED_BACKOFF_MAX: Duration = Duration::from_millis(400);

/// A stocked unit. Tickets grow in the order units join, so a partition's ready units are in the
/// order of theirs.
#[derive(Debug)]
struct Ready<S> {
    slot: S,
    ticket: u64,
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
    /// The looks in a row that found nothing to build with.
    deferrals: u32,
    retry_at: Option<Instant>,
}

impl<S> Partition<S> {
    fn held(&self) -> usize {
        self.target.max(self.floor)
    }

    fn deficit(&self) -> usize {
        self.target.saturating_sub(self.ready.len() + self.building)
    }

    /// Whether so few units are ready that hot work holds its builds no longer.
    fn is_urgent(&self) -> bool {
        self.ready.len() < (self.floor / 16).clamp(1, 64)
    }

    fn backs_off(&self, now: Instant) -> bool {
        self.retry_at.is_some_and(|at| now < at)
    }
}

/// How refill paces itself while hot work runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotPace {
    /// One build at a time: a build takes host-wide locks hot work also takes.
    OneBuild,
    /// The builds the CPUs hot work leaves, two at least: a build shares only the CPUs with hot
    /// work, and a start that finds nothing ready builds its own on the same CPUs and waits for it.
    /// The number is the host's CPUs.
    FreeCpus(usize),
}

/// The process pool's state.
#[derive(Debug)]
pub struct ProcessPool<S> {
    config: PoolConfig,
    partitions: Vec<Partition<S>>,
    /// Each build in flight: its shape, and the most builds that ran at once while it did.
    in_flight: HashMap<u64, (JailShape, usize)>,
    next_id: u64,
    /// The ticket of the unit stocked last; none has ticket 0.
    last_ticket: u64,
    parallel: usize,
    /// The fast build time: the fastest seen, drifting toward slower builds.
    fast_build: Option<Duration>,
    /// The partition a plan starts from: the one after the last reserved.
    turn: usize,
    hot_work: usize,
    hot_until: Option<Instant>,
    hot_pace: HotPace,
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
                deferrals: 0,
                retry_at: None,
            });
        }
        let pool = ProcessPool {
            config,
            partitions,
            in_flight: HashMap::new(),
            next_id: 1,
            last_ticket: 0,
            parallel: config.refill_concurrency,
            fast_build: None,
            turn: 0,
            hot_work: 0,
            hot_until: None,
            hot_pace: HotPace::OneBuild,
            draining: false,
        };
        pool.publish();
        Ok(pool)
    }

    /// Sets how refill paces itself while hot work runs; [`HotPace::OneBuild`] at the start.
    pub fn pace_hot_work(&mut self, pace: HotPace) {
        self.hot_pace = pace;
    }

    /// Writes every partition's ready units, target and builds to the pool's gauges.
    fn publish(&self) {
        METRICS.parallel_builds(self.parallel);
        for partition in &self.partitions {
            METRICS.partition(
                partition.shape,
                partition.ready.len(),
                partition.target,
                partition.building,
            );
        }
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
    /// Every take is counted, a shape the pool does not stock as a miss of that shape.
    pub fn take(&mut self, shape: JailShape, now: Instant) -> Take<S> {
        self.take_live(shape, now, |_| true).0
    }

    /// [`ProcessPool::take`] of the oldest slot that is `alive`. The ones before it that are not
    /// come back too, for the caller to end: they are no hits, and only a take that finds no live
    /// one is a miss.
    pub fn take_live(
        &mut self,
        shape: JailShape,
        now: Instant,
        alive: impl Fn(&S) -> bool,
    ) -> (Take<S>, Vec<S>) {
        let mut dead = Vec::new();
        let Some(index) = self.index(shape) else {
            METRICS.claim(shape, false);
            return (Take::Miss, dead);
        };
        let ceiling = self.ceiling_of(index);
        let partition = &mut self.partitions[index];
        partition.last_claim = now;
        let taken = loop {
            match partition.ready.pop_front() {
                Some(ready) if alive(&ready.slot) => break Take::Slot(ready.slot),
                Some(ready) => dead.push(ready.slot),
                None => {
                    partition.target = (partition.target + 1).min(ceiling);
                    break Take::Miss;
                }
            }
        };
        METRICS.claim(shape, matches!(taken, Take::Slot(_)));
        METRICS.died(shape, dead.len());
        self.publish();
        (taken, dead)
    }

    /// The ticket of the unit that joined the stock last.
    pub fn last_ticket(&self) -> u64 {
        self.last_ticket
    }

    /// Takes the unit of `ticket`, which ended, out of the stock; none where it left it before.
    pub fn remove_dead(&mut self, ticket: u64) -> Option<S> {
        let (partition, at) = self.partitions.iter_mut().find_map(|partition| {
            let at = partition
                .ready
                .binary_search_by_key(&ticket, |ready| ready.ticket);
            at.ok().map(|at| (partition, at))
        })?;
        let removed = partition.ready.remove(at)?;
        METRICS.died(partition.shape, 1);
        self.publish();
        Some(removed.slot)
    }

    /// Counts a start of `shape` the pool cannot serve at all as a miss: its process must be
    /// spawned with what no stocked one holds. The target does not move, because a deeper stock
    /// would serve no such start.
    pub fn unserved(&self, shape: JailShape) {
        METRICS.claim(shape, false);
    }

    /// Marks the start of hot work that shares a host-wide lock with refill.
    pub fn begin_hot_work(&mut self) {
        self.hot_work += 1;
    }

    /// Marks the end of hot work; refill stays paced for `hot_grace`. Each begin is ended once.
    pub fn end_hot_work(&mut self, now: Instant) {
        self.hot_work = self.hot_work.saturating_sub(1);
        if self.hot_work == 0 {
            self.hot_until = Some(now + self.config.hot_grace);
        }
    }

    /// How many builds may run at once now, those of a partition that is all but empty aside: the
    /// parallel bound while no hot work runs and its grace is over; otherwise one
    /// ([`HotPace::OneBuild`]) or the CPUs hot work leaves, two at least and at most the parallel
    /// bound ([`HotPace::FreeCpus`]).
    pub fn parallel_builds(&self, now: Instant) -> usize {
        if self.hot_work == 0 && self.hot_until.is_none_or(|until| now >= until) {
            return self.parallel;
        }
        match self.hot_pace {
            HotPace::OneBuild => 1,
            HotPace::FreeCpus(cpus) => (cpus.saturating_sub(self.hot_work))
                .min(self.parallel)
                .max(self.least_builds()),
        }
    }

    /// The builds at once that neither hot work nor slow builds take from the refill: one where a
    /// build takes a lock that hot work waits for, two where it shares only the CPUs.
    fn least_builds(&self) -> usize {
        match self.hot_pace {
            HotPace::OneBuild => 1,
            HotPace::FreeCpus(_) => self.config.refill_concurrency.clamp(1, 2),
        }
    }

    /// Whether `partition` may have one more build now, where the pool's pace is `paced` builds.
    fn has_place(&self, partition: &Partition<S>, paced: usize, now: Instant) -> bool {
        let bound = if partition.is_urgent() {
            self.parallel
        } else {
            paced
        };
        self.in_flight.len() < bound && partition.deficit() > 0 && !partition.backs_off(now)
    }

    /// There is something to build with again: a partition that found nothing looks now.
    pub fn end_deferral(&mut self) {
        for partition in &mut self.partitions {
            if std::mem::take(&mut partition.deferrals) > 0 {
                partition.retry_at = None;
            }
        }
    }

    /// Whether a plan would reserve a build now.
    pub fn wants_build(&self, now: Instant) -> bool {
        let paced = self.parallel_builds(now);
        !self.draining && (self.partitions.iter()).any(|p| self.has_place(p, paced, now))
    }

    /// When time alone next changes what there is to do, where nothing is to do now: a backoff
    /// ends, the pace of hot work does, or a partition no take reached falls back to its floor.
    /// A take, a settled build and the end of hot work change it too, at once.
    pub fn next_change(&self, now: Instant) -> Option<Instant> {
        if self.draining {
            return None;
        }
        let paced = (self.hot_work == 0)
            .then_some(self.hot_until)
            .flatten()
            .filter(|until| *until > now);
        let of = |partition: &Partition<S>| {
            let build = match partition.retry_at.filter(|at| *at > now) {
                _ if partition.deficit() == 0 => None,
                Some(at) => Some(at),
                None => paced,
            };
            let falls = (partition.target > partition.floor)
                .then(|| partition.last_claim + self.config.idle_fallback);
            build.into_iter().chain(falls).min()
        };
        self.partitions.iter().filter_map(of).min()
    }

    /// Reserves the builds to start now: up to the pace of each partition less the builds in flight,
    /// one partition at a time in turn from the one after the last reserved, each up to its
    /// deficit, none while it backs off. Every reservation must be settled.
    pub fn plan_builds(&mut self, now: Instant) -> Vec<Reservation> {
        self.plan(now, usize::MAX)
    }

    /// Reserves one build to start now, as [`ProcessPool::plan_builds`] would: for a worker that
    /// builds one unit at a time. Plans of one build take the partitions in turn, so workers
    /// share the builds among them. A reservation dropped unsettled holds its place, so a worker
    /// never plans more than it settles.
    pub fn plan_build(&mut self, now: Instant) -> Option<Reservation> {
        self.plan(now, 1).pop()
    }

    fn plan(&mut self, now: Instant, most: usize) -> Vec<Reservation> {
        let mut out = Vec::new();
        if self.draining {
            return out;
        }
        let paced = self.parallel_builds(now);
        let count = self.partitions.len();
        while out.len() < most {
            let mut reserved = false;
            for step in 0..count {
                if out.len() == most {
                    break;
                }
                let index = (self.turn + step) % count;
                if !self.has_place(&self.partitions[index], paced, now) {
                    continue;
                }
                let partition = &mut self.partitions[index];
                partition.building += 1;
                let id = self.next_id;
                self.next_id += 1;
                self.in_flight.insert(id, (partition.shape, 0));
                out.push(Reservation {
                    id,
                    shape: partition.shape,
                });
                reserved = true;
                if most == 1 {
                    self.turn = (index + 1) % count;
                }
            }
            if !reserved {
                break;
            }
        }
        if !out.is_empty() {
            // Every build in flight ran beside as many as are in flight now.
            let running = self.in_flight.len();
            for (_, beside) in self.in_flight.values_mut() {
                *beside = (*beside).max(running);
            }
            self.publish();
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
        let ended = match &outcome {
            BuildOutcome::Built { .. } => BuildEnd::Built,
            BuildOutcome::Deferred => BuildEnd::Deferred,
            BuildOutcome::Failed => BuildEnd::Failed,
        };
        METRICS.build_ended(reservation.shape, ended);
        let back = self.settle_unit(reservation, outcome, now);
        self.publish();
        back
    }

    fn settle_unit(
        &mut self,
        reservation: Reservation,
        outcome: BuildOutcome<S>,
        now: Instant,
    ) -> Option<S> {
        let flight = self.in_flight.remove(&reservation.id);
        let index = flight.and_then(|(shape, _)| self.index(shape));
        let beside = flight.map_or(1, |(_, beside)| beside.max(1));
        match outcome {
            BuildOutcome::Built { slot, took } => {
                self.note_build_time(took, beside);
                let Some(index) = index else {
                    return Some(slot);
                };
                let partition = &mut self.partitions[index];
                partition.building = partition.building.saturating_sub(1);
                partition.failures = 0;
                partition.deferrals = 0;
                partition.retry_at = None;
                if self.draining {
                    return Some(slot);
                }
                self.last_ticket += 1;
                partition.ready.push_back(Ready {
                    slot,
                    ticket: self.last_ticket,
                });
                None
            }
            BuildOutcome::Deferred => {
                if let Some(index) = index {
                    let partition = &mut self.partitions[index];
                    partition.building = partition.building.saturating_sub(1);
                    // The builds that looked together found nothing once.
                    if !partition.backs_off(now) {
                        let doubled = DEFERRED_BACKOFF * (1 << partition.deferrals.min(8));
                        partition.retry_at = Some(now + doubled.min(DEFERRED_BACKOFF_MAX));
                        partition.deferrals = partition.deferrals.saturating_add(1);
                    }
                }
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

    /// Paces the refill after a build that took `took` beside `beside` builds (itself among
    /// them): a slow build holds the parallel builds to half of those that ran beside it, so the
    /// slow builds of one contended stretch do not halve them again and again; any other allows
    /// one more, up to the bound.
    fn note_build_time(&mut self, took: Duration, beside: usize) {
        let fast = match self.fast_build {
            None => took,
            Some(fast) if took < fast => took,
            Some(fast) => fast + (took - fast) / FAST_DRIFT,
        };
        self.fast_build = Some(fast);
        if self.is_slow(took, fast) {
            self.parallel = self.parallel.min((beside / 2).max(self.least_builds()));
        } else if self.parallel < self.config.refill_concurrency {
            self.parallel += 1;
        }
    }

    /// Whether a build of `took` is slow against the fast build time `fast`.
    fn is_slow(&self, took: Duration, fast: Duration) -> bool {
        took > SLOW_BUILD && took >= fast.saturating_mul(SLOW_FACTOR)
    }

    /// The fast build time: the fastest seen, drifting toward slower builds.
    pub fn fast_build(&self) -> Option<Duration> {
        self.fast_build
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
        self.publish();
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
        self.publish();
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

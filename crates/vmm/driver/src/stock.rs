//! The stock's workers: threads that keep a [`ProcessPool`] at its targets and sleep while there
//! is nothing to do.
//!
//! A worker plans, builds and settles one unit at a time, so no slow build holds up another. It
//! is woken by what changes the plan (a take, a settled build, a stocked unit that ended, the end
//! of hot work); where only time changes it, one worker waits for that instant and the others
//! sleep on. A worker that finds work wakes the next while there is more. A build that panics is
//! a failed one: its reservation is settled, its partition backs off, and its worker goes on.
//!
//! A stocked unit that ends while it waits leaves the stock at its exit, and a take passes over
//! one whose exit was not seen yet, so one dead process never sends a create to spawn its own
//! while live ones wait behind it.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_vmm_ir::JailShape;
use parking_lot::{Condvar, Mutex};

use crate::driver::StockDepth;
use crate::exit::ExitWatch;
use crate::pool::{BuildOutcome, ProcessPool, Reservation, Take};
use crate::pool_metrics::METRICS;

/// The longest a worker sleeps: it then looks whether its backend is still there. No work waits
/// for this look.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// A stocked unit.
pub trait StockUnit: Send + 'static {
    /// The watch of its process's exit.
    fn exit(&self) -> ExitWatch;
}

/// What a backend does for its stock.
pub trait StockKeeper<S>: Send + Sync + 'static {
    /// Builds one unit of `shape`; it ends what it spawned where it fails.
    fn build(&self, shape: JailShape) -> BuildOutcome<S>;

    /// Ends units together: every end starts before any wait.
    fn end(&self, units: Vec<S>);
}

#[derive(Debug)]
struct State<S> {
    pool: ProcessPool<S>,
    /// Units that ended while they waited, whose directories and leaves are still to be cleared.
    dead: Vec<S>,
    /// The instant one of the workers waits for.
    awaited: Option<Instant>,
    stopping: bool,
}

/// A pool and its workers.
#[derive(Debug)]
pub struct Stock<S> {
    state: Mutex<State<S>>,
    wake: Condvar,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

enum Work<S> {
    Build(Reservation),
    End(Vec<S>),
    /// Nothing: a long sleep ended.
    Look,
}

impl<S: StockUnit> Stock<S> {
    /// A stock of `pool`, with no worker yet.
    pub fn new(pool: ProcessPool<S>) -> Arc<Self> {
        Arc::new(Stock {
            state: Mutex::new(State {
                pool,
                dead: Vec::new(),
                awaited: None,
                stopping: false,
            }),
            wake: Condvar::new(),
            workers: Mutex::new(Vec::new()),
        })
    }

    /// Takes the oldest live unit of `shape` ([`ProcessPool::take_live`]). What ended before it
    /// is left to the workers: a take ends nothing.
    pub fn take(&self, shape: JailShape) -> Take<S> {
        let mut state = self.state.lock();
        let alive = |unit: &S| unit.exit().status().is_none();
        let (taken, mut dead) = state.pool.take_live(shape, Instant::now(), alive);
        state.dead.append(&mut dead);
        self.wake_for(&state);
        taken
    }

    /// Counts a start of `shape` that no stocked unit can serve ([`ProcessPool::unserved`]).
    pub fn unserved(&self, shape: JailShape) {
        self.state.lock().pool.unserved(shape);
    }

    /// The ready units of `shape`.
    pub fn ready(&self, shape: JailShape) -> usize {
        self.state.lock().pool.ready(shape)
    }

    /// A network slot came back: a partition that found none looks again now.
    pub fn slot_returned(&self) {
        let mut state = self.state.lock();
        state.pool.end_deferral();
        self.wake_for(&state);
    }

    /// The ready units of `shape`, its target and its builds in flight.
    pub fn levels(&self, shape: JailShape) -> (usize, usize, usize) {
        let state = self.state.lock();
        (
            state.pool.ready(shape),
            state.pool.target(shape).unwrap_or(0),
            state.pool.building(shape),
        )
    }

    /// How deep the stock is, all its shapes together; none where it keeps none ready.
    pub fn depth(&self) -> Option<StockDepth> {
        let state = self.state.lock();
        let mut depth = StockDepth::default();
        for shape in state.pool.shapes() {
            let target = state.pool.target(shape).unwrap_or(0);
            depth.ready += state.pool.ready(shape).min(target);
            depth.wanted += target;
        }
        (depth.wanted > 0).then_some(depth)
    }

    /// Marks the start of hot work ([`ProcessPool::begin_hot_work`]).
    pub fn begin_hot_work(&self) {
        self.state.lock().pool.begin_hot_work();
    }

    /// Marks the end of hot work ([`ProcessPool::end_hot_work`]).
    pub fn end_hot_work(&self) {
        let mut state = self.state.lock();
        state.pool.end_hot_work(Instant::now());
        self.wake_for(&state);
    }

    /// Wakes a worker where there is work now, or where the next change comes before the one a
    /// worker waits for.
    fn wake_for(&self, state: &State<S>) {
        let now = Instant::now();
        let sooner = || {
            let next = state.pool.next_change(now);
            next.is_some_and(|at| state.awaited.is_none_or(|awaited| at < awaited))
        };
        if !state.dead.is_empty() || state.pool.wants_build(now) || sooner() {
            self.wake.notify_one();
        }
    }

    /// One unit of work on the calling thread: plans one build, builds it and settles it. False
    /// where nothing is to build now.
    pub fn build_one(self: &Arc<Self>, keeper: &impl StockKeeper<S>) -> bool {
        let planned = self.state.lock().pool.plan_build(Instant::now());
        let Some(reservation) = planned else {
            return false;
        };
        self.build(keeper, reservation);
        true
    }

    /// One pass on the calling thread: every build to start now, one after another, then the
    /// units past their partition's target and those that ended. Answers how many were built.
    pub fn pass(self: &Arc<Self>, keeper: &impl StockKeeper<S>) -> usize {
        let planned = self.state.lock().pool.plan_builds(Instant::now());
        let mut built = 0;
        for reservation in planned {
            built += usize::from(self.build(keeper, reservation));
        }
        self.keep_house(keeper);
        built
    }

    /// Ends the units past their partition's target and those that ended while they waited.
    pub fn keep_house(&self, keeper: &impl StockKeeper<S>) {
        let units = {
            let mut state = self.state.lock();
            let mut units = std::mem::take(&mut state.dead);
            units.append(&mut state.pool.tick(Instant::now()));
            units
        };
        if !units.is_empty() {
            end(keeper, units);
        }
    }

    /// Builds the unit of `reservation` and settles it; whether it was built.
    fn build(self: &Arc<Self>, keeper: &impl StockKeeper<S>, reservation: Reservation) -> bool {
        let shape = reservation.shape();
        let outcome = catch_unwind(AssertUnwindSafe(|| keeper.build(shape)));
        let outcome = outcome.unwrap_or_else(|panic| {
            METRICS.build_panicked(shape);
            tracing::error!(%shape, panic = text_of(panic.as_ref()), "a build of the stock panicked");
            BuildOutcome::Failed
        });
        let exit = match &outcome {
            BuildOutcome::Built { slot, .. } => Some(slot.exit()),
            BuildOutcome::Failed | BuildOutcome::Deferred => None,
        };
        let built = exit.is_some();
        let (back, ticket) = {
            let mut state = self.state.lock();
            let back = state.pool.settle(reservation, outcome, Instant::now());
            (back, state.pool.last_ticket())
        };
        match (back, exit) {
            // The pool drains.
            (Some(unit), _) => end(keeper, vec![unit]),
            // Outside the lock: a process that ended already runs this now.
            (None, Some(exit)) => {
                let stock = Arc::downgrade(self);
                exit.on_exit(move |_| {
                    if let Some(stock) = stock.upgrade() {
                        stock.died(ticket);
                    }
                });
            }
            (None, None) => {}
        }
        built
    }

    /// The unit of `ticket` ended: it leaves the stock, where a take has not had it, and another
    /// is built in its place.
    fn died(&self, ticket: u64) {
        let mut state = self.state.lock();
        if let Some(unit) = state.pool.remove_dead(ticket) {
            state.dead.push(unit);
            self.wake.notify_one();
        }
    }

    /// Starts `workers` workers, each named `name` and its number; a second call starts none.
    /// They end with [`Stock::stop`], or once `keeper` is gone.
    pub fn start<K: StockKeeper<S>>(
        self: &Arc<Self>,
        name: &str,
        workers: usize,
        keeper: &Weak<K>,
    ) -> std::io::Result<()> {
        let mut running = self.workers.lock();
        if !running.is_empty() {
            return Ok(());
        }
        for index in 0..workers.max(1) {
            let (stock, keeper) = (Arc::clone(self), Weak::clone(keeper));
            let worker = std::thread::Builder::new()
                .name(format!("{name}-{index}"))
                .spawn(move || stock.serve(&keeper))?;
            running.push(worker);
        }
        Ok(())
    }

    fn serve<K: StockKeeper<S>>(self: &Arc<Self>, keeper: &Weak<K>) {
        while let Some(work) = self.next_work() {
            let Some(keeper) = keeper.upgrade() else {
                return;
            };
            match work {
                Work::Build(reservation) => {
                    self.build(&*keeper, reservation);
                }
                Work::End(units) => end(&*keeper, units),
                Work::Look => {}
            }
        }
    }

    /// The next work of a worker, waited for; none once the stock stops.
    fn next_work(&self) -> Option<Work<S>> {
        let mut state = self.state.lock();
        loop {
            if state.stopping {
                return None;
            }
            let now = Instant::now();
            let mut units = std::mem::take(&mut state.dead);
            units.append(&mut state.pool.tick(now));
            let work = if units.is_empty() {
                state.pool.plan_build(now).map(Work::Build)
            } else {
                Some(Work::End(units))
            };
            if let Some(work) = work {
                // There may be more, or an instant that this worker no longer waits for.
                self.wake_for(&state);
                return Some(work);
            }
            let next = state.pool.next_change(now);
            let awaits = next.filter(|at| state.awaited.is_none_or(|awaited| *at < awaited));
            if awaits.is_some() {
                state.awaited = awaits;
            }
            let until = awaits.unwrap_or(now + LOOK_AGAIN);
            let slept = self.wake.wait_until(&mut state, until).timed_out();
            if awaits.is_some() && state.awaited == awaits {
                state.awaited = None;
            }
            if slept && awaits.is_none() {
                return Some(Work::Look);
            }
        }
    }

    /// Stops the workers, waits for their builds, and answers every unit left, for the caller to
    /// end. Nothing is built any more.
    pub fn stop(&self) -> Vec<S> {
        let mut left = {
            let mut state = self.state.lock();
            state.stopping = true;
            let mut left = std::mem::take(&mut state.dead);
            left.append(&mut state.pool.drain());
            left
        };
        self.wake.notify_all();
        let workers = std::mem::take(&mut *self.workers.lock());
        let own = std::thread::current().id();
        for worker in workers {
            if worker.thread().id() != own {
                let _ = worker.join();
            }
        }
        left.append(&mut self.state.lock().dead);
        left
    }
}

/// Ends `units`; a panic there loses only what of them was not cleared yet.
fn end<S>(keeper: &impl StockKeeper<S>, units: Vec<S>) {
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| keeper.end(units))) {
        tracing::error!(
            panic = text_of(panic.as_ref()),
            "the end of stocked units panicked"
        );
    }
}

/// What a panic said.
pub fn text_of(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<&'static str>().copied();
    text.or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no text")
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;

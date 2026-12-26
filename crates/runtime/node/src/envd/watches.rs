//! What is due of the node's SDK daemons, and when: a table that a few workers take from.
//!
//! - A sandbox has at most one due, and one worker at a time serves it. A later run's due stands
//!   over an earlier run's; of one run, a replacement stands over what else is due of it, since
//!   the end of a new daemon may arrive while a worker still holds that daemon's commit.
//! - What a worker could not do yet comes back after a short pause of its own (the sandbox was
//!   busy, or inside an operation that may end in the same run). What failed comes back after
//!   the daemon's pause, which doubles from 1 s to 30 s.
//! - A sandbox whose last due held its worker for long is slow: at most half of the workers
//!   serve slow ones, so a few guests that hang hold up no other daemon.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{ExecutionGeneration, SandboxId};
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};

use super::replace::Finished;
use crate::metrics::{EnvdClosed, METRICS};
use crate::subsystems::EnvdWatchEnd;

/// The first and the longest pause before a replacement is tried again.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(30);

/// A daemon that exits within this of its start is replaced only after a pause.
const EARLY_EXIT: Duration = Duration::from_secs(10);

/// The workers that serve the daemons' dues.
pub const WORKERS: usize = 4;

/// How many of the workers serve slow sandboxes at once.
const SLOW_WORKERS: usize = WORKERS / 2;

/// A sandbox whose due held its worker for this long is slow until one of its dues does not.
const SLOW: Duration = Duration::from_secs(2);

/// What is due of a daemon.
#[derive(Clone, Debug)]
pub enum DueKind {
    /// A ready daemon has no watch: attach one.
    Watch,
    /// The daemon ended, or did not come up: close its route and replace it.
    Replace,
    /// The route is closed and its owner has not yet said that nothing is left on it: look
    /// again, and state the close again.
    Drain {
        /// The epoch the route closed at.
        epoch: u64,
        /// When the wait began.
        since: Instant,
    },
    /// A new daemon is up, and its route could not be opened yet.
    Commit(Arc<Finished>),
}

impl DueKind {
    /// Which of two dues of one run stands: the higher, else the later.
    fn rank(&self) -> u8 {
        match self {
            DueKind::Watch => 0,
            DueKind::Drain { .. } | DueKind::Commit(_) => 1,
            DueKind::Replace => 2,
        }
    }
}

/// A daemon a worker is due to look at.
#[derive(Clone, Debug)]
pub struct Due {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The run the daemon belongs to.
    pub generation: ExecutionGeneration,
    /// What is due.
    pub kind: DueKind,
    /// When.
    pub at: Instant,
    /// The pause it came back after, zero for one that was not tried.
    waited: Duration,
}

impl Due {
    /// The same due, of another kind.
    pub fn of_kind(&self, kind: DueKind) -> Self {
        Due {
            kind,
            ..self.clone()
        }
    }
}

/// What the table knows of the daemons of a sandbox's run.
#[derive(Debug)]
struct Lived {
    generation: ExecutionGeneration,
    /// The pause before the next replacement.
    pause: Duration,
    /// When the last daemon came up.
    since: Option<Instant>,
    /// The highest launch a start was keyed by, which the row may not know yet.
    launch: u32,
}

impl Lived {
    fn of(generation: ExecutionGeneration) -> Self {
        Lived {
            generation,
            pause: RETRY_FIRST,
            since: None,
            launch: 0,
        }
    }

    /// The pause that is due now; the next is twice as long.
    fn next_pause(&mut self) -> Duration {
        let pause = self.pause;
        self.pause = (pause * 2).min(RETRY_MAX);
        pause
    }
}

#[derive(Debug, Default)]
struct Watched {
    due: AHashMap<SandboxId, Due>,
    lived: AHashMap<SandboxId, Lived>,
    /// Each sandbox's latest watch: its run and its number. The end of an earlier watch of the
    /// same daemon says nothing more.
    watching: AHashMap<SandboxId, (ExecutionGeneration, u64)>,
    /// The number of the last watch.
    watches: u64,
    /// The sandboxes a worker serves now, and whether each is slow.
    serving: AHashMap<SandboxId, bool>,
    slow: AHashSet<SandboxId>,
    /// The sandboxes that run with their route closed: their run, and since when.
    closed: AHashMap<SandboxId, (ExecutionGeneration, Instant)>,
    stopped: bool,
}

impl Watched {
    /// What is known of the run of `generation`, which stands over an earlier one; none once a
    /// later run stands: a worker may still be at the end of what it did for the earlier one.
    fn lived(&mut self, sandbox: SandboxId, generation: ExecutionGeneration) -> Option<&mut Lived> {
        let lived = self
            .lived
            .entry(sandbox)
            .or_insert_with(|| Lived::of(generation));
        if lived.generation.0 < generation.0 {
            *lived = Lived::of(generation);
        }
        (lived.generation == generation).then_some(lived)
    }

    fn put(&mut self, due: Due) {
        let stands = self.due.get(&due.sandbox).is_some_and(|held| {
            held.generation.0 > due.generation.0
                || (held.generation == due.generation && held.kind.rank() > due.kind.rank())
        });
        if !stands {
            self.due.insert(due.sandbox, due);
        }
    }

    /// The route of the run of `generation` is closed. The first word of it stands: its time and
    /// its `reason`, which is none where another process saw it.
    fn close(
        &mut self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        reason: Option<EnvdClosed>,
    ) {
        let held = self.closed.get(&sandbox).map(|(held, _)| held.0);
        if held.is_some_and(|held| held >= generation.0) {
            return;
        }
        self.closed.insert(sandbox, (generation, Instant::now()));
        if let Some(reason) = reason {
            METRICS.envd_routes_closed_total.with(reason).inc();
        }
        self.show();
    }

    /// States how many routes are closed, and for how long the oldest.
    fn show(&self) {
        let oldest = self.closed.values().map(|(_, since)| since.elapsed()).max();
        let units = |number: u64| i64::try_from(number).unwrap_or(i64::MAX);
        METRICS
            .envd_routes_closed
            .set(units(self.closed.len() as u64));
        METRICS
            .envd_route_closed_oldest_seconds
            .set(units(oldest.unwrap_or_default().as_secs()));
    }

    /// Whether a worker may take a due of `sandbox` now.
    fn free(&self, sandbox: &SandboxId) -> bool {
        !self.serving.contains_key(sandbox)
            && (!self.slow.contains(sandbox)
                || self.serving.values().filter(|slow| **slow).count() < SLOW_WORKERS)
    }
}

/// The daemons the node watches and what is due of them.
#[derive(Debug, Default)]
pub struct EnvdWatches {
    state: Mutex<Watched>,
    wake: Condvar,
}

/// A due a worker serves, given back when dropped: its sandbox's next due may then be taken.
#[derive(Debug)]
pub struct Serving<'a> {
    watches: &'a EnvdWatches,
    since: Instant,
    /// What is due.
    pub due: Due,
}

impl Drop for Serving<'_> {
    fn drop(&mut self) {
        let mut state = self.watches.state.lock();
        state.serving.remove(&self.due.sandbox);
        if self.since.elapsed() >= SLOW {
            state.slow.insert(self.due.sandbox);
        } else {
            state.slow.remove(&self.due.sandbox);
        }
        drop(state);
        self.watches.wake.notify_all();
    }
}

impl EnvdWatches {
    /// No daemon watched.
    pub fn new() -> Self {
        EnvdWatches::default()
    }

    /// Makes `kind` due of the run of `generation`, `after` from now.
    pub fn schedule(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        kind: DueKind,
        after: Duration,
    ) {
        self.state.lock().put(Due {
            sandbox,
            generation,
            kind,
            at: Instant::now() + after,
            waited: Duration::ZERO,
        });
        self.wake.notify_one();
    }

    /// Brings `due` back: nothing failed, the sandbox could not be served yet. The pause is
    /// `first`, then twice the one before, up to `most`.
    pub fn again(&self, due: Due, first: Duration, most: Duration) {
        let waited = (due.waited * 2).clamp(first, most);
        self.state.lock().put(Due {
            at: Instant::now() + waited,
            waited,
            ..due
        });
        self.wake.notify_one();
    }

    /// A daemon of `generation` came up: an exit within 10 s from now is an early one.
    pub fn came_up(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        if let Some(lived) = self.state.lock().lived(sandbox, generation) {
            lived.since = Some(Instant::now());
        }
    }

    /// The starts of `generation` took the launches up to `launch`.
    pub fn launched(&self, sandbox: SandboxId, generation: ExecutionGeneration, launch: u32) {
        if let Some(lived) = self.state.lock().lived(sandbox, generation) {
            lived.launch = lived.launch.max(launch);
        }
    }

    /// The route of the run of `generation` is closed, for `reason` where this process saw why.
    pub fn closed(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        reason: Option<EnvdClosed>,
    ) {
        self.state.lock().close(sandbox, generation, reason);
    }

    /// The route of the run of `generation` is open: how long it, or an earlier run's, was
    /// closed.
    pub fn opened(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> Option<Duration> {
        let mut state = self.state.lock();
        let (held, since) = *state.closed.get(&sandbox)?;
        if held.0 > generation.0 {
            return None;
        }
        state.closed.remove(&sandbox);
        state.show();
        Some(since.elapsed())
    }

    /// The highest launch a start of `generation` took, as far as this process knows.
    pub fn last_launch(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> u32 {
        let mut state = self.state.lock();
        state
            .lived(sandbox, generation)
            .map_or(0, |lived| lived.launch)
    }

    /// A watch of the daemon of `generation` begins: its number, which its end names. It stands
    /// over every earlier watch of the sandbox, whose end is then forgotten, but not over one of
    /// a later run.
    pub fn watching(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> u64 {
        let mut state = self.state.lock();
        state.watches = state.watches.wrapping_add(1);
        let watch = state.watches;
        let later = state
            .watching
            .get(&sandbox)
            .is_some_and(|held| held.0.0 > generation.0);
        if !later {
            state.watching.insert(sandbox, (generation, watch));
        }
        watch
    }

    /// Whether the watch numbered `watch` still holds.
    pub fn holds(&self, sandbox: SandboxId, generation: ExecutionGeneration, watch: u64) -> bool {
        self.state.lock().watching.get(&sandbox) == Some(&(generation, watch))
    }

    /// Whether a daemon of `generation` is watched, or something is due or served of it.
    pub fn knows(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        let state = self.state.lock();
        state.serving.contains_key(&sandbox)
            || state
                .due
                .get(&sandbox)
                .is_some_and(|due| due.generation == generation)
            || state
                .watching
                .get(&sandbox)
                .is_some_and(|watch| watch.0 == generation)
    }

    /// Whether a replacement of the daemon of `generation` is due.
    pub fn replaces(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        self.state
            .lock()
            .due
            .get(&sandbox)
            .is_some_and(|due| due.generation == generation && matches!(due.kind, DueKind::Replace))
    }

    /// The watch numbered `watch` ended: an exit is replaced (after a pause where the daemon
    /// lived less than 10 s), a lost connection is attached again after a pause. The end of a
    /// watch a later one stands over is forgotten.
    pub fn ended(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        watch: u64,
        end: EnvdWatchEnd,
    ) {
        let (kind, pause) = {
            let mut state = self.state.lock();
            if state.watching.get(&sandbox) != Some(&(generation, watch)) {
                return;
            }
            state.watching.remove(&sandbox);
            match end {
                EnvdWatchEnd::Lost => (DueKind::Watch, RETRY_FIRST),
                EnvdWatchEnd::Exited | EnvdWatchEnd::OomKilled => {
                    let reason = match end {
                        EnvdWatchEnd::OomKilled => EnvdClosed::OomKilled,
                        _ => EnvdClosed::Exited,
                    };
                    state.close(sandbox, generation, Some(reason));
                    let Some(lived) = state.lived(sandbox, generation) else {
                        return;
                    };
                    let early = lived
                        .since
                        .is_some_and(|since| since.elapsed() < EARLY_EXIT);
                    let pause = if early {
                        lived.next_pause()
                    } else {
                        lived.pause = RETRY_FIRST;
                        Duration::ZERO
                    };
                    (DueKind::Replace, pause)
                }
            }
        };
        self.schedule(sandbox, generation, kind, pause);
    }

    /// What was due failed: it is tried again after the pause, which doubles up to 30 s.
    pub fn failed(&self, sandbox: SandboxId, generation: ExecutionGeneration, kind: DueKind) {
        let pause = match self.state.lock().lived(sandbox, generation) {
            Some(lived) => lived.next_pause(),
            None => return,
        };
        self.schedule(sandbox, generation, kind, pause);
    }

    /// The owner said that nothing is left on the route of `sandbox` closed at `epoch`: what
    /// waited for that is due now.
    pub fn drained(&self, sandbox: SandboxId, epoch: u64) {
        let mut state = self.state.lock();
        if let Some(due) = state.due.get_mut(&sandbox)
            && matches!(due.kind, DueKind::Drain { epoch: closed, .. } if closed <= epoch)
        {
            due.at = Instant::now();
            drop(state);
            self.wake.notify_one();
        }
    }

    /// Forgets the sandbox's run of `generation`: it ended, paused or moved on.
    pub fn forget(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        let mut state = self.state.lock();
        if state
            .due
            .get(&sandbox)
            .is_some_and(|due| due.generation == generation)
        {
            state.due.remove(&sandbox);
        }
        if state
            .lived
            .get(&sandbox)
            .is_some_and(|lived| lived.generation == generation)
        {
            state.lived.remove(&sandbox);
            state.slow.remove(&sandbox);
        }
        if state
            .watching
            .get(&sandbox)
            .is_some_and(|watch| watch.0 == generation)
        {
            state.watching.remove(&sandbox);
        }
        if state
            .closed
            .get(&sandbox)
            .is_some_and(|closed| closed.0 == generation)
        {
            state.closed.remove(&sandbox);
            state.show();
        }
    }

    /// What is due of the sandbox, if anything.
    #[cfg(test)]
    pub fn due_of(&self, sandbox: &SandboxId) -> Option<Due> {
        self.state.lock().due.get(sandbox).cloned()
    }

    /// Makes what is due of the sandbox due now.
    #[cfg(test)]
    pub fn ripen(&self, sandbox: &SandboxId) {
        if let Some(due) = self.state.lock().due.get_mut(sandbox) {
            due.at = Instant::now();
        }
    }

    /// How many sandboxes the table holds anything of.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        let state = self.state.lock();
        state.due.len()
            + state.lived.len()
            + state.watching.len()
            + state.slow.len()
            + state.closed.len()
    }

    /// Whether the sandbox's route is known to be closed.
    #[cfg(test)]
    pub fn is_closed(&self, sandbox: &SandboxId) -> bool {
        self.state.lock().closed.contains_key(sandbox)
    }

    /// Takes the next due whose time came of a sandbox no worker serves, waiting up to `wait`;
    /// none once stopped. Work on a closed route comes before a watch that is missing. The
    /// sandbox is served until the answer is dropped.
    pub fn next(&self, wait: Duration) -> Option<Serving<'_>> {
        let until = Instant::now() + wait;
        let mut state = self.state.lock();
        loop {
            if state.stopped {
                return None;
            }
            let now = Instant::now();
            let ripe = state
                .due
                .values()
                .filter(|due| due.at <= now && state.free(&due.sandbox))
                .min_by_key(|due| (matches!(due.kind, DueKind::Watch), due.at))
                .map(|due| due.sandbox);
            if let Some(due) = ripe.and_then(|sandbox| state.due.remove(&sandbox)) {
                let slow = state.slow.contains(&due.sandbox);
                state.serving.insert(due.sandbox, slow);
                return Some(Serving {
                    watches: self,
                    since: now,
                    due,
                });
            }
            if now >= until {
                state.show();
                return None;
            }
            let wake = state
                .due
                .values()
                .filter(|due| state.free(&due.sandbox))
                .map(|due| due.at)
                .min()
                .map_or(until, |at| at.min(until));
            self.wake.wait_until(&mut state, wake);
        }
    }

    /// The workers start: what is due is taken again.
    pub fn start(&self) {
        self.state.lock().stopped = false;
    }

    /// Stops the workers: what is due waits.
    pub fn stop(&self) {
        self.state.lock().stopped = true;
        self.wake.notify_all();
    }
}

#[cfg(test)]
#[path = "watches.test.rs"]
mod tests;

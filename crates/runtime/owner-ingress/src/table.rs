//! The route table: every sandbox the node routes, in 64 shards, each with one notifier that
//! every insert, removal and restatement of the shard wakes.
//!
//! The control process projects each row into a route after each commit, in commit order; the
//! table applies each as it reads it. A table that has heard no full state answers every request
//! with a retryable refusal. A request that meets a route on its way to running, or an idle
//! sandbox that is to pause, registers with its shard's notifier, then reads the route again, so
//! no change between the read and the wait is lost.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

use agentrun_identity::SandboxId;
use ahash::AHashMap;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::control::ControlLink;
use crate::metrics::{METRICS, WaitOutcome};
use crate::route::{Lifecycle, Meets, Route};
use crate::session::SandboxSessions;

/// The shards of the table.
pub const ROUTE_SHARDS: usize = 64;

/// A routed sandbox: its route and its sessions.
#[derive(Clone, Debug)]
pub(crate) struct Slot {
    pub(crate) route: Arc<Route>,
    pub(crate) sessions: Arc<SandboxSessions>,
}

/// What a lookup found.
#[derive(Clone, Debug)]
pub(crate) enum Lookup {
    /// The table has heard no full state.
    NoState,
    /// The node does not route the sandbox.
    Absent,
    /// The sandbox's route.
    Found(Slot),
}

impl Lookup {
    /// Until when a request that found this waits for the next route, by `deadline`; none where it
    /// goes on with this one.
    fn waits_until(&self, deadline: Instant) -> Option<Instant> {
        let Lookup::Found(slot) = self else {
            return None;
        };
        if matches!(slot.route.meets(), Meets::OnItsWay | Meets::Pausing) {
            return Some(deadline);
        }
        let hold = slot.sessions.hold()?;
        Some(hold.until.map_or(deadline, |until| until.min(deadline)))
    }
}

/// On cache lines of its own: a reader writes the lock's word too, which would move the line of a
/// neighbour between the cores that read it.
#[derive(Debug, Default)]
#[repr(align(128))]
struct Shard {
    slots: RwLock<AHashMap<SandboxId, Slot>>,
    /// Told by broadcasts alone: a single notice would miss a waiter that was not polled yet.
    changed: Notify,
}

/// Every route of the node.
#[derive(Debug)]
pub struct RouteTable {
    shards: Box<[Shard]>,
    full_state: AtomicBool,
    routes: AtomicUsize,
    stop: CancellationToken,
}

impl Default for RouteTable {
    fn default() -> Self {
        RouteTable::new()
    }
}

impl RouteTable {
    /// An empty table that has heard no full state.
    pub fn new() -> Self {
        RouteTable {
            shards: (0..ROUTE_SHARDS).map(|_| Shard::default()).collect(),
            full_state: AtomicBool::new(false),
            routes: AtomicUsize::new(0),
            stop: CancellationToken::new(),
        }
    }

    /// The token that ends the sessions of every sandbox.
    pub fn stop(&self) -> &CancellationToken {
        &self.stop
    }

    /// Whether the table has heard a full state.
    pub fn has_full_state(&self) -> bool {
        self.full_state.load(Ordering::Acquire)
    }

    /// The routes held.
    pub fn len(&self) -> usize {
        self.routes.load(Ordering::Acquire)
    }

    /// Whether the table holds no route.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The route of `sandbox`, if the table holds one.
    pub fn route(&self, sandbox: &SandboxId) -> Option<Arc<Route>> {
        match self.lookup(sandbox) {
            Lookup::Found(slot) => Some(slot.route),
            Lookup::NoState | Lookup::Absent => None,
        }
    }

    fn shard(&self, sandbox: &SandboxId) -> &Shard {
        let id = sandbox.id();
        let folded = (id as u64) ^ ((id >> 64) as u64);
        &self.shards[(folded % ROUTE_SHARDS as u64) as usize]
    }

    pub(crate) fn lookup(&self, sandbox: &SandboxId) -> Lookup {
        if !self.has_full_state() {
            return Lookup::NoState;
        }
        let slots = self
            .shard(sandbox)
            .slots
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match slots.get(sandbox) {
            Some(slot) => Lookup::Found(slot.clone()),
            None => Lookup::Absent,
        }
    }

    /// What the sandbox did, as a beat says it, and where it is idle its new sessions wait from
    /// here on, for its pause. None where it had no session, or none of its is routed here.
    pub(crate) fn hold_if_idle(&self, sandbox: &SandboxId) -> Option<Result<(), i64>> {
        match self.lookup(sandbox) {
            Lookup::Found(slot) => slot.sessions.hold_if_idle(),
            Lookup::NoState | Lookup::Absent => None,
        }
    }

    /// Looks `sandbox` up and, where its route is on its way to running or the sandbox is to
    /// pause, waits for the next route until `deadline`. A route that moved on, or went, ends the
    /// wait; at the deadline the request goes on with the route it holds.
    pub(crate) async fn lookup_settled(&self, sandbox: &SandboxId, deadline: Instant) -> Lookup {
        let shard = self.shard(sandbox);
        let mut waited = false;
        loop {
            // Made before the look: a broadcast reaches it from here on, also one before its first
            // poll. A settled route takes no lock of the notifier so.
            let changed = shard.changed.notified();
            let lookup = self.lookup(sandbox);
            let Some(until) = lookup.waits_until(deadline) else {
                if waited {
                    METRICS
                        .session_route_waits_total
                        .with(WaitOutcome::Moved)
                        .inc();
                }
                return lookup;
            };
            waited = true;
            let timed_out = tokio::time::timeout_at(until, changed).await.is_err();
            if timed_out && until == deadline {
                METRICS
                    .session_route_waits_total
                    .with(WaitOutcome::TimedOut)
                    .inc();
                return self.lookup(sandbox);
            }
        }
    }

    /// Applies one row's route. A route of another run ends the sessions of the old run, and one
    /// of a paused sandbox those of its VM. Answers the sandbox's sessions.
    pub(crate) fn upsert(&self, route: Route) -> Arc<SandboxSessions> {
        let shard = self.shard(&route.sandbox_id);
        let sessions = {
            let mut slots = shard
                .slots
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let sessions = match slots.get(&route.sandbox_id) {
                Some(slot) => {
                    slot.sessions.follow(route.run);
                    slot.sessions.hold_as(&route);
                    if route.state == Lifecycle::PausedLocalReady {
                        slot.sessions.pause();
                    }
                    Arc::clone(&slot.sessions)
                }
                None => {
                    self.routes.fetch_add(1, Ordering::AcqRel);
                    METRICS.routes.inc();
                    Arc::new(SandboxSessions::new(route.run, &self.stop))
                }
            };
            // Before the slot is there to be read: whoever finds this route finds its gate.
            sessions.sdk.state(Some(&route));
            slots.insert(
                route.sandbox_id,
                Slot {
                    route: Arc::new(route),
                    sessions: Arc::clone(&sessions),
                },
            );
            sessions
        };
        shard.changed.notify_waiters();
        sessions
    }

    /// Removes a sandbox's route and ends its sessions.
    pub(crate) fn remove(&self, sandbox: &SandboxId) {
        let shard = self.shard(sandbox);
        let removed = shard
            .slots
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(sandbox);
        if let Some(slot) = removed {
            self.routes.fetch_sub(1, Ordering::AcqRel);
            METRICS.routes.dec();
            slot.sessions.end();
        }
        shard.changed.notify_waiters();
    }

    /// Replaces every route with `routes`: a sandbox left out loses its route and its sessions,
    /// one that names another run ends the old run's sessions. The table has heard a full
    /// state from then on. Answers each route's sessions.
    pub(crate) fn restate(&self, routes: Vec<Route>) -> Vec<(Arc<Route>, Arc<SandboxSessions>)> {
        let mut by_shard: Vec<Vec<Route>> = (0..ROUTE_SHARDS).map(|_| Vec::new()).collect();
        for route in routes {
            let index = self.shard_index(&route.sandbox_id);
            by_shard[index].push(route);
        }
        let mut stated = Vec::new();
        let mut total = 0;
        for (shard, routes) in self.shards.iter().zip(by_shard) {
            {
                let mut slots = shard
                    .slots
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let mut next = AHashMap::with_capacity(routes.len());
                for route in routes {
                    let sessions = match slots.remove(&route.sandbox_id) {
                        Some(slot) => {
                            slot.sessions.follow(route.run);
                            slot.sessions.hold_as(&route);
                            if route.state == Lifecycle::PausedLocalReady {
                                slot.sessions.pause();
                            }
                            slot.sessions
                        }
                        None => Arc::new(SandboxSessions::new(route.run, &self.stop)),
                    };
                    sessions.sdk.state(Some(&route));
                    let route = Arc::new(route);
                    stated.push((Arc::clone(&route), Arc::clone(&sessions)));
                    next.insert(route.sandbox_id, Slot { route, sessions });
                }
                for (_, left_out) in slots.drain() {
                    left_out.sessions.end();
                }
                total += next.len();
                *slots = next;
            }
            shard.changed.notify_waiters();
        }
        let before = self.routes.swap(total, Ordering::AcqRel);
        let gauge = |routes: usize| i64::try_from(routes).unwrap_or(i64::MAX);
        METRICS.routes.add(gauge(total) - gauge(before));
        self.full_state.store(true, Ordering::Release);
        for shard in self.shards.iter() {
            shard.changed.notify_waiters();
        }
        stated
    }

    fn shard_index(&self, sandbox: &SandboxId) -> usize {
        let id = sandbox.id();
        ((id as u64 ^ (id >> 64) as u64) % ROUTE_SHARDS as u64) as usize
    }

    /// Every route, for a snapshot of the control state.
    pub fn routes(&self) -> Vec<Arc<Route>> {
        let mut routes = Vec::with_capacity(self.len());
        for shard in self.shards.iter() {
            let slots = shard
                .slots
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            routes.extend(slots.values().map(|slot| Arc::clone(&slot.route)));
        }
        routes
    }

    /// Acknowledges each closed SDK route that is drained and whose control process does not
    /// know it yet.
    pub(crate) fn acknowledge_drained(&self, link: &ControlLink) {
        for shard in self.shards.iter() {
            let slots = shard
                .slots
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (sandbox, slot) in slots.iter() {
                slot.sessions.sdk.acknowledge(*sandbox, link);
            }
        }
    }

    /// Takes each lock that a request takes in the table, one after the other. It returns only where
    /// every one of them can be had.
    pub fn probe(&self) {
        for shard in self.shards.iter() {
            let slots = shard
                .slots
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for slot in slots.values() {
                slot.sessions.probe();
            }
        }
    }

    /// The activity of every routed sandbox that had a session since the process started:
    /// busy, or idle since a Unix time.
    pub(crate) fn activity(&self) -> Vec<(SandboxId, Result<(), i64>)> {
        let mut activity = Vec::new();
        for shard in self.shards.iter() {
            let slots = shard
                .slots
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            activity.extend(
                slots
                    .iter()
                    .filter_map(|(id, slot)| slot.sessions.activity().map(|state| (*id, state))),
            );
        }
        activity
    }
}

#[cfg(test)]
#[path = "table.test.rs"]
mod tests;

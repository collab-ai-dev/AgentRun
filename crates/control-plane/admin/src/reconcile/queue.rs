//! Which open operation is due, apart from how many passes run.
//!
//! The queue holds every open operation this process knows with the time of its next pass, which
//! follows from how the last one ended:
//!
//! | The pass ended | The next one |
//! |---|---|
//! | [`Outcome::Progress`] | At once |
//! | [`Outcome::Waiting`]: a node works on it | 1, 2, 4, then 5 s |
//! | [`Outcome::Unanswered`]: a peer did not answer, or the pass failed | 5 s doubling to 60 s, and up to a quarter more |
//! | [`Outcome::Elsewhere`]: another process holds the lease | When that lease runs out |
//! | [`Outcome::Done`] | None |
//!
//! Due operations wait in one lane for each kind. The lanes take turns, and inside a lane the
//! tenants do, so neither a thousand publications nor one tenant's thousand builds hold back a
//! fork. One lane leaves [`KEPT_FREE`] of the places to the others: its passes may all wait for
//! hosts that are gone. Operations of one tenant are ordered by a hash of the operation and the
//! process, so that two replicas start at different ends; the lease still decides.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Bound;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::Uuid;

use crate::metrics::PassKind;

/// Passes running at once in one process.
pub const PASSES_MAX: usize = 32;

/// The places that the passes of one kind leave to the other kinds.
pub const KEPT_FREE: usize = 8;

/// The waits of an operation whose node works on it; the last one repeats.
pub const WAITS: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(5),
];

/// The first wait of an operation whose peer did not answer; it doubles up to [`SILENT_MAX`].
pub const SILENT_FIRST: Duration = Duration::from_secs(5);

/// The longest wait of an operation whose peer does not answer, without its jitter.
pub const SILENT_MAX: Duration = Duration::from_secs(60);

/// How a pass ended, which says when the next one is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It moved the operation on, and the next pass can go on from there.
    Progress,
    /// A node works on it.
    Waiting,
    /// A peer did not answer, or the pass failed.
    Unanswered,
    /// Another process holds the operation's lease for about this long.
    Elsewhere(Duration),
    /// The operation ended.
    Done,
}

/// The lanes, in the order of their turns.
const LANES: [PassKind; 4] = [
    PassKind::Fork,
    PassKind::TemplatePrepare,
    PassKind::TemplatePublish,
    PassKind::ToolkitBuild,
];

fn lane_of(kind: PassKind) -> usize {
    match kind {
        PassKind::Fork => 0,
        PassKind::TemplatePrepare => 1,
        PassKind::TemplatePublish => 2,
        PassKind::ToolkitBuild => 3,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// Waits for its time.
    Waiting(Duration),
    /// Due, and in its lane.
    Due,
    /// Its pass runs.
    Running,
}

#[derive(Debug)]
struct Entry {
    kind: PassKind,
    tenant: Arc<str>,
    place: Place,
    /// Passes in a row that ended the way the last one did, for the length of the wait.
    repeats: u32,
    silent: bool,
    /// The last sweep that read it.
    seen: u64,
}

/// The due operations of one kind.
#[derive(Debug, Default)]
struct Lane {
    tenants: BTreeMap<Arc<str>, BTreeSet<(u64, Uuid)>>,
    last: Option<Arc<str>>,
    running: usize,
}

impl Lane {
    fn take(&mut self) -> Option<Uuid> {
        let after = self.last.as_ref().and_then(|last| {
            let next = (Bound::Excluded(last.clone()), Bound::Unbounded);
            self.tenants.range(next).next().map(|(t, _)| t.clone())
        });
        let tenant = after.or_else(|| self.tenants.keys().next().cloned())?;
        let due = self.tenants.get_mut(&tenant)?;
        let (_, id) = due.pop_first()?;
        if due.is_empty() {
            self.tenants.remove(&tenant);
        }
        self.last = Some(tenant);
        Some(id)
    }
}

/// The open operations that this process knows.
#[derive(Debug)]
pub struct Queue {
    hasher: ahash::RandomState,
    entries: HashMap<Uuid, Entry, ahash::RandomState>,
    waiting: BTreeSet<(Duration, u64, Uuid)>,
    lanes: [Lane; LANES.len()],
    turn: usize,
    running: usize,
    sweep: u64,
}

impl Default for Queue {
    fn default() -> Self {
        // Each process orders equal operations its own way.
        let hasher = ahash::RandomState::new();
        Queue {
            entries: HashMap::with_hasher(hasher.clone()),
            hasher,
            waiting: BTreeSet::new(),
            lanes: Default::default(),
            turn: 0,
            running: 0,
            sweep: 1,
        }
    }
}

impl Queue {
    fn order(&self, id: Uuid) -> u64 {
        self.hasher.hash_one(id)
    }

    /// Tells the queue of an open operation; one that it does not know is due at once. Answers
    /// whether it is new.
    pub fn offer(&mut self, id: Uuid, kind: PassKind, tenant: &str) -> bool {
        let sweep = self.sweep;
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.seen = sweep;
            return false;
        }
        let entry = Entry {
            kind,
            tenant: Arc::from(tenant),
            place: Place::Due,
            repeats: 0,
            silent: false,
            seen: sweep,
        };
        self.due(id, kind, &entry.tenant);
        self.entries.insert(id, entry);
        true
    }

    fn due(&mut self, id: Uuid, kind: PassKind, tenant: &Arc<str>) {
        let order = self.order(id);
        self.lanes[lane_of(kind)]
            .tenants
            .entry(tenant.clone())
            .or_default()
            .insert((order, id));
    }

    /// Ends a whole sweep of the open operations: one that it did not read, and whose pass does
    /// not run, has ended.
    pub fn swept(&mut self) {
        let sweep = self.sweep;
        self.sweep += 1;
        let gone: Vec<Uuid> = self
            .entries
            .iter()
            .filter(|(_, e)| e.seen < sweep && e.place != Place::Running)
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.forget(id);
        }
    }

    fn forget(&mut self, id: Uuid) {
        let Some(entry) = self.entries.remove(&id) else {
            return;
        };
        let order = self.order(id);
        match entry.place {
            Place::Waiting(at) => {
                self.waiting.remove(&(at, order, id));
            }
            Place::Due => {
                let lane = &mut self.lanes[lane_of(entry.kind)];
                if let Some(due) = lane.tenants.get_mut(&entry.tenant) {
                    due.remove(&(order, id));
                    if due.is_empty() {
                        lane.tenants.remove(&entry.tenant);
                    }
                }
            }
            Place::Running => {}
        }
    }

    /// Takes a place for the next due operation, where one is free; its pass runs until
    /// [`Queue::end`].
    pub fn take(&mut self, now: Duration) -> Option<(Uuid, PassKind)> {
        while let Some(&(at, order, id)) = self.waiting.first() {
            if at > now {
                break;
            }
            self.waiting.remove(&(at, order, id));
            if let Some(entry) = self.entries.get_mut(&id) {
                entry.place = Place::Due;
                let (kind, tenant) = (entry.kind, entry.tenant.clone());
                self.due(id, kind, &tenant);
            }
        }
        if self.running >= PASSES_MAX {
            return None;
        }
        for step in 0..LANES.len() {
            let at = (self.turn + step) % LANES.len();
            let lane = &mut self.lanes[at];
            if lane.running >= PASSES_MAX - KEPT_FREE {
                continue;
            }
            let Some(id) = lane.take() else {
                continue;
            };
            lane.running += 1;
            self.running += 1;
            self.turn = (at + 1) % LANES.len();
            if let Some(entry) = self.entries.get_mut(&id) {
                entry.place = Place::Running;
            }
            return Some((id, LANES[at]));
        }
        None
    }

    /// The pass of `id` ended at `now` as `outcome` says: it gives its place back, and the
    /// operation waits for its next pass, which comes no later than `by` where it names a time.
    pub fn end(&mut self, id: Uuid, outcome: Outcome, now: Duration, by: Option<Duration>) {
        let order = self.order(id);
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if entry.place != Place::Running {
            return;
        }
        self.running -= 1;
        self.lanes[lane_of(entry.kind)].running -= 1;
        let silent = outcome == Outcome::Unanswered;
        let repeated = matches!(outcome, Outcome::Waiting | Outcome::Unanswered);
        let repeats = if repeated && silent == entry.silent {
            entry.repeats
        } else {
            0
        };
        let wait = match outcome {
            Outcome::Progress => Duration::ZERO,
            Outcome::Waiting => WAITS[usize::try_from(repeats).unwrap_or(0).min(WAITS.len() - 1)],
            Outcome::Unanswered => {
                let base = SILENT_FIRST
                    .saturating_mul(1 << repeats.min(8))
                    .min(SILENT_MAX);
                // Up to a quarter more, by the operation and the attempt.
                let share = self.hasher.hash_one((id, repeats)) % 1024;
                base + base.mul_f64(share as f64 / 4096.0)
            }
            Outcome::Elsewhere(left) => left,
            Outcome::Done => {
                self.entries.remove(&id);
                return;
            }
        };
        entry.repeats = if repeated { repeats + 1 } else { 0 };
        entry.silent = silent;
        let mut at = now + wait;
        if let Some(by) = by.filter(|by| *by > now) {
            at = at.min(by);
        }
        entry.place = Place::Waiting(at);
        self.waiting.insert((at, order, id));
    }

    /// When the next operation is due, where a place is free for it.
    pub fn next_due(&self) -> Option<Duration> {
        if self.running >= PASSES_MAX {
            return None;
        }
        self.waiting.first().map(|(at, ..)| *at)
    }

    /// The operations whose pass runs.
    pub fn running(&self) -> BTreeSet<Uuid> {
        self.entries
            .iter()
            .filter(|(_, e)| e.place == Place::Running)
            .map(|(id, _)| *id)
            .collect()
    }

    /// The operations known.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no operation is known.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
#[path = "queue.test.rs"]
mod tests;

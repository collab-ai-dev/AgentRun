//! The calls of one warm round, and which goes next: every tenant with work has a lane with three
//! stages, and a stage waits for the ones before it in the same lane alone. A tenant's creates
//! wait for its own lists and kills, since stock that is ended gives back the quota a create
//! needs; no other tenant waits.
//!
//! The places are given out one by one as calls end, to the lanes in turn, starting behind the one
//! served last. A lane holds its even share of the places while another lane could use them, and
//! all of them while none can.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use agentrun_scheduling::{DeficitRoundRobin, DrrItem};

/// A stage of a lane, in the order the stages run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    List,
    Kill,
    Create,
}

const STAGES: [Stage; 3] = [Stage::List, Stage::Kill, Stage::Create];

/// Whose turn it is, over the rounds.
pub type Turns = DeficitRoundRobin<Arc<str>>;

#[derive(Debug)]
struct Lane<T> {
    queued: [VecDeque<T>; 3],
    running: [usize; 3],
}

impl<T> Lane<T> {
    fn new() -> Self {
        Lane {
            queued: [VecDeque::new(), VecDeque::new(), VecDeque::new()],
            running: [0; 3],
        }
    }

    fn running(&self) -> usize {
        self.running.iter().sum()
    }

    fn is_idle(&self) -> bool {
        self.running() == 0 && self.queued.iter().all(VecDeque::is_empty)
    }

    /// The stage that may start a call now: the first with queued calls, where none before it
    /// runs.
    fn ready(&self) -> Option<Stage> {
        for stage in STAGES {
            if !self.queued[stage as usize].is_empty() {
                return Some(stage);
            }
            if self.running[stage as usize] > 0 {
                return None;
            }
        }
        None
    }
}

/// The calls of a round that did not end.
#[derive(Debug)]
pub struct Queue<T> {
    lanes: BTreeMap<Arc<str>, Lane<T>>,
    places: usize,
    lists: usize,
    running: usize,
    running_lists: usize,
}

impl<T> Queue<T> {
    /// No call, for `places` at once, of which `lists` may be lists.
    pub fn new(places: usize, lists: usize) -> Self {
        Queue {
            lanes: BTreeMap::new(),
            places: places.max(1),
            lists: lists.max(1),
            running: 0,
            running_lists: 0,
        }
    }

    /// Adds a call of `tenant`.
    pub fn push(&mut self, tenant: &str, stage: Stage, call: T) {
        if !self.lanes.contains_key(tenant) {
            self.lanes.insert(Arc::from(tenant), Lane::new());
        }
        if let Some(lane) = self.lanes.get_mut(tenant) {
            lane.queued[stage as usize].push_back(call);
        }
    }

    /// The next call, where a place is free and a lane may use it. It runs until
    /// [`Queue::ended`].
    pub fn take(&mut self, turns: &mut Turns) -> Option<(Arc<str>, Stage, T)> {
        if self.running >= self.places {
            return None;
        }
        let share = self.places.div_ceil(self.lanes.len().max(1));
        self.take_within(turns, share)
            .or_else(|| self.take_within(turns, self.places))
    }

    fn take_within(&mut self, turns: &mut Turns, limit: usize) -> Option<(Arc<str>, Stage, T)> {
        let mut demands: BTreeMap<Arc<str>, Vec<DrrItem<Stage>>> = BTreeMap::new();
        for (tenant, lane) in &self.lanes {
            let Some(class) = lane.ready() else {
                continue;
            };
            let is_capped = class == Stage::List && self.running_lists >= self.lists;
            if !is_capped && lane.running() < limit {
                demands.insert(Arc::clone(tenant), vec![DrrItem { class, cost: 1 }]);
            }
        }
        let served = turns.share(1, &demands, &BTreeMap::new()).ok()?.pop()?;
        let lane = self.lanes.get_mut(&served.key)?;
        let stage = lane.ready()?;
        let call = lane.queued[stage as usize].pop_front()?;
        lane.running[stage as usize] += 1;
        self.running += 1;
        self.running_lists += usize::from(stage == Stage::List);
        Some((served.key, stage, call))
    }

    /// A call of `tenant` ended: its place is free. What its answer adds or drops is told before.
    pub fn ended(&mut self, tenant: &str, stage: Stage) {
        self.running -= 1;
        self.running_lists -= usize::from(stage == Stage::List);
        if let Some(lane) = self.lanes.get_mut(tenant) {
            lane.running[stage as usize] -= 1;
            if lane.is_idle() {
                self.lanes.remove(tenant);
            }
        }
    }

    /// Drops the queued calls of `tenant` in `stage` that `drops` names.
    pub fn drop_queued(&mut self, tenant: &str, stage: Stage, drops: impl Fn(&T) -> bool) {
        if let Some(lane) = self.lanes.get_mut(tenant) {
            lane.queued[stage as usize].retain(|call| !drops(call));
        }
    }
}

#[cfg(test)]
#[path = "queue.test.rs"]
mod tests;

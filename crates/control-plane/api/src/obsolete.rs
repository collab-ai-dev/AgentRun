//! Runs that their sandboxes have left.
//!
//! A node that was cut off comes back with what it ran before. Meanwhile a sandbox of it may have
//! been restored elsewhere, or been ended. Two copies of a sandbox must not both live, and to end
//! the wrong one destroys its user's work, so a run is ended only by proof: what its anchor says,
//! read after its node showed it ([`agentrun_cp_rules::runs::judge`]). Such a proof stands for
//! good, because an anchor's tenancy never falls. The node has the last word: it is told the exact
//! incarnation, tenancy and execution, and ends that run or none.
//!
//! The fact plane finds the runs in the rosters it reads. Here they wait for their nodes, a few
//! calls at a time and fewer to one node, so that a node that hangs holds up no other. Nothing is
//! kept for a node that fails its call: after a pause its roster is read again, and shows what it
//! still runs. Several replicas may do the same work. The call can be repeated, and so no replica
//! has to be the one that does it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_rules::runs::Superseded;
use agentrun_identity::{NodeId, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::metrics::{ObsoleteEnd, REPLICA_METRICS};
use crate::nodes::{NodeClient, NodeEntry, NodeTable};
use crate::restores::discard_run;

/// The runs that wait for their nodes at most.
const WAITING_MAX: usize = 4_096;

/// The calls under way at a time, and those to one node.
const AT_ONCE: usize = 8;
const AT_ONE_NODE: usize = 2;

/// The first and the longest pause after a node failed a call.
const PAUSES: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(60));

/// A run that its sandbox has left.
#[derive(Clone, Debug)]
pub(crate) struct ObsoleteRun {
    pub node: Arc<NodeEntry>,
    pub sandbox: SandboxId,
    pub tenancy: u64,
    pub execution: Uuid,
    pub why: Superseded,
}

impl ObsoleteRun {
    fn key(&self) -> (NodeId, SandboxId) {
        (self.node.node_id.clone(), self.sandbox)
    }
}

/// A node that failed a call, or whose runs found no room here.
#[derive(Clone, Copy, Debug)]
struct Dirty {
    /// When its roster is read again. It stays in the past once it was, so that a node which
    /// fails the next call too waits longer.
    due: Instant,
    pause: Duration,
    read: bool,
}

#[derive(Debug, Default)]
struct Held {
    queue: VecDeque<ObsoleteRun>,
    /// The tenancy of each run in the queue or under way, the newest where there are two.
    known: AHashMap<(NodeId, SandboxId), u64>,
    under_way: AHashMap<NodeId, usize>,
    dirty: AHashMap<NodeId, Dirty>,
}

impl Held {
    fn mark(&mut self, node: &NodeId, now: Instant) {
        // One that has not failed for a while starts over.
        (self.dirty).retain(|_, dirty| !dirty.read || now < dirty.due + 2 * PAUSES.1);
        let pause = match self.dirty.get(node) {
            Some(dirty) if !dirty.read => return,
            Some(dirty) => (dirty.pause * 2).min(PAUSES.1),
            None => PAUSES.0,
        };
        let dirty = Dirty {
            due: now + pause,
            pause,
            read: false,
        };
        self.dirty.insert(node.clone(), dirty);
    }

    /// Whether `run` is one that nobody knows of: a node may have had the sandbox back, and lost it
    /// again, before its older run was ended.
    fn admits(&self, run: &ObsoleteRun) -> bool {
        (self.known.get(&run.key())).is_none_or(|tenancy| *tenancy < run.tenancy)
    }

    /// Queues `run`, in the place of an older one of its sandbox that still waits.
    fn push(&mut self, run: ObsoleteRun) {
        let key = run.key();
        let older = (self.known.insert(key.clone(), run.tenancy))
            .and_then(|_| self.queue.iter_mut().find(|waits| waits.key() == key));
        match older {
            Some(waits) => *waits = run,
            None => self.queue.push_back(run),
        }
    }

    /// The next run whose node has room for a call.
    fn next(&mut self) -> Option<ObsoleteRun> {
        let has_room = |run: &ObsoleteRun| {
            (self.under_way.get(&run.node.node_id)).is_none_or(|calls| *calls < AT_ONE_NODE)
        };
        let at = self.queue.iter().position(has_room)?;
        let run = self.queue.remove(at)?;
        *self.under_way.entry(run.node.node_id.clone()).or_default() += 1;
        Some(run)
    }
}

/// The obsolete runs one replica knows of.
#[derive(Debug)]
pub(crate) struct ObsoleteRuns {
    client: Arc<NodeClient>,
    table: Arc<NodeTable>,
    held: Mutex<Held>,
    offered: Notify,
}

impl ObsoleteRuns {
    pub fn new(client: Arc<NodeClient>, table: Arc<NodeTable>) -> Self {
        ObsoleteRuns {
            client,
            table,
            held: Mutex::default(),
            offered: Notify::new(),
        }
    }

    /// Has the node of `run` end it. Where too many wait, the node's roster is read again later.
    pub fn offer(&self, run: ObsoleteRun) {
        let mut held = self.held.lock();
        if held.queue.len() >= WAITING_MAX {
            held.mark(&run.node.node_id, Instant::now());
        } else if held.admits(&run) {
            tracing::warn!(
                sandbox = %run.sandbox, node = %run.node.node_id, tenancy = run.tenancy, why = ?run.why,
                "a node holds a run that its sandbox has left"
            );
            held.push(run);
        }
        note(&held);
        drop(held);
        self.offered.notify_one();
    }

    /// Ends what is offered, until dropped. `read_again` is told each node whose roster may show
    /// runs that were not ended.
    pub async fn end_them(&self, read_again: impl Fn(NodeId)) {
        // What a task before this one had under way ended with it.
        {
            let mut held = self.held.lock();
            held.under_way.clear();
            held.known = (held.queue.iter())
                .map(|run| (run.key(), run.tenancy))
                .collect();
        }
        let mut calls = JoinSet::new();
        loop {
            while calls.len() < AT_ONCE {
                let Some(run) = self.held.lock().next() else {
                    break;
                };
                let client = Arc::clone(&self.client);
                let is_there = self
                    .table
                    .view()
                    .incarnation(run.node.node_id.as_str(), &run.node.instance)
                    .is_some();
                calls.spawn(async move {
                    // The runs of an incarnation that is gone went with its host.
                    let ended = if is_there {
                        end(&client, &run).await
                    } else {
                        ObsoleteEnd::AlreadyEnded
                    };
                    (run, ended)
                });
            }
            let due = {
                let held = self.held.lock();
                let waiting = held.dirty.values().filter(|dirty| !dirty.read);
                waiting.map(|dirty| dirty.due).min()
            };
            tokio::select! {
                Some(done) = calls.join_next(), if !calls.is_empty() => match done {
                    Ok((run, ended)) => self.ended(&run, ended),
                    Err(error) => tracing::error!(%error, "the end of an obsolete run failed"),
                },
                () = self.offered.notified(), if calls.len() < AT_ONCE => {}
                () = at(due) => {
                    for node in self.due() {
                        read_again(node);
                    }
                }
            }
        }
    }

    fn ended(&self, run: &ObsoleteRun, ended: ObsoleteEnd) {
        REPLICA_METRICS.obsolete_runs_total.with(ended).inc();
        let mut held = self.held.lock();
        // A newer run of the sandbox may have come to wait while this one was ended.
        if held.known.get(&run.key()) == Some(&run.tenancy) {
            held.known.remove(&run.key());
        }
        let node = &run.node.node_id;
        if let Some(calls) = held.under_way.get_mut(node) {
            *calls = calls.saturating_sub(1);
            if *calls == 0 {
                held.under_way.remove(node);
            }
        }
        match ended {
            ObsoleteEnd::Failed => {
                held.mark(node, Instant::now());
                // The others of the node would fail as well, each after a whole deadline.
                let (theirs, rest) = std::mem::take(&mut held.queue)
                    .into_iter()
                    .partition(|waits| waits.node.node_id == *node);
                held.queue = rest;
                let theirs: VecDeque<ObsoleteRun> = theirs;
                for waits in theirs {
                    held.known.remove(&waits.key());
                }
            }
            _ => {
                // It answers again. What waits for its roster to be read goes on waiting.
                if held.dirty.get(node).is_some_and(|dirty| dirty.read) {
                    held.dirty.remove(node);
                }
            }
        }
        note(&held);
    }

    /// The nodes whose pause is over.
    fn due(&self) -> Vec<NodeId> {
        let now = Instant::now();
        let mut held = self.held.lock();
        let due = held
            .dirty
            .iter_mut()
            .filter(|(_, dirty)| !dirty.read && dirty.due <= now);
        due.map(|(node, dirty)| {
            dirty.read = true;
            node.clone()
        })
        .collect()
    }
}

async fn at(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due).await,
        None => std::future::pending().await,
    }
}

fn note(held: &Held) {
    let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    REPLICA_METRICS.obsolete_runs.set(count(held.known.len()));
}

async fn end(client: &NodeClient, run: &ObsoleteRun) -> ObsoleteEnd {
    let tenancy = run.tenancy.to_string();
    let answer = discard_run(client, &run.node, run.sandbox, &tenancy, run.execution).await;
    match answer {
        Ok(internal::NodeDiscardRunOutcome::Discarded) => ObsoleteEnd::Discarded,
        Ok(internal::NodeDiscardRunOutcome::AlreadyEnded) => ObsoleteEnd::AlreadyEnded,
        // Its present roster tells what it holds instead.
        Ok(internal::NodeDiscardRunOutcome::Stale) => ObsoleteEnd::Stale,
        Err(error) => {
            tracing::debug!(sandbox = %run.sandbox, node = %run.node.node_id, %error, "an obsolete run was not ended");
            ObsoleteEnd::Failed
        }
    }
}

#[cfg(test)]
#[path = "obsolete.test.rs"]
mod tests;

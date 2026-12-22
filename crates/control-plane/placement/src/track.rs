//! What the engine waits for, filed by what ends the wait: the report that settles a charge, the
//! node an attempt is open at, the question, cancel or deadline that comes due, and the time an
//! ended operation is forgotten. A round reads the front of each file, so its cost follows what
//! is due and never how many operations the engine holds.
//!
//! An attempt's entries are a function of the attempt ([`Filed`]): [`Track::refile`] is the only
//! writer of them, and moves each entry from what the attempt was to what it is.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_identity::OperationId;
use agentrun_scheduling::{NodeKey, UnixMs};
use ahash::AHashMap;

/// Where one attempt stands in the files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Filed {
    /// The engine still waits for its end.
    pub open: bool,
    /// Its cancel went unanswered for as long as the node could act on it: the node is told once
    /// more when it attaches.
    pub lapsed: bool,
    /// When its node is asked about it.
    pub question: Option<UnixMs>,
    /// When its cancel is sent.
    pub cancel: Option<UnixMs>,
    /// When the engine gives up on its end.
    pub end: Option<UnixMs>,
}

type Due = BTreeSet<(UnixMs, OperationId, NodeKey)>;
type ByNode = BTreeMap<NodeKey, BTreeSet<OperationId>>;

/// The files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Track {
    commits: AHashMap<OperationId, (NodeKey, u64)>,
    commits_by_node: BTreeMap<NodeKey, BTreeSet<(u64, OperationId)>>,
    open: ByNode,
    cancelling: ByNode,
    lapsed: ByNode,
    questions: Due,
    cancels: Due,
    ends: Due,
    /// When the engine ends each operation whose caller has no answer.
    deadlines: BTreeSet<(UnixMs, OperationId)>,
    forget: BTreeSet<(UnixMs, OperationId)>,
}

fn move_node(file: &mut ByNode, operation: OperationId, node: &NodeKey, was: bool, is: bool) {
    match (was, is) {
        (false, true) => {
            file.entry(node.clone()).or_default().insert(operation);
        }
        (true, false) => {
            if let Some(operations) = file.get_mut(node) {
                operations.remove(&operation);
                if operations.is_empty() {
                    file.remove(node);
                }
            }
        }
        _ => {}
    }
}

fn move_due(
    file: &mut Due,
    operation: OperationId,
    node: &NodeKey,
    was: Option<UnixMs>,
    is: Option<UnixMs>,
) {
    if was == is {
        return;
    }
    if let Some(was) = was {
        file.remove(&(was, operation, node.clone()));
    }
    if let Some(is) = is {
        file.insert((is, operation, node.clone()));
    }
}

/// The first entry of `file` due at `now`.
fn first_due(file: &Due, now: UnixMs) -> Option<(OperationId, NodeKey)> {
    file.first()
        .filter(|(due, _, _)| *due <= now)
        .map(|(_, operation, node)| (*operation, node.clone()))
}

fn at_node(file: &ByNode, node: &NodeKey) -> Vec<OperationId> {
    file.get(node)
        .map(|operations| operations.iter().copied().collect())
        .unwrap_or_default()
}

impl Track {
    /// Moves an attempt of `operation` at `node` from where it stood to where it stands.
    pub fn refile(&mut self, operation: OperationId, node: &NodeKey, was: &Filed, is: &Filed) {
        if was == is {
            return;
        }
        move_node(&mut self.open, operation, node, was.open, is.open);
        move_node(
            &mut self.cancelling,
            operation,
            node,
            was.cancel.is_some(),
            is.cancel.is_some(),
        );
        move_node(&mut self.lapsed, operation, node, was.lapsed, is.lapsed);
        move_due(
            &mut self.questions,
            operation,
            node,
            was.question,
            is.question,
        );
        move_due(&mut self.cancels, operation, node, was.cancel, is.cancel);
        move_due(&mut self.ends, operation, node, was.end, is.end);
    }

    /// The charge of `operation` ends when `node` reports capacity revision `revision`.
    pub fn commit(&mut self, operation: OperationId, node: &NodeKey, revision: u64) {
        self.uncommit(operation);
        self.commits.insert(operation, (node.clone(), revision));
        self.commits_by_node
            .entry(node.clone())
            .or_default()
            .insert((revision, operation));
    }

    /// The charge of `operation` waits for no report.
    pub fn uncommit(&mut self, operation: OperationId) {
        let Some((node, revision)) = self.commits.remove(&operation) else {
            return;
        };
        if let Some(waiting) = self.commits_by_node.get_mut(&node) {
            waiting.remove(&(revision, operation));
            if waiting.is_empty() {
                self.commits_by_node.remove(&node);
            }
        }
    }

    /// Takes the operations whose charge a report of `node` at `revision` ends.
    pub fn take_reached(&mut self, node: &NodeKey, revision: u64) -> Vec<OperationId> {
        let Some(waiting) = self.commits_by_node.get(node) else {
            return Vec::new();
        };
        let reached: Vec<OperationId> = waiting
            .iter()
            .take_while(|(at, _)| *at <= revision)
            .map(|(_, operation)| *operation)
            .collect();
        for operation in &reached {
            self.uncommit(*operation);
        }
        reached
    }

    /// Takes every operation whose charge waits for a report of `node`.
    pub fn take_commits(&mut self, node: &NodeKey) -> Vec<OperationId> {
        self.take_reached(node, u64::MAX)
    }

    /// The nodes an attempt is open at.
    pub fn open_nodes(&self) -> impl Iterator<Item = &NodeKey> {
        self.open.keys()
    }

    /// The operations with an attempt open at `node`.
    pub fn open_at(&self, node: &NodeKey) -> Vec<OperationId> {
        at_node(&self.open, node)
    }

    /// The operations with a cancel out at `node`.
    pub fn cancelling_at(&self, node: &NodeKey) -> Vec<OperationId> {
        at_node(&self.cancelling, node)
    }

    /// The operations whose cancel at `node` lapsed.
    pub fn lapsed_at(&self, node: &NodeKey) -> Vec<OperationId> {
        at_node(&self.lapsed, node)
    }

    /// Every node something is filed for.
    pub fn nodes(&self) -> BTreeSet<NodeKey> {
        self.open
            .keys()
            .chain(self.cancelling.keys())
            .chain(self.lapsed.keys())
            .chain(self.commits_by_node.keys())
            .cloned()
            .collect()
    }

    /// The nodes with a lapsed cancel.
    pub fn lapsed_nodes(&self) -> impl Iterator<Item = &NodeKey> {
        self.lapsed.keys()
    }

    /// The attempt whose question is due first at `now`.
    pub fn question_due(&self, now: UnixMs) -> Option<(OperationId, NodeKey)> {
        first_due(&self.questions, now)
    }

    /// The attempt whose cancel is due first at `now`.
    pub fn cancel_due(&self, now: UnixMs) -> Option<(OperationId, NodeKey)> {
        first_due(&self.cancels, now)
    }

    /// The attempt the engine gives up on first at `now`.
    pub fn end_due(&self, now: UnixMs) -> Option<(OperationId, NodeKey)> {
        first_due(&self.ends, now)
    }

    /// `operation` ends at `at`, whatever its caller does.
    pub fn expire_at(&mut self, operation: OperationId, at: UnixMs) {
        self.deadlines.insert((at, operation));
    }

    /// The caller of `operation`, which was to end at `at`, has its answer.
    pub fn answered(&mut self, operation: OperationId, at: UnixMs) {
        self.deadlines.remove(&(at, operation));
    }

    /// Takes the operation whose time ended first at `now`.
    pub fn take_expired(&mut self, now: UnixMs) -> Option<OperationId> {
        if self.deadlines.first().is_none_or(|(at, _)| *at > now) {
            return None;
        }
        self.deadlines.pop_first().map(|(_, operation)| operation)
    }

    /// Forgets `operation` once `at` is reached.
    pub fn forget_at(&mut self, operation: OperationId, at: UnixMs) {
        self.forget.insert((at, operation));
    }

    /// How many operations wait to be forgotten.
    pub fn ended(&self) -> usize {
        self.forget.len()
    }

    /// Takes the operation to forget first at `now`.
    pub fn take_forgettable(&mut self, now: UnixMs) -> Option<OperationId> {
        if self.forget.first().is_none_or(|(at, _)| *at > now) {
            return None;
        }
        self.forget.pop_first().map(|(_, operation)| operation)
    }

    /// The charges that wait for a report, for the comparison with the operations.
    #[cfg(test)]
    pub fn commits(&self) -> impl Iterator<Item = (&OperationId, &(NodeKey, u64))> {
        self.commits.iter()
    }

    /// The same files without the operations to forget.
    #[cfg(test)]
    pub fn attempts_only(&self) -> Track {
        Track {
            commits: AHashMap::new(),
            commits_by_node: BTreeMap::new(),
            deadlines: BTreeSet::new(),
            forget: BTreeSet::new(),
            ..self.clone()
        }
    }
}

#[cfg(test)]
#[path = "track.test.rs"]
mod tests;

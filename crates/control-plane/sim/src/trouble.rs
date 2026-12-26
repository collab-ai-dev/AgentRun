//! What a node that fails every create costs its cell: how many creates it is still sent, what
//! became of the creates that arrived meanwhile, and how long after its trouble it serves again.

use std::collections::BTreeMap;

use agentrun_scheduling::UnixMs;
use serde::Serialize;

use crate::client::ClientOutcome;

/// The creates of a run that met a failing node.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Trouble {
    /// Creates a node was sent while it failed.
    pub attempts: u64,
    /// The answers of the creates that arrived while a node failed.
    pub outcomes: BTreeMap<String, u64>,
    /// The longest from the end of a node's failure to the next create it admitted, in
    /// milliseconds; none where none was.
    pub recovered_after_ms: Option<u64>,
    /// The longest from the end of a failure to the answer of a create that arrived during it.
    pub answered_after_ms: u64,
    /// Each failure's begin and end.
    #[serde(skip)]
    windows: Vec<(usize, UnixMs, Option<UnixMs>)>,
    /// When the nodes that have admitted nothing since their failure ended it.
    #[serde(skip)]
    healed: BTreeMap<usize, UnixMs>,
}

impl Trouble {
    /// `node` fails every create from now.
    pub(crate) fn begin(&mut self, node: usize, now: UnixMs) {
        self.healed.remove(&node);
        self.windows.push((node, now, None));
    }

    /// `node` serves again.
    pub(crate) fn end(&mut self, node: usize, now: UnixMs) {
        for window in self.windows.iter_mut().rev() {
            if window.0 == node && window.2.is_none() {
                window.2 = Some(now);
                self.healed.insert(node, now);
                return;
            }
        }
    }

    /// `node` admitted a create.
    pub(crate) fn admitted(&mut self, node: usize, now: UnixMs) {
        if let Some(end) = self.healed.remove(&node) {
            let after = now.since(end);
            self.recovered_after_ms = Some(self.recovered_after_ms.map_or(after, |n| n.max(after)));
        }
    }

    /// A create that arrived at `arrival` is answered `outcome`.
    pub(crate) fn answered(&mut self, outcome: &ClientOutcome, arrival: UnixMs, now: UnixMs) {
        let window = self
            .windows
            .iter()
            .find(|(_, begin, end)| *begin <= arrival && end.is_none_or(|end| arrival < end));
        let Some((_, _, end)) = window else {
            return;
        };
        *self.outcomes.entry(outcome.name()).or_default() += 1;
        if let Some(end) = end {
            self.answered_after_ms = self.answered_after_ms.max(now.since(*end));
        }
    }
}

#[cfg(test)]
#[path = "trouble.test.rs"]
mod tests;

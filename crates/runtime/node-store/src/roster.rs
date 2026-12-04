//! The roster sequence of committed rows, and the observers of every committed change.
//!
//! A shard's writer mints a row's sequence inside its transaction from the node's one sequence
//! source. A stamp stays invisible until its change is published after the commit, and the
//! roster's cursor is the highest sequence at or below which every minted stamp is published:
//! a stamp minted and not yet published holds the cursor back, whatever order the shards commit
//! in.

use std::collections::BTreeSet;
use std::sync::Arc;

use agentrun_identity::{RosterSequence, RosterSequencer, SandboxId};
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{Result, SequenceSnafu};
use crate::record::SandboxEntry;

/// A committed change of one sandbox row.
#[derive(Clone, Debug)]
pub struct RowChange {
    /// The shard that holds the row.
    pub shard: usize,
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The row before the change, as the store held it; `None` for a new row or an ended one.
    pub before: Option<Arc<SandboxEntry>>,
    /// The row after the change; `None` when the row was removed.
    pub after: Option<Arc<SandboxEntry>>,
}

/// An observer of every committed change, in commit order, called under the writer that wrote
/// it. It takes no lock of the store and runs no statement.
pub trait RowObserver: Send + Sync {
    /// One committed change.
    fn committed(&self, change: &RowChange);
}

/// A minted stamp, and the floor the transaction must store with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Minted {
    pub(crate) seq: RosterSequence,
    pub(crate) floor: Option<RosterSequence>,
}

#[derive(Debug)]
struct RosterState {
    sequencer: RosterSequencer,
    durable_floor: u64,
    wanted_floor: u64,
    in_flight: BTreeSet<u64>,
    highest: u64,
}

/// The node's one sequence source and the cursor of published stamps.
#[derive(Debug)]
pub(crate) struct Roster {
    state: Mutex<RosterState>,
}

impl Roster {
    /// Resumes at the stored floor; `published` is the highest stamp a row already holds.
    pub(crate) fn resume(floor: RosterSequence, published: RosterSequence) -> Self {
        Roster {
            state: Mutex::new(RosterState {
                sequencer: RosterSequencer::resume(floor),
                durable_floor: floor.0,
                wanted_floor: floor.0,
                in_flight: BTreeSet::new(),
                highest: published.0,
            }),
        }
    }

    /// Resumes again at a floor and a published stamp read at open.
    pub(crate) fn reset(&self, floor: RosterSequence, published: RosterSequence) {
        *self.state.lock() = RosterState {
            sequencer: RosterSequencer::resume(floor),
            durable_floor: floor.0,
            wanted_floor: floor.0,
            in_flight: BTreeSet::new(),
            highest: published.0,
        };
    }

    /// Mints a stamp at `now_ms`. Where the floor it needs is not stored yet, the minting
    /// transaction stores it.
    pub(crate) fn mint(&self, now_ms: u64) -> Result<Minted> {
        let mut state = self.state.lock();
        let (seq, new_floor) = state.sequencer.next(now_ms).context(SequenceSnafu)?;
        if let Some(floor) = new_floor {
            state.wanted_floor = state.wanted_floor.max(floor.0);
        }
        state.in_flight.insert(seq.0);
        state.highest = state.highest.max(seq.0);
        let floor = (state.wanted_floor > state.durable_floor)
            .then_some(RosterSequence(state.wanted_floor));
        Ok(Minted { seq, floor })
    }

    /// A floor landed with its transaction.
    pub(crate) fn floor_landed(&self, floor: RosterSequence) {
        let mut state = self.state.lock();
        state.durable_floor = state.durable_floor.max(floor.0);
    }

    /// Stamps that were published after their commit, or abandoned with their transaction: they
    /// no longer hold the cursor back.
    pub(crate) fn settle(&self, stamps: &[RosterSequence]) {
        if stamps.is_empty() {
            return;
        }
        let mut state = self.state.lock();
        for stamp in stamps {
            state.in_flight.remove(&stamp.0);
        }
    }

    /// The cursor: every minted stamp at or below it is published.
    pub(crate) fn cursor(&self) -> RosterSequence {
        let state = self.state.lock();
        match state.in_flight.first() {
            Some(first) => RosterSequence(first.saturating_sub(1)),
            None => RosterSequence(state.highest),
        }
    }

    /// The floor stored durably.
    #[cfg(test)]
    pub(crate) fn durable_floor(&self) -> RosterSequence {
        RosterSequence(self.state.lock().durable_floor)
    }
}

/// The observers of committed changes.
#[derive(Default)]
pub(crate) struct Observers {
    list: std::sync::RwLock<Vec<Arc<dyn RowObserver>>>,
}

impl std::fmt::Debug for Observers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Observers").finish_non_exhaustive()
    }
}

impl Observers {
    pub(crate) fn add(&self, observer: Arc<dyn RowObserver>) {
        self.list
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(observer);
    }

    pub(crate) fn notify(&self, changes: &[RowChange]) {
        if changes.is_empty() {
            return;
        }
        let list = self
            .list
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for change in changes {
            for observer in list.iter() {
                observer.committed(change);
            }
        }
    }
}

#[cfg(test)]
#[path = "roster.test.rs"]
mod tests;

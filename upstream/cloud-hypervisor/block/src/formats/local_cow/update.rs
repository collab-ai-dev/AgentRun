// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A drive update every engine of the drive joins: seal the writer where it
//! is, or seal it if it changed since its seal and serve a child delta made
//! over it.
//!
//! The VMM thread puts the change in a slot the drive's queues share and
//! wakes their parked workers. Each queue's engine joins it on its own
//! thread, and a queue that holds a request refuses it. The drive's own
//! engine, on the VMM thread, joins last: it completes the count and applies
//! the change, so a switch opens its child on the VMM thread. The others
//! leave the change at their next wake. The VMM thread waits a bounded time
//! for the queues to join, then withdraws the change.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use agentrun_cow::{CowEngine, DriveUpdate, UpdateOutcome};
use log::{info, warn};

/// How long the VMM thread waits for the queues to join an update.
pub const JOIN_BOUND: Duration = Duration::from_secs(10);

/// A change of a drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriveChange {
    /// Seal the writer where it is.
    Seal,
    /// Move the drive to the child delta at this path, made over the writer;
    /// the writer is sealed first if it changed since its seal.
    Switch(PathBuf),
}

impl DriveChange {
    fn update(&self) -> DriveUpdate {
        match self {
            DriveChange::Seal => DriveUpdate::Seal,
            DriveChange::Switch(child) => DriveUpdate::Switch {
                child: child.clone(),
            },
        }
    }
}

/// What the slot holds.
#[derive(Default)]
struct SlotState {
    /// The number of the last change posted.
    seq: u64,
    /// The change posted and not yet over.
    posted: Option<DriveUpdate>,
    /// The queues that joined the posted change.
    joined: usize,
    /// A queue's engine applied the posted change.
    applied: bool,
    /// Why a queue refused the posted change.
    refused: Option<String>,
    /// The queues joined to a change, posted or over, that have not left it.
    in_update: usize,
}

/// The slot of a drive's updates, shared by its queues.
#[derive(Default)]
pub(crate) struct UpdateSlot {
    state: Mutex<SlotState>,
    changed: Condvar,
}

/// The change a queue joined.
#[derive(Default)]
pub(crate) struct Membership {
    /// The change this queue joined and has not left.
    joined: Option<u64>,
    /// The last change this queue answered.
    seen: u64,
}

impl UpdateSlot {
    fn state(&self) -> MutexGuard<'_, SlotState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until `done` holds or `deadline` passes; answers whether it holds.
    fn wait_until<'a>(
        &'a self,
        mut state: MutexGuard<'a, SlotState>,
        deadline: Instant,
        done: impl Fn(&SlotState) -> bool,
    ) -> (MutexGuard<'a, SlotState>, bool) {
        loop {
            if done(&state) {
                return (state, true);
            }
            let now = Instant::now();
            if now >= deadline {
                return (state, false);
            }
            state = self
                .changed
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// A queue's part, each time its worker wakes while parked: it leaves a
    /// change that is over, and joins a change posted since it last looked,
    /// or refuses it when it holds `held` requests.
    pub(crate) fn serve(&self, engine: &mut CowEngine, member: &mut Membership, held: usize) {
        let mut state = self.state();
        let mut changed = false;
        if let Some(seq) = member.joined
            && (state.posted.is_none() || state.seq != seq)
        {
            engine.leave();
            member.joined = None;
            state.in_update = state.in_update.saturating_sub(1);
            changed = true;
        }
        if let Some(update) = state.posted.clone()
            && member.seen != state.seq
        {
            member.seen = state.seq;
            changed = true;
            if held > 0 {
                state
                    .refused
                    .get_or_insert_with(|| format!("a queue holds {held} requests"));
            } else {
                match engine.join(&update) {
                    Ok(outcome) => {
                        member.joined = Some(state.seq);
                        state.joined += 1;
                        state.in_update += 1;
                        state.applied |= outcome == UpdateOutcome::Applied;
                    }
                    Err(e) => {
                        state.refused.get_or_insert_with(|| e.to_string());
                    }
                }
            }
        }
        drop(state);
        if changed {
            self.changed.notify_all();
        }
    }

    /// Leaves the change a queue joined, before the queue runs a request.
    pub(crate) fn leave(&self, engine: &mut CowEngine, member: &mut Membership) {
        if member.joined.take().is_some() {
            engine.leave();
            let mut state = self.state();
            state.in_update = state.in_update.saturating_sub(1);
            drop(state);
            self.changed.notify_all();
        }
    }

    /// Applies `change` with every queue's engine joined, `anchor` (the
    /// drive's own engine) last. `wake` wakes the parked workers.
    pub(crate) fn apply(
        &self,
        anchor: &mut CowEngine,
        change: &DriveChange,
        wake: &dyn Fn(),
        bound: Duration,
    ) -> Result<(), String> {
        let deadline = Instant::now() + bound;
        let update = change.update();
        // The engines of the queues, the drive's own aside.
        let queues = usize::try_from(anchor.engines().saturating_sub(1)).unwrap_or(usize::MAX);

        let state = self.state();
        let state = if state.in_update > 0 {
            drop(state);
            wake();
            let (state, left) = self.wait_until(self.state(), deadline, |s| s.in_update == 0);
            if !left {
                return Err("a queue has not left the last update".to_string());
            }
            state
        } else {
            state
        };
        let mut state = state;
        state.seq += 1;
        state.posted = Some(update.clone());
        state.joined = 0;
        state.applied = false;
        state.refused = None;
        drop(state);
        wake();

        let (mut state, joined) = self.wait_until(self.state(), deadline, |s| {
            s.refused.is_some() || s.applied || s.joined >= queues
        });
        let result = if let Some(why) = state.refused.take() {
            Err(format!("a queue refused the update: {why}"))
        } else if !joined {
            Err(format!(
                "{} of {queues} queues joined the update within {bound:?}",
                state.joined
            ))
        } else if state.applied {
            Ok(())
        } else {
            match anchor.join(&update) {
                Ok(UpdateOutcome::Applied) => Ok(()),
                Ok(UpdateOutcome::Joined) => {
                    Err("an engine the drive does not know has not joined".to_string())
                }
                Err(e) => Err(e.to_string()),
            }
        };
        anchor.leave();
        // Over or withdrawn, the change ends: the queues leave it at their
        // next wake.
        state.posted = None;
        drop(state);
        wake();
        let (state, left) = self.wait_until(self.state(), deadline, |s| s.in_update == 0);
        drop(state);
        if !left {
            warn!("Local COW: a queue has not left the update yet");
        }
        if result.is_ok() {
            info!("Local COW: applied {change:?}");
        }
        result
    }
}

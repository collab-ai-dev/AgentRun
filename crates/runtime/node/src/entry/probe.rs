//! The agent probe: each running guest's agent is asked for the opening exchange of a
//! connection, each ask bounded, with no lock held. An agent that misses the configured count of
//! checks in a row is reported unresponsive: a warning, a gauge and the time in the sandbox's
//! record. An answer clears the report. Nothing ends the sandbox for it.
//!
//! The questions are spread over the period: a tick asks the share of the guests that it owes,
//! the longest unasked first, so that a full node wakes a few guests each second and never all
//! at once. A guest that does not answer keeps one place among those asked until its bound, and
//! no other guest waits for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::metrics::{CheckOutcome, METRICS};
use crate::subsystems::GuestTarget;

/// Agents asked at once.
pub(crate) const PROBE_CONCURRENCY: usize = 16;

/// The share of a population that each tick of a probe owes, so that every member is asked once
/// in a period: a part of a question is carried to the next tick.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pace {
    /// Questions owed, each counted as the milliseconds of a period.
    owed: u128,
}

impl Pace {
    /// The questions owed once `tick` went by for `population` members, each asked once in
    /// `period`. What a slow round left is owed still, up to one question for each member.
    pub(crate) fn due(&mut self, population: usize, tick: Duration, period: Duration) -> usize {
        let period = period.as_millis().max(1);
        let population = population as u128;
        self.owed = (self.owed + population * tick.as_millis()).min(population * period);
        usize::try_from(self.owed / period).unwrap_or(usize::MAX)
    }

    /// `count` questions were asked, or had nobody left to go to.
    pub(crate) fn asked(&mut self, count: usize, period: Duration) {
        self.owed = self
            .owed
            .saturating_sub(count as u128 * period.as_millis().max(1));
    }
}

/// A place among the agents asked at once, held until the agent answered or its bound passed.
#[derive(Debug)]
struct Asking(Arc<AtomicUsize>);

impl Asking {
    fn enter(asked: &Arc<AtomicUsize>) -> Option<Asking> {
        asked
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                (held < PROBE_CONCURRENCY).then_some(held + 1)
            })
            .ok()
            .map(|_| Asking(Arc::clone(asked)))
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The guests that a probe of the running guests asks in turn.
    pub(crate) fn probed_guests(&self) -> usize {
        self.core.live.len()
    }

    /// Asks the agents of at most `most` running guests, the longest unasked first, and answers
    /// how many were asked. Their answers are recorded as they come.
    pub(crate) fn probe_agents(&self, most: usize) -> usize {
        let core = &self.core;
        let bound = core.settings.agent_probe_check_bound;
        let mut asked = 0;
        for target in self.agents_to_ask(most) {
            let Some(place) = Asking::enter(&core.agents_asked) else {
                break;
            };
            {
                let mut probes = core.probes.lock();
                let state = probes.entry(target.sandbox_id).or_default();
                state.asked_at = Some(Instant::now());
                state.asking = true;
            }
            asked += 1;
            let of_core = Arc::clone(core);
            let of_target = target.clone();
            let done = Box::new(move |answered| {
                note_agent(&of_core, &of_target, answered);
                drop(place);
            });
            Arc::clone(&core.guest).probe_then(target, bound, done);
        }
        self.note_unresponsive();
        asked
    }

    /// The running guests to ask next, the longest unasked first, at most `most`. One that a
    /// start, a pause or a capture holds is left for a later round: its guest may stand still.
    fn agents_to_ask(&self, most: usize) -> Vec<GuestTarget> {
        let core = &self.core;
        let mut live = core.live.sandboxes();
        {
            let probes = core.probes.lock();
            live.retain(|(sandbox, _, _)| !probes.get(sandbox).is_some_and(|state| state.asking));
            // None, which was never asked, comes first.
            live.sort_by_cached_key(|(sandbox, _, _)| {
                (
                    probes.get(sandbox).and_then(|state| state.asked_at),
                    *sandbox,
                )
            });
        }
        live.into_iter()
            .filter(|(sandbox, _, _)| !core.locks.is_held(sandbox))
            .filter_map(|(sandbox, backend, generation)| {
                let entry = core.row(&sandbox)?;
                let runs =
                    entry.state == NodeState::Running && entry.record.backend_id == Some(backend);
                runs.then(|| core.target(&entry, backend, generation))?
            })
            .take(most)
            .collect()
    }

    /// States how many agents are reported unresponsive.
    fn note_unresponsive(&self) {
        let unresponsive = (self.core.probes.lock().values())
            .filter(|state| state.unresponsive_since_ms.is_some())
            .count();
        METRICS
            .agents_unresponsive
            .set(i64::try_from(unresponsive).unwrap_or(i64::MAX));
    }
}

/// Records the answer of the agent of `target`, or that none came. No answer says nothing of a
/// guest that was paused, captured or replaced while it was asked.
fn note_agent<D: Driver + 'static>(core: &Core<D>, target: &GuestTarget, answered: bool) {
    let sandbox = target.sandbox_id;
    let same_run = core.row(&sandbox).is_some_and(|entry| {
        entry.state == NodeState::Running && entry.record.backend_id == Some(target.backend_id)
    });
    let stands = same_run && !core.locks.is_held(&sandbox);
    let now = core.now_ms();
    let mut probes = core.probes.lock();
    let Some(state) = probes.get_mut(&sandbox) else {
        return;
    };
    state.asking = false;
    if answered {
        METRICS
            .agent_checks_total
            .with(CheckOutcome::Answered)
            .inc();
        if state.unresponsive_since_ms.is_some() {
            tracing::info!(%sandbox, "the agent answers again");
        }
        state.misses = 0;
        state.first_miss_ms = None;
        state.unresponsive_since_ms = None;
        return;
    }
    if !stands {
        return;
    }
    METRICS.agent_checks_total.with(CheckOutcome::Missed).inc();
    state.misses = state.misses.saturating_add(1);
    let since = *state.first_miss_ms.get_or_insert(now);
    if state.misses >= core.settings.agent_probe_misses.max(1)
        && state.unresponsive_since_ms.is_none()
    {
        state.unresponsive_since_ms = Some(since);
        tracing::warn!(%sandbox, misses = state.misses, "the agent is unresponsive");
    }
}

#[cfg(test)]
#[path = "probe.test.rs"]
mod tests;

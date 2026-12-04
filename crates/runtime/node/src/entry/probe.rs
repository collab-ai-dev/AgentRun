//! The agent probe: each running guest's agent is asked for the opening exchange of a
//! connection, each ask bounded, with no lock held. An agent that misses the configured count of
//! checks in a row is reported unresponsive: a warning, a gauge and the time in the sandbox's
//! record. An answer clears the report. Nothing ends the sandbox for it.

use std::sync::Arc;

use agentrun_identity::SandboxId;
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;

use crate::engine::Engine;
use crate::metrics::{CheckOutcome, METRICS};
use crate::subsystems::GuestTarget;

/// Agents probed at once.
const PROBE_CONCURRENCY: usize = 16;

/// What one pass of the agent probe found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeReport {
    /// Agents asked.
    pub asked: usize,
    /// Agents that answered.
    pub answered: usize,
    /// Agents that did not answer within the bound.
    pub missed: usize,
    /// Agents reported unresponsive after the pass.
    pub unresponsive: usize,
}

impl<D: Driver + 'static> Engine<D> {
    /// One pass of the agent probe over every running guest the node holds.
    pub fn probe_agents(&self) -> ProbeReport {
        let core = &self.core;
        let mut targets: Vec<GuestTarget> = Vec::new();
        for (sandbox, backend, generation) in core.live.sandboxes() {
            let Some(entry) = core.row(&sandbox) else {
                continue;
            };
            if entry.state != NodeState::Running || entry.record.backend_id != Some(backend) {
                continue;
            }
            if let Some(target) = core.target(&entry, backend, generation) {
                targets.push(target);
            }
        }
        let bound = core.settings.agent_probe_check_bound;
        let guest = Arc::clone(&core.guest);
        let mut answers: Vec<(SandboxId, bool)> = Vec::with_capacity(targets.len());
        for chunk in targets.chunks(PROBE_CONCURRENCY) {
            let chunk_answers: Vec<(SandboxId, bool)> = std::thread::scope(|scope| {
                let asks: Vec<_> = chunk
                    .iter()
                    .map(|target| {
                        let guest = Arc::clone(&guest);
                        scope.spawn(move || (target.sandbox_id, guest.probe(target, bound).is_ok()))
                    })
                    .collect();
                asks.into_iter().filter_map(|ask| ask.join().ok()).collect()
            });
            answers.extend(chunk_answers);
        }
        let now = core.now_ms();
        let misses_allowed = core.settings.agent_probe_misses.max(1);
        let mut report = ProbeReport {
            asked: answers.len(),
            ..ProbeReport::default()
        };
        let mut probes = core.probes.lock();
        for (sandbox, answered) in answers {
            if answered {
                report.answered += 1;
                METRICS
                    .agent_checks_total
                    .with(CheckOutcome::Answered)
                    .inc();
                if let Some(old) = probes.remove(&sandbox)
                    && old.unresponsive_since_ms.is_some()
                {
                    tracing::info!(%sandbox, "the agent answers again");
                }
            } else {
                report.missed += 1;
                METRICS.agent_checks_total.with(CheckOutcome::Missed).inc();
                let state = probes.entry(sandbox).or_default();
                state.misses = state.misses.saturating_add(1);
                if state.misses >= misses_allowed && state.unresponsive_since_ms.is_none() {
                    state.unresponsive_since_ms = Some(now);
                    tracing::warn!(%sandbox, misses = state.misses, "the agent is unresponsive");
                }
            }
        }
        report.unresponsive = probes
            .values()
            .filter(|state| state.unresponsive_since_ms.is_some())
            .count();
        METRICS
            .agents_unresponsive
            .set(i64::try_from(report.unresponsive).unwrap_or(i64::MAX));
        report
    }
}

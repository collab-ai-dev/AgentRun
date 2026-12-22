//! Each replica's engine turns, and what the worker does with the effects a turn answers.

use agentrun_cp_placement::client::CallOutcome;
use agentrun_cp_placement::engine::{DispatchResult, Effect};
use agentrun_identity::OperationId;
use agentrun_scheduling::NodeKey;

use crate::error::Result;
use crate::event::Event;
use crate::invariants::ViolationKind;
use crate::net::CallKind;
use crate::replica::Turned;
use crate::sim::Simulation;

impl Simulation {
    pub(crate) fn replica_tick(&mut self, r: usize, generation: u64) -> Result<()> {
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            return Ok(());
        }
        let now = self.clock.now();
        self.q.at(
            now.plus(self.placement.round_interval_ms),
            Event::ReplicaTick {
                replica: r,
                generation,
            },
        );
        self.run_turn(r, true)
    }

    pub(crate) fn replica_turn(&mut self, r: usize, generation: u64) -> Result<()> {
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            return Ok(());
        }
        self.replicas[r].turn_scheduled = false;
        if !self.replicas[r].has_work() {
            return Ok(());
        }
        self.run_turn(r, false)
    }

    fn run_turn(&mut self, r: usize, tick: bool) -> Result<()> {
        let now = self.clock.now();
        let report = match self.replicas[r].turn(now, tick) {
            Ok(report) => report,
            Err(error) => {
                self.violate(
                    ViolationKind::Engine,
                    format!("replica {r}: a placement round failed: {error}"),
                );
                return Ok(());
            }
        };
        if report.rounded {
            self.stats.rounds += 1;
        }
        let mut granted = Vec::new();
        for effect in report.effects {
            self.trace_line(|| format!("replica {r} effect {effect:?}"));
            match &effect {
                Effect::TryCreate { operation, .. } | Effect::Tickets { operation, .. } => {
                    granted.push(*operation);
                }
                _ => {}
            }
            self.carry_out(r, effect);
        }
        if report.rounded {
            self.check_grants(r, &granted);
        }
        if self.replicas[r].has_work() {
            self.wake(r);
        }
        Ok(())
    }

    fn carry_out(&mut self, r: usize, effect: Effect) {
        let generation = self.replicas[r].generation;
        match effect {
            Effect::Settle { operation, outcome } => self.settled(operation, outcome),
            Effect::TryCreate {
                operation,
                dispatch,
                node,
                request,
            } => {
                if request.budget_ms == 0 || !self.replicas[r].channels.contains_key(&node) {
                    self.engine_hears(
                        (r, generation),
                        Turned::Result(DispatchResult::Direct {
                            operation,
                            dispatch,
                            node,
                            outcome: CallOutcome::NotSent,
                        }),
                    );
                    return;
                }
                self.stats.direct_creates += 1;
                self.attempted(operation, &node);
                let timeout = self.call_budget_ms(request.budget_ms);
                self.send_call(
                    node,
                    CallKind::TryCreate {
                        replica: (r, generation),
                        operation,
                        dispatch,
                        request,
                    },
                    timeout,
                );
            }
            effect @ Effect::Tickets { .. } => self.start_collection(r, effect),
            Effect::Query { node, operation } => {
                self.stats.queries += 1;
                let timeout = self.placement.node_request_timeout_ms;
                self.send_call(
                    node,
                    CallKind::Query {
                        replica: (r, generation),
                        operation,
                    },
                    timeout,
                );
            }
            Effect::Cancel {
                node,
                operation,
                tenant: _,
            } => {
                self.stats.cancels += 1;
                let timeout = self.placement.node_request_timeout_ms;
                self.send_call(
                    node,
                    CallKind::Cancel {
                        replica: (r, generation),
                        operation,
                    },
                    timeout,
                );
            }
            Effect::Abort { operation } => self.abort_collection(r, operation),
            Effect::Stray {
                node,
                operation,
                sandbox,
            } => self.stray(&node, operation, sandbox),
        }
    }

    /// A create call's bound: the request timeout, or what is left of the caller's budget where
    /// that is less.
    pub(crate) fn call_budget_ms(&self, budget_ms: u64) -> u64 {
        self.placement.node_request_timeout_ms.min(budget_ms)
    }

    /// A ready sandbox the operation went on without: killed at the node that holds it.
    fn stray(
        &mut self,
        node: &NodeKey,
        operation: OperationId,
        sandbox: agentrun_identity::SandboxId,
    ) {
        self.stats.strays += 1;
        self.strays.insert(sandbox);
        self.trace_line(|| format!("stray {sandbox} of {operation} at {node}"));
        self.kill_sandbox(sandbox);
    }
}

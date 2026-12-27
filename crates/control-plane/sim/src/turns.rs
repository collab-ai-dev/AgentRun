//! Each replica's engine turns, and what the worker does with the effects a turn answers.

use agentrun_cp_placement::client::CallOutcome;
use agentrun_cp_placement::engine::{DispatchResult, Effect};
use agentrun_identity::OperationId;
use agentrun_scheduling::{NodeKey, Pressure};

use crate::error::Result;
use crate::event::Event;
use crate::invariants::ViolationKind;
use crate::net::CallKind;
use crate::replica::Turned;
use crate::sim::Simulation;

/// How long after a replica's start its channels all had time to open.
const LIVE_FROM_MS: u64 = 2_000;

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
        if self.replicas[r].free_at(now) > now {
            // The round waits for what the engine does; the turn it is woken for runs it.
            self.wake(r);
            return Ok(());
        }
        self.run_turn(r, true)
    }

    pub(crate) fn replica_turn(&mut self, r: usize, generation: u64) -> Result<()> {
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            return Ok(());
        }
        self.replicas[r].turn_scheduled = false;
        let now = self.clock.now();
        if self.replicas[r].free_at(now) > now {
            // States took their turn meanwhile.
            self.wake(r);
            return Ok(());
        }
        let due = self.replicas[r].round_overdue(now);
        if !self.replicas[r].has_work() && !due {
            return Ok(());
        }
        self.run_turn(r, due)
    }

    fn run_turn(&mut self, r: usize, tick: bool) -> Result<()> {
        let now = self.clock.now();
        let backlog = self.replicas[r].backlog() as u64;
        self.stats.backlog_largest = self.stats.backlog_largest.max(backlog);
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
        let creates = report
            .effects
            .iter()
            .filter(|effect| matches!(effect, Effect::TryCreate { .. } | Effect::Tickets { .. }))
            .count() as u64;
        let of = self.config.service;
        let spent = of.turn_us + of.answer_us * report.answers + of.create_us * creates;
        let replica = &mut self.replicas[r];
        replica.spend(spent, now);
        let live = replica.view().live_nodes() as u64;
        if now.since(self.start) >= LIVE_FROM_MS
            && self.replicas[r].running_since(now) >= LIVE_FROM_MS
        {
            let lowest = &mut self.stats.live_nodes_lowest;
            *lowest = Some(lowest.map_or(live, |least| least.min(live)));
        }
        let mut granted = Vec::new();
        for effect in report.effects {
            self.trace_line(|| format!("replica {r} effect {effect:?}"));
            match &effect {
                Effect::TryCreate { operation, .. } | Effect::Tickets { operation, .. } => {
                    granted.push(*operation);
                    self.read_pressure(r, *operation);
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

    /// Counts the pressure that replica `r` reads as it sends `operation` on.
    fn read_pressure(&mut self, r: usize, operation: OperationId) {
        let Some(create) = self.creates.get(&operation) else {
            return;
        };
        let name = match self.replicas[r].engine().pressure(&create.request) {
            Pressure::Low => "low",
            Pressure::Suspect => "suspect",
            Pressure::High => "high",
        };
        *self.stats.pressure_readings.entry(name).or_default() += 1;
    }

    fn carry_out(&mut self, r: usize, effect: Effect) {
        let generation = self.replicas[r].generation;
        match effect {
            Effect::Settle {
                operation, outcome, ..
            } => self.settled(operation, outcome),
            Effect::Ended { .. } => {}
            Effect::Dispatch(order) => self.violate(
                ViolationKind::Engine,
                format!("replica {r}: nobody chose for {}", order.operation()),
            ),
            Effect::TryCreate {
                operation,
                dispatch,
                node,
                request,
            } => {
                if request.budget_ms == 0 || !self.replicas[r].epoch(&node).is_some() {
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
            // The simulated tenants have no quota of sandboxes.
            Effect::StockEnded { .. } => {}
        }
    }

    /// A create call's bound: the request timeout, or what is left of the caller's budget where
    /// that is less.
    pub(crate) fn call_budget_ms(&self, budget_ms: u64) -> u64 {
        self.placement.node_request_timeout_ms.min(budget_ms)
    }

    /// A ready sandbox the operation went on without: killed at the node that holds it.
    pub(crate) fn stray(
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

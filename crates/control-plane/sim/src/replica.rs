//! A scheduler replica: the production placement engine with its node view, fault board and
//! in-flight account, turned as the placement worker turns it. The replica waits for nothing:
//! the simulation hands it what arrived and carries out the effects each turn answers.
//!
//! What the worker does around the engine (the supervisor's membership, the channels, the
//! dispatch tasks and the offer collection) is the simulation's part, in the same order: a turn
//! applies answers first, then commands, then runs a round where a tick or an arrival woke it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use agentrun_cp_placement::board::FaultBoard;
use agentrun_cp_placement::claims::InFlightClaims;
use agentrun_cp_placement::engine::{
    Context, DispatchResult, Effect, NodeEvent, PlaceRequest, PlacementEngine, Reason,
};
use agentrun_cp_placement::redeem::Redeem;
use agentrun_cp_placement::view::{Applied, NodeView};
use agentrun_cp_placement::wait::OfferWait;
use agentrun_fact_wire::{FactEvent, FactPayload};
use agentrun_identity::{OperationId, SchedulerInstanceId, TenantId};
use agentrun_scheduling::{
    DomainId, MAX_COMMANDS_PER_TURN, NodeKey, PlacementSettings, ResourceVector, Round,
    TenantTerms, Turn, UnixMs, Wake,
};
use snafu::ResultExt;

use crate::error::{PlacementSnafu, Result};

/// What waits for the engine.
#[derive(Debug)]
pub enum Turned {
    /// A dispatch's result.
    Result(DispatchResult),
    /// What a node said outside a dispatch.
    Event(NodeEvent),
}

/// How a caller left.
#[derive(Clone, Copy, Debug)]
enum Leave {
    Cancel(OperationId),
    Expire(OperationId),
}

/// A ticket dispatch in flight: the offer collection of one operation.
#[derive(Debug)]
pub struct Collection {
    /// The dispatch the result belongs to.
    pub dispatch: u64,
    /// Which offer it takes, and when it ends.
    pub wait: OfferWait,
    /// What redeems the offer.
    pub redeem: Arc<Redeem>,
    /// The call of the redeem in flight, where an offer was taken.
    pub redeeming: Option<u64>,
}

/// What a turn did.
#[derive(Debug, Default)]
pub struct TurnReport {
    /// The effects to carry out.
    pub effects: Vec<Effect>,
    /// Whether the turn ran a round.
    pub rounded: bool,
    /// The room the round admitted from, where it ran one.
    pub room: Option<ResourceVector>,
    /// The answers and events it applied.
    pub answers: u64,
}

/// One scheduler replica.
#[derive(Debug)]
pub struct Replica {
    /// Its index in the run.
    pub index: usize,
    /// Its process's start: events of an earlier start are dropped.
    pub generation: u64,
    /// The instance nodes address its settled creates to.
    pub scheduler: SchedulerInstanceId,
    /// Whether its process runs.
    pub up: bool,
    engine: PlacementEngine,
    view: NodeView,
    board: FaultBoard,
    claims: InFlightClaims,
    settings: PlacementSettings,
    started: UnixMs,
    last_round: UnixMs,
    /// When the engine last turned.
    pub last_turn: UnixMs,
    pending: VecDeque<Turned>,
    commands: VecDeque<Leave>,
    arrival: bool,
    /// Until when its engine holds its state, in microseconds of simulated time.
    busy_until_us: u64,
    /// What nodes stated while the engine held its state, in order.
    pub facts: VecDeque<(NodeKey, u64, Box<FactPayload>)>,
    /// Whether a turn is scheduled.
    pub turn_scheduled: bool,
    /// The nodes it holds a channel to, with each channel's epoch.
    pub channels: BTreeMap<NodeKey, u64>,
    /// Channels being dialled.
    pub dialing: BTreeSet<NodeKey>,
    /// The epoch of the next channel.
    pub next_epoch: u64,
    /// Ticket dispatches in flight.
    pub collections: BTreeMap<OperationId, Collection>,
    /// The membership last read.
    pub membership: BTreeSet<NodeKey>,
}

impl Replica {
    /// A replica whose process starts at `now` (its `generation`-th start).
    pub fn new(
        index: usize,
        generation: u64,
        scheduler: SchedulerInstanceId,
        settings: PlacementSettings,
        terms: &BTreeMap<TenantId, TenantTerms>,
        now: UnixMs,
    ) -> Result<Self> {
        let mut engine = PlacementEngine::new(settings, scheduler, DomainId::default_domain())
            .context(PlacementSnafu {
                what: "the engine's settings",
            })?;
        for (tenant, terms) in terms {
            engine.set_terms(*tenant, *terms).context(PlacementSnafu {
                what: "a tenant's terms",
            })?;
        }
        Ok(Replica {
            index,
            generation,
            scheduler,
            up: true,
            engine,
            view: NodeView::new(DomainId::default_domain(), settings.node_silent_beats),
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            settings,
            started: now,
            last_round: now,
            last_turn: now,
            pending: VecDeque::new(),
            commands: VecDeque::new(),
            arrival: false,
            busy_until_us: 0,
            facts: VecDeque::new(),
            turn_scheduled: false,
            channels: BTreeMap::new(),
            dialing: BTreeSet::new(),
            next_epoch: 1,
            collections: BTreeMap::new(),
            membership: BTreeSet::new(),
        })
    }

    /// The engine.
    pub fn engine(&self) -> &PlacementEngine {
        &self.engine
    }

    /// The node view.
    pub fn view(&self) -> &NodeView {
        &self.view
    }

    /// The fault board.
    pub fn board(&self) -> &FaultBoard {
        &self.board
    }

    /// The placement settings.
    pub fn settings(&self) -> &PlacementSettings {
        &self.settings
    }

    /// Queues a create `queued`, or refuses it; an accepted one wakes the engine.
    pub fn submit(
        &mut self,
        request: PlaceRequest,
        now: UnixMs,
    ) -> std::result::Result<(), Reason> {
        self.engine.submit(request, now)?;
        self.arrival = true;
        Ok(())
    }

    /// A caller left: the engine cancels the operation at its next turn.
    pub fn cancel(&mut self, operation: OperationId) {
        self.commands.push_back(Leave::Cancel(operation));
    }

    /// A caller's time ended: the engine ends the operation at its next turn, and answers what it
    /// may have left.
    pub fn expire(&mut self, operation: OperationId) {
        self.commands.push_back(Leave::Expire(operation));
    }

    /// Something for the engine arrived.
    pub fn deliver(&mut self, turned: Turned) {
        self.pending.push_back(turned);
    }

    /// The first instant from `now` on at which its engine holds nothing.
    pub fn free_at(&self, now: UnixMs) -> UnixMs {
        now.max(UnixMs(self.busy_until_us.div_ceil(1_000)))
    }

    /// Its engine holds its state for `us` more microseconds.
    pub fn spend(&mut self, us: u64, now: UnixMs) {
        self.busy_until_us = self
            .busy_until_us
            .max(now.0.saturating_mul(1_000))
            .saturating_add(us);
    }

    /// How long its process has run.
    pub fn running_since(&self, now: UnixMs) -> u64 {
        now.since(self.started)
    }

    /// Whether a round interval passed since the last round.
    pub fn round_overdue(&self, now: UnixMs) -> bool {
        now.since(self.last_round) >= self.settings.round_interval_ms
    }

    /// What waits for its engine: answers, events, and creates no round admitted.
    pub fn backlog(&self) -> usize {
        self.pending.len() + self.engine.fairness().queued()
    }

    /// Whether a turn has work.
    pub fn has_work(&self) -> bool {
        !self.pending.is_empty() || !self.commands.is_empty() || self.arrival
    }

    /// Replaces the membership; answers the nodes that left it, now detached.
    pub fn set_membership(&mut self, membership: BTreeSet<NodeKey>) -> Vec<NodeKey> {
        self.membership = membership.clone();
        let gone = self.view.set_membership(membership.clone());
        let stale: Vec<NodeKey> = self
            .channels
            .keys()
            .filter(|key| !membership.contains(*key))
            .cloned()
            .collect();
        let mut out: BTreeSet<NodeKey> = gone.into_iter().collect();
        out.extend(stale);
        for key in &out {
            self.detached(key);
        }
        out.into_iter().collect()
    }

    /// A channel to `node` opened at `epoch`: its facts start over.
    pub fn attach(&mut self, node: NodeKey, epoch: u64, now: UnixMs) {
        self.dialing.remove(&node);
        self.view.attach(node.clone(), now);
        self.channels.insert(node, epoch);
    }

    /// A node's channel ended: its facts, fault entry and claims go, and the engine hears.
    pub fn detached(&mut self, node: &NodeKey) {
        self.channels.remove(node);
        self.dialing.remove(node);
        self.view.detach(node);
        self.board.forget(&node.node_id);
        self.claims.forget(node);
        self.pending
            .push_back(Turned::Event(NodeEvent::Detached { node: node.clone() }));
    }

    /// Whether `epoch` is the live channel to `node`.
    pub fn channel_is(&self, node: &NodeKey, epoch: u64) -> bool {
        self.channels.get(node) == Some(&epoch)
    }

    /// Any frame from `node` arrived: it keeps the node live.
    pub fn heard(&mut self, node: &NodeKey, now: UnixMs) {
        self.view.heard(node, now);
    }

    /// Applies one fact of `node`'s channel, as the fact applier does. Answers whether the
    /// channel must end (a report the scheduler's checks refuse, or a gap past the silent
    /// beats), and whether the node must send a full report.
    pub fn apply_fact(
        &mut self,
        node: &NodeKey,
        payload: &FactPayload,
        now: UnixMs,
    ) -> FactOutcome {
        self.view.heard(node, now);
        let applied = match self.view.apply(node, payload, now) {
            Ok(applied) => applied,
            Err(_) => return FactOutcome::End,
        };
        match applied {
            Applied::Applied(FactEvent::Gap(_)) => {
                let silent = u64::from(self.settings.node_silent_beats)
                    .saturating_mul(self.view.beat_ms(node).unwrap_or(5_000));
                if self
                    .view
                    .gap_since(node)
                    .is_some_and(|since| now.since(since) >= silent)
                {
                    return FactOutcome::End;
                }
                if self.view.gap_since(node) == Some(now) {
                    FactOutcome::Resync
                } else {
                    FactOutcome::Applied
                }
            }
            Applied::Applied(FactEvent::State(changes)) => {
                let problem = self.view.inventory(node).and_then(|inventory| {
                    self.view
                        .state(node)
                        .and_then(|state| state.check(&inventory.allocatable))
                });
                if problem.is_some() {
                    return FactOutcome::End;
                }
                if changes.full {
                    self.pending
                        .push_back(Turned::Event(NodeEvent::Attached { node: node.clone() }));
                }
                FactOutcome::Applied
            }
            Applied::Applied(_) | Applied::NotMember | Applied::NotAttached => FactOutcome::Applied,
        }
    }

    /// One turn at `now`, woken by a tick or by what arrived.
    pub fn turn(&mut self, now: UnixMs, tick: bool) -> Result<TurnReport> {
        let arrival = std::mem::take(&mut self.arrival);
        let due = Round::is_due(
            self.last_round,
            now,
            self.settings.round_interval_ms,
            arrival,
        );
        let plan = Turn::plan(
            self.pending.len(),
            self.commands.len(),
            Wake {
                tick: tick || due,
                arrival,
            },
        );
        let mut report = TurnReport::default();
        let mut ctx = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
        };
        for _ in 0..plan.answers {
            let Some(turned) = self.pending.pop_front() else {
                break;
            };
            report.answers += 1;
            match turned {
                Turned::Result(result) => self.engine.apply_result(result, &mut ctx, now),
                Turned::Event(event) => self.engine.apply_event(event, &mut ctx, now),
            }
        }
        for _ in 0..plan.commands.min(MAX_COMMANDS_PER_TURN) {
            let Some(command) = self.commands.pop_front() else {
                break;
            };
            match command {
                Leave::Cancel(operation) => self.engine.cancel(operation, now),
                Leave::Expire(operation) => self.engine.expire(operation, now),
            }
        }
        if plan.round && due {
            let headroom = ctx.view.totals().headroom.clone();
            let unreported = self.engine.fairness().unreported_charges();
            report.room = Some(headroom.saturating_sub(unreported));
            self.engine
                .round(&mut ctx, now)
                .context(PlacementSnafu { what: "a round" })?;
            self.last_round = now;
            report.rounded = true;
        }
        self.last_turn = now;
        report.effects = self.engine.take_chosen(&mut ctx, now);
        self.arrival |= self.engine.take_wake();
        Ok(report)
    }
}

/// What applying a fact asks of the channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactOutcome {
    /// Applied, or dropped as the view drops it.
    Applied,
    /// A gap: the node must send a full report.
    Resync,
    /// The channel ends.
    End,
}

#[cfg(test)]
#[path = "replica.test.rs"]
mod tests;

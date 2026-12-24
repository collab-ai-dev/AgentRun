//! The network of a run and the worker's part around each replica's engine: calls to nodes
//! with their delays, losses and deadlines; each replica's placement channels (membership,
//! dials, facts, pushes, one-way messages); the offer collection of a ticket dispatch; and what
//! a node does when a message, a timer or a fault reaches it.

use std::collections::BTreeSet;

use agentrun_cp_placement::PlacementError;
use agentrun_cp_placement::client::CallOutcome;
use agentrun_cp_placement::engine::{DispatchResult, Effect, NodeEvent, TicketsOutcome};
use agentrun_cp_placement::redeem::Redemption;
use agentrun_cp_placement::wait::{OfferWait, WaitEvent, WaitStep};
use agentrun_fact_wire::FactPayload;
use agentrun_identity::{InstanceId, OperationId, SandboxId, TenantId, WaitTicketId};
use agentrun_placement_wire::convert::{self, Offer};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{NodeKey, RejectionPhase, UnixMs, WarmKeyText};

use crate::event::{CallReply, ChannelMsg, Event, NodePush};
use crate::facts::{ChannelReporter, inventory};
use crate::invariants::ViolationKind;
use crate::node::{EndReason, Life, NodeOut, NodeTimer};
use crate::replica::{Collection, FactOutcome, Turned};
use crate::sim::{REPORT_DEBOUNCE_MS, SandboxLife, Simulation, Stream};
use crate::workload::Reports;

/// How long a take waits for its node.
pub const TAKE_TIMEOUT_MS: u64 = 1_000;
/// How long one look for a take that was not answered waits for its node.
pub const LOOK_TIMEOUT_MS: u64 = 500;
/// How long a kill waits before it is sent again to a node that did not hear it.
pub const KILL_RETRY_MS: u64 = 1_000;
/// How long a connection outlives a silence: past it, the node's channels end at both ends.
pub const CHANNEL_KEEPALIVE_MS: u64 = 10_000;

/// A call to a node.
#[derive(Debug)]
pub enum CallKind {
    /// A direct create of a dispatch.
    TryCreate {
        /// The replica and its start.
        replica: (usize, u64),
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// The request.
        request: Box<wire::TryCreateRequest>,
    },
    /// The redeem of an offer.
    Redeem {
        /// The replica and its start.
        replica: (usize, u64),
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// The offer.
        offer: Box<Offer>,
        /// The request.
        request: Box<Redemption>,
    },
    /// A query of an operation.
    Query {
        /// The replica and its start.
        replica: (usize, u64),
        /// The operation.
        operation: OperationId,
    },
    /// The cancel of an attempt.
    Cancel {
        /// The replica and its start.
        replica: (usize, u64),
        /// The operation.
        operation: OperationId,
    },
    /// A take of idle warm stock.
    Take {
        /// The create.
        operation: OperationId,
        /// Its tenant.
        tenant: TenantId,
        /// The key.
        key: WarmKeyText,
    },
    /// The question what became of a take that was not answered.
    Disposition(LostTake),
    /// The kill of a sandbox.
    Kill {
        /// The sandbox.
        sandbox: SandboxId,
    },
}

/// The search for a take that was not answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LostTake {
    /// The take's operation.
    pub take: OperationId,
    /// The replica that searches, and its start.
    pub replica: (usize, u64),
    /// When the take's exchange ended.
    pub since: UnixMs,
    /// Which look at the node this is, from 0.
    pub look: usize,
}

/// A call in flight.
#[derive(Debug)]
pub struct Call {
    /// What it is.
    pub kind: CallKind,
    /// The node it goes to.
    pub node: NodeKey,
    /// Whether its caller heard its end.
    pub done: bool,
}

fn timeout_error(what: &'static str) -> PlacementError {
    PlacementError::Timeout {
        what,
        location: snafu::location!(),
    }
}

impl Simulation {
    // ---- calls

    /// Sends a call to `node`; answers its ID.
    pub(crate) fn send_call(&mut self, node: NodeKey, kind: CallKind, timeout_ms: u64) -> u64 {
        self.next_call += 1;
        let id = self.next_call;
        self.trace_line(|| format!("call {id} to {node}: {kind:?}"));
        self.calls.insert(
            id,
            Call {
                kind,
                node,
                done: false,
            },
        );
        let now = self.clock.now();
        let lost = self.q.rng().chance(self.config.faults.lost_request_ppm);
        if !lost {
            let delay = self.latency();
            self.q.at(now.plus(delay), Event::Deliver(id));
        } else {
            self.stats.lost_requests += 1;
        }
        self.q.at(now.plus(timeout_ms), Event::CallTimeout(id));
        id
    }

    fn node_for(&self, key: &NodeKey) -> Option<usize> {
        self.node_of_id(key.node_id.as_str())
            .filter(|n| self.nodes[*n].incarnation == key.incarnation)
    }

    pub(crate) fn deliver(&mut self, id: u64) {
        let Some(call) = self.calls.get(&id) else {
            return;
        };
        let key = call.node.clone();
        let Some(n) = self.node_for(&key).filter(|n| self.nodes[*n].reachable()) else {
            return;
        };
        let now = self.clock.now();
        let before = self.nodes[n].capacity_revision();
        let Some(call) = self.calls.get(&id) else {
            return;
        };
        if self.nodes[n].failing.is_some() && matches!(call.kind, CallKind::TryCreate { .. }) {
            self.stats.trouble.attempts += 1;
        }
        let (outs, reply) = match &call.kind {
            CallKind::TryCreate { request, .. } => {
                let request = request.clone();
                (self.nodes[n].try_create(id, &request, now), None)
            }
            CallKind::Redeem { request, .. } => {
                let request = request.clone();
                let outs = match &*request {
                    Redemption::Create(create) => self.nodes[n].create_with_offer(id, create, now),
                    Redemption::Take(take) => self.nodes[n].take_warm(id, take, now),
                };
                (outs, None)
            }
            CallKind::Query { operation, .. } => {
                let answer = self.nodes[n].query(*operation).map(Box::new);
                (Vec::new(), Some(CallReply::Query(answer)))
            }
            CallKind::Cancel { operation, .. } => {
                let operation = *operation;
                let (answer, outs) = self.nodes[n].cancel_create(operation, now);
                (outs, Some(CallReply::Cancel(answer)))
            }
            CallKind::Disposition(lost) => {
                let found = self.nodes[n].disposition(lost.take);
                (Vec::new(), Some(CallReply::Disposition(found)))
            }
            CallKind::Take {
                operation,
                tenant,
                key: warm_key,
            } => {
                let (operation, tenant, warm_key) = (*operation, *tenant, warm_key.clone());
                let ttl = self.config.ttl_secs.saturating_mul(1_000);
                let (taken, outs) = self.nodes[n].take(tenant, &warm_key, operation, ttl, now);
                (outs, Some(CallReply::Take(taken)))
            }
            CallKind::Kill { sandbox } => {
                let sandbox = *sandbox;
                (self.nodes[n].kill(&sandbox, now), Some(CallReply::Killed))
            }
        };
        self.node_outs(n, outs);
        if let Some(reply) = reply {
            self.send_reply(n, id, reply);
        }
        if self.nodes[n].capacity_revision() != before {
            self.report_soon(n);
        }
    }

    fn send_reply(&mut self, node: usize, call: u64, reply: CallReply) {
        if !self.nodes[node].reachable() {
            return;
        }
        if self.q.rng().chance(self.config.faults.lost_reply_ppm) {
            self.stats.lost_replies += 1;
            return;
        }
        let delay = self.latency();
        let now = self.clock.now();
        self.q.at(now.plus(delay), Event::Reply(call, reply));
    }

    pub(crate) fn reply(&mut self, id: u64, reply: CallReply) {
        let Some(call) = self.calls.get_mut(&id) else {
            return;
        };
        if call.done {
            return;
        }
        call.done = true;
        let Some(call) = self.calls.remove(&id) else {
            return;
        };
        let node = call.node;
        match (call.kind, reply) {
            (
                CallKind::TryCreate {
                    replica,
                    operation,
                    dispatch,
                    ..
                },
                CallReply::Create(reply),
            ) => self.engine_hears(
                replica,
                Turned::Result(DispatchResult::Direct {
                    operation,
                    dispatch,
                    node,
                    outcome: CallOutcome::Answered(*reply),
                }),
            ),
            (
                CallKind::Redeem {
                    replica,
                    operation,
                    dispatch,
                    offer,
                    ..
                },
                CallReply::Create(reply),
            ) => {
                self.stats.offers_redeemed += 1;
                self.redeemed(
                    replica,
                    operation,
                    dispatch,
                    offer,
                    CallOutcome::Answered(*reply),
                );
            }
            (CallKind::Query { replica, operation }, CallReply::Query(answer)) => self
                .engine_hears(
                    replica,
                    Turned::Event(NodeEvent::Query {
                        node,
                        operation,
                        answer: Ok(answer.map(|a| *a)),
                    }),
                ),
            (CallKind::Cancel { replica, operation }, CallReply::Cancel(answer)) => self
                .engine_hears(
                    replica,
                    Turned::Event(NodeEvent::Cancelled {
                        node,
                        operation,
                        answer: Ok(answer),
                    }),
                ),
            (CallKind::Take { operation, .. }, CallReply::Take(taken)) => {
                self.take_answered(operation, &node, Some(taken));
            }
            (CallKind::Disposition(lost), CallReply::Disposition(found)) => {
                self.lost_take_found(lost, node, found);
            }
            (CallKind::Kill { sandbox }, CallReply::Killed) => {
                self.killing.remove(&sandbox);
                if self.returning.remove(&sandbox) {
                    self.kill_returned(sandbox);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn call_timeout(&mut self, id: u64) {
        let Some(call) = self.calls.remove(&id) else {
            return;
        };
        if call.done {
            return;
        }
        self.stats.call_timeouts += 1;
        let node = call.node;
        match call.kind {
            CallKind::TryCreate {
                replica,
                operation,
                dispatch,
                ..
            } => self.engine_hears(
                replica,
                Turned::Result(DispatchResult::Direct {
                    operation,
                    dispatch,
                    node,
                    outcome: CallOutcome::Unknown(timeout_error("direct create")),
                }),
            ),
            CallKind::Redeem {
                replica,
                operation,
                dispatch,
                offer,
                ..
            } => self.redeemed(
                replica,
                operation,
                dispatch,
                offer,
                CallOutcome::Unknown(timeout_error("offer redeem")),
            ),
            CallKind::Query { replica, operation } => self.engine_hears(
                replica,
                Turned::Event(NodeEvent::Query {
                    node,
                    operation,
                    answer: Err(timeout_error("query")),
                }),
            ),
            CallKind::Cancel { replica, operation } => self.engine_hears(
                replica,
                Turned::Event(NodeEvent::Cancelled {
                    node,
                    operation,
                    answer: Err(timeout_error("cancel")),
                }),
            ),
            CallKind::Take { operation, .. } => self.take_answered(operation, &node, None),
            CallKind::Disposition(lost) => self.lost_take_found(lost, node, None),
            CallKind::Kill { sandbox } => {
                // Sent again while a node may still hold the sandbox.
                let now = self.clock.now();
                self.q
                    .at(now.plus(KILL_RETRY_MS), Event::KillAgain(sandbox));
            }
        }
    }

    /// Hands what arrived to a replica's engine and wakes it.
    pub(crate) fn engine_hears(&mut self, (r, generation): (usize, u64), turned: Turned) {
        let Some(replica) = self.replicas.get_mut(r) else {
            return;
        };
        if !replica.up || replica.generation != generation {
            return;
        }
        replica.deliver(turned);
        self.wake(r);
    }

    /// Schedules a replica's turn, once.
    pub(crate) fn wake(&mut self, r: usize) {
        let replica = &mut self.replicas[r];
        if replica.turn_scheduled || !replica.up {
            return;
        }
        replica.turn_scheduled = true;
        let generation = replica.generation;
        let at = replica.free_at(self.clock.now());
        self.q.at(
            at,
            Event::ReplicaTurn {
                replica: r,
                generation,
            },
        );
    }

    // ---- kills

    /// Kills a sandbox at the node that holds it, again until that node hears it.
    pub(crate) fn kill_sandbox(&mut self, sandbox: SandboxId) {
        let Some(life) = self.lives.get(&sandbox) else {
            return;
        };
        if life.ended.is_some() {
            self.killing.remove(&sandbox);
            return;
        }
        let n = life.node;
        if !self.nodes[n].runs() || self.nodes[n].sandbox(&sandbox).is_none() {
            self.killing.remove(&sandbox);
            return;
        }
        self.killing.insert(sandbox);
        let key = self.nodes[n].key();
        self.send_call(key, CallKind::Kill { sandbox }, KILL_RETRY_MS * 5);
    }

    // ---- what a node does

    /// Carries out what a node did.
    pub(crate) fn node_outs(&mut self, n: usize, outs: Vec<NodeOut>) {
        let now = self.clock.now();
        let incarnation = self.nodes[n].incarnation;
        for out in outs {
            match out {
                NodeOut::Reply { call, reply } => {
                    self.send_reply(n, call, CallReply::Create(Box::new(reply)));
                }
                NodeOut::Settled { scheduler, reply } => {
                    self.push_to(n, scheduler, NodePush::Settled(Box::new(reply)));
                }
                NodeOut::Offer { scheduler, offer } => {
                    self.push_to(n, scheduler, NodePush::Offer(Box::new(offer)));
                }
                NodeOut::TicketQueued {
                    scheduler,
                    operation,
                    ticket,
                } => self.push_to(n, scheduler, NodePush::TicketQueued(operation, ticket)),
                NodeOut::TicketRejected {
                    scheduler,
                    operation,
                    rejection,
                } => self.push_to(
                    n,
                    scheduler,
                    NodePush::TicketRejected(operation, Box::new(rejection)),
                ),
                NodeOut::TicketTerminated {
                    scheduler,
                    operation,
                    ticket,
                    reason,
                } => self.push_to(
                    n,
                    scheduler,
                    NodePush::TicketTerminated(operation, ticket, reason),
                ),
                NodeOut::Timer { at, timer } => self.q.at(
                    at,
                    Event::NodeTimer {
                        node: n,
                        incarnation,
                        timer,
                    },
                ),
                NodeOut::Admitted {
                    sandbox,
                    operation,
                    tenant,
                    warm,
                } => {
                    if let Some(life) = self.lives.get(&sandbox)
                        && life.ended.is_none()
                    {
                        self.violate(
                            ViolationKind::PlacedTwice,
                            format!("sandbox {sandbox} admitted again while it lives"),
                        );
                    }
                    self.stats.admitted += 1;
                    self.stats.trouble.admitted(n, now);
                    self.alive.insert(sandbox);
                    self.lives.insert(
                        sandbox,
                        SandboxLife {
                            node: n,
                            tenant,
                            operation,
                            taken_by: None,
                            taken_at: None,
                            warm,
                            born: now,
                            ready: None,
                            expires_at: None,
                            ended: None,
                        },
                    );
                    self.admitted(n, tenant);
                }
                NodeOut::Ready { sandbox } => {
                    let expires = self.nodes[n].sandbox(&sandbox).and_then(|s| s.expires_at);
                    if let Some(life) = self.lives.get_mut(&sandbox) {
                        life.ready = Some(now);
                        life.expires_at = expires;
                    }
                    self.checks.dirty = true;
                }
                NodeOut::Taken { sandbox, operation } => {
                    let expires = self.nodes[n].sandbox(&sandbox).and_then(|s| s.expires_at);
                    let again = self
                        .lives
                        .get(&sandbox)
                        .and_then(|life| life.taken_by)
                        .filter(|first| *first != operation);
                    if let Some(first) = again {
                        self.violate(
                            ViolationKind::PlacedTwice,
                            format!("warm sandbox {sandbox} taken by {first} and by {operation}"),
                        );
                    }
                    if let Some(life) = self.lives.get_mut(&sandbox) {
                        life.taken_by = Some(operation);
                        life.taken_at = Some(now);
                        life.warm = false;
                        life.expires_at = expires;
                    }
                    self.checks.dirty = true;
                }
                NodeOut::Ended {
                    sandbox,
                    operation: _,
                    why,
                } => {
                    if let Some(life) = self.lives.get_mut(&sandbox) {
                        life.ended = Some((now, why));
                    }
                    self.alive.remove(&sandbox);
                    self.killing.remove(&sandbox);
                    self.checks.dirty = true;
                    if why == EndReason::Expired {
                        self.stats.expired += 1;
                    }
                }
            }
        }
    }

    /// A push of node `n` to the replica that is `scheduler`, over its channel.
    fn push_to(
        &mut self,
        n: usize,
        scheduler: agentrun_identity::SchedulerInstanceId,
        push: NodePush,
    ) {
        let key = self.nodes[n].key();
        let Some(r) = self
            .replicas
            .iter()
            .position(|r| r.up && r.scheduler == scheduler)
        else {
            return;
        };
        let Some((epoch, _)) = self.reporters.get(&(n, r)) else {
            return;
        };
        let epoch = *epoch;
        let generation = self.replicas[r].generation;
        self.stream_send(
            n,
            Stream::ToReplica {
                node: n,
                replica: r,
            },
            Event::Push {
                replica: r,
                generation,
                key,
                epoch,
                push,
            },
        );
    }

    /// Sends `event` on an ordered stream of node `n`'s channel: delivered in order after its
    /// delay, or held while the node is silent (a partition: the connection buffers) and delivered
    /// in order when it speaks again, unless the channel ended meanwhile.
    pub(crate) fn stream_send(&mut self, n: usize, stream: Stream, event: Event) {
        if self.nodes[n].life == Life::Silent {
            self.held
                .entry(stream.key())
                .or_insert_with(|| (stream, Vec::new()))
                .1
                .push(event);
            return;
        }
        let at = self.stream_at(stream);
        self.q.at(at, event);
    }

    /// The node speaks again: what its channels held is delivered, in order.
    fn flush_held(&mut self, n: usize) {
        let keys: Vec<(u8, usize, usize)> = self
            .held
            .iter()
            .filter(|(_, (stream, _))| stream.node() == n)
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            let Some((stream, events)) = self.held.remove(&key) else {
                continue;
            };
            for event in events {
                let at = self.stream_at(stream);
                self.q.at(at, event);
            }
        }
    }

    /// A silence outlived the connection's keepalive: every channel to the node ends at both
    /// ends, and what they held is lost.
    pub(crate) fn keepalive(&mut self, n: usize, since: UnixMs) {
        if self.nodes[n].life != Life::Silent || self.nodes[n].life_since != since {
            return;
        }
        let key = self.nodes[n].key();
        self.held.retain(|_, (stream, _)| stream.node() != n);
        for r in 0..self.replicas.len() {
            self.channel_let_go(n, r);
            if self.replicas[r].up && self.replicas[r].epoch(&key).is_some() {
                self.stats.channels_ended += 1;
                self.detached(r, &key);
                self.wake(r);
            }
        }
        self.admin_streams_end(&key, None);
    }

    /// The fact streams of `node` end at admin worker `at`, or at every one.
    pub(crate) fn admin_streams_end(&self, node: &NodeKey, at: Option<usize>) {
        let identity = agentrun_cp_admin::facts::NodeIdentity {
            node_id: node.node_id.to_string(),
            instance_uid: node.incarnation.uuid(),
        };
        for admin in &self.admins {
            if at.is_none_or(|at| at == admin.index) {
                admin.facts().ended(&identity);
            }
        }
    }

    pub(crate) fn node_timer(&mut self, n: usize, incarnation: InstanceId, timer: NodeTimer) {
        if self.nodes[n].incarnation != incarnation || !self.nodes[n].runs() {
            return;
        }
        let before = self.nodes[n].capacity_revision();
        let now = self.clock.now();
        let outs = self.nodes[n].timer(timer, now);
        self.node_outs(n, outs);
        if self.nodes[n].capacity_revision() != before {
            self.report_soon(n);
        }
    }

    pub(crate) fn channel_msg(&mut self, n: usize, incarnation: InstanceId, msg: ChannelMsg) {
        if self.nodes[n].incarnation != incarnation || !self.nodes[n].reachable() {
            return;
        }
        if !self.reporters.keys().any(|(node, _)| *node == n) {
            // No channel of the node is open: the message went with its channel.
            return;
        }
        let now = self.clock.now();
        let before = self.nodes[n].capacity_revision();
        let outs = match msg {
            ChannelMsg::Ticket(ticket) => self.nodes[n].enqueue_ticket(*ticket, now),
            ChannelMsg::CancelTicket(operation, ticket) => {
                self.nodes[n].cancel_ticket(operation, ticket, now)
            }
            ChannelMsg::Decline(operation, offer) => {
                self.nodes[n].decline_offer(operation, offer, now)
            }
        };
        self.node_outs(n, outs);
        if self.nodes[n].capacity_revision() != before {
            self.report_soon(n);
        }
        self.report_soon(n);
    }

    /// Sends a one-way message to a node over replica `r`'s channel.
    fn channel_send(&mut self, r: usize, key: &NodeKey, msg: ChannelMsg) -> bool {
        if !self.replicas[r].epoch(key).is_some() {
            return false;
        }
        let Some(n) = self.node_for(key) else {
            return true;
        };
        self.stream_send(
            n,
            Stream::ToNode {
                replica: r,
                node: n,
            },
            Event::Channel {
                node: n,
                incarnation: key.incarnation,
                msg,
            },
        );
        true
    }

    // ---- node life

    pub(crate) fn node_silent(&mut self, n: usize, silent: bool) {
        let now = self.clock.now();
        self.nodes[n].set_silent(silent, now);
        self.life_changed(n);
        if silent {
            self.stats.silences += 1;
            self.q.at(
                now.plus(CHANNEL_KEEPALIVE_MS),
                Event::Keepalive {
                    node: n,
                    since: now,
                },
            );
        } else {
            self.flush_held(n);
        }
    }

    pub(crate) fn node_crash(&mut self, n: usize) {
        let now = self.clock.now();
        let key = self.nodes[n].key();
        let lost = self.nodes[n].crash(now);
        self.life_changed(n);
        self.stats.crashes += 1;
        for (sandbox, _) in lost {
            if let Some(life) = self.lives.get_mut(&sandbox)
                && life.ended.is_none()
            {
                life.ended = Some((now, EndReason::Killed));
            }
            self.alive.remove(&sandbox);
            self.killing.remove(&sandbox);
        }
        self.reporters.retain(|(node, _), _| *node != n);
        // Every channel to the node ends.
        for r in 0..self.replicas.len() {
            let Some(epoch) = self.replicas[r].epoch(&key) else {
                continue;
            };
            let generation = self.replicas[r].generation;
            let at = self.stream_at(Stream::ToReplica {
                node: n,
                replica: r,
            });
            self.q.at(
                at,
                Event::ChannelEnded {
                    replica: r,
                    generation,
                    key: key.clone(),
                    epoch,
                },
            );
        }
        self.admin_streams_end(&key, None);
    }

    /// The host is gone for good, and its operator retires its incarnation.
    pub(crate) fn node_leave(&mut self, n: usize) {
        let key = self.nodes[n].key();
        self.node_crash(n);
        self.stats.leaves += 1;
        if self.store.retire_node(&key).is_err() {
            self.stats.registrations_refused += 1;
        }
    }

    pub(crate) fn node_boot(&mut self, n: usize) {
        let now = self.clock.now();
        let incarnation = self.mint_incarnation();
        self.nodes[n].boot(incarnation, now);
        self.life_changed(n);
        // The node registers its new incarnation through an API server; a refused registration
        // is tried again at the next beat.
        if !self.register(n) {
            self.stats.registrations_refused += 1;
        }
        self.q.at(
            now.plus(1),
            Event::Beat {
                node: n,
                incarnation,
            },
        );
    }

    pub(crate) fn node_drain(&mut self, n: usize, draining: bool) {
        let now = self.clock.now();
        if !self.nodes[n].runs() {
            return;
        }
        let outs = self.nodes[n].set_draining(draining, now);
        self.node_outs(n, outs);
        self.report_soon(n);
    }

    // ---- facts

    /// Schedules a change report of node `n`, folding the changes until it goes.
    pub(crate) fn report_soon(&mut self, n: usize) {
        if self.config.reports == Reports::AtBeat || !self.report_due.insert(n) {
            return;
        }
        let incarnation = self.nodes[n].incarnation;
        let now = self.clock.now();
        self.q.at(
            now.plus(REPORT_DEBOUNCE_MS),
            Event::Report {
                node: n,
                incarnation,
            },
        );
    }

    /// A node reports: a change report on each of its channels, and a frame on each admin
    /// worker's stream; a beat also schedules the next beat.
    pub(crate) fn report_node(&mut self, n: usize, incarnation: InstanceId, beat: bool) {
        if !beat {
            self.report_due.remove(&n);
        }
        if self.nodes[n].incarnation != incarnation || !self.nodes[n].runs() {
            return;
        }
        let now = self.clock.now();
        if beat {
            let next = now.plus(self.nodes[n].spec.beat_secs * 1_000);
            self.q.at(
                next,
                Event::Beat {
                    node: n,
                    incarnation,
                },
            );
            // A node whose registration was refused tries again at its beat.
            if self.unregistered.contains(&n) {
                self.register(n);
            }
        }
        let report = self.nodes[n].report(now);
        let key = self.nodes[n].key();
        let channels: Vec<(usize, u64)> = self
            .reporters
            .iter()
            .filter(|((node, _), _)| *node == n)
            .map(|((_, r), (epoch, _))| (*r, *epoch))
            .collect();
        for (r, epoch) in channels {
            let Some((_, reporter)) = self.reporters.get_mut(&(n, r)) else {
                continue;
            };
            let state = reporter.change(&report, &self.catalog);
            if self.replica_misses(r) {
                self.stats.states_missed += 1;
                continue;
            }
            let generation = self.replicas[r].generation;
            self.stream_send(
                n,
                Stream::ToReplica {
                    node: n,
                    replica: r,
                },
                Event::Fact {
                    replica: r,
                    generation,
                    key: key.clone(),
                    epoch,
                    payload: Box::new(FactPayload::state(state)),
                },
            );
        }
        self.admin_frames(n);
    }

    pub(crate) fn resync(&mut self, n: usize, incarnation: InstanceId, r: usize, epoch: u64) {
        if self.nodes[n].incarnation != incarnation || !self.nodes[n].reachable() {
            return;
        }
        let now = self.clock.now();
        let report = self.nodes[n].report(now);
        let key = self.nodes[n].key();
        let Some((held, reporter)) = self.reporters.get_mut(&(n, r)) else {
            return;
        };
        if *held != epoch {
            return;
        }
        let state = reporter.full(&report, &self.catalog);
        let generation = self.replicas[r].generation;
        self.stream_send(
            n,
            Stream::ToReplica {
                node: n,
                replica: r,
            },
            Event::Fact {
                replica: r,
                generation,
                key,
                epoch,
                payload: Box::new(FactPayload::state(state)),
            },
        );
    }

    pub(crate) fn fact(
        &mut self,
        r: usize,
        generation: u64,
        key: NodeKey,
        epoch: u64,
        payload: Box<FactPayload>,
    ) {
        let replica = &mut self.replicas[r];
        if !replica.up || replica.generation != generation || !replica.channel_is(&key, epoch) {
            return;
        }
        let now = self.clock.now();
        // It is read as it arrives, and keeps its node live however long its state waits.
        let first = replica.facts_waiting() == 0;
        let outcome = replica.read_fact(&key, &payload, now);
        self.fact_read(r, &key, epoch, outcome);
        let replica = &mut self.replicas[r];
        if first && replica.facts_waiting() > 0 {
            let at = replica.free_at(now);
            if at > now {
                self.q.at(
                    at,
                    Event::FactsDue {
                        replica: r,
                        generation,
                    },
                );
            } else {
                self.facts_due(r, generation);
            }
        }
    }

    /// The replica's engine let its state go: what nodes stated meanwhile applies.
    pub(crate) fn facts_due(&mut self, r: usize, generation: u64) {
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            return;
        }
        let waiting = self.replicas[r].facts_waiting();
        self.stats.facts_waiting_largest = self.stats.facts_waiting_largest.max(waiting as u64);
        let now = self.clock.now();
        while self.replicas[r].take_facts(now) {
            self.replicas[r].spend(self.config.service.report_us, now);
        }
        self.wake(r);
    }

    fn fact_read(&mut self, r: usize, key: &NodeKey, epoch: u64, outcome: FactOutcome) {
        match outcome {
            FactOutcome::Read => {}
            FactOutcome::Resync => {
                self.stats.resyncs += 1;
                if let Some(n) = self.node_for(key) {
                    self.stream_send(
                        n,
                        Stream::ToNode {
                            replica: r,
                            node: n,
                        },
                        Event::Resync {
                            node: n,
                            incarnation: key.incarnation,
                            replica: r,
                            epoch,
                        },
                    );
                }
            }
            FactOutcome::End => {
                self.stats.channels_ended += 1;
                self.detached(r, key);
                if let Some(n) = self.node_for(key) {
                    self.channel_let_go(n, r);
                }
            }
        }
    }

    // ---- channels

    pub(crate) fn supervise(&mut self, r: usize, generation: u64) {
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            return;
        }
        let now = self.clock.now();
        self.q.at(
            now.plus(1_000),
            Event::Supervise {
                replica: r,
                generation,
            },
        );
        let membership: BTreeSet<NodeKey> = match self.store.registry_call() {
            Ok(snapshot) => snapshot
                .nodes
                .iter()
                .filter(|record| record.admitted)
                .filter_map(|record| Self::key_of_instance(&record.instance))
                .collect(),
            Err(_) => {
                self.stats.membership_unread += 1;
                self.replicas[r].membership.clone()
            }
        };
        let gone = self.replicas[r].set_membership(membership.clone());
        for key in gone {
            self.waits_lose(r, &key);
            if let Some(n) = self.node_of_id(key.node_id.as_str()) {
                self.channel_let_go(n, r);
            }
        }
        for key in membership {
            if self.replicas[r].epoch(&key).is_some()
                || !self.replicas[r].dialing.insert(key.clone())
            {
                continue;
            }
            let Some(n) = self.node_of_id(key.node_id.as_str()) else {
                self.replicas[r].dialing.remove(&key);
                continue;
            };
            let epoch = self.replicas[r].next_epoch;
            self.replicas[r].next_epoch += 1;
            let delay = 2 * self.latency();
            self.q.at(
                now.plus(delay),
                Event::ChannelOpened {
                    replica: r,
                    generation,
                    node: n,
                    incarnation: key.incarnation,
                    epoch,
                },
            );
        }
        self.wake(r);
    }

    pub(crate) fn channel_opened(
        &mut self,
        r: usize,
        generation: u64,
        n: usize,
        incarnation: InstanceId,
        epoch: u64,
    ) {
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            return;
        }
        let key = NodeKey::new(self.nodes[n].node_id.clone(), incarnation);
        let open = self.nodes[n].reachable()
            && self.nodes[n].incarnation == incarnation
            && self.replicas[r].membership.contains(&key);
        if !open {
            // The dial failed; the supervisor dials again at its next tick.
            self.replicas[r].dialing.remove(&key);
            return;
        }
        let now = self.clock.now();
        self.replicas[r].attach(key.clone(), epoch, now);
        let mut reporter = ChannelReporter::new();
        let report = self.nodes[n].report(now);
        let full = reporter.full(&report, &self.catalog);
        self.channel_let_go(n, r);
        self.reporters.insert((n, r), (epoch, reporter));
        let opening = inventory(&self.nodes[n].traits(), &self.catalog);
        let at = self.stream_at(Stream::ToReplica {
            node: n,
            replica: r,
        });
        for payload in [FactPayload::inventory(opening), FactPayload::state(full)] {
            self.q.at(
                at,
                Event::Fact {
                    replica: r,
                    generation,
                    key: key.clone(),
                    epoch,
                    payload: Box::new(payload),
                },
            );
        }
        let outs = self.nodes[n].subscribe(self.replicas[r].scheduler, now);
        self.node_outs(n, outs);
    }

    /// The channel of replica `r` to node `n` is over at the node, if it holds one.
    pub(crate) fn channel_let_go(&mut self, n: usize, r: usize) {
        if self.reporters.remove(&(n, r)).is_none() {
            return;
        }
        let now = self.clock.now();
        let outs = self.nodes[n].unsubscribe(self.replicas[r].scheduler, now);
        self.node_outs(n, outs);
        self.report_soon(n);
    }

    pub(crate) fn channel_ended(&mut self, r: usize, generation: u64, key: &NodeKey, epoch: u64) {
        if !self.replicas[r].up
            || self.replicas[r].generation != generation
            || !self.replicas[r].channel_is(key, epoch)
        {
            return;
        }
        self.stats.channels_ended += 1;
        self.detached(r, key);
        self.wake(r);
    }

    /// The channel to `key` ended: the replica's engine hears, and every wait at the node.
    fn detached(&mut self, r: usize, key: &NodeKey) {
        self.replicas[r].detached(key);
        self.waits_lose(r, key);
    }

    fn waits_lose(&mut self, r: usize, key: &NodeKey) {
        let waiting: Vec<OperationId> = self.replicas[r]
            .collections
            .iter()
            .filter(|(_, c)| c.wait.waits_at().any(|node| node == key))
            .map(|(operation, _)| *operation)
            .collect();
        for operation in waiting {
            self.wait_hears(r, operation, WaitEvent::ChannelEnded { node: key.clone() });
        }
    }

    pub(crate) fn push(
        &mut self,
        r: usize,
        generation: u64,
        key: &NodeKey,
        epoch: u64,
        push: NodePush,
    ) {
        let replica = &self.replicas[r];
        if !replica.up || replica.generation != generation || !replica.channel_is(key, epoch) {
            return;
        }
        let now = self.clock.now();
        self.replicas[r].heard(key, now);
        match push {
            NodePush::Settled(reply) => {
                self.engine_hears(
                    (r, generation),
                    Turned::Event(NodeEvent::Settled {
                        node: key.clone(),
                        reply: *reply,
                    }),
                );
            }
            NodePush::Offer(wire) => {
                let Ok(offer) = convert::offer(&wire) else {
                    return;
                };
                let (operation, offer_id) = (offer.operation, offer.offer_id);
                let event = WaitEvent::Offer {
                    offer: Box::new(offer),
                    at: now,
                };
                if !self.wait_hears(r, operation, event) {
                    // Nobody waits for it: declined, one-way.
                    self.channel_send(r, key, ChannelMsg::Decline(operation, offer_id));
                }
            }
            NodePush::TicketQueued(operation, ticket) => {
                self.wait_hears(r, operation, WaitEvent::Queued { ticket });
            }
            NodePush::TicketRejected(operation, rejection) => {
                self.wait_hears(
                    r,
                    operation,
                    WaitEvent::Rejected {
                        node: key.clone(),
                        ticket: WaitTicketId::parse(&rejection.ticket_id).ok(),
                        rejection: convert::rejection(&rejection, RejectionPhase::TicketAdmission),
                    },
                );
            }
            NodePush::TicketTerminated(operation, ticket, reason) => {
                self.wait_hears(r, operation, WaitEvent::Terminated { ticket, reason });
            }
        }
    }

    // ---- the offer collection

    /// Starts a ticket dispatch: sends each ticket over its node's channel, then waits for the
    /// first valid offer, at most the reprobe time.
    pub(crate) fn start_collection(&mut self, r: usize, effect: Effect) {
        let Effect::Tickets {
            operation,
            dispatch,
            tickets,
            trials,
            redeem,
            reprobe_ms,
        } = effect
        else {
            return;
        };
        let mut wait = OfferWait::new(&tickets, &trials);
        for ticket in &tickets {
            let node = &ticket.parts().node;
            if !self.channel_send(r, node, ChannelMsg::Ticket(Box::new(ticket.clone()))) {
                wait.unsent(node);
            }
        }
        self.stats.ticket_dispatches += 1;
        let now = self.clock.now();
        let left = redeem.not_after().since(now);
        let empty = wait.waits_at().next().is_none();
        self.replicas[r].collections.insert(
            operation,
            Collection {
                dispatch,
                wait,
                redeem,
                redeeming: None,
            },
        );
        if empty {
            self.finish_collection(
                r,
                operation,
                TicketsOutcome::Dropped {
                    refusals: Vec::new(),
                },
            );
            return;
        }
        let generation = self.replicas[r].generation;
        self.q.at(
            now.plus(reprobe_ms.min(left)),
            Event::Reprobe {
                replica: r,
                generation,
                operation,
                dispatch,
            },
        );
    }

    /// Hands `event` to the wait of `operation` and does what it answers, as the worker's
    /// dispatch task does; answers whether anything waits.
    fn wait_hears(&mut self, r: usize, operation: OperationId, event: WaitEvent) -> bool {
        let now = self.clock.now();
        let replica = &mut self.replicas[r];
        let Some(c) = replica
            .collections
            .get_mut(&operation)
            .filter(|c| c.redeeming.is_none())
        else {
            return false;
        };
        let trial = c.wait.trial_ended(&event);
        let step = c.wait.on(event, now);
        if trial.is_some_and(|trial| replica.end_trial(&trial, now)) {
            self.wake(r);
        }
        match step {
            WaitStep::Wait => {}
            WaitStep::Decline { offer, end } => {
                self.channel_send(
                    r,
                    &offer.node,
                    ChannelMsg::Decline(operation, offer.offer_id),
                );
                if let Some(outcome) = end {
                    self.finish_collection(r, operation, *outcome);
                }
            }
            WaitStep::End(outcome) => self.finish_collection(r, operation, *outcome),
            WaitStep::Redeem(offer) => self.redeem(r, operation, offer),
        }
        true
    }

    fn redeem(&mut self, r: usize, operation: OperationId, offer: Box<Offer>) {
        let now = self.clock.now();
        let generation = self.replicas[r].generation;
        let sent = self.replicas[r].epoch(&offer.node).is_some();
        let Some(c) = self.replicas[r].collections.get_mut(&operation) else {
            return;
        };
        let left = c.redeem.not_after().since(now);
        let request = c.redeem.of(&offer, left).filter(|_| sent && left > 0);
        let Some(request) = request else {
            let outcome = c.wait.redeemed(offer, CallOutcome::NotSent);
            self.finish_collection(r, operation, outcome);
            return;
        };
        let dispatch = c.dispatch;
        let timeout = self.call_budget_ms(left);
        let node = offer.node.clone();
        // The engine knows of the attempt before the call leaves.
        self.engine_hears(
            (r, generation),
            Turned::Result(DispatchResult::Redeeming {
                operation,
                dispatch,
                node: node.clone(),
                warm_sandbox: offer.warm_sandbox,
            }),
        );
        let call = self.send_call(
            node.clone(),
            CallKind::Redeem {
                replica: (r, generation),
                operation,
                dispatch,
                offer,
                request: Box::new(request),
            },
            timeout,
        );
        if let Some(c) = self.replicas[r].collections.get_mut(&operation) {
            c.redeeming = Some(call);
        }
        self.attempted(operation, &node);
    }

    fn redeemed(
        &mut self,
        (r, generation): (usize, u64),
        operation: OperationId,
        dispatch: u64,
        offer: Box<Offer>,
        outcome: CallOutcome,
    ) {
        let Some(c) = self.live_collection(r, generation, operation, dispatch) else {
            return;
        };
        let outcome = c.wait.redeemed(offer, outcome);
        self.finish_collection(r, operation, outcome);
    }

    /// The collection of `dispatch`, where the replica that started it still runs.
    fn live_collection(
        &mut self,
        r: usize,
        generation: u64,
        operation: OperationId,
        dispatch: u64,
    ) -> Option<&mut Collection> {
        let replica = &mut self.replicas[r];
        if !replica.up || replica.generation != generation {
            return None;
        }
        replica
            .collections
            .get_mut(&operation)
            .filter(|c| c.dispatch == dispatch)
    }

    pub(crate) fn reprobe(
        &mut self,
        r: usize,
        generation: u64,
        operation: OperationId,
        dispatch: u64,
    ) {
        let Some(c) = self
            .live_collection(r, generation, operation, dispatch)
            .filter(|c| c.redeeming.is_none())
        else {
            return;
        };
        let outcome = c.wait.reprobe();
        self.finish_collection(r, operation, outcome);
    }

    /// The caller left: a collection not redeeming ends `aborted`.
    pub(crate) fn abort_collection(&mut self, r: usize, operation: OperationId) {
        if self.replicas[r]
            .collections
            .get(&operation)
            .is_some_and(|c| c.redeeming.is_none())
        {
            self.finish_collection(r, operation, TicketsOutcome::Aborted);
        }
    }

    /// Ends a collection: the engine hears how, and the tickets left are cancelled.
    fn finish_collection(&mut self, r: usize, operation: OperationId, outcome: TicketsOutcome) {
        let Some(c) = self.replicas[r].collections.remove(&operation) else {
            return;
        };
        let generation = self.replicas[r].generation;
        self.engine_hears(
            (r, generation),
            Turned::Result(DispatchResult::Tickets {
                operation,
                dispatch: c.dispatch,
                outcome,
            }),
        );
        for (node, ticket) in c.wait.close() {
            self.channel_send(r, &node, ChannelMsg::CancelTicket(operation, ticket));
        }
    }

    /// The node's life, for the report.
    pub(crate) fn node_lives(&self) -> (usize, usize, usize) {
        let up = self.nodes.iter().filter(|n| n.life == Life::Up).count();
        let silent = self.nodes.iter().filter(|n| n.life == Life::Silent).count();
        (up, silent, self.nodes.len() - up - silent)
    }
}

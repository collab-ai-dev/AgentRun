//! A simulated node: its ledger decides every admission ("the node decides whether it fits"),
//! it answers the placement verbs a replica sends (direct creates, wait tickets and offers,
//! queries and cancels), keeps idle warm stock, ends sandboxes at their expiry, and states its
//! facts. It answers from memory with no VMM: a start is a timer drawn from the node's failure
//! class.
//!
//! The node returns what it does as [`NodeOut`]s; the simulation carries each one over the
//! network with its delay and its faults.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use agentrun_domain::TicketBounds;
use agentrun_identity::{
    InstanceId, NodeId, NodeTag, OfferId, OperationId, SandboxId, SchedulerInstanceId, TenantId,
    Uuid, WaitTicketId,
};
use agentrun_placement_wire::convert;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    MEMORY, NodeKey, RejectionCode, RejectionPhase, ResourceVector, SANDBOX, TicketTerminalReason,
    UnixMs, VCPU, WaitTicket, WaitTicketParts, WarmKeyText,
};
use serde::{Deserialize, Serialize};

use crate::facts::{NodeReport, NodeTraits, WarmCount};
use crate::rng::SimRng;
use crate::sim::millis;

/// The queue bounds of every simulated node: those of a real one.
pub const BOUNDS: TicketBounds = TicketBounds::DEFAULT;
/// A start shorter than this is answered `ready` on the create's own call; a longer one is
/// answered `creating` and settled by a push.
pub const READY_INLINE_MS: u64 = 50;
/// The advised wait of a busy refusal.
pub const BUSY_RETRY_AFTER_MS: u64 = 500;

/// The start a create carries, as the simulation encodes it in the workload bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    /// The tenant.
    pub tenant: String,
    /// The sandbox's life once it runs, in seconds.
    pub ttl_secs: u64,
    /// The warm key of a stock build, or of the stock a take asks for.
    pub warm_key: Option<String>,
}

impl Start {
    /// The start's bytes.
    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// A start from its bytes.
    pub fn decode(bytes: &[u8]) -> Option<Start> {
        serde_json::from_slice(bytes).ok()
    }
}

/// What a node is built with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeSpec {
    /// vCPUs it sells.
    pub vcpus: u32,
    /// Memory it sells, in MiB.
    pub memory_mib: u64,
    /// Sandboxes it holds at most.
    pub slots: u64,
    /// Its beat, in seconds.
    pub beat_secs: u64,
}

impl NodeSpec {
    /// What the node sells, as a resource vector.
    pub fn allocatable(&self) -> ResourceVector {
        ResourceVector::of(&[
            (MEMORY, self.memory_mib << 20),
            (SANDBOX, self.slots),
            (VCPU, u64::from(self.vcpus) * 1_000),
        ])
        .unwrap_or_default()
    }
}

/// How a node fails: each admitted start draws its outcome and its length from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FailureClass {
    /// Parts per million of starts that fail as a host fault.
    pub host_fault_ppm: u32,
    /// Parts per million of starts that fail as a guest fault.
    pub guest_fault_ppm: u32,
    /// Parts per million of creates refused `node_busy`.
    pub busy_ppm: u32,
    /// The shortest start, in milliseconds.
    pub start_min_ms: u64,
    /// The longest start, in milliseconds.
    pub start_max_ms: u64,
}

impl FailureClass {
    /// A healthy node: starts of 20 to 400 ms, none failing.
    pub const HEALTHY: FailureClass = FailureClass {
        host_fault_ppm: 0,
        guest_fault_ppm: 0,
        busy_ppm: 0,
        start_min_ms: 20,
        start_max_ms: 400,
    };
}

/// How a node that fails every create does so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeFailure {
    /// It refuses each at once: its disk is full, a helper of it died.
    Refuses,
    /// It admits each, and no start ends well.
    FailsAfterAdmission,
    /// It answers none.
    NeverAnswers,
}

/// Whether a node runs, has gone quiet, or is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life {
    /// It runs and its frames and answers arrive.
    Up,
    /// It runs, but nothing it sends arrives and nothing sent to it arrives: a partition.
    Silent,
    /// Its host is down: everything it held is gone.
    Down,
}

/// Where a sandbox stands on its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxState {
    /// Being started.
    Creating,
    /// Running for its tenant.
    Running,
    /// Idle warm stock.
    Idle,
}

/// One sandbox a node holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sandbox {
    /// Its ID.
    pub id: SandboxId,
    /// Its tenant.
    pub tenant: TenantId,
    /// The create that made it, or the take that holds it.
    pub operation: OperationId,
    /// The take that took it, for warm stock a create took.
    pub taken_by: Option<OperationId>,
    /// The replica its create came from.
    pub scheduler: Option<SchedulerInstanceId>,
    /// The room it holds.
    pub request: ResourceVector,
    /// Where it stands.
    pub state: SandboxState,
    /// The warm key of stock.
    pub warm_key: Option<WarmKeyText>,
    /// Its life once it runs.
    pub ttl_ms: u64,
    /// When it was admitted.
    pub admitted_at: UnixMs,
    /// When it became ready.
    pub ready_at: Option<UnixMs>,
    /// When the node ends it; none for idle stock.
    pub expires_at: Option<UnixMs>,
    /// The create's lateness bound.
    pub not_after: UnixMs,
    /// The call waiting for its ready answer, where the start was short.
    pub inline_call: Option<u64>,
    /// Whether its start fails, and how.
    pub fails: Option<wire::FailureClass>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    sandbox: SandboxId,
    reply: wire::CreateReply,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Ticket {
    ticket: WaitTicket,
    offered: Option<OfferId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LiveOffer {
    wire: wire::ReadyOffer,
    operation: OperationId,
    scheduler: SchedulerInstanceId,
    request: ResourceVector,
    tenant: TenantId,
    /// The idle sandbox it holds in place of room.
    stock: Option<SandboxId>,
    expires: UnixMs,
}

/// A timer a node sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeTimer {
    /// A start ends.
    StartDone(SandboxId),
    /// A sandbox reaches its expiry.
    Expire(SandboxId),
    /// An offer's life ends.
    OfferExpire(OfferId),
    /// A ticket's create passed its lateness bound.
    TicketExpire(WaitTicketId),
}

/// What a node does, for the simulation to carry.
#[derive(Clone, Debug, PartialEq)]
pub enum NodeOut {
    /// Answers the call `call` (a direct create or a redeem).
    Reply {
        /// The call.
        call: u64,
        /// The reply.
        reply: wire::CreateReply,
    },
    /// Settles a create answered `creating`, pushed to the replica that sent it.
    Settled {
        /// The replica.
        scheduler: SchedulerInstanceId,
        /// The reply.
        reply: wire::CreateReply,
    },
    /// Offers room for a ticket.
    Offer {
        /// The replica.
        scheduler: SchedulerInstanceId,
        /// The offer.
        offer: wire::ReadyOffer,
    },
    /// Queues a ticket.
    TicketQueued {
        /// The replica.
        scheduler: SchedulerInstanceId,
        /// The operation.
        operation: OperationId,
        /// The ticket.
        ticket: WaitTicketId,
    },
    /// Refuses a ticket.
    TicketRejected {
        /// The replica.
        scheduler: SchedulerInstanceId,
        /// The operation.
        operation: OperationId,
        /// The refusal.
        rejection: wire::Rejection,
    },
    /// Ends a ticket.
    TicketTerminated {
        /// The replica.
        scheduler: SchedulerInstanceId,
        /// The operation.
        operation: OperationId,
        /// The ticket.
        ticket: WaitTicketId,
        /// Why.
        reason: TicketTerminalReason,
    },
    /// Sets a timer.
    Timer {
        /// When it fires.
        at: UnixMs,
        /// What it does.
        timer: NodeTimer,
    },
    /// The node admitted a create: a sandbox exists from now.
    Admitted {
        /// The sandbox.
        sandbox: SandboxId,
        /// Its create.
        operation: OperationId,
        /// Its tenant.
        tenant: TenantId,
        /// Whether it is warm stock.
        warm: bool,
    },
    /// A start ended well: the sandbox runs (or is idle stock).
    Ready {
        /// The sandbox.
        sandbox: SandboxId,
    },
    /// Idle stock was taken by a create.
    Taken {
        /// The sandbox.
        sandbox: SandboxId,
        /// The create that took it.
        operation: OperationId,
    },
    /// A sandbox ended at the node (expiry, kill, failed start, cancel).
    Ended {
        /// The sandbox.
        sandbox: SandboxId,
        /// Its operation.
        operation: OperationId,
        /// Why.
        why: EndReason,
    },
}

/// Why a sandbox ended at its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndReason {
    /// It reached its expiry.
    Expired,
    /// A caller killed it.
    Killed,
    /// Its start failed.
    StartFailed,
    /// Its create was cancelled before it ran.
    Cancelled,
}

/// A simulated node.
#[derive(Debug)]
pub struct SimNode {
    /// Its index in the run.
    pub index: usize,
    /// Its ID.
    pub node_id: NodeId,
    /// Its tag.
    pub tag: NodeTag,
    /// Its incarnation now.
    pub incarnation: InstanceId,
    /// What it is built with.
    pub spec: NodeSpec,
    /// How it fails.
    pub class: FailureClass,
    /// Whether it runs.
    pub life: Life,
    /// How it fails every create it is sent, while it does.
    pub failing: Option<NodeFailure>,
    /// Whether it drains.
    pub draining: bool,
    /// When its life last changed.
    pub life_since: UnixMs,
    /// Incarnations it had, oldest first.
    pub restarts: u64,
    sandboxes: BTreeMap<SandboxId, Sandbox>,
    records: BTreeMap<OperationId, Record>,
    /// Creates and takes whose cancel came before them.
    cancelled: BTreeSet<OperationId>,
    tickets: VecDeque<Ticket>,
    offers: BTreeMap<OfferId, LiveOffer>,
    capacity_revision: u64,
    rng: SimRng,
}

fn reply_of(operation: OperationId, outcome: wire::create_reply::Outcome) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: operation.to_string(),
        outcome: Some(outcome),
    }
}

/// A refusal of `operation`.
pub fn rejection(
    operation: OperationId,
    code: RejectionCode,
    phase: RejectionPhase,
    retry_after_ms: u64,
) -> wire::Rejection {
    wire::Rejection {
        operation_id: operation.to_string(),
        code: convert::wire_rejection_code(code),
        phase: convert::wire_phase(phase),
        detail: String::new(),
        subject: None,
        holdings_revision: 0,
        retry_after_ms,
        ticket_id: String::new(),
    }
}

fn rejected(
    operation: OperationId,
    code: RejectionCode,
    phase: RejectionPhase,
    retry_after_ms: u64,
) -> wire::CreateReply {
    reply_of(
        operation,
        wire::create_reply::Outcome::Rejected(rejection(operation, code, phase, retry_after_ms)),
    )
}

fn failed(
    operation: OperationId,
    class: wire::FailureClass,
    code: wire::NodeErrorCode,
) -> wire::CreateReply {
    reply_of(
        operation,
        wire::create_reply::Outcome::Failed(wire::CreateFailed {
            class: class as i32,
            code: code as i32,
            phase: 0,
            detail: String::new(),
        }),
    )
}

fn accepted(
    operation: OperationId,
    sandbox: &SandboxId,
    capacity_revision: u64,
    ready: bool,
) -> wire::CreateReply {
    let accept = wire::CreateAccepted {
        node_operation_id: format!("sim-{operation}"),
        capacity_revision,
        served_from: wire::ServedFrom::Template as i32,
        sandbox_id: sandbox.to_string(),
        record: if ready {
            br#"{"state":"running"}"#.to_vec()
        } else {
            Vec::new()
        },
    };
    reply_of(
        operation,
        if ready {
            wire::create_reply::Outcome::Ready(accept)
        } else {
            wire::create_reply::Outcome::Creating(accept)
        },
    )
}

/// What an admission asks of the ledger.
struct Admission {
    operation: OperationId,
    scheduler: Option<SchedulerInstanceId>,
    tenant: TenantId,
    request: ResourceVector,
    not_after: UnixMs,
    ttl_ms: u64,
    warm_key: Option<WarmKeyText>,
    call: u64,
}

impl SimNode {
    /// A node of `spec` failing by `class`, up at `now` at incarnation `incarnation`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        index: usize,
        node_id: NodeId,
        tag: NodeTag,
        incarnation: InstanceId,
        spec: NodeSpec,
        class: FailureClass,
        rng: SimRng,
        now: UnixMs,
    ) -> Self {
        SimNode {
            index,
            node_id,
            tag,
            incarnation,
            spec,
            class,
            life: Life::Up,
            failing: None,
            draining: false,
            life_since: now,
            restarts: 0,
            sandboxes: BTreeMap::new(),
            records: BTreeMap::new(),
            cancelled: BTreeSet::new(),
            tickets: VecDeque::new(),
            offers: BTreeMap::new(),
            capacity_revision: 1,
            rng,
        }
    }

    /// The node and its incarnation.
    pub fn key(&self) -> NodeKey {
        NodeKey::new(self.node_id.clone(), self.incarnation)
    }

    /// The traits its inventory states.
    pub fn traits(&self) -> NodeTraits {
        NodeTraits {
            key: self.key(),
            tag: self.tag,
            allocatable: self.spec.allocatable(),
            beat_secs: self.spec.beat_secs,
        }
    }

    /// Whether it runs (silent or not).
    pub fn runs(&self) -> bool {
        self.life != Life::Down
    }

    /// Whether what it sends arrives.
    pub fn reachable(&self) -> bool {
        self.life == Life::Up
    }

    /// The sandboxes it holds.
    pub fn sandboxes(&self) -> impl Iterator<Item = &Sandbox> {
        self.sandboxes.values()
    }

    /// One sandbox it holds.
    pub fn sandbox(&self, id: &SandboxId) -> Option<&Sandbox> {
        self.sandboxes.get(id)
    }

    /// The capacity revision now.
    pub fn capacity_revision(&self) -> u64 {
        self.capacity_revision
    }

    fn committed(&self) -> ResourceVector {
        self.sandboxes
            .values()
            .fold(ResourceVector::new(), |sum, s| {
                sum.checked_add(&s.request).unwrap_or(sum)
            })
    }

    fn offered(&self) -> ResourceVector {
        self.offers.values().fold(ResourceVector::new(), |sum, o| {
            sum.checked_add(&o.request).unwrap_or(sum)
        })
    }

    /// Room neither committed nor offered.
    pub fn free(&self) -> ResourceVector {
        self.spec
            .allocatable()
            .saturating_sub(&self.committed())
            .saturating_sub(&self.offered())
    }

    /// The operation whose offer holds the idle sandbox `id`.
    fn held_for(&self, id: &SandboxId) -> Option<OperationId> {
        self.offers
            .values()
            .find(|offer| offer.stock.as_ref() == Some(id))
            .map(|offer| offer.operation)
    }

    /// The oldest idle sandbox of `(tenant, key)` that no offer but `operation`'s holds.
    fn idle(
        &self,
        tenant: TenantId,
        key: &WarmKeyText,
        operation: OperationId,
    ) -> Option<SandboxId> {
        self.sandboxes
            .values()
            .filter(|s| {
                s.tenant == tenant
                    && s.state == SandboxState::Idle
                    && s.warm_key.as_ref() == Some(key)
                    && self.held_for(&s.id).is_none_or(|held| held == operation)
            })
            .min_by_key(|s| (s.ready_at, s.id))
            .map(|s| s.id)
    }

    fn fits(&self, request: &ResourceVector) -> bool {
        request.fits_in(&self.free())
    }

    /// The state it reports now.
    pub fn report(&self, now: UnixMs) -> NodeReport {
        let mut tenants: BTreeMap<TenantId, ResourceVector> = BTreeMap::new();
        let mut warm: BTreeMap<(TenantId, WarmKeyText), WarmCount> = BTreeMap::new();
        for s in self.sandboxes.values() {
            let held = tenants.entry(s.tenant).or_default();
            *held = held
                .checked_add(&s.request)
                .unwrap_or_else(|_| held.clone());
            if let Some(key) = &s.warm_key
                && s.state != SandboxState::Running
            {
                let count = warm.entry((s.tenant, key.clone())).or_default();
                match s.state {
                    // What an offer holds is not there to take.
                    SandboxState::Idle if self.held_for(&s.id).is_some() => {}
                    SandboxState::Idle => {
                        count.ready += 1;
                        let age = s.ready_at.map_or(0, |at| now.since(at) / 1_000);
                        count.oldest_ready_age_secs =
                            Some(count.oldest_ready_age_secs.map_or(age, |o| o.max(age)));
                    }
                    SandboxState::Creating => count.creating += 1,
                    SandboxState::Running => {}
                }
            }
        }
        NodeReport {
            capacity_revision: self.capacity_revision,
            committed: self.committed(),
            offered: self.offered(),
            tenants,
            warm,
            draining: self.draining,
            queued_tickets: u32::try_from(self.tickets.len()).unwrap_or(u32::MAX),
            live_offers: u32::try_from(self.offers.len()).unwrap_or(u32::MAX),
        }
    }

    fn changed(&mut self) {
        self.capacity_revision += 1;
    }

    fn start_length(&mut self) -> u64 {
        self.rng
            .between(self.class.start_min_ms, self.class.start_max_ms)
    }

    fn admit(&mut self, a: Admission, now: UnixMs, out: &mut Vec<NodeOut>) -> wire::CreateReply {
        let sandbox = SandboxId::create_attempt(a.tenant, a.operation, self.incarnation, self.tag);
        let length = self.start_length();
        let faulty = self.failing == Some(NodeFailure::FailsAfterAdmission);
        let fails = if faulty || self.rng.chance(self.class.host_fault_ppm) {
            Some(wire::FailureClass::HostFault)
        } else if self.rng.chance(self.class.guest_fault_ppm) {
            Some(wire::FailureClass::GuestFault)
        } else {
            None
        };
        let inline = length <= READY_INLINE_MS;
        self.sandboxes.insert(
            sandbox,
            Sandbox {
                id: sandbox,
                tenant: a.tenant,
                operation: a.operation,
                taken_by: None,
                scheduler: a.scheduler,
                request: a.request,
                state: SandboxState::Creating,
                warm_key: a.warm_key,
                ttl_ms: a.ttl_ms,
                admitted_at: now,
                ready_at: None,
                expires_at: None,
                not_after: a.not_after,
                inline_call: inline.then_some(a.call),
                fails,
            },
        );
        self.changed();
        out.push(NodeOut::Admitted {
            sandbox,
            operation: a.operation,
            tenant: a.tenant,
            warm: self
                .sandboxes
                .get(&sandbox)
                .is_some_and(|s| s.warm_key.is_some()),
        });
        out.push(NodeOut::Timer {
            at: now.plus(length),
            timer: NodeTimer::StartDone(sandbox),
        });
        let reply = accepted(a.operation, &sandbox, self.capacity_revision, false);
        self.records.insert(
            a.operation,
            Record {
                sandbox,
                reply: reply.clone(),
            },
        );
        reply
    }

    /// A direct create, answered on `call`.
    pub fn try_create(
        &mut self,
        call: u64,
        request: &wire::TryCreateRequest,
        now: UnixMs,
    ) -> Vec<NodeOut> {
        let mut out = Vec::new();
        let phase = RejectionPhase::DirectCreate;
        let Ok(operation) = OperationId::parse(&request.operation_id) else {
            return out;
        };
        let reject = |code, retry| NodeOut::Reply {
            call,
            reply: rejected(operation, code, phase, retry),
        };
        if request.instance_uid != self.incarnation.to_string()
            || request.node_id != self.node_id.as_str()
        {
            out.push(reject(RejectionCode::NodeIncarnationMismatch, 0));
            return out;
        }
        if let Some(record) = self.records.get(&operation) {
            // A repeated delivery answers what the first one did.
            out.push(NodeOut::Reply {
                call,
                reply: record.reply.clone(),
            });
            return out;
        }
        if self.cancelled.contains(&operation) {
            out.push(reject(RejectionCode::CreateCancelled, 0));
            return out;
        }
        if now.0 > request.not_after_unix_ms {
            out.push(reject(RejectionCode::RequestDeadlineExceeded, 0));
            return out;
        }
        if self.draining {
            out.push(reject(RejectionCode::NodeDraining, 0));
            return out;
        }
        let Some(start) = Start::decode(&request.workload) else {
            out.push(reject(RejectionCode::InvalidRequest, 0));
            return out;
        };
        let (Ok(tenant), Some(resources)) = (
            TenantId::parse(&start.tenant),
            agentrun_fact_wire::convert::resource_vector(request.resource_request.as_ref()).ok(),
        ) else {
            out.push(reject(RejectionCode::InvalidRequest, 0));
            return out;
        };
        match self.failing {
            Some(NodeFailure::Refuses) => {
                out.push(reject(RejectionCode::NodeFault, 0));
                return out;
            }
            Some(NodeFailure::NeverAnswers) => return out,
            Some(NodeFailure::FailsAfterAdmission) | None => {}
        }
        if self.rng.chance(self.class.busy_ppm) {
            out.push(reject(RejectionCode::NodeBusy, BUSY_RETRY_AFTER_MS));
            return out;
        }
        if !self.fits(&resources) {
            out.push(reject(RejectionCode::CapacityUnavailable, 0));
            return out;
        }
        let scheduler = SchedulerInstanceId::parse(&request.scheduler_instance_id).ok();
        let warm_key = start
            .warm_key
            .as_deref()
            .and_then(|k| WarmKeyText::parse(k).ok());
        let reply = self.admit(
            Admission {
                operation,
                scheduler,
                tenant,
                request: resources,
                not_after: UnixMs(request.not_after_unix_ms),
                ttl_ms: start.ttl_secs.saturating_mul(1_000),
                warm_key,
                call,
            },
            now,
            &mut out,
        );
        if !self.answers_inline(operation) {
            out.push(NodeOut::Reply { call, reply });
        }
        out
    }

    fn answers_inline(&self, operation: OperationId) -> bool {
        self.records
            .get(&operation)
            .and_then(|r| self.sandboxes.get(&r.sandbox))
            .is_some_and(|s| s.inline_call.is_some())
    }

    /// Queues a wait ticket; offers room at once where some is free.
    pub fn enqueue_ticket(&mut self, ticket: WaitTicket, now: UnixMs) -> Vec<NodeOut> {
        let mut out = Vec::new();
        let parts = ticket.parts().clone();
        let refuse = |code, retry| NodeOut::TicketRejected {
            scheduler: parts.scheduler,
            operation: parts.operation,
            rejection: wire::Rejection {
                ticket_id: parts.ticket_id.to_string(),
                ..rejection(
                    parts.operation,
                    code,
                    RejectionPhase::TicketAdmission,
                    retry,
                )
            },
        };
        if parts.node != self.key() {
            out.push(refuse(RejectionCode::NodeIncarnationMismatch, 0));
            return out;
        }
        if self.draining {
            out.push(refuse(RejectionCode::NodeDraining, 0));
            return out;
        }
        if now > parts.not_after {
            out.push(refuse(RejectionCode::RequestDeadlineExceeded, 0));
            return out;
        }
        if !parts.request.fits_in(&self.spec.allocatable()) {
            out.push(refuse(RejectionCode::StaticInfeasible, 0));
            return out;
        }
        // A ticket with a live offer waits no longer.
        let waiting = || self.tickets.iter().filter(|t| t.offered.is_none());
        let of_scheduler = waiting()
            .filter(|t| t.ticket.parts().scheduler == parts.scheduler)
            .count();
        let of_tenant = waiting()
            .filter(|t| t.ticket.parts().tenant == parts.tenant)
            .count();
        if waiting().count() >= BOUNDS.tickets as usize
            || of_scheduler >= BOUNDS.tickets_per_scheduler as usize
            || of_tenant >= BOUNDS.tickets_per_tenant as usize
        {
            out.push(refuse(RejectionCode::NodeBusy, BUSY_RETRY_AFTER_MS));
            return out;
        }
        // A ticket of the same operation replaces an older generation's.
        self.end_tickets(
            |held| held.operation == parts.operation,
            TicketTerminalReason::GenerationSuperseded,
            &mut out,
        );
        out.push(NodeOut::Timer {
            at: parts.not_after,
            timer: NodeTimer::TicketExpire(parts.ticket_id),
        });
        out.push(NodeOut::TicketQueued {
            scheduler: parts.scheduler,
            operation: parts.operation,
            ticket: parts.ticket_id,
        });
        self.tickets.push_back(Ticket {
            ticket,
            offered: None,
        });
        self.serve_tickets(now, &mut out);
        out
    }

    /// Offers free room to queued tickets, oldest first.
    fn serve_tickets(&mut self, now: UnixMs, out: &mut Vec<NodeOut>) {
        if self.draining {
            return;
        }
        let mut made = Vec::new();
        for i in 0..self.tickets.len() {
            if self.tickets[i].offered.is_some() {
                continue;
            }
            let parts = self.tickets[i].ticket.parts().clone();
            // Idle stock of the ticket's key serves it and takes no room.
            let stock = parts
                .warm_key
                .as_ref()
                .and_then(|key| self.idle(parts.tenant, key, parts.operation));
            if stock.is_none() && !parts.request.fits_in(&self.free()) {
                continue;
            }
            let offer_id = OfferId::from_uuid(Uuid::from_bytes(self.rng.bytes16()));
            let (life, jitter) = (millis(BOUNDS.offer_ttl), millis(BOUNDS.offer_jitter));
            let ttl = life - jitter + self.rng.below(2 * jitter + 1);
            let wire = wire::ReadyOffer {
                offer_id: offer_id.to_string(),
                offer_fence: self.capacity_revision,
                operation_id: parts.operation.to_string(),
                node_id: self.node_id.to_string(),
                instance_uid: self.incarnation.to_string(),
                resource_digest: agentrun_identity::ContentDigest::of_bytes(
                    &parts.operation.as_bytes()[..],
                )
                .as_bytes()
                .to_vec(),
                generation: parts.generation.get(),
                remaining_ttl_ms: ttl,
                warm_sandbox_id: stock.map_or_else(String::new, |id| id.to_string()),
            };
            self.offers.insert(
                offer_id,
                LiveOffer {
                    wire: wire.clone(),
                    operation: parts.operation,
                    scheduler: parts.scheduler,
                    request: if stock.is_some() {
                        ResourceVector::new()
                    } else {
                        parts.request.clone()
                    },
                    tenant: parts.tenant,
                    stock,
                    expires: now.plus(ttl),
                },
            );
            self.tickets[i].offered = Some(offer_id);
            made.push((offer_id, parts.scheduler, wire, now.plus(ttl)));
        }
        for (offer_id, scheduler, offer, expires) in made {
            out.push(NodeOut::Offer { scheduler, offer });
            out.push(NodeOut::Timer {
                at: expires,
                timer: NodeTimer::OfferExpire(offer_id),
            });
        }
    }

    /// Ends the tickets `which` names with their offers, and tells their schedulers.
    fn end_tickets(
        &mut self,
        which: impl Fn(&WaitTicketParts) -> bool,
        reason: TicketTerminalReason,
        out: &mut Vec<NodeOut>,
    ) {
        for held in std::mem::take(&mut self.tickets) {
            let parts = held.ticket.parts();
            if !which(parts) {
                self.tickets.push_back(held);
                continue;
            }
            if let Some(offer) = held.offered {
                self.offers.remove(&offer);
            }
            out.push(NodeOut::TicketTerminated {
                scheduler: parts.scheduler,
                operation: parts.operation,
                ticket: parts.ticket_id,
                reason,
            });
        }
    }

    /// Ends a ticket its scheduler cancelled.
    pub fn cancel_ticket(
        &mut self,
        operation: OperationId,
        ticket: WaitTicketId,
        now: UnixMs,
    ) -> Vec<NodeOut> {
        let mut out = Vec::new();
        self.end_tickets(
            |held| held.operation == operation && held.ticket_id == ticket,
            TicketTerminalReason::Cancelled,
            &mut out,
        );
        // The room of its offer goes to the next ticket.
        self.serve_tickets(now, &mut out);
        out
    }

    /// How many offers still hold room after their end.
    pub fn offers_past(&self, now: UnixMs) -> usize {
        self.offers.values().filter(|o| o.expires < now).count()
    }

    /// Releases an offer its scheduler declined.
    pub fn decline_offer(
        &mut self,
        operation: OperationId,
        offer: OfferId,
        now: UnixMs,
    ) -> Vec<NodeOut> {
        let mut out = Vec::new();
        if self
            .offers
            .get(&offer)
            .is_some_and(|o| o.operation == operation)
        {
            self.offers.remove(&offer);
            self.end_tickets(
                |held| held.operation == operation,
                TicketTerminalReason::Cancelled,
                &mut out,
            );
            self.serve_tickets(now, &mut out);
        }
        out
    }

    /// Redeems an offer with its create, answered on `call`.
    pub fn create_with_offer(
        &mut self,
        call: u64,
        request: &wire::CreateWithOfferRequest,
        now: UnixMs,
    ) -> Vec<NodeOut> {
        let mut out = Vec::new();
        let phase = RejectionPhase::CreateWithOffer;
        let Some(offer) = request.offer.as_ref() else {
            return out;
        };
        let Ok(operation) = OperationId::parse(&offer.operation_id) else {
            return out;
        };
        if let Some(record) = self.records.get(&operation) {
            out.push(NodeOut::Reply {
                call,
                reply: record.reply.clone(),
            });
            return out;
        }
        if self.cancelled.contains(&operation) {
            out.push(NodeOut::Reply {
                call,
                reply: rejected(operation, RejectionCode::CreateCancelled, phase, 0),
            });
            return out;
        }
        let live = OfferId::parse(&offer.offer_id)
            .ok()
            .and_then(|id| self.offers.get(&id).map(|o| (id, o.clone())));
        let Some((offer_id, live)) = live.filter(|(_, o)| {
            o.operation == operation
                && o.stock.is_none()
                && o.wire.offer_fence == offer.offer_fence
                && o.expires >= now
        }) else {
            out.push(NodeOut::Reply {
                call,
                reply: rejected(operation, RejectionCode::OfferInvalidOrExpired, phase, 0),
            });
            return out;
        };
        self.offers.remove(&offer_id);
        self.tickets
            .retain(|t| t.ticket.parts().operation != operation);
        if now.0 > request.not_after_unix_ms {
            out.push(NodeOut::Reply {
                call,
                reply: rejected(operation, RejectionCode::RequestDeadlineExceeded, phase, 0),
            });
            self.serve_tickets(now, &mut out);
            return out;
        }
        let start = Start::decode(&request.workload);
        let ttl_ms = start
            .as_ref()
            .map_or(0, |s| s.ttl_secs.saturating_mul(1_000));
        let scheduler = SchedulerInstanceId::parse(&request.scheduler_instance_id)
            .ok()
            .or(Some(live.scheduler));
        let reply = self.admit(
            Admission {
                operation,
                scheduler,
                tenant: live.tenant,
                request: live.request,
                not_after: UnixMs(request.not_after_unix_ms),
                ttl_ms,
                warm_key: None,
                call,
            },
            now,
            &mut out,
        );
        if !self.answers_inline(operation) {
            out.push(NodeOut::Reply { call, reply });
        }
        out
    }

    /// Takes the idle sandbox an offer named, answered on `call`.
    pub fn take_warm(
        &mut self,
        call: u64,
        request: &wire::TakeWarmRequest,
        now: UnixMs,
    ) -> Vec<NodeOut> {
        let Ok(operation) = OperationId::parse(&request.operation_id) else {
            return Vec::new();
        };
        if let Some(record) = self.records.get(&operation) {
            return vec![NodeOut::Reply {
                call,
                reply: record.reply.clone(),
            }];
        }
        let phase = RejectionPhase::CreateWithOffer;
        if self.cancelled.contains(&operation) {
            return vec![NodeOut::Reply {
                call,
                reply: rejected(operation, RejectionCode::CreateCancelled, phase, 0),
            }];
        }
        let asked = Start::decode(&request.take).and_then(|take| {
            Some((
                TenantId::parse(&take.tenant).ok()?,
                WarmKeyText::parse(&take.warm_key?).ok()?,
                take.ttl_secs.saturating_mul(1_000),
            ))
        });
        let Some((tenant, key, ttl_ms)) = asked else {
            return vec![NodeOut::Reply {
                call,
                reply: rejected(operation, RejectionCode::InvalidRequest, phase, 0),
            }];
        };
        let still = self
            .idle(tenant, &key, operation)
            .filter(|id| id.to_string() == request.sandbox_id);
        let mut out = Vec::new();
        self.offers
            .retain(|_, offer| offer.operation != operation || offer.stock.is_none());
        self.tickets
            .retain(|t| t.ticket.parts().operation != operation);
        let reply = match still {
            Some(_) => {
                let (taken, outs) = self.take(tenant, &key, operation, ttl_ms, now);
                out.extend(outs);
                taken.map(|id| accepted(operation, &id, self.capacity_revision, true))
            }
            None => None,
        };
        let reply = match (reply, still) {
            (Some(reply), Some(sandbox)) => {
                self.records.insert(
                    operation,
                    Record {
                        sandbox,
                        reply: reply.clone(),
                    },
                );
                reply
            }
            _ => wire::CreateReply {
                operation_id: operation.to_string(),
                outcome: Some(wire::create_reply::Outcome::NoWarm(wire::TakeNoWarm {
                    stock_held: false,
                })),
            },
        };
        self.changed();
        self.serve_tickets(now, &mut out);
        out.push(NodeOut::Reply { call, reply });
        out
    }

    /// What the node knows of an operation.
    pub fn query(&self, operation: OperationId) -> Option<wire::CreateReply> {
        self.records.get(&operation).map(|r| r.reply.clone())
    }

    /// Ends an attempt the replica let go: a start not finished ends; a ready one stays.
    pub fn cancel_create(
        &mut self,
        operation: OperationId,
        now: UnixMs,
    ) -> (agentrun_cp_placement::client::CancelAnswer, Vec<NodeOut>) {
        use agentrun_cp_placement::client::CancelAnswer;
        let mut out = Vec::new();
        let Some(record) = self.records.get(&operation).cloned() else {
            // A delivery still under way is refused.
            self.cancelled.insert(operation);
            return (CancelAnswer::Ended, out);
        };
        match self.sandboxes.get(&record.sandbox).map(|s| s.state) {
            Some(SandboxState::Creating) => {
                if let Some(s) = self.sandboxes.remove(&record.sandbox) {
                    out.push(NodeOut::Ended {
                        sandbox: s.id,
                        operation,
                        why: EndReason::Cancelled,
                    });
                }
                if let Some(r) = self.records.get_mut(&operation) {
                    r.reply = failed(
                        operation,
                        wire::FailureClass::Refused,
                        wire::NodeErrorCode::Cancelled,
                    );
                }
                self.changed();
                self.serve_tickets(now, &mut out);
                (CancelAnswer::Ended, out)
            }
            Some(SandboxState::Running | SandboxState::Idle) => (CancelAnswer::Ready, out),
            None => {
                // The sandbox ran and ended, or its start failed: nothing to end.
                let ready = matches!(
                    record.reply.outcome,
                    Some(wire::create_reply::Outcome::Ready(_))
                );
                (
                    if ready {
                        CancelAnswer::Ready
                    } else {
                        CancelAnswer::Ended
                    },
                    out,
                )
            }
        }
    }

    /// Kills a sandbox (its tenant deleted it, or a replica found it a stray).
    pub fn kill(&mut self, sandbox: &SandboxId, now: UnixMs) -> Vec<NodeOut> {
        let mut out = Vec::new();
        if let Some(s) = self.sandboxes.remove(sandbox) {
            out.push(NodeOut::Ended {
                sandbox: s.id,
                operation: s.operation,
                why: EndReason::Killed,
            });
            self.changed();
            self.serve_tickets(now, &mut out);
        }
        out
    }

    /// Kills idle stock by ID, only while it is still unclaimed idle stock.
    pub fn kill_idle(
        &mut self,
        tenant: TenantId,
        sandbox: &SandboxId,
        now: UnixMs,
    ) -> (WarmKill, Vec<NodeOut>) {
        match self.sandboxes.get(sandbox) {
            None => (WarmKill::NotFound, Vec::new()),
            Some(s) if s.tenant != tenant => (WarmKill::NotFound, Vec::new()),
            Some(s) if s.state != SandboxState::Idle => (WarmKill::Taken, Vec::new()),
            Some(_) if self.held_for(sandbox).is_some() => (WarmKill::HeldForOffer, Vec::new()),
            Some(_) => (WarmKill::Killed, self.kill(sandbox, now)),
        }
    }

    /// Takes one idle sandbox of `(tenant, key)` for `operation`: it runs for its tenant from now.
    pub fn take(
        &mut self,
        tenant: TenantId,
        key: &WarmKeyText,
        operation: OperationId,
        ttl_ms: u64,
        now: UnixMs,
    ) -> (Option<SandboxId>, Vec<NodeOut>) {
        let mut out = Vec::new();
        // A take is idempotent by its operation: asked again, it answers what it took.
        if let Some(taken) = self
            .sandboxes
            .values()
            .find(|s| s.taken_by == Some(operation))
        {
            return (Some(taken.id), out);
        }
        let Some(id) = self.idle(tenant, key, operation) else {
            return (None, out);
        };
        if let Some(s) = self.sandboxes.get_mut(&id) {
            s.state = SandboxState::Running;
            s.operation = operation;
            s.taken_by = Some(operation);
            s.warm_key = None;
            s.ttl_ms = ttl_ms;
            let expires = now.plus(ttl_ms);
            s.expires_at = Some(expires);
            out.push(NodeOut::Taken {
                sandbox: id,
                operation,
            });
            out.push(NodeOut::Timer {
                at: expires,
                timer: NodeTimer::Expire(id),
            });
        }
        self.changed();
        (Some(id), out)
    }

    /// The sandbox `operation` left here: one it created before one it took, as a node reads its
    /// records.
    pub fn disposition(&self, operation: OperationId) -> Option<SandboxId> {
        let created = self
            .sandboxes
            .values()
            .find(|s| s.operation == operation && s.taken_by.is_none());
        created
            .or_else(|| {
                self.sandboxes
                    .values()
                    .find(|s| s.taken_by == Some(operation))
            })
            .map(|s| s.id)
    }

    /// Idle stock of `(tenant, key)`: each sandbox and its age.
    pub fn idle_stock(&self, tenant: TenantId, key: &str, now: UnixMs) -> Vec<(SandboxId, u64)> {
        self.sandboxes
            .values()
            .filter(|s| {
                s.tenant == tenant
                    && s.state == SandboxState::Idle
                    && s.warm_key.as_ref().is_some_and(|k| k.as_str() == key)
            })
            .map(|s| (s.id, s.ready_at.map_or(0, |at| now.since(at) / 1_000)))
            .collect()
    }

    /// A timer fires.
    pub fn timer(&mut self, timer: NodeTimer, now: UnixMs) -> Vec<NodeOut> {
        let mut out = Vec::new();
        match timer {
            NodeTimer::StartDone(id) => self.start_done(id, now, &mut out),
            NodeTimer::Expire(id) => {
                if self
                    .sandboxes
                    .get(&id)
                    .is_some_and(|s| s.expires_at.is_some_and(|at| at <= now))
                    && let Some(s) = self.sandboxes.remove(&id)
                {
                    out.push(NodeOut::Ended {
                        sandbox: s.id,
                        operation: s.operation,
                        why: EndReason::Expired,
                    });
                    self.changed();
                    self.serve_tickets(now, &mut out);
                }
            }
            NodeTimer::OfferExpire(id) => {
                if self.offers.get(&id).is_some_and(|o| o.expires <= now) {
                    self.offers.remove(&id);
                    for t in self.tickets.iter_mut() {
                        if t.offered == Some(id) {
                            t.offered = None;
                        }
                    }
                    self.serve_tickets(now, &mut out);
                }
            }
            NodeTimer::TicketExpire(id) => {
                self.end_tickets(
                    |held| held.ticket_id == id && held.not_after <= now,
                    TicketTerminalReason::TicketExpired,
                    &mut out,
                );
                self.serve_tickets(now, &mut out);
            }
        }
        out
    }

    fn start_done(&mut self, id: SandboxId, now: UnixMs, out: &mut Vec<NodeOut>) {
        let Some(s) = self.sandboxes.get(&id).cloned() else {
            return;
        };
        if s.state != SandboxState::Creating {
            return;
        }
        let failure = match s.fails {
            Some(class) => Some((
                class,
                if class == wire::FailureClass::HostFault {
                    wire::NodeErrorCode::VmmFailed
                } else {
                    wire::NodeErrorCode::GuestNotReady
                },
            )),
            None if now > s.not_after => Some((
                wire::FailureClass::Refused,
                wire::NodeErrorCode::BudgetExhausted,
            )),
            None => None,
        };
        let reply = match failure {
            Some((class, code)) => {
                self.sandboxes.remove(&id);
                out.push(NodeOut::Ended {
                    sandbox: id,
                    operation: s.operation,
                    why: EndReason::StartFailed,
                });
                self.changed();
                self.serve_tickets(now, out);
                failed(s.operation, class, code)
            }
            None => {
                let expires = (s.warm_key.is_none()).then(|| now.plus(s.ttl_ms));
                if let Some(entry) = self.sandboxes.get_mut(&id) {
                    entry.state = if s.warm_key.is_some() {
                        SandboxState::Idle
                    } else {
                        SandboxState::Running
                    };
                    entry.ready_at = Some(now);
                    entry.expires_at = expires;
                }
                if let Some(at) = expires {
                    out.push(NodeOut::Timer {
                        at,
                        timer: NodeTimer::Expire(id),
                    });
                }
                out.push(NodeOut::Ready { sandbox: id });
                if s.warm_key.is_some() {
                    // A ticket of its key may wait for it.
                    self.serve_tickets(now, out);
                }
                accepted(s.operation, &id, self.capacity_revision, true)
            }
        };
        if let Some(record) = self.records.get_mut(&s.operation) {
            record.reply = reply.clone();
        }
        match s.inline_call {
            Some(call) => out.push(NodeOut::Reply { call, reply }),
            None => {
                if let Some(scheduler) = s.scheduler {
                    out.push(NodeOut::Settled { scheduler, reply });
                }
            }
        }
    }

    /// The host died: everything the node held is gone.
    pub fn crash(&mut self, now: UnixMs) -> Vec<(SandboxId, OperationId)> {
        let lost = self
            .sandboxes
            .values()
            .map(|s| (s.id, s.operation))
            .collect();
        self.sandboxes.clear();
        self.records.clear();
        self.cancelled.clear();
        self.tickets.clear();
        self.offers.clear();
        self.life = Life::Down;
        self.life_since = now;
        lost
    }

    /// The host boots again with a new incarnation and an empty ledger.
    pub fn boot(&mut self, incarnation: InstanceId, now: UnixMs) {
        self.incarnation = incarnation;
        self.life = Life::Up;
        self.life_since = now;
        self.draining = false;
        self.restarts += 1;
        self.capacity_revision = 1;
    }

    /// The node goes quiet, or speaks again.
    pub fn set_silent(&mut self, silent: bool, now: UnixMs) {
        if self.life == Life::Down {
            return;
        }
        let life = if silent { Life::Silent } else { Life::Up };
        if life != self.life {
            self.life = life;
            self.life_since = now;
        }
    }

    /// The node stops admitting (a drain) or opens again.
    pub fn set_draining(&mut self, draining: bool, now: UnixMs) -> Vec<NodeOut> {
        let mut out = Vec::new();
        self.draining = draining;
        if draining {
            self.end_tickets(|_| true, TicketTerminalReason::NodeDraining, &mut out);
        } else {
            self.serve_tickets(now, &mut out);
        }
        self.changed();
        out
    }
}

/// How a kill of idle stock ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WarmKill {
    /// It was killed.
    Killed,
    /// It was taken (or is no longer idle).
    Taken,
    /// An offer holds it.
    HeldForOffer,
    /// The node does not hold it.
    NotFound,
}

#[cfg(test)]
#[path = "node.test.rs"]
mod tests;

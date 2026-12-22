//! The placement engine of a scheduler replica: its operation table, its turns and rounds, and
//! what it does with each answer. The engine performs no I/O and waits for nothing: it is
//! handed the instant, the node view, the fault board and the in-flight account, and it answers
//! effects (calls to make, tickets to send, callers to answer) that the worker carries out.
//!
//! A round ends what nodes that left the membership held, settles the local charges a report
//! reached, forgets old terminal operations, reconciles attempts whose end it waits for (passes
//! over those at lost nodes, gives up on those past their deadline, asks about the rest), sends
//! due cancels, takes the node list, reads live headroom and usage, asks the fairness for grants,
//! ends what no node holds, and starts one dispatch per grant: a direct `TryCreate` to the best
//! immediate candidate, or wait tickets.
//!
//! What the engine waits for is filed by what ends the wait (`track`), so a round costs what is
//! due and not what is held. One operation's failure ends that operation and nothing else.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound;
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::{InternalCode, OperationKind, PublicAnswer, PublicCode};
use agentrun_identity::{
    ContentDigest, OperationId, SandboxId, SchedulerInstanceId, TenantId, Uuid, WaitTicketId,
};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    AdmissionGeneration, AdmissionGrant, Answer, AttemptKnowledge, AttemptSummary, Candidate,
    ChargeEvent, ChargePhase, CreateDemand, DomainId, EnqueueRefusal, FORGET_TERMINAL_AFTER_MS,
    FailureClass, FairScheduler, Gate, MEMORY, Mechanism, MechanismInput, NodeErrorCode, NodeKey,
    OperationState, PlacementConstraints, PlacementSettings, QUEUE_LOAD_LIMIT, QueuedCreate,
    RECONCILE_PER_ROUND, Refusal, RefusalQuery, RejectionCode, RejectionPhase, ResourceMeaning,
    ResourceVector, RetryDecision, Round, Selection, ShapeDigest, Standing, Subject, TenantTerms,
    UnixMs, Unplaced, VCPU, WaitTicket, WaitTicketParts, WarmKeyText, WorkloadDigest, mechanism,
    shape_digest, workload_digest,
};
use ahash::AHashMap;
use snafu::ResultExt;

use crate::acquisition::Acquisition;
use crate::board::FaultBoard;
use crate::claims::InFlightClaims;
use crate::client::{CallOutcome, CancelAnswer};
use crate::error::{Result, SchedulingSnafu, WireSnafu};
use crate::metrics::{
    AttemptResult, Mechanism as SentBy, OperationsIn, PLACEMENT_METRICS, PassedOver, Requeue, Step,
    StrayReason,
};
use crate::redeem::Redeem;
use crate::sample::{Lookup, Probe, census, sample};
use crate::track::{Filed, Track};
use crate::view::NodeView;
use agentrun_placement_wire::convert::{self, NodeRejection, NodeReply, Offer};

/// The longest backoff between two cancels of one attempt.
pub const CANCEL_BACKOFF_MAX_MS: u64 = 2_000;

/// The first backoff between two cancels of one attempt.
pub const CANCEL_BACKOFF_MIN_MS: u64 = 200;

/// How often a node is asked about an attempt whose end has not been heard, and how long after a
/// node took a create it is asked first: most creates end before that and are never asked about.
pub const QUERY_INTERVAL_MS: u64 = 1_000;

/// How long a cancel is repeated past the instant from which its node refuses to begin the
/// create, or past its first send where that is later.
pub const CANCEL_GRACE_MS: u64 = 5_000;

/// One create to place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceRequest {
    /// The operation.
    pub operation: OperationId,
    /// The tenant charged.
    pub tenant: TenantId,
    /// When the API server received it.
    pub arrival: UnixMs,
    /// The original request deadline; it never moves.
    pub not_after: UnixMs,
    /// The normalized resources.
    pub request: ResourceVector,
    /// What each resource means.
    pub meanings: Vec<ResourceMeaning>,
    /// What the node must present.
    pub constraints: PlacementConstraints,
    /// The encoded start, carried byte for byte.
    pub workload: Vec<u8>,
    /// What it has to do with idle stock.
    pub kind: CreateKind,
}

/// What a create has to do with idle stock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateKind {
    /// A sandbox a caller waits for.
    Create {
        /// The idle stock that may serve it in place of a start.
        stock: Option<StockTake>,
    },
    /// Stock built ahead of its takes: sent once, to the node that holds least of it, while
    /// nothing says that room is scarce, and declined otherwise. It never waits.
    Build {
        /// Its key.
        key: WarmKeyText,
    },
}

/// The idle stock that may serve a create, and the take that asks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockTake {
    /// The key of the stock.
    pub key: WarmKeyText,
    /// The encoded take, carried byte for byte.
    pub take: Vec<u8>,
}

impl PlaceRequest {
    /// The key of a build of stock.
    pub fn build_key(&self) -> Option<&WarmKeyText> {
        match &self.kind {
            CreateKind::Build { key } => Some(key),
            CreateKind::Create { .. } => None,
        }
    }

    /// The stock that may serve a caller's create.
    pub fn stock(&self) -> Option<&StockTake> {
        match &self.kind {
            CreateKind::Create { stock } => stock.as_ref(),
            CreateKind::Build { .. } => None,
        }
    }
}

/// A placed sandbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The operation.
    pub operation: OperationId,
    /// The node and incarnation that runs it.
    pub node: NodeKey,
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The node's sandbox record.
    pub record: Vec<u8>,
    /// The admission that placed it.
    pub generation: AdmissionGeneration,
    /// It was idle stock, which an offer named and a take handed over.
    pub from_stock: bool,
}

/// Why a create was not placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The tenant has its most operations queued.
    QueueFull,
    /// The tenant is at its running limit.
    QuotaExceeded,
    /// No node can ever take it.
    Unsupported,
    /// Every feasible node was tried.
    Unplaced(Unplaced),
    /// A node failed it.
    Failed {
        /// The class.
        class: FailureClass,
        /// The node's code.
        code: NodeErrorCode,
    },
    /// It was refused for good: by a node, or by the engine for a request no node runs.
    Rejected {
        /// The code, as read in the phase it arrived in.
        code: RejectionCode,
        /// What the refusal says: the node's detail, which names a code its phase rewrote, or
        /// why the engine refused the request.
        detail: String,
    },
    /// Its deadline passed.
    DeadlineExceeded,
    /// The caller let it go.
    Cancelled,
    /// The same operation is already placed.
    Duplicate,
}

/// A create that was not placed: why, and the attempt ledger, every node an attempt of it was
/// dispatched to, in dispatch order. A caller names each attempt's sandbox from it, so a failed
/// create (an ambiguous one above all) lists every sandbox it may have left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unplaceable {
    /// Why it was not placed.
    pub reason: Reason,
    /// The nodes its attempts went to, each once, in dispatch order.
    pub attempts: Vec<NodeKey>,
    /// The sandboxes of idle stock its takes asked for and may have left it: they carry an ID of
    /// their own, not one a create derives at its node.
    pub taken: Vec<SandboxId>,
}

impl Unplaceable {
    /// A create refused before any attempt.
    pub fn before_any_attempt(reason: Reason) -> Self {
        Unplaceable {
            reason,
            attempts: Vec::new(),
            taken: Vec::new(),
        }
    }

    /// The public answer of the reason.
    pub fn public_answer(&self) -> PublicAnswer {
        self.reason.public_answer()
    }

    /// Whether the create left no sandbox for sure: it sent nothing, or every attempt it sent
    /// ended. Only then is its quota charge given back. An ambiguous end names no attempt where
    /// the engine stopped before it could say.
    pub fn leaves_no_sandbox(&self) -> bool {
        match &self.reason {
            Reason::Unplaced(Unplaced::OutcomeAmbiguous)
            | Reason::Failed {
                class: FailureClass::Ambiguous,
                ..
            } => false,
            Reason::Cancelled => self.attempts.is_empty(),
            _ => true,
        }
    }
}

impl From<Reason> for Unplaceable {
    fn from(reason: Reason) -> Self {
        Unplaceable::before_any_attempt(reason)
    }
}

impl Reason {
    /// The engine's own refusal of a request no node runs, for `detail`.
    pub fn rejected(detail: impl Into<String>) -> Self {
        Reason::Rejected {
            code: RejectionCode::InvalidRequest,
            detail: detail.into(),
        }
    }

    /// The public answer of the reason.
    pub fn public_answer(&self) -> PublicAnswer {
        let internal = |code: InternalCode| {
            code.public_answer(OperationKind::Create)
                .unwrap_or_else(|| PublicCode::Internal.answer())
        };
        match self {
            Reason::QueueFull => PublicCode::RateLimited.answer(),
            Reason::QuotaExceeded => PublicCode::QuotaExceeded.answer(),
            Reason::Unsupported => PublicCode::UnsupportedCombination.answer(),
            Reason::Unplaced(Unplaced::OutcomeAmbiguous) => {
                PublicCode::CreateOutcomeAmbiguous.answer()
            }
            Reason::Unplaced(Unplaced::SnapshotNotReady) => PublicCode::SnapshotNotReady.answer(),
            Reason::Unplaced(Unplaced::Internal) => PublicCode::Internal.answer(),
            Reason::Unplaced(Unplaced::HostFaults | Unplaced::NoCapacity)
            | Reason::DeadlineExceeded
            | Reason::Cancelled => PublicCode::CapacityUnavailable.answer(),
            Reason::Failed {
                class: FailureClass::GuestFault,
                ..
            } => PublicCode::SandboxNotReady.answer(),
            Reason::Failed {
                class: FailureClass::Ambiguous,
                ..
            } => PublicCode::CreateOutcomeAmbiguous.answer(),
            Reason::Failed { code, .. } => internal(node_internal(*code)),
            Reason::Rejected { .. } => PublicCode::InvalidRequest.answer(),
            Reason::Duplicate => PublicCode::IdempotencyConflict.answer(),
        }
    }
}

fn node_internal(code: NodeErrorCode) -> InternalCode {
    match code {
        NodeErrorCode::InvalidRequest => InternalCode::InvalidRequest,
        NodeErrorCode::Unsupported => InternalCode::Unsupported,
        NodeErrorCode::NodeInfeasible => InternalCode::NodeInfeasible,
        NodeErrorCode::CapacityUnavailable => InternalCode::CapacityUnavailable,
        NodeErrorCode::ArtifactUnavailable => InternalCode::ArtifactUnavailable,
        NodeErrorCode::RemoteUnavailable => InternalCode::RemoteUnavailable,
        NodeErrorCode::NetworkUnavailable => InternalCode::NetworkUnavailable,
        NodeErrorCode::BackingFailed => InternalCode::BackingFailed,
        NodeErrorCode::StoreFailed => InternalCode::StoreFailed,
        NodeErrorCode::VmmFailed => InternalCode::VmmFailed,
        NodeErrorCode::GuestNotReady => InternalCode::GuestNotReady,
        NodeErrorCode::StartFailed => InternalCode::StartFailed,
        NodeErrorCode::BudgetExhausted => InternalCode::BudgetExhausted,
        NodeErrorCode::Cancelled => InternalCode::Cancelled,
        NodeErrorCode::Conflict => InternalCode::Conflict,
        NodeErrorCode::Ambiguous => InternalCode::Ambiguous,
    }
}

/// What a caller gets.
pub type Outcome = std::result::Result<Placed, Unplaceable>;

/// What the worker does for the engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Send a direct create; answer [`DispatchResult::Direct`].
    TryCreate {
        /// The operation.
        operation: OperationId,
        /// The dispatch the answer belongs to.
        dispatch: u64,
        /// The node.
        node: NodeKey,
        /// The request.
        request: Box<wire::TryCreateRequest>,
    },
    /// Send wait tickets and collect the first valid offer; answer
    /// [`DispatchResult::Tickets`].
    Tickets {
        /// The operation.
        operation: OperationId,
        /// The dispatch the answer belongs to.
        dispatch: u64,
        /// One ticket per node.
        tickets: Vec<WaitTicket>,
        /// What redeems the offer.
        redeem: Arc<Redeem>,
        /// How long the tickets may bring no offer.
        reprobe_ms: u64,
    },
    /// Ask a node what it knows of an operation; answer [`NodeEvent::Query`].
    Query {
        /// The node.
        node: NodeKey,
        /// The operation.
        operation: OperationId,
    },
    /// End an attempt at a node; answer [`NodeEvent::Cancelled`].
    Cancel {
        /// The node.
        node: NodeKey,
        /// The operation.
        operation: OperationId,
        /// The tenant.
        tenant: TenantId,
    },
    /// Stop a dispatch in flight: the caller let the operation go.
    Abort {
        /// The operation.
        operation: OperationId,
    },
    /// A ready sandbox the operation went on without: a stray to kill.
    Stray {
        /// The node.
        node: NodeKey,
        /// The operation.
        operation: OperationId,
        /// The sandbox.
        sandbox: SandboxId,
    },
    /// Answer the caller.
    Settle {
        /// The operation.
        operation: OperationId,
        /// The answer.
        outcome: Outcome,
    },
}

/// How the tickets of a dispatch ended.
#[derive(Debug)]
pub enum TicketsOutcome {
    /// An offer was redeemed: the reply of `CreateWithOffer`, or of the `TakeWarm` of the sandbox
    /// it names.
    Redeemed {
        /// The offer.
        offer: Box<Offer>,
        /// The reply.
        outcome: CallOutcome,
        /// Ticket refusals met on the way.
        refusals: Vec<(NodeKey, NodeRejection)>,
    },
    /// A node committed a create for its ticket on its own.
    Committed {
        /// The node.
        node: NodeKey,
        /// The reply.
        reply: wire::CreateReply,
        /// Ticket refusals met on the way.
        refusals: Vec<(NodeKey, NodeRejection)>,
    },
    /// Every ticket was refused or ended.
    Dropped {
        /// The refusals.
        refusals: Vec<(NodeKey, NodeRejection)>,
    },
    /// No offer came within the reprobe time.
    Reprobe {
        /// Ticket refusals met on the way.
        refusals: Vec<(NodeKey, NodeRejection)>,
    },
    /// The dispatch was aborted.
    Aborted,
}

/// What a dispatch found.
#[derive(Debug)]
pub enum DispatchResult {
    /// A direct create's answer.
    Direct {
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// The node.
        node: NodeKey,
        /// The answer.
        outcome: CallOutcome,
    },
    /// An offer is about to be redeemed: told before the call leaves, so the attempt is known
    /// while its answer is out. The dispatch's end follows.
    Redeeming {
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// The node of the offer.
        node: NodeKey,
        /// The sandbox of an offer of warm stock.
        warm_sandbox: Option<SandboxId>,
    },
    /// How wait tickets ended.
    Tickets {
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// The end.
        outcome: TicketsOutcome,
    },
}

/// What a node said outside a dispatch.
#[derive(Debug)]
pub enum NodeEvent {
    /// The end of a create this replica sent.
    Settled {
        /// The node.
        node: NodeKey,
        /// The reply.
        reply: wire::CreateReply,
    },
    /// The answer to a query.
    Query {
        /// The node.
        node: NodeKey,
        /// The operation.
        operation: OperationId,
        /// What the node knows; an error when it did not answer.
        answer: Result<Option<wire::CreateReply>>,
    },
    /// The answer to a cancel.
    Cancelled {
        /// The node.
        node: NodeKey,
        /// The operation.
        operation: OperationId,
        /// How it ended; an error when the node did not answer.
        answer: Result<CancelAnswer>,
    },
    /// The node's channel ended and no dial has brought it back.
    Detached {
        /// The node.
        node: NodeKey,
    },
    /// The node's channel opened.
    Attached {
        /// The node.
        node: NodeKey,
    },
}

/// What the engine reads and moves besides its own state.
#[derive(Debug)]
pub struct Context<'a> {
    /// The node view.
    pub view: &'a mut NodeView,
    /// The fault board.
    pub board: &'a FaultBoard,
    /// The in-flight account.
    pub claims: &'a InFlightClaims,
}

#[derive(Clone, Debug)]
struct Attempt {
    node: NodeKey,
    /// The admission it was sent under: only the attempt of the operation's current grant moves
    /// the operation's local charge.
    generation: AdmissionGeneration,
    sent_at: UnixMs,
    knowledge: AttemptKnowledge,
    /// The sandbox it names: the node's answer, else the ID the attempt derives at its node.
    sandbox: Option<SandboxId>,
    /// The node took the create (`creating`) and its end has not been heard.
    creating: bool,
    query_due: Option<UnixMs>,
    /// When the question now out was sent.
    asked_at: Option<UnixMs>,
    /// When the last question was sent, where no answer to it came.
    unanswered_at: Option<UnixMs>,
    cancel_due: Option<UnixMs>,
    /// Past this the cancel lapses; none until it was sent.
    cancel_until: Option<UnixMs>,
    cancel_backoff_ms: u64,
    /// No answer to its cancel came for as long as the node could act on it.
    lapsed: bool,
    /// Its node was silent when its cancel lapsed: it is told once it speaks again.
    unheard: bool,
    /// The operation went on without it: its node was lost or withdrawn, its node has no record
    /// of it, or it outlived its deadline.
    passed_over: bool,
    /// Its ready sandbox was reported a stray.
    strayed: bool,
    /// What became of it is known for certain: refused, failed, cancelled, its sandbox the
    /// caller's or a stray to kill, or dead with its host. Until then a sandbox may exist.
    ended: bool,
    /// The phase its node answers it in, then and later: the create's settlement and the
    /// answer to a query about it are read in it.
    phase: RejectionPhase,
    /// It takes idle stock and starts nothing.
    takes_stock: bool,
}

impl Attempt {
    fn new(
        node: NodeKey,
        generation: AdmissionGeneration,
        sandbox: Option<SandboxId>,
        phase: RejectionPhase,
        now: UnixMs,
    ) -> Self {
        Attempt {
            node,
            generation,
            sent_at: now,
            phase,
            takes_stock: false,
            knowledge: AttemptKnowledge::Sent,
            sandbox,
            creating: false,
            query_due: None,
            asked_at: None,
            unanswered_at: None,
            cancel_due: None,
            cancel_until: None,
            cancel_backoff_ms: CANCEL_BACKOFF_MIN_MS,
            lapsed: false,
            unheard: false,
            passed_over: false,
            strayed: false,
            ended: false,
        }
    }

    /// Its call is out and has no answer yet.
    fn is_sent(&self) -> bool {
        !self.ended && !self.passed_over && self.knowledge == AttemptKnowledge::Sent
    }

    /// A create with no end the engine still waits for: its outcome is unknown, or its node took
    /// it and its end has not been heard.
    fn awaits_end(&self) -> bool {
        !self.ended
            && !self.passed_over
            && (self.knowledge == AttemptKnowledge::Unknown || self.creating)
    }

    /// Ends the attempt: nothing about it is asked or cancelled again.
    fn end(&mut self) {
        self.ended = true;
        self.creating = false;
        self.query_due = None;
        self.cancel_due = None;
        self.lapsed = false;
    }

    /// Has the attempt ended at its node, from `now` on.
    fn cancel(&mut self, now: UnixMs) {
        if self.ended || self.cancel_due.is_some() {
            return;
        }
        self.cancel_due = Some(now);
        self.cancel_until = None;
        self.cancel_backoff_ms = CANCEL_BACKOFF_MIN_MS;
        self.lapsed = false;
        self.unheard = false;
    }

    /// Its node can hear now: a cancel it may have missed goes out again from the start.
    fn cancel_again(&mut self, now: UnixMs) {
        if self.cancel_due.take().is_some() || self.lapsed {
            self.cancel(now);
        }
    }

    /// Where it stands in the engine's files; the engine gives up on its end at `ends_at`.
    fn filed(&self, ends_at: UnixMs) -> Filed {
        let open = self.awaits_end();
        // The answer to a cancel is the attempt's end, so nothing else is asked about it.
        let asks = open && self.cancel_due.is_none() && !self.lapsed;
        Filed {
            open,
            lapsed: self.lapsed,
            question: self.query_due.filter(|_| asks),
            cancel: self.cancel_due,
            end: asks.then_some(ends_at),
        }
    }
}

/// The sandbox an attempt of `request` at `node` names, from the tag of the node's inventory.
fn attempt_sandbox(view: &NodeView, request: &PlaceRequest, node: &NodeKey) -> Option<SandboxId> {
    view.inventory(node).map(|inventory| {
        SandboxId::create_attempt(
            request.tenant,
            request.operation,
            node.incarnation,
            inventory.tag,
        )
    })
}

/// Whether the membership replaced `node`'s incarnation: it names the node at another one, so
/// everything the replaced incarnation ran is dead.
fn withdrawn(membership: &BTreeSet<NodeKey>, node: &NodeKey) -> bool {
    if membership.contains(node) {
        return false;
    }
    let same = |key: &NodeKey| key.node_id == node.node_id;
    membership
        .range::<NodeKey, _>((Bound::Excluded(node), Bound::Unbounded))
        .next()
        .is_some_and(same)
        || membership
            .range::<NodeKey, _>((Bound::Unbounded, Bound::Excluded(node)))
            .next_back()
            .is_some_and(same)
}

#[derive(Clone, Debug)]
struct Operation {
    request: Arc<PlaceRequest>,
    shape: ShapeDigest,
    workload: WorkloadDigest,
    subjects: Vec<Subject>,
    template_key: Option<String>,
    state: OperationState,
    grant: Option<AdmissionGrant>,
    attempts: Vec<Attempt>,
    tried: BTreeSet<NodeKey>,
    retries_left: u32,
    dispatch: Option<u64>,
    parked: bool,
    settled_at: Option<UnixMs>,
    /// When it entered the queue, or last returned to it.
    queued_at: UnixMs,
    admitted_at: UnixMs,
    sent_at: UnixMs,
    trials: Vec<NodeKey>,
    refused: Refusals,
    /// An attempt a node took failed by the host's fault.
    admitted_failed: bool,
    /// A node failed to read its own store.
    store_failed: bool,
    pending_load: bool,
    /// Why the caller left, while it waits for its dispatch to tell what it sent.
    left: Option<Reason>,
    /// The node of the sandbox the caller was answered with.
    placed: Option<NodeKey>,
}

/// How many refusals of each kind an operation met.
#[derive(Clone, Copy, Debug, Default)]
struct Refusals {
    all: u32,
    faults: u32,
    /// The snapshot it restores is not ready there.
    snapshots: u32,
    /// The node read the request as another sender's or another request's: this replica's defect,
    /// not the caller's and no want of room.
    sender_defects: u32,
}

impl Refusals {
    fn count(&mut self, code: RejectionCode) {
        self.all = self.all.saturating_add(1);
        // Only a fault is a fault: a busy node (every placement worker and queue place taken)
        // refuses for want of room, so a create every node refused as busy ends with no
        // capacity, never as host faults.
        let counter = match code {
            RejectionCode::NodeFault => &mut self.faults,
            RejectionCode::SnapshotNotReady => &mut self.snapshots,
            RejectionCode::DuplicateConflict | RejectionCode::SenderMismatch => {
                &mut self.sender_defects
            }
            _ => return,
        };
        *counter = counter.saturating_add(1);
    }

    fn all_were(&self, count: u32) -> bool {
        self.all > 0 && count == self.all
    }
}

impl Operation {
    fn caller_answered(&self) -> bool {
        self.settled_at.is_some()
    }

    /// Whether an attempt may have left a sandbox: it was sent and what became of it is not
    /// known. A certain end removes the doubt, also when it comes late.
    fn in_doubt(&self) -> bool {
        self.attempts.iter().any(|attempt| !attempt.ended)
    }

    /// What its attempts showed.
    fn summary(&self) -> AttemptSummary {
        AttemptSummary {
            unanswered: self.in_doubt(),
            admitted_failed: self.admitted_failed,
            all_refusals_faults: self.refused.all_were(self.refused.faults),
            snapshot_not_ready: self.refused.all_were(self.refused.snapshots),
            internal: self.store_failed || self.refused.all_were(self.refused.sender_defects),
        }
    }

    /// Whether the attempt at `node` went out under the current grant, so its answers move the
    /// operation's local charge.
    fn owns_charge(&self, node: &NodeKey) -> bool {
        let Some(grant) = &self.grant else {
            return false;
        };
        self.attempt(node)
            .is_some_and(|attempt| attempt.generation == grant.generation())
    }

    /// Whether the operation still waits on the attempt at `node`: it is the attempt of the
    /// current grant, its node did not refuse it, the operation did not go on without it, and the
    /// caller has no answer.
    fn waits_on(&self, node: &NodeKey) -> bool {
        !self.state.is_settled()
            && self.owns_charge(node)
            && self.attempt(node).is_some_and(|attempt| {
                !attempt.passed_over && attempt.knowledge != AttemptKnowledge::Refused
            })
    }

    /// Every node an attempt went to, each once, in dispatch order.
    fn ledger(&self) -> Vec<NodeKey> {
        let mut seen = BTreeSet::new();
        self.attempts
            .iter()
            .filter(|attempt| seen.insert(&attempt.node))
            .map(|attempt| attempt.node.clone())
            .collect()
    }

    /// The latest attempt at `node`.
    fn attempt(&self, node: &NodeKey) -> Option<&Attempt> {
        self.attempts
            .iter()
            .rev()
            .find(|attempt| attempt.node == *node)
    }

    fn attempt_mut(&mut self, node: &NodeKey) -> Option<&mut Attempt> {
        self.attempts
            .iter_mut()
            .rev()
            .find(|attempt| attempt.node == *node)
    }
}

/// The subjects a create carries, for refusal memory and fault scores.
fn subjects_of(constraints: &PlacementConstraints) -> Vec<Subject> {
    let mut subjects = Vec::new();
    if let Some(template) = &constraints.template {
        subjects.push(Subject::Template(template.to_string()));
    }
    if let Some(template) = &constraints.registered_template {
        subjects.push(Subject::Artifact(template.to_string()));
    }
    if let Some(image) = &constraints.memory_image {
        subjects.push(Subject::Artifact(image.to_string()));
    }
    if let Some(origin) = &constraints.origin {
        subjects.push(Subject::Origin(origin.clone()));
    }
    if let Some(cpu) = &constraints.cpu_template {
        subjects.push(Subject::CpuTemplate(cpu.clone()));
    }
    if let Some(format) = &constraints.restore_format {
        subjects.push(Subject::RestoreFormat(format.family.clone()));
    }
    subjects.extend(
        constraints
            .memory_backends
            .iter()
            .cloned()
            .map(Subject::MemoryBackend),
    );
    subjects.extend(
        constraints
            .root_realizations
            .iter()
            .cloned()
            .map(Subject::RootRealization),
    );
    subjects.extend(
        constraints
            .mounts
            .iter()
            .map(|mount| Subject::MountProvider(mount.provider.clone())),
    );
    subjects.extend(
        constraints
            .required_capabilities
            .iter()
            .cloned()
            .map(Subject::Constraint),
    );
    subjects
}

fn ticket_id(
    operation: OperationId,
    generation: AdmissionGeneration,
    node: &NodeKey,
) -> WaitTicketId {
    let mut seed = Vec::with_capacity(64);
    seed.extend_from_slice(operation.as_bytes());
    seed.extend_from_slice(&generation.get().to_le_bytes());
    seed.extend_from_slice(node.node_id.as_str().as_bytes());
    seed.extend_from_slice(node.incarnation.as_bytes());
    let digest = ContentDigest::of_bytes(&seed);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    WaitTicketId::from_uuid(Uuid::from_bytes(bytes))
}

fn millis(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// How often the engine forgets idle shapes and expired claims.
const KEEP_EVERY_MS: u64 = 1_000;

/// The placement engine.
#[derive(Debug)]
pub struct PlacementEngine {
    settings: PlacementSettings,
    scheduler: SchedulerInstanceId,
    domain: DomainId,
    fair: FairScheduler,
    acquisition: Acquisition,
    operations: BTreeMap<OperationId, Operation>,
    pending: VecDeque<OperationId>,
    pending_by_tenant: BTreeMap<TenantId, u32>,
    /// The builds of stock the next round judges.
    builds: Vec<OperationId>,
    track: Track,
    /// The membership the engine last ended the departed nodes of.
    membership_epoch: Option<u64>,
    /// An attempt was filed at a node outside the membership.
    departed: bool,
    parked: AHashMap<ResourceVector, u64>,
    effects: Vec<Effect>,
    round_seq: u64,
    dispatch_seq: u64,
    kept_at: Option<UnixMs>,
    wake: bool,
}

impl PlacementEngine {
    /// An engine of the replica `scheduler`, placing in `domain`.
    pub fn new(
        settings: PlacementSettings,
        scheduler: SchedulerInstanceId,
        domain: DomainId,
    ) -> Result<Self> {
        Ok(PlacementEngine {
            settings: settings.validate().context(SchedulingSnafu)?,
            scheduler,
            domain,
            fair: FairScheduler::new(),
            acquisition: Acquisition::new(),
            operations: BTreeMap::new(),
            pending: VecDeque::new(),
            pending_by_tenant: BTreeMap::new(),
            builds: Vec::new(),
            track: Track::default(),
            membership_epoch: None,
            departed: false,
            parked: AHashMap::new(),
            effects: Vec::new(),
            round_seq: 0,
            dispatch_seq: 0,
            kept_at: None,
            wake: false,
        })
    }

    /// The settings.
    pub fn settings(&self) -> &PlacementSettings {
        &self.settings
    }

    /// The fair scheduler.
    pub fn fairness(&self) -> &FairScheduler {
        &self.fair
    }

    /// Installs a tenant's terms.
    pub fn set_terms(&mut self, tenant: TenantId, terms: TenantTerms) -> Result<()> {
        self.fair.set_terms(tenant, terms).context(SchedulingSnafu)
    }

    /// The state of an operation the engine holds.
    pub fn state(&self, operation: OperationId) -> Option<OperationState> {
        self.operations.get(&operation).map(|op| op.state)
    }

    /// How many operations the engine holds.
    pub fn operations(&self) -> usize {
        self.operations.len()
    }

    /// Whether something happened that a round should follow at once: a create to place elsewhere,
    /// a cancel to send, a trial that ended. A create that only went back to the queue for want of
    /// room is not one: nothing is known to have changed, and a full cell must not spin.
    pub fn take_wake(&mut self) -> bool {
        std::mem::take(&mut self.wake)
    }

    /// Takes the effects the engine produced.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// Stores a create `queued`, or refuses it: past the tenant's queue limit, or at its running
    /// limit.
    pub fn submit(
        &mut self,
        request: PlaceRequest,
        now: UnixMs,
    ) -> std::result::Result<(), Reason> {
        if self.operations.contains_key(&request.operation) {
            return Err(Reason::Duplicate);
        }
        if request.request.is_zero() {
            return Err(Reason::rejected("the create asks for no resource"));
        }
        if now > request.not_after {
            return Err(Reason::rejected(
                "the create's deadline passed before it was queued",
            ));
        }
        let tenant = request.tenant;
        let terms = self.fair.terms(tenant);
        let mut load = self.fair.load(tenant);
        load.queued = load
            .queued
            .saturating_add(self.pending_by_tenant.get(&tenant).copied().unwrap_or(0));
        if !terms.accepts_queued(load.queued) {
            return Err(Reason::QueueFull);
        }
        if terms.standing(load) == agentrun_scheduling::TenantStanding::AtRunningLimit {
            return Err(Reason::QuotaExceeded);
        }
        let constraints = match request.constraints.clone().normalize() {
            Ok(constraints) => constraints,
            Err(error) => {
                return Err(Reason::rejected(format!(
                    "the placement constraints: {error}"
                )));
            }
        };
        let shape = shape_digest(&request.request, &request.meanings, &constraints);
        let workload = workload_digest(&request.workload);
        let template_key = constraints
            .template
            .as_ref()
            .map(ToString::to_string)
            .or_else(|| {
                constraints
                    .registered_template
                    .as_ref()
                    .map(ToString::to_string)
            });
        let operation = request.operation;
        let mut request = request;
        request.constraints = constraints;
        let ends_at = self.ends_at(&request);
        self.track.expire_at(operation, ends_at);
        self.operations.insert(
            operation,
            Operation {
                subjects: subjects_of(&request.constraints),
                request: Arc::new(request),
                shape,
                workload,
                template_key,
                state: OperationState::Queued,
                grant: None,
                attempts: Vec::new(),
                tried: BTreeSet::new(),
                retries_left: self.settings.create_retries,
                dispatch: None,
                parked: false,
                settled_at: None,
                queued_at: now,
                admitted_at: now,
                sent_at: now,
                trials: Vec::new(),
                refused: Refusals::default(),
                admitted_failed: false,
                store_failed: false,
                pending_load: true,
                left: None,
                placed: None,
            },
        );
        if self
            .operations
            .get(&operation)
            .is_some_and(|op| op.request.build_key().is_some())
        {
            self.builds.push(operation);
        }
        self.pending.push_back(operation);
        *self.pending_by_tenant.entry(tenant).or_insert(0) += 1;
        Ok(())
    }

    fn unpend(&mut self, operation: OperationId) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        if !op.pending_load {
            return;
        }
        op.pending_load = false;
        let tenant = op.request.tenant;
        if let Some(count) = self.pending_by_tenant.get_mut(&tenant) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.pending_by_tenant.remove(&tenant);
            }
        }
    }

    /// When the engine stops waiting for a create: no node takes it any more, by any clock.
    fn ends_at(&self, request: &PlaceRequest) -> UnixMs {
        request
            .not_after
            .plus(self.settings.clock_skew_allowance_ms)
    }

    fn settle(
        &mut self,
        operation: OperationId,
        outcome: std::result::Result<Placed, Reason>,
        now: UnixMs,
    ) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        if op.caller_answered() {
            return;
        }
        op.settled_at = Some(now);
        let request = Arc::clone(&op.request);
        self.track.answered(operation, self.ends_at(&request));
        self.track
            .forget_at(operation, now.plus(FORGET_TERMINAL_AFTER_MS));
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        let outcome = outcome.map_err(|reason| Unplaceable {
            reason,
            attempts: op.ledger(),
            taken: op
                .attempts
                .iter()
                .filter(|attempt| {
                    attempt.takes_stock && attempt.knowledge != AttemptKnowledge::Refused
                })
                .filter_map(|attempt| attempt.sandbox)
                .collect(),
        });
        // Each create's end, where the cell reads it: which node, or why none, after how many
        // attempts.
        let attempts = op.attempts.len();
        match &outcome {
            Ok(placed) => {
                tracing::debug!(%operation, node = %placed.node, attempts, "a create is placed");
            }
            Err(why) => {
                let last = why
                    .attempts
                    .last()
                    .map(ToString::to_string)
                    .unwrap_or_default();
                tracing::debug!(
                    %operation,
                    reason = ?why.reason,
                    node = %last,
                    attempts,
                    "a create is not placed"
                );
            }
        }
        self.effects.push(Effect::Settle { operation, outcome });
    }

    /// Changes the attempt of `operation` at `node`, and moves its entries in the files with it.
    /// Every change of an attempt goes through here.
    fn change<R>(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        change: impl FnOnce(&mut Attempt) -> R,
    ) -> Option<R> {
        let op = self.operations.get_mut(&operation)?;
        let skew = self.settings.clock_skew_allowance_ms;
        let ends_at = op.request.not_after.plus(skew);
        let attempt = op.attempt_mut(node)?;
        let was = attempt.filed(ends_at);
        let result = change(attempt);
        let is = attempt.filed(ends_at);
        self.track.refile(operation, node, &was, &is);
        Some(result)
    }

    /// Drops an operation and everything filed for it.
    fn forget(&mut self, operation: OperationId) {
        let nodes: Vec<NodeKey> = self
            .operations
            .get(&operation)
            .map(|op| op.attempts.iter().map(|a| a.node.clone()).collect())
            .unwrap_or_default();
        for node in nodes {
            self.change(operation, &node, Attempt::end);
        }
        self.track.uncommit(operation);
        self.operations.remove(&operation);
    }

    fn move_to(&mut self, operation: OperationId, to: OperationState) -> bool {
        let Some(op) = self.operations.get_mut(&operation) else {
            return false;
        };
        match op.state.move_to(to) {
            Ok(state) => {
                op.state = state;
                true
            }
            Err(_) => false,
        }
    }

    /// The caller left: the operation is cancelled. A create a node may hold keeps its charge
    /// until the node answers, and its attempt is ended at the node. While wait tickets are out
    /// the dispatch may be redeeming an offer the engine has not heard of, so the caller is
    /// answered once the dispatch's result names every attempt it made.
    pub fn cancel(&mut self, operation: OperationId, now: UnixMs) {
        self.leave(operation, Reason::Cancelled, now);
    }

    /// The caller's time ended: as [`PlacementEngine::cancel`], and the caller is told what the
    /// operation may have left, from its attempts.
    pub fn expire(&mut self, operation: OperationId, now: UnixMs) {
        self.leave(operation, Reason::DeadlineExceeded, now);
    }

    fn leave(&mut self, operation: OperationId, why: Reason, now: UnixMs) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        if op.state.is_settled() {
            return;
        }
        let state = op.state;
        let in_flight = op.dispatch.is_some();
        // A call still out is cancelled too: the node writes the cancel before it looks for the
        // create, so one that arrives after it is refused.
        let open: Vec<NodeKey> = op
            .attempts
            .iter()
            .filter(|attempt| attempt.awaits_end() || attempt.is_sent())
            .map(|attempt| attempt.node.clone())
            .collect();
        self.unpend(operation);
        let mut answer_later = false;
        match state {
            OperationState::Queued | OperationState::Admitted => {
                let _ = self.fair.cancel(operation);
            }
            OperationState::Dispatching | OperationState::WaitingNode | OperationState::Offered => {
                self.effects.push(Effect::Abort { operation });
                answer_later = in_flight;
            }
            OperationState::Committing | OperationState::Indeterminate => {
                for node in open {
                    self.cancel_attempt(operation, &node, now);
                }
            }
            _ => {}
        }
        self.move_to(operation, OperationState::Cancelled);
        if answer_later {
            if let Some(op) = self.operations.get_mut(&operation) {
                op.left = Some(why);
            }
        } else {
            let why = self.end_reason(operation, why);
            self.settle(operation, Err(why), now);
        }
    }

    /// Why an operation ends. A create that ends for want of a node or of time while an attempt
    /// of it may have left a sandbox is ambiguous, whatever ended it: a caller told to try again
    /// would start a second one.
    fn end_reason(&self, operation: OperationId, why: Reason) -> Reason {
        match why {
            Reason::QuotaExceeded
            | Reason::Unsupported
            | Reason::Unplaced(_)
            | Reason::DeadlineExceeded
                if self
                    .operations
                    .get(&operation)
                    .is_some_and(Operation::in_doubt) =>
            {
                Reason::Unplaced(Unplaced::OutcomeAmbiguous)
            }
            why => why,
        }
    }

    /// Answers a caller that left while a dispatch ran, once what it sent is known: its result
    /// was applied, or it told of the offer it redeems.
    fn settle_left(&mut self, operation: OperationId, now: UnixMs) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        if op.caller_answered()
            || (op.dispatch.is_some() && !op.attempts.iter().any(Attempt::is_sent))
        {
            return;
        }
        if let Some(why) = op.left.take() {
            let why = self.end_reason(operation, why);
            self.settle(operation, Err(why), now);
        }
    }

    /// Lets an operation's local charge go by the event its phase meets: the node's end of a
    /// create not accepted, a lost node, or the report of an accepted one.
    fn drop_charge(&mut self, operation: OperationId, lost: bool) {
        self.track.uncommit(operation);
        let event = match self.fair.charge_phase(operation) {
            None => return,
            Some(ChargePhase::Indeterminate | ChargePhase::Creating) if lost => {
                ChargeEvent::NodeLost
            }
            Some(ChargePhase::Admitted | ChargePhase::Indeterminate) => ChargeEvent::Refused,
            Some(ChargePhase::Creating) => ChargeEvent::ReportReached,
        };
        let _ = self.fair.charge(operation, event);
    }

    /// Has the attempt at `node` ended there; the cancel goes out in the next round.
    fn cancel_attempt(&mut self, operation: OperationId, node: &NodeKey, now: UnixMs) {
        self.change(operation, node, |attempt| attempt.cancel(now));
        self.wake = true;
    }

    /// Fails an operation; `release` lets its local charge go (a definitive answer), else the
    /// charge waits for its node.
    fn fail(&mut self, operation: OperationId, why: Reason, release: bool, now: UnixMs) {
        self.unpend(operation);
        if release {
            self.drop_charge(operation, false);
        }
        let why = self.end_reason(operation, why);
        if self.fair.charge_phase(operation).is_none() {
            let _ = self.fair.cancel(operation);
        }
        let to = if why == Reason::Cancelled {
            OperationState::Cancelled
        } else {
            OperationState::Failed
        };
        self.move_to(operation, to);
        self.settle(operation, Err(why), now);
    }

    /// Returns an operation to its place in the queue: its charge leaves, and the next
    /// admission raises its generation.
    fn requeue(&mut self, operation: OperationId, why: Requeue, now: UnixMs) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        if now > op.request.not_after {
            self.fail(operation, Reason::DeadlineExceeded, true, now);
            return;
        }
        if op.state.is_settled() {
            // The caller left: only the charge remains to let go.
            self.drop_charge(operation, false);
            return;
        }
        if op.request.build_key().is_some() {
            self.decline_build(operation, now);
            return;
        }
        let create = QueuedCreate {
            operation,
            tenant: op.request.tenant,
            arrival: op.request.arrival,
            not_after: op.request.not_after,
            domain: self.domain.clone(),
            request: op.request.request.clone(),
        };
        let last = op.grant.clone();
        self.track.uncommit(operation);
        let requeued = if self.fair.charge_phase(operation).is_some() {
            self.fair.requeue(operation)
        } else {
            // The charge left when the node's report showed the create: the operation enters the
            // queue again with the grant its attempt held.
            self.fair.requeue_reported(create, last)
        };
        if requeued.is_err() {
            self.fail(operation, Reason::Unplaced(Unplaced::Internal), true, now);
            return;
        }
        self.move_to(operation, OperationState::Queued);
        if let Some(op) = self.operations.get_mut(&operation) {
            op.queued_at = now;
        }
        PLACEMENT_METRICS.requeues_total.with(why).inc();
    }

    fn end_trials(&mut self, operation: OperationId, ctx: &Context<'_>, now: UnixMs) {
        if let Some(op) = self.operations.get_mut(&operation) {
            for node in op.trials.drain(..) {
                // A create that waits for the trial's end goes on at once.
                self.wake |= ctx.board.end_trial(&node, now);
            }
        }
    }

    fn unpark(&mut self, operation: OperationId) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        if !op.parked {
            return;
        }
        op.parked = false;
        if let Some(count) = self.parked.get_mut(&op.request.request) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.parked.remove(&op.request.request);
            }
        }
    }

    fn parked(&self, shape: &ResourceVector) -> u64 {
        self.parked.get(shape).copied().unwrap_or(0)
    }

    fn remember(
        &mut self,
        node: &NodeKey,
        operation: OperationId,
        refusal: &NodeRejection,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        op.refused.count(refusal.code);
        let shape = op.shape;
        let workload = op.workload;
        let subjects = op.subjects.clone();
        let holdings_revision = ctx
            .view
            .state(node)
            .and_then(|state| state.holdings())
            .map_or(0, |holdings| holdings.revision);
        let capacity_revision = ctx.view.capacity_revision(node);
        ctx.board.weigh(
            node,
            Answer::Rejected {
                code: refusal.code,
                subject: refusal.subject.as_ref(),
                retry_after_ms: refusal.retry_after_ms,
            },
            &subjects,
            refusal.holdings_revision.max(holdings_revision),
            now,
        );
        if let Some(memory) = ctx.view.refusals_mut(node) {
            memory.remember(
                &Refusal {
                    code: refusal.code,
                    subject: refusal.subject.clone(),
                    holdings_revision: refusal.holdings_revision,
                },
                shape,
                workload,
                agentrun_scheduling::NodeRevisions {
                    incarnation: node.incarnation,
                    capacity_revision,
                    holdings_revision,
                },
                now,
            );
        }
    }

    /// Tells the pressure of the operation's shape how a dispatch went, once for each dispatch
    /// however many nodes it asked: a node refused it for want of room, or a node took it.
    fn feed(&mut self, operation: OperationId, capacity_refused: bool, now: UnixMs) {
        if let Some(op) = self.operations.get(&operation) {
            self.acquisition
                .feed(&op.request.request, capacity_refused, now);
        }
    }

    /// Applies a dispatch's result.
    pub fn apply_result(&mut self, result: DispatchResult, ctx: &mut Context<'_>, now: UnixMs) {
        let operation = match &result {
            DispatchResult::Direct { operation, .. }
            | DispatchResult::Redeeming { operation, .. }
            | DispatchResult::Tickets { operation, .. } => *operation,
        };
        self.apply_dispatch(result, ctx, now);
        self.settle_left(operation, now);
    }

    fn apply_dispatch(&mut self, result: DispatchResult, ctx: &mut Context<'_>, now: UnixMs) {
        match result {
            DispatchResult::Direct {
                operation,
                dispatch,
                node,
                outcome,
            } => {
                if !self.take_dispatch(operation, dispatch) {
                    return;
                }
                self.end_trials(operation, ctx, now);
                self.apply_call(
                    operation,
                    &node,
                    outcome,
                    RejectionPhase::DirectCreate,
                    ctx,
                    now,
                );
            }
            DispatchResult::Redeeming {
                operation,
                dispatch,
                node,
                warm_sandbox,
            } => {
                if self
                    .operations
                    .get(&operation)
                    .is_none_or(|op| op.dispatch != Some(dispatch))
                {
                    return;
                }
                self.unpark(operation);
                self.offered(
                    operation,
                    &node,
                    warm_sandbox,
                    RejectionPhase::CreateWithOffer,
                    ctx.view,
                    now,
                );
                if self.state(operation) == Some(OperationState::Cancelled) {
                    self.cancel_attempt(operation, &node, now);
                }
            }
            DispatchResult::Tickets {
                operation,
                dispatch,
                outcome,
            } => {
                if !self.take_dispatch(operation, dispatch) {
                    return;
                }
                self.unpark(operation);
                self.end_trials(operation, ctx, now);
                match outcome {
                    TicketsOutcome::Redeemed {
                        offer,
                        outcome,
                        refusals,
                    } => {
                        self.ticket_refusals(operation, &refusals, ctx, now);
                        self.offered(
                            operation,
                            &offer.node,
                            offer.warm_sandbox,
                            RejectionPhase::CreateWithOffer,
                            ctx.view,
                            now,
                        );
                        self.apply_call(
                            operation,
                            &offer.node,
                            outcome,
                            RejectionPhase::CreateWithOffer,
                            ctx,
                            now,
                        );
                    }
                    TicketsOutcome::Committed {
                        node,
                        reply,
                        refusals,
                    } => {
                        self.ticket_refusals(operation, &refusals, ctx, now);
                        self.offered(
                            operation,
                            &node,
                            None,
                            RejectionPhase::TicketAdmission,
                            ctx.view,
                            now,
                        );
                        self.apply_call(
                            operation,
                            &node,
                            CallOutcome::Answered(reply),
                            RejectionPhase::TicketAdmission,
                            ctx,
                            now,
                        );
                    }
                    TicketsOutcome::Dropped { refusals } => {
                        self.ticket_refusals(operation, &refusals, ctx, now);
                        let why = if refusals.is_empty() {
                            Requeue::ChannelEnded
                        } else {
                            Requeue::Refused
                        };
                        self.requeue(operation, why, now);
                    }
                    TicketsOutcome::Reprobe { refusals } => {
                        self.ticket_refusals(operation, &refusals, ctx, now);
                        self.requeue(operation, Requeue::Reprobe, now);
                    }
                    TicketsOutcome::Aborted => {
                        if self
                            .operations
                            .get(&operation)
                            .is_some_and(|op| op.state.is_settled())
                        {
                            if self.fair.charge_phase(operation) == Some(ChargePhase::Admitted) {
                                let _ = self
                                    .fair
                                    .charge(operation, ChargeEvent::CancelledBeforeDispatch);
                            }
                        } else {
                            self.requeue(operation, Requeue::ChannelEnded, now);
                        }
                    }
                }
            }
        }
    }

    fn take_dispatch(&mut self, operation: OperationId, dispatch: u64) -> bool {
        match self.operations.get_mut(&operation) {
            Some(op) if op.dispatch == Some(dispatch) => {
                op.dispatch = None;
                true
            }
            _ => false,
        }
    }

    fn ticket_refusals(
        &mut self,
        operation: OperationId,
        refusals: &[(NodeKey, NodeRejection)],
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        for (node, refusal) in refusals {
            self.remember(node, operation, refusal, ctx, now);
        }
        if refusals
            .iter()
            .any(|(_, refusal)| refusal.code == RejectionCode::CapacityUnavailable)
        {
            self.feed(operation, true, now);
        }
    }

    /// An offer was taken at `node`: the operation commits toward it, once for one offer. An
    /// offer of warm stock names its sandbox.
    fn offered(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        warm_sandbox: Option<SandboxId>,
        phase: RejectionPhase,
        view: &NodeView,
        now: UnixMs,
    ) {
        if self
            .operations
            .get(&operation)
            .is_some_and(|op| op.owns_charge(node))
        {
            // Told of when the redeem began.
            return;
        }
        self.move_to(operation, OperationState::Offered);
        self.move_to(operation, OperationState::Committing);
        if let Some(op) = self.operations.get_mut(&operation) {
            op.tried.insert(node.clone());
            let generation = op
                .grant
                .as_ref()
                .map_or(AdmissionGeneration::FIRST, AdmissionGrant::generation);
            let sandbox = warm_sandbox.or_else(|| attempt_sandbox(view, &op.request, node));
            op.attempts.push(Attempt {
                takes_stock: warm_sandbox.is_some(),
                ..Attempt::new(node.clone(), generation, sandbox, phase, now)
            });
            PLACEMENT_METRICS
                .step_seconds
                .with(Step::Sent)
                .observe_duration(millis(now.since(op.admitted_at)));
            op.sent_at = now;
        }
    }

    fn apply_call(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        outcome: CallOutcome,
        phase: RejectionPhase,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        let reply = match outcome {
            CallOutcome::Answered(reply) => convert::reply(&reply, operation, phase).ok(),
            CallOutcome::Unknown(_) => None,
            CallOutcome::NotSent => {
                self.not_sent(operation, node, ctx, now);
                return;
            }
        };
        let sent_by = match phase {
            RejectionPhase::DirectCreate => SentBy::Direct,
            RejectionPhase::TicketAdmission | RejectionPhase::CreateWithOffer => SentBy::Offer,
        };
        let result = reply
            .as_ref()
            .map_or(AttemptResult::Unknown, AttemptResult::of);
        PLACEMENT_METRICS
            .attempts_total
            .with((sent_by, result).into())
            .inc();
        let Some(reply) = reply else {
            // Whatever became of it, no node refused it for want of room.
            self.feed(operation, false, now);
            self.unknown(operation, node, ctx, now);
            return;
        };
        match &reply {
            NodeReply::Ready(_) | NodeReply::Creating(_) => self.feed(operation, false, now),
            NodeReply::Rejected(refusal) if refusal.code == RejectionCode::CapacityUnavailable => {
                self.feed(operation, true, now);
            }
            _ => {}
        }
        self.apply_reply(operation, node, reply, ctx, now);
    }

    /// The call to `node` never left: there is no attempt to ask about, and the create goes back
    /// to the queue with nothing spent.
    fn not_sent(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        ctx.claims.release(node, operation);
        self.change(operation, node, Attempt::end);
        if let Some(op) = self.operations.get_mut(&operation) {
            if let Some(index) = op
                .attempts
                .iter()
                .rposition(|attempt| attempt.node == *node)
            {
                op.attempts.remove(index);
            }
            op.tried.remove(node);
        }
        self.requeue(operation, Requeue::ChannelEnded, now);
    }

    /// The phase the latest attempt of `operation` at `node` is answered in; a direct create's
    /// where the engine knows no attempt there.
    fn attempt_phase(&self, operation: OperationId, node: &NodeKey) -> RejectionPhase {
        self.operations
            .get(&operation)
            .and_then(|op| op.attempt(node))
            .map_or(RejectionPhase::DirectCreate, |attempt| attempt.phase)
    }

    fn set_knowledge(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        knowledge: AttemptKnowledge,
    ) {
        self.change(operation, node, |attempt| {
            if let Ok(next) = attempt.knowledge.advance(knowledge) {
                attempt.knowledge = next;
            }
        });
    }

    fn unknown(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        let owns_charge = op.owns_charge(node);
        let subjects = op.subjects.clone();
        let moved = self.change(operation, node, |attempt| {
            if attempt.ended || attempt.passed_over || attempt.knowledge.is_final() {
                return false;
            }
            attempt.knowledge = AttemptKnowledge::Unknown;
            attempt.query_due = Some(now);
            true
        });
        if moved != Some(true) {
            return;
        }
        // Whether the node is lost is judged in the next round.
        self.departed |= !ctx.view.membership().contains(node);
        ctx.board.weigh(node, Answer::NoAnswer, &subjects, 0, now);
        if owns_charge && self.fair.charge_phase(operation) == Some(ChargePhase::Admitted) {
            let _ = self.fair.charge(operation, ChargeEvent::OutcomeUnknown);
        }
        self.move_to(operation, OperationState::Indeterminate);
        if self
            .operations
            .get(&operation)
            .is_some_and(|op| op.state == OperationState::Cancelled)
        {
            self.cancel_attempt(operation, node, now);
        }
    }

    /// The node took the create, and its end is still to come: it is asked about if it does not.
    fn note_creating(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        sandbox: SandboxId,
        now: UnixMs,
    ) {
        self.change(operation, node, |attempt| {
            if attempt.ended {
                return;
            }
            attempt.sandbox = Some(sandbox);
            attempt.creating = true;
            attempt.query_due = Some(now.plus(QUERY_INTERVAL_MS));
        });
    }

    /// What became of the attempt at `node` is known: `sandbox` where it made one.
    fn note_end(&mut self, operation: OperationId, node: &NodeKey, sandbox: Option<SandboxId>) {
        self.change(operation, node, |attempt| {
            if sandbox.is_some() {
                attempt.sandbox = sandbox;
            }
            attempt.end();
        });
    }

    /// Reports the sandbox of the attempt at `node` a stray, once for a ready one: its kill is
    /// the attempt's end.
    fn stray(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        sandbox: SandboxId,
        why: StrayReason,
    ) {
        let ready = why != StrayReason::StillCreating;
        let again = self.change(operation, node, |attempt| {
            if attempt.strayed {
                return true;
            }
            attempt.strayed = ready;
            if ready {
                attempt.end();
            }
            false
        });
        if again == Some(true) {
            return;
        }
        PLACEMENT_METRICS.strays_total.with(why).inc();
        self.effects.push(Effect::Stray {
            node: node.clone(),
            operation,
            sandbox,
        });
    }

    fn apply_reply(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        reply: NodeReply,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        let Some(op) = self.operations.get(&operation) else {
            if let NodeReply::Ready(accepted) = reply {
                self.stray(
                    operation,
                    node,
                    accepted.sandbox,
                    StrayReason::UnknownOperation,
                );
            }
            return;
        };
        let subjects = op.subjects.clone();
        let owns_charge = op.owns_charge(node);
        let placed_here = op.placed.as_ref() == Some(node);
        let takes_stock = op.attempt(node).is_some_and(|attempt| attempt.takes_stock);
        if placed_here && !matches!(reply, NodeReply::Ready(_)) {
            // The caller has this attempt's ready sandbox: a stale answer changes nothing.
            return;
        }
        // The caller has its answer, or the operation went on without this attempt: what the
        // attempt made is a stray, and its answer moves the operation no further.
        let went_on = !op.waits_on(node) && !placed_here;
        let reply = match reply {
            NodeReply::Ready(accepted) if went_on => {
                self.went_on_accepted(operation, node, accepted, false, ctx, now);
                return;
            }
            NodeReply::Creating(accepted) if went_on => {
                self.went_on_accepted(operation, node, accepted, true, ctx, now);
                return;
            }
            reply => reply,
        };
        match reply {
            NodeReply::Ready(accepted) => {
                // A take starts nothing: it says nothing of what the create would carry.
                let answer = if takes_stock {
                    Answer::Taken
                } else {
                    Answer::Accepted
                };
                ctx.board.weigh(node, answer, &subjects, 0, now);
                let first = !self.was_admitted(operation, node);
                self.set_knowledge(operation, node, AttemptKnowledge::Admitted);
                self.note_end(operation, node, Some(accepted.sandbox));
                self.accepted_charge(
                    operation,
                    node,
                    // The node's report counts a sandbox of stock since it was built.
                    if takes_stock {
                        0
                    } else {
                        accepted.capacity_revision
                    },
                    owns_charge,
                    ctx,
                );
                if first {
                    self.observe_accepted(operation, now);
                }
                if !self.move_to(operation, OperationState::Ready) {
                    self.move_to(operation, OperationState::Committing);
                    self.move_to(operation, OperationState::Ready);
                }
                let Some(op) = self.operations.get_mut(&operation) else {
                    return;
                };
                op.placed = Some(node.clone());
                let generation = op
                    .grant
                    .as_ref()
                    .map_or(AdmissionGeneration::FIRST, AdmissionGrant::generation);
                self.settle(
                    operation,
                    Ok(Placed {
                        operation,
                        node: node.clone(),
                        sandbox: accepted.sandbox,
                        record: accepted.record,
                        generation,
                        from_stock: takes_stock,
                    }),
                    now,
                );
            }
            NodeReply::Creating(accepted) => {
                ctx.board.weigh(node, Answer::Accepted, &subjects, 0, now);
                self.set_knowledge(operation, node, AttemptKnowledge::Admitted);
                self.note_creating(operation, node, accepted.sandbox, now);
                self.accepted_charge(
                    operation,
                    node,
                    accepted.capacity_revision,
                    owns_charge,
                    ctx,
                );
                self.observe_accepted(operation, now);
                self.move_to(operation, OperationState::Committing);
            }
            NodeReply::Rejected(refusal) => {
                ctx.claims.release(node, operation);
                self.remember(node, operation, &refusal, ctx, now);
                self.set_knowledge(operation, node, AttemptKnowledge::Refused);
                self.note_end(operation, node, None);
                if went_on {
                    if owns_charge {
                        self.drop_charge(operation, false);
                    }
                    return;
                }
                match refusal.code {
                    // No node runs the request. A node that read it as another sender's or
                    // another request's says nothing about the request itself: that node is left
                    // out and the create is placed again.
                    RejectionCode::InvalidRequest => {
                        let why = Reason::Rejected {
                            code: refusal.code,
                            detail: refusal.detail,
                        };
                        self.fail(operation, why, true, now);
                    }
                    RejectionCode::RequestDeadlineExceeded => {
                        self.fail(operation, Reason::DeadlineExceeded, true, now);
                    }
                    RejectionCode::CreateCancelled => {
                        self.fail(operation, Reason::Cancelled, true, now);
                    }
                    _ => self.requeue(operation, Requeue::Refused, now),
                }
            }
            NodeReply::Indeterminate => self.unknown(operation, node, ctx, now),
            // The sandbox was the stock's: that its guest does not serve says nothing of the
            // create, which starts one of its own.
            NodeReply::Failed {
                class: FailureClass::GuestFault,
                ..
            } if takes_stock => {
                ctx.board.weigh(node, Answer::TakeFault, &subjects, 0, now);
                self.took_none(operation, node, went_on, owns_charge, now);
            }
            NodeReply::Failed { class, code, .. } => {
                ctx.claims.release(node, operation);
                ctx.board
                    .weigh(node, Answer::Failed { class }, &subjects, 0, now);
                self.set_knowledge(
                    operation,
                    node,
                    if class == FailureClass::Refused {
                        AttemptKnowledge::Refused
                    } else {
                        AttemptKnowledge::Admitted
                    },
                );
                self.note_end(operation, node, None);
                if went_on {
                    if owns_charge {
                        self.drop_charge(operation, false);
                    }
                    return;
                }
                let Some(op) = self.operations.get_mut(&operation) else {
                    return;
                };
                let budget = op.request.not_after.since(now);
                op.admitted_failed |= class == FailureClass::HostFault;
                op.store_failed |= matches!(code, NodeErrorCode::StoreFailed);
                match class.decide(op.retries_left, budget) {
                    RetryDecision::Replace => self.requeue(operation, Requeue::Refused, now),
                    RetryDecision::Retry => {
                        op.retries_left -= 1;
                        self.requeue(operation, Requeue::HostFault, now);
                    }
                    RetryDecision::Fail if class == FailureClass::HostFault => {
                        self.fail(operation, Reason::Unplaced(Unplaced::HostFaults), true, now);
                    }
                    RetryDecision::Fail => {
                        self.fail(operation, Reason::Failed { class, code }, true, now);
                    }
                }
            }
            NodeReply::NoWarm { .. } => {
                self.took_none(operation, node, went_on, owns_charge, now);
            }
        }
    }

    /// The take of an offered sandbox left nothing: the create is as it was before the offer, and
    /// its node may be asked again.
    fn took_none(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        went_on: bool,
        owns_charge: bool,
        now: UnixMs,
    ) {
        self.set_knowledge(operation, node, AttemptKnowledge::Refused);
        self.note_end(operation, node, None);
        if went_on {
            if owns_charge {
                self.drop_charge(operation, false);
            }
            return;
        }
        if let Some(op) = self.operations.get_mut(&operation) {
            op.tried.remove(node);
        }
        self.requeue(operation, Requeue::NoStock, now);
    }

    /// A node took an attempt the operation went on without: the attempt is ended at the node
    /// and its sandbox is a stray.
    fn went_on_accepted(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        accepted: convert::Accepted,
        creating: bool,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        let owns_charge = op.owns_charge(node);
        ctx.board
            .weigh(node, Answer::Accepted, &op.subjects, 0, now);
        self.set_knowledge(operation, node, AttemptKnowledge::Admitted);
        self.accepted_charge(
            operation,
            node,
            accepted.capacity_revision,
            owns_charge,
            ctx,
        );
        if creating {
            self.note_creating(operation, node, accepted.sandbox, now);
            self.cancel_attempt(operation, node, now);
        }
        // A ready sandbox is past any cancel: only its kill ends it.
        self.stray(
            operation,
            node,
            accepted.sandbox,
            if creating {
                StrayReason::StillCreating
            } else {
                StrayReason::LateReady
            },
        );
    }

    /// Whether the node was heard to take the attempt at `node` before.
    fn was_admitted(&self, operation: OperationId, node: &NodeKey) -> bool {
        self.operations
            .get(&operation)
            .and_then(|op| op.attempt(node))
            .is_some_and(|attempt| attempt.knowledge == AttemptKnowledge::Admitted)
    }

    fn observe_accepted(&mut self, operation: OperationId, now: UnixMs) {
        if let Some(op) = self.operations.get(&operation) {
            PLACEMENT_METRICS
                .step_seconds
                .with(Step::Accepted)
                .observe_duration(millis(now.since(op.sent_at)));
        }
    }

    /// A node took the create: the claim waits for the report at `revision`, and where the
    /// attempt holds the operation's local charge, the charge becomes `creating` until then.
    fn accepted_charge(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        revision: u64,
        owns_charge: bool,
        ctx: &Context<'_>,
    ) {
        let sent = self
            .operations
            .get(&operation)
            .and_then(|op| op.attempt(node))
            .map(|attempt| attempt.sent_at);
        // The report may be faster than the reply; no report comes of a node whose channel
        // ended, and none reaches a revision of a count that began again since.
        let waits = ctx.view.capacity_revision(node) < revision
            && !sent.is_some_and(|sent| ctx.view.fell_since(node, sent));
        if owns_charge {
            if matches!(
                self.fair.charge_phase(operation),
                Some(ChargePhase::Admitted | ChargePhase::Indeterminate)
            ) {
                let _ = self.fair.charge(operation, ChargeEvent::Accepted);
            }
            if self.fair.charge_phase(operation) == Some(ChargePhase::Creating) {
                if waits && ctx.view.is_attached(node) {
                    self.track.commit(operation, node, revision);
                } else {
                    self.track.uncommit(operation);
                    let _ = self.fair.charge(operation, ChargeEvent::ReportReached);
                }
            }
        }
        if waits {
            ctx.claims.until_revision(node, operation, revision);
        } else {
            ctx.claims.release(node, operation);
        }
    }

    /// Applies what a node said outside a dispatch.
    pub fn apply_event(&mut self, event: NodeEvent, ctx: &mut Context<'_>, now: UnixMs) {
        match event {
            NodeEvent::Settled { node, reply } => {
                let Ok(operation) = convert::reply_operation(&reply) else {
                    return;
                };
                let phase = self.attempt_phase(operation, &node);
                let Ok(reply) = convert::reply(&reply, operation, phase) else {
                    return;
                };
                if matches!(reply, NodeReply::Creating(_)) {
                    return;
                }
                self.apply_reply(operation, &node, reply, ctx, now);
            }
            NodeEvent::Query {
                node,
                operation,
                answer,
            } => self.answered(operation, &node, answer, ctx, now),
            NodeEvent::Cancelled {
                node,
                operation,
                answer,
            } => self.cancel_answered(operation, &node, answer, ctx),
            NodeEvent::Detached { node } => {
                // The view counts nothing of the node any more, so a charge that waited for its
                // report ends. An attempt stays: the channel may be back in a second, and only
                // silence tells that the node is lost.
                for operation in self.track.take_commits(&node) {
                    self.end_commit(operation);
                }
                ctx.claims.forget(&node);
                ctx.board.forget(&node.node_id);
            }
            NodeEvent::Attached { node } => {
                // Ask at once about every create at the node with no end: an unknown outcome,
                // and a create the node took whose `create_settled` may have gone with the
                // channel that ended, since nothing repeats it.
                for operation in self.track.open_at(&node) {
                    self.change(operation, &node, |attempt| {
                        // A question the old channel carried gets no answer any more.
                        attempt.asked_at = None;
                        attempt.query_due = Some(now);
                    });
                    self.wake = true;
                }
                // A cancel the node may have missed is sent again: it can hear it now.
                let mut missed = self.track.lapsed_at(&node);
                missed.extend(self.track.cancelling_at(&node));
                for operation in missed {
                    self.change(operation, &node, |attempt| attempt.cancel_again(now));
                    self.wake = true;
                }
            }
        }
    }

    /// The charge of an accepted create ends: a report shows it, or no report will.
    fn end_commit(&mut self, operation: OperationId) {
        if self.fair.charge_phase(operation) == Some(ChargePhase::Creating) {
            let _ = self.fair.charge(operation, ChargeEvent::ReportReached);
        }
    }

    /// A node answered a question about the attempt at `node`, or did not.
    fn answered(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        answer: Result<Option<wire::CreateReply>>,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        let silent = answer.is_err();
        self.change(operation, node, |attempt| {
            let asked = attempt.asked_at.take();
            attempt.unanswered_at = if silent { asked.or(Some(now)) } else { None };
        });
        let reply = match answer {
            Ok(Some(reply)) => reply,
            Ok(None) => {
                self.pass_over(operation, node, PassedOver::NoRecord, now);
                return;
            }
            Err(_) => return,
        };
        let phase = self.attempt_phase(operation, node);
        match convert::reply(&reply, operation, phase) {
            Ok(NodeReply::Indeterminate) | Err(_) => {}
            Ok(NodeReply::Creating(accepted)) => {
                // Still on its way: the node was weighed and the create counted when it was
                // accepted, or will be when it ends.
                let Some(op) = self.operations.get(&operation) else {
                    return;
                };
                if !op.waits_on(node) {
                    if op.placed.as_ref() != Some(node) {
                        self.went_on_accepted(operation, node, accepted, true, ctx, now);
                    }
                    return;
                }
                if self.was_admitted(operation, node) {
                    return;
                }
                let owns_charge = op.owns_charge(node);
                self.set_knowledge(operation, node, AttemptKnowledge::Admitted);
                self.note_creating(operation, node, accepted.sandbox, now);
                self.accepted_charge(
                    operation,
                    node,
                    accepted.capacity_revision,
                    owns_charge,
                    ctx,
                );
                self.move_to(operation, OperationState::Committing);
            }
            Ok(reply) => self.apply_reply(operation, node, reply, ctx, now),
        }
    }

    /// The operation goes on without the attempt at `node`: the node is lost, has no record of it,
    /// or left the cell. What became of it stays in doubt until its cancel is answered, which
    /// also closes the door behind a create still on its way. It costs a retry; the create
    /// returns to the queue while retries and budget last.
    fn pass_over(&mut self, operation: OperationId, node: &NodeKey, why: PassedOver, now: UnixMs) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        let waits = op.waits_on(node);
        let owns_charge = op.owns_charge(node);
        let passed = self.change(operation, node, |attempt| {
            if !attempt.awaits_end() {
                return false;
            }
            attempt.passed_over = true;
            attempt.query_due = None;
            attempt.creating = false;
            attempt.cancel(now);
            true
        });
        if passed != Some(true) {
            return;
        }
        self.wake = true;
        PLACEMENT_METRICS.attempts_passed_over_total.with(why).inc();
        if !waits {
            if owns_charge {
                self.drop_charge(operation, true);
            }
            return;
        }
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        if op.retries_left > 0 {
            op.retries_left -= 1;
            self.requeue(operation, Requeue::NodeLost, now);
        } else {
            self.drop_charge(operation, true);
            self.fail(
                operation,
                Reason::Unplaced(Unplaced::OutcomeAmbiguous),
                false,
                now,
            );
        }
    }

    /// A node answered a cancel: the attempt ended there, or its sandbox was already ready
    /// and is a stray to kill.
    fn cancel_answered(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        answer: Result<CancelAnswer>,
        ctx: &mut Context<'_>,
    ) {
        // Without an answer the cancel is sent again when it is due.
        let Ok(answer) = answer else {
            return;
        };
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        let owns_charge = op.owns_charge(node);
        if op.placed.as_ref() == Some(node) {
            self.note_end(operation, node, None);
            return;
        }
        let Some(attempt) = op.attempt_mut(node) else {
            return;
        };
        if attempt.ended {
            return;
        }
        let sandbox = attempt.sandbox;
        if answer == CancelAnswer::Ready {
            self.set_knowledge(operation, node, AttemptKnowledge::Admitted);
            // Too late: the sandbox is ready. Its charge waits for a report that shows it, and
            // the sandbox is killed.
            let revision = ctx.view.capacity_revision(node).saturating_add(1);
            self.accepted_charge(operation, node, revision, owns_charge, ctx);
            match sandbox {
                Some(sandbox) => {
                    self.stray(operation, node, sandbox, StrayReason::CancelledReady);
                }
                None => self.note_end(operation, node, None),
            }
        } else {
            self.set_knowledge(operation, node, AttemptKnowledge::Refused);
            self.note_end(operation, node, None);
            ctx.claims.release(node, operation);
            if owns_charge {
                self.drop_charge(operation, false);
            }
        }
    }

    /// Ends what the nodes that left the membership held. A node that is back at another
    /// incarnation lost everything it ran: an attempt that awaited its end there ends as a host
    /// fault, and its cancels are dropped. Of a node that is gone nothing is known: its attempts
    /// are passed over, and each cancel is tried once more at most.
    fn end_departed(&mut self, ctx: &Context<'_>, now: UnixMs) {
        let epoch = ctx.view.membership_epoch();
        if self.membership_epoch == Some(epoch) && !self.departed {
            return;
        }
        self.membership_epoch = Some(epoch);
        self.departed = false;
        let membership = ctx.view.membership();
        for node in self.track.nodes() {
            if membership.contains(&node) {
                continue;
            }
            if withdrawn(membership, &node) {
                for operation in self.track.open_at(&node) {
                    self.withdraw_attempt(operation, &node, now);
                }
                for operation in self
                    .track
                    .cancelling_at(&node)
                    .into_iter()
                    .chain(self.track.lapsed_at(&node))
                {
                    self.withdraw_attempt(operation, &node, now);
                }
            } else {
                for operation in self.track.cancelling_at(&node) {
                    self.change(operation, &node, |attempt| {
                        if attempt.cancel_until.is_some() {
                            attempt.cancel_until = Some(now);
                        }
                    });
                }
                for operation in self.track.open_at(&node) {
                    self.pass_over(operation, &node, PassedOver::NodeLeft, now);
                }
            }
            for operation in self.track.take_commits(&node) {
                self.end_commit(operation);
            }
        }
    }

    fn withdraw_attempt(&mut self, operation: OperationId, node: &NodeKey, now: UnixMs) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        let waits = op.waits_on(node);
        let owns_charge = op.owns_charge(node);
        let awaited = self.change(operation, node, |attempt| {
            let awaited = attempt.awaits_end();
            attempt.end();
            attempt.passed_over = true;
            if !attempt.knowledge.is_final() {
                attempt.knowledge = AttemptKnowledge::Refused;
            }
            awaited
        });
        let Some(awaited) = awaited else {
            return;
        };
        if !(awaited && waits) {
            if owns_charge {
                self.drop_charge(operation, true);
            }
            return;
        }
        self.wake = true;
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        // The host failed after it took the create.
        op.admitted_failed = true;
        let budget = op.request.not_after.since(now);
        match FailureClass::HostFault.decide(op.retries_left, budget) {
            RetryDecision::Retry => {
                op.retries_left -= 1;
                self.requeue(operation, Requeue::NodeLost, now);
            }
            RetryDecision::Replace | RetryDecision::Fail => {
                self.fail(operation, Reason::Unplaced(Unplaced::HostFaults), true, now);
            }
        }
    }

    /// One admission round at `now`.
    pub fn round(&mut self, ctx: &mut Context<'_>, now: UnixMs) -> Result<()> {
        self.round_seq += 1;
        PLACEMENT_METRICS.rounds_total.inc();
        ctx.view.keep(now);
        self.keep(ctx, now);

        // 1. End what nodes that left the membership held, then settle the local charges and
        // claims whose node reported the commit's capacity revision.
        self.end_departed(ctx, now);
        for node in ctx.view.take_fallen() {
            for operation in self.track.take_commits(&node) {
                self.end_commit(operation);
            }
            ctx.claims.settle(&node, u64::MAX, now);
        }
        for node in ctx.view.take_reported() {
            let revision = ctx.view.capacity_revision(&node);
            for operation in self.track.take_reached(&node, revision) {
                self.end_commit(operation);
            }
            ctx.claims.settle(&node, revision, now);
        }

        // 2. Forget terminal operations older than ten minutes that hold no charge.
        self.forget_old(now);

        // 3. Reconcile the attempts whose end the engine waits for.
        self.reconcile(ctx, now);

        // 4. Send due cancels of attempts the operation let go.
        self.send_cancels(ctx, now);

        // 5. Load newly queued operations into the fairness, at most the queue load limit.
        self.load_pending(now);

        let admitted = self.admit(ctx, now);
        // Stock never waits: a build this round had no use for ends.
        for operation in std::mem::take(&mut self.builds) {
            if self.state(operation) == Some(OperationState::Queued) {
                self.decline_build(operation, now);
            }
        }
        if admitted.is_err() {
            // What the fairness adds up no longer adds up: every sum is made again from the
            // charges and queues it holds, and the next round admits from them.
            PLACEMENT_METRICS.fairness_rebuilds_total.inc();
            self.fair.rebuild().context(SchedulingSnafu)?;
        }
        self.gauge();
        admitted
    }

    /// Forgets idle shapes and expired claims, once in a while.
    fn keep(&mut self, ctx: &Context<'_>, now: UnixMs) {
        if self
            .kept_at
            .is_some_and(|last| now >= last && now.since(last) < KEEP_EVERY_MS)
        {
            return;
        }
        self.kept_at = Some(now);
        self.acquisition.prune(now);
        ctx.claims.sweep(now);
        for (pressure, shapes) in self.acquisition.census() {
            PLACEMENT_METRICS
                .pressure_shapes
                .with(pressure.into())
                .set(shapes);
        }
        let marked = ctx.board.census(now);
        PLACEMENT_METRICS.tripped_nodes.set(marked.tripped);
        PLACEMENT_METRICS.degraded_nodes.set(marked.degraded);
        PLACEMENT_METRICS.fault_subjects.set(marked.subjects);
    }

    fn gauge(&self) {
        let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        let queued = self.fair.queued() + self.pending.len();
        let ended = self.track.ended();
        let operations = &PLACEMENT_METRICS.operations;
        operations.with(OperationsIn::Queued).set(count(queued));
        operations.with(OperationsIn::Ended).set(count(ended));
        operations.with(OperationsIn::Sent).set(count(
            self.operations
                .len()
                .saturating_sub(queued)
                .saturating_sub(ended),
        ));
        for phase in [
            ChargePhase::Admitted,
            ChargePhase::Creating,
            ChargePhase::Indeterminate,
        ] {
            PLACEMENT_METRICS
                .charges
                .with(phase.into())
                .set(count(self.fair.charges_in(phase)));
        }
    }

    fn forget_old(&mut self, now: UnixMs) {
        while let Some(operation) = self.track.take_forgettable(now) {
            let Some(op) = self.operations.get(&operation) else {
                continue;
            };
            if self.fair.holds(operation)
                || op.dispatch.is_some()
                || op
                    .attempts
                    .iter()
                    .any(|attempt| attempt.cancel_due.is_some())
            {
                // Something about it is still under way: look again in a second.
                self.track.forget_at(operation, now.plus(KEEP_EVERY_MS));
                continue;
            }
            self.forget(operation);
        }
    }

    /// The admission half of a round.
    fn admit(&mut self, ctx: &mut Context<'_>, now: UnixMs) -> Result<()> {
        // 6. Take the node list from the view; with no live node, stop.
        let nodes = ctx.view.nodes();
        if !nodes.iter().any(|node| node.placeable) {
            return Ok(());
        }

        // 7. Read the live headroom and usage.
        let totals = ctx.view.totals().clone();
        self.fair
            .set_capacity(totals.capacity.clone())
            .context(SchedulingSnafu)?;
        self.fair
            .observe_all(&totals.observed())
            .context(SchedulingSnafu)?;
        for operation in self.fair.set_bound(ctx.view.bound().cloned()) {
            self.fail(operation, Reason::Unsupported, false, now);
        }

        // 8. Ask the fairness for grants; 9. end what no node holds.
        let unreported = self.fair.unreported_charges();
        let mut round = Round::new(self.round_seq, now, &totals.headroom, unreported);
        let grants = self.fair.round(&mut round).context(SchedulingSnafu)?;
        for operation in grants.quota_exceeded {
            self.fail(operation, Reason::QuotaExceeded, false, now);
        }
        for operation in grants.unsupported {
            self.fail(operation, Reason::Unsupported, false, now);
        }

        // 10. Observe pressure for each grant's shape and start one dispatch per grant.
        let mut censuses: BTreeMap<ShapeDigest, agentrun_scheduling::Census> = BTreeMap::new();
        PLACEMENT_METRICS
            .grants_total
            .add(grants.grants.len() as u64);
        for grant in grants.grants {
            let operation = grant.operation();
            if let Err(error) = self.dispatch(grant, &nodes, &mut censuses, ctx, now) {
                // It ends this create and no other of the round.
                PLACEMENT_METRICS.dispatch_errors_total.inc();
                tracing::warn!(%operation, ?error, "a create could not be dispatched");
                self.fail(operation, Reason::Unplaced(Unplaced::Internal), true, now);
            }
        }
        Ok(())
    }

    fn load_pending(&mut self, now: UnixMs) {
        let mut loaded = 0;
        while loaded < QUEUE_LOAD_LIMIT {
            let Some(operation) = self.pending.pop_front() else {
                break;
            };
            let Some(op) = self.operations.get(&operation) else {
                continue;
            };
            if !op.pending_load || op.state != OperationState::Queued {
                continue;
            }
            loaded += 1;
            let create = QueuedCreate {
                operation,
                tenant: op.request.tenant,
                arrival: op.request.arrival,
                not_after: op.request.not_after,
                domain: self.domain.clone(),
                request: op.request.request.clone(),
            };
            self.unpend(operation);
            let refusal = match self.fair.enqueue(create) {
                Ok(refusal) => refusal,
                Err(error) => {
                    PLACEMENT_METRICS.dispatch_errors_total.inc();
                    tracing::warn!(%operation, ?error, "a create could not be queued");
                    self.fail(operation, Reason::Unplaced(Unplaced::Internal), true, now);
                    continue;
                }
            };
            match refusal {
                None => {}
                Some(EnqueueRefusal::QueueFull) => {
                    self.fail(operation, Reason::QueueFull, false, now);
                }
                Some(EnqueueRefusal::RunningLimit) => {
                    self.fail(operation, Reason::QuotaExceeded, false, now);
                }
                Some(EnqueueRefusal::LargerThanEveryNode) => {
                    self.fail(operation, Reason::Unsupported, false, now);
                }
            }
        }
    }

    /// Follows the attempts whose end the engine waits for. A node is lost for an attempt when it
    /// said nothing for its silent beats and the direct way to it failed too: its channel ended
    /// and no dial brought it back, or a question sent since its last frame got no answer.
    /// Silence alone may be a late beat of a healthy node.
    fn reconcile(&mut self, ctx: &mut Context<'_>, now: UnixMs) {
        // Loss is a property of the node: judged once for each node with an open attempt.
        let silent: Vec<NodeKey> = self
            .track
            .open_nodes()
            .filter(|node| ctx.view.is_silent(node, now))
            .cloned()
            .collect();
        for node in silent {
            let attached = ctx.view.is_attached(&node);
            let Some(heard) = ctx.view.last_heard(&node) else {
                continue;
            };
            for operation in self.track.open_at(&node) {
                let unanswered = self
                    .operations
                    .get(&operation)
                    .and_then(|op| op.attempt(&node))
                    .and_then(|attempt| attempt.unanswered_at)
                    .is_some_and(|asked| asked >= heard.at);
                if !attached || unanswered {
                    self.pass_over(operation, &node, PassedOver::NodeLost, now);
                }
            }
        }

        // Past the deadline the attempt ends ambiguous, with a cancel at its node, whose answer
        // is its end.
        while let Some((operation, node)) = self.track.end_due(now) {
            self.change(operation, &node, |attempt| {
                attempt.query_due = None;
                attempt.passed_over = true;
                attempt.cancel(now);
            });
            PLACEMENT_METRICS
                .attempts_passed_over_total
                .with(PassedOver::Deadline)
                .inc();
            self.fail(
                operation,
                Reason::Unplaced(Unplaced::OutcomeAmbiguous),
                false,
                now,
            );
        }

        // What still waits for a node ends too, also where its caller's word was lost.
        while let Some(operation) = self.track.take_expired(now) {
            self.expire(operation, now);
        }

        let lost_after = self
            .settings
            .node_request_timeout_ms
            .saturating_add(QUERY_INTERVAL_MS);
        for _ in 0..RECONCILE_PER_ROUND {
            let Some((operation, node)) = self.track.question_due(now) else {
                break;
            };
            let ask = self.change(operation, &node, |attempt| {
                attempt.query_due = Some(now.plus(QUERY_INTERVAL_MS));
                // One question at a time; one whose end was never told counts as unanswered.
                if let Some(asked) = attempt.asked_at {
                    if now.since(asked) < lost_after {
                        return false;
                    }
                    attempt.unanswered_at = Some(asked);
                }
                attempt.asked_at = Some(now);
                true
            });
            if ask == Some(true) {
                self.effects.push(Effect::Query { node, operation });
            }
        }
    }

    fn send_cancels(&mut self, ctx: &Context<'_>, now: UnixMs) {
        // A silence can end with the same channel: what lapsed during it is sent again.
        let speaks: Vec<NodeKey> = self
            .track
            .lapsed_nodes()
            .filter(|node| ctx.view.is_attached(node) && !ctx.view.is_silent(node, now))
            .cloned()
            .collect();
        for node in speaks {
            for operation in self.track.lapsed_at(&node) {
                self.change(operation, &node, |attempt| {
                    if attempt.unheard {
                        attempt.cancel_again(now);
                    }
                });
            }
        }

        while let Some((operation, node)) = self.track.cancel_due(now) {
            let Some(op) = self.operations.get(&operation) else {
                break;
            };
            let tenant = op.request.tenant;
            let refuses_from = op
                .request
                .not_after
                .plus(self.settings.clock_skew_allowance_ms);
            let member = ctx.view.membership().contains(&node);
            let silent = ctx.view.is_silent(&node, now);
            let sent = self.change(operation, &node, |attempt| {
                if attempt.cancel_until.is_some_and(|until| now > until) {
                    attempt.cancel_due = None;
                    attempt.lapsed = true;
                    attempt.unheard = silent;
                    return false;
                }
                // The first cancel is always sent. A node that is no member is told once.
                attempt.cancel_until.get_or_insert(if member {
                    refuses_from.max(now).plus(CANCEL_GRACE_MS)
                } else {
                    now
                });
                attempt.cancel_due = Some(now.plus(attempt.cancel_backoff_ms));
                attempt.cancel_backoff_ms =
                    (attempt.cancel_backoff_ms * 2).min(CANCEL_BACKOFF_MAX_MS);
                true
            });
            if sent == Some(true) {
                self.effects.push(Effect::Cancel {
                    node,
                    operation,
                    tenant,
                });
            } else {
                // The node can no longer begin the create. What became of it stays unknown; its
                // room is the tenant's again.
                self.release_lapsed(operation, &node);
            }
        }
    }

    fn release_lapsed(&mut self, operation: OperationId, node: &NodeKey) {
        if self
            .operations
            .get(&operation)
            .is_some_and(|op| op.owns_charge(node))
        {
            self.drop_charge(operation, true);
        }
    }

    fn dispatch(
        &mut self,
        grant: AdmissionGrant,
        nodes: &[Arc<agentrun_scheduling::NodeSnapshot>],
        censuses: &mut BTreeMap<ShapeDigest, agentrun_scheduling::Census>,
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) -> Result<()> {
        let operation = grant.operation();
        let Some(op) = self.operations.get_mut(&operation) else {
            return Ok(());
        };
        op.grant = Some(grant.clone());
        op.admitted_at = now;
        PLACEMENT_METRICS
            .step_seconds
            .with(Step::Queued)
            .observe_duration(millis(now.since(op.queued_at)));
        self.move_to(operation, OperationState::Admitted);
        self.move_to(operation, OperationState::Dispatching);
        let Some(op) = self.operations.get(&operation) else {
            return Ok(());
        };
        let request = Arc::clone(&op.request);
        let tried = op.tried.clone();
        let subjects = op.subjects.clone();
        let template_key = op.template_key.clone();
        let summary = op.summary();
        let shape = op.shape;
        let workload = op.workload;
        let domain = self.domain.clone();
        let demand = CreateDemand {
            operation,
            domain: &domain,
            request: &request.request,
            meanings: &request.meanings,
            constraints: &request.constraints,
            template_key: template_key.as_deref(),
            refusal: RefusalQuery {
                shape,
                workload,
                subjects: &subjects,
                holds_image: false,
            },
            stock_key: request.build_key(),
        };
        let carried: Vec<Subject> = subjects
            .iter()
            .filter(|subject| subject.keeps_fault_score())
            .cloned()
            .collect();
        let probe = Probe {
            demand,
            tried: &tried,
            carried: &carried,
        };
        let parked = self.parked(&request.request);
        let membership = ctx.view.membership().len();
        let lookup = Lookup {
            view: ctx.view,
            board: ctx.board,
            claims: ctx.claims,
            settings: &self.settings,
            now,
        };
        let (selection, _) = sample(nodes, &probe, &lookup, summary);
        match selection {
            Selection::Candidates {
                immediate,
                feasible,
            } => {
                let observed = *censuses
                    .entry(shape)
                    .or_insert_with(|| census(nodes, &probe, &lookup, membership, parked));
                let pressure = self.acquisition.observe(&request.request, &observed, now);
                let mib = request.request.get(MEMORY) >> 20;
                let input = MechanismInput {
                    pressure,
                    immediate: immediate.len(),
                    vcpus: u32::try_from(request.request.get(VCPU) / 1_000).unwrap_or(u32::MAX),
                    memory_mib: mib,
                    stock_build: request.build_key().is_some(),
                    calm: self.acquisition.is_calm(&request.request),
                };
                match mechanism(&input, &self.settings) {
                    Mechanism::Direct => {
                        let pool = if immediate.is_empty() {
                            &feasible
                        } else {
                            &immediate
                        };
                        match self.pick_direct(pool, ctx, now) {
                            Some((node, trial)) => {
                                self.start_direct(operation, &grant, node, trial, ctx, now)?;
                            }
                            None if input.stock_build => self.decline_build(operation, now),
                            None if self.settings.offers_enabled => {
                                let chosen =
                                    self.pick_tickets(&feasible, &immediate, 1, false, ctx, now);
                                self.start_tickets(operation, &grant, chosen, ctx, now)?;
                            }
                            None => self.requeue(operation, Requeue::Trial, now),
                        }
                    }
                    Mechanism::Tickets { fanout, room_first } => {
                        let chosen = self.pick_tickets(
                            &feasible,
                            &immediate,
                            fanout as usize,
                            room_first,
                            ctx,
                            now,
                        );
                        self.start_tickets(operation, &grant, chosen, ctx, now)?;
                    }
                    Mechanism::Declined => self.decline_build(operation, now),
                }
            }
            Selection::Unsupported => self.fail(operation, Reason::Unsupported, true, now),
            Selection::Requeue => self.requeue(operation, Requeue::NoRoom, now),
            Selection::AwaitingTrial => self.requeue(operation, Requeue::Trial, now),
            // This grant sent nothing, whatever an earlier attempt left: its charge goes.
            Selection::Unplaced(reason) => {
                self.fail(operation, Reason::Unplaced(reason), true, now);
            }
        }
        Ok(())
    }

    /// Ends a build of stock that is not sent, or whose one attempt left nothing: it is built from
    /// room nobody waits for, and whoever asked for it asks again later.
    fn decline_build(&mut self, operation: OperationId, now: UnixMs) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        if op.attempts.is_empty() {
            PLACEMENT_METRICS.stock_builds_declined_total.inc();
        }
        let why = Unplaced::of(op.summary());
        self.fail(operation, Reason::Unplaced(why), true, now);
    }

    /// The first immediate candidate, best first, that is not tripped, or the trial of one that
    /// is (a node whose trial another create holds is skipped).
    fn pick_direct(
        &mut self,
        candidates: &[Candidate],
        ctx: &Context<'_>,
        now: UnixMs,
    ) -> Option<(NodeKey, bool)> {
        for candidate in candidates {
            let node = candidate.node();
            match ctx.board.gate(node, now) {
                Gate::Open => return Some((node.clone(), false)),
                Gate::Trial if ctx.board.take_trial(node, now) => {
                    return Some((node.clone(), true));
                }
                Gate::Trial | Gate::Shut => {}
            }
        }
        None
    }

    fn pick_tickets(
        &mut self,
        feasible: &[Candidate],
        immediate: &[Candidate],
        fanout: usize,
        room_first: bool,
        ctx: &Context<'_>,
        now: UnixMs,
    ) -> Vec<(NodeKey, bool)> {
        let mut order: Vec<&Candidate> = Vec::with_capacity(feasible.len());
        if room_first {
            order.extend(immediate.iter());
            order.extend(
                feasible
                    .iter()
                    .filter(|candidate| candidate.standing != Standing::Immediate),
            );
        } else {
            order.extend(feasible.iter());
        }
        let mut chosen = Vec::with_capacity(fanout);
        for candidate in order {
            if chosen.len() >= fanout {
                break;
            }
            let node = candidate.node();
            if chosen.iter().any(|(picked, _)| picked == node) {
                continue;
            }
            match ctx.board.gate(node, now) {
                Gate::Open => chosen.push((node.clone(), false)),
                Gate::Trial if ctx.board.take_trial(node, now) => chosen.push((node.clone(), true)),
                Gate::Trial | Gate::Shut => {}
            }
        }
        chosen
    }

    fn start_direct(
        &mut self,
        operation: OperationId,
        grant: &AdmissionGrant,
        node: NodeKey,
        trial: bool,
        ctx: &Context<'_>,
        now: UnixMs,
    ) -> Result<()> {
        let chosen = [(node, trial)];
        let Some(op) = self
            .operations
            .get(&operation)
            .filter(|op| op.state.can_move_to(OperationState::Committing))
        else {
            self.give_back(&chosen, ctx, now);
            return Ok(());
        };
        let request = Arc::clone(&op.request);
        let constraints = match convert::wire_constraints(&request.constraints) {
            Ok(constraints) => constraints,
            Err(error) => {
                self.give_back(&chosen, ctx, now);
                return Err(error).context(WireSnafu);
            }
        };
        let [(node, trial)] = chosen;
        let wire_request = wire::TryCreateRequest {
            version: None,
            operation_id: operation.to_string(),
            node_id: node.node_id.to_string(),
            instance_uid: node.incarnation.to_string(),
            generation: grant.generation().get(),
            not_after_unix_ms: grant.not_after().0,
            domain_id: grant.domain().to_string(),
            resource_request: Some(agentrun_fact_wire::convert::wire_resource_vector(
                &request.request,
            )),
            workload: request.workload.clone(),
            meanings: request.meanings.iter().map(convert::wire_meaning).collect(),
            constraints: Some(constraints),
            scheduler_instance_id: self.scheduler.to_string(),
            budget_ms: grant.budget_ms(now),
        };

        self.dispatch_seq += 1;
        let dispatch = self.dispatch_seq;
        let Some(op) = self.operations.get_mut(&operation) else {
            return Ok(());
        };
        if trial {
            op.trials.push(node.clone());
        }
        op.state = OperationState::Committing;
        op.dispatch = Some(dispatch);
        op.tried.insert(node.clone());
        let sandbox = attempt_sandbox(ctx.view, &request, &node);
        op.attempts.push(Attempt::new(
            node.clone(),
            grant.generation(),
            sandbox,
            RejectionPhase::DirectCreate,
            now,
        ));
        PLACEMENT_METRICS
            .step_seconds
            .with(Step::Sent)
            .observe_duration(millis(now.since(op.admitted_at)));
        op.sent_at = now;
        ctx.claims.claim(
            &node,
            operation,
            request.request.clone(),
            request.build_key().cloned(),
            now,
        );
        self.effects.push(Effect::TryCreate {
            operation,
            dispatch,
            node,
            request: Box::new(wire_request),
        });
        Ok(())
    }

    fn start_tickets(
        &mut self,
        operation: OperationId,
        grant: &AdmissionGrant,
        chosen: Vec<(NodeKey, bool)>,
        ctx: &Context<'_>,
        now: UnixMs,
    ) -> Result<()> {
        if chosen.is_empty() {
            self.requeue(operation, Requeue::Trial, now);
            return Ok(());
        }
        let Some(op) = self.operations.get(&operation) else {
            return Ok(());
        };
        if !op.state.can_move_to(OperationState::WaitingNode) {
            return Ok(());
        }
        // Everything that can fail is built before anything changes: a create that cannot be
        // sent holds no trial, no pick and no place among its shape's waits.
        let request = Arc::clone(&op.request);
        let tickets = chosen
            .iter()
            .map(|(node, _)| {
                WaitTicket::new(WaitTicketParts {
                    ticket_id: ticket_id(operation, grant.generation(), node),
                    operation,
                    node: node.clone(),
                    scheduler: self.scheduler,
                    tenant: request.tenant,
                    domain: grant.domain().clone(),
                    generation: grant.generation(),
                    not_after: grant.not_after(),
                    arrival: request.arrival,
                    request: request.request.clone(),
                    meanings: request.meanings.clone(),
                    constraints: request.constraints.clone(),
                    warm_key: request.stock().map(|stock| stock.key.clone()),
                })
                .context(SchedulingSnafu)
            })
            .collect::<Result<Vec<_>>>();
        let constraints = convert::wire_constraints(&request.constraints).context(WireSnafu);
        let (tickets, constraints) = match (tickets, constraints) {
            (Ok(tickets), Ok(constraints)) => (tickets, constraints),
            (Err(error), _) | (_, Err(error)) => {
                self.give_back(&chosen, ctx, now);
                return Err(error);
            }
        };
        let create = wire::CreateWithOfferRequest {
            version: None,
            offer: None,
            resource_request: Some(agentrun_fact_wire::convert::wire_resource_vector(
                &request.request,
            )),
            workload: request.workload.clone(),
            meanings: request.meanings.iter().map(convert::wire_meaning).collect(),
            constraints: Some(constraints),
            budget_ms: grant.budget_ms(now),
            not_after_unix_ms: grant.not_after().0,
            scheduler_instance_id: self.scheduler.to_string(),
        };
        let redeem = Arc::new(Redeem {
            operation,
            create,
            take: request.stock().map(|stock| stock.take.clone()),
        });

        self.dispatch_seq += 1;
        let dispatch = self.dispatch_seq;
        let Some(op) = self.operations.get_mut(&operation) else {
            return Ok(());
        };
        op.state = OperationState::WaitingNode;
        op.dispatch = Some(dispatch);
        op.parked = true;
        *self.parked.entry(request.request.clone()).or_insert(0) += 1;
        // A ticket claims no room: its offer holds that at the node.
        op.trials.extend(
            chosen
                .into_iter()
                .filter_map(|(node, trial)| trial.then_some(node)),
        );
        self.effects.push(Effect::Tickets {
            operation,
            dispatch,
            tickets,
            redeem,
            reprobe_ms: self.settings.ticket_reprobe_ms,
        });
        Ok(())
    }

    /// Ends the trials taken for a dispatch that did not start.
    fn give_back(&mut self, chosen: &[(NodeKey, bool)], ctx: &Context<'_>, now: UnixMs) {
        for (node, trial) in chosen {
            if *trial {
                self.wake |= ctx.board.end_trial(node, now);
            }
        }
    }
}

#[cfg(test)]
#[path = "engine.test.rs"]
mod tests;

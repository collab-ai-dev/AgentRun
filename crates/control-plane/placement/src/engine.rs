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
use agentrun_identity::{OperationId, SandboxId, SchedulerInstanceId, TenantId};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    AdmissionGeneration, AdmissionGrant, Answer, AttemptKnowledge, AttemptSummary,
    BUSY_HOLD_MAX_MS, BUSY_HOLD_MIN_MS, ChargeEvent, ChargePhase, DomainId, EnqueueRefusal,
    FORGET_TERMINAL_AFTER_MS, FailureClass, FairScheduler, NodeErrorCode, NodeKey, OperationState,
    PlacementConstraints, PlacementSettings, Pressure, QUEUE_LOAD_LIMIT, QueuedCreate,
    RECONCILE_PER_ROUND, Refusal, RefusalWeight, RejectionCode, RejectionPhase, ResourceMeaning,
    ResourceVector, RetryDecision, Round, ShapeDigest, TenantLoad, TenantTerms, UnixMs, Unplaced,
    WaitTicket, WarmKeyText,
};
use ahash::AHashMap;
use snafu::ResultExt;

use crate::acquisition::Acquisition;
use crate::board::{FaultBoard, Trial};
use crate::choice::Order;
use crate::claims::InFlightClaims;
use crate::client::{CallOutcome, CancelAnswer};
use crate::create::Create;
use crate::error::{Result, SchedulingSnafu};
use crate::metrics::{
    AttemptResult, Mechanism as SentBy, OperationsIn, PLACEMENT_METRICS, PassedOver, Requeue, Step,
    StrayReason, WireRepair,
};
use crate::redeem::Redeem;
use crate::sample::census;
use crate::takes::TakeBoard;
use crate::track::{Filed, Track};
use crate::view::{Cell, NodeList, NodeView, running_of};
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
    /// Until when it may wait for a node, where that is sooner: the rest of its time is what its
    /// start is known to need, so a cell with no room is answered for when the wait is over.
    pub queue_until: UnixMs,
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
    /// How it came to be.
    pub born: Born,
}

/// How a placed sandbox came to be: which of its facts a caller can check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Born {
    /// The attempt started it: it carries the ID the attempt derives.
    Attempt,
    /// It was idle stock, which an offer named and a take handed over: it carries the ID of the
    /// operation that built it.
    Stock,
    /// The operation built it as stock for later takes; it carries the ID the attempt derives.
    Build,
}

/// An attempt that left: its node, and the sandbox it names there where that is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    pub(crate) node: NodeKey,
    pub(crate) sandbox: Option<SandboxId>,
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
        /// What the sandbox's own guest said; empty where it said nothing.
        told: String,
    },
    /// It was refused for good: by a node, or by the engine for a request no node runs.
    Rejected {
        /// The code, as read in the phase it arrived in.
        code: RejectionCode,
        /// What the refusal says: the node's detail, which names a code its phase rewrote, or
        /// why the engine refused the request.
        detail: String,
        /// Whether a node said it: its words are for the operator.
        by_node: bool,
    },
    /// Its deadline passed.
    DeadlineExceeded,
    /// The caller let it go.
    Cancelled,
    /// The same operation is already placed.
    Duplicate,
}

/// A create that was not placed: why, and the attempt ledger, every node an attempt of it was
/// dispatched to, in dispatch order, and the sandbox each attempt names. A failed create (an
/// ambiguous one above all) lists them, so its caller can end what it may have left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unplaceable {
    /// Why it was not placed.
    pub reason: Reason,
    /// The nodes its attempts went to, each once, in dispatch order.
    pub attempts: Vec<NodeKey>,
    /// The sandboxes its attempts name: the one each start derives at its node, also of a node
    /// that left since, and the idle one a take asked for and may have been given.
    pub sandboxes: Vec<SandboxId>,
    /// The nodes whose attempts name a sandbox the engine cannot tell: it knows no tag of them.
    pub unnamed: Vec<NodeKey>,
}

impl Unplaceable {
    /// A create refused before any attempt.
    pub fn before_any_attempt(reason: Reason) -> Self {
        Unplaceable {
            reason,
            attempts: Vec::new(),
            sandboxes: Vec::new(),
            unnamed: Vec::new(),
        }
    }

    /// A create the engine stopped before it could end, whose attempts went where `sent` says.
    /// One that sent nothing may be tried again at once.
    pub(crate) fn stopped(sent: Vec<Sent>) -> Self {
        let mut why = Self::before_any_attempt(Reason::Unplaced(if sent.is_empty() {
            Unplaced::NoCapacity
        } else {
            Unplaced::OutcomeAmbiguous
        }));
        for Sent { node, sandbox } in sent {
            why.name(&node, sandbox);
            why.attempts.push(node);
        }
        why
    }

    /// Names the sandbox of an attempt at `node`.
    fn name(&mut self, node: &NodeKey, sandbox: Option<SandboxId>) {
        match sandbox {
            Some(sandbox) if !self.sandboxes.contains(&sandbox) => self.sandboxes.push(sandbox),
            Some(_) => {}
            None if !self.unnamed.contains(node) => self.unnamed.push(node.clone()),
            None => {}
        }
    }

    /// The public answer of the reason.
    pub fn public_answer(&self) -> PublicAnswer {
        self.reason.public_answer()
    }

    /// Whether the create left no sandbox for sure: it sent nothing, or every attempt it sent
    /// ended. Only then is its quota charge given back.
    pub fn leaves_no_sandbox(&self) -> bool {
        !matches!(
            self.reason,
            Reason::Unplaced(Unplaced::OutcomeAmbiguous)
                | Reason::Failed {
                    class: FailureClass::Ambiguous,
                    ..
                }
        )
    }
}

impl From<EnqueueRefusal> for Reason {
    fn from(refusal: EnqueueRefusal) -> Self {
        match refusal {
            EnqueueRefusal::QueueFull => Reason::QueueFull,
            EnqueueRefusal::RunningLimit => Reason::QuotaExceeded,
            EnqueueRefusal::LargerThanEveryNode => Reason::Unsupported,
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
            by_node: false,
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
            Reason::Rejected {
                code: RejectionCode::DiskVersionNotFound,
                ..
            } => PublicCode::NotFound.answer(),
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
    /// Choose where a granted create goes, with [`Order::choose`], tell the engine, and send it;
    /// the sends below come of the choice.
    Dispatch(Box<Order>),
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
        /// The trials among them: a node's answer to its ticket ends its trial.
        trials: Vec<Trial>,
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
    /// The idle sandbox a take picked ended with the take: what its tenant was charged for it
    /// goes back, once however often it is told.
    StockEnded {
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
        /// What became of every attempt is known.
        ended: bool,
    },
    /// What became of every attempt of an answered operation is known now.
    Ended {
        /// The operation.
        operation: OperationId,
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

/// Why a dispatch sent nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsent {
    /// The create goes back to the queue.
    Requeue(Requeue),
    /// The create ends.
    Fail(Reason),
    /// A build of stock with no node to be sure of.
    Declined,
}

/// What a dispatch found.
#[derive(Debug)]
pub enum DispatchResult {
    /// The dispatch ended with nothing sent.
    Unsent {
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// Why.
        why: Unsent,
        /// The trials it took and has no use for.
        trials: Vec<Trial>,
    },
    /// A direct create is about to leave: told before the call, so the attempt is known while
    /// its answer is out. [`DispatchResult::Direct`] follows.
    Sending {
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// The node.
        node: NodeKey,
        /// The sandbox the attempt names there.
        sandbox: Option<SandboxId>,
        /// The trial of the node, where it is tripped.
        trial: Option<Trial>,
    },
    /// Wait tickets are about to leave. [`DispatchResult::Tickets`] follows.
    Waiting {
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
        /// The trials among the tickets.
        trials: Vec<Trial>,
    },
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
    /// The take board.
    pub takes: &'a TakeBoard,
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
fn attempt_sandbox(view: &NodeView, request: &Create, node: &NodeKey) -> Option<SandboxId> {
    view.inventory(node).map(|inventory| {
        SandboxId::create_attempt(
            request.tenant,
            request.operation,
            node.incarnation,
            inventory.tag,
        )
    })
}

/// Whether `sandbox` is the one the attempt of `operation` at `node` asked for: the idle sandbox an
/// offer named, else the ID both sides derive from the operation and the node's incarnation. Where
/// the attempt knows no tag of its node, the tag is read from the answer: the ID is of this
/// operation all the same, and whether the tag is the node's is the caller's to check.
fn names_its_own(
    op: Option<&Operation>,
    operation: OperationId,
    node: &NodeKey,
    sandbox: SandboxId,
) -> bool {
    let expected = op
        .and_then(|op| op.attempt(node))
        .and_then(|attempt| attempt.sandbox);
    expected.unwrap_or_else(|| {
        SandboxId::create_attempt(
            op.map_or(sandbox.tenant(), |op| op.request.tenant),
            operation,
            node.incarnation,
            sandbox.tag(),
        )
    }) == sandbox
}

/// A node answered a create with a sandbox it was not asked for. Nothing is done to that sandbox:
/// it may be another tenant's, and a node must not have a sandbox killed by naming it.
fn foreign_answer(operation: OperationId, node: &NodeKey, sandbox: SandboxId) {
    PLACEMENT_METRICS.foreign_answers_total.inc();
    tracing::error!(%node, %operation, %sandbox, "a node answered a create with a sandbox it was not asked for");
}

/// The holdings revision `node` last reported.
fn holdings_revision(view: &NodeView, node: &NodeKey) -> u64 {
    view.state(node)
        .and_then(|state| state.holdings())
        .map_or(0, |holdings| holdings.revision)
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
    request: Arc<Create>,
    state: OperationState,
    grant: Option<AdmissionGrant>,
    attempts: Vec<Attempt>,
    tried: BTreeSet<NodeKey>,
    /// The nodes that had no place for its ticket, and until when each asked to be left alone.
    busy: BTreeMap<NodeKey, UnixMs>,
    retries_left: u32,
    dispatch: Option<u64>,
    parked: bool,
    settled_at: Option<UnixMs>,
    /// When the engine looks whether its time is over, while its caller waits.
    expires_at: UnixMs,
    /// When it entered the queue, or last returned to it.
    queued_at: UnixMs,
    admitted_at: UnixMs,
    sent_at: UnixMs,
    trials: Vec<Trial>,
    /// What the refusals it met say together.
    refused: Option<RefusalWeight>,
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
            store_failed: self.store_failed,
            refused: self.refused,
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

fn millis(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// How long after the first round a create no node seen can hold may wait for the nodes that did
/// not report yet.
const SURVEY_MS: u64 = 30_000;

/// How often a create that a node starts is looked at once its time to find a node is over.
const QUEUE_CHECK_MS: u64 = 1_000;

/// How often the engine forgets idle shapes and expired claims.
const KEEP_EVERY_MS: u64 = 1_000;

/// The most shapes a round counts the cell for: creates that each pin a node of their own, or name
/// an image of their own, share no count, and past this many a create goes by what was last seen
/// of its request.
const CENSUSES_PER_ROUND: usize = 32;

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
    /// When the first round was.
    started: Option<UnixMs>,
    /// Whether a create no node seen can hold ends for that: most of the cell reported once, or
    /// [`SURVEY_MS`] passed since the first round.
    surveyed: bool,
    /// An attempt was filed at a node outside the membership.
    departed: bool,
    /// When the latest question or create was sent to each node that gave it no answer. An answer
    /// of the node, whatever it says, takes it out.
    unanswered: BTreeMap<NodeKey, UnixMs>,
    parked: AHashMap<ResourceVector, u64>,
    /// What each tenant holds whose holdings moved and the fairness has not observed.
    unobserved: BTreeMap<TenantId, ResourceVector>,
    /// The tenants whose creates waiting to be loaded moved since their loads were last taken.
    moved: BTreeSet<TenantId>,
    forgotten: Vec<OperationId>,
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
            started: None,
            surveyed: false,
            departed: false,
            unanswered: BTreeMap::new(),
            parked: AHashMap::new(),
            unobserved: BTreeMap::new(),
            moved: BTreeSet::new(),
            forgotten: Vec::new(),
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

    /// The pressure this replica reads for creates of `shape`.
    pub fn pressure(&self, shape: &ResourceVector) -> Pressure {
        self.acquisition.pressure(shape)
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
    /// limit. A driver with one thread submits here; the worker's callers submit at its door,
    /// which checks the same and hands the engine what it let in.
    pub fn submit(
        &mut self,
        request: PlaceRequest,
        now: UnixMs,
    ) -> std::result::Result<(), Reason> {
        if self.operations.contains_key(&request.operation) {
            return Err(Reason::Duplicate);
        }
        let create = Create::new(request, now)?;
        self.fair
            .terms(create.tenant)
            .admits(self.load(create.tenant))
            .map_err(Reason::from)?;
        self.enter(Arc::new(create), now);
        Ok(())
    }

    /// A tenant's load: what the fairness holds, and what waits to be loaded into it.
    pub fn load(&self, tenant: TenantId) -> TenantLoad {
        let mut load = self.fair.load(tenant);
        load.queued = load
            .queued
            .saturating_add(self.pending_by_tenant.get(&tenant).copied().unwrap_or(0));
        load
    }

    /// The load of each tenant whose load moved since the last call.
    pub fn take_loads(&mut self) -> Vec<(TenantId, TenantLoad)> {
        let mut moved = self.fair.take_moved();
        moved.append(&mut self.moved);
        moved
            .into_iter()
            .map(|tenant| (tenant, self.load(tenant)))
            .collect()
    }

    /// Takes the operations forgotten since the last call: their IDs name nothing any more.
    pub fn take_forgotten(&mut self) -> Vec<OperationId> {
        std::mem::take(&mut self.forgotten)
    }

    /// Stores a create that was let in `queued`; one the engine holds already changes nothing.
    pub fn enter(&mut self, create: Arc<Create>, now: UnixMs) {
        let (operation, tenant) = (create.operation, create.tenant);
        if self.operations.contains_key(&operation) {
            return;
        }
        let expires_at = create.queue_until.min(self.ends_at(&create));
        self.track.expire_at(operation, expires_at);
        if create.build_key().is_some() {
            self.builds.push(operation);
        }
        self.operations.insert(
            operation,
            Operation {
                request: create,
                state: OperationState::Queued,
                grant: None,
                attempts: Vec::new(),
                tried: BTreeSet::new(),
                busy: BTreeMap::new(),
                retries_left: self.settings.create_retries,
                dispatch: None,
                parked: false,
                settled_at: None,
                expires_at,
                queued_at: now,
                admitted_at: now,
                sent_at: now,
                trials: Vec::new(),
                refused: None,
                admitted_failed: false,
                store_failed: false,
                pending_load: true,
                left: None,
                placed: None,
            },
        );
        self.pending.push_back(operation);
        *self.pending_by_tenant.entry(tenant).or_insert(0) += 1;
        self.moved.insert(tenant);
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
        self.moved.insert(tenant);
        if let Some(count) = self.pending_by_tenant.get_mut(&tenant) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.pending_by_tenant.remove(&tenant);
            }
        }
    }

    /// When the engine stops waiting for a create: no node takes it any more, by any clock.
    fn ends_at(&self, request: &Create) -> UnixMs {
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
        self.track.answered(operation, op.expires_at);
        self.track
            .forget_at(operation, now.plus(FORGET_TERMINAL_AFTER_MS));
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        let outcome = outcome.map_err(|reason| {
            let mut why = Unplaceable::before_any_attempt(reason);
            why.attempts = op.ledger();
            for attempt in &op.attempts {
                // Stock a take was refused is somebody else's to take.
                if !attempt.takes_stock || attempt.knowledge != AttemptKnowledge::Refused {
                    why.name(&attempt.node, attempt.sandbox);
                }
            }
            why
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
        let ended = !op.in_doubt();
        self.effects.push(Effect::Settle {
            operation,
            outcome,
            ended,
        });
        // It is sent no more, and its record stays for a while: the large part of it goes now.
        if let Some(op) = self.operations.get_mut(&operation) {
            match Arc::get_mut(&mut op.request) {
                Some(create) => create.end(),
                // Its dispatch still reads it.
                None => op.request = Arc::new(op.request.ended()),
            }
        }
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
        let had_ended = attempt.ended;
        let result = change(attempt);
        let is = attempt.filed(ends_at);
        let ends = attempt.ended && !had_ended;
        self.track.refile(operation, node, &was, &is);
        if ends && op.caller_answered() && !op.in_doubt() {
            self.effects.push(Effect::Ended { operation });
        }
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
        self.forgotten.push(operation);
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

    /// The time `operation` was filed under came: its caller's, or what it had to find a node in.
    /// One that a node starts by then goes on, and is looked at again while it does: a node that
    /// has no room after all may still hand it a wait ticket.
    fn time_ended(&mut self, operation: OperationId, now: UnixMs) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        let ends_at = self.ends_at(&op.request);
        let starts = matches!(
            op.state,
            OperationState::Dispatching
                | OperationState::Committing
                | OperationState::Indeterminate
        );
        if now >= ends_at || !starts {
            self.expire(operation, now);
            return;
        }
        let expires_at = now.plus(QUEUE_CHECK_MS).min(ends_at);
        if let Some(op) = self.operations.get_mut(&operation) {
            op.expires_at = expires_at;
        }
        self.track.expire_at(operation, expires_at);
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

    /// Why an operation ends: `why`, unless an attempt of it may have left a sandbox. Then the
    /// end is ambiguous, whatever ended it: a caller told to try again would start a second one,
    /// and one told that nothing runs would look for nothing.
    fn end_reason(&self, operation: OperationId, why: Reason) -> Reason {
        let in_doubt = self
            .operations
            .get(&operation)
            .is_some_and(Operation::in_doubt);
        if in_doubt {
            Reason::Unplaced(Unplaced::OutcomeAmbiguous)
        } else {
            why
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
        self.move_to(operation, OperationState::Failed);
        self.settle(operation, Err(why), now);
    }

    /// Returns an operation to its place in the queue: its charge leaves, and the next
    /// admission raises its generation.
    fn requeue(&mut self, operation: OperationId, why: Requeue, now: UnixMs) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        if now > op.request.not_after.min(op.request.queue_until) {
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
            for trial in op.trials.drain(..) {
                // A create that waits for the trial's end goes on at once.
                self.wake |= ctx.board.end_trial(&trial, now);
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

    /// What a node's refusal of a create says of the node: a node that failed, or whose placement
    /// workers and their queue are full, is no good node for the next start either. One that says
    /// the deadline passed while the time left here is more than clocks may differ by has a clock
    /// nothing should be started by.
    fn weigh_refusal(
        &self,
        node: &NodeKey,
        operation: OperationId,
        refusal: &NodeRejection,
        ctx: &Context<'_>,
        now: UnixMs,
    ) {
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        let left = op.request.not_after.since(now);
        let skewed = refusal.code() == RejectionCode::RequestDeadlineExceeded
            && left > self.settings.clock_skew_allowance_ms;
        let answer = if skewed {
            PLACEMENT_METRICS.clock_skew_refusals_total.inc();
            tracing::warn!(%node, %operation, left_ms = left, "a node says that a create's deadline passed: its clock runs ahead");
            Answer::Failed {
                class: FailureClass::HostFault,
            }
        } else {
            Answer::Rejected {
                code: refusal.code(),
                subject: refusal.subject(),
                retry_after_ms: refusal.retry_after_ms(),
            }
        };
        let holdings_revision = refusal
            .holdings_revision()
            .max(holdings_revision(ctx.view, node));
        ctx.board
            .weigh(node, answer, op.request.subjects(), holdings_revision, now);
    }

    /// Keeps what a refusal says of the create and of its shape at the node.
    fn recall(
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
        op.refused = op.refused.max(Some(RefusalWeight::of(refusal.code())));
        for repair in refusal.repairs() {
            PLACEMENT_METRICS
                .wire_repaired_total
                .with(WireRepair::of(*repair))
                .inc();
        }
        let create = Arc::clone(&op.request);
        let holdings_revision = holdings_revision(ctx.view, node);
        let capacity_revision = ctx.view.capacity_revision(node);
        let kept = Refusal {
            code: refusal.code(),
            subject: refusal.subject().cloned(),
            holdings_revision: refusal.holdings_revision(),
        };
        if !kept.is_remembered() {
            return;
        }
        ctx.view.remember(node, |memory| {
            memory.remember(
                &kept,
                &create.refusal_query(),
                agentrun_scheduling::NodeRevisions {
                    incarnation: node.incarnation,
                    capacity_revision,
                    holdings_revision,
                },
                now,
            );
        });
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
            DispatchResult::Unsent { operation, .. }
            | DispatchResult::Sending { operation, .. }
            | DispatchResult::Waiting { operation, .. }
            | DispatchResult::Direct { operation, .. }
            | DispatchResult::Redeeming { operation, .. }
            | DispatchResult::Tickets { operation, .. } => *operation,
        };
        self.apply_dispatch(result, ctx, now);
        self.settle_left(operation, now);
    }

    fn apply_dispatch(&mut self, result: DispatchResult, ctx: &mut Context<'_>, now: UnixMs) {
        match result {
            DispatchResult::Unsent {
                operation,
                dispatch,
                why,
                trials,
            } => {
                for trial in trials {
                    self.wake |= ctx.board.end_trial(&trial, now);
                }
                if self.take_dispatch(operation, dispatch) {
                    self.unsent(operation, why, now);
                }
            }
            DispatchResult::Sending {
                operation,
                dispatch,
                node,
                sandbox,
                trial,
            } => {
                if let Some(op) = self.dispatched(operation, dispatch) {
                    op.trials.extend(trial);
                    self.attempting(operation, &node, sandbox, RejectionPhase::DirectCreate, now);
                    self.cancel_if_left(operation, &node, now);
                }
            }
            DispatchResult::Waiting {
                operation,
                dispatch,
                trials,
            } => {
                let Some(op) = self.dispatched(operation, dispatch) else {
                    return;
                };
                op.trials.extend(trials);
                if op.state.is_settled() {
                    // The caller left before there was a wait to end.
                    self.effects.push(Effect::Abort { operation });
                    return;
                }
                op.parked = true;
                let shape = op.request.request.clone();
                *self.parked.entry(shape).or_insert(0) += 1;
                self.move_to(operation, OperationState::WaitingNode);
            }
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
                if self.dispatched(operation, dispatch).is_none() {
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
                self.cancel_if_left(operation, &node, now);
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

    /// The operation, where `dispatch` is the one it has under way.
    fn dispatched(&mut self, operation: OperationId, dispatch: u64) -> Option<&mut Operation> {
        self.operations
            .get_mut(&operation)
            .filter(|op| op.dispatch == Some(dispatch))
    }

    /// The caller left before the attempt was known: it is ended at its node.
    fn cancel_if_left(&mut self, operation: OperationId, node: &NodeKey, now: UnixMs) {
        if self.state(operation) == Some(OperationState::Cancelled) {
            self.cancel_attempt(operation, node, now);
        }
    }

    /// A dispatch ended with nothing sent: whatever an earlier attempt left, this grant's charge
    /// goes.
    fn unsent(&mut self, operation: OperationId, why: Unsent, now: UnixMs) {
        if self
            .operations
            .get(&operation)
            .is_none_or(|op| op.state.is_settled())
        {
            self.drop_charge(operation, false);
            return;
        }
        match why {
            Unsent::Requeue(why) => self.requeue(operation, why, now),
            // A node that did not report yet may take it.
            Unsent::Fail(Reason::Unsupported) if !self.surveyed => {
                self.requeue(operation, Requeue::NoRoom, now);
            }
            Unsent::Fail(why) => self.fail(operation, why, true, now),
            Unsent::Declined => self.decline_build(operation, now),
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

    /// What the nodes that refused tickets say. A ticket starts nothing, so its refusal says
    /// nothing of how starts go at the node: a full queue of tickets, which bounds what one tenant
    /// holds there, must not close the node to the others.
    fn ticket_refusals(
        &mut self,
        operation: OperationId,
        refusals: &[(NodeKey, NodeRejection)],
        ctx: &mut Context<'_>,
        now: UnixMs,
    ) {
        for (node, refusal) in refusals {
            self.recall(node, operation, refusal, ctx, now);
        }
        if let Some(op) = self.operations.get_mut(&operation) {
            // Counted from the ticket: the refusal came while the others still waited.
            let sent = op.admitted_at;
            op.busy.retain(|_, until| now < *until);
            op.busy.extend(
                refusals
                    .iter()
                    .filter(|(_, refusal)| refusal.code() == RejectionCode::NodeBusy)
                    .map(|(node, refusal)| {
                        let wait = refusal
                            .retry_after_ms()
                            .clamp(BUSY_HOLD_MIN_MS, BUSY_HOLD_MAX_MS);
                        (node.clone(), sent.plus(wait))
                    }),
            );
        }
        if refusals
            .iter()
            .any(|(_, refusal)| refusal.code() == RejectionCode::CapacityUnavailable)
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
        let sandbox = warm_sandbox.or_else(|| {
            let op = self.operations.get(&operation)?;
            attempt_sandbox(view, &op.request, node)
        });
        self.attempting(operation, node, sandbox, phase, now);
        if warm_sandbox.is_some()
            && let Some(attempt) = self
                .operations
                .get_mut(&operation)
                .and_then(|op| op.attempt_mut(node))
        {
            attempt.takes_stock = true;
        }
    }

    /// The operation commits toward `node`: an attempt of its current grant is about to leave.
    fn attempting(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        sandbox: Option<SandboxId>,
        phase: RejectionPhase,
        now: UnixMs,
    ) {
        self.move_to(operation, OperationState::Committing);
        if let Some(op) = self.operations.get_mut(&operation) {
            op.tried.insert(node.clone());
            let generation = op
                .grant
                .as_ref()
                .map_or(AdmissionGeneration::FIRST, AdmissionGrant::generation);
            op.attempts
                .push(Attempt::new(node.clone(), generation, sandbox, phase, now));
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
            CallOutcome::Answered(reply) => {
                self.unanswered.remove(node);
                convert::reply(&reply, operation, phase).ok()
            }
            CallOutcome::Unknown(_) => {
                let sent = self
                    .operations
                    .get(&operation)
                    .and_then(|op| op.attempt(node))
                    .map(|attempt| attempt.sent_at);
                if let Some(sent) = sent {
                    self.no_answer(node, sent);
                }
                None
            }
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
            NodeReply::Rejected(refusal)
                if refusal.code() == RejectionCode::CapacityUnavailable =>
            {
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
        // No answer and no report follows a call that never left.
        self.wake = true;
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
        let create = Arc::clone(&op.request);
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
        ctx.board
            .weigh(node, Answer::NoAnswer, create.subjects(), 0, now);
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
                if names_its_own(None, operation, node, accepted.sandbox) {
                    self.stray(
                        operation,
                        node,
                        accepted.sandbox,
                        StrayReason::UnknownOperation,
                    );
                } else {
                    foreign_answer(operation, node, accepted.sandbox);
                }
            }
            return;
        };
        let create = Arc::clone(&op.request);
        let subjects = create.subjects();
        let owns_charge = op.owns_charge(node);
        let placed_here = op.placed.as_ref() == Some(node);
        // The caller's ticket and every kill follow the sandbox a node names, so a node is
        // believed only about the one sandbox it was asked for.
        let reply = match reply {
            NodeReply::Ready(accepted) | NodeReply::Creating(accepted)
                if !names_its_own(Some(op), operation, node, accepted.sandbox) =>
            {
                foreign_answer(operation, node, accepted.sandbox);
                ctx.board.weigh(
                    node,
                    Answer::Failed {
                        class: FailureClass::HostFault,
                    },
                    subjects,
                    0,
                    now,
                );
                NodeReply::Indeterminate
            }
            reply => reply,
        };
        let takes_stock = op.attempt(node).is_some_and(|attempt| attempt.takes_stock);
        if placed_here && !matches!(reply, NodeReply::Ready(_)) {
            // The caller has this attempt's ready sandbox: a stale answer changes nothing.
            return;
        }
        // The caller has its answer, or the operation went on without this attempt: what the
        // attempt made is a stray, and its answer moves the operation no further.
        let went_on = !op.waits_on(node) && !placed_here;
        if let NodeReply::Failed {
            stock: Some(stock), ..
        } = &reply
            && takes_stock
        {
            let own = names_its_own(Some(op), operation, node, stock.sandbox)
                && stock.sandbox.tenant() == create.tenant;
            match (own, stock.ended) {
                (true, true) => self.effects.push(Effect::StockEnded {
                    node: node.clone(),
                    operation,
                    sandbox: stock.sandbox,
                }),
                // It may still run, and hold its node's memory: its charge stays.
                (true, false) => {}
                (false, _) => foreign_answer(operation, node, stock.sandbox),
            }
        }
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
                ctx.board.weigh(node, answer, subjects, 0, now);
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
                        born: match create.kind {
                            _ if takes_stock => Born::Stock,
                            CreateKind::Create { .. } => Born::Attempt,
                            CreateKind::Build { .. } => Born::Build,
                        },
                    }),
                    now,
                );
            }
            NodeReply::Creating(accepted) => {
                ctx.board.weigh(node, Answer::Accepted, subjects, 0, now);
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
                self.weigh_refusal(node, operation, &refusal, ctx, now);
                self.recall(node, operation, &refusal, ctx, now);
                self.set_knowledge(operation, node, AttemptKnowledge::Refused);
                self.note_end(operation, node, None);
                if went_on {
                    if owns_charge {
                        self.drop_charge(operation, false);
                    }
                    return;
                }
                // Only a request no node runs, or a disk version that is not where the create was
                // sent for it, ends here. Any other refusal is of this node, which is left out: it
                // may have read the request as another sender's, have a clock that runs ahead, or
                // hold a cancel of an earlier attempt. This replica's own clock and its own caller
                // decide when the create is over.
                if refusal.code().ends_create() {
                    let why = Reason::Rejected {
                        code: refusal.code(),
                        detail: refusal.detail().to_owned(),
                        by_node: true,
                    };
                    self.fail(operation, why, true, now);
                } else {
                    self.requeue(operation, Requeue::Refused, now);
                }
            }
            NodeReply::Indeterminate => self.unknown(operation, node, ctx, now),
            // The sandbox was the stock's: that its guest does not serve says nothing of the
            // create, which starts one of its own.
            NodeReply::Failed {
                class: FailureClass::GuestFault,
                ..
            } if takes_stock => {
                ctx.board.weigh(node, Answer::TakeFault, subjects, 0, now);
                self.took_none(operation, node, went_on, owns_charge, now);
            }
            NodeReply::Failed {
                class, code, told, ..
            } => {
                ctx.claims.release(node, operation);
                ctx.board
                    .weigh(node, Answer::Failed { class }, subjects, 0, now);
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
                        self.fail(operation, Reason::Failed { class, code, told }, true, now);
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
            .weigh(node, Answer::Accepted, op.request.subjects(), 0, now);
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
        // An answer that comes after its node left: the next round ends what it holds there.
        self.departed |= !ctx.view.membership().contains(node);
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
                // silence tells that the node is lost. The claims at the node and what is held
                // against it went when the channel ended: by now the node's next channel may have
                // some of its own.
                for operation in self.track.take_commits(&node) {
                    self.end_commit(operation);
                }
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

    /// What was sent to `node` at `sent` got no answer.
    fn no_answer(&mut self, node: &NodeKey, sent: UnixMs) {
        let latest = self.unanswered.entry(node.clone()).or_insert(sent);
        *latest = sent.max(*latest);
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
        let asked = self
            .change(operation, node, |attempt| attempt.asked_at.take())
            .flatten();
        let reply = match answer {
            Ok(Some(reply)) => {
                self.unanswered.remove(node);
                reply
            }
            Ok(None) => {
                self.unanswered.remove(node);
                self.pass_over(operation, node, PassedOver::NoRecord, now);
                return;
            }
            Err(_) => {
                self.no_answer(node, asked.unwrap_or(now));
                return;
            }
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
                if !names_its_own(Some(op), operation, node, accepted.sandbox) {
                    foreign_answer(operation, node, accepted.sandbox);
                    return;
                }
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
        self.unanswered.remove(node);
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
        self.unanswered.retain(|node, _| membership.contains(node));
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

    /// One admission round at `now`: both its halves, with the view held for the whole of it.
    pub fn round(&mut self, ctx: &mut Context<'_>, now: UnixMs) -> Result<()> {
        let cell = self.look(ctx, now);
        self.admit(cell, now)
    }

    /// The half of a round that reads and keeps the view: ends what is over, and takes what
    /// admission reads. None while no node takes creates.
    pub fn look(&mut self, ctx: &mut Context<'_>, now: UnixMs) -> Option<Cell> {
        self.round_seq += 1;
        PLACEMENT_METRICS.rounds_total.inc();
        let judges = ctx.view.keep(now);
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
        if judges {
            self.pass_over_lost(ctx.view, now);
        }
        self.reconcile(now);

        // 4. Send due cancels of attempts the operation let go.
        self.send_cancels(ctx, now);

        // 5. Take the node list, the live room and the tenants' holdings that moved.
        let started = *self.started.get_or_insert(now);
        self.surveyed |= ctx.view.is_surveyed() || now.since(started) >= SURVEY_MS;
        ctx.view.cell()
    }

    /// The half of a round that grants: it reads what [`PlacementEngine::look`] took and not the
    /// view, so reports go on being applied beside it.
    pub fn admit(&mut self, cell: Option<Cell>, now: UnixMs) -> Result<()> {
        // 6. Load newly queued operations into the fairness, at most the queue load limit.
        self.load_pending(now);
        let admitted = match cell {
            Some(cell) => self.grant(cell, now),
            // No live node: everything waits.
            None => Ok(()),
        };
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

    fn grant(&mut self, cell: Cell, now: UnixMs) -> Result<()> {
        // 7. Read the live headroom and usage.
        // One tenant's usage that cannot be taken in, or an error half way through the grants,
        // stops nothing else of the round: it is told at its end, and every sum made again.
        self.unobserved.extend(cell.moved);
        let mut ended = self.fair.set_capacity(cell.capacity);
        while let Some((tenant, usage)) = self.unobserved.pop_first() {
            let running = running_of(&usage);
            ended = ended.and(self.fair.observe(tenant, usage, running));
        }
        for operation in self.fair.set_bound(cell.bound.filter(|_| self.surveyed)) {
            self.fail(operation, Reason::Unsupported, false, now);
        }

        // 8. Ask the fairness for grants; 9. end what no node holds.
        let unreported = self.fair.unreported_charges();
        let mut round = Round::new(self.round_seq, now, &cell.headroom, unreported);
        let (grants, filled) = self.fair.round(&mut round);
        for operation in grants.quota_exceeded {
            self.fail(operation, Reason::QuotaExceeded, false, now);
        }
        for operation in grants.unsupported {
            self.fail(operation, Reason::Unsupported, false, now);
        }

        // 10. Observe the pressure of each shape granted, once, and order one dispatch for each
        // grant.
        PLACEMENT_METRICS
            .grants_total
            .add(grants.grants.len() as u64);
        let mut pressures: AHashMap<ShapeDigest, (Pressure, bool)> = AHashMap::new();
        for grant in grants.grants {
            let Some(op) = self.operations.get(&grant.operation()) else {
                continue;
            };
            let create = Arc::clone(&op.request);
            let of_shape = match pressures.get(&create.shape()) {
                Some(known) => *known,
                None if pressures.len() < CENSUSES_PER_ROUND => {
                    let observed = self.observe_shape(&create, &cell.nodes, cell.membership, now);
                    pressures.insert(create.shape(), observed);
                    observed
                }
                None => self.pressure_of(&create.request),
            };
            self.dispatch(grant, create, &cell.nodes, of_shape, now);
        }
        ended.and(filled).context(SchedulingSnafu)
    }

    /// The pressure of `create`'s shape, and whether it is calm, after a census of the cell.
    fn observe_shape(
        &mut self,
        create: &Create,
        nodes: &NodeList,
        membership: usize,
        now: UnixMs,
    ) -> (Pressure, bool) {
        let shape = &create.request;
        let demand = create.demand(&self.domain);
        let counted = census(nodes, &demand, membership, self.parked(shape));
        // A shape no node can hold is refused by name: it says nothing of the room there is.
        if counted.feasible > 0 {
            self.acquisition.observe(shape, &counted, now);
        }
        self.pressure_of(shape)
    }

    /// The pressure of a shape as it was last observed, and whether it is calm.
    fn pressure_of(&self, shape: &ResourceVector) -> (Pressure, bool) {
        (
            self.acquisition.pressure(shape),
            self.acquisition.is_calm(shape),
        )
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
            if let Some(refusal) = refusal {
                self.fail(operation, refusal.into(), false, now);
            }
        }
    }

    /// Ends the attempts at lost nodes. A node is lost when it said nothing for its silent beats and
    /// the direct way to it failed too: its channel ended and no dial brought it back, or a question
    /// or a create sent since its last frame got no answer. Silence alone may be a late beat of a
    /// healthy node. One question without an answer tells of every attempt at the node: the
    /// questions of a round are bounded, and the attempts at a node are not.
    ///
    /// It looks at every node with an open attempt, so it runs as often as the view judges its
    /// nodes, and not once for each arrival.
    fn pass_over_lost(&mut self, view: &NodeView, now: UnixMs) {
        let silent: Vec<NodeKey> = self
            .track
            .open_nodes()
            .filter(|node| view.is_silent(node, now))
            .cloned()
            .collect();
        for node in silent {
            let Some(heard) = view.last_heard(&node) else {
                continue;
            };
            let unanswered = self
                .unanswered
                .get(&node)
                .is_some_and(|sent| *sent >= heard.at);
            if view.is_attached(&node) && !unanswered {
                continue;
            }
            for operation in self.track.open_at(&node) {
                self.pass_over(operation, &node, PassedOver::NodeLost, now);
            }
        }
    }

    /// Follows the attempts whose end the engine waits for: ends those past their deadline and
    /// asks the nodes of the others.
    fn reconcile(&mut self, now: UnixMs) {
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
            self.time_ended(operation, now);
        }

        let lost_after = self
            .settings
            .node_request_timeout_ms
            .saturating_add(QUERY_INTERVAL_MS);
        for _ in 0..RECONCILE_PER_ROUND {
            let Some((operation, node)) = self.track.question_due(now) else {
                break;
            };
            let mut ended_untold = None;
            let ask = self.change(operation, &node, |attempt| {
                attempt.query_due = Some(now.plus(QUERY_INTERVAL_MS));
                // One question at a time; one whose end was never told counts as unanswered.
                if let Some(asked) = attempt.asked_at {
                    if now.since(asked) < lost_after {
                        return false;
                    }
                    ended_untold = Some(asked);
                }
                attempt.asked_at = Some(now);
                true
            });
            if let Some(asked) = ended_untold {
                self.no_answer(&node, asked);
            }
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

    /// Orders the dispatch of one grant: the choice of its node is made by who carries it out.
    fn dispatch(
        &mut self,
        grant: AdmissionGrant,
        create: Arc<Create>,
        nodes: &NodeList,
        (pressure, calm): (Pressure, bool),
        now: UnixMs,
    ) {
        let operation = grant.operation();
        self.move_to(operation, OperationState::Admitted);
        self.move_to(operation, OperationState::Dispatching);
        self.dispatch_seq += 1;
        let dispatch = self.dispatch_seq;
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        op.grant = Some(grant.clone());
        op.admitted_at = now;
        op.dispatch = Some(dispatch);
        PLACEMENT_METRICS
            .step_seconds
            .with(Step::Queued)
            .observe_duration(millis(now.since(op.queued_at)));
        self.effects.push(Effect::Dispatch(Box::new(Order {
            dispatch,
            grant,
            create,
            tried: op.tried.clone(),
            busy: op.busy.clone(),
            summary: op.summary(),
            nodes: nodes.clone(),
            pressure,
            calm,
            settings: self.settings,
            scheduler: self.scheduler,
        })));
    }

    /// Takes the effects with every dispatch among them chosen, each told to the engine before
    /// the next one chooses: what a driver with one thread carries out.
    pub fn take_chosen(&mut self, ctx: &mut Context<'_>, now: UnixMs) -> Vec<Effect> {
        let mut chosen = Vec::new();
        for effect in self.take_effects() {
            let Effect::Dispatch(order) = effect else {
                chosen.push(effect);
                continue;
            };
            let choice = order.choose(ctx.board, ctx.claims, ctx.takes, now);
            self.apply_result(choice.told, ctx, now);
            chosen.append(&mut self.effects);
            chosen.extend(choice.then);
        }
        chosen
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
}

#[cfg(test)]
#[path = "engine.test.rs"]
mod tests;

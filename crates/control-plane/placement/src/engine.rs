//! The placement engine of a scheduler replica: its operation table, its turns and rounds, and
//! what it does with each answer. The engine performs no I/O and waits for nothing: it is
//! handed the instant, the node view, the fault board and the in-flight account, and it answers
//! effects (calls to make, tickets to send, callers to answer) that the worker carries out.
//!
//! A round ends what an incarnation the membership replaced held, settles the local charges a
//! report reached, forgets old terminal operations, reconciles unknown attempts (and asks about
//! creates a node took whose end a channel lost), sends due cancels, takes the node list, reads
//! live headroom and usage, asks the fairness for grants, ends what no node holds, and starts one
//! dispatch per grant: a direct `TryCreate` to the best immediate candidate, or wait tickets.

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
use crate::error::{Result, SchedulingSnafu, malformed};
use crate::metrics::{PLACEMENT_METRICS, Step};
use crate::sample::{Lookup, Probe, census, sample};
use crate::view::NodeView;
use agentrun_placement_wire::convert::{self, NodeRejection, NodeReply, Offer};

/// The longest backoff between two cancels of one attempt.
pub const CANCEL_BACKOFF_MAX_MS: u64 = 2_000;

/// The first backoff between two cancels of one attempt.
pub const CANCEL_BACKOFF_MIN_MS: u64 = 200;

/// How often an unknown attempt's node is asked about it, as a backstop.
pub const QUERY_INTERVAL_MS: u64 = 1_000;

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
    /// The warm key of a stock build.
    pub warm_key: Option<WarmKeyText>,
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
}

impl Unplaceable {
    /// A create refused before any attempt.
    pub fn before_any_attempt(reason: Reason) -> Self {
        Unplaceable {
            reason,
            attempts: Vec::new(),
        }
    }

    /// The public answer of the reason.
    pub fn public_answer(&self) -> PublicAnswer {
        self.reason.public_answer()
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
        /// The create, to redeem an offer with.
        create: Arc<wire::CreateWithOfferRequest>,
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
    /// An offer was redeemed: the reply of `CreateWithOffer`.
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
    knowledge: AttemptKnowledge,
    /// The sandbox it names: the node's answer, else the ID the attempt derives at its node.
    sandbox: Option<SandboxId>,
    /// The node took the create (`creating`) and its end has not been heard.
    creating: bool,
    query_due: Option<UnixMs>,
    query_unanswered: bool,
    cancel_due: Option<UnixMs>,
    cancel_backoff_ms: u64,
    /// The operation went on without it: its node was lost or withdrawn, its node has no record
    /// of it, or it outlived its deadline.
    passed_over: bool,
    /// Its ready sandbox was reported a stray.
    strayed: bool,
    /// The phase its node answers it in, then and later: the create's settlement and the
    /// answer to a query about it are read in it.
    phase: RejectionPhase,
}

impl Attempt {
    fn new(
        node: NodeKey,
        generation: AdmissionGeneration,
        sandbox: Option<SandboxId>,
        phase: RejectionPhase,
    ) -> Self {
        Attempt {
            node,
            generation,
            phase,
            knowledge: AttemptKnowledge::Sent,
            sandbox,
            creating: false,
            query_due: None,
            query_unanswered: false,
            cancel_due: None,
            cancel_backoff_ms: CANCEL_BACKOFF_MIN_MS,
            passed_over: false,
            strayed: false,
        }
    }

    /// A create with no end the engine still waits for: its outcome is unknown, or its node took
    /// it and its end has not been heard.
    fn awaits_end(&self) -> bool {
        !self.passed_over && (self.knowledge == AttemptKnowledge::Unknown || self.creating)
    }

    /// Whether a round reconciles it: an unknown outcome, or a query due about a create its node
    /// took.
    fn reconciled(&self) -> bool {
        !self.passed_over
            && (self.knowledge == AttemptKnowledge::Unknown
                || (self.creating && self.query_due.is_some()))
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
    admitted_at: UnixMs,
    sent_at: UnixMs,
    trials: Vec<NodeKey>,
    summary: AttemptSummary,
    refusals: u32,
    fault_refusals: u32,
    pending_load: bool,
    /// The node of the sandbox the caller was answered with.
    placed: Option<NodeKey>,
}

impl Operation {
    fn caller_answered(&self) -> bool {
        self.settled_at.is_some()
    }

    /// Whether the attempt at `node` went out under the current grant, so its answers move the
    /// operation's local charge.
    fn owns_charge(&self, node: &NodeKey) -> bool {
        let Some(grant) = &self.grant else {
            return false;
        };
        self.attempts
            .iter()
            .rev()
            .find(|attempt| attempt.node == *node)
            .is_some_and(|attempt| attempt.generation == grant.generation())
    }

    /// Whether the operation still waits on the attempt at `node`: it is the attempt of the
    /// current grant, its node did not refuse it, the operation did not go on without it, and the
    /// caller has no answer.
    fn waits_on(&self, node: &NodeKey) -> bool {
        !self.state.is_settled()
            && self.owns_charge(node)
            && self
                .attempts
                .iter()
                .rev()
                .find(|attempt| attempt.node == *node)
                .is_some_and(|attempt| {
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
        subjects.push(Subject::RestoreFormat(format.clone()));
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
    commits: BTreeMap<OperationId, (NodeKey, u64)>,
    detached: BTreeSet<NodeKey>,
    parked: AHashMap<ResourceVector, u64>,
    effects: Vec<Effect>,
    round_seq: u64,
    dispatch_seq: u64,
    reconcile_cursor: Option<OperationId>,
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
            commits: BTreeMap::new(),
            detached: BTreeSet::new(),
            parked: AHashMap::new(),
            effects: Vec::new(),
            round_seq: 0,
            dispatch_seq: 0,
            reconcile_cursor: None,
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
                admitted_at: now,
                sent_at: now,
                trials: Vec::new(),
                summary: AttemptSummary::default(),
                refusals: 0,
                fault_refusals: 0,
                pending_load: true,
                placed: None,
            },
        );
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
        let outcome = outcome.map_err(|reason| Unplaceable {
            reason,
            attempts: op.ledger(),
        });
        // Each create's end, where the cell reads it: which node, or why none, after how many
        // attempts.
        let attempts = op.attempts.len();
        match &outcome {
            Ok(placed) => {
                tracing::info!(%operation, node = %placed.node, attempts, "a create is placed");
            }
            Err(why) => {
                let last = why
                    .attempts
                    .last()
                    .map(ToString::to_string)
                    .unwrap_or_default();
                tracing::info!(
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
        let Some(op) = self.operations.get(&operation) else {
            return;
        };
        if op.state.is_settled() {
            return;
        }
        let state = op.state;
        let in_flight = op.dispatch.is_some();
        let open: Vec<NodeKey> = op
            .attempts
            .iter()
            .filter(|attempt| attempt.awaits_end())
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
        if !answer_later {
            self.settle(operation, Err(Reason::Cancelled), now);
        }
    }

    /// Answers a caller that left while a dispatch ran, once its result is applied.
    fn settle_left(&mut self, operation: OperationId, now: UnixMs) {
        if self.operations.get(&operation).is_some_and(|op| {
            op.state == OperationState::Cancelled && op.dispatch.is_none() && !op.caller_answered()
        }) {
            self.settle(operation, Err(Reason::Cancelled), now);
        }
    }

    /// Lets an operation's local charge go by the event its phase meets: the node's end of a
    /// create not accepted, a lost node, or the report of an accepted one.
    fn drop_charge(&mut self, operation: OperationId, lost: bool) {
        let event = match self.fair.charge_phase(operation) {
            None => return,
            Some(ChargePhase::Admitted) => ChargeEvent::Refused,
            Some(ChargePhase::Indeterminate) if lost => ChargeEvent::NodeLost,
            Some(ChargePhase::Indeterminate) => ChargeEvent::Refused,
            Some(ChargePhase::Creating) => {
                self.commits.remove(&operation);
                ChargeEvent::ReportReached
            }
        };
        let _ = self.fair.charge(operation, event);
    }

    fn cancel_attempt(&mut self, operation: OperationId, node: &NodeKey, now: UnixMs) {
        if let Some(attempt) = self
            .operations
            .get_mut(&operation)
            .and_then(|op| op.attempt_mut(node))
            && attempt.cancel_due.is_none()
        {
            attempt.cancel_due = Some(now);
            attempt.cancel_backoff_ms = CANCEL_BACKOFF_MIN_MS;
        }
    }

    /// Fails an operation; `release` lets its local charge go (a definitive answer), else the
    /// charge waits for its node.
    fn fail(&mut self, operation: OperationId, why: Reason, release: bool, now: UnixMs) {
        self.unpend(operation);
        if release {
            self.commits.remove(&operation);
        }
        if release && self.fair.charge_phase(operation).is_some() {
            let event = match self.fair.charge_phase(operation) {
                Some(ChargePhase::Creating) => ChargeEvent::ReportReached,
                _ => ChargeEvent::Refused,
            };
            let _ = self.fair.charge(operation, event);
        }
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
    fn requeue(&mut self, operation: OperationId, now: UnixMs) {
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
        let create = QueuedCreate {
            operation,
            tenant: op.request.tenant,
            arrival: op.request.arrival,
            not_after: op.request.not_after,
            domain: self.domain.clone(),
            request: op.request.request.clone(),
        };
        let last = op.grant.clone();
        self.commits.remove(&operation);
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
    }

    fn end_trials(&mut self, operation: OperationId, ctx: &Context<'_>, now: UnixMs) {
        if let Some(op) = self.operations.get_mut(&operation) {
            for node in op.trials.drain(..) {
                ctx.board.end_trial(&node, now);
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
        op.refusals += 1;
        // Only a fault is a fault: a busy node (every placement worker and queue place taken)
        // refuses for want of room, so a create every node refused as busy ends with no
        // capacity, never as host faults. Both still weigh in the node's fault score below.
        if refusal.code == RejectionCode::NodeFault {
            op.fault_refusals += 1;
        }
        if refusal.code == RejectionCode::SnapshotNotReady {
            op.summary.snapshot_not_ready = true;
        }
        op.summary.all_refusals_faults = op.refusals > 0 && op.refusals == op.fault_refusals;
        let shape = op.shape;
        let workload = op.workload;
        let subjects = op.subjects.clone();
        let request = op.request.request.clone();
        let holdings_revision = ctx
            .view
            .state(node)
            .and_then(|state| state.holdings())
            .map_or(0, |holdings| holdings.revision);
        let capacity_revision = ctx
            .view
            .state(node)
            .and_then(|state| state.totals())
            .map_or(0, |totals| totals.capacity_revision);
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
        if refusal.code == RejectionCode::CapacityUnavailable {
            self.acquisition.feed(&request, true, now);
        }
    }

    /// Applies a dispatch's result.
    pub fn apply_result(&mut self, result: DispatchResult, ctx: &mut Context<'_>, now: UnixMs) {
        let operation = match &result {
            DispatchResult::Direct { operation, .. }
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
                    TicketsOutcome::Dropped { refusals } | TicketsOutcome::Reprobe { refusals } => {
                        self.ticket_refusals(operation, &refusals, ctx, now);
                        self.requeue(operation, now);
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
                            self.requeue(operation, now);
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
    }

    /// An offer was taken at `node`: the operation commits toward it. An offer of warm stock
    /// names its sandbox.
    fn offered(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        warm_sandbox: Option<SandboxId>,
        phase: RejectionPhase,
        view: &NodeView,
        now: UnixMs,
    ) {
        self.move_to(operation, OperationState::Offered);
        self.move_to(operation, OperationState::Committing);
        if let Some(op) = self.operations.get_mut(&operation) {
            op.tried.insert(node.clone());
            let generation = op
                .grant
                .as_ref()
                .map_or(AdmissionGeneration::FIRST, AdmissionGrant::generation);
            let sandbox = warm_sandbox.or_else(|| attempt_sandbox(view, &op.request, node));
            op.attempts
                .push(Attempt::new(node.clone(), generation, sandbox, phase));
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
        match outcome {
            CallOutcome::Answered(reply) => match convert::reply(&reply, operation, phase) {
                Ok(reply) => self.apply_reply(operation, node, reply, ctx, now),
                Err(_) => self.unknown(operation, node, ctx, now),
            },
            CallOutcome::Unknown(_) => self.unknown(operation, node, ctx, now),
        }
    }

    /// The phase the latest attempt of `operation` at `node` is answered in; a direct create's
    /// where the engine knows no attempt there.
    fn attempt_phase(&self, operation: OperationId, node: &NodeKey) -> RejectionPhase {
        self.operations
            .get(&operation)
            .and_then(|op| {
                op.attempts
                    .iter()
                    .rev()
                    .find(|attempt| attempt.node == *node)
            })
            .map_or(RejectionPhase::DirectCreate, |attempt| attempt.phase)
    }

    fn set_knowledge(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        knowledge: AttemptKnowledge,
    ) {
        if let Some(attempt) = self
            .operations
            .get_mut(&operation)
            .and_then(|op| op.attempt_mut(node))
            && let Ok(next) = attempt.knowledge.advance(knowledge)
        {
            attempt.knowledge = next;
            if next.is_final() {
                attempt.query_due = None;
            }
        }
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
        if let Some(attempt) = op.attempt_mut(node) {
            if attempt.knowledge.is_final() || attempt.passed_over {
                return;
            }
            attempt.knowledge = AttemptKnowledge::Unknown;
            attempt.query_due = Some(now);
        }
        op.summary.unanswered = true;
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

    /// Records what the node said of the attempt at `node`: the sandbox it names, and whether
    /// the node took the create and its end is still to come.
    fn note_attempt(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        sandbox: Option<SandboxId>,
        creating: bool,
    ) {
        if let Some(attempt) = self
            .operations
            .get_mut(&operation)
            .and_then(|op| op.attempt_mut(node))
        {
            if sandbox.is_some() {
                attempt.sandbox = sandbox;
            }
            attempt.creating = creating;
            if !creating && attempt.knowledge.is_final() {
                attempt.query_due = None;
            }
        }
    }

    /// Reports the sandbox of the attempt at `node` a stray, once for a ready one.
    fn stray(&mut self, operation: OperationId, node: &NodeKey, sandbox: SandboxId, ready: bool) {
        if let Some(attempt) = self
            .operations
            .get_mut(&operation)
            .and_then(|op| op.attempt_mut(node))
        {
            if attempt.strayed {
                return;
            }
            attempt.strayed = ready;
        }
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
                self.effects.push(Effect::Stray {
                    node: node.clone(),
                    operation,
                    sandbox: accepted.sandbox,
                });
            }
            return;
        };
        let subjects = op.subjects.clone();
        let request = op.request.request.clone();
        let owns_charge = op.owns_charge(node);
        let placed_here = op.placed.as_ref() == Some(node);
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
                ctx.board.weigh(node, Answer::Accepted, &subjects, 0, now);
                self.acquisition.feed(&request, false, now);
                self.set_knowledge(operation, node, AttemptKnowledge::Admitted);
                self.note_attempt(operation, node, Some(accepted.sandbox), false);
                self.accepted_charge(
                    operation,
                    node,
                    accepted.capacity_revision,
                    owns_charge,
                    ctx,
                );
                self.observe_accepted(operation, now);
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
                    }),
                    now,
                );
            }
            NodeReply::Creating(accepted) => {
                ctx.board.weigh(node, Answer::Accepted, &subjects, 0, now);
                self.acquisition.feed(&request, false, now);
                self.set_knowledge(operation, node, AttemptKnowledge::Admitted);
                self.note_attempt(operation, node, Some(accepted.sandbox), true);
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
                self.note_attempt(operation, node, None, false);
                if went_on {
                    if owns_charge {
                        self.drop_charge(operation, false);
                    }
                    return;
                }
                match refusal.code {
                    RejectionCode::InvalidRequest
                    | RejectionCode::DuplicateConflict
                    | RejectionCode::SenderMismatch => {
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
                    _ => self.requeue(operation, now),
                }
            }
            NodeReply::Indeterminate => self.unknown(operation, node, ctx, now),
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
                self.note_attempt(operation, node, None, false);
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
                if class == FailureClass::HostFault {
                    op.summary.admitted_failed = true;
                }
                if matches!(code, NodeErrorCode::StoreFailed) {
                    op.summary.internal = true;
                }
                match class.decide(op.retries_left, budget) {
                    RetryDecision::Replace => self.requeue(operation, now),
                    RetryDecision::Retry => {
                        op.retries_left -= 1;
                        self.requeue(operation, now);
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
                self.set_knowledge(operation, node, AttemptKnowledge::Refused);
                self.note_attempt(operation, node, None, false);
                if went_on {
                    if owns_charge {
                        self.drop_charge(operation, false);
                    }
                    return;
                }
                self.fail(
                    operation,
                    Reason::Failed {
                        class: FailureClass::Invalid,
                        code: NodeErrorCode::InvalidRequest,
                    },
                    true,
                    now,
                );
            }
        }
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
        self.note_attempt(operation, node, Some(accepted.sandbox), creating);
        self.accepted_charge(
            operation,
            node,
            accepted.capacity_revision,
            owns_charge,
            ctx,
        );
        self.cancel_attempt(operation, node, now);
        self.stray(operation, node, accepted.sandbox, !creating);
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
        if owns_charge {
            if matches!(
                self.fair.charge_phase(operation),
                Some(ChargePhase::Admitted | ChargePhase::Indeterminate)
            ) {
                let _ = self.fair.charge(operation, ChargeEvent::Accepted);
            }
            if self.fair.charge_phase(operation) == Some(ChargePhase::Creating) {
                self.commits.insert(operation, (node.clone(), revision));
            }
        }
        ctx.claims.until_revision(node, operation, revision);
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
            } => match answer {
                Ok(Some(reply)) => {
                    let phase = self.attempt_phase(operation, &node);
                    match convert::reply(&reply, operation, phase) {
                        Ok(NodeReply::Indeterminate) => {
                            self.query_later(operation, &node, now, false)
                        }
                        Ok(reply) => self.apply_reply(operation, &node, reply, ctx, now),
                        Err(_) => self.query_later(operation, &node, now, true),
                    }
                }
                Ok(None) => self.pass_over(operation, &node, false, now),
                Err(_) => self.query_later(operation, &node, now, true),
            },
            NodeEvent::Cancelled {
                node,
                operation,
                answer,
            } => self.cancel_answered(operation, &node, answer, now),
            NodeEvent::Detached { node } => {
                self.detached.insert(node.clone());
                ctx.claims.forget(&node);
                ctx.board.forget(&node.node_id);
            }
            NodeEvent::Attached { node } => {
                self.detached.remove(&node);
                // Ask at once about every create at the node with no end: an unknown outcome,
                // and a create the node took whose `create_settled` may have gone with the
                // channel that ended, since nothing repeats it.
                for op in self.operations.values_mut() {
                    for attempt in &mut op.attempts {
                        if attempt.node == node && attempt.awaits_end() {
                            attempt.query_due = Some(now);
                        }
                    }
                }
            }
        }
    }

    fn query_later(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        now: UnixMs,
        unanswered: bool,
    ) {
        if let Some(attempt) = self
            .operations
            .get_mut(&operation)
            .and_then(|op| op.attempt_mut(node))
        {
            attempt.query_due = Some(now.plus(QUERY_INTERVAL_MS));
            attempt.query_unanswered |= unanswered;
        }
    }

    /// An attempt its node has no record of, or on a lost node: passed over. The create returns
    /// to the queue while retries and budget last.
    fn pass_over(&mut self, operation: OperationId, node: &NodeKey, lost: bool, now: UnixMs) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        let waits = op.waits_on(node);
        let owns_charge = op.owns_charge(node);
        let Some(attempt) = op.attempt_mut(node) else {
            return;
        };
        if !attempt.awaits_end() {
            return;
        }
        attempt.passed_over = true;
        attempt.query_due = None;
        attempt.creating = false;
        if lost {
            // The outcome stays unknown: the cancel's answer tells whether a sandbox is left.
            attempt.cancel_due = Some(now);
        } else {
            attempt.knowledge = AttemptKnowledge::Refused;
        }
        let spend = lost && op.retries_left > 0;
        let retry_ok = !lost || op.retries_left > 0;
        if spend {
            op.retries_left -= 1;
        }
        if !waits {
            if owns_charge {
                self.drop_charge(operation, lost);
            }
            return;
        }
        if retry_ok {
            self.requeue(operation, now);
        } else {
            if self.fair.charge_phase(operation) == Some(ChargePhase::Indeterminate) {
                let _ = self.fair.charge(operation, ChargeEvent::NodeLost);
            }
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
        now: UnixMs,
    ) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        let owns_charge = op.owns_charge(node);
        let placed_here = op.placed.as_ref() == Some(node);
        let Some(attempt) = op.attempt_mut(node) else {
            return;
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(_) => {
                attempt.cancel_due = Some(now.plus(attempt.cancel_backoff_ms));
                attempt.cancel_backoff_ms =
                    (attempt.cancel_backoff_ms * 2).min(CANCEL_BACKOFF_MAX_MS);
                return;
            }
        };
        // The answer is the attempt's end: nothing about it is asked or cancelled again.
        attempt.cancel_due = None;
        attempt.query_due = None;
        attempt.creating = false;
        let sandbox = attempt.sandbox;
        if answer == CancelAnswer::Ready {
            if let Ok(next) = attempt.knowledge.advance(AttemptKnowledge::Admitted) {
                attempt.knowledge = next;
            }
            if placed_here {
                return;
            }
            // Too late: the sandbox is ready. Its charge waits for the node's report, and the
            // sandbox is killed.
            if owns_charge
                && matches!(
                    self.fair.charge_phase(operation),
                    Some(ChargePhase::Admitted | ChargePhase::Indeterminate)
                )
            {
                let _ = self.fair.charge(operation, ChargeEvent::Accepted);
                self.commits.insert(operation, (node.clone(), 0));
            }
            if let Some(sandbox) = sandbox {
                self.stray(operation, node, sandbox, true);
            }
        } else {
            if let Ok(next) = attempt.knowledge.advance(AttemptKnowledge::Refused) {
                attempt.knowledge = next;
            }
            if owns_charge && !placed_here {
                self.drop_charge(operation, false);
            }
        }
    }

    /// Ends what an incarnation the membership replaced held, since its runs are dead: an
    /// attempt that awaited its end ends as a host fault (the create retries while retries and
    /// budget last), a cancel or query due there is dropped, and a charge that waits for a report
    /// of the incarnation leaves.
    fn end_withdrawn(&mut self, ctx: &Context<'_>, now: UnixMs) {
        let membership = ctx.view.membership();
        let mut ended: Vec<(OperationId, NodeKey)> = Vec::new();
        for (operation, op) in &self.operations {
            for attempt in &op.attempts {
                let pending = attempt.awaits_end()
                    || attempt.cancel_due.is_some()
                    || attempt.query_due.is_some();
                if pending && withdrawn(membership, &attempt.node) {
                    ended.push((*operation, attempt.node.clone()));
                }
            }
        }
        for (operation, node) in ended {
            self.withdraw_attempt(operation, &node, now);
        }
        let stale: Vec<OperationId> = self
            .commits
            .iter()
            .filter(|(_, (node, _))| withdrawn(membership, node))
            .map(|(operation, _)| *operation)
            .collect();
        for operation in stale {
            self.commits.remove(&operation);
            if self.fair.charge_phase(operation) == Some(ChargePhase::Creating) {
                let _ = self.fair.charge(operation, ChargeEvent::ReportReached);
            }
        }
        self.detached.retain(|node| !withdrawn(membership, node));
    }

    fn withdraw_attempt(&mut self, operation: OperationId, node: &NodeKey, now: UnixMs) {
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        let waits = op.waits_on(node);
        let owns_charge = op.owns_charge(node);
        let Some(attempt) = op.attempt_mut(node) else {
            return;
        };
        let awaited = attempt.awaits_end();
        attempt.cancel_due = None;
        attempt.query_due = None;
        attempt.creating = false;
        attempt.passed_over = true;
        if !attempt.knowledge.is_final() {
            attempt.knowledge = AttemptKnowledge::Refused;
        }
        if !(awaited && waits) {
            if owns_charge {
                self.drop_charge(operation, true);
            }
            return;
        }
        // The host failed after it took the create.
        op.summary.admitted_failed = true;
        let budget = op.request.not_after.since(now);
        match FailureClass::HostFault.decide(op.retries_left, budget) {
            RetryDecision::Retry => {
                op.retries_left -= 1;
                self.requeue(operation, now);
            }
            RetryDecision::Replace | RetryDecision::Fail => {
                self.fail(operation, Reason::Unplaced(Unplaced::HostFaults), true, now);
            }
        }
    }

    /// One admission round at `now`.
    pub fn round(&mut self, ctx: &mut Context<'_>, now: UnixMs) -> Result<()> {
        self.round_seq += 1;
        ctx.view.prune_refusals(now);
        ctx.view.refresh(now);
        self.acquisition.prune(now);

        // 1. End what an incarnation the membership replaced held, then settle local charges
        // whose node report reached the commit's capacity revision.
        self.end_withdrawn(ctx, now);
        let reached: Vec<OperationId> = self
            .commits
            .iter()
            .filter(|(_, (node, revision))| {
                ctx.view
                    .state(node)
                    .and_then(|state| state.totals())
                    .is_some_and(|totals| totals.capacity_revision >= *revision)
            })
            .map(|(operation, _)| *operation)
            .collect();
        for operation in reached {
            self.commits.remove(&operation);
            if self.fair.charge_phase(operation) == Some(ChargePhase::Creating) {
                let _ = self.fair.charge(operation, ChargeEvent::ReportReached);
            }
        }
        let attached: Vec<NodeKey> = ctx.view.attached().cloned().collect();
        for node in &attached {
            let revision = ctx
                .view
                .state(node)
                .and_then(|state| state.totals())
                .map_or(0, |totals| totals.capacity_revision);
            ctx.claims.settle(node, revision, now);
        }

        // 2. Forget terminal operations older than ten minutes that hold no charge.
        let forget: Vec<OperationId> = self
            .operations
            .iter()
            .filter(|(operation, op)| {
                op.settled_at
                    .is_some_and(|at| now.since(at) >= FORGET_TERMINAL_AFTER_MS)
                    && !self.fair.holds(**operation)
                    && op.dispatch.is_none()
                    && op
                        .attempts
                        .iter()
                        .all(|attempt| attempt.cancel_due.is_none())
            })
            .map(|(operation, _)| *operation)
            .collect();
        for operation in forget {
            self.operations.remove(&operation);
            self.commits.remove(&operation);
        }

        // 4. Reconcile at most 64 operations with unknown attempts.
        self.reconcile(ctx, now);

        // 5. Send due cancels of attempts the operation let go.
        self.send_cancels(now);

        // Load newly queued operations into the fairness, at most the queue load limit.
        self.load_pending(now)?;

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
        let mut bound = ResourceVector::new();
        for node in nodes.iter().filter(|node| node.placeable) {
            let mut entries = Vec::new();
            let names: BTreeSet<_> = bound
                .iter()
                .map(|(name, _)| name.clone())
                .chain(node.allocatable.iter().map(|(name, _)| name.clone()))
                .collect();
            for name in names {
                entries.push((
                    name.clone(),
                    bound
                        .get(name.as_str())
                        .max(node.allocatable.get(name.as_str())),
                ));
            }
            bound = ResourceVector::from_sorted(entries).context(SchedulingSnafu)?;
        }
        for operation in self.fair.set_bound(Some(bound)) {
            self.fail(operation, Reason::Unsupported, false, now);
        }

        // 8. Ask the fairness for grants; 9. end what no node holds.
        let unreported = self.fair.unreported_charges().context(SchedulingSnafu)?;
        let mut round = Round::new(self.round_seq, now, &totals.headroom, &unreported);
        let grants = self.fair.round(&mut round).context(SchedulingSnafu)?;
        for operation in grants.quota_exceeded {
            self.fail(operation, Reason::QuotaExceeded, false, now);
        }
        for operation in grants.unsupported {
            self.fail(operation, Reason::Unsupported, false, now);
        }

        // 10. Observe pressure for each grant's shape and start one dispatch per grant.
        let mut censuses: BTreeMap<ShapeDigest, agentrun_scheduling::Census> = BTreeMap::new();
        for grant in grants.grants {
            self.dispatch(grant, &nodes, &mut censuses, ctx, now)?;
        }
        Ok(())
    }

    fn load_pending(&mut self, now: UnixMs) -> Result<()> {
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
            match self.fair.enqueue(create).context(SchedulingSnafu)? {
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
        Ok(())
    }

    fn reconcile(&mut self, ctx: &mut Context<'_>, now: UnixMs) {
        let skew = self.settings.clock_skew_allowance_ms;
        let silent_beats = u64::from(self.settings.node_silent_beats);
        let due: Vec<OperationId> = self
            .operations
            .iter()
            .filter(|(_, op)| op.attempts.iter().any(Attempt::reconciled))
            .map(|(operation, _)| *operation)
            .collect();
        // Resume after the operation reconciled last, so every one is reached in turn.
        let start = self.reconcile_cursor.map_or(0, |cursor| {
            due.partition_point(|operation| *operation <= cursor)
        });
        let candidates: Vec<OperationId> = due[start..]
            .iter()
            .chain(due[..start].iter())
            .take(RECONCILE_PER_ROUND)
            .copied()
            .collect();
        self.reconcile_cursor = candidates.last().copied();
        for operation in candidates {
            let Some(op) = self.operations.get(&operation) else {
                continue;
            };
            let not_after = op.request.not_after;
            let attempts: Vec<Attempt> = op
                .attempts
                .iter()
                .filter(|attempt| attempt.reconciled())
                .cloned()
                .collect();
            for attempt in attempts {
                let node = attempt.node.clone();
                let unknown = attempt.knowledge == AttemptKnowledge::Unknown;
                if unknown && now > not_after.plus(skew) {
                    // Past the deadline: the attempt ends ambiguous, with a cancel at its node.
                    // The operation goes on without it; the cancel's answer is its end.
                    self.cancel_attempt(operation, &node, now);
                    let Some(op) = self.operations.get_mut(&operation) else {
                        continue;
                    };
                    let answered = op.caller_answered();
                    if let Some(attempt) = op.attempt_mut(&node) {
                        attempt.query_due = None;
                        attempt.passed_over = true;
                    }
                    if !answered {
                        self.fail(
                            operation,
                            Reason::Unplaced(Unplaced::OutcomeAmbiguous),
                            false,
                            now,
                        );
                    }
                    continue;
                }
                if unknown {
                    let beat = ctx.view.beat_ms(&node).unwrap_or(5_000);
                    let silent = ctx
                        .view
                        .last_frame(&node)
                        .is_none_or(|last| now.since(last) >= silent_beats.saturating_mul(beat));
                    let unreachable = self.detached.contains(&node)
                        || attempt.query_unanswered
                        || ctx.view.last_frame(&node).is_none();
                    if !ctx.view.is_live(&node) && silent && unreachable {
                        self.pass_over(operation, &node, true, now);
                        continue;
                    }
                }
                if attempt.query_due.is_some_and(|due| due <= now) {
                    self.effects.push(Effect::Query {
                        node: node.clone(),
                        operation,
                    });
                    if let Some(attempt) = self
                        .operations
                        .get_mut(&operation)
                        .and_then(|op| op.attempt_mut(&node))
                    {
                        // An unknown outcome is asked again as a backstop; a create the node
                        // took is asked once, and its answer or the failed call asks again.
                        attempt.query_due = unknown.then(|| now.plus(QUERY_INTERVAL_MS));
                    }
                }
            }
        }
    }

    fn send_cancels(&mut self, now: UnixMs) {
        let mut cancels = Vec::new();
        for (operation, op) in &mut self.operations {
            for attempt in &mut op.attempts {
                if attempt.cancel_due.is_some_and(|due| due <= now) {
                    cancels.push(Effect::Cancel {
                        node: attempt.node.clone(),
                        operation: *operation,
                        tenant: op.request.tenant,
                    });
                    attempt.cancel_due = Some(now.plus(attempt.cancel_backoff_ms));
                    attempt.cancel_backoff_ms =
                        (attempt.cancel_backoff_ms * 2).min(CANCEL_BACKOFF_MAX_MS);
                }
            }
        }
        self.effects.extend(cancels);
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
            .observe_duration(millis(now.since(op.request.arrival)));
        self.move_to(operation, OperationState::Admitted);
        self.move_to(operation, OperationState::Dispatching);
        let Some(op) = self.operations.get(&operation) else {
            return Ok(());
        };
        let request = Arc::clone(&op.request);
        let tried = op.tried.clone();
        let subjects = op.subjects.clone();
        let template_key = op.template_key.clone();
        let summary = op.summary;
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
            stock_key: request.warm_key.as_ref(),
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
                    stock_build: request.warm_key.is_some(),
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
                                self.start_direct(operation, &grant, node, trial, ctx, now)
                            }
                            None if self.settings.offers_enabled => {
                                let chosen =
                                    self.pick_tickets(&feasible, &immediate, 1, false, ctx, now);
                                self.start_tickets(operation, &grant, chosen, ctx, now)?;
                            }
                            None => self.requeue(operation, now),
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
                }
            }
            Selection::Unsupported => self.fail(operation, Reason::Unsupported, true, now),
            Selection::Requeue | Selection::AwaitingTrial => self.requeue(operation, now),
            Selection::Unplaced(reason) => {
                let release = !matches!(reason, Unplaced::OutcomeAmbiguous);
                self.fail(operation, Reason::Unplaced(reason), release, now);
            }
        }
        Ok(())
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
    ) {
        self.dispatch_seq += 1;
        let dispatch = self.dispatch_seq;
        let Some(op) = self.operations.get_mut(&operation) else {
            return;
        };
        if trial {
            op.trials.push(node.clone());
        }
        if !op.state.can_move_to(OperationState::Committing) {
            return;
        }
        op.state = OperationState::Committing;
        op.dispatch = Some(dispatch);
        op.tried.insert(node.clone());
        let sandbox = attempt_sandbox(ctx.view, &op.request, &node);
        op.attempts.push(Attempt::new(
            node.clone(),
            grant.generation(),
            sandbox,
            RejectionPhase::DirectCreate,
        ));
        PLACEMENT_METRICS
            .step_seconds
            .with(Step::Sent)
            .observe_duration(millis(now.since(op.admitted_at)));
        op.sent_at = now;
        let request = &op.request;
        ctx.claims.claim(
            &node,
            operation,
            request.request.clone(),
            request.warm_key.clone(),
            now,
        );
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
            constraints: convert::wire_constraints(&request.constraints).ok(),
            scheduler_instance_id: self.scheduler.to_string(),
            budget_ms: grant.budget_ms(now),
        };
        self.effects.push(Effect::TryCreate {
            operation,
            dispatch,
            node,
            request: Box::new(wire_request),
        });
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
            self.requeue(operation, now);
            return Ok(());
        }
        self.dispatch_seq += 1;
        let dispatch = self.dispatch_seq;
        let Some(op) = self.operations.get_mut(&operation) else {
            return Ok(());
        };
        if !op.state.can_move_to(OperationState::WaitingNode) {
            return Ok(());
        }
        op.state = OperationState::WaitingNode;
        op.dispatch = Some(dispatch);
        op.parked = true;
        *self.parked.entry(op.request.request.clone()).or_insert(0) += 1;
        for (node, trial) in &chosen {
            if *trial {
                op.trials.push(node.clone());
            }
        }
        let request = Arc::clone(&op.request);
        let mut tickets = Vec::with_capacity(chosen.len());
        for (node, _) in &chosen {
            // A ticket claims no room, its offer holds that at the node; a stock build's is still a
            // pick the next build of its key must see.
            if let Some(key) = &request.warm_key {
                ctx.claims.claim(
                    node,
                    operation,
                    ResourceVector::new(),
                    Some(key.clone()),
                    now,
                );
            }
            let ticket = WaitTicket::new(WaitTicketParts {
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
                warm_key: request.warm_key.clone(),
            })
            .context(SchedulingSnafu)?;
            tickets.push(ticket);
        }
        let constraints = match convert::wire_constraints(&request.constraints) {
            Ok(constraints) => Some(constraints),
            Err(_) => return malformed("placement constraints", "not encodable"),
        };
        let create = Arc::new(wire::CreateWithOfferRequest {
            version: None,
            offer: None,
            resource_request: Some(agentrun_fact_wire::convert::wire_resource_vector(
                &request.request,
            )),
            workload: request.workload.clone(),
            meanings: request.meanings.iter().map(convert::wire_meaning).collect(),
            constraints,
            budget_ms: grant.budget_ms(now),
            not_after_unix_ms: grant.not_after().0,
            scheduler_instance_id: self.scheduler.to_string(),
        });
        self.effects.push(Effect::Tickets {
            operation,
            dispatch,
            tickets,
            create,
            reprobe_ms: self.settings.ticket_reprobe_ms,
        });
        Ok(())
    }
}

#[cfg(test)]
#[path = "engine.test.rs"]
mod tests;

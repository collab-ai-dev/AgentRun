//! The placement service: `NodePlacement`, on the fact listener with the node control token.
//!
//! - **The channel** (`PlacementChannel`): the scheduler's hello is checked (major, node,
//!   incarnation, a non-zero stream epoch, at least one known section; a first frame that is not
//!   a hello and a second hello end it), answered `hello_ack` with the same identity, the
//!   inventory and a full state report, in that order and before any other frame. From there
//!   the frames go first, from their queue (one place for each create the node can have in
//!   flight and `event_capacity` places for events; a frame that finds it full ends the
//!   channel), and a report of the node's newest state where it moved, after at most 64 frames.
//!   A newer epoch of a scheduler instance replaces its channel.
//! - **Creates** (`TryCreate`): judged before the reply, in order: the version; the node and
//!   incarnation; a known operation answers its record, where the request is the same;
//!   `not_after`; the domain; the workload and its shape; the constraints; the size of the empty
//!   node; the drain; the resources' meanings; a place among the creates the node holds, else
//!   `node_busy`; and the room, with the host memory. `creating` is answered once the room is
//!   held, with the capacity revision from which on the node's reports contain it. A placement
//!   worker then runs the create in the starts lane and settles it to the replica that sent it
//!   (`create_settled`). An end other than ready is kept 15 minutes; a ready create is known by
//!   its row; a capacity, busy or warm-ceiling refusal keeps none.
//! - **Tickets and offers** ([`offers`]): a wait ticket is judged as a create is and queued by
//!   the engine's placement actor, which answers `ticket_ack`, promotes heads to ready offers
//!   and ends tickets (`ticket_terminated`); the actor runs whenever the node's room moves, and
//!   every 100 ms. A create with an offer redeems the live offer it names once nothing can
//!   refuse it any more, then runs in the offer's room. A take runs the engine's take of warm
//!   stock, of an offered sandbox where the request names one.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_domain::BUSY_RETRY_AFTER_MS;
use agentrun_error::{
    Disposition, ErrorExt, InternalCode, PUBLIC_DETAIL_MAX, PublicCode, StackError,
    StatusCode as Closed, bounded,
};
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{FactPayload, compress};
use agentrun_identity::{InstanceId, OperationId, SandboxId, SemanticDigest, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_launch::{
    Charge, PreAdmissionClass, Refusal, RefusalCode, RefusalPhase, RefusalSubject, SandboxDemand,
};
use agentrun_node::{
    AcceptedCreate, CreateRefusal, Engine, EngineError, FactPlane, FenceReason, LaneKind, METRICS,
    PHASES, PhaseLabel, PlacedCreate,
};
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_placement_actor::OfferClaim;
use agentrun_placement_wire::PLACEMENT;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_server::NodePlacement;
use agentrun_scheduling::{NodeSnapshot, Unmet, disagreement, unmet_constraint};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use prost::Message;
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status, Streaming};

use crate::error::{NodeApiError, StoreSnafu};
use crate::facts::{State, StateEncoder, TenantOrdinals, admit, sections, status_of};
use crate::record::{Owner, beside, created_record, served_from_of};
use crate::server::Shared;
use crate::settings::PlacementBounds;
use crate::start::{Attempt, Bind, WorkloadStart, workload_start};

mod fetch;
mod offers;

pub(crate) use self::fetch::with_version;

use fetch::{Fetches, Missing};

/// How long the end of a create is kept for a query.
pub const COMMIT_REPLAY_TTL: Duration = Duration::from_secs(15 * 60);

/// The most bytes a workload holds: what the API server sends at most.
const WORKLOAD_MAX_BYTES: usize = agentrun_domain::WORKLOAD_BYTES_MAX;

/// Frames a channel's state report waits behind at most.
const FRAMES_PER_REPORT: u64 = 64;

/// Frames the transport holds unread before the writer waits.
const CHANNEL_OUT: usize = 64;

const MIB: u64 = 1 << 20;

/// What a placed create asks: a later delivery of its operation must ask the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    generation: u64,
    /// The digest of the resources, their meanings, the constraints and the workload.
    request: [u8; 32],
    workload: SemanticDigest,
}

impl Asked {
    fn of(
        generation: u64,
        resources: Option<&facts::ResourceVector>,
        meanings: &[wire::ResourceMeaning],
        constraints: Option<&wire::PlacementConstraints>,
        workload: &[u8],
    ) -> Self {
        // The parts travel as one message, so each one's end is told.
        let parts = wire::TryCreateRequest {
            resource_request: resources.cloned(),
            meanings: meanings.to_vec(),
            constraints: constraints.cloned(),
            ..wire::TryCreateRequest::default()
        };
        let workload = SemanticDigest::of_bytes(workload);
        let mut hash = Sha256::new();
        hash.update(workload.as_bytes());
        hash.update(parts.encode_to_vec());
        Asked {
            generation,
            request: hash.finalize().into(),
            workload,
        }
    }

    /// Why this request is no later delivery of the one the node `holds`, where it is not. One
    /// of a later generation is: the operation has one create here.
    fn differs_from(&self, holds: &Asked) -> Option<Refusal> {
        if self.request != holds.request {
            return Some(another_request());
        }
        (self.generation < holds.generation).then(|| {
            Refusal::new(
                RefusalCode::StaleGeneration,
                "a create of a lower generation than the operation's",
            )
        })
    }
}

fn another_request() -> Refusal {
    Refusal::new(
        RefusalCode::DuplicateConflict,
        "the operation asked for another create here",
    )
}

/// A kept end of a create.
#[derive(Clone, Debug)]
struct Kept {
    asked: Asked,
    /// How it ended; none for a ready create, whose row says what became of it.
    reply: Option<wire::CreateReply>,
    /// Whether it replaced the application its restore brought, which no row says.
    restarted: bool,
    until: Instant,
}

/// A create the node answered for and a placement worker runs.
#[derive(Clone, Debug)]
struct Holding {
    asked: Asked,
    accepted: wire::CreateAccepted,
    /// Whether the create replaces the application its restore brings.
    restarts: bool,
    /// Told when the create is cancelled: one that waits stops waiting.
    cancelled: Arc<Notify>,
}

/// The creates the node knows by their operation, beside its rows.
#[derive(Debug, Default)]
struct Records {
    holding: AHashMap<OperationId, Holding>,
    kept: AHashMap<OperationId, Kept>,
    /// The kept ends, the first to go first: each is kept as long.
    order: VecDeque<(Instant, OperationId)>,
}

/// What the records say of an operation.
#[derive(Clone, Debug)]
struct Recorded {
    asked: Asked,
    /// The answer; none where the row of the create has it.
    reply: Option<wire::CreateReply>,
    restarted: bool,
}

impl Records {
    fn find(&self, operation: &OperationId) -> Option<Recorded> {
        if let Some(holding) = self.holding.get(operation) {
            return Some(Recorded {
                asked: holding.asked,
                reply: Some(creating(operation, holding.accepted.clone())),
                restarted: false,
            });
        }
        self.kept.get(operation).map(|kept| Recorded {
            asked: kept.asked,
            reply: kept.reply.clone(),
            restarted: kept.restarted,
        })
    }

    /// Drops the ends kept their time.
    fn expire(&mut self, now: Instant) {
        while let Some((until, operation)) = self.order.front().copied()
            && until <= now
        {
            self.order.pop_front();
            if self
                .kept
                .get(&operation)
                .is_some_and(|kept| kept.until <= now)
            {
                self.kept.remove(&operation);
            }
        }
    }

    /// Ends a create the node held, and keeps how it ended. A refusal for want of room, of a
    /// place or of stock is not kept: the next delivery is judged again.
    fn end(&mut self, operation: OperationId, reply: &wire::CreateReply, now: Instant) {
        use wire::create_reply::Outcome;
        let Some(holding) = self.holding.remove(&operation) else {
            return;
        };
        let reply = match &reply.outcome {
            Some(Outcome::Ready(_)) => None,
            Some(Outcome::Rejected(rejection))
                if matches!(
                    wire::RejectionCode::try_from(rejection.code),
                    Ok(wire::RejectionCode::CapacityUnavailable
                        | wire::RejectionCode::NodeBusy
                        | wire::RejectionCode::WarmCeiling)
                ) =>
            {
                return;
            }
            _ => Some(reply.clone()),
        };
        let until = now + COMMIT_REPLAY_TTL;
        self.order.push_back((until, operation));
        self.kept.insert(
            operation,
            Kept {
                asked: holding.asked,
                reply,
                restarted: holding.restarts,
                until,
            },
        );
    }
}

fn creating(operation: &OperationId, accepted: wire::CreateAccepted) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: operation.to_string(),
        outcome: Some(wire::create_reply::Outcome::Creating(accepted)),
    }
}

/// One of the places for creates the node holds, given back when it is dropped.
#[derive(Debug)]
struct CreatePlace(Arc<AtomicUsize>);

impl CreatePlace {
    /// A place, where fewer than `limit` are taken.
    fn take(held: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        held.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |held| {
            (held < limit).then_some(held + 1)
        })
        .ok()?;
        Some(CreatePlace(Arc::clone(held)))
    }
}

impl Drop for CreatePlace {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A frame on its way to a channel's writer.
#[derive(Debug)]
struct Queued {
    payload: wire::node_frame::Payload,
    /// When the create it settles ended.
    ended: Option<Instant>,
}

/// One scheduler replica's attached channel.
#[derive(Clone, Debug)]
struct Attached {
    epoch: u64,
    frames: mpsc::Sender<Queued>,
    /// The scheduler asked for a full report.
    full: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    /// Wakes the writer for `full` and `ended`.
    woken: Arc<Notify>,
}

impl Attached {
    /// Queues a frame; a full queue ends the channel.
    fn push(&self, frame: Queued) -> bool {
        match self.frames.try_send(frame) {
            Ok(()) => true,
            Err(_) => {
                self.end();
                false
            }
        }
    }

    fn ask_full(&self) {
        self.full.store(true, Ordering::SeqCst);
        self.woken.notify_one();
    }

    fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        self.woken.notify_one();
    }
}

/// The placement service's state.
#[derive(Debug)]
pub(crate) struct PlacementState {
    bounds: PlacementBounds,
    /// When this process began to serve.
    since: Instant,
    channels: Mutex<AHashMap<String, Attached>>,
    records: Mutex<Records>,
    creates: Arc<AtomicUsize>,
    workers: Semaphore,
    fetches: Arc<Fetches>,
    /// Whether the placement actor runs.
    acting: AtomicBool,
}

impl PlacementState {
    pub(crate) fn new(bounds: PlacementBounds) -> Self {
        PlacementState {
            bounds,
            since: Instant::now(),
            channels: Mutex::new(AHashMap::new()),
            records: Mutex::new(Records::default()),
            creates: Arc::new(AtomicUsize::new(0)),
            workers: Semaphore::new(bounds.workers.max(1)),
            fetches: Arc::default(),
            acting: AtomicBool::new(false),
        }
    }

    /// Pushes a settled create to the replica that sent it; a reply that already carried the
    /// end is never pushed.
    fn settle(&self, scheduler: &str, reply: wire::CreateReply, ended: Instant) {
        let frame = Queued {
            payload: wire::node_frame::Payload::CreateSettled(reply),
            ended: Some(ended),
        };
        self.queue(scheduler, frame);
    }

    /// Queues a frame for `scheduler`, where its channel is attached.
    fn push(&self, scheduler: &str, payload: wire::node_frame::Payload) {
        let ended = None;
        self.queue(scheduler, Queued { payload, ended });
    }

    fn queue(&self, scheduler: &str, frame: Queued) {
        let attached = self.channels.lock().get(scheduler).cloned();
        if let Some(attached) = attached
            && !attached.push(frame)
        {
            self.detach(scheduler, &attached);
        }
    }

    fn detach(&self, scheduler: &str, attached: &Attached) {
        let mut channels = self.channels.lock();
        if channels
            .get(scheduler)
            .is_some_and(|held| Arc::ptr_eq(&held.ended, &attached.ended))
        {
            channels.remove(scheduler);
        }
    }
}

/// The wire code of a refusal's code.
fn rejection_code(code: RefusalCode) -> wire::RejectionCode {
    use RefusalCode as R;
    use wire::RejectionCode as W;
    match code {
        R::CapacityUnavailable => W::CapacityUnavailable,
        R::NodeBusy => W::NodeBusy,
        R::NodeFault => W::NodeFault,
        R::WarmCeiling => W::WarmCeiling,
        R::NodeDraining => W::NodeDraining,
        R::StaticInfeasible => W::StaticInfeasible,
        R::CatalogIncompatible => W::CatalogIncompatible,
        R::NodeInfeasible => W::NodeInfeasible,
        R::SnapshotNotReady => W::SnapshotNotReady,
        R::CreateCancelled => W::CreateCancelled,
        R::RequestDeadlineExceeded => W::RequestDeadlineExceeded,
        R::SenderMismatch => W::SenderMismatch,
        R::StaleGeneration => W::StaleGeneration,
        R::DuplicateConflict => W::DuplicateConflict,
        R::InvalidRequest => W::InvalidRequest,
        R::NodeIncarnationMismatch => W::NodeIncarnationMismatch,
        R::OfferInvalidOrExpired => W::OfferInvalidOrExpired,
        R::DiskVersionNotFound => W::DiskVersionNotFound,
    }
}

fn wire_phase(phase: RefusalPhase) -> wire::RejectionPhase {
    match phase {
        RefusalPhase::DirectCreate => wire::RejectionPhase::DirectCreate,
        RefusalPhase::TicketAdmission => wire::RejectionPhase::TicketAdmission,
        RefusalPhase::CreateWithOffer => wire::RejectionPhase::CreateWithOffer,
    }
}

fn subject(subject: &RefusalSubject) -> wire::RejectionSubject {
    use wire::rejection_subject::Kind;
    let value = subject.value().to_owned();
    let kind = match subject {
        RefusalSubject::Template(_) => Kind::Template(value),
        RefusalSubject::TemplateIdentity(_) => Kind::TemplateIdentity(value),
        RefusalSubject::Artifact(_) => Kind::Artifact(value),
        RefusalSubject::Origin(_) => Kind::Origin(value),
        RefusalSubject::CpuTemplate(_) => Kind::CpuTemplate(value),
        RefusalSubject::RestoreFormat(_) => Kind::RestoreFormat(value),
        RefusalSubject::Constraint(_) => Kind::Constraint(value),
        RefusalSubject::MemoryBackend(_) => Kind::MemoryBackend(value),
        RefusalSubject::RootRealization(_) => Kind::RootRealization(value),
        RefusalSubject::MountProvider(_) => Kind::MountProvider(value),
        RefusalSubject::NetworkPolicy(_) => Kind::NetworkPolicy(value),
    };
    wire::RejectionSubject { kind: Some(kind) }
}

/// Logs a refusal the node answers: a busy node at debug, every other at info, with its code,
/// detail and subject, so no refused create leaves no record.
fn log_refusal(operation: &str, refusal: &Refusal) {
    let code = refusal.code().as_str();
    let detail = refusal.detail();
    let subject = refusal
        .subject()
        .map(|subject| format!("{}:{}", subject.kind(), subject.value()));
    if refusal.code() == RefusalCode::NodeBusy {
        tracing::debug!(%operation, code, detail, subject, "a create is refused");
    } else {
        tracing::info!(%operation, code, detail, subject, "a create is refused");
    }
}

/// The wire rejection of a refusal in `phase`, counted and logged; a code illegal in its phase
/// is read as `invalid_request`. A create with an offer refused for room answers `node_fault`:
/// the offer promised that room, so the refusal is the node's fault, not the request's.
pub(crate) fn rejection(
    operation: &str,
    refusal: &Refusal,
    phase: RefusalPhase,
) -> wire::Rejection {
    let refusal = if refusal.code() == RefusalCode::CapacityUnavailable
        && phase == RefusalPhase::CreateWithOffer
    {
        tracing::warn!(%operation, %refusal, "a create with a live offer was refused for room");
        Refusal::new(
            RefusalCode::NodeFault,
            format!("a live offer's room was refused: {}", refusal.detail()),
        )
    } else {
        refusal.clone()
    }
    .in_phase(phase);
    METRICS
        .create_refusals_total
        .with(refusal.code().into())
        .inc();
    log_refusal(operation, &refusal);
    wire_rejection(operation, &refusal, phase)
}

fn wire_rejection(operation: &str, refusal: &Refusal, phase: RefusalPhase) -> wire::Rejection {
    wire::Rejection {
        operation_id: operation.to_owned(),
        code: rejection_code(refusal.code()) as i32,
        phase: wire_phase(phase) as i32,
        detail: refusal.detail().to_owned(),
        subject: refusal.subject().map(subject),
        holdings_revision: 0,
        retry_after_ms: refusal.retry_after_ms().unwrap_or(0),
        ticket_id: String::new(),
    }
}

fn rejected(operation: &str, refusal: Refusal, phase: RefusalPhase) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: operation.to_owned(),
        outcome: Some(wire::create_reply::Outcome::Rejected(rejection(
            operation, &refusal, phase,
        ))),
    }
}

fn failed(
    operation: &str,
    class: wire::FailureClass,
    code: wire::NodeErrorCode,
    detail: String,
) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: operation.to_owned(),
        outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
            class: class as i32,
            code: code as i32,
            phase: wire::RejectionPhase::DirectCreate as i32,
            detail,
            lost_stock: None,
            public_detail: String::new(),
        })),
    }
}

/// What a query answers of a create whose row ended. A create a restart ended answers `failed`
/// as its cancel record says: `host_fault`/`cancelled` where no VM of it was ever recorded,
/// `ambiguous` where one was, since tenant code may have run. A create a cancel ended is
/// refused `create_cancelled`; any other end failed at the host.
fn ended_outcome(
    operation: &str,
    end_reason: Option<&str>,
    restart_end: Option<agentrun_node_store::CancelEnd>,
) -> wire::create_reply::Outcome {
    use agentrun_node_store::CancelEnd;
    let failed = |class: wire::FailureClass, code: wire::NodeErrorCode, detail: &str| {
        wire::create_reply::Outcome::Failed(wire::CreateFailed {
            class: class as i32,
            code: code as i32,
            phase: wire::RejectionPhase::DirectCreate as i32,
            detail: detail.to_owned(),
            lost_stock: None,
            public_detail: String::new(),
        })
    };
    match (end_reason, restart_end) {
        (_, Some(CancelEnd::Cancelled)) => failed(
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::Cancelled,
            "a restart ended the create before any VM of it was recorded",
        ),
        (_, Some(CancelEnd::Ambiguous)) => failed(
            wire::FailureClass::Ambiguous,
            wire::NodeErrorCode::Ambiguous,
            "a restart ended the create after a VM of it was recorded",
        ),
        // The cancel answered the create itself: a query's answer of it is no refusal more.
        (Some("cancelled"), None) => wire::create_reply::Outcome::Rejected(wire_rejection(
            operation,
            &Refusal::new(RefusalCode::CreateCancelled, "cancelled"),
            RefusalPhase::DirectCreate,
        )),
        _ => failed(
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::VmmFailed,
            "the create's row ended",
        ),
    }
}

fn indeterminate(operation: &str) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: operation.to_owned(),
        outcome: Some(wire::create_reply::Outcome::Indeterminate(
            wire::CreateIndeterminate {},
        )),
    }
}

/// The failure class and node error code of an internal code met after admission.
fn failure_of(code: InternalCode) -> (wire::FailureClass, wire::NodeErrorCode) {
    use InternalCode as I;
    use wire::FailureClass as C;
    use wire::NodeErrorCode as N;
    match code {
        I::InvalidRequest => (C::Invalid, N::InvalidRequest),
        I::Unsupported | I::WireMismatch => (C::Invalid, N::Unsupported),
        I::Conflict | I::StaleRun | I::IdempotencyConflict => (C::Invalid, N::Conflict),
        I::NodeInfeasible | I::Infeasible | I::NotRestorable | I::StaleInstance => {
            (C::Refused, N::NodeInfeasible)
        }
        I::CapacityUnavailable
        | I::DiskFull
        | I::RootFull
        | I::MountsUnreconciled
        | I::WarmCeiling
        | I::RequestDeadlineExceeded
        | I::AttemptExpired => (C::Refused, N::CapacityUnavailable),
        I::AttemptCancelled | I::Cancelled => (C::Refused, N::Cancelled),
        I::ArtifactUnavailable | I::NoWarm | I::StockHeld | I::NotHere | I::NotHeld => {
            (C::HostFault, N::ArtifactUnavailable)
        }
        // The refusal of its own ends a create before this; any other call that meets it
        // named something that is not there.
        I::DiskVersionNotFound => (C::Invalid, N::InvalidRequest),
        I::RemoteUnavailable => (C::HostFault, N::RemoteUnavailable),
        I::NetworkUnavailable => (C::HostFault, N::NetworkUnavailable),
        I::BackingFailed => (C::HostFault, N::BackingFailed),
        I::StoreFailed => (C::HostFault, N::StoreFailed),
        I::BudgetExhausted => (C::HostFault, N::BudgetExhausted),
        // No placed create meets a startup build's own end.
        I::GuestNotReady | I::WarmNotReady | I::BuildSpoiled => (C::GuestFault, N::GuestNotReady),
        I::StartFailed => (C::GuestFault, N::StartFailed),
        I::Ambiguous | I::ArchiveInFlight | I::ArchiveSettling => (C::Ambiguous, N::Ambiguous),
        I::VmmFailed
        | I::AnchorSuperseded
        | I::ChainFull
        | I::NodeRegistrationRequired
        | I::NodeTagConflict
        | I::NodeTagTaken
        | I::AuthEpochConflict => (C::HostFault, N::VmmFailed),
    }
}

/// The refusal `error` answers a create with, where it is one: nothing was started, and the
/// scheduler may place the create elsewhere or answer it.
fn refusal_of(error: &NodeApiError) -> Option<Refusal> {
    if let Some(engine) = error.engine() {
        return match engine {
            EngineError::Refused { refusal, .. } => Some(refusal.clone()),
            EngineError::StaleInstance { .. } => Some(Refusal::new(
                RefusalCode::NodeIncarnationMismatch,
                "another incarnation of this node",
            )),
            EngineError::Cancelled { .. } => Some(Refusal::new(
                RefusalCode::CreateCancelled,
                engine.to_string(),
            )),
            EngineError::Recovering { .. } | EngineError::Halted { .. } => {
                Some(Refusal::busy(engine.to_string(), BUSY_RETRY_AFTER_MS))
            }
            EngineError::IdempotencyConflict { .. } => Some(Refusal::new(
                RefusalCode::DuplicateConflict,
                engine.to_string(),
            )),
            // The disk version a data disk begins as is not in this node's stores: the scheduler
            // ends the create on that, and holds nothing against this node.
            EngineError::DiskVersions {
                code: InternalCode::DiskVersionNotFound,
                what,
                ..
            } => Some(Refusal::new(RefusalCode::DiskVersionNotFound, what.clone())),
            // A start from a startup checkpoint the node has not built yet is the scheduler's
            // to answer as such, never a fault of this host: nothing was started.
            EngineError::SnapshotNotReady { template, .. } => Some(
                Refusal::new(RefusalCode::SnapshotNotReady, engine.to_string())
                    .with_subject(RefusalSubject::Template(template.clone())),
            ),
            _ => None,
        };
    }
    match error {
        NodeApiError::Invalid { .. }
        | NodeApiError::Body { .. }
        | NodeApiError::Domain { .. }
        | NodeApiError::Identity { .. } => {
            Some(Refusal::new(RefusalCode::InvalidRequest, error.to_string()))
        }
        NodeApiError::StaleInstance { .. } => Some(Refusal::new(
            RefusalCode::NodeIncarnationMismatch,
            error.to_string(),
        )),
        _ => None,
    }
}

/// The internal code a create that failed with `error` is classed by.
fn code_of(error: &NodeApiError) -> InternalCode {
    match error.status_code() {
        Closed::Internal(code) => code,
        // What is wrong with the request fails on every node; the rest is this host's.
        Closed::Public(answer) => match answer.code {
            PublicCode::InvalidRequest => InternalCode::InvalidRequest,
            PublicCode::UnsupportedCombination => InternalCode::Unsupported,
            PublicCode::CapacityUnavailable => InternalCode::CapacityUnavailable,
            PublicCode::ArtifactUnavailable => InternalCode::ArtifactUnavailable,
            _ => InternalCode::VmmFailed,
        },
    }
}

/// What a create that failed with `class` and `code` is counted as among the refused; none
/// where the host or the guest failed it, or its end is unknown.
fn refused_as(class: wire::FailureClass, code: wire::NodeErrorCode) -> Option<CreateRefusal> {
    use wire::NodeErrorCode as N;
    match (class, code) {
        (wire::FailureClass::Refused, N::NodeInfeasible) => Some(CreateRefusal::NodeInfeasible),
        (wire::FailureClass::Refused, N::Cancelled) => Some(CreateRefusal::CreateCancelled),
        (wire::FailureClass::Refused, _) => Some(CreateRefusal::CapacityUnavailable),
        (wire::FailureClass::Invalid, N::InvalidRequest) => Some(CreateRefusal::InvalidRequest),
        (wire::FailureClass::Invalid, _) => Some(CreateRefusal::Other),
        _ => None,
    }
}

/// Counts a create a route answers `error`, where the node refused it. A placed create's
/// refusals are counted as their replies are built.
pub(crate) fn count_refused(error: &NodeApiError) {
    let refused = match refusal_of(error) {
        Some(refusal) => Some(CreateRefusal::from(refusal.code())),
        None => {
            let (class, code) = failure_of(code_of(error));
            refused_as(class, code)
        }
    };
    if let Some(refused) = refused {
        METRICS.create_refusals_total.with(refused).inc();
    }
}

/// The reply of a create that did not end ready.
pub(crate) fn reply_of_error(
    operation: &str,
    error: &NodeApiError,
    phase: RefusalPhase,
) -> wire::CreateReply {
    if let Some(refusal) = refusal_of(error) {
        return rejected(operation, refusal, phase);
    }
    if let Some(engine) = error.engine()
        && !matches!(
            engine.disposition(),
            Disposition::NotApplied | Disposition::Gone
        )
    {
        return indeterminate(operation);
    }
    if matches!(error, NodeApiError::Lane { .. }) {
        return indeterminate(operation);
    }
    let (class, code) = failure_of(code_of(error));
    if class == wire::FailureClass::Ambiguous {
        return indeterminate(operation);
    }
    if let Some(refused) = refused_as(class, code) {
        METRICS.create_refusals_total.with(refused).inc();
    }
    tracing::warn!(
        %operation,
        class = class.as_str_name(),
        code = code.as_str_name(),
        %error,
        cause = %error.last(),
        "a placed create failed after its admission"
    );
    let mut reply = failed(operation, class, code, error.to_string());
    if let Some(wire::create_reply::Outcome::Failed(failed)) = &mut reply.outcome
        && let Some(told) = error.public_detail()
    {
        bounded(&told, PUBLIC_DETAIL_MAX).clone_into(&mut failed.public_detail);
    }
    reply
}

fn served(served: Option<internal::ServedFrom>) -> wire::ServedFrom {
    match served {
        Some(internal::ServedFrom::Warm) => wire::ServedFrom::Warm,
        Some(internal::ServedFrom::Snapshot) => wire::ServedFrom::Snapshot,
        Some(internal::ServedFrom::Template) => wire::ServedFrom::Template,
        None => wire::ServedFrom::Unspecified,
    }
}

/// The placement server.
pub struct PlacementServer<D: Driver + 'static> {
    shared: Arc<Shared<D>>,
}

impl<D: Driver + 'static> std::fmt::Debug for PlacementServer<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlacementServer").finish_non_exhaustive()
    }
}

/// The native network slots a placed create asks for.
fn network_slots(vector: Option<&facts::ResourceVector>) -> u64 {
    vector
        .into_iter()
        .flat_map(|vector| vector.entries.iter())
        .filter(|entry| entry.name == "native_network_slots")
        .map(|entry| entry.quantity)
        .sum()
}

/// The resources a placed create asks for, by the catalog: one sandbox, whole vCPUs, MiB.
fn shape(vector: Option<&facts::ResourceVector>) -> Option<internal::ResourceRequest> {
    let vector = vector?;
    let get = |name: &str| {
        vector
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .map_or(0, |entry| entry.quantity)
    };
    let known = ["sandbox", "vcpu", "memory", "disk", "native_network_slots"];
    if vector
        .entries
        .iter()
        .any(|entry| !known.contains(&entry.name.as_str()))
    {
        return None;
    }
    let (sandboxes, millicores, memory, disk) =
        (get("sandbox"), get("vcpu"), get("memory"), get("disk"));
    let whole = sandboxes == 1
        && millicores > 0
        && millicores % 1_000 == 0
        && memory > 0
        && memory % MIB == 0
        && disk % MIB == 0;
    whole.then(|| internal::ResourceRequest {
        vcpus: u32::try_from(millicores / 1_000).unwrap_or(u32::MAX),
        mem_mib: memory / MIB,
        // The disk a placement asks for is the root's and that of the scratch disks beside it.
        disk_mib: disk / MIB,
        scratch_mib: None,
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

impl<D: Driver + 'static> PlacementServer<D> {
    pub(crate) fn new(shared: Arc<Shared<D>>) -> Self {
        PlacementServer { shared }
    }

    /// Whether a request names this node's incarnation.
    fn ours(&self, node_id: &str, instance_uid: &str) -> bool {
        let identity = self.shared.engine.identity();
        node_id == identity.node_id().as_str()
            && InstanceId::parse(instance_uid).is_ok_and(|instance| instance == identity.instance())
    }

    fn version(
        version: Option<&agentrun_fact_wire::common::v1::ContractVersion>,
    ) -> Result<(), Status> {
        PLACEMENT
            .admit(version)
            .map(|_| ())
            .map_err(|error| Status::failed_precondition(error.to_string()))
    }

    /// Decodes a judged create's workload: the engine's create. One whose network names a policy
    /// the node does not hold is bound to it by its own task, once it is read: nobody's call
    /// waits for the cell.
    fn prepare(
        &self,
        create: &Judged<'_>,
        operation: OperationId,
    ) -> Result<WorkloadStart, NodeApiError> {
        let shared = &self.shared;
        let mut workload: internal::NodeWorkload = crate::boundary::internal(create.workload)?;
        let tenant = TenantId::parse(&workload.tenant_id)
            .map_err(|error| NodeApiError::invalid(error.to_string()))?;
        let identity = shared.engine.identity();
        if create.budget_ms > 0 {
            workload.budget_ms = workload.budget_ms.min(create.budget_ms);
        }
        let native = shared.settings.native();
        let sync = shared.settings.policy_sync.as_ref();
        let unbound = crate::start::lacks_policies(&native, sync, &tenant, &workload.network)
            .then(|| Box::new(workload.network.clone()));
        let bind = match unbound {
            Some(_) => Bind::Later,
            None => Bind::Now(native),
        };
        let start = workload_start(
            &workload,
            Some(&create.resources),
            Attempt {
                sandbox: SandboxId::create_attempt(
                    tenant,
                    operation,
                    identity.instance(),
                    identity.node_tag(),
                ),
                placement_operation_id: Some(operation),
                target_instance: Some(identity.instance()),
                not_after_ms: (create.not_after_ms != 0)
                    .then(|| i64::try_from(create.not_after_ms).unwrap_or(i64::MAX)),
                digest: create.asked.workload,
            },
            shared.engine.settings().max_create_budget,
            bind,
        )?;
        Ok(WorkloadStart { unbound, ..start })
    }

    /// The reply of an operation the node knows, by its records or its row. `asked` is what a
    /// create of it asks now, which the known one must have asked; a query asks nothing. A
    /// create of an operation neither knows is new, or an earlier process's.
    pub(crate) async fn known(
        &self,
        operation: OperationId,
        asked: Option<(&Asked, RefusalPhase)>,
    ) -> Result<Option<wire::CreateReply>, Status> {
        let text = operation.to_string();
        let recorded = self.shared.placement.records.lock().find(&operation);
        if let (Some((asked, phase)), Some(recorded)) = (asked, &recorded)
            && let Some(refusal) = asked.differs_from(&recorded.asked)
        {
            return Ok(Some(rejected(&text, refusal, phase)));
        }
        if let Some(Recorded {
            reply: Some(reply), ..
        }) = recorded
        {
            return Ok(Some(reply));
        }
        // A take in flight will answer for the operation: until then its end is open.
        if let Some(stock) = self.shared.engine.taking(&operation) {
            return Ok(Some(taking_reply(
                &text,
                stock,
                self.shared.engine.capacity_revision(),
            )));
        }
        let placed = self.shared.engine.placed(&operation);
        if placed.is_none() && recorded.is_none() && asked.is_some() {
            return Ok(None);
        }
        let owner = self.shared.owner.clone();
        let restarted = recorded.as_ref().is_some_and(|known| known.restarted);
        let asked = asked
            .filter(|_| recorded.is_none())
            .map(|(asked, phase)| (asked.workload, phase));
        self.shared
            .run(LaneKind::Reads, move |engine| {
                let Some(row) = row_of(engine, &operation, placed)? else {
                    return Ok(None);
                };
                if let Some((workload, phase)) = asked
                    && row.take_operation_id != Some(operation)
                    && row
                        .record
                        .create_digest
                        .is_some_and(|digest| digest != workload)
                {
                    return Ok(Some(rejected(&text, another_request(), phase)));
                }
                row_reply(engine, &owner, &text, &row, restarted).map(Some)
            })
            .await
            .map_err(|error| status_of(&error))
    }

    /// The answer of a create an earlier process of this incarnation ran and ended: its records
    /// went with it, and its ended row is in no index. It is looked for while a later delivery
    /// of such a create may still come.
    async fn of_an_earlier_process(
        &self,
        operation: &str,
        create: &agentrun_node::CreateRequest,
        phase: RefusalPhase,
    ) -> Result<Option<wire::CreateReply>, Status> {
        if self.shared.placement.since.elapsed() > COMMIT_REPLAY_TTL {
            return Ok(None);
        }
        let owner = self.shared.owner.clone();
        let (text, sandbox, digest) = (operation.to_owned(), create.sandbox_id, create.digest);
        self.shared
            .run(LaneKind::Reads, move |engine| {
                let row = engine
                    .store()
                    .shard_for(&sandbox)
                    .read(|view| view.row(&sandbox))
                    .context(StoreSnafu)?;
                let Some(row) = row else {
                    return Ok(None);
                };
                if row.record.create_digest.is_some_and(|ran| ran != digest) {
                    return Ok(Some(rejected(&text, another_request(), phase)));
                }
                row_reply(engine, &owner, &text, &row, false).map(Some)
            })
            .await
            .map_err(|error| status_of(&error))
    }

    /// Answers a create, direct or with the offer `claim` names.
    async fn answer_create(
        &self,
        parts: Parts<'_>,
        claim: Option<OfferClaim>,
    ) -> Result<wire::CreateReply, Status> {
        let received = Instant::now();
        let shared = &self.shared;
        let text = parts.operation_id;
        let phase = if claim.is_some() {
            RefusalPhase::CreateWithOffer
        } else {
            RefusalPhase::DirectCreate
        };
        let refuse = |refusal: Refusal| Ok(rejected(text, refusal, phase));
        let Ok(operation) = OperationId::parse(text) else {
            return refuse(Refusal::new(
                RefusalCode::InvalidRequest,
                "an operation ID that does not parse",
            ));
        };
        // The incarnation is checked before the operation's record: a create of another
        // incarnation is refused and keeps no record.
        if !self.ours(parts.node_id, parts.instance_uid) {
            return refuse(Refusal::new(
                RefusalCode::NodeIncarnationMismatch,
                "the create names another node or incarnation",
            ));
        }
        let asked = Asked::of(
            parts.generation,
            parts.request.resources,
            parts.request.meanings,
            parts.request.constraints,
            parts.workload,
        );
        if let Some(reply) = self.known(operation, Some((&asked, phase))).await? {
            return Ok(reply);
        }
        let state = shared.state().await.map_err(|error| status_of(&error))?;
        // A refusal before the queue keeps no record: the next delivery is judged again. The
        // ends of queued creates are kept.
        let judged = match judge_create(shared, &state.traits, &parts, asked) {
            Ok(judged) => judged,
            Err(refusal) => {
                let revision = state.traits.holdings_revision;
                return Ok(judged_at(rejected(text, refusal, phase), revision));
            }
        };
        let start = match self.prepare(&judged, operation) {
            Ok(start) => start,
            Err(error) => return Ok(reply_of_error(text, &error, phase)),
        };
        if let Some(reply) = self
            .of_an_earlier_process(text, &start.create, phase)
            .await?
        {
            return Ok(reply);
        }
        // An offer promised the create its place with its room.
        let limit = if claim.is_some() {
            usize::MAX
        } else {
            shared.placement.bounds.creates()
        };
        let Some(place) = CreatePlace::take(&shared.placement.creates, limit) else {
            return refuse(Refusal::busy(
                "every placement worker and queue place is taken",
                BUSY_RETRY_AFTER_MS,
            ));
        };
        let cancelled = Arc::new(Notify::new());
        let held = {
            let mut records = shared.placement.records.lock();
            // Another delivery of the operation may have come this far first.
            if records.find(&operation).is_some() || shared.engine.placed(&operation).is_some() {
                None
            } else {
                let accepted = match &claim {
                    Some(claim) => shared.actor.redeem(claim, Instant::now()),
                    None => shared.engine.accept_create(&PlacedCreate {
                        operation,
                        tenant: start.create.sandbox_id.tenant(),
                        charge: judged.charge,
                        guest_mib: judged.resources.mem_mib,
                        class: start.create.class,
                        builds_stock: start.warm.is_some(),
                        restores: !matches!(
                            start.create.source,
                            agentrun_node::StartSource::Template { .. }
                        ),
                    }),
                };
                let accepted = match accepted {
                    Ok(accepted) => accepted,
                    Err(refusal) => return refuse(refusal),
                };
                let answer = wire::CreateAccepted {
                    node_operation_id: text.to_owned(),
                    capacity_revision: accepted.revision(),
                    served_from: match start.create.source {
                        agentrun_node::StartSource::Template { .. } => wire::ServedFrom::Template,
                        agentrun_node::StartSource::Checkpoint { .. }
                        | agentrun_node::StartSource::Startup { .. } => wire::ServedFrom::Snapshot,
                    } as i32,
                    sandbox_id: start.create.sandbox_id.to_string(),
                    record: Vec::new(),
                };
                records.holding.insert(
                    operation,
                    Holding {
                        asked,
                        accepted: answer.clone(),
                        restarts: start.options.restart_application,
                        cancelled: Arc::clone(&cancelled),
                    },
                );
                Some((accepted, answer))
            }
        };
        let Some((accepted, answer)) = held else {
            drop(place);
            return Ok(self
                .known(operation, Some((&asked, phase)))
                .await?
                .unwrap_or_else(|| indeterminate(text)));
        };
        offers::run_actor(shared);
        self.run_create(
            Run {
                operation,
                scheduler: parts.scheduler_instance_id.to_owned(),
                start,
                accepted: Arc::new(accepted),
                phase,
                received,
                cancelled,
            },
            place,
        );
        Ok(creating(&operation, answer))
    }

    /// Runs an accepted create on a placement worker and settles it. The task is nobody's
    /// call: a scheduler that goes away ends neither the create nor what it holds.
    fn run_create(&self, run: Run<D>, place: CreatePlace) {
        let shared = Arc::clone(&self.shared);
        tokio::spawn(async move {
            let (operation, phase) = (run.operation, run.phase);
            let scheduler = run.scheduler.clone();
            let result = started(&shared, run).await;
            let ended = Instant::now();
            let reply = match result {
                Ok(reply) => *reply,
                Err(error) => reply_of_error(&operation.to_string(), &error, phase),
            };
            let placement = &shared.placement;
            placement
                .records
                .lock()
                .end(operation, &reply, Instant::now());
            drop(place);
            placement.settle(&scheduler, reply, ended);
        });
    }
}

/// An accepted create on its way to a worker.
struct Run<D: Driver + 'static> {
    operation: OperationId,
    scheduler: String,
    start: WorkloadStart,
    accepted: Arc<AcceptedCreate<D>>,
    phase: RefusalPhase,
    received: Instant,
    cancelled: Arc<Notify>,
}

/// What `wait` answers, or the refusal of a create cancelled meanwhile. A start that runs in a
/// lane is not left so: the engine's own cancel ends it.
async fn unless_cancelled<T>(
    cancelled: &Notify,
    wait: impl Future<Output = T>,
) -> Result<T, Arc<NodeApiError>> {
    tokio::select! {
        answer = wait => Ok(answer),
        () = cancelled.notified() => Err(Arc::new(NodeApiError::from(EngineError::Refused {
            refusal: Refusal::new(RefusalCode::CreateCancelled, "cancelled before its start"),
            location: snafu::location!(),
        }))),
    }
}

/// Runs an accepted create to its reply. A worker that finds the node lacks what the start names
/// gives it back, and the start waits for the fetch with no worker.
async fn started<D: Driver + 'static>(
    shared: &Arc<Shared<D>>,
    run: Run<D>,
) -> Result<Box<wire::CreateReply>, Arc<NodeApiError>> {
    let budget = run.start.create.budget;
    let mut start = run.start;
    if let Some(network) = start.unbound.take() {
        let left = budget.saturating_sub(run.received.elapsed());
        let tenant = start.create.sandbox_id.tenant();
        let bound = fetch::network(shared, &tenant, &network, left);
        start.options.network = unless_cancelled(&run.cancelled, bound).await??;
    }
    let mut asked_for = fetch::Asked::default();
    // The first time a worker takes it: a start that then waits for a fetch waits for that.
    let mut queued = Some(run.received);
    loop {
        let missing = {
            let worker = shared.placement.workers.acquire();
            let _worker = unless_cancelled(&run.cancelled, worker).await?;
            let task = Arc::clone(shared);
            let accepted = Arc::clone(&run.accepted);
            let (operation, received) = (run.operation.to_string(), run.received);
            let mut asked = start.clone();
            let queued = queued.take();
            let ran = shared.run(LaneKind::Starts, move |engine| {
                if let Some(queued) = queued {
                    PHASES.observe(PhaseLabel::PlacedCreateDispatch, queued.elapsed());
                }
                asked.create.budget = budget.saturating_sub(received.elapsed());
                start_accepted(&task, engine, &operation, asked, &accepted, asked_for)
            });
            match ran.await.map_err(Arc::new)? {
                Step::Done(reply) => return Ok(reply),
                Step::Lacks(missing) => missing,
            }
        };
        // One thing is missing at a time: where the version of a disk has to be is known once
        // the template is here. So a start asks again until it lacks nothing.
        asked_for.note(&missing);
        let left = budget.saturating_sub(run.received.elapsed());
        let fetch = fetch::fetch(shared, &mut start, missing, left);
        unless_cancelled(&run.cancelled, fetch).await??;
    }
}

/// How far a worker brought a create.
enum Step {
    /// To its end.
    Done(Box<wire::CreateReply>),
    /// It starts once the node holds this.
    Lacks(Missing),
}

/// Starts an accepted create in the room held for it, unless it lacks what it was not
/// `asked_for` yet.
fn start_accepted<D: Driver + 'static>(
    shared: &Shared<D>,
    engine: &Engine<D>,
    operation: &str,
    mut start: WorkloadStart,
    accepted: &AcceptedCreate<D>,
    asked_for: fetch::Asked,
) -> Result<Step, NodeApiError> {
    start.options.place_held = accepted.holds_place();
    if start.create.budget.is_zero() {
        return Err(NodeApiError::from(EngineError::Refused {
            refusal: Refusal::classify(
                PreAdmissionClass::Expired,
                "the create waited its whole budget for a worker",
            ),
            location: snafu::location!(),
        }));
    }
    if let Some(missing) = fetch::missing(engine, &start, asked_for)? {
        return Ok(Step::Lacks(missing));
    }
    let owner = &shared.owner;
    let restarted = start.options.restart_application;
    let resolver = shared.settings.resolver.as_deref();
    let outcome = crate::control::start_workload(engine, resolver, start)?;
    let view = &outcome.sandbox;
    let record = created_record(view, owner, beside(engine, view), restarted)?;
    Ok(Step::Done(Box::new(wire::CreateReply {
        operation_id: operation.to_owned(),
        outcome: Some(wire::create_reply::Outcome::Ready(wire::CreateAccepted {
            node_operation_id: operation.to_owned(),
            capacity_revision: accepted.revision(),
            served_from: served(served_from_of(view)) as i32,
            sandbox_id: view.sandbox_id().to_string(),
            record: serde_json::to_vec(&record)
                .context(crate::error::EncodeSnafu { what: "a record" })?,
        })),
    })))
}

/// The row a placement operation created: the one of `placed`, or else the one a search of
/// every shard finds, which reads ended rows too.
fn row_of<D: Driver + 'static>(
    engine: &Engine<D>,
    operation: &OperationId,
    placed: Option<SandboxId>,
) -> Result<Option<SandboxEntry>, NodeApiError> {
    if let Some(sandbox) = placed {
        return engine
            .store()
            .shard_for(&sandbox)
            .read(|view| view.row(&sandbox))
            .context(StoreSnafu);
    }
    for shard in engine.store().shards() {
        let row = shard
            .read(|view| match view.row_by_placement(operation)? {
                Some(row) => Ok(Some(row)),
                None => view.row_by_take(operation),
            })
            .context(StoreSnafu)?;
        if row.is_some() {
            return Ok(row);
        }
    }
    Ok(None)
}

/// The reply of an operation whose take runs, on `stock` once it picked one.
fn taking_reply(text: &str, stock: Option<SandboxId>, capacity_revision: u64) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: text.to_owned(),
        outcome: Some(match stock {
            Some(sandbox) => wire::create_reply::Outcome::Creating(wire::CreateAccepted {
                node_operation_id: text.to_owned(),
                capacity_revision,
                served_from: wire::ServedFrom::Warm as i32,
                sandbox_id: sandbox.to_string(),
                record: Vec::new(),
            }),
            None => wire::create_reply::Outcome::Indeterminate(wire::CreateIndeterminate {}),
        }),
    }
}

/// The reply of the create or the take that made `row` the operation's, as the row stands now. No row says whether the
/// create `restarted` the application its restore brought: a process that did not run it answers
/// it restored.
fn row_reply<D: Driver + 'static>(
    engine: &Engine<D>,
    owner: &Owner,
    text: &str,
    row: &SandboxEntry,
    restarted: bool,
) -> Result<wire::CreateReply, NodeApiError> {
    use wire::create_reply::Outcome;
    let view = engine.get(row.sandbox_id)?;
    let accepted = wire::CreateAccepted {
        node_operation_id: text.to_owned(),
        capacity_revision: engine.capacity_revision(),
        served_from: served(served_from_of(&view)) as i32,
        sandbox_id: row.sandbox_id.to_string(),
        record: Vec::new(),
    };
    let outcome = match row.state {
        NodeState::Creating | NodeState::Restoring => Outcome::Creating(accepted),
        NodeState::Quarantined => Outcome::Indeterminate(wire::CreateIndeterminate {}),
        NodeState::Ended => {
            let restart_end = if row.record.end_reason.as_deref() == Some("cancelled") {
                engine
                    .store()
                    .shard_for(&row.sandbox_id)
                    .read(|view| view.cancellation(&row.sandbox_id))
                    .context(StoreSnafu)?
                    .and_then(|cancel| cancel.ended)
            } else {
                None
            };
            ended_outcome(text, row.record.end_reason.as_deref(), restart_end)
        }
        _ => {
            let record = created_record(&view, owner, beside(engine, &view), restarted)?;
            Outcome::Ready(wire::CreateAccepted {
                record: serde_json::to_vec(&record)
                    .context(crate::error::EncodeSnafu { what: "a record" })?,
                ..accepted
            })
        }
    };
    Ok(wire::CreateReply {
        operation_id: text.to_owned(),
        outcome: Some(outcome),
    })
}

/// What a create and a wait ticket ask of the node, as they travel.
#[derive(Clone, Copy)]
pub(crate) struct RequestParts<'a> {
    pub(crate) domain_id: &'a str,
    pub(crate) resources: Option<&'a facts::ResourceVector>,
    pub(crate) meanings: &'a [wire::ResourceMeaning],
    pub(crate) constraints: Option<&'a wire::PlacementConstraints>,
}

/// A create as it travels, direct or with an offer.
struct Parts<'a> {
    operation_id: &'a str,
    node_id: &'a str,
    instance_uid: &'a str,
    generation: u64,
    not_after_ms: u64,
    request: RequestParts<'a>,
    workload: &'a [u8],
    scheduler_instance_id: &'a str,
    budget_ms: u64,
}

/// A create the node could hold.
struct Judged<'a> {
    asked: Asked,
    resources: internal::ResourceRequest,
    charge: Charge,
    workload: &'a [u8],
    budget_ms: u64,
    not_after_ms: u64,
}

fn judge_create<'a, D: Driver + 'static>(
    shared: &Shared<D>,
    traits: &NodeSnapshot,
    parts: &Parts<'a>,
    asked: Asked,
) -> Result<Judged<'a>, Refusal> {
    if shared.actor.stopped() {
        return Err(Refusal::new(
            RefusalCode::NodeFault,
            "the node's placement stopped",
        ));
    }
    if parts.not_after_ms != 0 && now_ms() > parts.not_after_ms {
        return Err(Refusal::new(
            RefusalCode::RequestDeadlineExceeded,
            "the create's not_after passed",
        ));
    }
    if parts.workload.is_empty() || parts.workload.len() > WORKLOAD_MAX_BYTES {
        return Err(Refusal::new(
            RefusalCode::InvalidRequest,
            format!("a workload is 1 byte to {} KiB", WORKLOAD_MAX_BYTES >> 10),
        ));
    }
    let (resources, charge) = judge(shared, traits, &parts.request)?;
    Ok(Judged {
        asked,
        resources,
        charge,
        workload: parts.workload,
        budget_ms: parts.budget_ms,
        not_after_ms: parts.not_after_ms,
    })
}

/// Judges what a create or a ticket asks by what the node is, whatever its room: the resources
/// and the charge of its row, or the first reason the node could not hold it even empty and
/// open.
pub(crate) fn judge<D: Driver + 'static>(
    shared: &Shared<D>,
    traits: &NodeSnapshot,
    request: &RequestParts<'_>,
) -> Result<(internal::ResourceRequest, Charge), Refusal> {
    let refuse = |code: RefusalCode, detail: String| Err(Refusal::new(code, detail));
    if request.domain_id != shared.settings.domain_id {
        return refuse(
            RefusalCode::SenderMismatch,
            format!("the sender places in the domain {:?}", request.domain_id),
        );
    }
    let Some(resources) = shape(request.resources) else {
        return refuse(
            RefusalCode::InvalidRequest,
            "a create asks for one sandbox, whole vCPUs and memory and disk in MiB".to_owned(),
        );
    };
    let constraints = agentrun_placement_wire::convert::constraints(request.constraints)
        .map_err(|error| Refusal::new(RefusalCode::InvalidRequest, error.to_string()))?;
    let template = constraints.template.as_ref().map(ToString::to_string);
    if let Some(unmet) = unmet_constraint(traits, &constraints, template.as_deref()) {
        return Err(unmet_refusal(unmet));
    }
    // A networked create's row holds a network slot, and only a node with a native network
    // gives its row a network.
    let native_network = shared.settings.native_network && network_slots(request.resources) > 0;
    let charge = shared
        .engine
        .settings()
        .charge_policy
        .running(&SandboxDemand {
            vcpus: resources.vcpus,
            memory_mib: resources.mem_mib,
            disk_mib: resources.disk_mib,
            scratch_mib: resources.scratch_mib.unwrap_or(0),
            native_network,
        })
        .map_err(|error| Refusal::new(RefusalCode::InvalidRequest, error.to_string()))?;
    shared.engine.fits_empty(&charge)?;
    if shared.engine.fence().has(FenceReason::Drain) {
        return refuse(RefusalCode::NodeDraining, "the node drains".to_owned());
    }
    let meanings = request
        .meanings
        .iter()
        .map(agentrun_placement_wire::convert::meaning)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| Refusal::new(RefusalCode::InvalidRequest, error.to_string()))?;
    let asked = request
        .resources
        .into_iter()
        .flat_map(|vector| &vector.entries)
        .filter(|entry| entry.quantity > 0)
        .map(|entry| entry.name.as_str());
    if let Some(name) = disagreement(&traits.traits.catalog, asked, &meanings) {
        return refuse(
            RefusalCode::CatalogIncompatible,
            format!("the node and the sender do not read the resource {name} alike"),
        );
    }
    Ok((resources, charge))
}

/// The refusal of a constraint the node does not meet, naming it.
fn unmet_refusal(unmet: Unmet<'_>) -> Refusal {
    let first = |names: &[String]| names.first().cloned().unwrap_or_default();
    let (subject, detail) = match unmet {
        Unmet::Pinned => (
            RefusalSubject::Constraint("pinned_node_id".to_owned()),
            "the create is pinned to another node",
        ),
        Unmet::Kind(_) => (
            RefusalSubject::Constraint("virt".to_owned()),
            "the node is of another kind",
        ),
        Unmet::Capability(name) => (
            RefusalSubject::Constraint(name.to_owned()),
            "a capability the node does not have",
        ),
        Unmet::CpuTemplate(name) => (
            RefusalSubject::CpuTemplate(name.to_owned()),
            "a CPU template the node does not run",
        ),
        Unmet::RestoreFormat(format) => (
            RefusalSubject::RestoreFormat(format.family.clone()),
            "a restore format the node does not read",
        ),
        Unmet::Template(name) => (
            RefusalSubject::Template(name.to_owned()),
            "a template the node does not hold",
        ),
        Unmet::Origin(name) => (
            RefusalSubject::Origin(name.to_owned()),
            "an origin the node does not read",
        ),
        Unmet::MemoryBackends(names, _) => (
            RefusalSubject::MemoryBackend(first(names)),
            "a memory backend the node does not serve now",
        ),
        Unmet::RootRealizations(names, _) => (
            RefusalSubject::RootRealization(first(names)),
            "a root realization the node does not serve now",
        ),
        Unmet::AgentWire(_) => (
            RefusalSubject::Constraint("agent_wire_major".to_owned()),
            "an agent wire the node does not restore",
        ),
        Unmet::MountProvider(name, _) => (
            RefusalSubject::MountProvider(name.to_owned()),
            "live mounts the node cannot hold",
        ),
    };
    Refusal::new(RefusalCode::NodeInfeasible, detail).with_subject(subject)
}

/// `reply` with the holdings revision its refusal was judged at.
fn judged_at(mut reply: wire::CreateReply, holdings_revision: u64) -> wire::CreateReply {
    if let Some(wire::create_reply::Outcome::Rejected(rejection)) = &mut reply.outcome {
        rejection.holdings_revision = holdings_revision;
    }
    reply
}

type ChannelStream = std::pin::Pin<Box<ReceiverStream<Result<wire::NodeFrame, Status>>>>;

#[tonic::async_trait]
impl<D: Driver + 'static> NodePlacement for PlacementServer<D> {
    type PlacementChannelStream = ChannelStream;

    async fn placement_channel(
        &self,
        request: Request<Streaming<wire::SchedulerFrame>>,
    ) -> Result<Response<Self::PlacementChannelStream>, Status> {
        admit(&self.shared, &request)?;
        let mut inbound = request.into_inner();
        let first = tokio::time::timeout(self.shared.settings.opening_wait, inbound.message())
            .await
            .map_err(|_| Status::deadline_exceeded("no hello arrived"))??
            .ok_or_else(|| Status::invalid_argument("the channel ended before its hello"))?;
        let Some(wire::scheduler_frame::Payload::Hello(hello)) = first.payload else {
            return Err(Status::invalid_argument("the first frame is not a hello"));
        };
        Self::version(hello.version.as_ref())?;
        if !self.ours(&hello.node_id, &hello.instance_uid) {
            return Err(Status::failed_precondition(
                "the hello names another node or incarnation",
            ));
        }
        if hello.stream_epoch == 0 {
            return Err(Status::invalid_argument("a stream epoch of zero"));
        }
        agentrun_identity::SchedulerInstanceId::parse(&hello.scheduler_instance_id)
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        let sections = sections(&hello.sections)?;
        // Everything that can fail or wait is done before the channel is visible.
        let state = self
            .shared
            .state()
            .await
            .map_err(|error| status_of(&error))?;
        let (frames, frames_out) = mpsc::channel(self.shared.placement.bounds.frames());
        let attached = Attached {
            epoch: hello.stream_epoch,
            frames,
            full: Arc::new(AtomicBool::new(false)),
            ended: Arc::new(AtomicBool::new(false)),
            woken: Arc::new(Notify::new()),
        };
        let scheduler = hello.scheduler_instance_id.clone();
        {
            let mut channels = self.shared.placement.channels.lock();
            if let Some(held) = channels.get(&scheduler) {
                if held.epoch > hello.stream_epoch {
                    return Err(Status::failed_precondition(
                        "an older stream epoch than the attached channel's",
                    ));
                }
                held.end();
            }
            channels.insert(scheduler.clone(), attached.clone());
        }
        self.shared.actor.subscribe(&scheduler);
        offers::run_actor(&self.shared);
        let (out, receiver) = mpsc::channel(CHANNEL_OUT);
        let last_sequence = first.sequence;
        tokio::spawn({
            let (shared, scheduler, attached) = (
                Arc::clone(&self.shared),
                scheduler.clone(),
                attached.clone(),
            );
            async move {
                let ended =
                    read_channel(&shared, &scheduler, &attached, inbound, last_sequence).await;
                if let Err(status) = ended {
                    tracing::debug!(%scheduler, %status, "a placement channel ended");
                }
                attached.end();
                shared.placement.detach(&scheduler, &attached);
                shared.actor.unsubscribe(&scheduler, Instant::now());
            }
        });
        let shared = Arc::clone(&self.shared);
        tokio::spawn(async move {
            let writer = ChannelWriter {
                out: &out,
                sequence: 0,
                encoder: StateEncoder::new(sections),
                ordinals: TenantOrdinals::default(),
                sent_inventory: None,
            };
            let ended = writer
                .run(&shared, hello, state, &attached, frames_out)
                .await;
            if let Err(status) = ended {
                let _ = out.send(Err(status)).await;
            }
            attached.end();
            shared.placement.detach(&scheduler, &attached);
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(receiver))))
    }

    async fn try_create(
        &self,
        request: Request<wire::TryCreateRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        admit(&self.shared, &request)?;
        let request = request.into_inner();
        Self::version(request.version.as_ref())?;
        let parts = Parts {
            operation_id: &request.operation_id,
            node_id: &request.node_id,
            instance_uid: &request.instance_uid,
            generation: request.generation,
            not_after_ms: request.not_after_unix_ms,
            request: RequestParts {
                domain_id: &request.domain_id,
                resources: request.resource_request.as_ref(),
                meanings: &request.meanings,
                constraints: request.constraints.as_ref(),
            },
            workload: &request.workload,
            scheduler_instance_id: &request.scheduler_instance_id,
            budget_ms: request.budget_ms,
        };
        self.answer_create(parts, None).await.map(Response::new)
    }

    async fn create_with_offer(
        &self,
        request: Request<wire::CreateWithOfferRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        admit(&self.shared, &request)?;
        let request = request.into_inner();
        Self::version(request.version.as_ref())?;
        let claim =
            match offers::claim_of(request.offer.as_ref(), request.resource_request.as_ref()) {
                Ok(claim) => claim,
                Err(refusal) => {
                    let operation = request
                        .offer
                        .as_ref()
                        .map_or("", |offer| offer.operation_id.as_str());
                    return Ok(Response::new(rejected(
                        operation,
                        refusal,
                        RefusalPhase::CreateWithOffer,
                    )));
                }
            };
        let offer = request.offer.unwrap_or_default();
        let parts = Parts {
            operation_id: &offer.operation_id,
            node_id: &offer.node_id,
            instance_uid: &offer.instance_uid,
            generation: offer.generation,
            not_after_ms: request.not_after_unix_ms,
            request: RequestParts {
                // The ticket's domain was judged; the offer names its node.
                domain_id: &self.shared.settings.domain_id,
                resources: request.resource_request.as_ref(),
                meanings: &request.meanings,
                constraints: request.constraints.as_ref(),
            },
            workload: &request.workload,
            scheduler_instance_id: &request.scheduler_instance_id,
            budget_ms: request.budget_ms,
        };
        self.answer_create(parts, Some(claim))
            .await
            .map(Response::new)
    }

    async fn take_warm(
        &self,
        request: Request<wire::TakeWarmRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        admit(&self.shared, &request)?;
        let request = request.into_inner();
        Self::version(request.version.as_ref())?;
        if !self.ours(&request.node_id, &request.instance_uid) {
            return Ok(Response::new(rejected(
                &request.operation_id,
                Refusal::new(
                    RefusalCode::NodeIncarnationMismatch,
                    "the take names another node or incarnation",
                ),
                RefusalPhase::DirectCreate,
            )));
        }
        let Ok(operation) = OperationId::parse(&request.operation_id) else {
            return Ok(Response::new(rejected(
                &request.operation_id,
                Refusal::new(
                    RefusalCode::InvalidRequest,
                    "an operation ID that does not parse",
                ),
                RefusalPhase::DirectCreate,
            )));
        };
        Ok(Response::new(
            offers::run_take(&self.shared, &request, operation).await,
        ))
    }

    async fn query_operation(
        &self,
        request: Request<wire::QueryOperationRequest>,
    ) -> Result<Response<wire::QueryOperationReply>, Status> {
        admit(&self.shared, &request)?;
        let request = request.into_inner();
        Self::version(request.version.as_ref())?;
        let outcome = match OperationId::parse(&request.operation_id) {
            Ok(operation) => self.known(operation, None).await?,
            Err(_) => None,
        };
        Ok(Response::new(wire::QueryOperationReply {
            operation_id: request.operation_id,
            outcome,
        }))
    }

    async fn cancel_create(
        &self,
        request: Request<wire::CancelCreateRequest>,
    ) -> Result<Response<wire::CancelCreateReply>, Status> {
        admit(&self.shared, &request)?;
        let request = request.into_inner();
        Self::version(request.version.as_ref())?;
        if request.node_id != self.shared.engine.identity().node_id().as_str() {
            return Err(Status::invalid_argument("the cancel names another node"));
        }
        if !self.ours(&request.node_id, &request.instance_uid) {
            // This incarnation never admits a create of another, and every VM of an earlier
            // one ended with it.
            return Ok(Response::new(wire::CancelCreateReply {
                operation_id: request.operation_id,
                outcome: wire::CancelOutcome::Ended as i32,
            }));
        }
        let operation = OperationId::parse(&request.operation_id)
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        let tenant = TenantId::parse(&request.tenant_id)
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        let identity = self.shared.engine.identity();
        let sandbox =
            SandboxId::create_attempt(tenant, operation, identity.instance(), identity.node_tag());
        let outcome = self
            .shared
            .run(LaneKind::Mutations, move |engine| {
                Ok(engine.cancel_create(sandbox, Some(operation))?)
            })
            .await
            .map_err(|error| status_of(&error))?;
        let outcome = match outcome {
            agentrun_node::CancelOutcome::Ended => {
                // A create that waits for a worker or a pull stops waiting.
                if let Some(held) = self.shared.placement.records.lock().holding.get(&operation) {
                    held.cancelled.notify_one();
                }
                wire::CancelOutcome::Ended
            }
            agentrun_node::CancelOutcome::Ready(_) => wire::CancelOutcome::Ready,
        };
        Ok(Response::new(wire::CancelCreateReply {
            operation_id: request.operation_id,
            outcome: outcome as i32,
        }))
    }
}

fn inventory_payload(inventory: facts::NodeInventory) -> Result<wire::node_frame::Payload, Status> {
    let payload = FactPayload::inventory(inventory);
    match compress(&payload).map_err(|error| Status::internal(error.to_string()))? {
        Some(compressed) => Ok(wire::node_frame::Payload::CompressedFact(compressed)),
        None => match payload {
            FactPayload::Inventory(inventory) => {
                Ok(wire::node_frame::Payload::Inventory(*inventory))
            }
            _ => Err(Status::internal("an inventory payload of another kind")),
        },
    }
}

fn state_payload(report: facts::StateReport) -> Result<wire::node_frame::Payload, Status> {
    let payload = FactPayload::state(report);
    match compress(&payload).map_err(|error| Status::internal(error.to_string()))? {
        Some(compressed) => Ok(wire::node_frame::Payload::CompressedFact(compressed)),
        None => match payload {
            FactPayload::State(report) => Ok(wire::node_frame::Payload::State(*report)),
            _ => Err(Status::internal("a state payload of another kind")),
        },
    }
}

/// Reads a scheduler's frames: each frame's sequence rises; tickets, cancels and declines go to
/// the placement actor, a resync asks for a full report.
async fn read_channel<D: Driver + 'static>(
    shared: &Arc<Shared<D>>,
    scheduler: &str,
    attached: &Attached,
    mut inbound: Streaming<wire::SchedulerFrame>,
    mut last_sequence: u64,
) -> Result<(), Status> {
    while let Some(frame) = inbound.message().await? {
        if attached.ended.load(Ordering::SeqCst) {
            return Ok(());
        }
        if frame.sequence <= last_sequence {
            return Err(Status::invalid_argument("a sequence that does not rise"));
        }
        last_sequence = frame.sequence;
        match frame.payload {
            Some(wire::scheduler_frame::Payload::Hello(_)) => {
                return Err(Status::invalid_argument("a second hello"));
            }
            Some(wire::scheduler_frame::Payload::EnqueueTicket(ticket)) => {
                offers::enqueue(shared, scheduler, &ticket);
                if attached.ended.load(Ordering::SeqCst) {
                    return Err(Status::resource_exhausted("the frames queue is full"));
                }
            }
            Some(wire::scheduler_frame::Payload::CancelTicket(cancel)) => {
                offers::cancel(shared, &cancel);
            }
            Some(wire::scheduler_frame::Payload::DeclineOffer(decline)) => {
                offers::decline(shared, &decline);
            }
            Some(wire::scheduler_frame::Payload::Resync(_)) => {
                shared.publish_now(false);
                attached.ask_full();
            }
            None => return Err(Status::invalid_argument("a frame with no payload")),
        }
    }
    Ok(())
}

/// The writer of one channel.
struct ChannelWriter<'a> {
    out: &'a mpsc::Sender<Result<wire::NodeFrame, Status>>,
    sequence: u64,
    encoder: StateEncoder,
    ordinals: TenantOrdinals,
    sent_inventory: Option<u64>,
}

impl ChannelWriter<'_> {
    /// Writes a queued frame; `false` once the scheduler went away.
    async fn write(&mut self, frame: Queued) -> bool {
        if let Some(ended) = frame.ended {
            PHASES.observe(PhaseLabel::PlacedCreateSettle, ended.elapsed());
        }
        self.send(frame.payload).await
    }

    /// Writes a frame; `false` once the scheduler went away.
    async fn send(&mut self, payload: wire::node_frame::Payload) -> bool {
        self.sequence += 1;
        let frame = wire::NodeFrame {
            sequence: self.sequence,
            payload: Some(payload),
        };
        self.out.send(Ok(frame)).await.is_ok()
    }

    /// Writes the report of `state`: everything where `full`, else what changed since the last
    /// one written. An inventory that moved (the remote process started or stopped serving)
    /// goes before it.
    async fn report(&mut self, state: &State, full: bool) -> Result<bool, Status> {
        let revision = state.inventory.inventory_revision;
        if self.sent_inventory != Some(revision) {
            self.sent_inventory = Some(revision);
            let inventory = facts::NodeInventory::clone(&state.inventory);
            if !self.send(inventory_payload(inventory)?).await {
                return Ok(false);
            }
        }
        let report = self
            .encoder
            .report(&state.published, full, &mut self.ordinals)
            .map_err(|error| status_of(&error))?;
        if report.tenants_reset {
            crate::facts::restarted(FactPlane::Placement);
        }
        Ok(self.send(state_payload(report)?).await)
    }

    /// Writes the hello's answer, the inventory and the full state, then the frames as they
    /// come, and a report whenever the node's state moved, after at most
    /// [`FRAMES_PER_REPORT`] frames.
    async fn run<D: Driver + 'static>(
        mut self,
        shared: &Shared<D>,
        hello: wire::Hello,
        mut state: Arc<State>,
        attached: &Attached,
        mut frames: mpsc::Receiver<Queued>,
    ) -> Result<(), Status> {
        let mut states = shared.publisher.subscribe();
        if let Some(newer) = states.borrow_and_update().clone() {
            state = newer;
        }
        if !self.send(wire::node_frame::Payload::HelloAck(hello)).await
            || !self.report(&state, true).await?
        {
            return Ok(());
        }
        // Whether a report waits, and the frames written since it does.
        let mut waits = false;
        let mut ahead = 0;
        loop {
            if attached.ended.load(Ordering::SeqCst) {
                return Err(Status::resource_exhausted(
                    "the channel ended: its frames queue filled, or a newer channel replaced it",
                ));
            }
            waits = waits
                || attached.full.load(Ordering::SeqCst)
                || states.has_changed().unwrap_or(false);
            let next = if waits && ahead >= FRAMES_PER_REPORT {
                None
            } else {
                frames.try_recv().ok()
            };
            if let Some(frame) = next {
                ahead += u64::from(waits);
                if !self.write(frame).await {
                    return Ok(());
                }
                continue;
            }
            if waits {
                (waits, ahead) = (false, 0);
                let full = attached.full.swap(false, Ordering::SeqCst);
                if let Some(newer) = states.borrow_and_update().clone() {
                    state = newer;
                }
                if !self.report(&state, full).await? {
                    return Ok(());
                }
                continue;
            }
            tokio::select! {
                frame = frames.recv() => match frame {
                    Some(frame) => {
                        if !self.write(frame).await {
                            return Ok(());
                        }
                    }
                    None => return Ok(()),
                },
                changed = states.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    waits = true;
                }
                () = attached.woken.notified() => {}
                () = self.out.closed() => return Ok(()),
            }
        }
    }
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;

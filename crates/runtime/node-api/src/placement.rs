//! The placement service: `NodePlacement`, on the fact listener with the node control token.
//!
//! - **The channel** (`PlacementChannel`): the scheduler's hello is checked (major, node,
//!   incarnation, a non-zero stream epoch, at least one known section; a first frame that is not
//!   a hello and a second hello end it), answered `hello_ack` with the same identity, the
//!   inventory and a full state report. The node writes it from two queues: the frames queue
//!   (one place for each create the node can have in flight and `event_capacity` places for
//!   events; a frame that finds it full ends the channel) and the state queue (one report,
//!   encoded from the newest state when its place frees; written after every 64 frames while
//!   both hold something). A newer epoch of a scheduler instance replaces its channel.
//! - **Creates** (`TryCreate`): checked in order (version; node and incarnation; a known
//!   operation answers its record; `not_after`; domain; the drain; the workload and its shape;
//!   a place among the creates the node holds, else `node_busy`), answered `creating`, run by a
//!   placement worker in the starts lane, and settled to the replica that sent it
//!   (`create_settled`). The end is kept 15 minutes for `QueryOperation`; a capacity, busy or
//!   warm-ceiling refusal keeps none.
//! - **Tickets and offers** ([`offers`]): a wait ticket is checked (node and incarnation, the
//!   sender, `not_after`, the drain, its shape) and queued by the engine's placement actor,
//!   which answers `ticket_ack`, promotes heads to ready offers and ends tickets
//!   (`ticket_terminated`); the actor ticks every 100 ms. A create with an offer redeems the live
//!   offer it names, then runs as a create whose admission takes the offer's room. A take runs
//!   the engine's take of warm stock, of an offered sandbox where the request names one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::{Disposition, ErrorExt, InternalCode, StatusCode as Closed};
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{FactPayload, compress};
use agentrun_identity::{InstanceId, OperationId, SandboxId, SemanticDigest, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_launch::{Refusal, RefusalCode, RefusalPhase, RefusalSubject};
use agentrun_node::{CreateRefusal, EngineError, FenceReason, LaneKind, METRICS};
use agentrun_node_store::NodeState;
use agentrun_placement_wire::PLACEMENT;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_server::NodePlacement;
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status, Streaming};

use crate::error::{NodeApiError, StoreSnafu};
use crate::facts::{StateEncoder, TenantOrdinals, admit, sections, status_of};
use crate::record::{created_record, disk_mib, served_from_of};
use crate::server::Shared;
use crate::settings::PlacementBounds;
use crate::start::{Attempt, WorkloadStart, workload_start};

mod offers;

/// How long the end of a create is kept for a query.
pub const COMMIT_REPLAY_TTL: Duration = Duration::from_secs(15 * 60);

/// The wait a busy refusal advises, in milliseconds.
const BUSY_RETRY_AFTER_MS: u64 = 1_000;

/// The most bytes a workload holds.
const WORKLOAD_MAX_BYTES: usize = 64 << 10;

/// Frames a channel's state report waits behind at most.
const FRAMES_PER_REPORT: u64 = 64;

/// Frames the transport holds unread before the writer waits.
const CHANNEL_OUT: usize = 64;

const MIB: u64 = 1 << 20;

/// A kept end of a create.
#[derive(Clone, Debug)]
struct Kept {
    reply: wire::CreateReply,
    until: Instant,
}

/// A create a placement worker holds.
#[derive(Clone, Debug)]
struct Holding {
    accepted: wire::CreateAccepted,
}

/// The state queue: one report, encoded when its place frees.
#[derive(Debug, Default)]
struct StateSlot {
    wanted: Mutex<Option<bool>>,
    notify: Notify,
}

impl StateSlot {
    /// Asks for a report; `full` stays asked until one is written.
    fn request(&self, full: bool) {
        let mut wanted = self.wanted.lock();
        *wanted = Some(wanted.unwrap_or(false) || full);
        drop(wanted);
        self.notify.notify_one();
    }

    fn take(&self) -> Option<bool> {
        self.wanted.lock().take()
    }
}

/// One scheduler replica's attached channel.
#[derive(Clone, Debug)]
struct Attached {
    epoch: u64,
    frames: mpsc::Sender<wire::node_frame::Payload>,
    state: Arc<StateSlot>,
    ended: Arc<AtomicBool>,
}

impl Attached {
    /// Queues a frame; a full queue ends the channel.
    fn push(&self, payload: wire::node_frame::Payload) -> bool {
        match self.frames.try_send(payload) {
            Ok(()) => true,
            Err(_) => {
                self.end();
                false
            }
        }
    }

    fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        self.state.notify.notify_one();
    }
}

/// The placement service's state.
#[derive(Debug)]
pub(crate) struct PlacementState {
    bounds: PlacementBounds,
    channels: Mutex<AHashMap<String, Attached>>,
    kept: Mutex<AHashMap<OperationId, Kept>>,
    holding: Mutex<AHashMap<OperationId, Holding>>,
    creates: AtomicUsize,
    workers: Arc<Semaphore>,
    /// Whether the placement actor's tick runs.
    ticking: AtomicBool,
}

impl PlacementState {
    pub(crate) fn new(bounds: PlacementBounds) -> Self {
        PlacementState {
            bounds,
            channels: Mutex::new(AHashMap::new()),
            kept: Mutex::new(AHashMap::new()),
            holding: Mutex::new(AHashMap::new()),
            creates: AtomicUsize::new(0),
            workers: Arc::new(Semaphore::new(bounds.workers.max(1))),
            ticking: AtomicBool::new(false),
        }
    }

    /// Asks every attached channel for a report of the node's state at once.
    pub(crate) fn report_now(&self) {
        for attached in self.channels.lock().values() {
            attached.state.request(false);
        }
    }

    fn kept(&self, operation: &OperationId) -> Option<wire::CreateReply> {
        let mut kept = self.kept.lock();
        let now = Instant::now();
        kept.retain(|_, entry| entry.until > now);
        kept.get(operation).map(|entry| entry.reply.clone())
    }

    fn keep(&self, operation: OperationId, reply: &wire::CreateReply) {
        if let Some(wire::create_reply::Outcome::Rejected(rejection)) = &reply.outcome {
            let code = wire::RejectionCode::try_from(rejection.code).ok();
            if matches!(
                code,
                Some(
                    wire::RejectionCode::CapacityUnavailable
                        | wire::RejectionCode::NodeBusy
                        | wire::RejectionCode::WarmCeiling
                )
            ) {
                return;
            }
        }
        self.kept.lock().insert(
            operation,
            Kept {
                reply: reply.clone(),
                until: Instant::now() + COMMIT_REPLAY_TTL,
            },
        );
    }

    /// Pushes a settled create to the replica that sent it; a reply that already carried the
    /// end is never pushed.
    fn settle(&self, scheduler: &str, reply: wire::CreateReply) {
        let attached = self.channels.lock().get(scheduler).cloned();
        if let Some(attached) = attached
            && !attached.push(wire::node_frame::Payload::CreateSettled(reply))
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
        I::RemoteUnavailable => (C::HostFault, N::RemoteUnavailable),
        I::NetworkUnavailable => (C::HostFault, N::NetworkUnavailable),
        I::BackingFailed => (C::HostFault, N::BackingFailed),
        I::StoreFailed => (C::HostFault, N::StoreFailed),
        I::BudgetExhausted => (C::HostFault, N::BudgetExhausted),
        I::GuestNotReady | I::WarmNotReady => (C::GuestFault, N::GuestNotReady),
        I::StartFailed => (C::GuestFault, N::StartFailed),
        I::Ambiguous | I::ArchiveInFlight | I::ArchiveSettling => (C::Ambiguous, N::Ambiguous),
        I::VmmFailed
        | I::AnchorSuperseded
        | I::ChainFull
        | I::NodeRegistrationRequired
        | I::NodeTagConflict
        | I::NodeTagTaken => (C::HostFault, N::VmmFailed),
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
        Closed::Public(_) => InternalCode::VmmFailed,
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
        "a placed create failed after its admission"
    );
    failed(operation, class, code, error.to_string())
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
        disk_mib: disk / MIB,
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

    /// Checks a create before it is queued, as a direct create, answering its refusal in
    /// `phase` (a create with an offer's own): its refusal, or the engine's create.
    async fn check_create(
        &self,
        request: &wire::TryCreateRequest,
        operation: OperationId,
        phase: RefusalPhase,
    ) -> Result<WorkloadStart, wire::CreateReply> {
        let shared = &self.shared;
        let op = request.operation_id.as_str();
        let refuse =
            |code: RefusalCode, detail: &str| rejected(op, Refusal::new(code, detail), phase);
        if request.not_after_unix_ms != 0 && now_ms() > request.not_after_unix_ms {
            return Err(refuse(
                RefusalCode::RequestDeadlineExceeded,
                "the create's not_after passed",
            ));
        }
        if request.domain_id != shared.settings.domain_id {
            return Err(rejected(
                op,
                Refusal::new(RefusalCode::NodeInfeasible, "another placement domain")
                    .with_subject(RefusalSubject::Constraint("domain_id".to_owned())),
                phase,
            ));
        }
        if shared.engine.fence().has(FenceReason::Drain) {
            return Err(refuse(RefusalCode::NodeDraining, "the node drains"));
        }
        if request.workload.is_empty() || request.workload.len() > WORKLOAD_MAX_BYTES {
            return Err(refuse(
                RefusalCode::InvalidRequest,
                "a workload is 1 byte to 64 KiB",
            ));
        }
        let workload: internal::NodeWorkload = crate::boundary::internal(&request.workload)
            .map_err(|error| reply_of_error(op, &error, phase))?;
        let Some(resources) = shape(request.resource_request.as_ref()) else {
            return Err(refuse(
                RefusalCode::InvalidRequest,
                "a create asks for one sandbox, whole vCPUs and memory and disk in MiB",
            ));
        };
        let tenant = TenantId::parse(&workload.tenant_id)
            .map_err(|error| refuse(RefusalCode::InvalidRequest, &error.to_string()))?;
        let identity = shared.engine.identity();
        let sandbox =
            SandboxId::create_attempt(tenant, operation, identity.instance(), identity.node_tag());
        let mut workload = workload;
        if request.budget_ms > 0 {
            workload.budget_ms = workload.budget_ms.min(request.budget_ms);
        }
        let not_after_ms = (request.not_after_unix_ms != 0)
            .then(|| i64::try_from(request.not_after_unix_ms).unwrap_or(i64::MAX));
        crate::start::ensure_policies(
            &shared.settings.native(),
            shared.settings.policy_sync.as_ref(),
            &tenant,
            &workload.network,
            std::time::Duration::from_millis(workload.budget_ms),
        )
        .await
        .map_err(|error| reply_of_error(op, &error, phase))?;
        workload_start(
            &workload,
            Some(&resources),
            Attempt {
                sandbox,
                placement_operation_id: Some(operation),
                target_instance: Some(identity.instance()),
                not_after_ms,
                digest: SemanticDigest::of_bytes(&request.workload),
            },
            shared.engine.settings().max_create_budget,
            shared.settings.native(),
        )
        .map_err(|error| reply_of_error(op, &error, phase))
    }

    /// The reply of an operation the node knows: its kept end, the create a worker holds, or
    /// its durable row.
    async fn known(
        &self,
        operation: OperationId,
        text: &str,
    ) -> Result<Option<wire::CreateReply>, Status> {
        let placement = &self.shared.placement;
        if let Some(reply) = placement.kept(&operation) {
            return Ok(Some(reply));
        }
        if let Some(holding) = placement.holding.lock().get(&operation).cloned() {
            return Ok(Some(wire::CreateReply {
                operation_id: text.to_owned(),
                outcome: Some(wire::create_reply::Outcome::Creating(holding.accepted)),
            }));
        }
        let owner = self.shared.owner.clone();
        let text = text.to_owned();
        let capacity_revision = self.shared.publisher.capacity_revision();
        self.shared
            .run(LaneKind::Reads, move |engine| {
                for shard in engine.store().shards() {
                    let Some(row) = shard
                        .read(|view| view.row_by_placement(&operation))
                        .context(StoreSnafu)?
                    else {
                        continue;
                    };
                    let view = engine.get(row.sandbox_id)?;
                    // The row keeps no word of a replaced application: a replay answers it
                    // restored.
                    let record = created_record(&view, &owner, disk_mib(engine, &view), false)?;
                    let accepted = wire::CreateAccepted {
                        node_operation_id: text.clone(),
                        capacity_revision,
                        served_from: served(served_from_of(&view)) as i32,
                        sandbox_id: row.sandbox_id.to_string(),
                        record: Vec::new(),
                    };
                    let outcome = match row.state {
                        NodeState::Creating | NodeState::Restoring => {
                            wire::create_reply::Outcome::Creating(accepted)
                        }
                        NodeState::Quarantined => {
                            wire::create_reply::Outcome::Indeterminate(wire::CreateIndeterminate {})
                        }
                        NodeState::Ended => {
                            let restart_end =
                                if row.record.end_reason.as_deref() == Some("cancelled") {
                                    shard
                                        .read(|view| view.cancellation(&row.sandbox_id))
                                        .context(StoreSnafu)?
                                        .and_then(|cancel| cancel.ended)
                                } else {
                                    None
                                };
                            ended_outcome(&text, row.record.end_reason.as_deref(), restart_end)
                        }
                        _ => wire::create_reply::Outcome::Ready(wire::CreateAccepted {
                            record: serde_json::to_vec(&record).unwrap_or_default(),
                            ..accepted
                        }),
                    };
                    return Ok(Some(wire::CreateReply {
                        operation_id: text,
                        outcome: Some(outcome),
                    }));
                }
                Ok(None)
            })
            .await
            .map_err(|error| status_of(&error))
    }

    /// Runs an admitted create on a placement worker and settles it.
    fn run_create(
        &self,
        operation: OperationId,
        text: String,
        scheduler: String,
        start: WorkloadStart,
        offer: Option<OperationId>,
    ) {
        let shared = Arc::clone(&self.shared);
        let resolver = shared.settings.resolver.clone();
        tokio::spawn(async move {
            let placement = &shared.placement;
            let place = Arc::clone(&placement.workers).acquire_owned().await;
            let owner = shared.owner.clone();
            let capacity_revision = shared.publisher.capacity_revision();
            let op = text.clone();
            let restarted = start.options.restart_application;
            let result = match place {
                Ok(_place) => {
                    shared
                        .run(LaneKind::Starts, move |engine| {
                            let outcome = crate::control::start_workload(
                                engine,
                                resolver.as_deref(),
                                start,
                                offer,
                            )?;
                            let view = &outcome.sandbox;
                            let record =
                                created_record(view, &owner, disk_mib(engine, view), restarted)?;
                            Ok(wire::CreateReply {
                                operation_id: op.clone(),
                                outcome: Some(wire::create_reply::Outcome::Ready(
                                    wire::CreateAccepted {
                                        node_operation_id: op,
                                        capacity_revision,
                                        served_from: served(served_from_of(view)) as i32,
                                        sandbox_id: view.sandbox_id().to_string(),
                                        record: serde_json::to_vec(&record).context(
                                            crate::error::EncodeSnafu { what: "a record" },
                                        )?,
                                    },
                                )),
                            })
                        })
                        .await
                }
                Err(_) => Err(NodeApiError::refused(
                    InternalCode::CapacityUnavailable,
                    "the placement workers stopped",
                )),
            };
            let phase = if offer.is_some() {
                RefusalPhase::CreateWithOffer
            } else {
                RefusalPhase::DirectCreate
            };
            let reply = result.unwrap_or_else(|error| reply_of_error(&text, &error, phase));
            if let Some(offer) = offer {
                shared.actor.create_ended(&offer);
            }
            placement.keep(operation, &reply);
            placement.holding.lock().remove(&operation);
            placement.creates.fetch_sub(1, Ordering::SeqCst);
            placement.settle(&scheduler, reply);
        });
    }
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
        let bounds = self.shared.placement.bounds;
        let (frames, frames_out) = mpsc::channel(bounds.frames());
        let attached = Attached {
            epoch: hello.stream_epoch,
            frames,
            state: Arc::new(StateSlot::default()),
            ended: Arc::new(AtomicBool::new(false)),
        };
        {
            let mut channels = self.shared.placement.channels.lock();
            if let Some(held) = channels.get(&hello.scheduler_instance_id) {
                if held.epoch > hello.stream_epoch {
                    return Err(Status::failed_precondition(
                        "an older stream epoch than the attached channel's",
                    ));
                }
                held.end();
            }
            channels.insert(hello.scheduler_instance_id.clone(), attached.clone());
        }
        self.shared.actor.subscribe();
        offers::ensure_ticker(&self.shared);
        let scheduler = hello.scheduler_instance_id.clone();
        attached.push(wire::node_frame::Payload::HelloAck(hello));
        let inventory = self
            .shared
            .inventory()
            .await
            .map_err(|error| status_of(&error))?;
        let sent_inventory = inventory.inventory_revision;
        attached.push(inventory_payload(inventory)?);
        attached.state.request(true);
        let (out, receiver) = mpsc::channel(CHANNEL_OUT);
        let shared = Arc::clone(&self.shared);
        let reader_attached = attached.clone();
        let reader_shared = Arc::clone(&self.shared);
        let reader_scheduler = scheduler.clone();
        let last_sequence = first.sequence;
        tokio::spawn(async move {
            let ended = read_channel(
                &reader_shared,
                &reader_scheduler,
                &reader_attached,
                inbound,
                last_sequence,
            )
            .await;
            if let Err(status) = ended {
                tracing::debug!(scheduler = %reader_scheduler, %status, "a placement channel ended");
            }
            reader_attached.end();
            reader_shared
                .placement
                .detach(&reader_scheduler, &reader_attached);
            let events = reader_shared.actor.unsubscribe();
            offers::route(&reader_shared, events);
        });
        tokio::spawn(async move {
            let ended = write_channel(
                &shared,
                sections,
                &attached,
                frames_out,
                &out,
                sent_inventory,
            )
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
        let text = request.operation_id.clone();
        let Ok(operation) = OperationId::parse(&text) else {
            return Ok(Response::new(rejected(
                &text,
                Refusal::new(
                    RefusalCode::InvalidRequest,
                    "an operation ID that does not parse",
                ),
                RefusalPhase::DirectCreate,
            )));
        };
        // The incarnation is checked before the operation's record: a create of another
        // incarnation is refused and keeps no record.
        if !self.ours(&request.node_id, &request.instance_uid) {
            return Ok(Response::new(rejected(
                &text,
                Refusal::new(
                    RefusalCode::NodeIncarnationMismatch,
                    "the create names another node or incarnation",
                ),
                RefusalPhase::DirectCreate,
            )));
        }
        if let Some(reply) = self.known(operation, &text).await? {
            return Ok(Response::new(reply));
        }
        // A refusal before the queue keeps no record: the next delivery is judged again. The
        // ends of queued creates are kept.
        let start = match self
            .check_create(&request, operation, RefusalPhase::DirectCreate)
            .await
        {
            Ok(start) => start,
            Err(reply) => return Ok(Response::new(reply)),
        };
        let placement = &self.shared.placement;
        let limit = placement.bounds.creates();
        let admitted = placement
            .creates
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |held| {
                (held < limit).then_some(held + 1)
            })
            .is_ok();
        if !admitted {
            return Ok(Response::new(rejected(
                &text,
                Refusal::busy(
                    "every placement worker and queue place is taken",
                    BUSY_RETRY_AFTER_MS,
                ),
                RefusalPhase::DirectCreate,
            )));
        }
        let accepted = wire::CreateAccepted {
            node_operation_id: text.clone(),
            capacity_revision: self.shared.publisher.capacity_revision(),
            served_from: match start.create.source {
                agentrun_node::StartSource::Template { .. } => wire::ServedFrom::Template,
                agentrun_node::StartSource::Checkpoint { .. }
                | agentrun_node::StartSource::Startup { .. } => wire::ServedFrom::Snapshot,
            } as i32,
            sandbox_id: start.create.sandbox_id.to_string(),
            record: Vec::new(),
        };
        placement.holding.lock().insert(
            operation,
            Holding {
                accepted: accepted.clone(),
            },
        );
        self.run_create(
            operation,
            text.clone(),
            request.scheduler_instance_id,
            start,
            None,
        );
        Ok(Response::new(wire::CreateReply {
            operation_id: text,
            outcome: Some(wire::create_reply::Outcome::Creating(accepted)),
        }))
    }

    async fn create_with_offer(
        &self,
        request: Request<wire::CreateWithOfferRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        admit(&self.shared, &request)?;
        let request = request.into_inner();
        Self::version(request.version.as_ref())?;
        let Some(offer) = request.offer.clone() else {
            return Ok(Response::new(offers::refused(
                "",
                Refusal::new(
                    RefusalCode::InvalidRequest,
                    "a create with an offer names it",
                ),
            )));
        };
        let text = offer.operation_id.clone();
        if !self.ours(&offer.node_id, &offer.instance_uid) {
            return Ok(Response::new(offers::refused(
                &text,
                Refusal::new(
                    RefusalCode::NodeIncarnationMismatch,
                    "the offer names another node or incarnation",
                ),
            )));
        }
        let claim = match offers::claim_of(Some(&offer), request.resource_request.as_ref()) {
            Ok(claim) => claim,
            Err(refusal) => return Ok(Response::new(offers::refused(&text, refusal))),
        };
        let operation = claim.operation;
        if let Some(reply) = self.known(operation, &text).await? {
            return Ok(Response::new(reply));
        }
        let redeemed = match self.shared.actor.redeem(&claim, Instant::now()) {
            Ok(redeemed) => redeemed,
            Err(refusal) => return Ok(Response::new(offers::refused(&text, refusal))),
        };
        if redeemed.warm_sandbox.is_some() {
            self.shared.actor.create_ended(&operation);
            return Ok(Response::new(offers::refused(
                &text,
                Refusal::new(
                    RefusalCode::InvalidRequest,
                    "an offer of warm stock is redeemed by its take",
                ),
            )));
        }
        // The create, checked as a direct create of the offer's operation.
        let direct = wire::TryCreateRequest {
            version: request.version,
            operation_id: text.clone(),
            node_id: offer.node_id.clone(),
            instance_uid: offer.instance_uid.clone(),
            generation: offer.generation,
            not_after_unix_ms: request.not_after_unix_ms,
            domain_id: self.shared.settings.domain_id.clone(),
            resource_request: request.resource_request.clone(),
            workload: request.workload.clone(),
            meanings: request.meanings.clone(),
            constraints: request.constraints.clone(),
            scheduler_instance_id: request.scheduler_instance_id.clone(),
            budget_ms: request.budget_ms,
        };
        let start = match self
            .check_create(&direct, operation, RefusalPhase::CreateWithOffer)
            .await
        {
            Ok(start) => start,
            Err(reply) => {
                self.shared.actor.create_ended(&operation);
                return Ok(Response::new(reply));
            }
        };
        let placement = &self.shared.placement;
        placement.creates.fetch_add(1, Ordering::SeqCst);
        let accepted = wire::CreateAccepted {
            node_operation_id: text.clone(),
            capacity_revision: self.shared.publisher.capacity_revision(),
            served_from: match start.create.source {
                agentrun_node::StartSource::Template { .. } => wire::ServedFrom::Template,
                agentrun_node::StartSource::Checkpoint { .. }
                | agentrun_node::StartSource::Startup { .. } => wire::ServedFrom::Snapshot,
            } as i32,
            sandbox_id: start.create.sandbox_id.to_string(),
            record: Vec::new(),
        };
        placement.holding.lock().insert(
            operation,
            Holding {
                accepted: accepted.clone(),
            },
        );
        self.run_create(
            operation,
            text.clone(),
            request.scheduler_instance_id,
            start,
            Some(operation),
        );
        Ok(Response::new(wire::CreateReply {
            operation_id: text,
            outcome: Some(wire::create_reply::Outcome::Creating(accepted)),
        }))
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
            Ok(operation) => self.known(operation, &request.operation_id).await?,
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
        if !self.ours(&request.node_id, &request.instance_uid) {
            return Err(Status::failed_precondition(
                "the cancel names another node or incarnation",
            ));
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
            agentrun_node::CancelOutcome::Ended => wire::CancelOutcome::Ended,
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
    shared: &Shared<D>,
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
            Some(wire::scheduler_frame::Payload::Resync(_)) => attached.state.request(true),
            None => return Err(Status::invalid_argument("a frame with no payload")),
        }
    }
    Ok(())
}

/// Why a wait ticket is refused before the actor sees it: the node and incarnation, the
/// sender, `not_after` and the drain; none where it passes.
fn ticket_checks<D: Driver + 'static>(
    shared: &Shared<D>,
    scheduler: &str,
    ticket: &wire::WaitTicket,
) -> Option<Refusal> {
    let identity = shared.engine.identity();
    let ours = ticket.node_id == identity.node_id().as_str()
        && InstanceId::parse(&ticket.instance_uid).is_ok_and(|id| id == identity.instance());
    if !ours {
        return Some(Refusal::new(
            RefusalCode::NodeIncarnationMismatch,
            "the ticket names another node or incarnation",
        ));
    }
    if ticket.scheduler_instance_id != scheduler {
        return Some(Refusal::new(
            RefusalCode::SenderMismatch,
            "the ticket names another scheduler than the channel's",
        ));
    }
    if ticket.not_after_unix_ms != 0 && now_ms() > ticket.not_after_unix_ms {
        return Some(Refusal::new(
            RefusalCode::RequestDeadlineExceeded,
            "the ticket's not_after passed",
        ));
    }
    if shared.engine.fence().has(FenceReason::Drain) {
        return Some(Refusal::new(RefusalCode::NodeDraining, "the node drains"));
    }
    None
}

/// Writes a channel from its two queues.
async fn write_channel<D: Driver + 'static>(
    shared: &Shared<D>,
    sections: Vec<i32>,
    attached: &Attached,
    mut frames: mpsc::Receiver<wire::node_frame::Payload>,
    out: &mpsc::Sender<Result<wire::NodeFrame, Status>>,
    mut sent_inventory: u64,
) -> Result<(), Status> {
    let mut sequence = 0u64;
    let mut written = 0u64;
    let mut encoder = StateEncoder::new(sections, Arc::clone(&shared.catalog));
    let mut ordinals = TenantOrdinals::default();
    let mut beat = tokio::time::interval(shared.settings.beat_interval);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    beat.reset();
    loop {
        if attached.ended.load(Ordering::SeqCst) {
            return Err(Status::resource_exhausted(
                "the channel ended: its frames queue filled, or a newer channel replaced it",
            ));
        }
        let mut next = frames.try_recv().ok();
        if (next.is_none() || written % FRAMES_PER_REPORT == FRAMES_PER_REPORT - 1)
            && let Some(full) = attached.state.take()
        {
            let published = shared
                .published()
                .await
                .map_err(|error| status_of(&error))?;
            let report = encoder
                .report(&published, full, &mut ordinals)
                .map_err(|error| status_of(&error))?;
            sequence += 1;
            written += 1;
            let frame = wire::NodeFrame {
                sequence,
                payload: Some(state_payload(report)?),
            };
            if out.send(Ok(frame)).await.is_err() {
                return Ok(());
            }
        }
        if next.is_none() {
            let notified = attached.state.notify.notified();
            tokio::select! {
                payload = frames.recv() => match payload {
                    Some(payload) => next = Some(payload),
                    None => return Ok(()),
                },
                () = notified => continue,
                _ = beat.tick() => {
                    // An inventory that moved (the remote process started or stopped
                    // serving) goes before the beat's report.
                    if let Some(inventory) = shared
                        .inventory_moved(sent_inventory)
                        .await
                        .map_err(|error| status_of(&error))?
                    {
                        sent_inventory = inventory.inventory_revision;
                        sequence += 1;
                        written += 1;
                        let frame = wire::NodeFrame {
                            sequence,
                            payload: Some(inventory_payload(inventory)?),
                        };
                        if out.send(Ok(frame)).await.is_err() {
                            return Ok(());
                        }
                    }
                    attached.state.request(false);
                    continue;
                }
                () = out.closed() => return Ok(()),
            }
        }
        if let Some(payload) = next {
            sequence += 1;
            written += 1;
            let frame = wire::NodeFrame {
                sequence,
                payload: Some(payload),
            };
            if out.send(Ok(frame)).await.is_err() {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;

//! The service layer: every native operation on a sandbox, with the caller's authorization already
//! checked. The native routes and the E2B facade run the same operations.
//!
//! A mutation names its operation, derived from the tenant, the sandbox and the idempotency key,
//! and the semantic digest of its request; the owner node journals both before its effect, so a
//! repeat with the same digest replays the first answer and another digest is
//! `idempotency_conflict`. Lifecycle verbs are routed to the owner the resolver finds.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_placement::planner::Children;
use agentrun_domain::IdempotencyKey;
use agentrun_error::PublicCode;
use agentrun_fact_wire::follow::spread;
use agentrun_identity::{DigestRoute, InstanceId, NodeTag, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models::{self as internal, SandboxAnchor};
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::seal::SealKeys;
use agentrun_internal_api::validate::Validated;
use agentrun_scheduling::NodeKey;
use agentrun_singleflight::FlightGroup;
use arc_swap::ArcSwap;
use http::{Method, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::answer::{document_of, same_shape};
use crate::clock::Clock;
use crate::convert;
use crate::create::{CreateBoundary, narrowed};
use crate::error::{ApiError, Peer, Result};
pub use crate::list::ListQuery;
use crate::list::Lister;
use crate::metrics::API_METRICS;
use crate::nodes::{self, NodeAnswer, NodeClient, NodeEntry, NodeTable};
use crate::owner::{Found, OwnerResolution, Resolved, Tried, restoring};
use crate::policy::{PolicyHolder, TenantCaller};
use crate::quota::{Charge, QuotaGate};
use crate::resume::{Driven, Resume};
use crate::store::{StoreClient, encode};
use crate::targets::{self, Memory, Restore, Room};
use crate::tickets::TicketIssue;
use crate::transport::PeerReply;

/// A native operation's answer.
#[derive(Clone, Debug)]
pub struct Reply<T> {
    /// The status: `200`, `201` or `202`.
    pub status: StatusCode,
    /// The body.
    pub body: T,
    /// Whether it replays an earlier request.
    pub replayed: bool,
}

impl<T> Reply<T> {
    /// A `200` that replays nothing.
    pub fn ok(body: T) -> Self {
        Reply {
            status: StatusCode::OK,
            body,
            replayed: false,
        }
    }
}

/// What a pause answered.
#[derive(Clone, Debug)]
pub enum Paused {
    /// A local pause: the record.
    Record(Box<public::Sandbox>),
    /// An archived pause: the operation the node commits.
    Operation(Box<public::Operation>),
}

/// A fork as the service drives it: a snapshot is a fork of no children that always publishes.
#[derive(Clone, Debug)]
pub struct ForkPlan {
    /// The route the request digests under.
    pub route: DigestRoute,
    /// The request body as received, which the operation digests.
    pub body: serde_json::Value,
    /// The children.
    pub count: u32,
    /// Whether the checkpoint is published.
    pub publish: bool,
    /// The children's labels; none takes the parent's.
    pub labels: Option<std::collections::HashMap<String, String>>,
    /// At most this many children on one node first.
    pub spread: Option<public::ForkSpread>,
    /// The checkpoint's memory compression.
    pub memory_compression: Option<public::MemoryCompression>,
    /// The children's remote memory backends.
    pub remote_memory: Option<Vec<public::RemoteMemoryBackend>>,
    /// The children's root realizations.
    pub root: Option<Vec<public::RootfsRealization>>,
    /// The bound of the parent's `before_checkpoint` hook.
    pub hook_timeout_ms: Option<u64>,
    /// The guest drops its clean page cache first.
    pub drop_page_cache: Option<bool>,
}

/// How often a write of an anchor is sent at most, and in what time: a store whose primary moves
/// takes seconds to answer again.
const ANCHOR_SENDS: usize = 5;
const ANCHOR_SENDS_WITHIN: Duration = Duration::from_secs(2);

/// The pause before an anchor write is sent again: it doubles.
const ANCHOR_SEND_PAUSE: Duration = Duration::from_millis(50);

/// The pause between two looks at a sandbox that is on its way without an anchor.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The node that resumed a sandbox, with its answer.
type Resumed = (Arc<NodeEntry>, NodeAnswer<internal::NodeResumeReady>);

/// What an owner answered: its entry, the record the call's body was built from, and the answer.
type OwnerAnswer<T> = (
    Arc<NodeEntry>,
    Arc<internal::NodeSandboxRecord>,
    NodeAnswer<T>,
);

/// How long a hinted node has to prove itself to the data plane, whose own wait is two seconds.
const DATA_PLANE_PATIENCE: Duration = Duration::from_secs(1);

/// The node that runs a sandbox, with the record it answered.
pub(crate) type Owned = (Arc<NodeEntry>, Arc<internal::NodeSandboxRecord>);

/// What a verb for the owner came to.
pub(crate) enum Sent {
    /// The node did it, and answered this.
    Node(Arc<NodeEntry>, PeerReply),
    /// No node runs the sandbox, as this anchor says: it is archived, or on its way to a node.
    NoNode(Box<SandboxAnchor>),
}

/// The refusal of a verb that only a node can do, of a sandbox that `anchor` says no node runs.
pub(crate) fn no_node(anchor: &SandboxAnchor) -> ApiError {
    match anchor {
        SandboxAnchor::ArchivedAnchor(_) => explicit_resume(),
        _ => restoring(),
    }
}

/// One verb to an owner node.
#[derive(Clone, Debug)]
pub(crate) struct OwnerCall<'a> {
    pub(crate) method: Method,
    pub(crate) path: &'a InternalPath,
    pub(crate) deadline: Duration,
}

/// The path of a read of `document` of a sandbox, for the caller's tenant.
fn document_path(
    caller: &TenantCaller,
    sandbox: SandboxId,
    document: &'static str,
    query: &[(&'static str, u64)],
) -> InternalPath {
    let path = InternalPath::new("/internal/v1/sandboxes")
        .segment(sandbox)
        .fixed(document)
        .query("tenant_id", caller.tenant);
    query
        .iter()
        .fold(path, |path, (name, value)| path.query(name, value))
}

/// Every native operation.
#[derive(Debug)]
pub struct ApiService {
    owner: Arc<OwnerResolution>,
    nodes: Arc<NodeTable>,
    client: Arc<NodeClient>,
    store: Arc<StoreClient>,
    create: Arc<CreateBoundary>,
    quota: Arc<QuotaGate>,
    tickets: Arc<TicketIssue>,
    policies: Option<Arc<PolicyHolder>>,
    clock: Arc<dyn Clock>,
    list: Lister,
    migration: Option<crate::config::MigrationSettings>,
    archive: crate::config::ArchiveSettings,
    /// The archived sandboxes this replica restores now, each for all who asked for it.
    resumes: FlightGroup<SandboxId, Driven>,
    /// The committed handoffs that this replica drives.
    handoffs: crate::handoff::Drives,
    /// The migrations that this replica is starting.
    starts: FlightGroup<agentrun_identity::Uuid, ()>,
    toolkit_seal: ArcSwap<SealKeys>,
}

pub(crate) fn digest_of<T: Serialize>(route: DigestRoute, body: &T) -> Result<String> {
    let value = serde_json::to_value(body).map_err(|error| ApiError::Encode {
        what: "request",
        error,
        location: snafu::location!(),
    })?;
    agentrun_identity::request_digest(route, &value)
        .map(|digest| digest.to_string())
        .map_err(|e| {
            ApiError::refused(
                PublicCode::InvalidRequest,
                format!("the request does not digest: {e}"),
            )
        })
}

pub(crate) fn uuid_of(operation: OperationId) -> agentrun_identity::Uuid {
    operation.uuid()
}

pub(crate) fn request_uuid() -> agentrun_identity::Uuid {
    agentrun_telemetry::request_id_or_new().uuid()
}

/// The operation and node mutation header of a keyed mutation of `sandbox`.
pub fn mutation<T: Serialize>(
    tenant: TenantId,
    sandbox: &SandboxId,
    route: DigestRoute,
    body: &T,
    key: &IdempotencyKey,
) -> Result<(OperationId, internal::NodeMutationRequest)> {
    let operation = OperationId::mutation(tenant, &sandbox.to_string(), key.as_str());
    let digest = digest_of(route, body)?;
    Ok((
        operation,
        internal::NodeMutationRequest {
            request_id: request_uuid(),
            operation_id: uuid_of(operation),
            operation_digest: digest,
            tenant_id: tenant.to_string(),
        },
    ))
}

/// Refuses a resume's size above the tenant's ceilings of `vcpus_max` vCPUs and `mem_mib_max`
/// MiB.
pub fn check_size_ceiling(
    vcpus_max: u32,
    mem_mib_max: u64,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
) -> Result<()> {
    if vcpus.is_some_and(|vcpus| vcpus > vcpus_max)
        || mem_mib.is_some_and(|mem_mib| mem_mib > mem_mib_max)
    {
        return Err(ApiError::refused(
            PublicCode::InvalidRequest,
            format!("a sandbox of the tenant has at most {vcpus_max} vCPUs and {mem_mib_max} MiB"),
        ));
    }
    Ok(())
}

/// The resize a resume that named `vcpus` and `mem_mib` still owes a sandbox running at
/// `resources`: the whole target, each dimension the named one or the current one, or none
/// where the sandbox runs at it.
pub fn resize_owed(
    resources: &internal::ResourceRequest,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
) -> Option<public::ResizeRequest> {
    let vcpus = vcpus.unwrap_or(resources.vcpus);
    let mem_mib = mem_mib.unwrap_or(resources.mem_mib);
    (vcpus != resources.vcpus || mem_mib != resources.mem_mib).then_some(public::ResizeRequest {
        vcpus: Some(vcpus),
        mem_mib: Some(mem_mib),
    })
}

/// Checks the size an archived resume names against its restore's spec, as a node checks a local
/// resume's; answers whether it differs from the spec's. A vCPU change needs `vcpus_max` and a
/// count in `1..=vcpus_max`, a memory change `mem_resize` and at most its maximum (`409` each). The
/// distance of the memory to the maximum is a multiple of 128 MiB (`400`): the resize after a
/// memory restore would refuse another when the sandbox runs already. A memory restore shrinks
/// memory only of a `grow_and_shrink` boot (`409`) and does not grow one resource while it shrinks
/// the other (`400`).
pub fn check_archived_size(
    spec: &internal::SandboxRestoreSpec,
    mode: internal::ResumeMode,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
) -> Result<bool> {
    let current = &spec.resources;
    let target_vcpus = vcpus.unwrap_or(current.vcpus);
    let target_mem = mem_mib.unwrap_or(current.mem_mib);
    if target_vcpus == current.vcpus && target_mem == current.mem_mib {
        return Ok(false);
    }
    let conflict = |what: &str| ApiError::refused(PublicCode::LifecycleConflict, what);
    let invalid = |what: &str| ApiError::refused(PublicCode::InvalidRequest, what);
    if target_vcpus != current.vcpus
        && (target_vcpus == 0 || spec.vcpus_max.is_none_or(|max| target_vcpus > max))
    {
        return Err(conflict("a resume to a vCPU count its boot does not hold"));
    }
    if target_mem != current.mem_mib {
        let Some(resize) = &spec.mem_resize else {
            return Err(conflict("a resume to a memory its boot does not resize to"));
        };
        if target_mem > resize.max_mib {
            return Err(conflict("a resume to a memory above its boot's maximum"));
        }
        if mode == internal::ResumeMode::MemoryRestore
            && target_mem < current.mem_mib
            && resize.mode != internal::MemResizeMode::GrowAndShrink
        {
            return Err(conflict(
                "a memory restore shrinks only a grow_and_shrink boot: pause it filesystem_only",
            ));
        }
        if !(resize.max_mib - target_mem).is_multiple_of(agentrun_domain::MEMORY_STEP_MIB) {
            return Err(invalid(
                "a sandbox's memory is its maximum less a multiple of 128 MiB",
            ));
        }
    }
    if mode == internal::ResumeMode::MemoryRestore {
        let grows = target_vcpus > current.vcpus || target_mem > current.mem_mib;
        let shrinks = target_vcpus < current.vcpus || target_mem < current.mem_mib;
        if grows && shrinks {
            return Err(invalid(
                "a resume grows one resource and shrinks the other: send them apart",
            ));
        }
    }
    Ok(true)
}

/// The room an archived start is placed with, in vCPUs and MiB. A cold boot boots at the size
/// the resume names; a memory restore runs at its paused size first and is resized after, so it
/// needs room for the larger of the two in each dimension.
pub fn archived_room(
    paused: &internal::ResourceRequest,
    mode: internal::ResumeMode,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
) -> (u32, u64) {
    let target = (
        vcpus.unwrap_or(paused.vcpus),
        mem_mib.unwrap_or(paused.mem_mib),
    );
    match mode {
        internal::ResumeMode::ColdBoot => target,
        internal::ResumeMode::MemoryRestore => {
            (target.0.max(paused.vcpus), target.1.max(paused.mem_mib))
        }
    }
}

/// Whether a node refused a resume for the state that the sandbox is in there.
fn is_of_the_state(error: &ApiError) -> bool {
    matches!(
        error.public_code(agentrun_error::OperationKind::Other),
        PublicCode::LifecycleConflict | PublicCode::ExplicitResumeRequired
    )
}

/// Whether `anchor` names a node that runs the sandbox, or did.
fn has_owner(anchor: &SandboxAnchor) -> bool {
    match anchor {
        SandboxAnchor::ActiveAnchor(active) => active.pending.is_none(),
        SandboxAnchor::ArchivedAnchor(_) => false,
        SandboxAnchor::DeletedAnchor(_) => true,
    }
}

pub(crate) fn explicit_resume() -> ApiError {
    ApiError::refused(
        PublicCode::ExplicitResumeRequired,
        "the sandbox is archived; resume it first",
    )
}

fn unsupported(message: &str) -> ApiError {
    ApiError::refused(PublicCode::UnsupportedCombination, message)
}

/// The budget a node's live policy update is given: the most it takes.
const POLICY_UPDATE_BUDGET_MS: u32 = 30_000;

/// How long a publication may run past the step before it.
const PUBLICATION_LIFETIME_MS: i64 = 1_800_000;
/// How long a fork stays open once its parent had its time to be captured: its children's 600 s,
/// then a publication.
const FORK_LIFETIME_MS: i64 = 600_000 + PUBLICATION_LIFETIME_MS;
/// How long the capture that is asked for ahead of the worker is waited for: its answer is that the
/// node took it.
const CAPTURE_AHEAD: Duration = Duration::from_secs(10);
/// How long a template publication stays open; what the first calls of a version that it boots
/// take is added.
const TEMPLATE_PUBLISH_LIFETIME_MS: i64 = PUBLICATION_LIFETIME_MS;
/// How long a startup build stays open: its start's 120 s, then a publication; what its
/// template's readiness check and commands take is added.
const TEMPLATE_PREPARE_LIFETIME_MS: i64 = 120_000 + PUBLICATION_LIFETIME_MS;
/// How long a toolkit build stays open: its own deadline, then a publication.
const TOOLKIT_BUILD_LIFETIME_MS: i64 = TOOLKIT_BUILD_DEADLINE_MS + PUBLICATION_LIFETIME_MS;

/// The deadline of an operation accepted now that may stay open for `lifetime_ms`. Every operation
/// has one: an open operation nobody can finish would hold its place among the open ones for ever.
pub(crate) fn operation_deadline(service: &ApiService, lifetime_ms: i64) -> i64 {
    i64::try_from(service.clock.unix_ms())
        .unwrap_or(i64::MAX)
        .saturating_add(lifetime_ms)
}

/// Names `parent` last to each child that has a node and does not name it: the checkpoint lies
/// there, so the child can still start where it cannot be published.
fn last_at(children: &mut [Vec<NodeKey>], parent: &NodeKey) {
    for nodes in children {
        if !nodes.is_empty() && !nodes.contains(parent) {
            nodes.push(parent.clone());
        }
    }
}

fn run_fence(record: &internal::NodeSandboxRecord) -> Result<internal::NodeRunFence> {
    let execution = record.execution_id.ok_or_else(|| {
        ApiError::refused(
            PublicCode::LifecycleConflict,
            "the sandbox has no running guest",
        )
    })?;
    Ok(internal::NodeRunFence {
        tenancy: record.tenancy.clone(),
        execution_id: execution,
    })
}

impl ApiService {
    /// The service over its parts.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        owner: Arc<OwnerResolution>,
        nodes: Arc<NodeTable>,
        client: Arc<NodeClient>,
        store: Arc<StoreClient>,
        create: Arc<CreateBoundary>,
        quota: Arc<QuotaGate>,
        tickets: Arc<TicketIssue>,
        clock: Arc<dyn Clock>,
        list: Lister,
    ) -> Self {
        ApiService {
            owner,
            nodes,
            client,
            store,
            create,
            quota,
            tickets,
            policies: None,
            clock,
            list,
            migration: None,
            archive: crate::config::ArchiveSettings::default(),
            resumes: FlightGroup::new(),
            handoffs: FlightGroup::new(),
            starts: FlightGroup::new(),
            toolkit_seal: ArcSwap::from_pointee(SealKeys::default()),
        }
    }

    /// Refuses creates and tickets once `policies` are too old to go by.
    pub fn with_policies(mut self, policies: Arc<PolicyHolder>) -> Self {
        self.policies = Some(policies);
        self
    }

    /// Refuses to start a sandbox or to sign a ticket by policies nobody vouched for since a boot
    /// from a file that is too old: a revoked tenant would gain by it.
    fn vouched_for(&self) -> Result<()> {
        match &self.policies {
            Some(policies) if policies.is_expired() => Err(ApiError::refused(
                PublicCode::CapacityUnavailable,
                "the replica started from an old boot snapshot and waits for the control store",
            )),
            _ => Ok(()),
        }
    }

    /// The same service sealing each toolkit build's source under `keys`.
    pub fn with_toolkit_seal(self, keys: SealKeys) -> Self {
        self.set_toolkit_seal(keys);
        self
    }

    /// Installs the toolkit seal keys a reload read.
    pub fn set_toolkit_seal(&self, keys: SealKeys) {
        self.toolkit_seal.store(Arc::new(keys));
    }

    /// The same service under the cell's migration settings.
    pub fn with_migration(mut self, settings: Option<crate::config::MigrationSettings>) -> Self {
        self.migration = settings;
        self
    }

    /// The cell's migration settings, where it states them.
    pub fn migration_settings(&self) -> Option<crate::config::MigrationSettings> {
        self.migration
    }

    /// The same service under the bounds of archived pauses and resumes.
    pub fn with_archive(mut self, settings: crate::config::ArchiveSettings) -> Self {
        self.archive = settings;
        self
    }

    /// The bounds of archived pauses and resumes.
    pub fn archive_settings(&self) -> crate::config::ArchiveSettings {
        self.archive
    }

    /// The archived sandboxes under way.
    pub(crate) fn resumes(&self) -> &FlightGroup<SandboxId, Driven> {
        &self.resumes
    }

    pub(crate) fn handoffs(&self) -> &crate::handoff::Drives {
        &self.handoffs
    }

    pub(crate) fn starts(&self) -> &FlightGroup<agentrun_identity::Uuid, ()> {
        &self.starts
    }

    /// The node table.
    pub fn nodes(&self) -> &Arc<NodeTable> {
        &self.nodes
    }

    /// The node client.
    pub fn client(&self) -> &Arc<NodeClient> {
        &self.client
    }

    /// The create boundary.
    pub fn creator(&self) -> &Arc<CreateBoundary> {
        &self.create
    }

    /// The ticket issuer.
    pub fn tickets(&self) -> &Arc<TicketIssue> {
        &self.tickets
    }

    /// The store client.
    pub fn store(&self) -> &Arc<StoreClient> {
        &self.store
    }

    /// The owner resolver.
    pub fn owner(&self) -> &Arc<OwnerResolution> {
        &self.owner
    }

    /// The quota's counters.
    pub(crate) fn quota(&self) -> &Arc<QuotaGate> {
        &self.quota
    }

    /// The clock.
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// Creates a sandbox.
    pub async fn create(
        &self,
        caller: &TenantCaller,
        request: public::CreateSandboxRequest,
    ) -> Result<public::Sandbox> {
        self.vouched_for()?;
        self.create.create(caller, request).await
    }

    /// Reads a sandbox's record: the owner's, with its data plane, the archived one, or the one of
    /// a sandbox whose restore is pending.
    pub async fn get(&self, caller: &TenantCaller, sandbox: SandboxId) -> Result<public::Sandbox> {
        match self.locate(caller, sandbox).await? {
            Resolved::Node { node, record } => {
                convert::record(&record, Some(&node.data_plane_address))
            }
            Resolved::Archived(anchor) => convert::archived(&anchor),
            Resolved::Restoring(anchor) => convert::restoring(&anchor),
        }
    }

    /// Where a sandbox of the caller's is, with the record its owner answered.
    async fn locate(&self, caller: &TenantCaller, sandbox: SandboxId) -> Result<Resolved> {
        self.owner
            .resolve(caller.tenant, sandbox, nodes::FAST)
            .await
    }

    /// The node that runs a sandbox of the caller's, with the record it answered.
    pub(crate) async fn owner_node(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
    ) -> Result<Owned> {
        match self.locate(caller, sandbox).await? {
            Resolved::Node { node, record } => Ok((node, record)),
            Resolved::Archived(_) => Err(explicit_resume()),
            Resolved::Restoring(_) => Err(restoring()),
        }
    }

    /// Sends a verb whose body needs nothing of the owner's record. The node a hint names gets it
    /// at once, and judges whether it holds the run. Only a node that disowns the run, or that
    /// received nothing, lets the verb go to another one, past the hints and once: so no two
    /// nodes run it, and the second answer stands.
    pub(crate) async fn send_owner(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        call: OwnerCall<'_>,
        body: Option<Vec<u8>>,
    ) -> Result<Sent> {
        let send = async |node: &NodeEntry| {
            let (method, body) = (call.method.clone(), body.clone());
            let reply = self
                .client
                .send(node, method, call.path, body, call.deadline)
                .await?;
            if reply.status.is_success() {
                Ok(reply)
            } else {
                Err(crate::store::refusal_of(node.peer(), &reply))
            }
        };
        let mut tried = None;
        if let Some(hinted) = self.owner.hinted(caller.tenant, &sandbox).await? {
            match send(&hinted.node).await {
                Ok(reply) => {
                    self.owner.held(&hinted);
                    return Ok(Sent::Node(hinted.node, reply));
                }
                Err(error) => tried = Some(self.owner.refused(&sandbox, hinted, error)?),
            }
        }
        match self.owner.past_hints(sandbox, tried).await? {
            Resolved::Node { node, .. } => {
                let reply = send(&node).await?;
                Ok(Sent::Node(node, reply))
            }
            Resolved::Archived(anchor) => Ok(Sent::NoNode(Box::new(
                SandboxAnchor::ArchivedAnchor(anchor.as_ref().clone()),
            ))),
            Resolved::Restoring(anchor) => Ok(Sent::NoNode(Box::new(SandboxAnchor::ActiveAnchor(
                anchor.as_ref().clone(),
            )))),
        }
    }

    /// [`Self::send_owner`] of a verb that only a node can do, its answer decoded.
    async fn on_owner<T: Validated + DeserializeOwned>(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        call: OwnerCall<'_>,
        body: Option<Vec<u8>>,
    ) -> Result<(Arc<NodeEntry>, NodeAnswer<T>)> {
        match self.send_owner(caller, sandbox, call, body).await? {
            Sent::Node(node, reply) => {
                let answer = nodes::answer_of(&node, &reply)?;
                Ok((node, answer))
            }
            Sent::NoNode(anchor) => Err(no_node(&anchor)),
        }
    }

    /// Sends a verb whose body is built from the owner's record, which is read first. A node that
    /// disowns the run between the two is not asked again, and the second answer stands.
    async fn on_owner_record<T: Validated + DeserializeOwned>(
        &self,
        sandbox: SandboxId,
        (node, record): Owned,
        call: OwnerCall<'_>,
        body: impl Fn(&internal::NodeSandboxRecord) -> Result<Option<Vec<u8>>> + Send + Sync,
    ) -> Result<OwnerAnswer<T>> {
        let first = self
            .client
            .verb::<T>(
                &node,
                call.method.clone(),
                call.path,
                body(&record)?,
                call.deadline,
            )
            .await;
        match first {
            Err(error) if error.peer_code() == Some(internal::InternalErrorCode::NotFound) => {
                if let Some(entry) = crate::owner::entry_of(&node, &record) {
                    self.owner.forget(&sandbox, entry.version);
                }
                let tried = Tried::Disowned(node.instance);
                let Resolved::Node { node, record } =
                    self.owner.past_hints(sandbox, Some(tried)).await?
                else {
                    return Err(explicit_resume());
                };
                let answer = self
                    .client
                    .verb::<T>(&node, call.method, call.path, body(&record)?, call.deadline)
                    .await?;
                Ok((node, record, answer))
            }
            other => other.map(|answer| (node, record, answer)),
        }
    }

    async fn record_verb<B: Serialize + Sync>(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        verb: &'static str,
        body: &B,
        deadline: Duration,
    ) -> Result<Reply<public::Sandbox>> {
        let bytes = encode("node request", body)?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb(verb);
        let (node, answer) = self
            .on_owner::<internal::NodeSandboxRecord>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline,
                },
                Some(bytes),
            )
            .await?;
        self.owner.publish(&node, &answer.body);
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&answer.body, Some(&node.data_plane_address))?,
            replayed: answer.replayed,
        })
    }

    /// Changes a sandbox's labels or lifecycle.
    pub async fn patch(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::PatchSandboxRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        if let Some(labels) = &request.labels {
            agentrun_domain::check_labels(labels.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
        }
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesPatch,
            &request,
            key,
        )?;
        let path = InternalPath::new("/internal/v1/sandboxes").segment(sandbox);
        let call = OwnerCall {
            method: Method::PATCH,
            path: &path,
            deadline: nodes::FAST,
        };
        let patch = internal::NodeSandboxPatchRequest {
            mutation: mutation.clone(),
            labels: request.labels.clone(),
            lifecycle: request
                .lifecycle
                .as_ref()
                .map(lifecycle_patch)
                .transpose()?,
        };
        let body = encode("patch", &patch)?;
        let (node, answer) = self
            .on_owner::<internal::NodeSandboxRecord>(caller, sandbox, call, Some(body))
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&answer.body, Some(&node.data_plane_address))?,
            replayed: answer.replayed,
        })
    }

    /// Resumes a paused sandbox on its owner node; a running one answers its record. An archived
    /// sandbox is restored on a placed node, and one whose restore is pending is waited for: the
    /// caller hears what became of it, whoever began it.
    ///
    /// The resume goes on where its caller leaves, with the resize that belongs to it.
    pub async fn resume(
        self: &Arc<Self>,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::ResumeRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        let (service, caller, key) = (Arc::clone(self), caller.clone(), key.clone());
        tokio::spawn(async move {
            service
                .resume_to_the_end(&caller, sandbox, request, &key)
                .await
        })
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%sandbox, error = %error, "a resume ended before its answer");
            Err(ApiError::refused(
                PublicCode::Internal,
                "the resume ended before its answer",
            ))
        })
    }

    async fn resume_to_the_end(
        self: &Arc<Self>,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::ResumeRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        // A boot has no later resize to hold the ceilings: a size above them is refused first.
        check_size_ceiling(
            caller.policy.sandbox_vcpus_max,
            caller.policy.sandbox_mem_mib_max,
            request.vcpus,
            request.mem_mib,
        )?;
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesResume,
            &request,
            key,
        )?;
        let (remote_memory, rootfs) = narrowed(
            &caller.policy,
            request.remote_memory.as_deref(),
            request.root.as_deref(),
        )?;
        let body = internal::NodeResumeRequest {
            restart_application: request.restart_application,
            request_id: mutation.request_id,
            operation_id: mutation.operation_id,
            operation_digest: mutation.operation_digest,
            tenant_id: mutation.tenant_id,
            remote_memory,
            rootfs,
            network_authority: self
                .create
                .network_authority(caller.tenant, &caller.policy)
                .await?,
            vcpus: request.vcpus,
            mem_mib: request.mem_mib,
            limits: None,
        };
        let deadline = if request.restart_application == Some(true) {
            nodes::RESUME_RESTARTING
        } else {
            nodes::VM_WORK
        };
        let resume = Resume {
            caller,
            sandbox,
            operation,
            request: &request,
            body: &body,
            until: tokio::time::Instant::now()
                + if request.restart_application == Some(true) {
                    deadline.max(self.archive.resume_timeout)
                } else {
                    self.archive.resume_timeout
                },
        };
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("resume");
        let call = OwnerCall {
            method: Method::POST,
            path: &path,
            deadline,
        };
        let mut refused = false;
        let (node, answer) = loop {
            let found = match self.resume_at_node(caller, sandbox, &call, &body).await {
                Ok(ControlFlow::Break(resumed)) => break resumed,
                Ok(ControlFlow::Continue(found)) => found,
                // The restore that the node refused it for may have ended since: once more. What
                // the node says of any other state stands.
                Err(error) if is_of_the_state(&error) && !refused => {
                    let now = (self.owner).resolve(caller.tenant, sandbox, nodes::FAST);
                    match now.await {
                        Ok(Resolved::Node { record, .. })
                            if record.state == internal::NodeSandboxLifecycle::Running => {}
                        _ => return Err(error),
                    }
                    refused = true;
                    None
                }
                Err(error) => return Err(error),
            };
            if let Some(found) = found
                && let Some(reply) = self.restore_archived(&resume, found).await?
            {
                return Ok(reply);
            }
            if tokio::time::Instant::now() >= resume.until {
                return Err(restoring());
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        };
        let internal::NodeResumeReady {
            sandbox: record,
            data_plane,
            ..
        } = answer.body;
        self.owner.publish(&node, &record);
        let record = self
            .resize_after_resume(caller, sandbox, operation, &request, record)
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&record, Some(&data_plane.endpoint))?,
            replayed: answer.replayed,
        })
    }

    /// Has the node of the sandbox resume it, or says what stands where none can: the anchor of
    /// one that is archived or on its way, or nothing where that is over by now.
    ///
    /// The node gets the resume at once. Only one that names vCPUs reads the record first, whose
    /// class and rates say those of the new size.
    async fn resume_at_node(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        call: &OwnerCall<'_>,
        body: &internal::NodeResumeRequest,
    ) -> Result<ControlFlow<Resumed, Option<SandboxAnchor>>> {
        let sent = if let Some(vcpus) = body.vcpus {
            match (self.owner)
                .resolve(caller.tenant, sandbox, nodes::FAST)
                .await?
            {
                Resolved::Node { record, .. }
                    if record.state == internal::NodeSandboxLifecycle::CreatingFromArtifact =>
                {
                    return Ok(ControlFlow::Continue(self.store.anchor(&sandbox).await?));
                }
                Resolved::Node { node, record } => self
                    .on_owner_record(sandbox, (node, record), call.clone(), |owner| {
                        let limits = Some(self.limits_at(owner, vcpus)?);
                        let body = internal::NodeResumeRequest {
                            limits,
                            ..body.clone()
                        };
                        encode("resume", &body).map(Some)
                    })
                    .await
                    .map(|(node, _, answer)| (node, answer)),
                Resolved::Archived(anchor) => {
                    let anchor = SandboxAnchor::ArchivedAnchor(anchor.as_ref().clone());
                    return Ok(ControlFlow::Continue(Some(anchor)));
                }
                Resolved::Restoring(anchor) => {
                    let anchor = SandboxAnchor::ActiveAnchor(anchor.as_ref().clone());
                    return Ok(ControlFlow::Continue(Some(anchor)));
                }
            }
        } else {
            let body = encode("resume", body)?;
            match self
                .send_owner(caller, sandbox, call.clone(), Some(body))
                .await
            {
                Ok(Sent::Node(node, reply)) => {
                    nodes::answer_of(&node, &reply).map(|answer| (node, answer))
                }
                Ok(Sent::NoNode(anchor)) => return Ok(ControlFlow::Continue(Some(*anchor))),
                Err(error) => Err(error),
            }
        };
        match sent {
            Ok(resumed) => Ok(ControlFlow::Break(resumed)),
            // It is on its way to the node, or the archive of a paused one was just committed.
            Err(error) if is_of_the_state(&error) => match self.store.anchor(&sandbox).await? {
                Some(anchor) if !has_owner(&anchor) => Ok(ControlFlow::Continue(Some(anchor))),
                _ => Err(error),
            },
            Err(error) => Err(error),
        }
    }

    /// The limits of `owner`'s sandbox at `vcpus`: its own as they are where that changes nothing.
    fn limits_at(
        &self,
        owner: &internal::NodeSandboxRecord,
        vcpus: u32,
    ) -> Result<internal::SandboxLimits> {
        if vcpus == owner.resources.vcpus {
            return Ok(owner.limits.clone());
        }
        self.create
            .resized_limits(&owner.class, &owner.limits, owner.resources.vcpus, vcpus)
    }

    /// The resize of `owner`'s sandbox to `target`, sent to its node. Its rates follow its vCPUs; a
    /// memory change moves none.
    fn resize_request(
        &self,
        mutation: &internal::NodeMutationRequest,
        owner: &internal::NodeSandboxRecord,
        target: &public::ResizeRequest,
    ) -> Result<internal::NodeResizeRequest> {
        Ok(internal::NodeResizeRequest {
            mutation: mutation.clone(),
            budget_ms: u64::try_from(nodes::RESIZE_BUDGET.as_millis()).unwrap_or(u64::MAX),
            vcpus: target.vcpus,
            mem_mib: target.mem_mib,
            limits: self.limits_at(owner, target.vcpus.unwrap_or(owner.resources.vcpus))?,
        })
    }

    /// Resizes a resumed sandbox to the size its resume named where `record`, the owner's record
    /// once the resume answered ready, does not have it (a cold boot always has it): through the
    /// ordinary resize, under the operation derived from the resume's, so a retried resume
    /// resizes once. Answers the record the sandbox runs at.
    pub(crate) async fn resize_after_resume(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        resume: OperationId,
        request: &public::ResumeRequest,
        record: internal::NodeSandboxRecord,
    ) -> Result<internal::NodeSandboxRecord> {
        let Some(target) = resize_owed(&record.resources, request.vcpus, request.mem_mib) else {
            return Ok(record);
        };
        let mutation = internal::NodeMutationRequest {
            request_id: request_uuid(),
            operation_id: uuid_of(OperationId::resume_resize(resume)),
            operation_digest: digest_of(DigestRoute::SandboxesResize, &target)?,
            tenant_id: caller.tenant.to_string(),
        };
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("resize");
        let owner = self.owner_node(caller, sandbox).await?;
        let (node, _, answer) = self
            .on_owner_record::<internal::NodeSandboxRecord>(
                sandbox,
                owner,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: nodes::RESIZE_BUDGET + nodes::FAST,
                },
                |owner| {
                    encode("resize", &self.resize_request(&mutation, owner, &target)?).map(Some)
                },
            )
            .await?;
        self.owner.publish(&node, &answer.body);
        Ok(answer.body)
    }

    /// A cell's fork of a running sandbox, or its snapshot (a fork with no children): a durable
    /// operation the admin worker's fork coordinator drives. The operation derives from the tenant,
    /// the sandbox and the key, and stages the fork source's checkpoint, whose ID derives from it;
    /// a retry with the key replays the operation and places nothing more. The planner lays the
    /// children out: they fill the parent's node first, and with `publish` the other nodes that
    /// can restore the published checkpoint; without it only the parent's node reads it. A child
    /// no node has room for is refused in the plan, and a fork whose every child is so is refused.
    pub async fn fork(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: ForkPlan,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Operation>> {
        self.vouched_for()?;
        let policy = &caller.policy;
        let (operation, mutation) =
            mutation(caller.tenant, &sandbox, request.route, &request.body, key)?;
        let found = self.repeat_or(&mutation, self.owner_node(caller, sandbox));
        let (parent, record) = match found.await? {
            ControlFlow::Break(repeat) => return Ok(repeat),
            ControlFlow::Continue(owner) => owner,
        };
        if record.execution_id.is_none() {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the sandbox has no running guest",
            ));
        }
        crate::data_disk::may_fork(&record)?;
        if request.count > 0 {
            // Each child is a sandbox of the parent's size, which the tenant may not start any
            // more where its ceiling was lowered since. A snapshot starts nothing.
            check_size_ceiling(
                policy.sandbox_vcpus_max,
                policy.sandbox_mem_mib_max,
                Some(record.resources.vcpus),
                Some(record.resources.mem_mib),
            )?;
        }
        let parent_key = internal::NodeInstanceKey {
            node_id: parent.node_id.to_string(),
            instance_uid: parent.instance,
        };
        let artifact = agentrun_identity::ArtifactId::of_operation(
            false,
            caller.tenant,
            operation,
            agentrun_identity::ArtifactPurpose::ForkSource,
        );
        let (remote_memory, rootfs) = narrowed(
            policy,
            request.remote_memory.as_deref(),
            request.root.as_deref(),
        )?;
        if let Some(spread) = &request.spread
            && !request.publish
            && request.count > spread.max_per_node
        {
            return Err(ApiError::refused(
                PublicCode::UnsupportedCombination,
                "a spread that needs a second node needs publish",
            ));
        }
        let laid = if request.count == 0 {
            Vec::new()
        } else {
            let start = Restore {
                operation,
                room: Room::of(&record.resources),
                virt: crate::policy::virt_of(policy),
                template_ref: &record.template_ref,
                // A child has its template's mounts, not its parent's.
                mounts: &[],
                network: &record.effective_network.required_capabilities,
                rootfs: &rootfs,
                remote_memory: &remote_memory,
                memory: Some(Memory::of_running(&record, &parent)),
            }
            .start()?
            .from_holder(parent.node_id.clone());
            let view = self.nodes.view();
            let among = |key: &NodeKey| {
                (request.publish || key.node_id == parent.node_id)
                    && targets::entry_of(&view, key).is_some()
            };
            let children = Children {
                count: request.count,
                max_per_node: request.spread.as_ref().map(|spread| spread.max_per_node),
                relax: request.spread.as_ref().is_some_and(|spread| {
                    spread.when_unsatisfiable == public::fork_spread::WhenUnsatisfiable::Relax
                }),
            };
            let mut laid = self.create.placer().plan_children(&start, children, &among);
            let is_strict = request.spread.as_ref().is_some_and(|spread| {
                spread.when_unsatisfiable == public::fork_spread::WhenUnsatisfiable::Reject
            });
            if !is_strict {
                let incarnation = InstanceId::from_uuid(parent.instance);
                last_at(
                    &mut laid,
                    &NodeKey::new(parent.node_id.clone(), incarnation),
                );
            }
            laid
        };
        if request.count > 0 && laid.iter().all(Vec::is_empty) {
            return Err(targets::no_target(
                &self.create.placer().node_facts(),
                crate::policy::virt_of(policy),
            ));
        }
        let children: Vec<internal::InternalOperationChild> = laid
            .into_iter()
            .zip(0..)
            .map(|(nodes, slot)| internal::InternalOperationChild {
                slot,
                state: if nodes.is_empty() {
                    internal::OperationChildState::Rejected
                } else {
                    internal::OperationChildState::Pending
                },
                sandbox_id: None,
                node_operation_id: None,
                error: nodes.is_empty().then(|| internal::InternalError {
                    code: internal::InternalErrorCode::CapacityUnavailable,
                    message: "no node had room for the child when the fork was planned".to_owned(),
                    retryable: true,
                    ..internal::InternalError::default()
                }),
                nodes: nodes
                    .into_iter()
                    .map(|key| internal::NodeInstanceKey {
                        node_id: key.node_id.to_string(),
                        instance_uid: key.incarnation.uuid(),
                    })
                    .collect(),
                labels: request.labels.clone(),
                remote_memory: remote_memory.clone(),
                rootfs: rootfs.clone(),
                archive_target: policy.archive_target,
                archive_after_secs: crate::pause::own_pause_delay(policy),
                replica_period_secs: policy.replica_period_secs,
            })
            .collect();
        let plan_digest = format!(
            "sha256:{:x}",
            <sha2::Sha256 as sha2::Digest>::digest(
                serde_json::to_vec(&children).unwrap_or_default()
            )
        );
        let hook_timeout_ms = crate::pause::hook_timeout(request.hook_timeout_ms)?;
        // Its capture is a pause's: the hook of its guest, then the work of its VM.
        let capture_time = crate::nodes::pause_deadline(hook_timeout_ms.map(u64::from));
        let capture_ms = i64::try_from(capture_time.as_millis()).unwrap_or(i64::MAX);
        let now = i64::try_from(self.clock.unix_ms()).unwrap_or(i64::MAX);
        let fork_source = internal::NodeForkSourceRequest {
            mutation: mutation.clone(),
            artifact_id: artifact.to_string(),
            fan_out: request.count.min(16),
            child_plan_digest: plan_digest,
            memory_compression: request
                .memory_compression
                .map(|c| same_shape("memory compression", &c))
                .transpose()?,
            hook_timeout_ms,
            not_after_ms: Some(now.saturating_add(capture_ms)),
            drop_page_cache: request.drop_page_cache,
        };
        let capture = serde_json::to_vec(&fork_source).unwrap_or_default();
        let authority = self
            .create
            .network_authority(caller.tenant, &caller.policy)
            .await?;
        let charge = self
            .charge_children(caller, operation, children.iter())
            .await?;
        let asked = self
            .store
            .create_operation(&internal::OperationCreateRequest {
                operation_id: uuid_of(operation),
                tenant_id: caller.tenant.to_string(),
                idempotency_key: key.as_str().to_owned(),
                request_digest: mutation.operation_digest.clone(),
                sandbox_id: Some(sandbox.to_string()),
                kind: internal::OperationKind::Fork,
                requested_completion: if request.publish {
                    internal::RequestedCompletion::ChildrenTerminalAndArtifactReady
                } else {
                    internal::RequestedCompletion::ChildrenTerminal
                },
                coordinator_plan: Some(internal::CoordinatorPlan {
                    source_node: Some(parent_key),
                    target_node: None,
                    fork_source_request: Some(fork_source),
                    accepted_at: u64::try_from(now).unwrap_or(0),
                    fork_network_authority: Some(authority),
                    fork_virt: Some(caller.policy.virt),
                    template_prepare_request: None,
                    template_publish: None,
                    migration_on_timeout: None,
                    toolkit_build: None,
                }),
                artifact_stage: Some(internal::ArtifactStageRequest {
                    artifact_id: artifact.to_string(),
                    tenant_id: caller.tenant.to_string(),
                    created_by: caller.tenant.to_string(),
                    kind: internal::ArtifactKind::Snapshot,
                    parent_id: None,
                    operation_id: uuid_of(operation),
                    toolkit: None,
                }),
                children,
                deadline: operation_deadline(self, capture_ms.saturating_add(FORK_LIFETIME_MS)),
            })
            .await;
        // The children of an operation the store holds have the charge, and so may those of one it
        // did not answer about.
        if !matches!(&asked, Ok((_, true)) | Err(ApiError::Unreachable { .. })) {
            self.quota.release(charge);
        }
        let (view, created) = asked?;
        if created {
            self.capture_ahead(parent, sandbox, capture);
        }
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: self.operation_heard(&view)?,
            replayed: !created,
        })
    }

    /// What a request for a cluster operation finds: the operation that its first delivery began,
    /// whatever became of the sandbox since, or else what `first` answers. The two are asked at
    /// once, and a repeat does not wait for the second.
    async fn repeat_or<T>(
        &self,
        mutation: &internal::NodeMutationRequest,
        first: impl Future<Output = Result<T>>,
    ) -> Result<ControlFlow<Reply<public::Operation>, T>> {
        let earlier = self
            .store
            .replayed(mutation.operation_id, &mutation.operation_digest);
        let (mut earlier, mut first) = (std::pin::pin!(earlier), std::pin::pin!(first));
        let (earlier, early) = tokio::select! {
            biased;
            earlier = &mut earlier => (earlier?, None),
            first = &mut first => (earlier.await?, Some(first)),
        };
        if let Some(view) = earlier {
            return Ok(ControlFlow::Break(Reply {
                status: StatusCode::ACCEPTED,
                body: self.operation_heard(&view)?,
                replayed: true,
            }));
        }
        Ok(ControlFlow::Continue(match early {
            Some(first) => first?,
            None => first.await?,
        }))
    }

    /// Has the parent's node capture a fork's source now, and not when the worker comes to the
    /// operation. The worker asks for the same capture under the same operation, so one that
    /// fails here, or that this replica dies before, costs the time saved and nothing else.
    fn capture_ahead(&self, node: Arc<NodeEntry>, sandbox: SandboxId, request: Vec<u8>) {
        let client = Arc::clone(&self.client);
        tokio::spawn(async move {
            let path = InternalPath::new("/internal/v1/sandboxes")
                .segment(sandbox)
                .verb("fork-source");
            let asked = client.verb::<internal::NodeOperationAccepted>(
                &node,
                Method::POST,
                &path,
                Some(request),
                CAPTURE_AHEAD,
            );
            if let Err(error) = asked.await {
                tracing::debug!(%sandbox, node = %node.node_id, %error, "a capture is left to the worker");
            }
        });
    }

    /// Takes a charge of the tenant's quota for each of `children` that has a node to start on. A
    /// retry of a fork the store holds takes none, whatever the tenant holds now.
    async fn charge_children(
        &self,
        caller: &TenantCaller,
        operation: OperationId,
        children: impl Iterator<Item = &internal::InternalOperationChild>,
    ) -> Result<Charge> {
        let starting = children
            .filter(|child| child.state == internal::OperationChildState::Pending)
            .count() as u64;
        let refused = match self
            .quota
            .acquire(caller.tenant, &caller.policy, starting)
            .await
        {
            Ok(charge) => return Ok(charge),
            Err(refused) => refused,
        };
        match self.store.operation(uuid_of(operation)).await? {
            Some(_) => Ok(Charge::Nothing),
            None => Err(refused),
        }
    }

    /// Replaces a running sandbox's VM with a restore of one of its own ready checkpoints, on
    /// its owner node.
    pub async fn rollback(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::RollbackRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesRollback,
            &request,
            key,
        )?;
        let snapshots = self.create.catalog();
        let record = snapshots
            .snapshot(caller.tenant, &request.snapshot_id)
            .await?;
        if record.kind != internal::ArtifactKind::Snapshot || record.recovery.is_some() {
            return Err(ApiError::refused(PublicCode::NotFound, "no such snapshot"));
        }
        let ready = convert::ready_descriptor(&record).ok_or_else(|| {
            ApiError::refused(PublicCode::SnapshotNotReady, "the snapshot is not ready")
        })?;
        let (remote_memory, rootfs) = narrowed(
            &caller.policy,
            request.remote_memory.as_deref(),
            request.root.as_deref(),
        )?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("rollback");
        let owner = self.owner_node(caller, sandbox).await?;
        let (node, _, answer) = self
            .on_owner_record::<internal::NodeResumeReady>(
                sandbox,
                owner,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: nodes::VM_WORK,
                },
                |record| {
                    let body = internal::NodeRollbackRequest {
                        mutation: mutation.clone(),
                        execution_id: run_fence(record)?.execution_id,
                        remote_memory: remote_memory.clone(),
                        rootfs: rootfs.clone(),
                        source: internal::AuthorizedArtifactDescriptor {
                            kind: internal::AuthorizedArtifactKind::Ready,
                            sealed: None,
                            committed: None,
                            ready: Some(ready.clone()),
                            held: None,
                        },
                    };
                    encode("rollback", &body).map(Some)
                },
            )
            .await?;
        let ready = answer.body;
        self.owner.publish(&node, &ready.sandbox);
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&ready.sandbox, Some(&ready.data_plane.endpoint))?,
            replayed: answer.replayed,
        })
    }

    /// Writes one anchor command; answers what it did.
    pub(crate) async fn anchor_write(
        &self,
        sandbox: SandboxId,
        command: &internal::AnchorCommand,
    ) -> Result<internal::AnchorWrite> {
        let body = encode("anchor command", command)?;
        let path = InternalPath::new("/internal/v1/anchors").segment(sandbox);
        self.store_write(Method::PUT, &path, body).await
    }

    /// Sends the store a write that it knows again: one whose answer is lost is sent once more.
    pub(crate) async fn store_write<T>(
        &self,
        method: Method,
        path: &InternalPath,
        body: Vec<u8>,
    ) -> Result<T>
    where
        T: Validated + DeserializeOwned,
    {
        let began = tokio::time::Instant::now();
        let mut pause = ANCHOR_SEND_PAUSE;
        let mut sends = 1;
        loop {
            let written = self
                .store
                .call::<T>(method.clone(), path, Some(body.clone()))
                .await;
            match written {
                Ok((_, write)) => return Ok(write),
                Err(error)
                    if error.is_final()
                        || sends == ANCHOR_SENDS
                        || began.elapsed() + pause > ANCHOR_SENDS_WITHIN =>
                {
                    return Err(error);
                }
                Err(_) => {
                    tokio::time::sleep(spread(pause, 0.25)).await;
                    pause *= 2;
                    sends += 1;
                }
            }
        }
    }

    /// Changes a running sandbox's vCPUs or memory.
    pub async fn resize(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::ResizeRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        if request.vcpus.is_none() && request.mem_mib.is_none() {
            return Err(ApiError::refused(
                PublicCode::InvalidRequest,
                "a resize names vcpus or mem_mib",
            ));
        }
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesResize,
            &request,
            key,
        )?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("resize");
        let owner = self.owner_node(caller, sandbox).await?;
        let (node, _, answer) = self
            .on_owner_record::<internal::NodeSandboxRecord>(
                sandbox,
                owner,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: nodes::RESIZE_BUDGET + nodes::FAST,
                },
                |record| {
                    check_size_ceiling(
                        caller.policy.sandbox_vcpus_max,
                        caller.policy.sandbox_mem_mib_max,
                        request
                            .vcpus
                            .filter(|asked| *asked > record.resources.vcpus),
                        request
                            .mem_mib
                            .filter(|asked| *asked > record.resources.mem_mib),
                    )?;
                    encode("resize", &self.resize_request(&mutation, record, &request)?).map(Some)
                },
            )
            .await?;
        self.owner.publish(&node, &answer.body);
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&answer.body, Some(&node.data_plane_address))?,
            replayed: answer.replayed,
        })
    }

    /// Sets a running sandbox's deadline to now plus its TTL.
    pub async fn touch(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        let empty = serde_json::Map::new();
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesTouch,
            &empty,
            key,
        )?;
        self.record_verb(caller, sandbox, "touch", &mutation, nodes::VM_WORK)
            .await
    }

    /// Reads one of the owner's documents of a sandbox (`environment`, `application`,
    /// `network-policy`, `usage`, `exports`, `diagnostics`).
    pub async fn read_document<T: Validated + DeserializeOwned + Serialize, P: DeserializeOwned>(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        document: &'static str,
        query: &[(&'static str, u64)],
    ) -> Result<P> {
        let path = document_path(caller, sandbox, document, query);
        let (node, answer) = self
            .on_owner::<T>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::GET,
                    path: &path,
                    deadline: nodes::FAST,
                },
                None,
            )
            .await?;
        document_of(Peer::Node(node.node_id.to_string()), sandbox, &answer.body)
    }

    /// Reads the samples a sandbox's node stored of it, which outlive the run on that node. The
    /// node asked is the one that runs it; for a sandbox that ended or is archived, the one its
    /// anchor last named, else the one its ID was minted for (a kill of a sandbox that never
    /// moved writes no anchor). A node that holds nothing of it answers `404`. One that ran it
    /// before it moved still has the samples of that time and would answer them, so a hint alone
    /// chooses no node: the owner is found by its record.
    pub async fn read_diagnostics<P: DeserializeOwned>(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        query: &[(&'static str, u64)],
    ) -> Result<P> {
        let node = match self.owner_node(caller, sandbox).await {
            Ok((node, _)) => node,
            Err(error) => {
                let last = match error.public_code(agentrun_error::OperationKind::Other) {
                    // The resolver proved the sandbox this tenant's before it answered either.
                    PublicCode::Gone | PublicCode::ExplicitResumeRequired => {
                        self.last_node(sandbox).await?
                    }
                    // A node keeps the samples of a sandbox for longer than its row. One without
                    // an anchor ran on the node that made its ID and nowhere else.
                    PublicCode::NotFound
                        if error.peer_code().is_none() && sandbox.tenant() == caller.tenant =>
                    {
                        match self.owner().place(sandbox, None).await {
                            Ok(Found::Absent(made_it)) => made_it,
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let Some(last) = last else {
                    return Err(error);
                };
                last
            }
        };
        let path = document_path(caller, sandbox, "diagnostics", query);
        let answer = self
            .client
            .verb::<internal::SandboxDiagnostics>(&node, Method::GET, &path, None, nodes::FAST)
            .await?;
        document_of(Peer::Node(node.node_id.to_string()), sandbox, &answer.body)
    }

    /// The node that last held a sandbox no node runs: the one its anchor names, whatever its
    /// incarnation now (what a node keeps of an ended run outlives its restarts), else the one
    /// its ID was minted for.
    async fn last_node(&self, sandbox: SandboxId) -> Result<Option<Arc<NodeEntry>>> {
        let named = match self.store.anchor(&sandbox).await? {
            Some(internal::SandboxAnchor::ActiveAnchor(anchor)) => Some(anchor.owner),
            Some(internal::SandboxAnchor::ArchivedAnchor(anchor)) => Some(anchor.source),
            Some(internal::SandboxAnchor::DeletedAnchor(anchor)) => anchor.source,
            None => None,
        };
        let view = self.nodes.view();
        let named = named
            .and_then(|key| agentrun_identity::NodeId::parse(&key.node_id).ok())
            .and_then(|node| view.get(&node).cloned());
        Ok(named.or_else(|| view.by_tag(&sandbox.tag()).cloned()))
    }

    /// Replaces or merges a running sandbox's environment.
    pub async fn update_environment(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::UpdateEnvironmentRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::EnvironmentStatus>> {
        crate::create::check_env(&request.env)?;
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesEnvironmentUpdate,
            &request,
            key,
        )?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .fixed("environment");
        let owner = self.owner_node(caller, sandbox).await?;
        let (_, _, answer) = self
            .on_owner_record::<internal::EnvironmentStatus>(
                sandbox,
                owner,
                OwnerCall {
                    method: Method::PUT,
                    path: &path,
                    deadline: nodes::VM_WORK,
                },
                |record| {
                    let body = internal::NodeUpdateEnvironmentRequest {
                        mutation: mutation.clone(),
                        expected_instance: record.owner.clone(),
                        run: run_fence(record)?,
                        update: internal::UpdateEnvironmentRequest {
                            operation_id: uuid_of(operation),
                            expected_epoch: request.expected_epoch.clone(),
                            expected_revision: request.expected_revision,
                            mode: same_shape("environment mode", &request.mode)?,
                            env: request.env.clone(),
                            remove: request.remove.clone(),
                            reader_gid: request.reader_gid,
                        },
                    };
                    encode("environment", &body).map(Some)
                },
            )
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: same_shape("environment", &answer.body)?,
            replayed: answer.replayed,
        })
    }

    /// Updates a running sandbox's network policy live at its owner: the selection resolved
    /// and pinned as a create's, under the run's own egress mode, inspection profile and DNS
    /// servers (a live update keeps them); answered once the node applied it.
    pub async fn update_network_policy(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::UpdateNetworkPolicyRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::NetworkBindingStatus>> {
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesNetworkPolicyUpdate,
            &request,
            key,
        )?;
        let (binding, inline) = self
            .creator()
            .selection(caller.tenant, &caller.policy, &request.policy)
            .await?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .fixed("network-policy");
        let owner = self.owner_node(caller, sandbox).await?;
        let (_, _, answer) = self
            .on_owner_record::<internal::NetworkBindingStatus>(
                sandbox,
                owner,
                OwnerCall {
                    method: Method::PUT,
                    path: &path,
                    deadline: nodes::VM_WORK,
                },
                |record| {
                    let effective = &record.effective_network;
                    let body = internal::NodeUpdateNetworkPolicyRequest {
                        mutation: mutation.clone(),
                        expected_instance: record.owner.clone(),
                        run: run_fence(record)?,
                        expected_revision: request.expected_revision,
                        network: internal::NodeNetworkInput {
                            egress_mode: effective.egress_mode,
                            required_capabilities: effective.required_capabilities.clone(),
                            adapter_profile_version: effective.adapter_profile_version,
                            inspection: effective.inspection,
                            policy: binding.clone(),
                            inline: inline.clone(),
                            dns: effective.dns.clone(),
                        },
                        budget_ms: POLICY_UPDATE_BUDGET_MS,
                    };
                    encode("network policy update", &body).map(Some)
                },
            )
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: same_shape("network binding", &answer.body)?,
            replayed: answer.replayed,
        })
    }

    /// Restarts a running sandbox's application.
    pub async fn restart_application(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::RestartApplicationRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::ApplicationStatus>> {
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesApplicationRestart,
            &request,
            key,
        )?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .fixed("application/restart");
        let wait = nodes::VM_WORK + Duration::from_millis(request.timeout_ms.unwrap_or(0));
        let owner = self.owner_node(caller, sandbox).await?;
        let (_, _, answer) = self
            .on_owner_record::<internal::ApplicationStatus>(
                sandbox,
                owner,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: wait,
                },
                |record| {
                    let body = internal::NodeRestartApplicationRequest {
                        mutation: mutation.clone(),
                        expected_instance: record.owner.clone(),
                        run: run_fence(record)?,
                        restart: internal::RestartApplicationRequest {
                            operation_id: uuid_of(operation),
                            expected_epoch: request.expected_epoch.clone(),
                            expected_revision: request.expected_revision,
                            expected_generation: request.expected_generation,
                            timeout_ms: request.timeout_ms,
                        },
                    };
                    encode("restart", &body).map(Some)
                },
            )
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: same_shape("application", &answer.body)?,
            replayed: answer.replayed,
        })
    }

    /// Reads a dump of each sentry of a running sandbox.
    pub async fn sentry_dumps(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::SandboxSentryDumpsRequest,
    ) -> Result<public::SandboxSentryDumps> {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .fixed("diagnostics/sentry-dumps")
            .query("tenant_id", caller.tenant);
        let body = encode("sentry dumps", &request)?;
        let (node, answer) = self
            .on_owner::<internal::SandboxSentryDumps>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: nodes::GUEST_READ,
                },
                Some(body),
            )
            .await?;
        document_of(Peer::Node(node.node_id.to_string()), sandbox, &answer.body)
    }

    /// Issues a renewed connect ticket: reads no owner.
    pub fn connect(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
    ) -> Result<public::ConnectTicket> {
        self.vouched_for()?;
        self.tickets.connect(caller.tenant, sandbox)
    }

    /// Issues an ingress ticket for one port: reads no owner.
    pub fn ingress(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: &public::IngressTicketRequest,
    ) -> Result<public::IngressTicket> {
        self.vouched_for()?;
        self.tickets.ingress(caller.tenant, sandbox, request)
    }

    /// Issues a ticket for a raw stream to one port: reads no owner.
    pub fn port_ticket(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        port: u16,
        request: &public::PortTicketRequest,
    ) -> Result<public::PortTicket> {
        self.vouched_for()?;
        self.tickets.port(caller.tenant, sandbox, port, request)
    }

    /// What a caller is answered of an operation that the store answered.
    fn operation_heard(&self, view: &internal::InternalOperationView) -> Result<public::Operation> {
        self.create.catalog().names().heard_of(view);
        convert::operation(view)
    }

    /// Reads a cluster operation of the caller's.
    pub async fn operation(
        &self,
        caller: TenantId,
        operation: agentrun_identity::Uuid,
    ) -> Result<public::Operation> {
        let view = self.store.operation(operation).await?;
        match view {
            Some(view) if view.tenant_id == caller.as_str() => self.operation_heard(&view),
            _ => Err(ApiError::refused(PublicCode::NotFound, "no such operation")),
        }
    }

    /// Lists the caller's sandboxes, its archived ones among them.
    pub async fn list(
        &self,
        caller: &TenantCaller,
        query: ListQuery,
    ) -> Result<public::SandboxList> {
        let placer = self.create.placer();
        let silent_for = |node: &NodeEntry| {
            let instance = InstanceId::from_uuid(node.instance);
            placer.silent_for(&NodeKey::new(node.node_id.clone(), instance))
        };
        self.list.list(caller, query, &silent_for).await
    }

    /// Reads a node's answer for the data plane: the owner's address of a sandbox.
    pub async fn data_plane_owner(
        &self,
        sandbox: SandboxId,
        not_here: &[NodeTag],
    ) -> Result<internal::DataPlaneOwner> {
        let tenant = sandbox.tenant();
        match self
            .owner
            .resolve(tenant, sandbox, DATA_PLANE_PATIENCE)
            .await?
        {
            Resolved::Node { node, .. } if not_here.contains(&node.tag) => {
                // Its control process says that it holds the run, and its network process that it
                // does not. The first is the authority, so nothing is forgotten here; naming the
                // node again would only send the client back to it.
                API_METRICS.not_here_disagreements_total.inc();
                tracing::warn!(
                    %sandbox, node = %node.node_id,
                    "a node's network process does not hold a sandbox that its control process holds"
                );
                Err(ApiError::refused(
                    PublicCode::OwnerUnavailable,
                    "the sandbox's node does not serve it yet",
                )
                .with_retry_after(Duration::from_secs(1)))
            }
            Resolved::Node { node, .. } => Ok(internal::DataPlaneOwner {
                sandbox_id: sandbox.to_string(),
                data_plane_address: node.data_plane_address.clone(),
            }),
            Resolved::Archived(_) => Err(explicit_resume()),
            Resolved::Restoring(_) => Err(restoring()),
        }
    }
}

/// What a patch changes of the lifecycle: its node lays the members over those in force, under
/// the sandbox's lock, so that two patches at once both hold.
pub fn lifecycle_patch(asked: &public::LifecycleRequest) -> Result<internal::LifecyclePolicy> {
    if let Some(ttl) = asked.ttl_secs {
        agentrun_domain::TtlSecs::new(ttl)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
    }
    if asked.expiry_pause_kind.is_some() && asked.on_expiry == Some(public::ExpiryAction::Kill) {
        return Err(ApiError::refused(
            PublicCode::UnsupportedCombination,
            "expiry_pause_kind needs on_expiry pause",
        ));
    }
    same_shape("a lifecycle patch", asked)
}

impl ApiService {
    /// The registered version whose artifact is `artifact`, as `caller` may read it.
    async fn source_version(
        &self,
        caller: &TenantCaller,
        artifact: &str,
    ) -> Result<internal::StoreTemplateRecord> {
        let found = match agentrun_identity::ArtifactId::parse(artifact) {
            Ok(artifact) => {
                let path = InternalPath::new("/internal/v1/template-versions")
                    .segment(artifact)
                    .query("reader", caller.tenant);
                self.store.find(&path).await?
            }
            Err(_) => None,
        };
        found.ok_or_else(|| {
            ApiError::refused(
                PublicCode::UnsupportedCombination,
                "the sandbox booted no registered template the caller may read",
            )
        })
    }

    /// `POST /v1/sandboxes/{id}:template`: stages a `template_publish` operation whose
    /// coordinator asks the sandbox's node to publish it as the next version of the caller's
    /// template `name`, with a startup checkpoint of the version built on that node; `202`.
    pub async fn publish_template(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::PublishTemplateRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Operation>> {
        let invalid = |message: String| ApiError::refused(PublicCode::InvalidRequest, message);
        agentrun_identity::TemplateName::parse(&format!("{}/{}", caller.tenant, request.name))
            .map_err(|e| invalid(format!("the template name: {e}")))?;
        let published = request.published.unwrap_or(false);
        if published && request.grants.as_ref().is_some_and(|g| !g.is_empty()) {
            return Err(invalid("a published template takes no grants".to_owned()));
        }
        // `memory: source`: the source itself, captured with its disks, is the version's one
        // startup checkpoint; else the node boots the version and captures that.
        let snapshot_of =
            if request.memory == Some(public::publish_template_request::Memory::Source) {
                internal::StartupSnapshotOf::Source
            } else {
                internal::StartupSnapshotOf::Version
            };
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesTemplate,
            &request,
            key,
        )?;
        let found = self.repeat_or(&mutation, self.owner_node(caller, sandbox));
        let (node, record) = match found.await? {
            ControlFlow::Break(repeat) => return Ok(repeat),
            ControlFlow::Continue(owner) => owner,
        };
        if record.execution_id.is_none() {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the sandbox has no running guest",
            ));
        }
        if record
            .toolkit_mounts
            .as_ref()
            .is_some_and(|t| !t.is_empty())
            || record.export_path.is_some()
        {
            return Err(unsupported(
                "a sandbox with a toolkit mount or an export path publishes no template",
            ));
        }
        if !node.captures_disks {
            return Err(unsupported(
                "the sandbox's node does not take the disk of a guest that runs on, which a template \
                 is published from",
            ));
        }
        let source = self.source_version(caller, &record.template_ref).await?;
        // A whole disk has no change over its layers to publish.
        if crate::create::boots_firmware(&source) {
            return Err(unsupported(
                "a version whose root is a whole disk publishes no template from its sandboxes",
            ));
        }
        if source.origin != request.origin {
            return Err(unsupported(
                "the origin does not hold the source version's objects",
            ));
        }
        let version = agentrun_identity::ArtifactId::of_operation(
            published,
            caller.tenant,
            operation,
            agentrun_identity::ArtifactPurpose::TemplatePublish,
        );
        let checkpoint = agentrun_identity::ArtifactId::of_operation(
            false,
            caller.tenant,
            operation,
            agentrun_identity::ArtifactPurpose::TemplatePublishStartup,
        );
        let start = match &request.start {
            Some(start) => {
                agentrun_domain::check_template_start(start)
                    .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
                Some(same_shape("start", start)?)
            }
            None => source.start.clone(),
        };
        let object_compression = match request.object_compression {
            Some(c) => same_shape("object compression", &c)?,
            None => internal::ObjectCompression::Lz4,
        };
        // The source runs under its own network; a version is booted under a new one.
        let booted = match snapshot_of {
            internal::StartupSnapshotOf::Source => None,
            _ => Some(self.create.build_network(caller).await?),
        };
        let network = booted.as_ref().map_or(
            internal::GuestNetworkShape {
                egress_mode: record.effective_network.egress_mode,
                adapter_profile_version: record.effective_network.adapter_profile_version,
            },
            |booted| internal::GuestNetworkShape {
                egress_mode: booted.egress_mode,
                adapter_profile_version: booted.adapter_profile_version,
            },
        );
        let node_request = internal::NodeTemplatePublishRequest {
            mutation,
            sandbox_id: sandbox.to_string(),
            object_compression,
            origin: request.origin.clone(),
            source: crate::create::registered_ref(&source),
            startup: Some(internal::NodePublishStartup {
                snapshot_artifact_id: checkpoint.to_string(),
                version_artifact_id: version.to_string(),
                snapshot_of,
                start: start.clone(),
                memory_compression: request
                    .memory_compression
                    .map(|c| same_shape("memory compression", &c))
                    .transpose()?,
                tools: source.tools.clone(),
                network: booted,
            }),
            drop_page_cache: request.drop_page_cache,
        };
        // A version with no memory of its source is booted for its checkpoint: its first calls
        // count.
        let calls = match snapshot_of {
            internal::StartupSnapshotOf::Source => Duration::ZERO,
            _ => crate::create::wait::build_calls(start.as_ref()),
        };
        let lifetime = TEMPLATE_PUBLISH_LIFETIME_MS
            .saturating_add(i64::try_from(calls.as_millis()).unwrap_or(i64::MAX));
        let plan = internal::TemplatePublishPlan {
            request: node_request,
            backend: source.backend,
            name: request.name.clone(),
            artifact_id: version.to_string(),
            grants: request.grants.clone().unwrap_or_default(),
            start,
            startup: Some(internal::PublishedStartupPlan {
                snapshot_artifact_id: checkpoint.to_string(),
                snapshot_of,
                vcpus: record.resources.vcpus,
                mem_mib: record.resources.mem_mib,
                network,
            }),
        };
        let now = i64::try_from(self.clock.unix_ms()).unwrap_or(i64::MAX);
        let (view, created) = self
            .store
            .create_operation(&internal::OperationCreateRequest {
                operation_id: uuid_of(operation),
                tenant_id: caller.tenant.to_string(),
                idempotency_key: key.as_str().to_owned(),
                request_digest: plan.request.mutation.operation_digest.clone(),
                sandbox_id: Some(sandbox.to_string()),
                kind: internal::OperationKind::TemplatePublish,
                requested_completion: internal::RequestedCompletion::TemplateRegistered,
                coordinator_plan: Some(internal::CoordinatorPlan {
                    source_node: Some(internal::NodeInstanceKey {
                        node_id: node.node_id.to_string(),
                        instance_uid: node.instance,
                    }),
                    target_node: None,
                    fork_source_request: None,
                    accepted_at: u64::try_from(now).unwrap_or(0),
                    fork_network_authority: None,
                    fork_virt: None,
                    template_prepare_request: None,
                    template_publish: Some(plan),
                    migration_on_timeout: None,
                    toolkit_build: None,
                }),
                artifact_stage: Some(internal::ArtifactStageRequest {
                    artifact_id: checkpoint.to_string(),
                    tenant_id: caller.tenant.to_string(),
                    created_by: caller.tenant.to_string(),
                    kind: internal::ArtifactKind::Snapshot,
                    parent_id: None,
                    operation_id: uuid_of(operation),
                    toolkit: None,
                }),
                children: Vec::new(),
                deadline: operation_deadline(self, lifetime),
            })
            .await?;
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: self.operation_heard(&view)?,
            replayed: !created,
        })
    }

    /// `POST /v1/templates/{owner}/{name}/startup`: the owner's request to build a startup
    /// checkpoint of a version on one node. Stages the private checkpoint the operation derives
    /// and records a `template_prepare` operation whose worker asks the node to build it; `202`.
    pub async fn template_startup(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        request: public::TemplateStartupRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Operation>> {
        let template =
            agentrun_identity::TemplateName::parse(&format!("{owner}/{name}")).map_err(|e| {
                ApiError::refused(
                    PublicCode::InvalidRequest,
                    format!("the template name: {e}"),
                )
            })?;
        if template.tenant() != caller.tenant {
            return Err(ApiError::refused(
                PublicCode::NotFound,
                "only the template's owner builds its startup checkpoints",
            ));
        }
        let operation = OperationId::mutation(caller.tenant, &template.to_string(), key.as_str());
        let mutation = internal::NodeMutationRequest {
            request_id: request_uuid(),
            operation_id: uuid_of(operation),
            operation_digest: digest_of(DigestRoute::TemplatesStartup, &request)?,
            tenant_id: caller.tenant.to_string(),
        };
        // Looked up before a node is chosen: a repeat needs no node, and a full cell refuses none.
        if let ControlFlow::Break(repeat) = self.repeat_or(&mutation, async { Ok(()) }).await? {
            return Ok(repeat);
        }
        let artifact = agentrun_identity::ArtifactId::of_operation(
            false,
            caller.tenant,
            operation,
            agentrun_identity::ArtifactPurpose::StartupCheckpoint,
        );
        let build = self
            .create
            .startup_build(caller, &template, &request, mutation, &artifact)
            .await?;
        let now = i64::try_from(self.clock.unix_ms()).unwrap_or(i64::MAX);
        let calls = i64::try_from(build.calls.as_millis()).unwrap_or(i64::MAX);
        let lifetime = TEMPLATE_PREPARE_LIFETIME_MS.saturating_add(calls);
        let (view, created) = self
            .store
            .create_operation(&internal::OperationCreateRequest {
                operation_id: uuid_of(operation),
                tenant_id: caller.tenant.to_string(),
                idempotency_key: key.as_str().to_owned(),
                request_digest: build.request.mutation.operation_digest.clone(),
                sandbox_id: None,
                kind: internal::OperationKind::TemplatePrepare,
                requested_completion: internal::RequestedCompletion::ArtifactReady,
                coordinator_plan: Some(internal::CoordinatorPlan {
                    source_node: None,
                    target_node: Some(internal::NodeInstanceKey {
                        node_id: build.node.node_id.to_string(),
                        instance_uid: build.node.instance,
                    }),
                    fork_source_request: None,
                    accepted_at: u64::try_from(now).unwrap_or(0),
                    fork_network_authority: None,
                    fork_virt: None,
                    template_prepare_request: Some(build.request),
                    template_publish: None,
                    migration_on_timeout: None,
                    toolkit_build: None,
                }),
                artifact_stage: Some(internal::ArtifactStageRequest {
                    artifact_id: artifact.to_string(),
                    tenant_id: caller.tenant.to_string(),
                    created_by: caller.tenant.to_string(),
                    kind: internal::ArtifactKind::Snapshot,
                    parent_id: None,
                    operation_id: uuid_of(operation),
                    toolkit: None,
                }),
                children: Vec::new(),
                deadline: operation_deadline(self, lifetime),
            })
            .await?;
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: self.operation_heard(&view)?,
            replayed: !created,
        })
    }
}

/// How long a toolkit build may run from its operation's acceptance.
pub const TOOLKIT_BUILD_DEADLINE_MS: i64 = 300_000;

/// A toolkit request as its digest and records see it: no key of its source, and no query or
/// fragment of its URL or endpoint.
pub fn keyless(request: &public::ToolkitRequest) -> public::ToolkitRequest {
    let bare = |url: &str| url.split(['?', '#']).next().unwrap_or_default().to_owned();
    let mut kept = request.clone();
    kept.source.url = bare(&request.source.url);
    kept.source.endpoint = request.source.endpoint.as_deref().map(bare);
    kept.source.access_key_id = None;
    kept.source.secret_access_key = None;
    kept.source.session_token = None;
    kept
}

/// Whether a failed send of a toolkit build is one the admin worker repeats: no answer, or a
/// refusal that says to ask again.
pub fn worker_resends(error: &ApiError) -> bool {
    error.is_unreachable()
        || matches!(
            error,
            ApiError::Answered {
                retryable: true,
                ..
            }
        )
}

impl ApiService {
    /// `POST /v1/toolkits`: takes the source's key out of the request first, checks that
    /// the source can be fetched and that its host is on the cell's allow list, records the build operation with the
    /// toolkit staged under it on the roomiest node of the table and the build in its plan, sends
    /// the node the build with the key, and answers `202` with the toolkit and its operation. A
    /// replay sends the build again (the node answers the one its operation started).
    ///
    /// The plan keeps the build with no key and no query, and, where the replica holds toolkit
    /// seal keys, the whole source sealed under the first, which the admin worker opens to send
    /// the build again while the node keeps no result of it. A send that gets no answer or a
    /// retryable refusal is then the worker's to repeat, and the caller is answered `202`.
    pub async fn create_toolkit(
        &self,
        caller: &TenantCaller,
        mut request: public::ToolkitRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::ToolkitAccepted>> {
        let secret = internal::NodeToolkitSource {
            url: request.source.url.clone(),
            endpoint: request.source.endpoint.clone(),
            region: request.source.region.clone(),
            access_key_id: request.source.access_key_id.take(),
            secret_access_key: request.source.secret_access_key.take(),
            session_token: request.source.session_token.take(),
        };
        let kept = keyless(&request);
        let invalid = |m: String| ApiError::refused(PublicCode::InvalidRequest, m);
        let server = agentrun_domain::fetch_host(&secret.url, secret.endpoint.as_deref())
            .map_err(|error| invalid(error.to_string()))?;
        let source = agentrun_domain::SourceUrl::parse(&secret.url)
            .map_err(|error| invalid(error.to_string()))?;
        let toolkits = self.create.catalog().toolkits();
        let held = toolkits
            .allowing(std::slice::from_ref(&server.host))
            .await?;
        if !held.allows(&server.host) {
            return Err(invalid(format!(
                "the source's host {} is not on the cell's allow list",
                server.host
            )));
        }
        // Half a key signs nothing, and the node would find it out after the build was recorded.
        if secret.access_key_id.is_some() != secret.secret_access_key.is_some()
            || (secret.session_token.is_some() && secret.access_key_id.is_none())
        {
            return Err(invalid(
                "access_key_id and secret_access_key come together, a session_token with them"
                    .to_owned(),
            ));
        }
        if request.format == public::ToolkitFormat::Directory && secret.endpoint.is_none() {
            return Err(invalid(
                "a directory source is a prefix of a bucket: an s3 URL with its endpoint"
                    .to_owned(),
            ));
        }
        if request.format != public::ToolkitFormat::Directory
            && secret.endpoint.is_some()
            && source.file_name().is_none()
        {
            return Err(invalid(
                "an s3 URL of one object names its key; a prefix is a directory source".to_owned(),
            ));
        }
        let is_archive = !matches!(
            request.format,
            public::ToolkitFormat::Directory | public::ToolkitFormat::File
        );
        if request.extract.is_some() && !is_archive {
            return Err(invalid(
                "extract says whether an archive is unpacked, and this source is none".to_owned(),
            ));
        }
        let operation = OperationId::mutation(caller.tenant, "toolkits", key.as_str());
        let digest = digest_of(DigestRoute::ToolkitsCreate, &kept)?;
        let artifact = agentrun_identity::ArtifactId::of_operation(
            false,
            caller.tenant,
            operation,
            agentrun_identity::ArtifactPurpose::Toolkit,
        );
        let owner = match &request.owner {
            Some(owner) => same_shape("toolkit owner", owner)?,
            None => internal::NodeToolkitOwner { uid: 0, gid: 0 },
        };
        let pushed = request.pushed.unwrap_or(false);
        let view = self.nodes.view();
        let node = view
            .nodes()
            .filter(|node| node.builds_toolkits)
            .max_by_key(|node| {
                let node = node.node_id.to_string();
                (
                    agentrun_domain::turn_of(operation.uuid().as_bytes(), &node),
                    node,
                )
            })
            .cloned()
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::CapacityUnavailable,
                    "no node of this cell builds toolkits",
                )
            })?;
        let now = i64::try_from(self.clock.unix_ms()).unwrap_or(i64::MAX);
        let recorded = internal::NodeToolkitBuildRequest {
            operation_id: uuid_of(operation),
            toolkit: artifact.to_string(),
            tenant_id: caller.tenant.to_string(),
            source: internal::NodeToolkitSource {
                url: kept.source.url.clone(),
                endpoint: kept.source.endpoint.clone(),
                region: kept.source.region.clone(),
                access_key_id: None,
                secret_access_key: None,
                session_token: None,
            },
            format: same_shape("toolkit format", &request.format)?,
            extract: request.extract.unwrap_or(true),
            owner: owner.clone(),
            max_image_bytes: agentrun_domain::TOOLKIT_IMAGE_MAX_BYTES,
            deadline_ms: u64::try_from(now.saturating_add(TOOLKIT_BUILD_DEADLINE_MS)).unwrap_or(0),
            allowed_hosts: held.hosts().to_vec(),
        };
        let sealed_source = self
            .toolkit_seal
            .load()
            .seal(&internal::NodeToolkitBuildRequest {
                source: secret.clone(),
                ..recorded.clone()
            })
            .map_err(|source| ApiError::Seal {
                source,
                location: snafu::location!(),
            })?;
        let (view_op, created) = self
            .store
            .create_operation(&internal::OperationCreateRequest {
                operation_id: uuid_of(operation),
                tenant_id: caller.tenant.to_string(),
                idempotency_key: key.as_str().to_owned(),
                request_digest: digest,
                sandbox_id: None,
                kind: internal::OperationKind::ToolkitBuild,
                requested_completion: internal::RequestedCompletion::ArtifactReady,
                coordinator_plan: Some(internal::CoordinatorPlan {
                    source_node: None,
                    target_node: Some(internal::NodeInstanceKey {
                        node_id: node.node_id.to_string(),
                        instance_uid: node.instance,
                    }),
                    fork_source_request: None,
                    accepted_at: u64::try_from(now).unwrap_or(0),
                    fork_network_authority: None,
                    fork_virt: None,
                    template_prepare_request: None,
                    template_publish: None,
                    migration_on_timeout: None,
                    toolkit_build: Some(internal::ToolkitBuildPlan {
                        request: recorded.clone(),
                        sealed_source,
                    }),
                }),
                artifact_stage: Some(internal::ArtifactStageRequest {
                    artifact_id: artifact.to_string(),
                    tenant_id: caller.tenant.to_string(),
                    created_by: caller.tenant.to_string(),
                    kind: internal::ArtifactKind::Toolkit,
                    parent_id: None,
                    operation_id: uuid_of(operation),
                    toolkit: Some(internal::ToolkitStage {
                        description: request.description.clone(),
                        owner: owner.clone(),
                        pushed,
                    }),
                }),
                children: Vec::new(),
                deadline: operation_deadline(self, TOOLKIT_BUILD_LIFETIME_MS),
            })
            .await?;
        // The build goes to the node the operation names, which a replay may not have picked, as
        // the operation records it (a replay's record is the first request's), with this
        // request's source.
        let plan = view_op.coordinator_plan.as_ref();
        let planned = plan
            .and_then(|p| p.target_node.as_ref())
            .and_then(|t| view.incarnation(&t.node_id, &t.instance_uid).cloned());
        let kept_build = plan.and_then(|p| p.toolkit_build.as_ref());
        let resent_by_worker = kept_build.is_some_and(|b| b.sealed_source.is_some());
        if let Some(node) = planned {
            let mut build = match kept_build {
                Some(kept) => kept.request.clone(),
                // An operation recorded without its build: its deadline is its acceptance's.
                None => internal::NodeToolkitBuildRequest {
                    deadline_ms: u64::try_from(
                        view_op.created_at.saturating_add(TOOLKIT_BUILD_DEADLINE_MS),
                    )
                    .unwrap_or(0),
                    ..recorded
                },
            };
            build.source = secret;
            let body = encode("toolkit build", &build)?;
            let sent = self
                .client
                .verb::<internal::NodeToolkitBuild>(
                    &node,
                    Method::POST,
                    &InternalPath::new("/internal/v1/toolkits:build"),
                    Some(body),
                    nodes::FAST,
                )
                .await;
            match sent {
                Ok(_) => {}
                Err(error) if resent_by_worker && worker_resends(&error) => {
                    tracing::info!(
                        operation_id = %uuid_of(operation),
                        error = %error,
                        "a toolkit build was not sent; the admin worker sends it again"
                    );
                }
                Err(error) => return Err(error),
            }
        }
        let id = artifact.to_string();
        let held = toolkits.now().await.ok();
        let stored = held
            .as_ref()
            .and_then(|toolkits| toolkits.get(caller.tenant, &id));
        let toolkit = stored
            .and_then(|stored| crate::resources::toolkit(stored))
            .unwrap_or_else(|| public::Toolkit {
                toolkit_id: artifact.to_string(),
                state: public::ToolkitState::Building,
                digest: None,
                size_bytes: None,
                pushed,
                error: None,
                description: request.description.clone(),
                created_at_ms: u64::try_from(view_op.created_at).unwrap_or(0),
            });
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: public::ToolkitAccepted {
                toolkit,
                operation: self.operation_heard(&view_op)?,
            },
            replayed: !created,
        })
    }

    /// `POST /v1/sandboxes/{id}/exports`: adds the caller's ready toolkit under the sandbox's
    /// export path as `as`, on its owner; answers the export path and every export.
    pub async fn create_export(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::ExportRequest,
        key: &IdempotencyKey,
    ) -> Result<public::SandboxExports> {
        let _ = key;
        agentrun_domain::check_export_name(&request.r#as)
            .map_err(|error| ApiError::refused(PublicCode::InvalidRequest, error.to_string()))?;
        digest_of(DigestRoute::SandboxesExports, &request)?;
        let toolkits = self.create.catalog().toolkits();
        let held = toolkits.with(caller.tenant, &[&request.toolkit]).await?;
        let (stored, digest, size_bytes) = held.usable(caller.tenant, &request.toolkit)?;
        let body = encode(
            "export",
            &internal::NodeExportRequest {
                tenant_id: caller.tenant.to_string(),
                toolkit: request.toolkit.clone(),
                name: request.r#as.clone(),
                digest: digest.to_owned(),
                size_bytes,
                copy: stored.copy.clone(),
            },
        )?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .fixed("exports")
            .query("tenant_id", caller.tenant);
        let (_, answer) = self
            .on_owner::<internal::NodeSandboxExports>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: nodes::VM_WORK,
                },
                Some(body),
            )
            .await?;
        same_shape("exports", &answer.body)
    }
}

pub mod disk_version_index;
pub mod disk_versions;

#[cfg(test)]
#[path = "service.test.rs"]
mod tests;

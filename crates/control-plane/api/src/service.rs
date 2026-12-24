//! The service layer: every native operation on a sandbox, with the caller's authorization already
//! checked. The native routes and the E2B facade run the same operations.
//!
//! A mutation names its operation, derived from the tenant, the sandbox and the idempotency key,
//! and the semantic digest of its request; the owner node journals both before its effect, so a
//! repeat with the same digest replays the first answer and another digest is
//! `idempotency_conflict`. Lifecycle verbs are routed to the owner the resolver finds.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_placement::planner::Children;
use agentrun_domain::{IdempotencyKey, PageLimit};
use agentrun_error::{Condition, PublicCode};
use agentrun_identity::{DigestRoute, NodeId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::seal::SealKeys;
use agentrun_internal_api::validate::Validated;
use agentrun_scheduling::NodeKey;
use arc_swap::ArcSwap;
use base64::Engine as _;
use http::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::answer::same_shape;
use crate::clock::Clock;
use crate::convert;
use crate::create::CreateBoundary;
use crate::error::{ApiError, Result};
use crate::nodes::{self, NodeAnswer, NodeClient, NodeEntry, NodeTable};
use crate::owner::{OwnerResolution, Resolved};
use crate::policy::{PolicyHolder, TenantCaller};
use crate::quota::{Charge, QuotaGate};
use crate::store::{StoreClient, encode};
use crate::targets::{self, Memory, Restore, Room};
use crate::tickets::TicketIssue;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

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

/// An archived restore's lease, in milliseconds.
const RESTORE_LEASE_MS: i64 = 900_000;

/// The settings of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListSettings {
    /// Nodes asked at once.
    pub concurrency: usize,
    /// How long a list waits for a node.
    pub deadline: Duration,
}

/// A list query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListQuery {
    /// The page size.
    pub limit: Option<u32>,
    /// The page's cursor.
    pub cursor: Option<String>,
    /// The states listed; empty lists every state.
    pub states: Vec<public::SandboxState>,
    /// Label filters, each `key=value`.
    pub labels: Vec<(String, String)>,
    /// Fail instead of answering a partial page.
    pub consistent: bool,
}

/// Where a list stands: each node's own cursor (`None` once the node is done) and the archived
/// anchors' position.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListCursor {
    nodes: BTreeMap<String, Option<String>>,
    anchors_after: Option<String>,
    anchors_done: bool,
}

impl ListCursor {
    fn encode(&self) -> String {
        B64.encode(serde_json::to_vec(self).unwrap_or_default())
    }

    fn decode(text: &str) -> Result<Self> {
        B64.decode(text)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::InvalidRequest,
                    "the cursor is not one this API answered",
                )
            })
    }
}

/// What an owner answered: its entry, the record the call's body was built from, and the answer.
type OwnerAnswer<T> = (
    Arc<NodeEntry>,
    Arc<internal::NodeSandboxRecord>,
    NodeAnswer<T>,
);

/// One verb to an owner node.
#[derive(Clone, Debug)]
struct OwnerCall<'a> {
    method: Method,
    path: &'a InternalPath,
    deadline: Duration,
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
    list: ListSettings,
    migration: Option<crate::config::MigrationSettings>,
    toolkit_seal: ArcSwap<SealKeys>,
}

fn digest_of<T: Serialize>(route: DigestRoute, body: &T) -> Result<String> {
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

fn uuid_of(operation: OperationId) -> agentrun_identity::Uuid {
    operation.uuid()
}

fn request_uuid() -> agentrun_identity::Uuid {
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
/// count in `1..=vcpus_max`, a memory change `mem_resize` and at most its maximum (`409` each). A
/// cold boot takes a memory whose distance to the maximum is a multiple of 128 MiB (`400`); a
/// memory restore shrinks memory only of a `grow_and_shrink` boot (`409`) and does not grow one
/// resource while it shrinks the other (`400`).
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
        match mode {
            internal::ResumeMode::ColdBoot => {
                if !(resize.max_mib - target_mem).is_multiple_of(128) {
                    return Err(invalid(
                        "a cold boot's memory is its maximum less a multiple of 128 MiB",
                    ));
                }
            }
            internal::ResumeMode::MemoryRestore => {
                if target_mem < current.mem_mib
                    && resize.mode != internal::MemResizeMode::GrowAndShrink
                {
                    return Err(conflict(
                        "a memory restore shrinks only a grow_and_shrink boot: pause it filesystem_only",
                    ));
                }
            }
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

fn explicit_resume() -> ApiError {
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
/// How long an archived pause stays open: past it nothing says whether its node archived.
const PAUSE_LIFETIME_MS: i64 = 3_600_000;
/// How long a fork stays open: its children's 600 s, then a publication.
const FORK_LIFETIME_MS: i64 = 600_000 + PUBLICATION_LIFETIME_MS;
/// How long a template publication stays open.
const TEMPLATE_PUBLISH_LIFETIME_MS: i64 = PUBLICATION_LIFETIME_MS;
/// How long a startup build stays open: its start's 120 s, then a publication.
const TEMPLATE_PREPARE_LIFETIME_MS: i64 = 120_000 + PUBLICATION_LIFETIME_MS;
/// How long a toolkit build stays open: its own deadline, then a publication.
const TOOLKIT_BUILD_LIFETIME_MS: i64 = TOOLKIT_BUILD_DEADLINE_MS + PUBLICATION_LIFETIME_MS;

/// The deadline of an operation accepted now that may stay open for `lifetime_ms`. Every operation
/// has one: an open operation nobody can finish would hold its place among the open ones for ever.
fn operation_deadline(service: &ApiService, lifetime_ms: i64) -> i64 {
    i64::try_from(service.clock.unix_ms())
        .unwrap_or(i64::MAX)
        .saturating_add(lifetime_ms)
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
        list: ListSettings,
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
            Some(policies) if policies.is_expired() => Err(ApiError::refused_when(
                PublicCode::Internal,
                Condition::RetryableDependency,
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

    async fn owner_node(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
    ) -> Result<(Arc<NodeEntry>, Arc<internal::NodeSandboxRecord>)> {
        match self.owner.resolve(caller.tenant, sandbox).await? {
            Resolved::Node { node, record } => Ok((node, record)),
            Resolved::Archived(_) => Err(explicit_resume()),
        }
    }

    /// Reads a sandbox's record: the owner's, with its data plane, or the archived one.
    pub async fn get(&self, caller: &TenantCaller, sandbox: SandboxId) -> Result<public::Sandbox> {
        match self.owner.resolve(caller.tenant, sandbox).await? {
            Resolved::Node { node, record } => {
                convert::record(&record, Some(&node.data_plane_address))
            }
            Resolved::Archived(anchor) => convert::archived(&anchor),
        }
    }

    /// Sends a verb to the owner node, its body built from the owner's record; a node that says it
    /// does not hold the sandbox makes the resolver read the tag node and the anchor once more,
    /// and the second answer stands.
    async fn on_owner<T: Validated + DeserializeOwned>(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        call: OwnerCall<'_>,
        body: impl Fn(&internal::NodeSandboxRecord) -> Result<Option<Vec<u8>>> + Send + Sync,
    ) -> Result<(Arc<NodeEntry>, NodeAnswer<T>)> {
        self.on_owner_record(caller, sandbox, call, body)
            .await
            .map(|(node, _, answer)| (node, answer))
    }

    /// [`Self::on_owner`], with the owner's record the answering call's body was built from.
    async fn on_owner_record<T: Validated + DeserializeOwned>(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        call: OwnerCall<'_>,
        body: impl Fn(&internal::NodeSandboxRecord) -> Result<Option<Vec<u8>>> + Send + Sync,
    ) -> Result<OwnerAnswer<T>> {
        let (node, record) = self.owner_node(caller, sandbox).await?;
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
                let (node, record) = self.owner_node(caller, sandbox).await?;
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
                |_| Ok(Some(bytes.clone())),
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
            agentrun_domain::check_labels(labels.len())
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
        let (node, answer) = self
            .on_owner::<internal::NodeSandboxRecord>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::PATCH,
                    path: &path,
                    deadline: nodes::FAST,
                },
                |record| {
                    let lifecycle = match &request.lifecycle {
                        Some(asked) => Some(merge_lifecycle(&record.effective_lifecycle, asked)?),
                        None => None,
                    };
                    encode(
                        "patch",
                        &internal::NodeSandboxPatchRequest {
                            mutation: mutation.clone(),
                            labels: request.labels.clone(),
                            effective_lifecycle: lifecycle,
                        },
                    )
                    .map(Some)
                },
            )
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&answer.body, Some(&node.data_plane_address))?,
            replayed: answer.replayed,
        })
    }

    /// Kills a running sandbox or deletes a paused one, and answers the final record. A repeat
    /// answers the final record: the node replays it from its journal, the store from the
    /// tombstone.
    pub async fn kill(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::Sandbox>> {
        let empty = serde_json::Map::new();
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesKill,
            &empty,
            key,
        )?;
        let body = encode(
            "kill",
            &internal::NodeKillRequest {
                mutation,
                run: None,
            },
        )?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("kill");
        let resolved = self.owner.resolve(caller.tenant, sandbox).await;
        let node = match resolved {
            Ok(Resolved::Archived(anchor)) => {
                let reply = self.delete_archived(&anchor, operation).await?;
                if !reply.replayed {
                    self.quota.ended(sandbox, &caller.policy);
                }
                return Ok(reply);
            }
            Ok(Resolved::Node { node, .. }) => node,
            Err(error)
                if error.public_code(agentrun_error::OperationKind::Other) == PublicCode::Gone =>
            {
                // A repeat of a kill: the node that ended the run answers its final record.
                let Some(node) = self.nodes.view().by_tag(&sandbox.tag()).cloned() else {
                    return Err(error);
                };
                node
            }
            Err(error) => return Err(error),
        };
        let answer = self
            .client
            .verb::<internal::NodeSandboxRecord>(
                &node,
                Method::POST,
                &path,
                Some(body),
                nodes::VM_WORK,
            )
            .await?;
        let mut record = answer.body;
        // The final record of a kill: the run ended.
        if record.state == internal::NodeSandboxLifecycle::TerminalLocal {
            record.state = internal::NodeSandboxLifecycle::Killing;
        }
        if let Some(entry) = crate::owner::entry_of(&node, &record) {
            self.owner.forget(&sandbox, entry.version);
        }
        if !answer.replayed {
            self.quota.ended(sandbox, &caller.policy);
        }
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&record, None)?,
            replayed: answer.replayed,
        })
    }

    async fn delete_archived(
        &self,
        anchor: &internal::ArchivedAnchor,
        operation: OperationId,
    ) -> Result<Reply<public::Sandbox>> {
        let command = internal::AnchorCommand::DeleteAnchorCommand(internal::DeleteAnchorCommand {
            command: internal::delete_anchor_command::Command::Delete,
            expect: internal::AnchorExpectation::ArchivedAnchorExpectation(
                internal::ArchivedAnchorExpectation {
                    kind: internal::archived_anchor_expectation::Kind::Archived,
                    artifact_id: anchor.artifact_id.clone(),
                    tenancy: anchor.tenancy.clone(),
                },
            ),
            reason: internal::DeletedReason::Killed,
            operation_id: Some(uuid_of(operation)),
            source: Some(anchor.source.clone()),
            restore_spec: Some(anchor.restore_spec.clone()),
            expires_at: anchor.expires_at,
            node_fence: None,
        });
        let body = encode("anchor command", &command)?;
        let (_, write): (_, internal::AnchorWrite) = self
            .store
            .call(
                Method::PUT,
                &InternalPath::new("/internal/v1/anchors").segment(&anchor.sandbox_id),
                Some(body),
            )
            .await?;
        let mut record = convert::archived(anchor)?;
        record.state = public::SandboxState::Killing;
        Ok(Reply {
            status: StatusCode::OK,
            body: record,
            replayed: write.replaced.is_none(),
        })
    }

    /// Pauses a sandbox: a local pause answers the record, an archived one the operation.
    pub async fn pause(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::PauseRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<Paused>> {
        let policy = &caller.policy;
        if request.archive_after_secs.is_some() {
            if request.retention.is_some() {
                return Err(unsupported("archive_after_secs takes no retention"));
            }
            if policy.archive_target != internal::ArchiveTarget::ObjectStorage {
                return Err(ApiError::refused(
                    PublicCode::LifecycleConflict,
                    "archive_after_secs needs the tenant's archive target object_storage",
                ));
            }
        }
        let hook_timeout_ms = request
            .hook_timeout_ms
            .map(|ms| {
                u32::try_from(ms).map_err(|_| {
                    ApiError::refused(PublicCode::InvalidRequest, "hook_timeout_ms is too large")
                })
            })
            .transpose()?;
        let retention = match request.retention {
            Some(public::PauseRetention::Archived) => internal::PauseRetention::Archived,
            _ => internal::PauseRetention::NodeLocal,
        };
        if retention == internal::PauseRetention::Archived
            && policy.archive_target != internal::ArchiveTarget::ObjectStorage
        {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "an archived pause needs the tenant's archive target object_storage",
            ));
        }
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesPause,
            &request,
            key,
        )?;
        let archive_after_secs = request.archive_after_secs.or((policy.archive_after_secs > 0
            && policy.archive_target == internal::ArchiveTarget::ObjectStorage)
            .then_some(policy.archive_after_secs));
        let node_request = internal::NodePauseRequest {
            mutation: mutation.clone(),
            kind: match request.kind {
                Some(kind) => same_shape("pause kind", &kind)?,
                None => internal::PauseKind::Memory,
            },
            retention,
            reuse: None,
            archive_after_secs,
            archive_target: Some(policy.archive_target),
            memory_compression: request
                .memory_compression
                .map(|c| same_shape("memory compression", &c))
                .transpose()?,
            handoff: None,
            hook_timeout_ms,
            drop_page_cache: request.drop_page_cache,
        };
        let mut store_replayed = false;
        if retention == internal::PauseRetention::Archived {
            let (_, created) = self
                .store
                .create_operation(&internal::OperationCreateRequest {
                    operation_id: uuid_of(operation),
                    tenant_id: caller.tenant.to_string(),
                    idempotency_key: key.as_str().to_owned(),
                    request_digest: mutation.operation_digest.clone(),
                    sandbox_id: Some(sandbox.to_string()),
                    kind: internal::OperationKind::Pause,
                    requested_completion: internal::RequestedCompletion::ArchiveCommitted,
                    coordinator_plan: None,
                    artifact_stage: None,
                    children: Vec::new(),
                    deadline: operation_deadline(self, PAUSE_LIFETIME_MS),
                })
                .await?;
            store_replayed = !created;
        }
        let body = encode("pause", &node_request)?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("pause");
        let deadline = nodes::pause_deadline(request.hook_timeout_ms);
        let (node, reply) = {
            let (node, _) = self.owner_node(caller, sandbox).await?;
            let reply = self
                .client
                .send(&node, Method::POST, &path, Some(body), deadline)
                .await?;
            (node, reply)
        };
        if !reply.status.is_success() {
            return Err(crate::store::refusal_of(node.peer(), &reply));
        }
        let replayed = nodes::replayed(&reply) || store_replayed;
        if reply.status == StatusCode::ACCEPTED {
            let accepted: internal::NodeOperationAccepted =
                crate::store::decode_reply(node.peer(), &reply)?;
            let view = self
                .store
                .operation(accepted.operation_id)
                .await?
                .ok_or_else(|| {
                    ApiError::refused(PublicCode::Internal, "the pause's operation is not stored")
                })?;
            return Ok(Reply {
                status: StatusCode::ACCEPTED,
                body: Paused::Operation(Box::new(convert::operation(&view)?)),
                replayed,
            });
        }
        let record: internal::NodeSandboxRecord = crate::store::decode_reply(node.peer(), &reply)?;
        self.owner.publish(&node, &record);
        // An archived pause answers its operation whichever way the node answered: the archive
        // commits after the node journaled the pause.
        if retention == internal::PauseRetention::Archived {
            let view = self
                .store
                .operation(uuid_of(operation))
                .await?
                .ok_or_else(|| {
                    ApiError::refused(PublicCode::Internal, "the pause's operation is not stored")
                })?;
            return Ok(Reply {
                status: StatusCode::ACCEPTED,
                body: Paused::Operation(Box::new(convert::operation(&view)?)),
                replayed,
            });
        }
        Ok(Reply {
            status: StatusCode::OK,
            body: Paused::Record(Box::new(convert::record(
                &record,
                Some(&node.data_plane_address),
            )?)),
            replayed,
        })
    }

    /// Resumes a paused sandbox on its owner node; a running one answers its record. An archived
    /// sandbox's resume restores it on a placed node, which this cell does not offer yet: it
    /// answers a retryable refusal.
    pub async fn resume(
        &self,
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
        let remote_memory = match &request.remote_memory {
            Some(asked) => same_shape("remote memory", asked)?,
            None => caller.policy.remote_memory.clone(),
        };
        let rootfs = match &request.root {
            Some(asked) => same_shape("root", asked)?,
            None => caller.policy.rootfs.clone(),
        };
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
        if let Resolved::Archived(anchor) = self.owner.resolve(caller.tenant, sandbox).await? {
            return self
                .resume_archived(caller, sandbox, &anchor, &request, &body)
                .await;
        }
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("resume");
        let (node, before, answer) = self
            .on_owner_record::<internal::NodeResumeReady>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline,
                },
                |owner| {
                    let mut body = body.clone();
                    if let Some(vcpus) = request.vcpus {
                        body.limits = Some(self.limits_at(owner, vcpus)?);
                    }
                    encode("resume", &body).map(Some)
                },
            )
            .await?;
        let record = convert::ready_record(&before, &answer.body);
        self.owner.publish(&node, &record);
        let record = self
            .resize_after_resume(caller, sandbox, operation, &request, record)
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&record, Some(&answer.body.data_plane.endpoint))?,
            replayed: answer.replayed,
        })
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
    async fn resize_after_resume(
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
        let (node, answer) = self
            .on_owner::<internal::NodeSandboxRecord>(
                caller,
                sandbox,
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
        let (parent, record) = self.owner_node(caller, sandbox).await?;
        if record.execution_id.is_none() {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the sandbox has no running guest",
            ));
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
        let remote_memory = match &request.remote_memory {
            Some(asked) => same_shape("remote memory", asked)?,
            None => policy.remote_memory.clone(),
        };
        let rootfs = match &request.root {
            Some(asked) => same_shape("root", asked)?,
            None => policy.rootfs.clone(),
        };
        if let Some(spread) = &request.spread
            && !request.publish
            && request.count > spread.max_per_node
            && spread.when_unsatisfiable == public::fork_spread::WhenUnsatisfiable::Reject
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
                rootfs: &rootfs,
                remote_memory: &remote_memory,
                memory: Some(Memory::of_guest(&record.cpu_template, Some(&parent))),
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
            self.create.placer().plan_children(&start, children, &among)
        };
        // A retry of a fork that was accepted replays it, whatever room there is now.
        if request.count > 0
            && laid.iter().all(Vec::is_empty)
            && self.store.operation(uuid_of(operation)).await?.is_none()
        {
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
                replica_period_secs: policy.replica_period_secs,
            })
            .collect();
        let plan_digest = format!(
            "sha256:{:x}",
            <sha2::Sha256 as sha2::Digest>::digest(
                serde_json::to_vec(&children).unwrap_or_default()
            )
        );
        let hook_timeout_ms = request
            .hook_timeout_ms
            .map(|ms| u32::try_from(ms.clamp(100, 600_000)).unwrap_or(600_000));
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
            drop_page_cache: request.drop_page_cache,
        };
        let now = i64::try_from(self.clock.unix_ms()).unwrap_or(i64::MAX);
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
                deadline: operation_deadline(self, FORK_LIFETIME_MS),
            })
            .await;
        // The children of an operation the store holds have the charge, and so may those of one it
        // did not answer about.
        if !matches!(&asked, Ok((_, true)) | Err(ApiError::Unreachable { .. })) {
            self.quota.release(charge);
        }
        let (view, created) = asked?;
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: convert::operation(&view)?,
            replayed: !created,
        })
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
        let record: internal::InternalArtifactRecord = self
            .store
            .find(
                &InternalPath::new("/internal/v1/artifacts")
                    .segment(&request.snapshot_id)
                    .query("reader", caller.tenant),
            )
            .await?
            .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such snapshot"))?;
        if record.kind != internal::ArtifactKind::Snapshot || record.recovery.is_some() {
            return Err(ApiError::refused(PublicCode::NotFound, "no such snapshot"));
        }
        let ready = convert::ready_descriptor(&record).ok_or_else(|| {
            ApiError::refused(PublicCode::SnapshotNotReady, "the snapshot is not ready")
        })?;
        let remote_memory = match &request.remote_memory {
            Some(asked) => same_shape("remote memory", asked)?,
            None => caller.policy.remote_memory.clone(),
        };
        let rootfs = match &request.root {
            Some(asked) => same_shape("root", asked)?,
            None => caller.policy.rootfs.clone(),
        };
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("rollback");
        let (node, before, answer) = self
            .on_owner_record::<internal::NodeResumeReady>(
                caller,
                sandbox,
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
        let record = convert::ready_record(&before, &answer.body);
        self.owner.publish(&node, &record);
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&record, Some(&answer.body.data_plane.endpoint))?,
            replayed: answer.replayed,
        })
    }

    /// An archived resume: the anchor's resume is written before any node restores. The targets
    /// are the planner's, with room for the start, a memory restore's for the larger of its
    /// paused size and the size it is resized to. Each attempt
    /// writes `Resume` on the anchor at the archived tenancy plus one, under an attempt operation
    /// derived from the request's and the tenancy, then sends the restore. On ready the anchor is
    /// confirmed (best effort; the admin worker settles a pending one); a target that refuses
    /// before any effect is reverted and the next one tried at a higher tenancy; a target whose
    /// outcome is unknown leaves the anchor pending, which the settler resolves, and the caller
    /// is answered `503 restoring`.
    async fn resume_archived(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        anchor: &internal::ArchivedAnchor,
        request: &public::ResumeRequest,
        resume: &internal::NodeResumeRequest,
    ) -> Result<Reply<public::Sandbox>> {
        // The size applies to the archived start: a cold boot boots at it, with the limits its
        // class gives its vCPUs; a memory restore restores at the paused size and is resized
        // after.
        let mut restore_spec = anchor.restore_spec.clone();
        let sized = check_archived_size(
            &restore_spec,
            anchor.resume_mode,
            request.vcpus,
            request.mem_mib,
        )?;
        if sized && anchor.resume_mode == internal::ResumeMode::ColdBoot {
            if let Some(vcpus) = request.vcpus {
                restore_spec.limits = self.create.resized_limits(
                    &restore_spec.class,
                    &restore_spec.limits,
                    restore_spec.resources.vcpus,
                    vcpus,
                )?;
                restore_spec.resources.vcpus = vcpus;
            }
            if let Some(mem_mib) = request.mem_mib {
                restore_spec.resources.mem_mib = mem_mib;
            }
        }
        // A restore that replaces the application waits for its readiness too.
        let deadline = if request.restart_application == Some(true) {
            nodes::RESUME_RESTARTING
        } else {
            nodes::VM_WORK
        };
        let artifact: internal::InternalArtifactRecord = self
            .store
            .find(
                &InternalPath::new("/internal/v1/artifacts")
                    .segment(&anchor.artifact_id)
                    .query("reader", caller.tenant),
            )
            .await?
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::ArtifactUnavailable,
                    "the sandbox's archive is not held by the cell",
                )
            })?;
        if artifact.manifest_digest.as_deref() != Some(anchor.manifest_digest.as_str()) {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the archive's checkpoint is not the one the anchor names",
            ));
        }
        let ready = convert::ready_descriptor(&artifact).ok_or_else(|| {
            ApiError::refused(
                PublicCode::ArtifactUnavailable,
                "the sandbox's archive is not ready",
            )
        })?;
        let request_operation = OperationId::from_uuid(resume.operation_id);
        let mut tenancy: u64 = anchor.tenancy.parse().map_err(|_| {
            ApiError::refused(PublicCode::Internal, "the anchor's tenancy is not a number")
        })?;
        let view = self.nodes.view();
        let reverted: Vec<agentrun_identity::Uuid> = anchor
            .reverted_owner
            .iter()
            .map(|reverted| reverted.instance_uid)
            .collect();
        let (vcpus, mem_mib) = archived_room(
            &anchor.restore_spec.resources,
            anchor.resume_mode,
            request.vcpus,
            request.mem_mib,
        );
        let virt = crate::policy::virt_of(&caller.policy);
        let mut start = Restore {
            operation: request_operation,
            room: Room {
                vcpus,
                mem_mib,
                disk_mib: anchor.restore_spec.resources.disk_mib,
            },
            virt,
            template_ref: &anchor.restore_spec.template_ref,
            mounts: anchor.restore_spec.mounts.as_deref().unwrap_or_default(),
            rootfs: &resume.rootfs,
            remote_memory: &resume.remote_memory,
            // A start from the disk alone takes a node of any class.
            memory: (anchor.resume_mode == internal::ResumeMode::MemoryRestore)
                .then(|| Memory::of_checkpoint(&anchor.restore_spec.cpu_template, &artifact)),
        }
        .start()?;
        if let Ok(source) = NodeId::parse(&anchor.source.node_id) {
            start = start.from_node(source);
        }
        let placer = self.create.placer().as_ref();
        let targets = targets::targets(placer, &view, &start, |node| {
            !reverted.contains(&node.instance)
        });
        if targets.is_empty() {
            return Err(targets::no_target(&placer.node_facts(), virt));
        }
        let mut expect_artifact = anchor.artifact_id.clone();
        let mut last = None;
        for target in targets {
            let expect_tenancy = tenancy;
            tenancy = tenancy.saturating_add(1);
            let attempt = OperationId::resume_attempt(request_operation, tenancy);
            let target_key = internal::NodeInstanceKey {
                node_id: target.node_id.to_string(),
                instance_uid: target.instance,
            };
            let now = i64::try_from(self.clock.unix_ms()).unwrap_or(i64::MAX);
            let lease_until = now.saturating_add(RESTORE_LEASE_MS);
            let command =
                internal::AnchorCommand::ResumeAnchorCommand(internal::ResumeAnchorCommand {
                    command: internal::resume_anchor_command::Command::Resume,
                    expect_artifact_id: expect_artifact.clone(),
                    expect_tenancy: expect_tenancy.to_string(),
                    target: target_key.clone(),
                    operation_id: uuid_of(attempt),
                    lease_until,
                    replica_of: None,
                });
            self.anchor_write(sandbox, &command).await?;
            let node = targets::key_of(&target);
            placer.start_sent(&start, &node);
            let restore = internal::NodeRestoreRequest {
                restart_application: request.restart_application,
                request_id: request_uuid(),
                operation_id: uuid_of(attempt),
                operation_digest: resume.operation_digest.clone(),
                tenant_id: caller.tenant.to_string(),
                tenancy: tenancy.to_string(),
                instance_uid: target.instance,
                execution_id: agentrun_identity::ExecutionId::resume_execution(attempt).uuid(),
                resume_mode: anchor.resume_mode,
                source: internal::AuthorizedArtifactDescriptor {
                    kind: internal::AuthorizedArtifactKind::Ready,
                    sealed: None,
                    committed: None,
                    ready: Some(ready.clone()),
                    held: None,
                },
                restore_spec: restore_spec.clone(),
                remote_memory: resume.remote_memory.clone(),
                rootfs: resume.rootfs.clone(),
                lease_expires_at: lease_until,
                expires_at: anchor.expires_at,
                archive_after_secs: None,
                network_authority: resume.network_authority.clone(),
                archive_target: caller.policy.archive_target,
                replica_period_secs: None,
                diagnostics: None,
                expiry: None,
                activation: None,
            };
            let path = InternalPath::new("/internal/v1/sandboxes")
                .segment(sandbox)
                .verb("restore");
            let answered = self
                .client
                .verb::<internal::NodeResumeReady>(
                    &target,
                    Method::POST,
                    &path,
                    Some(encode("restore", &restore)?),
                    deadline,
                )
                .await;
            placer.start_answered(&start, &node, targets::said(&answered));
            match answered {
                Ok(ready) => {
                    let confirm = internal::AnchorCommand::ConfirmAnchorCommand(
                        internal::ConfirmAnchorCommand {
                            command: internal::confirm_anchor_command::Command::Confirm,
                            owner: target_key,
                            tenancy: tenancy.to_string(),
                            operation_id: uuid_of(attempt),
                        },
                    );
                    if let Err(error) = self.anchor_write(sandbox, &confirm).await {
                        tracing::warn!(%sandbox, error = %error, "an archived resume's confirm was not written; the settler confirms it");
                    }
                    let record = match self.owner.resolve(caller.tenant, sandbox).await? {
                        Resolved::Node { record, .. } => record,
                        Resolved::Archived(_) => {
                            return Err(ApiError::refused(
                                PublicCode::Restoring,
                                "the sandbox is restoring",
                            ));
                        }
                    };
                    let record = self
                        .resize_after_resume(
                            caller,
                            sandbox,
                            request_operation,
                            request,
                            std::sync::Arc::unwrap_or_clone(record),
                        )
                        .await?;
                    return Ok(Reply {
                        status: StatusCode::OK,
                        body: convert::record(&record, Some(&ready.body.data_plane.endpoint))?,
                        replayed: ready.replayed,
                    });
                }
                Err(error)
                    if error.peer_code().is_some_and(|code| {
                        !matches!(
                            code,
                            internal::InternalErrorCode::OperationOutcomeAmbiguous
                                | internal::InternalErrorCode::CreateOutcomeAmbiguous
                                | internal::InternalErrorCode::Internal
                        )
                    }) =>
                {
                    let revert = internal::AnchorCommand::RevertAnchorCommand(
                        internal::RevertAnchorCommand {
                            command: internal::revert_anchor_command::Command::Revert,
                            owner: target_key,
                            tenancy: tenancy.to_string(),
                            operation_id: uuid_of(attempt),
                        },
                    );
                    let reverted = self.anchor_write(sandbox, &revert).await?;
                    if let internal::SandboxAnchor::ArchivedAnchor(archived) = &reverted.anchor {
                        expect_artifact.clone_from(&archived.artifact_id);
                        tenancy = archived.tenancy.parse().unwrap_or(tenancy);
                    }
                    last = Some(error);
                }
                Err(_) => {
                    return Err(ApiError::refused(
                        PublicCode::Restoring,
                        "the sandbox is restoring; ask again",
                    ));
                }
            }
        }
        Err(last.unwrap_or_else(|| {
            ApiError::refused(
                PublicCode::CapacityUnavailable,
                "no node restored the sandbox",
            )
        }))
    }

    /// Writes one anchor command; answers what it did.
    async fn anchor_write(
        &self,
        sandbox: SandboxId,
        command: &internal::AnchorCommand,
    ) -> Result<internal::AnchorWrite> {
        let body = encode("anchor command", command)?;
        let mut tries = 0;
        loop {
            match self
                .store
                .call::<internal::AnchorWrite>(
                    Method::PUT,
                    &InternalPath::new("/internal/v1/anchors").segment(sandbox),
                    Some(body.clone()),
                )
                .await
            {
                Ok((_, write)) => return Ok(write),
                Err(error) if error.is_unreachable() && tries < 2 => tries += 1,
                Err(error) => return Err(error),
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
        let (node, answer) = self
            .on_owner::<internal::NodeSandboxRecord>(
                caller,
                sandbox,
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
        let (_, answer) = self
            .on_owner::<T>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::GET,
                    path: &path,
                    deadline: nodes::FAST,
                },
                |_| Ok(None),
            )
            .await?;
        same_shape("document", &answer.body)
    }

    /// Reads the samples a sandbox's node stored of it, which outlive the run on that node. The
    /// node asked is the one that runs it; for a sandbox that ended or is archived, the one its
    /// anchor last named, else the one its ID was minted for (a kill of a sandbox that never
    /// moved writes no anchor). A node that holds nothing of it answers `404`.
    pub async fn read_diagnostics<P: DeserializeOwned>(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        query: &[(&'static str, u64)],
    ) -> Result<P> {
        let owned = self
            .read_document::<internal::SandboxDiagnostics, P>(caller, sandbox, "diagnostics", query)
            .await;
        let ended = match owned {
            // The resolver proved the sandbox this tenant's before it answered either.
            Err(error)
                if matches!(
                    error.public_code(agentrun_error::OperationKind::Other),
                    PublicCode::Gone | PublicCode::ExplicitResumeRequired
                ) =>
            {
                error
            }
            answered => return answered,
        };
        let Some(node) = self.last_node(sandbox).await? else {
            return Err(ended);
        };
        let path = document_path(caller, sandbox, "diagnostics", query);
        let answer = self
            .client
            .verb::<internal::SandboxDiagnostics>(&node, Method::GET, &path, None, nodes::FAST)
            .await?;
        same_shape("document", &answer.body)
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
        let (_, answer) = self
            .on_owner::<internal::EnvironmentStatus>(
                caller,
                sandbox,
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
        let (_, answer) = self
            .on_owner::<internal::NetworkBindingStatus>(
                caller,
                sandbox,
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
        let (_, answer) = self
            .on_owner::<internal::ApplicationStatus>(
                caller,
                sandbox,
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
        let (_, answer) = self
            .on_owner::<internal::SandboxSentryDumps>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: nodes::GUEST_READ,
                },
                |_| Ok(Some(body.clone())),
            )
            .await?;
        same_shape("sentry dumps", &answer.body)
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

    /// Reads a cluster operation of the caller's.
    pub async fn operation(
        &self,
        caller: TenantId,
        operation: agentrun_identity::Uuid,
    ) -> Result<public::Operation> {
        let view = self.store.operation(operation).await?;
        match view {
            Some(view) if view.tenant_id == caller.as_str() => convert::operation(&view),
            _ => Err(ApiError::refused(PublicCode::NotFound, "no such operation")),
        }
    }

    /// Lists the caller's sandboxes on every node, and its archived ones.
    pub async fn list(
        &self,
        caller: &TenantCaller,
        query: ListQuery,
    ) -> Result<public::SandboxList> {
        let limit = PageLimit::or_default(query.limit)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?
            .get() as usize;
        agentrun_domain::check_label_filters(query.labels.len())
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
        let mut cursor = match &query.cursor {
            Some(text) => ListCursor::decode(text)?,
            None => ListCursor::default(),
        };
        let view = self.nodes.view();
        let mut pending: Vec<(Arc<NodeEntry>, Option<String>)> = Vec::new();
        let mut ids: Vec<&Arc<NodeEntry>> = view.nodes().collect();
        ids.sort_by(|a, b| a.node_id.as_str().cmp(b.node_id.as_str()));
        for node in ids {
            match cursor.nodes.get(node.node_id.as_str()) {
                Some(None) => {}
                Some(Some(at)) => pending.push((Arc::clone(node), Some(at.clone()))),
                // A node the list has not asked yet (one that joined after it began included)
                // is listed from its start.
                None => pending.push((Arc::clone(node), None)),
            }
        }
        let asked: Vec<_> = pending.into_iter().take(limit.max(1)).collect();
        let per_node = (limit / asked.len().max(1)).max(1);
        let states: Vec<internal::NodeSandboxLifecycle> = query
            .states
            .iter()
            .flat_map(|s| convert::node_states(*s).iter().copied())
            .collect();
        let labels: Option<std::collections::HashMap<String, String>> =
            (!query.labels.is_empty()).then(|| query.labels.iter().cloned().collect());
        let semaphore = Arc::new(tokio::sync::Semaphore::new(self.list.concurrency.max(1)));
        let mut calls = tokio::task::JoinSet::new();
        for (node, at) in asked {
            let request = internal::NodeSandboxQueryRequest {
                tenant_id: caller.tenant.to_string(),
                cursor: at,
                limit: per_node as u32,
                labels: labels.clone(),
                states: (!states.is_empty()).then(|| states.clone()),
            };
            let client = Arc::clone(&self.client);
            let semaphore = Arc::clone(&semaphore);
            let deadline = self.list.deadline;
            calls.spawn(async move {
                let _permit = semaphore.acquire_owned().await;
                let body = encode("query", &request);
                let answer = match body {
                    Ok(body) => client
                        .verb::<internal::NodeSandboxQueryResponse>(
                            &node,
                            Method::POST,
                            &InternalPath::new("/internal/v1/sandboxes/query"),
                            Some(body),
                            deadline,
                        )
                        .await
                        .map(|a| a.body),
                    Err(e) => Err(e),
                };
                (node, answer)
            });
        }
        let mut sandboxes = Vec::new();
        // What runs at a node this replica may not call is missing from the page as well.
        let mut unreached: Vec<String> = view.unadmitted().map(ToString::to_string).collect();
        while let Some(joined) = calls.join_next().await {
            let Ok((node, answer)) = joined else { continue };
            match answer {
                Ok(page) => {
                    for record in &page.sandboxes {
                        if record.tenant_id != caller.tenant.as_str() {
                            continue;
                        }
                        if let Ok(sandbox) = convert::record(record, None) {
                            sandboxes.push(sandbox);
                        }
                    }
                    cursor
                        .nodes
                        .insert(node.node_id.to_string(), page.next_cursor);
                }
                Err(error) => {
                    tracing::info!(node = %node.node_id, error = %error, "a list did not reach a node");
                    unreached.push(node.node_id.to_string());
                    // The page names it unreached and the list goes on without it, so a node
                    // that stays down never keeps a list from ending.
                    cursor.nodes.insert(node.node_id.to_string(), None);
                }
            }
        }
        let wants_paused =
            query.states.is_empty() || query.states.contains(&public::SandboxState::Paused);
        let mut anchors_unread = false;
        if wants_paused && !cursor.anchors_done {
            let mut path = InternalPath::new("/internal/v1/anchors/archived")
                .query("tenant_id", caller.tenant)
                .query("limit", per_node.min(1_024));
            if let Some(after) = &cursor.anchors_after {
                path = path.query("after", after);
            }
            match self
                .store
                .call::<internal::SandboxAnchorSnapshot>(Method::GET, &path, None)
                .await
            {
                Ok((_, page)) => {
                    let count = page.anchors.len();
                    for anchor in page.anchors {
                        if let internal::SandboxAnchor::ArchivedAnchor(archived) = anchor {
                            cursor.anchors_after = Some(archived.sandbox_id.clone());
                            let labels_match = query
                                .labels
                                .iter()
                                .all(|(k, v)| archived.restore_spec.labels.get(k) == Some(v));
                            if labels_match && let Ok(record) = convert::archived(&archived) {
                                sandboxes.push(record);
                            }
                        }
                    }
                    if count < per_node.min(1_024) {
                        cursor.anchors_done = true;
                    }
                }
                Err(error) => {
                    tracing::info!(error = %error, "a list did not read the archived anchors");
                    anchors_unread = true;
                }
            }
        } else if !wants_paused {
            cursor.anchors_done = true;
        }
        if query.consistent && (!unreached.is_empty() || anchors_unread) {
            return Err(ApiError::refused(
                PublicCode::OwnerUnavailable,
                "a consistent list could not reach every node or read the archived sandboxes",
            ));
        }
        sandboxes.sort_by(|a, b| a.sandbox_id.cmp(&b.sandbox_id));
        let done = cursor.anchors_done
            && view
                .nodes()
                .all(|node| matches!(cursor.nodes.get(node.node_id.as_str()), Some(None)));
        unreached.sort();
        Ok(public::SandboxList {
            sandboxes,
            next_cursor: (!done).then(|| cursor.encode()),
            unreached_nodes: unreached,
            anchors_unread,
        })
    }

    /// Reads a node's answer for the data plane: the owner's address of a sandbox.
    pub async fn data_plane_owner(&self, sandbox: SandboxId) -> Result<internal::DataPlaneOwner> {
        match self.owner.resolve(sandbox.tenant(), sandbox).await? {
            Resolved::Node { node, .. } => Ok(internal::DataPlaneOwner {
                sandbox_id: sandbox.to_string(),
                data_plane_address: node.data_plane_address.clone(),
            }),
            Resolved::Archived(_) => Err(explicit_resume()),
        }
    }
}

/// A lifecycle patch merged over the lifecycle in force.
pub fn merge_lifecycle(
    current: &internal::LifecyclePolicy,
    asked: &public::LifecycleRequest,
) -> Result<internal::LifecyclePolicy> {
    if let Some(ttl) = asked.ttl_secs {
        agentrun_domain::TtlSecs::new(ttl)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
    }
    Ok(internal::LifecyclePolicy {
        ttl_secs: asked.ttl_secs.or(current.ttl_secs),
        on_expiry: match asked.on_expiry {
            Some(action) => Some(same_shape("expiry", &action)?),
            None => current.on_expiry,
        },
        auto_resume: asked.auto_resume.or(current.auto_resume),
        expiry_pause_kind: match asked.expiry_pause_kind {
            Some(kind) => Some(same_shape("pause kind", &kind)?),
            None => current.expiry_pause_kind,
        },
        idle_timeout_secs: asked.idle_timeout_secs.or(current.idle_timeout_secs),
    })
}

/// The most names of an owner a publication reads to find the version its sandbox booted.
const SOURCE_SEARCH_NAMES: usize = 1_024;

impl ApiService {
    /// The registered version whose artifact is `artifact`, as `caller` may read it: first among
    /// the versions of `hint` (the name the publication registers, where its sandbox booted an
    /// earlier version of it), then among every name of the version's owner.
    async fn source_version(
        &self,
        caller: &TenantCaller,
        artifact: &str,
        hint: &str,
    ) -> Result<internal::StoreTemplateRecord> {
        let missing = || {
            ApiError::refused(
                PublicCode::UnsupportedCombination,
                "the sandbox booted no registered template the caller may read",
            )
        };
        let owner = agentrun_identity::ArtifactId::parse(artifact)
            .map_err(|_| missing())?
            .tenant();
        let versions_of = async |name: &str| -> Result<Option<internal::StoreTemplateRecord>> {
            let mut after: Option<String> = None;
            loop {
                let mut path = InternalPath::new("/internal/v1/templates")
                    .segment(owner)
                    .segment(name)
                    .fixed("versions")
                    .query("reader", caller.tenant)
                    .query("limit", 256);
                if let Some(after) = &after {
                    path = path.query("after", after);
                }
                let Some(page) = self
                    .store
                    .find::<internal::StoreTemplatePage>(&path)
                    .await?
                else {
                    return Ok(None);
                };
                if let Some(found) = page
                    .templates
                    .into_iter()
                    .find(|v| v.artifact_id == artifact)
                {
                    return Ok(Some(found));
                }
                match page.next {
                    Some(next) => after = Some(next),
                    None => return Ok(None),
                }
            }
        };
        if owner == caller.tenant
            && let Some(found) = versions_of(hint).await?
        {
            return Ok(found);
        }
        let mut after: Option<String> = None;
        let mut read = 0usize;
        loop {
            let mut path = InternalPath::new("/internal/v1/templates")
                .query("owner", owner)
                .query("limit", 256);
            if let Some(after) = &after {
                path = path.query("after", after);
            }
            let Some(page) = self
                .store
                .find::<internal::StoreTemplatePage>(&path)
                .await?
            else {
                return Err(missing());
            };
            for name in &page.templates {
                read += 1;
                if let Some(found) = versions_of(&name.name).await? {
                    return Ok(found);
                }
            }
            match page.next {
                Some(next) if read < SOURCE_SEARCH_NAMES => after = Some(next),
                _ => return Err(missing()),
            }
        }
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
        let (node, record) = self.owner_node(caller, sandbox).await?;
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
        let source = self
            .source_version(caller, &record.template_ref, &request.name)
            .await?;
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
            Some(start) => Some(same_shape("start", start)?),
            None => source.start.clone(),
        };
        let object_compression = match request.object_compression {
            Some(c) => same_shape("object compression", &c)?,
            None => internal::ObjectCompression::Lz4,
        };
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
            }),
            drop_page_cache: request.drop_page_cache,
        };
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
                network: internal::GuestNetworkShape {
                    egress_mode: record.effective_network.egress_mode,
                    adapter_profile_version: record.effective_network.adapter_profile_version,
                },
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
                deadline: operation_deadline(self, TEMPLATE_PUBLISH_LIFETIME_MS),
            })
            .await?;
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: convert::operation(&view)?,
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
                deadline: operation_deadline(self, TEMPLATE_PREPARE_LIFETIME_MS),
            })
            .await?;
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: convert::operation(&view)?,
            replayed: !created,
        })
    }
}

/// The largest toolkit image a build may make.
pub const TOOLKIT_IMAGE_MAX_BYTES: u64 = 20 << 20;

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

/// The host of a source URL (`scheme://[user@]host[:port]/...`), lowercase.
pub fn source_host(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match host_port.strip_prefix('[') {
        Some(v6) => v6.split_once(']')?.0,
        None => host_port.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

impl ApiService {
    /// `POST /v1/toolkits`: takes the source's key out of the request first, checks the
    /// source's hosts against the cell's allow list, records the build operation with the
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
        let catalog = crate::resources::toolkit_catalog(&self.store).await?;
        for (what, url) in std::iter::once(("url", Some(&secret.url)))
            .chain(std::iter::once(("endpoint", secret.endpoint.as_ref())))
        {
            let Some(url) = url else { continue };
            let host = source_host(url)
                .ok_or_else(|| invalid(format!("the source's {what} names no host")))?;
            if !catalog.hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
                return Err(invalid(format!(
                    "the source's host {host} is not on the cell's allow list"
                )));
            }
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
            .max_by_key(|n| (n.memory_bytes, std::cmp::Reverse(n.node_id.to_string())))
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
            max_image_bytes: TOOLKIT_IMAGE_MAX_BYTES,
            deadline_ms: u64::try_from(now.saturating_add(TOOLKIT_BUILD_DEADLINE_MS)).unwrap_or(0),
            allowed_hosts: catalog.hosts.clone(),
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
        let stored = crate::resources::toolkit_catalog(&self.store)
            .await
            .ok()
            .and_then(|c| {
                c.toolkits
                    .into_iter()
                    .find(|t| t.id == artifact.to_string())
            });
        let toolkit = stored
            .as_ref()
            .and_then(crate::resources::toolkit)
            .unwrap_or_else(|| public::Toolkit {
                toolkit_id: artifact.to_string(),
                state: public::ToolkitState::Building,
                digest: None,
                size_bytes: None,
                pushed,
                description: request.description.clone(),
                created_at_ms: u64::try_from(view_op.created_at).unwrap_or(0),
            });
        Ok(Reply {
            status: StatusCode::ACCEPTED,
            body: public::ToolkitAccepted {
                toolkit,
                operation: convert::operation(&view_op)?,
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
        digest_of(DigestRoute::SandboxesExports, &request)?;
        let catalog = crate::resources::toolkit_catalog(&self.store).await?;
        let (stored, digest, size_bytes) =
            crate::resources::usable_toolkit(&catalog, caller.tenant, &request.toolkit)?;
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
                |_| Ok(Some(body.clone())),
            )
            .await?;
        same_shape("exports", &answer.body)
    }
}

#[cfg(test)]
#[path = "service.test.rs"]
mod tests;

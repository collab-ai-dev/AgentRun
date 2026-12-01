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
use agentrun_domain::{IdempotencyKey, PageLimit};
use agentrun_error::{Condition, PublicCode};
use agentrun_identity::{DigestRoute, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::validate::Validated;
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
use crate::policy::TenantCaller;
use crate::store::{StoreClient, encode};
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
    path: &'a str,
    deadline: Duration,
}

/// Every native operation.
#[derive(Debug)]
pub struct ApiService {
    owner: Arc<OwnerResolution>,
    nodes: Arc<NodeTable>,
    client: Arc<NodeClient>,
    store: Arc<StoreClient>,
    create: Arc<CreateBoundary>,
    tickets: Arc<TicketIssue>,
    clock: Arc<dyn Clock>,
    list: ListSettings,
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

fn explicit_resume() -> ApiError {
    ApiError::refused(
        PublicCode::ExplicitResumeRequired,
        "the sandbox is archived; resume it first",
    )
}

fn unsupported(message: &str) -> ApiError {
    ApiError::refused(PublicCode::UnsupportedCombination, message)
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
            tickets,
            clock,
            list,
        }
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
        verb: &str,
        body: &B,
        deadline: Duration,
    ) -> Result<Reply<public::Sandbox>> {
        let bytes = encode("node request", body)?;
        let path = format!("/internal/v1/sandboxes/{sandbox}:{verb}");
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
        let path = format!("/internal/v1/sandboxes/{sandbox}");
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
        let path = format!("/internal/v1/sandboxes/{sandbox}:kill");
        let resolved = self.owner.resolve(caller.tenant, sandbox).await;
        let node = match resolved {
            Ok(Resolved::Archived(anchor)) => {
                return self.delete_archived(&anchor, operation).await;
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
                &format!("/internal/v1/anchors/{}", anchor.sandbox_id),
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
                    deadline: None,
                })
                .await?;
            store_replayed = !created;
        }
        let body = encode("pause", &node_request)?;
        let path = format!("/internal/v1/sandboxes/{sandbox}:pause");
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
        let (_, mutation) = mutation(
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
            network_authority: internal::NodeNetworkAuthority {
                mandatory_epoch: 0,
                ceiling: None,
            },
            vcpus: request.vcpus,
            mem_mib: request.mem_mib,
            limits: None,
        };
        let deadline = if request.restart_application == Some(true) {
            nodes::RESUME_RESTARTING
        } else {
            nodes::VM_WORK
        };
        if let Resolved::Archived(_) = self.owner.resolve(caller.tenant, sandbox).await? {
            return Err(ApiError::refused_when(
                PublicCode::Internal,
                Condition::RetryableDependency,
                "an archived resume is not offered by this cell",
            ));
        }
        let bytes = encode("resume", &body)?;
        let path = format!("/internal/v1/sandboxes/{sandbox}:resume");
        let (node, before, answer) = self
            .on_owner_record::<internal::NodeResumeReady>(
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
        let record = convert::ready_record(&before, &answer.body);
        self.owner.publish(&node, &record);
        Ok(Reply {
            status: StatusCode::OK,
            body: convert::record(&record, Some(&answer.body.data_plane.endpoint))?,
            replayed: answer.replayed,
        })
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
        let path = format!("/internal/v1/sandboxes/{sandbox}:resize");
        let (node, answer) = self
            .on_owner::<internal::NodeSandboxRecord>(
                caller,
                sandbox,
                OwnerCall {
                    method: Method::POST,
                    path: &path,
                    deadline: nodes::VM_WORK,
                },
                |record| {
                    let body = internal::NodeResizeRequest {
                        mutation: mutation.clone(),
                        budget_ms: u64::try_from(nodes::VM_WORK.as_millis()).unwrap_or(u64::MAX),
                        vcpus: request.vcpus,
                        mem_mib: request.mem_mib,
                        limits: record.limits.clone(),
                    };
                    encode("resize", &body).map(Some)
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
        document: &str,
        query: &str,
    ) -> Result<P> {
        let path = format!(
            "/internal/v1/sandboxes/{sandbox}/{document}?tenant_id={}{query}",
            caller.tenant
        );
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
        let path = format!("/internal/v1/sandboxes/{sandbox}/environment");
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
        let path = format!("/internal/v1/sandboxes/{sandbox}/application/restart");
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
        let path = format!(
            "/internal/v1/sandboxes/{sandbox}/diagnostics/sentry-dumps?tenant_id={}",
            caller.tenant
        );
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
        self.tickets.connect(caller.tenant, sandbox)
    }

    /// Issues an ingress ticket for one port: reads no owner.
    pub fn ingress(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: &public::IngressTicketRequest,
    ) -> Result<public::IngressTicket> {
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
                            "/internal/v1/sandboxes/query",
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
        let mut unreached = Vec::new();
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
            let mut path = format!(
                "/internal/v1/anchors/archived?tenant_id={}&limit={}",
                caller.tenant,
                per_node.min(1_024)
            );
            if let Some(after) = &cursor.anchors_after {
                path.push_str(&format!("&after={after}"));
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

#[cfg(test)]
#[path = "service.test.rs"]
mod tests;

//! Migrations, handoffs and replica restores as an API server runs them.
//!
//! - **A migration** (`POST /internal/v1/migrations`, the migrator's): the owner is resolved,
//!   a target placed (never the source; an explicit target where the request names one), and a
//!   `migrate` operation that records both nodes is written under the operation the key derives;
//!   the answer is `202` and a task asks the target to hold the guest's room, then sends the
//!   source the pause that carries the handoff plan. A refusal or no answer of the hold fails the
//!   migration `no_target` and no pause is sent; a refused pause gives the hold back and fails it
//!   with the pause's reason, and a source that restarts is sent its pause again for 30 s. The
//!   source commits the handoff itself.
//! - **The commit** (`archives:handoff`, the source's): before the store is asked, the target
//!   holds the closure; a target that refuses for good, or still fails once the stop has lasted
//!   5 s, answers the commit `refused` without asking the store. A commit the store applied is
//!   advanced at once.
//! - **A round** (`archives:handoff-round`, the source's): the caller must be the plan's source
//!   and the migration not ended; the target is asked to fetch the round from the source as its
//!   peer (`artifacts/{id}:prefetch`), within 20 s and the round's deadline, and its answer is the
//!   round's.
//! - **Advance** (any replica, the admin worker, the migrator): the recovery's current attempt
//!   is asked its status; a target with no record of it is sent the restore (the deadline
//!   inherited, activated as the handoff's mode); a run it proves is confirmed; a refusal or a
//!   failure reverts the attempt and the next candidate gets the same plan, the source's own
//!   last. The source's own attempt refused retryably as `artifact_unavailable` is asked again
//!   until its lease ends. Spent attempts or window leave the checkpoint archived (`exhaust`).
//! - **A replica restore** (`:recover`): an archived resume whose source is the replica,
//!   admitted by the store only while the owner's incarnation is withdrawn; a refused target is
//!   reverted, and the next target restores the replica as the archive it then is.

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::planner::{Start, TARGETS};
use agentrun_error::PublicCode;
use agentrun_identity::{ExecutionId, OperationId, SandboxId, SemanticDigest, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use axum::http::Method;

use crate::config::MigrationSettings;
use crate::convert;
use crate::error::{ApiError, Result};
use crate::nodes::{self, NodeEntry};
use crate::owner::Resolved;
use crate::policy::TenantCaller;
use crate::service::ApiService;
use crate::store::encode;
use crate::targets::{self, Memory, Restore, Room};

/// How long a target may fail to hold a closure before the commit is refused.
pub const HOLD_RETRY_WINDOW: Duration = Duration::from_secs(5);

/// The wait before a target that did not hold a handoff's closure is asked again.
const HOLD_RETRY_EVERY: Duration = Duration::from_millis(250);

/// The bound of one call to a node of a migration.
const NODE_CALL: Duration = Duration::from_secs(20);

/// How long a source that began nothing of its handoff may take to come back: a restart of its
/// control process takes seconds.
const SOURCE_RETURNS: Duration = Duration::from_secs(30);

/// The wait before a source that began nothing is sent its handoff again.
const SOURCE_RETRY_EVERY: Duration = Duration::from_millis(500);

/// The longest a round's fetch on the target runs.
pub const ROUND_FETCH: Duration = Duration::from_secs(20);

fn now_ms(service: &ApiService) -> i64 {
    i64::try_from(service.clock().unix_ms()).unwrap_or(i64::MAX)
}

fn key_of(node: &NodeEntry) -> internal::NodeInstanceKey {
    internal::NodeInstanceKey {
        node_id: node.node_id.to_string(),
        instance_uid: node.instance,
    }
}

fn no_settings() -> ApiError {
    ApiError::refused(
        PublicCode::UnsupportedCombination,
        "the cell states no migration settings",
    )
}

fn conflict(message: impl Into<String>) -> ApiError {
    ApiError::refused(PublicCode::LifecycleConflict, message)
}

/// The view of a migration's operation.
pub fn view_of(view: &internal::InternalOperationView) -> internal::MigrationView {
    let plan = view.coordinator_plan.as_ref();
    let result = view.result.as_ref();
    let text = |key: &str| {
        result
            .and_then(|r| r.get(key))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    let outcome = result
        .and_then(|r| r.get("outcome"))
        .and_then(|value| serde_json::from_value::<internal::HandoffOutcome>(value.clone()).ok());
    let reason = text("reason")
        .and_then(|r| serde_json::from_value::<internal::MigrationReason>(r.into()).ok());
    let error = match (view.status, reason) {
        (internal::OperationStatus::Failed, Some(reason)) => Some(internal::MigrationError {
            code: internal::migration_error::Code::MigrationFailed,
            reason,
            message: text("message").unwrap_or_default(),
            retryable: !matches!(
                reason,
                internal::MigrationReason::Unmovable
                    | internal::MigrationReason::SandboxEnded
                    | internal::MigrationReason::Aborted
                    | internal::MigrationReason::Deadline
            ),
        }),
        (internal::OperationStatus::Failed, None) => Some(internal::MigrationError {
            code: internal::migration_error::Code::MigrationFailed,
            reason: internal::MigrationReason::TargetFailed,
            message: view
                .error
                .as_ref()
                .map(|e| e.message.clone())
                .unwrap_or_default(),
            retryable: true,
        }),
        _ => None,
    };
    let stop = result
        .and_then(|r| r.get("stop"))
        .map(|stop| internal::MigrationStop {
            source_ms: stop.get("source_ms").and_then(serde_json::Value::as_u64),
            after_commit_ms: stop
                .get("after_commit_ms")
                .and_then(serde_json::Value::as_u64),
        });
    let step = match view.status {
        internal::OperationStatus::Completed | internal::OperationStatus::Failed => {
            Some(internal::MigrationStep::Done)
        }
        _ if view.sandbox_progress == Some(internal::SandboxProgress::ArchiveCommitted) => {
            Some(internal::MigrationStep::Restoring)
        }
        _ => Some(internal::MigrationStep::Queued),
    };
    internal::MigrationView {
        migration_id: view.operation_id,
        sandbox_id: view.sandbox_id.clone().unwrap_or_default(),
        status: view.status,
        step,
        source_node_id: plan
            .and_then(|p| p.source_node.as_ref())
            .map(|n| n.node_id.clone()),
        target_node_id: text("target_node_id").or_else(|| {
            plan.and_then(|p| p.target_node.as_ref())
                .map(|n| n.node_id.clone())
        }),
        outcome,
        error,
        stop,
        started_at: view.created_at,
        deadline_at: view.deadline.unwrap_or(0),
        updated_at: view.updated_at,
    }
}

/// What a migration's task needs.
struct Planned {
    operation: OperationId,
    sandbox: SandboxId,
    caller: TenantCaller,
    source: Arc<NodeEntry>,
    target: Arc<NodeEntry>,
    /// The start the target holds room for.
    start: Start,
    record: Arc<internal::NodeSandboxRecord>,
    running: bool,
    on_timeout: internal::HandoffOnTimeout,
    settings: MigrationSettings,
}

impl ApiService {
    /// Starts a migration of a sandbox, or answers the one the key started.
    pub async fn start_migration(
        self: &Arc<Self>,
        caller: TenantCaller,
        request: &internal::MigrationRequest,
        key: &str,
    ) -> Result<internal::MigrationView> {
        let settings = self.migration_settings().ok_or_else(no_settings)?;
        let sandbox = SandboxId::parse(&request.sandbox_id)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
        if sandbox.tenant() != caller.tenant {
            return Err(ApiError::refused(
                PublicCode::InvalidRequest,
                "the sandbox is not the tenant's",
            ));
        }
        let operation = OperationId::mutation(caller.tenant, "migrations", key);
        let digest = SemanticDigest::of_bytes(&serde_json::to_vec(request).map_err(|error| {
            ApiError::Encode {
                what: "migration",
                error,
                location: snafu::location!(),
            }
        })?)
        .to_string();
        if let Some(existing) = self.store().operation(operation.uuid()).await? {
            if existing.request_digest != digest {
                return Err(ApiError::refused(
                    PublicCode::IdempotencyConflict,
                    "the key was used with another migration",
                ));
            }
            return Ok(view_of(&existing));
        }
        let resolved = self
            .owner()
            .resolve(caller.tenant, sandbox, nodes::FAST)
            .await?;
        let (source, record) = match resolved {
            Resolved::Node { node, record } => (node, record),
            Resolved::Archived(_) => {
                return Err(conflict(
                    "the sandbox is archived: it has no node to move from",
                ));
            }
            Resolved::Restoring(_) => return Err(crate::owner::restoring()),
        };
        if request
            .source_node_id
            .as_ref()
            .is_some_and(|asked| *asked != source.node_id.as_str())
        {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the source node does not own the sandbox",
            ));
        }
        let running = match record.state {
            internal::NodeSandboxLifecycle::Running => true,
            internal::NodeSandboxLifecycle::PausedLocalReady => false,
            other => {
                return Err(conflict(format!(
                    "the sandbox is {other:?}: only a running or paused sandbox moves"
                )));
            }
        };
        let (target, unplaced) = match self.migration_target(
            operation,
            &source,
            &record,
            &caller.policy,
            request.target_node_id.as_deref(),
        ) {
            Ok(target) => (
                target,
                (
                    internal::MigrationReason::NoTarget,
                    "no other node that a peer can read from has room for the sandbox".to_owned(),
                ),
            ),
            // Its memory runs on no node of the tenant's kind.
            Err(error) => (
                None,
                (internal::MigrationReason::Unmovable, error.to_string()),
            ),
        };
        let now = now_ms(self);
        let deadline = now.saturating_add(
            i64::try_from(settings.deadline_secs.saturating_mul(1_000)).unwrap_or(i64::MAX),
        );
        let on_timeout = request
            .on_timeout
            .unwrap_or(internal::HandoffOnTimeout::Abort);
        let create = internal::OperationCreateRequest {
            operation_id: operation.uuid(),
            tenant_id: caller.tenant.to_string(),
            idempotency_key: key.to_owned(),
            request_digest: digest,
            sandbox_id: Some(sandbox.to_string()),
            kind: internal::OperationKind::Migrate,
            requested_completion: internal::RequestedCompletion::MigrationSettled,
            coordinator_plan: Some(internal::CoordinatorPlan {
                source_node: Some(key_of(&source)),
                target_node: target.as_ref().map(|(target, _)| key_of(target)),
                accepted_at: u64::try_from(now).unwrap_or(0),
                migration_on_timeout: Some(on_timeout),
                ..internal::CoordinatorPlan::default()
            }),
            artifact_stage: None,
            children: Vec::new(),
            deadline,
        };
        let (created, fresh) = self.store().create_operation(&create).await?;
        if !fresh {
            return Ok(view_of(&created));
        }
        let Some((target, start)) = target else {
            let (reason, message) = unplaced;
            let outcome = if running {
                internal::HandoffOutcome::RunningOnSource
            } else {
                internal::HandoffOutcome::PausedOnSource
            };
            let failed = self
                .fail_migration(operation, reason, Some(outcome), &message)
                .await?;
            return Ok(view_of(&failed));
        };
        let planned = Planned {
            operation,
            sandbox,
            caller,
            source,
            target,
            start,
            record,
            running,
            on_timeout,
            settings,
        };
        let service = Arc::clone(self);
        tokio::spawn(async move {
            if let Err(error) = service.run_migration(&planned).await {
                tracing::warn!(sandbox = %planned.sandbox, error = %error, "a migration's start failed");
            }
        });
        Ok(view_of(&created))
    }

    /// The node a sandbox of `record` moves to from `source`, and the start it is asked room for:
    /// the one the migrator `asked` for, or the best of the nodes that can take it. Its closure
    /// moves between the two nodes' peer endpoints, so neither may lack one.
    fn migration_target(
        &self,
        operation: OperationId,
        source: &NodeEntry,
        record: &internal::NodeSandboxRecord,
        policy: &internal::TenantPolicy,
        asked: Option<&str>,
    ) -> Result<Option<(Arc<NodeEntry>, Start)>> {
        let virt = crate::policy::virt_of(policy);
        let start = Restore {
            operation,
            room: Room::of(&record.resources),
            virt,
            template_ref: &record.template_ref,
            mounts: record.mounts.as_deref().unwrap_or_default(),
            network: &record.effective_network.required_capabilities,
            rootfs: &policy.rootfs,
            remote_memory: &policy.remote_memory,
            memory: Some(Memory::of_running(record, source)),
        }
        .start()?;
        if source.peer.is_none() {
            return Ok(None);
        }
        let (view, placer) = (self.nodes().view(), self.creator().placer().as_ref());
        let other = |node: &NodeEntry| node.node_id != source.node_id && node.peer.is_some();
        // A node the migrator names is asked whatever room its facts state: its own ledger
        // decides. What the node is, is no question of room: it would only refuse.
        let target = if let Some(asked) = asked {
            let facts = placer.node_facts();
            let named = view.nodes().find(|node| {
                other(node)
                    && node.node_id.as_str() == asked
                    && targets::can_take(node, &facts, virt, &start)
            });
            named.cloned()
        } else {
            let targets = targets::targets(placer, &view, &start, other);
            targets.into_iter().next()
        };
        Ok(target.map(|target| (target, start)))
    }

    /// The migration's task: the target holds room, then the source is sent its handoff.
    async fn run_migration(self: &Arc<Self>, p: &Planned) -> Result<()> {
        let s = &p.settings;
        let outcome_here = if p.running {
            internal::HandoffOutcome::RunningOnSource
        } else {
            internal::HandoffOutcome::PausedOnSource
        };
        let hold = internal::NodeInboundHoldRequest {
            migration_id: p.operation.uuid(),
            template_ref: p.record.template_ref.clone(),
            resources: p.record.resources.clone(),
            egress_mode: internal::EgressMode::Native,
            ceiling_secs: u32::try_from(s.deadline_secs.saturating_add(s.hold_margin_secs))
                .unwrap_or(u32::MAX),
            mounts: None,
            toolkit_images: None,
        };
        let (placer, node) = (self.creator().placer(), targets::key_of(&p.target));
        placer.start_sent(&p.start, &node);
        let held = self
            .client()
            .verb::<internal::NodeInboundHoldResult>(
                &p.target,
                Method::POST,
                &InternalPath::new("/internal/v1/sandboxes")
                    .segment(p.sandbox)
                    .verb("hold-inbound"),
                Some(encode("inbound hold", &hold)?),
                NODE_CALL,
            )
            .await;
        placer.start_answered(&p.start, &node, targets::said(&held));
        tracing::debug!(sandbox = %p.sandbox, target = %p.target.node_id, held = held.is_ok(), "a migration's target was asked to hold room");
        if let Err(error) = held {
            tracing::info!(sandbox = %p.sandbox, target = %p.target.node_id, %error, "a migration's target holds no room");
            self.fail_migration(
                p.operation,
                internal::MigrationReason::NoTarget,
                Some(outcome_here),
                &format!("the target did not hold room: {error}"),
            )
            .await?;
            return Ok(());
        }
        let network_authority = self
            .creator()
            .network_authority(p.caller.tenant, &p.caller.policy)
            .await?;
        let policy = &p.caller.policy;
        let pause = OperationId::handoff_pause(p.operation);
        let digest = SemanticDigest::of_bytes(pause.to_string().as_bytes()).to_string();
        let mode = if p.running {
            internal::HandoffMode::HandoffRunningMode(internal::HandoffRunningMode {
                kind: internal::handoff_running_mode::Kind::Running,
                stop_timeout_secs: u32::try_from(s.stop_timeout_secs).unwrap_or(u32::MAX),
                rounds: (s.rounds > 0).then_some(internal::HandoffRounds {
                    max_rounds: s.rounds,
                    residual_mib: s.round_residual_mib,
                    residual_ms: s.round_residual_ms,
                    budget_secs: u32::try_from(s.rounds_secs).unwrap_or(u32::MAX),
                    on_timeout: p.on_timeout,
                }),
            })
        } else {
            internal::HandoffMode::HandoffPausedMode(internal::HandoffPausedMode {
                kind: internal::handoff_paused_mode::Kind::Paused,
            })
        };
        let plan = internal::HandoffPlan {
            migration_id: p.operation.uuid(),
            target: key_of(&p.target),
            restore_operation_id: restore_attempt(p.operation, 0).uuid(),
            mode,
            restore_lease_secs: u32::try_from(s.restore_lease_secs).unwrap_or(u32::MAX),
            retry_attempts: s.retry_attempts,
            retry_window_secs: u32::try_from(s.retry_window_secs).unwrap_or(u32::MAX),
            restore_plan: internal::HandoffRestorePlan {
                operation_digest: digest.clone(),
                remote_memory: policy.remote_memory.clone(),
                rootfs: policy.rootfs.clone(),
                network_authority,
                archive_after_secs: crate::pause::own_pause_delay(policy),
                archive_target: policy.archive_target,
                replica_period_secs: policy.replica_period_secs,
                diagnostics: None,
            },
        };
        let request = internal::NodePauseRequest {
            mutation: internal::NodeMutationRequest {
                request_id: OperationId::new_create().uuid(),
                operation_id: pause.uuid(),
                operation_digest: digest,
                tenant_id: p.caller.tenant.to_string(),
            },
            kind: internal::PauseKind::Memory,
            retention: internal::PauseRetention::NodeLocal,
            reuse: None,
            archive_after_secs: None,
            archive_target: Some(policy.archive_target),
            memory_compression: None,
            handoff: Some(plan),
            hook_timeout_ms: None,
            drop_page_cache: None,
        };
        let handoff = encode("handoff pause", &request)?;
        let Err(refused) = self.send_handoff(p, handoff).await else {
            return Ok(());
        };
        let reason = match refused.peer_code() {
            Some(internal::InternalErrorCode::LifecycleConflict) => {
                internal::MigrationReason::OperationInFlight
            }
            Some(internal::InternalErrorCode::NotFound) => internal::MigrationReason::SandboxEnded,
            Some(internal::InternalErrorCode::UnsupportedCombination) => {
                internal::MigrationReason::Unmovable
            }
            // No answer: the pause may run. Failing the migration makes the source's commit
            // answer `superseded`, which rolls it back.
            _ => internal::MigrationReason::SourceFailed,
        };
        let message = refused.to_string();
        tracing::warn!(sandbox = %p.sandbox, source = %p.source.node_id, ?reason, %message, "a migration's source refused its handoff");
        self.fail_migration(p.operation, reason, Some(outcome_here), &message)
            .await?;
        Ok(())
    }

    /// Sends the source its handoff. A source that was not reached, or that recovers, began
    /// nothing: its control process restarts, as a drained node's may, while its guests run on.
    /// It is asked again under the same operation until it answers, for at most
    /// [`SOURCE_RETURNS`], and no more once the migration ended.
    async fn send_handoff(&self, p: &Planned, request: Vec<u8>) -> Result<()> {
        let began = tokio::time::Instant::now();
        loop {
            // The incarnation may listen elsewhere since it came back.
            let source = self
                .nodes()
                .view()
                .nodes()
                .find(|node| node.node_id == p.source.node_id && node.instance == p.source.instance)
                .cloned()
                .unwrap_or_else(|| Arc::clone(&p.source));
            let answer = self
                .client()
                .send(
                    &source,
                    Method::POST,
                    &InternalPath::new("/internal/v1/sandboxes")
                        .segment(p.sandbox)
                        .verb("pause"),
                    Some(request.clone()),
                    nodes::pause_deadline(None).max(NODE_CALL),
                )
                .await;
            tracing::debug!(
                sandbox = %p.sandbox,
                source = %p.source.node_id,
                answered = ?answer.as_ref().map(|reply| reply.status),
                "a migration's source was sent its handoff"
            );
            let error = match answer {
                Ok(reply) if reply.status.is_success() => return Ok(()),
                Ok(reply) => crate::store::refusal_of(source.peer(), &reply),
                Err(error) => error,
            };
            if !error.never_began() || began.elapsed() + SOURCE_RETRY_EVERY > SOURCE_RETURNS {
                return Err(error);
            }
            tokio::time::sleep(SOURCE_RETRY_EVERY).await;
            // A store that does not answer now says nothing of the migration.
            if let Ok(Some(migration)) = self.store().operation(p.operation.uuid()).await
                && matches!(
                    migration.status,
                    internal::OperationStatus::Completed | internal::OperationStatus::Failed
                )
            {
                tracing::debug!(sandbox = %p.sandbox, "a migration ended before its source came back");
                return Ok(());
            }
        }
    }

    async fn release_inbound(
        &self,
        target: &NodeEntry,
        sandbox: SandboxId,
        migration: OperationId,
    ) {
        let body = internal::NodeInboundReleaseRequest {
            migration_id: migration.uuid(),
        };
        let Ok(bytes) = encode("inbound release", &body) else {
            return;
        };
        if let Err(error) = self
            .client()
            .send(
                target,
                Method::POST,
                &InternalPath::new("/internal/v1/sandboxes")
                    .segment(sandbox)
                    .verb("release-inbound"),
                Some(bytes),
                NODE_CALL,
            )
            .await
        {
            tracing::debug!(%sandbox, error = %error, "an inbound hold was not given back; its ceiling ends it");
        }
    }

    /// Ends a migration that did not move its sandbox, and gives back the room its target
    /// holds; an ended one stays as it ended.
    pub async fn fail_migration(
        self: &Arc<Self>,
        operation: OperationId,
        reason: internal::MigrationReason,
        outcome: Option<internal::HandoffOutcome>,
        message: &str,
    ) -> Result<internal::InternalOperationView> {
        let body = internal::MigrationFailureRequest {
            reason,
            outcome,
            message: message.to_owned(),
        };
        let (_, view) = self
            .store()
            .call::<internal::InternalOperationView>(
                Method::POST,
                &InternalPath::new("/internal/v1/operations")
                    .segment(operation.uuid())
                    .fixed("migration-failure"),
                Some(encode("migration failure", &body)?),
            )
            .await?;
        self.release_failed(&view);
        Ok(view)
    }

    /// Gives back the room the target of a failed migration holds, beside the caller: whoever
    /// ended it (its task, its source, the migrator), the room is of no use, and a target that
    /// keeps it until its ceiling refuses the moves that come next.
    fn release_failed(self: &Arc<Self>, migration: &internal::InternalOperationView) {
        if migration.status != internal::OperationStatus::Failed {
            return;
        }
        let Some(target) = migration
            .coordinator_plan
            .as_ref()
            .and_then(|plan| plan.target_node.as_ref())
        else {
            return;
        };
        let Some(sandbox) = migration
            .sandbox_id
            .as_deref()
            .and_then(|id| SandboxId::parse(id).ok())
        else {
            return;
        };
        let target = self
            .nodes()
            .view()
            .nodes()
            .find(|node| {
                node.node_id.as_str() == target.node_id && node.instance == target.instance_uid
            })
            .cloned();
        // Another incarnation of the node holds nothing of the migration.
        let Some(target) = target else {
            return;
        };
        let operation = OperationId::from_uuid(migration.operation_id);
        let service = Arc::clone(self);
        tokio::spawn(async move {
            service.release_inbound(&target, sandbox, operation).await;
        });
    }

    /// One migration.
    pub async fn migration(&self, id: agentrun_identity::Uuid) -> Result<internal::MigrationView> {
        let view = self
            .store()
            .operation(id)
            .await?
            .filter(|view| view.kind == internal::OperationKind::Migrate)
            .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such migration"))?;
        Ok(view_of(&view))
    }

    /// Ends a migration that has not committed; the source's commit then answers
    /// `superseded` and the guest runs again where it was.
    pub async fn abort_migration(
        self: &Arc<Self>,
        id: agentrun_identity::Uuid,
    ) -> Result<internal::MigrationView> {
        self.migration(id).await?;
        let view = self
            .fail_migration(
                OperationId::from_uuid(id),
                internal::MigrationReason::Aborted,
                None,
                "the migrator aborted the migration",
            )
            .await?;
        Ok(view_of(&view))
    }

    /// The source's commit of a handoff: the target holds the closure first, then the store
    /// archives and assigns in one transaction; a commit that applied is advanced.
    pub async fn handoff_commit(
        self: &Arc<Self>,
        caller: internal::NodeInstanceKey,
        mut request: internal::HandoffCommitRequest,
    ) -> Result<internal::ArchiveCommitAnswer> {
        let plan = &request.handoff;
        let view = self.nodes().view();
        let target = view
            .nodes()
            .find(|node| {
                node.node_id.as_str() == plan.target.node_id
                    && node.instance == plan.target.instance_uid
            })
            .cloned();
        let refused = || internal::ArchiveCommitAnswer {
            stale: None,
            outcome: internal::ArchiveCommitOutcome::Refused,
        };
        let Some(target) = target else {
            return Ok(refused());
        };
        let commit = &request.commit;
        let artifact = &commit.artifact;
        let hold = internal::NodeArtifactHoldRequest {
            migration_id: plan.migration_id,
            sandbox_id: commit.sandbox_id.clone(),
            tenancy: next_tenancy(&commit.tenancy),
            held: internal::HeldArtifactDescriptor {
                artifact_id: artifact.artifact_id.clone(),
                kind: internal::ArtifactKind::Snapshot,
                manifest_digest: artifact.manifest_digest.clone(),
                tenant_id: SandboxId::parse(&commit.sandbox_id)
                    .map(|s| s.tenant().to_string())
                    .unwrap_or_default(),
                compatibility_fingerprint: artifact.compatibility_fingerprint.clone(),
                cpu_template: artifact.cpu_template.clone(),
                restore_format: artifact.restore_format.clone(),
                agent_wire: artifact.agent_wire.clone(),
                memory_base: artifact.memory_base.clone(),
                boot_fingerprint: artifact.boot_fingerprint.clone(),
                vcpus: artifact.vcpus,
                mem_mib: artifact.mem_mib,
                disk_mib: artifact.disk_mib,
                root: request.peers.root.clone(),
                holders: request
                    .peers
                    .holders
                    .iter()
                    .map(|holder| peer_holder(&self.nodes().view(), holder))
                    .collect(),
                memory_chain: artifact.memory_chain.clone(),
                rootfs_chain: artifact.rootfs_chain.clone(),
            },
            deadline_at: u64::try_from(commit.commit_not_after).unwrap_or(0),
        };
        // A commit sent again after a lost answer is the store's to replay by its attempt: the
        // closure is held already.
        let committed_before = self
            .store()
            .find::<internal::HandoffRecovery>(
                &InternalPath::new("/internal/v1/handoffs").segment(&commit.sandbox_id),
            )
            .await
            .ok()
            .flatten()
            .is_some_and(|recovery| recovery.migration_id == plan.migration_id);
        let body = encode("closure hold", &hold)?;
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(&artifact.artifact_id)
            .verb("hold");
        let stopped = Duration::from_millis(request.source_ms.unwrap_or(0));
        let window = HOLD_RETRY_WINDOW.saturating_sub(stopped);
        let started = tokio::time::Instant::now();
        let mut held = committed_before;
        let mut target_holds = true;
        while !held {
            match self
                .client()
                .verb::<internal::NodeArtifactHoldResult>(
                    &target,
                    Method::POST,
                    &path,
                    Some(body.clone()),
                    NODE_CALL,
                )
                .await
            {
                Ok(_) => held = true,
                // No holder gave a checkpoint its origin holds too: it restores from there.
                Err(
                    error @ ApiError::Answered {
                        retryable: true, ..
                    },
                ) if !artifact.durable_locations.is_empty() => {
                    tracing::info!(target = %target.node_id, error = %error, "the target holds nothing of a handoff's closure; it restores from the origin");
                    held = true;
                    target_holds = false;
                }
                Err(error) if hold_refused(&error, started.elapsed(), window) => {
                    tracing::info!(target = %target.node_id, error = %error, "the target does not hold a handoff's closure: the handoff is refused");
                    return Ok(refused());
                }
                Err(error) => {
                    tracing::debug!(target = %target.node_id, error = %error, "the target does not hold a handoff's closure yet; it is asked again");
                    tokio::time::sleep(HOLD_RETRY_EVERY).await;
                }
            }
        }
        let migration = plan.migration_id;
        tracing::debug!(%migration, target = %target.node_id, "a handoff's target holds its closure");
        if target_holds {
            add_holder(&mut request.peers, &request.handoff.target);
        }
        let wrapped = internal::StoreHandoffCommit { caller, request };
        let (_, answer) = self
            .store()
            .call::<internal::ArchiveCommitAnswer>(
                Method::POST,
                &InternalPath::new("/internal/v1/archives/handoffs"),
                Some(encode("handoff commit", &wrapped)?),
            )
            .await?;
        tracing::info!(%migration, outcome = ?answer.outcome, "a handoff's commit was answered");
        if answer.outcome == internal::ArchiveCommitOutcome::Committed {
            let service = Arc::clone(self);
            tokio::spawn(async move {
                if let Err(error) = service.advance_migration(migration).await {
                    tracing::info!(%migration, error = %error, "a committed handoff was not advanced; the admin worker advances it");
                }
            });
        }
        Ok(answer)
    }

    /// Relays a running handoff's round to its target, which fetches the round's objects from
    /// the source as its peer; answers what the target holds of it.
    pub async fn handoff_round(
        self: &Arc<Self>,
        caller: internal::NodeInstanceKey,
        request: internal::HandoffRoundRequest,
    ) -> Result<internal::NodeArtifactPrefetchResult> {
        let operation = self
            .store()
            .operation(request.migration_id)
            .await?
            .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such migration"))?;
        let target = round_target(&operation, &caller, &request)?;
        let nodes = self.nodes().view();
        let target = nodes
            .nodes()
            .find(|node| {
                node.node_id.as_str() == target.node_id && node.instance == target.instance_uid
            })
            .cloned()
            .ok_or_else(|| conflict("the migration's target is not registered"))?;
        let now = u64::try_from(now_ms(self)).unwrap_or(0);
        let prefetch = round_prefetch(&request, peer_holder(&nodes, &caller), &operation, now)?;
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(&request.artifact_id)
            .verb("prefetch");
        let answer = self
            .client()
            .verb::<internal::NodeArtifactPrefetchResult>(
                &target,
                Method::POST,
                &path,
                Some(encode("round prefetch", &prefetch)?),
                Duration::from_millis(prefetch.deadline_at.saturating_sub(now)),
            )
            .await?;
        tracing::debug!(
            migration = %request.migration_id,
            round = request.round,
            fetched_bytes = answer.body.fetched_bytes,
            "a handoff's target fetched a round"
        );
        Ok(answer.body)
    }

    /// Does the next step of a committed handoff now.
    pub async fn advance_migration(
        &self,
        id: agentrun_identity::Uuid,
    ) -> Result<internal::MigrationView> {
        for _ in 0..TARGETS {
            let view = self
                .store()
                .operation(id)
                .await?
                .filter(|view| view.kind == internal::OperationKind::Migrate)
                .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such migration"))?;
            if crate::migration::terminal(view.status) {
                return Ok(view_of(&view));
            }
            let Some(sandbox) = view.sandbox_id.clone() else {
                return Ok(view_of(&view));
            };
            let Some(recovery) = self
                .store()
                .find::<internal::HandoffRecovery>(
                    &InternalPath::new("/internal/v1/handoffs").segment(&sandbox),
                )
                .await?
            else {
                // Not committed yet: the source drives it.
                return Ok(view_of(&view));
            };
            let step = self.advance_once(&recovery).await;
            tracing::debug!(%id, step = ?step.as_ref().map_err(ToString::to_string), "a handoff advanced");
            match step? {
                Step::Settled | Step::Wait => {
                    let view = self.store().operation(id).await?.ok_or_else(|| {
                        ApiError::refused(PublicCode::NotFound, "no such migration")
                    })?;
                    return Ok(view_of(&view));
                }
                Step::Next => {}
            }
        }
        self.migration(id).await
    }

    /// The node a handoff's next attempt goes to: the best of those not tried yet but its
    /// source, which the last attempt is left to. Where this replica cannot tell the tenant's
    /// kind of node the attempt waits.
    fn next_candidate(
        &self,
        recovery: &internal::HandoffRecovery,
        spec: &internal::SandboxRestoreSpec,
        tenant: TenantId,
    ) -> Result<Option<Arc<NodeEntry>>> {
        let virt = self.creator().tenant_virt(tenant)?;
        let mut excluded: Vec<agentrun_identity::Uuid> = recovery
            .attempts
            .iter()
            .map(|attempt| attempt.owner.instance_uid)
            .collect();
        excluded.push(recovery.source.instance_uid);
        let view = self.nodes().view();
        let source = view.incarnation(&recovery.source.node_id, &recovery.source.instance_uid);
        let start = Restore {
            operation: restore_attempt(
                OperationId::from_uuid(recovery.migration_id),
                recovery.attempts.len() as u64,
            ),
            room: Room::of(&spec.resources),
            virt,
            template_ref: &spec.template_ref,
            mounts: spec.mounts.as_deref().unwrap_or_default(),
            network: &spec.effective_network.required_capabilities,
            rootfs: &recovery.restore_plan.rootfs,
            remote_memory: &recovery.restore_plan.remote_memory,
            memory: Some(Memory {
                image: agentrun_identity::ArtifactId::parse(&recovery.artifact_id).ok(),
                ..Memory::of_guest(&spec.cpu_template, source.map(Arc::as_ref))
            }),
        }
        .start();
        let Ok(start) = start else {
            return Ok(None);
        };
        let targets = targets::targets(self.creator().placer().as_ref(), &view, &start, |node| {
            !excluded.contains(&node.instance)
        });
        Ok(targets.into_iter().next())
    }

    async fn advance_once(&self, recovery: &internal::HandoffRecovery) -> Result<Step> {
        let sandbox = SandboxId::parse(&recovery.sandbox_id)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
        let view = self.nodes().view();
        let entry_of = |key: &internal::NodeInstanceKey| {
            view.nodes()
                .find(|node| {
                    node.node_id.as_str() == key.node_id && node.instance == key.instance_uid
                })
                .cloned()
        };
        match &recovery.anchor {
            internal::SandboxAnchor::ActiveAnchor(anchor) => {
                let Some(pending) = &anchor.pending else {
                    return Ok(Step::Settled);
                };
                let Some(attempt) = recovery
                    .attempts
                    .iter()
                    .rev()
                    .find(|a| a.operation_id == pending.operation_id)
                    .cloned()
                else {
                    return Ok(Step::Wait);
                };
                let Some(target) = entry_of(&attempt.owner) else {
                    // The target is not admitted here: the attempt is reverted.
                    self.revert(sandbox, &attempt).await?;
                    return Ok(Step::Next);
                };
                let status = self
                    .restore_status(&target, sandbox, &attempt.tenancy, attempt.operation_id)
                    .await;
                match status {
                    Ok(internal::NodeRestoreState::Running) => {
                        self.confirm(sandbox, recovery, &attempt).await?;
                        Ok(Step::Settled)
                    }
                    Ok(internal::NodeRestoreState::Restoring) => Ok(Step::Wait),
                    Ok(internal::NodeRestoreState::Failed) => {
                        self.revert_on(&target, sandbox, &attempt).await?;
                        Ok(Step::Next)
                    }
                    Ok(internal::NodeRestoreState::Unknown) => {
                        let now = now_ms(self);
                        if attempt.lease_until <= now {
                            // A target that knows no restore past its lease is fenced first,
                            // so a late restore cannot run after the revert; the fence's
                            // answer decides.
                            return match self.fence_restore(&target, sandbox, &attempt).await {
                                Ok(internal::NodeRestoreFenceOutcome::Running) => {
                                    self.confirm(sandbox, recovery, &attempt).await?;
                                    Ok(Step::Settled)
                                }
                                Ok(internal::NodeRestoreFenceOutcome::Restoring) => Ok(Step::Wait),
                                Ok(
                                    internal::NodeRestoreFenceOutcome::Fenced
                                    | internal::NodeRestoreFenceOutcome::Failed,
                                ) => {
                                    self.revert_on(&target, sandbox, &attempt).await?;
                                    Ok(Step::Next)
                                }
                                Err(error) => {
                                    tracing::info!(%sandbox, error = %error, "a handoff's target did not answer its fence");
                                    Ok(Step::Wait)
                                }
                            };
                        }
                        match self
                            .restore_handoff(&target, sandbox, recovery, &attempt)
                            .await
                        {
                            Ok(()) => {
                                self.confirm(sandbox, recovery, &attempt).await?;
                                Ok(Step::Settled)
                            }
                            Err(error) if source_waits(recovery, &attempt, &error) => {
                                tracing::info!(%sandbox, error = %error, "a handoff's source waits for what its restore needs; it is asked again");
                                Ok(Step::Wait)
                            }
                            Err(error) if refused_for_good(&error) => {
                                tracing::info!(%sandbox, error = %error, "a handoff's target refused its restore");
                                self.revert_on(&target, sandbox, &attempt).await?;
                                Ok(Step::Next)
                            }
                            Err(error) => {
                                tracing::info!(%sandbox, error = %error, "a handoff's restore has no answer yet");
                                Ok(Step::Wait)
                            }
                        }
                    }
                    Err(error) => {
                        tracing::info!(%sandbox, error = %error, "a handoff's target did not answer its status");
                        Ok(Step::Wait)
                    }
                }
            }
            internal::SandboxAnchor::ArchivedAnchor(anchor) => {
                let now = now_ms(self);
                let spent = recovery.attempts.len() as u64
                    >= u64::try_from(recovery.retry_attempts).unwrap_or(0)
                    || now >= recovery.retry_until_ms;
                // The last attempt is the source's own, which kept the checkpoint.
                let last = recovery.attempts.len() + 1
                    >= usize::try_from(recovery.retry_attempts).unwrap_or(0);
                let next = if last {
                    entry_of(&recovery.source)
                } else {
                    self.next_candidate(recovery, &anchor.restore_spec, sandbox.tenant())?
                        .or_else(|| entry_of(&recovery.source))
                };
                let Some(next) = next.filter(|_| !spent) else {
                    self.store()
                        .call::<internal::AnchorWrite>(
                            Method::POST,
                            &InternalPath::new("/internal/v1/handoffs")
                                .segment(sandbox)
                                .verb("exhaust"),
                            None,
                        )
                        .await?;
                    return Ok(Step::Settled);
                };
                let tenancy: u64 = anchor.tenancy.parse().unwrap_or(0);
                let operation = restore_attempt(
                    OperationId::from_uuid(recovery.migration_id),
                    recovery.attempts.len() as u64,
                );
                let lease_until = now.saturating_add(
                    i64::try_from(
                        self.migration_settings()
                            .map_or(120, |s| s.restore_lease_secs)
                            .saturating_mul(1_000),
                    )
                    .unwrap_or(i64::MAX),
                );
                let assign = internal::HandoffAssignRequest {
                    expect_tenancy: tenancy.to_string(),
                    target: key_of(&next),
                    operation_id: operation.uuid(),
                    lease_until,
                };
                self.store()
                    .call::<internal::AnchorWrite>(
                        Method::POST,
                        &InternalPath::new("/internal/v1/handoffs")
                            .segment(sandbox)
                            .verb("assign"),
                        Some(encode("handoff assignment", &assign)?),
                    )
                    .await?;
                Ok(Step::Next)
            }
            internal::SandboxAnchor::DeletedAnchor(_) => Ok(Step::Settled),
        }
    }

    async fn restore_status(
        &self,
        target: &NodeEntry,
        sandbox: SandboxId,
        tenancy: &str,
        operation_id: agentrun_identity::Uuid,
    ) -> Result<internal::NodeRestoreState> {
        let body = internal::NodeRestoreAttempt {
            tenancy: tenancy.to_owned(),
            operation_id,
        };
        let reply = self
            .client()
            .send(
                target,
                Method::POST,
                &InternalPath::new("/internal/v1/sandboxes")
                    .segment(sandbox)
                    .verb("restore-status"),
                Some(encode("restore status", &body)?),
                NODE_CALL,
            )
            .await?;
        if !reply.status.is_success() {
            return Err(crate::store::refusal_of(target.peer(), &reply));
        }
        // The state alone decides the step: the run's record is read by the confirm.
        let value: serde_json::Value =
            serde_json::from_slice(&reply.body).map_err(|error| ApiError::Encode {
                what: "restore status",
                error,
                location: snafu::location!(),
            })?;
        serde_json::from_value(value.get("state").cloned().unwrap_or_default()).map_err(|error| {
            tracing::info!(body = %String::from_utf8_lossy(&reply.body), "a restore status");
            ApiError::Encode {
                what: "restore status",
                error,
                location: snafu::location!(),
            }
        })
    }

    async fn restore_handoff(
        &self,
        target: &NodeEntry,
        sandbox: SandboxId,
        recovery: &internal::HandoffRecovery,
        attempt: &internal::HandoffAttempt,
    ) -> Result<()> {
        // The room the target held is given back under the restore's own admission.
        self.release_inbound(
            target,
            sandbox,
            OperationId::from_uuid(recovery.migration_id),
        )
        .await;
        let mut source = self
            .ready_source(&recovery.artifact_id, sandbox, Some(&recovery.peers))
            .await?;
        if let Some(held) = &mut source.held {
            leave_out_itself(&mut held.holders, target);
        }
        // A checkpoint only its peers hold restores from the closure the target holds: the
        // plan's target holds it since the commit (its hold answers at once), and a later
        // candidate imports it now from a holder.
        if let Some(held) = &source.held {
            let hold = internal::NodeArtifactHoldRequest {
                migration_id: recovery.migration_id,
                sandbox_id: sandbox.to_string(),
                tenancy: attempt.tenancy.clone(),
                held: held.clone(),
                deadline_at: u64::try_from(attempt.lease_until).unwrap_or(0),
            };
            self.client()
                .verb::<internal::NodeArtifactHoldResult>(
                    target,
                    Method::POST,
                    &InternalPath::new("/internal/v1/artifacts")
                        .segment(&held.artifact_id)
                        .verb("hold"),
                    Some(encode("closure hold", &hold)?),
                    NODE_CALL,
                )
                .await?;
        }
        let plan = &recovery.restore_plan;
        let (resume_mode, restore_spec) = match &recovery.anchor {
            internal::SandboxAnchor::ActiveAnchor(a) => (
                a.pending
                    .as_ref()
                    .map_or(internal::ResumeMode::MemoryRestore, |p| p.resume_mode),
                a.restore_spec.clone(),
            ),
            _ => return Err(conflict("the handoff's anchor is not pending")),
        };
        let operation = OperationId::from_uuid(attempt.operation_id);
        let restore = internal::NodeRestoreRequest {
            restart_application: None,
            request_id: OperationId::new_create().uuid(),
            operation_id: attempt.operation_id,
            operation_digest: plan.operation_digest.clone(),
            tenant_id: sandbox.tenant().to_string(),
            tenancy: attempt.tenancy.clone(),
            instance_uid: target.instance,
            execution_id: ExecutionId::resume_execution(operation).uuid(),
            resume_mode,
            source,
            restore_spec,
            remote_memory: plan.remote_memory.clone(),
            rootfs: plan.rootfs.clone(),
            lease_expires_at: attempt.lease_until,
            expires_at: recovery.expires_at_ms.unwrap_or(0),
            archive_after_secs: plan.archive_after_secs,
            network_authority: plan.network_authority.clone(),
            archive_target: plan.archive_target,
            replica_period_secs: plan.replica_period_secs,
            diagnostics: plan.diagnostics.clone(),
            expiry: Some(internal::RestoreExpiry::Inherited),
            activation: Some(match recovery.mode {
                internal::HandoffExpiryMode::Running => internal::RestoreActivation::Run,
                internal::HandoffExpiryMode::Paused => internal::RestoreActivation::Pause,
            }),
        };
        self.client()
            .verb::<internal::NodeResumeReady>(
                target,
                Method::POST,
                &InternalPath::new("/internal/v1/sandboxes")
                    .segment(sandbox)
                    .verb("restore"),
                Some(encode("restore", &restore)?),
                nodes::VM_WORK,
            )
            .await?;
        Ok(())
    }

    async fn confirm(
        &self,
        sandbox: SandboxId,
        recovery: &internal::HandoffRecovery,
        attempt: &internal::HandoffAttempt,
    ) -> Result<()> {
        let now = now_ms(self);
        let confirm = internal::HandoffConfirmRequest {
            owner: attempt.owner.clone(),
            tenancy: attempt.tenancy.clone(),
            operation_id: attempt.operation_id,
            mode: match recovery.mode {
                internal::HandoffExpiryMode::Running => internal::HandoffAdoptedMode::Running,
                internal::HandoffExpiryMode::Paused => internal::HandoffAdoptedMode::Paused,
            },
            execution_id: Some(
                ExecutionId::resume_execution(OperationId::from_uuid(attempt.operation_id)).uuid(),
            ),
            activated_at_ms: now,
            after_commit_ms: None,
        };
        self.store()
            .call::<internal::AnchorWrite>(
                Method::POST,
                &InternalPath::new("/internal/v1/handoffs")
                    .segment(sandbox)
                    .verb("confirm"),
                Some(encode("handoff confirm", &confirm)?),
            )
            .await?;
        Ok(())
    }

    /// Fences the restore of `attempt` on its target: every restore of the sandbox at the
    /// attempt's tenancy or below is refused there, unless the restore ran.
    async fn fence_restore(
        &self,
        target: &NodeEntry,
        sandbox: SandboxId,
        attempt: &internal::HandoffAttempt,
    ) -> Result<internal::NodeRestoreFenceOutcome> {
        let body = internal::NodeRestoreFence {
            tenancy: attempt.tenancy.clone(),
            operation_id: attempt.operation_id,
            lease_until: attempt.lease_until,
        };
        let reply = self
            .client()
            .send(
                target,
                Method::POST,
                &InternalPath::new("/internal/v1/sandboxes")
                    .segment(sandbox)
                    .verb("fence-restore"),
                Some(encode("restore fence", &body)?),
                NODE_CALL,
            )
            .await?;
        if !reply.status.is_success() {
            return Err(crate::store::refusal_of(target.peer(), &reply));
        }
        let answer: internal::NodeRestoreFenceAnswer = serde_json::from_slice(&reply.body)
            .map_err(|error| ApiError::Encode {
                what: "restore fence",
                error,
                location: snafu::location!(),
            })?;
        Ok(answer.outcome)
    }

    /// Reverts `attempt` on its admitted target, then asks the target to discard the run of
    /// that attempt where it holds one: the reverted owner is the evidence that the run is
    /// superseded. The discard is best effort; the target's own fence and the obsolete-run
    /// check settle a run it misses.
    async fn revert_on(
        &self,
        target: &NodeEntry,
        sandbox: SandboxId,
        attempt: &internal::HandoffAttempt,
    ) -> Result<()> {
        self.revert(sandbox, attempt).await?;
        let body = internal::NodeDiscardRunRequest {
            instance_uid: attempt.owner.instance_uid,
            tenancy: attempt.tenancy.clone(),
            execution_id: ExecutionId::resume_execution(OperationId::from_uuid(
                attempt.operation_id,
            ))
            .uuid(),
        };
        let discarded = match encode("run discard", &body) {
            Ok(encoded) => {
                self.client()
                    .send(
                        target,
                        Method::POST,
                        &InternalPath::new("/internal/v1/sandboxes")
                            .segment(sandbox)
                            .verb("discard-superseded-run"),
                        Some(encoded),
                        NODE_CALL,
                    )
                    .await
            }
            Err(error) => Err(error),
        };
        match discarded {
            Ok(reply) if reply.status.is_success() => {
                tracing::debug!(%sandbox, body = %String::from_utf8_lossy(&reply.body), "a reverted target's run discarded");
            }
            Ok(reply) => {
                tracing::info!(%sandbox, status = %reply.status, "a reverted target refused its run's discard");
            }
            Err(error) => {
                tracing::info!(%sandbox, error = %error, "a reverted target's run was not discarded");
            }
        }
        Ok(())
    }

    async fn revert(&self, sandbox: SandboxId, attempt: &internal::HandoffAttempt) -> Result<()> {
        let revert = internal::AnchorCommand::RevertAnchorCommand(internal::RevertAnchorCommand {
            command: internal::revert_anchor_command::Command::Revert,
            owner: attempt.owner.clone(),
            tenancy: attempt.tenancy.clone(),
            operation_id: attempt.operation_id,
        });
        self.store()
            .call::<internal::AnchorWrite>(
                Method::PUT,
                &InternalPath::new("/internal/v1/anchors").segment(sandbox),
                Some(encode("anchor command", &revert)?),
            )
            .await?;
        Ok(())
    }

    /// The record of a checkpoint the store holds.
    async fn checkpoint(
        &self,
        artifact_id: &str,
        sandbox: SandboxId,
    ) -> Result<internal::InternalArtifactRecord> {
        self.store()
            .find(
                &InternalPath::new("/internal/v1/artifacts")
                    .segment(artifact_id)
                    .query("reader", sandbox.tenant()),
            )
            .await?
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::ArtifactUnavailable,
                    "the checkpoint is not held by the cell",
                )
            })
    }

    /// The ready descriptor of a checkpoint the store holds, with the peers that hold it.
    async fn ready_source(
        &self,
        artifact_id: &str,
        sandbox: SandboxId,
        peers: Option<&internal::PeerHeld>,
    ) -> Result<internal::AuthorizedArtifactDescriptor> {
        let artifact = self.checkpoint(artifact_id, sandbox).await?;
        // A checkpoint its peers hold reads as sealed; with a durable location it restores as
        // a ready one does.
        let mut readable = artifact.clone();
        if readable.held.is_some() && !readable.durable_locations.is_empty() {
            readable.state = internal::ArtifactState::Ready;
        }
        let Some(mut ready) = convert::ready_descriptor(&readable) else {
            // A handoff publishes to no origin: its checkpoint only its peers hold, and the
            // target imported it at its hold.
            let held =
                held_descriptor(&artifact, peers, &self.nodes().view()).ok_or_else(|| {
                    ApiError::refused(
                        PublicCode::ArtifactUnavailable,
                        "the checkpoint has no durable location to restore from",
                    )
                })?;
            return Ok(internal::AuthorizedArtifactDescriptor {
                kind: internal::AuthorizedArtifactKind::Held,
                sealed: None,
                committed: None,
                ready: None,
                held: Some(held),
            });
        };
        if let Some(peers) = peers {
            ready.holders = Some(
                peers
                    .holders
                    .iter()
                    .map(|holder| peer_holder(&self.nodes().view(), holder))
                    .collect(),
            );
        }
        Ok(internal::AuthorizedArtifactDescriptor {
            kind: internal::AuthorizedArtifactKind::Ready,
            sealed: None,
            committed: None,
            ready: Some(ready),
            held: None,
        })
    }

    /// Restores a sandbox from its replica after its owner's incarnation was withdrawn.
    pub async fn recover(&self, caller: &TenantCaller, sandbox: SandboxId) -> Result<()> {
        let anchor = self
            .store()
            .anchor(&sandbox)
            .await?
            .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such sandbox"))?;
        let internal::SandboxAnchor::ActiveAnchor(active) = anchor else {
            return Err(conflict("the sandbox has no replica to restore"));
        };
        let Some(replica) = active.replica.clone() else {
            return Err(conflict("the sandbox has no replica to restore"));
        };
        if active.pending.is_some() {
            return Err(ApiError::refused(
                PublicCode::Restoring,
                "the sandbox is restoring",
            ));
        }
        let policy = &caller.policy;
        let network_authority = self
            .creator()
            .network_authority(caller.tenant, policy)
            .await?;
        let view = self.nodes().view();
        let request_operation = OperationId::mutation(
            caller.tenant,
            "recover",
            &format!("{}:{}", sandbox, replica.artifact_id),
        );
        let virt = crate::policy::virt_of(policy);
        let memory = if replica.resume_mode == internal::ResumeMode::MemoryRestore {
            let record = self.checkpoint(&replica.artifact_id, sandbox).await?;
            let cpu_template = &active.restore_spec.cpu_template;
            Some(Memory::of_checkpoint(cpu_template, &record))
        } else {
            None
        };
        let start = Restore {
            operation: request_operation,
            room: Room::of(&active.restore_spec.resources),
            virt,
            template_ref: &active.restore_spec.template_ref,
            mounts: active.restore_spec.mounts.as_deref().unwrap_or_default(),
            network: &active.restore_spec.effective_network.required_capabilities,
            rootfs: &policy.rootfs,
            remote_memory: &policy.remote_memory,
            memory,
        }
        .start()?;
        let placer = self.creator().placer().as_ref();
        let mut targets = targets::targets(placer, &view, &start, |node| {
            node.node_id.as_str() != active.owner.node_id
        });
        if targets.is_empty() {
            // The lost node itself, back under another incarnation, takes it where no other can.
            targets = targets::targets(placer, &view, &start, |node| {
                node.instance != active.owner.instance_uid
            });
        }
        if targets.is_empty() {
            return Err(targets::no_target(&placer.node_facts(), virt));
        }
        let digest = SemanticDigest::of_bytes(request_operation.to_string().as_bytes()).to_string();
        let mut tenancy: u64 = active.tenancy.parse().unwrap_or(0);
        let mut expect_artifact = replica.artifact_id.clone();
        let mut replica_of = Some(active.owner.clone());
        let mut resume_mode = replica.resume_mode;
        let mut last = None;
        for target in targets {
            let expect_tenancy = tenancy;
            tenancy = tenancy.saturating_add(1);
            let attempt = OperationId::resume_attempt(request_operation, tenancy);
            let target_key = key_of(&target);
            let now = now_ms(self);
            let lease_until = now.saturating_add(120_000);
            let command =
                internal::AnchorCommand::ResumeAnchorCommand(internal::ResumeAnchorCommand {
                    command: internal::resume_anchor_command::Command::Resume,
                    expect_artifact_id: expect_artifact.clone(),
                    expect_tenancy: expect_tenancy.to_string(),
                    target: target_key.clone(),
                    operation_id: attempt.uuid(),
                    lease_until,
                    replica_of: replica_of.clone(),
                });
            self.store()
                .call::<internal::AnchorWrite>(
                    Method::PUT,
                    &InternalPath::new("/internal/v1/anchors").segment(sandbox),
                    Some(encode("anchor command", &command)?),
                )
                .await?;
            let source = self.ready_source(&expect_artifact, sandbox, None).await?;
            let node = targets::key_of(&target);
            placer.start_sent(&start, &node);
            let restore = internal::NodeRestoreRequest {
                restart_application: None,
                request_id: OperationId::new_create().uuid(),
                operation_id: attempt.uuid(),
                operation_digest: digest.clone(),
                tenant_id: caller.tenant.to_string(),
                tenancy: tenancy.to_string(),
                instance_uid: target.instance,
                execution_id: ExecutionId::resume_execution(attempt).uuid(),
                resume_mode,
                source,
                restore_spec: active.restore_spec.clone(),
                remote_memory: policy.remote_memory.clone(),
                rootfs: policy.rootfs.clone(),
                lease_expires_at: lease_until,
                expires_at: active.expires_at,
                archive_after_secs: crate::pause::own_pause_delay(policy),
                network_authority: network_authority.clone(),
                archive_target: policy.archive_target,
                replica_period_secs: policy.replica_period_secs,
                diagnostics: None,
                expiry: Some(internal::RestoreExpiry::Fresh),
                activation: Some(internal::RestoreActivation::Run),
            };
            let answered = self
                .client()
                .verb::<internal::NodeResumeReady>(
                    &target,
                    Method::POST,
                    &InternalPath::new("/internal/v1/sandboxes")
                        .segment(sandbox)
                        .verb("restore"),
                    Some(encode("restore", &restore)?),
                    nodes::VM_WORK,
                )
                .await;
            placer.start_answered(&start, &node, targets::said(&answered));
            match answered {
                Ok(_) => {
                    let confirm = internal::AnchorCommand::ConfirmAnchorCommand(
                        internal::ConfirmAnchorCommand {
                            command: internal::confirm_anchor_command::Command::Confirm,
                            owner: target_key,
                            tenancy: tenancy.to_string(),
                            operation_id: attempt.uuid(),
                        },
                    );
                    if let Err(error) = self
                        .store()
                        .call::<internal::AnchorWrite>(
                            Method::PUT,
                            &InternalPath::new("/internal/v1/anchors").segment(sandbox),
                            Some(encode("anchor command", &confirm)?),
                        )
                        .await
                    {
                        tracing::warn!(%sandbox, error = %error, "a replica restore's confirm was not written; the settler confirms it");
                    }
                    return Ok(());
                }
                Err(error) if refused_for_good(&error) => {
                    let revert = internal::AnchorCommand::RevertAnchorCommand(
                        internal::RevertAnchorCommand {
                            command: internal::revert_anchor_command::Command::Revert,
                            owner: target_key,
                            tenancy: tenancy.to_string(),
                            operation_id: attempt.uuid(),
                        },
                    );
                    let (_, reverted) = self
                        .store()
                        .call::<internal::AnchorWrite>(
                            Method::PUT,
                            &InternalPath::new("/internal/v1/anchors").segment(sandbox),
                            Some(encode("anchor command", &revert)?),
                        )
                        .await?;
                    // The replica is the archive now: the next target restores it as such.
                    if let internal::SandboxAnchor::ArchivedAnchor(archived) = &reverted.anchor {
                        expect_artifact.clone_from(&archived.artifact_id);
                        tenancy = archived.tenancy.parse().unwrap_or(tenancy);
                        resume_mode = archived.resume_mode;
                    }
                    replica_of = None;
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
}

/// What one advance step came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The recovery settled.
    Settled,
    /// Ask again later.
    Wait,
    /// The next attempt is assigned: go on.
    Next,
}

/// Whether a migration's status is terminal.
pub fn terminal(status: internal::OperationStatus) -> bool {
    matches!(
        status,
        internal::OperationStatus::Completed | internal::OperationStatus::Failed
    )
}

/// Whether `error` of a target asked for `elapsed` to hold a handoff's closure ends the handoff
/// as refused: a refusal no retry mends does at once; an answer a retry may mend, or none, does
/// once `window` is spent.
fn hold_refused(error: &ApiError, elapsed: Duration, window: Duration) -> bool {
    matches!(
        error,
        ApiError::Answered {
            retryable: false,
            ..
        }
    ) || elapsed >= window
}

/// A refusal a node decoded and that no retry mends: the attempt is reverted.
fn refused_for_good(error: &ApiError) -> bool {
    error.peer_code().is_some_and(|code| {
        !matches!(
            code,
            internal::InternalErrorCode::OperationOutcomeAmbiguous
                | internal::InternalErrorCode::CreateOutcomeAmbiguous
                | internal::InternalErrorCode::Internal
        )
    })
}

/// Whether the refusal `error` of `attempt`'s restore leaves the attempt to be asked again: the
/// source's own attempt, the last, refused retryably as `artifact_unavailable` (its restore
/// waits for the image its build makes of the chain its rounds sealed). Its lease bounds the
/// wait: past it, the attempt is fenced and reverted.
fn source_waits(
    recovery: &internal::HandoffRecovery,
    attempt: &internal::HandoffAttempt,
    error: &ApiError,
) -> bool {
    attempt.owner == recovery.source
        && matches!(
            error,
            ApiError::Answered {
                code: internal::InternalErrorCode::ArtifactUnavailable,
                retryable: true,
                ..
            }
        )
}

/// The restore operation of a handoff's `n`-th attempt.
pub fn restore_attempt(migration: OperationId, n: u64) -> OperationId {
    OperationId::resume_attempt(migration, n.saturating_add(1))
}

fn next_tenancy(tenancy: &str) -> String {
    tenancy
        .parse::<u64>()
        .map_or_else(|_| tenancy.to_owned(), |t| t.saturating_add(1).to_string())
}

/// A holder as a handoff's target dials it: the peer endpoint its incarnation registered. A
/// holder that states none is named by its node, which no peer read reaches: the target then
/// reads the closure from the durable origin.
/// The descriptor of a checkpoint only its peers hold (`peers`, else the ones its record
/// names): its root and holders. None where no peer holds it or the record lacks what a
/// restore checks.
fn held_descriptor(
    record: &internal::InternalArtifactRecord,
    peers: Option<&internal::PeerHeld>,
    view: &nodes::NodeView,
) -> Option<internal::HeldArtifactDescriptor> {
    let peers = peers.or(record.held.as_ref())?;
    Some(internal::HeldArtifactDescriptor {
        artifact_id: record.artifact_id.clone(),
        kind: record.kind,
        manifest_digest: record.manifest_digest.clone()?,
        tenant_id: record.tenant_id.clone(),
        compatibility_fingerprint: record.compatibility_fingerprint.clone()?,
        cpu_template: record.cpu_template.clone()?,
        restore_format: record.restore_format.clone()?,
        agent_wire: record.agent_wire.clone()?,
        memory_base: record.memory_base.clone(),
        boot_fingerprint: record.boot_fingerprint.clone()?,
        vcpus: record.vcpus?,
        mem_mib: record.mem_mib?,
        disk_mib: record.disk_mib?,
        root: peers.root.clone(),
        holders: peers
            .holders
            .iter()
            .map(|holder| peer_holder(view, holder))
            .collect(),
        memory_chain: record.memory_chain.clone(),
        rootfs_chain: record.rootfs_chain.clone(),
    })
}

/// The target of the migration a round names, where the caller is its source and it has not
/// ended.
fn round_target(
    operation: &internal::InternalOperationView,
    caller: &internal::NodeInstanceKey,
    request: &internal::HandoffRoundRequest,
) -> Result<internal::NodeInstanceKey> {
    if operation.kind != internal::OperationKind::Migrate
        || operation.sandbox_id.as_deref() != Some(request.sandbox_id.as_str())
    {
        return Err(ApiError::refused(
            PublicCode::NotFound,
            "no such migration of the sandbox",
        ));
    }
    let plan = operation.coordinator_plan.as_ref();
    if plan.and_then(|plan| plan.source_node.as_ref()) != Some(caller) {
        return Err(ApiError::refused(
            PublicCode::Forbidden,
            "the caller is not the migration's source",
        ));
    }
    if terminal(operation.status) {
        return Err(conflict("the migration has ended"));
    }
    plan.and_then(|plan| plan.target_node.clone())
        .ok_or_else(|| conflict("the migration has no target"))
}

/// The target's fetch of a round: the source its one holder, until the round's deadline, the
/// migration's and at most 20 s from `now`.
fn round_prefetch(
    request: &internal::HandoffRoundRequest,
    source: internal::PeerHolder,
    operation: &internal::InternalOperationView,
    now: u64,
) -> Result<internal::NodeArtifactPrefetchRequest> {
    let ceiling = now.saturating_add(u64::try_from(ROUND_FETCH.as_millis()).unwrap_or(u64::MAX));
    let migration = operation
        .deadline
        .and_then(|deadline| u64::try_from(deadline).ok())
        .unwrap_or(u64::MAX);
    let deadline_at = request.deadline_at.min(migration).min(ceiling);
    if deadline_at <= now {
        return Err(conflict("the round's deadline passed"));
    }
    Ok(internal::NodeArtifactPrefetchRequest {
        migration_id: request.migration_id,
        sandbox_id: request.sandbox_id.clone(),
        memory_chain: request.memory_chain.clone(),
        holders: vec![source],
        deadline_at,
        rootfs_chain: request.rootfs_chain.clone(),
        rootfs_base: request.rootfs_base.clone(),
    })
}

/// The most holders a closure's peers name.
const MOST_HOLDERS: usize = 16;

/// Names `holder` among the `peers` that hold a closure, once: a handoff's target holds it from
/// before the commit, so a later candidate imports it though the source is gone.
fn add_holder(peers: &mut internal::PeerHeld, holder: &internal::NodeInstanceKey) {
    if !peers.holders.contains(holder) && peers.holders.len() < MOST_HOLDERS {
        peers.holders.push(holder.clone());
    }
}

/// Leaves out of `holders` the `node` they are named to, which reads nothing from itself; a
/// list of itself alone stays as it is.
fn leave_out_itself(holders: &mut Vec<internal::PeerHolder>, node: &NodeEntry) {
    let itself = |holder: &internal::PeerHolder| {
        holder.instance.node_id == node.node_id.as_str()
            && holder.instance.instance_uid == node.instance
    };
    if !holders.iter().all(itself) {
        holders.retain(|holder| !itself(holder));
    }
}

fn peer_holder(view: &nodes::NodeView, holder: &internal::NodeInstanceKey) -> internal::PeerHolder {
    let stated = agentrun_identity::NodeId::parse(&holder.node_id)
        .ok()
        .and_then(|node| view.get(&node).cloned())
        .filter(|entry| entry.instance == holder.instance_uid)
        .and_then(|entry| entry.peer.clone());
    match stated {
        Some(peer) => internal::PeerHolder {
            instance: holder.clone(),
            endpoint_id: peer.endpoint_id,
            direct_addresses: peer.direct_addresses,
        },
        None => internal::PeerHolder {
            instance: holder.clone(),
            endpoint_id: holder.node_id.clone(),
            direct_addresses: Vec::new(),
        },
    }
}

#[cfg(test)]
#[path = "migration.test.rs"]
mod tests;

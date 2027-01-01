//! Migrations: their acceptance, their start, their rounds and their end without a move.
//!
//! - **A migration** (`POST /internal/v1/migrations`, the migrator's): the owner is resolved,
//!   a target placed (never the source; an explicit target where the request names one), and a
//!   `migrate` operation that records both nodes is written under the operation the key derives;
//!   the answer is `202` and a task starts it. The task reads what may fail, asks the target to
//!   hold the guest's room, then sends the source the pause that carries the handoff plan. A
//!   refusal or no answer of the hold ends the migration as `no_target`, and no pause is sent; a
//!   refused pause ends it with the pause's reason and gives the room back; a source that restarts
//!   is sent its pause again for 30 s. The source commits the handoff itself.
//! - **A lost start.** The task lives in one replica, and the plan in the operation. A repeat of
//!   the key starts an unfinished migration again at any replica, and so does an advance of one
//!   that did not commit within 30 s. The target knows the hold by the migration, and the source
//!   the pause by an operation derived from it, so that a second start does no more than the first.
//! - **A round** (`archives:handoff-round`, the source's): the caller must be the plan's source
//!   and the migration not ended; the target is asked to fetch the round from the source as its
//!   peer (`artifacts/{id}:prefetch`), within 20 s and the round's deadline, and its answer is the
//!   round's.
//!
//! What follows a source's commit is in [`crate::handoff`].

use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::GuestOperation;
use agentrun_cp_placement::planner::Start;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use axum::http::Method;

use crate::config::MigrationSettings;
use crate::error::{ApiError, Result};
use crate::handoff::restore_attempt;
use crate::nodes::{self, NodeEntry};
use crate::owner::Resolved;
use crate::policy::TenantCaller;
use crate::registry::Incarnation;
use crate::restores::RestorePolicy;
use crate::service::ApiService;
use crate::sources::{key_of, peer_holder};
use crate::store::encode;
use crate::targets::{self, Memory, Restore, Room};

/// The bound of one call to a node of a migration.
const NODE_CALL: Duration = Duration::from_secs(20);

/// How long a source that began nothing of its handoff may take to come back: a restart of its
/// control process takes seconds.
const SOURCE_RETURNS: Duration = Duration::from_secs(30);

/// The wait before a source that began nothing is sent its handoff again.
const SOURCE_RETRY_EVERY: Duration = Duration::from_millis(500);

/// How long after its acceptance a migration that did not commit is started again, where nobody
/// says that its start is under way: a guest that moves in rounds may take as long.
const START_LOST_AFTER_MS: i64 = 30_000;

/// How often the end of a migration is sent to a store that does not take it, and the first pause
/// in between, which doubles.
const END_SENDS: usize = 5;
const END_AGAIN: Duration = Duration::from_millis(200);

/// The longest a round's fetch on the target runs.
pub const ROUND_FETCH: Duration = Duration::from_secs(20);

fn now_ms(service: &ApiService) -> i64 {
    i64::try_from(service.clock().unix_ms()).unwrap_or(i64::MAX)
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

/// What the start of a migration needs.
struct Planned {
    operation: OperationId,
    sandbox: SandboxId,
    policy: Arc<internal::TenantPolicy>,
    source: Arc<NodeEntry>,
    target: Arc<NodeEntry>,
    /// The start the target holds room for.
    start: Start,
    record: Arc<internal::NodeSandboxRecord>,
    running: bool,
    on_timeout: internal::HandoffOnTimeout,
    settings: MigrationSettings,
}

/// Why a migration moves nothing.
struct Unmoved {
    reason: internal::MigrationReason,
    /// Where the sandbox is, where that is known.
    outcome: Option<internal::HandoffOutcome>,
    message: String,
}

impl Unmoved {
    fn new(reason: internal::MigrationReason, message: impl Into<String>) -> Self {
        Unmoved {
            reason,
            outcome: None,
            message: message.into(),
        }
    }

    fn at_source(self, running: bool) -> Self {
        Unmoved {
            outcome: Some(match running {
                true => internal::HandoffOutcome::RunningOnSource,
                false => internal::HandoffOutcome::PausedOnSource,
            }),
            ..self
        }
    }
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
            self.start_again(&existing);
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
        crate::data_disk::may_move(&record)?;
        crate::guests::admit(source.guests, GuestOperation::Archive)?;
        let running = match record.state {
            internal::NodeSandboxLifecycle::Running => true,
            internal::NodeSandboxLifecycle::PausedLocalReady => false,
            other => {
                return Err(conflict(format!(
                    "the sandbox is {other:?}: only a running or paused sandbox moves"
                )));
            }
        };
        let start = start_of(operation, &source, &record, &caller.policy);
        let target = match &start {
            Ok(start) => self
                .migration_target(&source, start, request.target_node_id.as_deref())
                .ok_or_else(|| {
                    Unmoved::new(
                        internal::MigrationReason::NoTarget,
                        "no other node that a peer can read from has room for the sandbox",
                    )
                }),
            // Its memory runs on no node of the tenant's kind.
            Err(error) => Err(Unmoved::new(
                internal::MigrationReason::Unmovable,
                error.to_string(),
            )),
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
                target_node: target.as_ref().ok().map(|target| key_of(target)),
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
        let (target, start) = match (target, start) {
            (Ok(target), Ok(start)) => (target, start),
            (Err(unmoved), _) => {
                let unmoved = unmoved.at_source(running);
                return Ok(view_of(&self.unmoved(operation, &unmoved).await?));
            }
            (Ok(_), Err(error)) => return Err(error),
        };
        let planned = Planned {
            operation,
            sandbox,
            policy: Arc::clone(&caller.policy),
            source,
            target,
            start,
            record,
            running,
            on_timeout,
            settings,
        };
        self.start_in_task(&created, Some(planned));
        Ok(view_of(&created))
    }

    /// Has a task start the migration `view`, unless one does. `planned` is what its acceptance
    /// found out.
    fn start_in_task(
        self: &Arc<Self>,
        view: &internal::InternalOperationView,
        planned: Option<Planned>,
    ) {
        let (_, Some(leader)) = self.starts().attend(view.operation_id) else {
            return;
        };
        let (service, view) = (Arc::clone(self), view.clone());
        tokio::spawn(agentrun_telemetry::with_request_id(
            agentrun_telemetry::request_id_or_new(),
            async move {
                let planned = match planned {
                    Some(planned) => Ok(Some(planned)),
                    None => service.planned_again(&view).await,
                };
                match planned {
                    Ok(Some(planned)) => service.run_migration(&planned).await,
                    Ok(None) => {}
                    Err(error) => {
                        tracing::info!(migration = %view.operation_id, %error, "a migration was not started again yet");
                    }
                }
                leader.complete(());
            },
        ));
    }

    /// Starts the migration `view` again: its replica may have stopped before the source heard of
    /// it. The target and the source know both calls by the migration, so that a second start does
    /// no more than the first. One that has not the time any more is left to its deadline.
    fn start_again(self: &Arc<Self>, view: &internal::InternalOperationView) {
        if terminal(view.status) || crate::handoff::has_committed(view) {
            return;
        }
        let stop_timeout = self
            .migration_settings()
            .map_or(0, |s| s.stop_timeout_secs.saturating_mul(1_000));
        let stop_timeout = i64::try_from(stop_timeout).unwrap_or(i64::MAX);
        let last = view
            .deadline
            .unwrap_or(i64::MAX)
            .saturating_sub(stop_timeout);
        if now_ms(self) < last {
            self.start_in_task(view, None);
        }
    }

    /// [`Self::start_again`] of a migration that did not commit though it had the time to.
    pub(crate) fn start_if_lost(self: &Arc<Self>, view: &internal::InternalOperationView) {
        let plan = view.coordinator_plan.as_ref();
        let accepted_at = plan.and_then(|plan| i64::try_from(plan.accepted_at).ok());
        let age = now_ms(self).saturating_sub(accepted_at.unwrap_or(0));
        if age >= START_LOST_AFTER_MS {
            self.start_again(view);
        }
    }

    /// What the start of the accepted migration `view` needs, read again: its plan names the two
    /// nodes, and all else may have changed. None where there is nothing to start (any more).
    async fn planned_again(
        self: &Arc<Self>,
        view: &internal::InternalOperationView,
    ) -> Result<Option<Planned>> {
        let settings = self.migration_settings().ok_or_else(no_settings)?;
        let operation = OperationId::from_uuid(view.operation_id);
        let plan = view.coordinator_plan.as_ref();
        let sandbox = view.sandbox_id.as_deref();
        let (Some(plan), Some(sandbox)) = (plan, sandbox.and_then(|id| SandboxId::parse(id).ok()))
        else {
            return Ok(None);
        };
        let from = plan.source_node.as_ref();
        let tenant = sandbox.tenant();
        let resolved = self.owner().resolve(tenant, sandbox, nodes::FAST).await;
        let elsewhere =
            |message: &str| Unmoved::new(internal::MigrationReason::OperationInFlight, message);
        let unmoved = match resolved {
            Ok(Resolved::Node { node, record }) if Some(&key_of(&node)) == from => {
                let running = match record.state {
                    internal::NodeSandboxLifecycle::Running => true,
                    internal::NodeSandboxLifecycle::PausedLocalReady => false,
                    internal::NodeSandboxLifecycle::TerminalLocal => {
                        let ended = "the sandbox ended before it moved";
                        let reason = internal::MigrationReason::SandboxEnded;
                        self.end_start(operation, &Unmoved::new(reason, ended))
                            .await;
                        return Ok(None);
                    }
                    // The source works on it, for this migration or for its tenant.
                    _ => return Ok(None),
                };
                let policy = self.creator().tenant_policy(tenant)?;
                match self
                    .target_again(plan, operation, &node, &record, &policy)
                    .await?
                {
                    Ok(None) => return Ok(None),
                    Ok(Some((target, start))) => {
                        return Ok(Some(Planned {
                            operation,
                            sandbox,
                            policy,
                            source: node,
                            target,
                            start,
                            record,
                            running,
                            on_timeout: plan
                                .migration_on_timeout
                                .unwrap_or(internal::HandoffOnTimeout::Abort),
                            settings,
                        }));
                    }
                    Err(unmoved) => unmoved.at_source(running),
                }
            }
            Ok(Resolved::Node { .. } | Resolved::Restoring(_)) => {
                elsewhere("the sandbox is no longer on the node that the migration takes it from")
            }
            Ok(Resolved::Archived(_)) => elsewhere("the sandbox was archived before it moved"),
            Err(error)
                if matches!(
                    error.public_code(OperationKind::Other),
                    PublicCode::NotFound | PublicCode::Gone
                ) =>
            {
                Unmoved::new(internal::MigrationReason::SandboxEnded, error.to_string())
            }
            Err(error) => return Err(error),
        };
        self.end_start(operation, &unmoved).await;
        Ok(None)
    }

    /// The target that `plan` names, and the start it is asked room for. None where this replica
    /// cannot tell yet.
    async fn target_again(
        &self,
        plan: &internal::CoordinatorPlan,
        operation: OperationId,
        source: &NodeEntry,
        record: &internal::NodeSandboxRecord,
        policy: &internal::TenantPolicy,
    ) -> Result<std::result::Result<Option<(Arc<NodeEntry>, Start)>, Unmoved>> {
        let no_target = |message| Unmoved::new(internal::MigrationReason::NoTarget, message);
        // One that was accepted without a target was to end at once.
        let Some(target) = &plan.target_node else {
            return Ok(Err(no_target("no other node has room for the sandbox")));
        };
        let start = match start_of(operation, source, record, policy) {
            Ok(start) => start,
            Err(error) => {
                let reason = internal::MigrationReason::Unmovable;
                return Ok(Err(Unmoved::new(reason, error.to_string())));
            }
        };
        Ok(match self.owner().registry().incarnation(target).await {
            Incarnation::Callable(target) => Ok(Some((target, start))),
            Incarnation::Withdrawn => Err(no_target("the migration's target is gone")),
            Incarnation::NotCallable | Incarnation::Unknown => Ok(None),
        })
    }

    /// The node that takes `start` from `source`: the one the migrator `asked` for, or the best of
    /// the nodes that can. The closure moves between the two nodes' peer endpoints, so neither may
    /// lack one.
    fn migration_target(
        &self,
        source: &NodeEntry,
        start: &Start,
        asked: Option<&str>,
    ) -> Option<Arc<NodeEntry>> {
        source.peer.as_ref()?;
        let (view, placer) = (self.nodes().view(), self.creator().placer().as_ref());
        let other = |node: &NodeEntry| node.node_id != source.node_id && node.peer.is_some();
        // A node the migrator names is asked whatever room its facts state: its own ledger
        // decides. What the node is, is no question of room: it would only refuse.
        if let Some(asked) = asked {
            let facts = placer.node_facts();
            let virt = start.constraints().virt;
            let mut named = view.nodes().filter(|node| {
                other(node)
                    && node.node_id.as_str() == asked
                    && targets::can_take(node, &facts, virt, start)
            });
            return named.next().cloned();
        }
        let targets = targets::targets(placer, &view, start, other);
        targets.into_iter().next()
    }

    /// Starts a migration: the target holds room, then the source is sent its handoff, which it
    /// commits itself. Whatever ends the start before that ends the migration.
    async fn run_migration(self: &Arc<Self>, p: &Planned) {
        if let Err(unmoved) = self.hand_off(p).await {
            tracing::info!(sandbox = %p.sandbox, source = %p.source.node_id, target = %p.target.node_id, reason = ?unmoved.reason, message = %unmoved.message, "a migration moves nothing");
            let unmoved = unmoved.at_source(p.running);
            self.end_start(p.operation, &unmoved).await;
        }
    }

    async fn hand_off(&self, p: &Planned) -> std::result::Result<(), Unmoved> {
        let s = &p.settings;
        let policy = &p.policy;
        // What may fail is read before the target holds anything for the migration.
        let tenant = p.sandbox.tenant();
        let network_authority =
            (self.creator().network_authority(tenant, policy).await).map_err(|error| {
                let reason = internal::MigrationReason::StoreUnavailable;
                Unmoved::new(reason, error.to_string())
            })?;
        let (placer, node) = (self.creator().placer(), targets::key_of(&p.target));
        placer.start_sent(&p.start, &node);
        let held = self.hold_room(p).await;
        placer.start_answered(&p.start, &node, targets::said(&held));
        held.map_err(|error| {
            let message = format!("the target did not hold room: {error}");
            Unmoved::new(internal::MigrationReason::NoTarget, message)
        })?;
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
        let restore = RestorePolicy::of(policy);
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
                archive_after_secs: restore.archive_after_secs,
                archive_target: restore.archive_target,
                replica_period_secs: restore.replica_period_secs,
                diagnostics: None,
            },
        };
        let request = internal::NodePauseRequest {
            mutation: internal::NodeMutationRequest {
                request_id: OperationId::new_create().uuid(),
                operation_id: pause.uuid(),
                operation_digest: digest,
                tenant_id: tenant.to_string(),
            },
            kind: internal::PauseKind::Memory,
            retention: internal::PauseRetention::NodeLocal,
            reuse: None,
            archive_after_secs: None,
            tenant_delay: None,
            archive_target: Some(policy.archive_target),
            memory_compression: None,
            handoff: Some(plan),
            hook_timeout_ms: None,
            drop_page_cache: None,
        };
        let request = encode("handoff pause", &request)
            .map_err(|e| Unmoved::new(internal::MigrationReason::SourceFailed, e.to_string()))?;
        self.send_handoff(p, request).await.map_err(|refused| {
            let reason = match refused.peer_code() {
                Some(internal::InternalErrorCode::LifecycleConflict) => {
                    internal::MigrationReason::OperationInFlight
                }
                Some(internal::InternalErrorCode::NotFound) => {
                    internal::MigrationReason::SandboxEnded
                }
                Some(internal::InternalErrorCode::UnsupportedCombination) => {
                    internal::MigrationReason::Unmovable
                }
                // No answer: the pause may run. Failing the migration makes the source's commit
                // answer `superseded`, which rolls it back.
                _ => internal::MigrationReason::SourceFailed,
            };
            Unmoved::new(reason, refused.to_string())
        })
    }

    /// Has the target hold what the sandbox needs there: its size, a place at the server of each
    /// of its mounts, and the images of its toolkits and exports.
    async fn hold_room(&self, p: &Planned) -> Result<()> {
        let s = &p.settings;
        let mounts = targets::mount_demands(p.record.mounts.as_deref().unwrap_or_default());
        let mounts: std::collections::HashMap<_, _> = (mounts.into_iter())
            .map(|demand| (demand.provider, demand.count))
            .collect();
        let toolkits = images_of(&p.record);
        let hold = internal::NodeInboundHoldRequest {
            migration_id: p.operation.uuid(),
            template_ref: p.record.template_ref.clone(),
            resources: p.record.resources.clone(),
            egress_mode: internal::EgressMode::Native,
            ceiling_secs: u32::try_from(s.deadline_secs.saturating_add(s.hold_margin_secs))
                .unwrap_or(u32::MAX),
            mounts: Some(mounts).filter(|mounts| !mounts.is_empty()),
            toolkit_images: Some(toolkits).filter(|toolkits| !toolkits.is_empty()),
        };
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(p.sandbox)
            .verb("hold-inbound");
        let body = Some(encode("inbound hold", &hold)?);
        self.client()
            .verb::<internal::NodeInboundHoldResult>(
                &p.target,
                Method::POST,
                &path,
                body,
                NODE_CALL,
            )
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
            // One whose answer was lost knows the pause again by its operation.
            let again = error.never_began() || error.is_unreachable();
            if !again || began.elapsed() + SOURCE_RETRY_EVERY > SOURCE_RETURNS {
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

    /// Gives back the room that `target` holds for `migration`; its ceiling does too.
    pub(crate) async fn release_inbound(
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
    /// holds; an ended one stays as it ended. `node` is the one that says so, which the store asks
    /// to be a side of the migration.
    pub async fn fail_migration(
        self: &Arc<Self>,
        operation: OperationId,
        reason: internal::MigrationReason,
        outcome: Option<internal::HandoffOutcome>,
        message: &str,
        node: Option<internal::NodeInstanceKey>,
    ) -> Result<internal::InternalOperationView> {
        let body = internal::MigrationFailureRequest {
            caller: node,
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

    async fn unmoved(
        self: &Arc<Self>,
        operation: OperationId,
        unmoved: &Unmoved,
    ) -> Result<internal::InternalOperationView> {
        let (reason, outcome) = (unmoved.reason, unmoved.outcome);
        self.fail_migration(operation, reason, outcome, &unmoved.message, None)
            .await
    }

    /// Ends a migration whose start came to nothing, though the store may not answer now. One that
    /// stays open is found again by its next advance.
    async fn end_start(self: &Arc<Self>, operation: OperationId, unmoved: &Unmoved) {
        let mut pause = END_AGAIN;
        for _ in 0..END_SENDS {
            match self.unmoved(operation, unmoved).await {
                Ok(_) => return,
                Err(error) => {
                    tracing::info!(migration = %operation.uuid(), %error, "the end of a migration was not written");
                    if error.is_final() {
                        return;
                    }
                }
            }
            tokio::time::sleep(pause).await;
            pause *= 2;
        }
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
        Ok(view_of(&self.migration_operation(id).await?))
    }

    pub(crate) async fn migration_operation(
        &self,
        id: agentrun_identity::Uuid,
    ) -> Result<internal::InternalOperationView> {
        self.store()
            .operation(id)
            .await?
            .filter(|view| view.kind == internal::OperationKind::Migrate)
            .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such migration"))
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
                None,
            )
            .await?;
        Ok(view_of(&view))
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

    /// The record of a checkpoint the store holds.
    pub(crate) async fn checkpoint(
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
}

/// What the target of a move is asked to take: the sandbox of `record`, which runs on `source`.
fn start_of(
    operation: OperationId,
    source: &NodeEntry,
    record: &internal::NodeSandboxRecord,
    policy: &internal::TenantPolicy,
) -> Result<Start> {
    Restore {
        operation,
        room: Room::of(&record.resources),
        virt: crate::policy::virt_of(policy),
        template_ref: &record.template_ref,
        mounts: record.mounts.as_deref().unwrap_or_default(),
        network: &record.effective_network.required_capabilities,
        rootfs: &policy.rootfs,
        remote_memory: &policy.remote_memory,
        memory: Some(Memory::of_running(record, source)),
    }
    .start()
}

/// Whether a migration's status is terminal.
pub fn terminal(status: internal::OperationStatus) -> bool {
    matches!(
        status,
        internal::OperationStatus::Completed | internal::OperationStatus::Failed
    )
}

/// The target of the migration a round names, where the caller is its source, the round's capture
/// is of the sandbox's tenant, and the migration has not ended.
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
    let owner = ArtifactId::parse(&request.artifact_id).map(|artifact| artifact.tenant());
    if owner.ok()
        != SandboxId::parse(&request.sandbox_id)
            .ok()
            .map(|s| s.tenant())
    {
        return Err(ApiError::refused(
            PublicCode::Forbidden,
            "the round's artifact is not of the sandbox's tenant",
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
        rootfs_drive: request.rootfs_drive,
    })
}

/// The images a sandbox reads where it runs: those of its toolkit mounts and of its exports, each
/// once.
fn images_of(record: &internal::NodeSandboxRecord) -> Vec<internal::PushedToolkit> {
    let mounts = record.toolkit_mounts.iter().flatten();
    let mounts = mounts.map(|mount| (&mount.digest, mount.size_bytes, &mount.copy));
    let exports = record.exports.iter().flatten();
    let exports = exports.map(|export| (&export.digest, export.size_bytes, &export.copy));
    let mut images: Vec<internal::PushedToolkit> = Vec::new();
    for (digest, size_bytes, copy) in mounts.chain(exports) {
        if !images.iter().any(|image| image.digest == *digest) {
            images.push(internal::PushedToolkit {
                digest: digest.clone(),
                size_bytes,
                copy: copy.clone(),
            });
        }
    }
    images
}

#[cfg(test)]
#[path = "migration.test.rs"]
mod tests;

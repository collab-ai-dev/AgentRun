//! The internal routes: the calls nodes make to the cell (with their identity token), the public
//! ingress's reads (data plane), the metrics scrape, the operators' and services' routes. Each takes
//! a token of its own role; an error answers the internal error body.

use agentrun_identity::{InstanceId, NodeId, NodeTag, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::validate::Validated;
use agentrun_metrics::TextEncoder;
use agentrun_scheduling::NodeKey;
use axum::Router;
use axum::extract::{Extension, Path, State as Axum};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::gate::{REGISTER, node_gate, role_gate};
use super::query::{only, pairs};
use super::{State, internal_respond, split_verb};
use crate::answer::{Answer, decode_internal};
use crate::body::Received;
use crate::error::{AnsweredSnafu, ApiError, Result};
use crate::keyring::Role;
use crate::registry::Registered;
use crate::store::{decode_reply, encode, refusal_of};
use agentrun_error::{OperationKind, PublicCode};

/// The internal routes, one router for each set of callers: a route is admitted by the router it
/// stands in, before its body is read. A route stands in one of them.
pub fn internal_router(state: &State) -> Router<State> {
    let roles = |roles: &'static [Role]| {
        axum::middleware::from_fn_with_state((state.clone(), roles), role_gate)
    };
    let nodes = Router::new()
        .route(REGISTER, post(register))
        .route("/internal/v1/archives:commit", post(archive_commit))
        .route("/internal/v1/archives:handoff", post(archive_handoff))
        .route("/internal/v1/archives:abandon", post(archive_abandon))
        .route("/internal/v1/archives:fail", post(archive_fail))
        .route(
            "/internal/v1/archives:handoff-round",
            post(archive_handoff_round),
        )
        .route("/internal/v1/replicas:commit", post(replica_commit))
        .route(
            "/internal/v1/disk-versions:commit",
            post(disk_version_commit),
        )
        .route(
            "/internal/v1/disk-versions:report",
            post(disk_version_report),
        )
        .route(
            "/internal/v1/disk-versions:roster",
            post(disk_version_roster),
        )
        .route("/internal/v1/replicas:release", post(replica_release))
        .route("/internal/v1/runs:ended", post(run_ended))
        .route("/internal/v1/kept-copies:check", post(kept_copy))
        .route(
            "/internal/v1/artifacts/ranges:discover",
            post(ranges_discover),
        )
        .route(
            "/internal/v1/origins/{origin_id}/copies:present",
            post(copies_present),
        )
        .route(
            "/internal/v1/origins/{origin_id}/copies:missing",
            post(copies_missing),
        )
        .route(
            "/internal/v1/nodes/network-policy-catalog:sync",
            post(policy_sync),
        )
        .route(
            "/internal/v1/nodes/network-policy-content:read",
            post(policy_content),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            node_gate,
        ));
    let scraper = Router::new()
        .route("/internal/v1/metrics", get(metrics))
        .route_layer(roles(&[Role::MetricsScraper]));
    let data_plane = Router::new()
        .route("/internal/v1/data-plane/nodes", get(data_plane_nodes))
        .route(
            "/internal/v1/data-plane/sandboxes/{sandbox_id}/owner",
            get(data_plane_owner),
        )
        .route_layer(roles(&[Role::DataPlane]));
    let warm_controller = Router::new()
        .route("/internal/v1/warm-stock:resolve", post(warm_resolve))
        .route("/internal/v1/warm-stock:create", post(warm_create))
        .route("/internal/v1/warm-stock:list", post(warm_list))
        .route("/internal/v1/warm-stock:kill", post(warm_kill))
        .route_layer(roles(&[Role::WarmController]));
    let migrator = Router::new()
        .route("/internal/v1/migrations", post(start_migration))
        .route("/internal/v1/sandboxes/{segment}", post(recover))
        .route("/internal/v1/nodes:heard", post(nodes_heard))
        .route_layer(roles(&[Role::Migrator]));
    let migrator_or_operator = Router::new()
        .route(
            "/internal/v1/migrations/{segment}",
            get(get_migration).post(migration_verb),
        )
        .route("/internal/v1/evacuations", post(start_evacuation))
        .route(
            "/internal/v1/evacuations/{segment}",
            get(get_evacuation).post(cancel_evacuation),
        )
        .route_layer(roles(&[Role::Migrator, Role::Operator]));
    nodes
        .merge(scraper)
        .merge(data_plane)
        .merge(warm_controller)
        .merge(migrator)
        .merge(migrator_or_operator)
}

fn not_offered(what: &str) -> ApiError {
    ApiError::refused(
        PublicCode::UnsupportedCombination,
        format!("{what} is not offered by this cell"),
    )
}

async fn metrics(Axum(s): Axum<State>) -> Response {
    s.auth.policies().note_age();
    s.service.owner().note_directory();
    let text = TextEncoder::encode_to_string(s.registry);
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; version=0.0.4"),
        )],
        text,
    )
        .into_response()
}

async fn data_plane_nodes(Axum(s): Axum<State>) -> Response {
    let view = s.nodes.view();
    let mut nodes: Vec<internal::DataPlaneNode> = view
        .nodes()
        .map(|node| internal::DataPlaneNode {
            node_tag: node.tag.to_string(),
            data_plane_address: node.data_plane_address.clone(),
        })
        .collect();
    nodes.sort_by(|a, b| a.node_tag.cmp(&b.node_tag));
    internal_respond(Answer::ok(&internal::DataPlaneNodeTable { nodes }))
}

/// The nodes that one owner question may name.
const MAX_NOT_HERE: usize = 8;

/// The nodes a proxy asked in vain, as its owner question names them.
fn not_here(uri: &Uri) -> Result<Vec<NodeTag>> {
    let pairs = pairs(uri.query())?;
    only(&pairs, &["not_here"])?;
    let refused = |why: &str| ApiError::refused(PublicCode::InvalidRequest, why);
    if pairs.len() > MAX_NOT_HERE {
        return Err(refused("the query names more than 8 nodes"));
    }
    pairs
        .iter()
        .map(|(_, tag)| NodeTag::parse(tag).map_err(|_| refused("not_here is not a node tag")))
        .collect()
}

async fn data_plane_owner(Axum(s): Axum<State>, Path(id): Path<String>, uri: Uri) -> Response {
    internal_respond(
        async {
            let sandbox = SandboxId::parse(&id)
                .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such sandbox"))?;
            Answer::ok(
                &s.service
                    .data_plane_owner(sandbox, &not_here(&uri)?)
                    .await?,
            )
        }
        .await,
    )
}

/// The admitted incarnation of the node a request's identity token proves.
fn caller_of(s: &State, node: &NodeId) -> Result<internal::NodeInstanceKey> {
    let instance = s.client.admissions().instance(node).ok_or_else(|| {
        ApiError::refused(
            PublicCode::Forbidden,
            "the node has no admitted incarnation",
        )
    })?;
    Ok(internal::NodeInstanceKey {
        node_id: node.to_string(),
        instance_uid: instance,
    })
}

/// Tells a node whose registration the store lost to register again. Every other node goes on: one
/// whose incarnation was withdrawn would register in vain, again and again.
async fn known(s: &State, node: &NodeId) -> Result<()> {
    let caller = caller_of(s, node)?;
    let registry = s.service.owner().registry();
    match registry.registered(node, caller.instance_uid).await {
        Registered::No => AnsweredSnafu {
            peer: crate::Peer::Store,
            code: internal::InternalErrorCode::NodeRegistrationRequired,
            message: "the store holds no registration of this incarnation",
            detail: None,
            retryable: false,
            retry_after: None,
        }
        .fail(),
        Registered::Yes | Registered::Withdrawn | Registered::Behind => Ok(()),
    }
}

/// What a node is answered to a commit. A commit is never held up for the registry: only where it
/// is refused may that be the reason.
async fn committed(s: &State, node: &NodeId, answer: Result<Answer>) -> Result<Answer> {
    if matches!(
        answer,
        Err(ApiError::Answered {
            peer: crate::Peer::Store,
            ..
        })
    ) {
        known(s, node).await?;
    }
    answer
}

/// Relays a body to the store and answers the store's model.
async fn relay<T: Validated + DeserializeOwned + Serialize>(
    s: &State,
    method: Method,
    path: &InternalPath,
    body: Option<Vec<u8>>,
) -> Result<Answer> {
    let reply = s.store.send(method, path, body).await?;
    if !reply.status.is_success() {
        return Err(refusal_of(crate::Peer::Store, &reply));
    }
    let model: T = decode_reply(crate::Peer::Store, &reply)?;
    Answer::json(reply.status, &model)
}

async fn register(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let request: internal::NodeRegistrationRequest = decode_internal("registration", body)?;
            if request.instance.node_id != node.as_str() {
                return Err(ApiError::refused(
                    PublicCode::Forbidden,
                    "the registration names another node",
                ));
            }
            if s.client.admissions().instance(&node) != Some(request.instance.instance_uid) {
                return Err(ApiError::refused(
                    PublicCode::Forbidden,
                    "the incarnation is not admitted",
                ));
            }
            NodeTag::parse(&request.node_tag).map_err(|e| {
                ApiError::refused(PublicCode::InvalidRequest, format!("node_tag: {e}"))
            })?;
            s.node_addresses.check(&request)?;
            if request.beat_interval_secs == 0
                || request.beat_interval_secs.saturating_mul(3) > s.placement_max_staleness_secs
            {
                return Err(ApiError::refused(
                    PublicCode::InvalidRequest,
                    format!(
                        "three beats of {} s exceed the placement freshness window of {} s",
                        request.beat_interval_secs, s.placement_max_staleness_secs
                    ),
                ));
            }
            let now = i64::try_from(s.service.clock().unix_ms()).unwrap_or(i64::MAX);
            let record = internal::NodeRecord {
                instance: request.instance,
                node_tag: request.node_tag,
                control_address: request.control_address,
                data_plane_address: request.data_plane_address,
                fact_address: request.fact_address,
                admitted: true,
                beat_interval_secs: request.beat_interval_secs,
                updated_at: now,
                catalog: request.catalog,
                capabilities: request.capabilities,
                allocatable: request.allocatable,
                network: request.network,
                cpu: request.cpu,
                restore_format: request.restore_format,
                remote_memory: request.remote_memory,
                rootfs: request.rootfs,
                peer: request.peer,
            };
            let stored = s.store.register_node(&record).await?;
            // The feed may be held back by another writer of the store.
            s.nodes.learn(stored);
            let (_, decided): (_, internal::CondemnationList) = s
                .store
                .call(
                    Method::GET,
                    &InternalPath::new("/internal/v1/decided-condemnations"),
                    None,
                )
                .await?;
            Answer::ok(&internal::NodeRegistrationAccepted {
                view_epoch: s.nodes.view().revision(),
                condemnations: decided.condemnations,
            })
        }
        .await,
    )
}

async fn archive_commit(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let commit: internal::ArchiveCommitRequest = decode_internal("archive commit", body)?;
            let wrapped = internal::StoreArchiveCommit {
                caller: caller_of(&s, &node)?,
                commit,
            };
            let answer = relay::<internal::ArchiveCommitAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/archives/commits"),
                Some(encode("archive commit", &wrapped)?),
            )
            .await;
            committed(&s, &node, answer).await
        }
        .await,
    )
}

/// A node asks whether a durable version fits, or records it: the store judges the node's word
/// that the version's sandbox was born on it.
async fn disk_version_commit(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let commit: internal::DiskVersionCommitRequest =
                decode_internal("disk version commit", body)?;
            let wrapped = internal::StoreDiskVersionCommit {
                caller: caller_of(&s, &node)?,
                commit,
            };
            let answer = relay::<internal::DiskVersionCommitAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/disk-versions/commits"),
                Some(encode("disk version commit", &wrapped)?),
            )
            .await;
            committed(&s, &node, answer).await
        }
        .await,
    )
}

/// A node tells what changed of the disk versions of its sandboxes.
async fn disk_version_report(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let report: internal::DiskVersionReport = decode_internal("disk version report", body)?;
            let wrapped = internal::StoreDiskVersionReport::new(caller_of(&s, &node)?, report);
            let answer = relay::<internal::DiskVersionReportAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/disk-version-index/reports"),
                Some(encode("disk version report", &wrapped)?),
            )
            .await;
            committed(&s, &node, answer).await
        }
        .await,
    )
}

/// A node names the sandboxes that it has disk versions of, a page at a time.
async fn disk_version_roster(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let roster: internal::DiskVersionRoster = decode_internal("disk version roster", body)?;
            let wrapped = internal::StoreDiskVersionRoster::new(caller_of(&s, &node)?, roster);
            let answer = relay::<internal::DiskVersionReportAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/disk-version-index/rosters"),
                Some(encode("disk version roster", &wrapped)?),
            )
            .await;
            committed(&s, &node, answer).await
        }
        .await,
    )
}

async fn archive_handoff(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let request: internal::HandoffCommitRequest = decode_internal("handoff commit", body)?;
            let caller = caller_of(&s, &node)?;
            let answer = s.service.handoff_commit(caller, request).await;
            committed(&s, &node, answer.and_then(|answer| Answer::ok(&answer))).await
        }
        .await,
    )
}

async fn archive_handoff_round(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let request: internal::HandoffRoundRequest = decode_internal("handoff round", body)?;
            let caller = caller_of(&s, &node)?;
            let answer = s.service.handoff_round(caller, request).await;
            committed(&s, &node, answer.and_then(|answer| Answer::ok(&answer))).await
        }
        .await,
    )
}

async fn archive_abandon(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let abandon: internal::ArchiveAbandonRequest =
                decode_internal("archive abandon", body)?;
            let wrapped = internal::StoreArchiveAbandon {
                caller: caller_of(&s, &node)?,
                abandon,
            };
            relay::<internal::ArchiveAbandonAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/archives/abandonments"),
                Some(encode("archive abandon", &wrapped)?),
            )
            .await
        }
        .await,
    )
}

/// A node tells an archived pause's operation why its archive did not commit: the operation,
/// which must be the sandbox's pause, ends failed with the reason's error. An ended operation
/// stays as it ended. The node tells it until it hears that the store has it, or that nothing
/// waits for it.
async fn archive_fail(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let caller = caller_of(&s, &node)?;
            let request: internal::ArchiveFailRequest = decode_internal("archive failure", body)?;
            let sandbox = SandboxId::parse(&request.sandbox_id)
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
            let view = s
                .store
                .operation(request.operation_id)
                .await?
                .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such operation"))?;
            if view.kind == internal::OperationKind::Migrate
                && view.sandbox_id.as_deref() == Some(request.sandbox_id.as_str())
                && view.tenant_id == sandbox.tenant().as_str()
            {
                let reason = match request.failure {
                    internal::ArchiveFailure::Expired => internal::MigrationReason::StopTimeout,
                    internal::ArchiveFailure::PublicationFailed => {
                        internal::MigrationReason::SourceFailed
                    }
                    internal::ArchiveFailure::NotConverging => {
                        internal::MigrationReason::NotConverging
                    }
                    internal::ArchiveFailure::Resumed => internal::MigrationReason::Aborted,
                    internal::ArchiveFailure::SandboxEnded => {
                        internal::MigrationReason::SandboxEnded
                    }
                    internal::ArchiveFailure::TargetFailed => {
                        internal::MigrationReason::TargetFailed
                    }
                };
                match s
                    .service
                    .fail_migration(
                        agentrun_identity::OperationId::from_uuid(request.operation_id),
                        reason,
                        request.outcome,
                        &request.message,
                        Some(caller),
                    )
                    .await
                {
                    Err(error)
                        if error.public_code(OperationKind::Other) == PublicCode::Forbidden =>
                    {
                        tracing::warn!(%node, %sandbox, %error, "a node reported the end of a migration that is not its own");
                        return Err(error);
                    }
                    Err(error) if !error.is_final() => return Err(error),
                    // A migration whose handoff committed is the store's to settle.
                    Ok(_) | Err(_) => return Ok(Answer::no_content()),
                }
            }
            if view.kind != internal::OperationKind::Pause
                || view.sandbox_id.as_deref() != Some(request.sandbox_id.as_str())
                || view.tenant_id != sandbox.tenant().as_str()
            {
                return Err(ApiError::refused(
                    PublicCode::NotFound,
                    "no such archived pause of the sandbox",
                ));
            }
            let error = archive_failure_error(&request);
            s.store
                .call::<internal::InternalOperationView>(
                    Method::POST,
                    &InternalPath::new("/internal/v1/operations")
                        .segment(request.operation_id)
                        .fixed("failure"),
                    Some(encode(
                        "operation failure",
                        &internal::OperationFailureRequest {
                            error,
                            caller: Some(caller),
                        },
                    )?),
                )
                .await?;
            Ok(Answer::no_content())
        }
        .await,
    )
}

/// The error an archived pause's operation ends with, by the reason its archive failed. A
/// publication that failed is not retryable: its closure changed or left the node, which no
/// wait changes.
fn archive_failure_error(request: &internal::ArchiveFailRequest) -> internal::InternalError {
    let (code, retryable, told) = match request.failure {
        internal::ArchiveFailure::PublicationFailed => (
            internal::InternalErrorCode::PublicationFailed,
            false,
            "the checkpoint could not be published",
        ),
        internal::ArchiveFailure::Expired => (
            internal::InternalErrorCode::AttemptExpired,
            true,
            "the checkpoint was not published in time",
        ),
        internal::ArchiveFailure::Resumed => (
            internal::InternalErrorCode::LifecycleConflict,
            false,
            "the sandbox was resumed before its checkpoint was published",
        ),
        internal::ArchiveFailure::SandboxEnded => (
            internal::InternalErrorCode::Gone,
            false,
            "the sandbox ended before its checkpoint was published",
        ),
        internal::ArchiveFailure::NotConverging => (
            internal::InternalErrorCode::CapacityUnavailable,
            true,
            "the sandbox writes faster than its rounds can copy",
        ),
        internal::ArchiveFailure::TargetFailed => (
            internal::InternalErrorCode::CapacityUnavailable,
            true,
            "the node that was to take the sandbox failed",
        ),
    };
    internal::InternalError {
        code,
        message: if request.message.is_empty() {
            format!("the archive did not commit: {:?}", request.failure)
        } else {
            request.message.clone()
        },
        public_detail: Some(told.to_owned()),
        retryable,
        request_id: agentrun_telemetry::request_id_or_new().uuid(),
    }
}

async fn replica_commit(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let commit: internal::ReplicaCommitRequest = decode_internal("replica commit", body)?;
            let wrapped = internal::StoreReplicaCommit {
                caller: caller_of(&s, &node)?,
                commit,
            };
            let answer = relay::<internal::ReplicaCommitAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/replicas/commits"),
                Some(encode("replica commit", &wrapped)?),
            )
            .await;
            committed(&s, &node, answer).await
        }
        .await,
    )
}

async fn replica_release(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let release: internal::ReplicaReleaseRequest =
                decode_internal("replica release", body)?;
            let wrapped = internal::StoreReplicaRelease {
                caller: caller_of(&s, &node)?,
                release,
            };
            let answer = relay::<internal::ReplicaReleaseAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/replicas/releases"),
                Some(encode("replica release", &wrapped)?),
            )
            .await;
            committed(&s, &node, answer).await
        }
        .await,
    )
}

async fn kept_copy(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let query: internal::KeptCopyQuery = decode_internal("kept copy", body)?;
            let sandbox = SandboxId::parse(&query.sandbox_id).map_err(|error| {
                ApiError::refused(PublicCode::InvalidRequest, error.to_string())
            })?;
            let needed = s.service.copy_needed(&sandbox, &query.artifact_id).await?;
            Answer::json(StatusCode::OK, &internal::KeptCopyAnswer { needed })
        }
        .await,
    )
}

async fn run_ended(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let report: internal::EndedRunReport = decode_internal("ended run", body)?;
            let sandbox = SandboxId::parse(&report.sandbox_id).map_err(|error| {
                ApiError::refused(PublicCode::InvalidRequest, error.to_string())
            })?;
            let node = caller_of(&s, &node)?;
            let outcome = s.service.end_reported(node, sandbox, &report).await?;
            Answer::json(StatusCode::OK, &internal::EndedRunAnswer { outcome })
        }
        .await,
    )
}

/// Whether `name` is an object name: `sha256:<hex>` or `uuid7:<tenant>-<uuid>`.
fn is_object_name(name: &str) -> bool {
    if name.starts_with("uuid7:") {
        agentrun_identity::AssignedName::parse(name).is_ok()
    } else {
        agentrun_identity::ObjectDigest::parse(name).is_ok()
    }
}

/// Refuses a path segment that is no origin ID.
fn check_origin(origin_id: &str) -> Result<()> {
    let value = serde_json::Value::String(origin_id.to_owned());
    match agentrun_internal_api::validate::validate("OriginId", &value) {
        Some(Ok(())) => Ok(()),
        _ => Err(ApiError::refused(
            PublicCode::InvalidRequest,
            format!("{origin_id:?} is not an origin ID"),
        )),
    }
}

/// A node says which copies the origin did not hold when it read them by their exact keys. The
/// store stops answering them, so the next publication that has the object uploads it again.
/// Nothing is deleted on a node's word.
async fn copies_missing(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    Path(origin_id): Path<String>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            check_origin(&origin_id)?;
            let request: internal::OriginMissingCopies = decode_internal("missing copies", body)?;
            tracing::warn!(
                %node,
                origin = origin_id,
                copies = request.keys.len(),
                first = request.keys.first(),
                "a node found the origin without copies"
            );
            relay::<internal::OriginMissingAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/origins")
                    .segment(&origin_id)
                    .fixed("missing-copies"),
                Some(encode("missing copies", &request)?),
            )
            .await
        }
        .await,
    )
}

/// A publishing node asks which of its object names have a `present` copy on its origin: the
/// store's copy rows answer each name's present copy, or none. Read-only.
async fn copies_present(
    Axum(s): Axum<State>,
    Path(origin_id): Path<String>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            check_origin(&origin_id)?;
            let request: internal::OriginCopiesRequest = decode_internal("copies lookup", body)?;
            if let Some(name) = request.names.iter().find(|name| !is_object_name(name)) {
                return Err(ApiError::refused(
                    PublicCode::InvalidRequest,
                    format!("{name:?} is not an object name"),
                ));
            }
            relay::<internal::OriginCopiesAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/origins")
                    .segment(&origin_id)
                    .fixed("present-copies"),
                Some(encode("copies lookup", &request)?),
            )
            .await
        }
        .await,
    )
}

/// A node synchronizes one tenant scope: the store's catalog answer, wrapped with the tenant's
/// authority as this replica's policy snapshot holds it (its credential epoch as the mandatory
/// epoch, whether it is revoked, and its ceiling pinned).
async fn policy_sync(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    internal_respond(
        async {
            let request: internal::NetworkPolicySyncRequest = decode_internal("policy sync", body)?;
            known(&s, &node).await?;
            let tenant = agentrun_identity::TenantId::parse(&request.tenant_id)
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
            let policy = s.auth.policies().get(tenant).ok_or_else(|| {
                ApiError::refused(
                    PublicCode::CapacityUnavailable,
                    format!("the policy of tenant {tenant} has not arrived"),
                )
            })?;
            let (_, catalog): (_, internal::NetworkPolicySyncResponse) = s
                .store
                .call(
                    Method::POST,
                    &InternalPath::new("/internal/v1/network-policy-catalog:sync"),
                    Some(encode("policy sync", &request)?),
                )
                .await?;
            let authority = s
                .service
                .creator()
                .network_authority(tenant, &policy)
                .await?;
            Answer::ok(&internal::NodeNetworkPolicySyncResponse {
                catalog,
                mandatory_epoch: authority.mandatory_epoch,
                revoked: policy.revoked,
                ceiling: authority.ceiling,
            })
        }
        .await,
    )
}

async fn policy_content(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let request: internal::NetworkPolicyContentRequest =
                decode_internal("policy content", body)?;
            agentrun_identity::TenantId::parse(&request.tenant_id)
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
            let path = InternalPath::new("/internal/v1/tenants")
                .segment(&request.tenant_id)
                .fixed("network-policy-objects")
                .segment(&request.digest);
            let document: internal::NetworkPolicyDocument =
                s.store.find(&path).await?.ok_or_else(|| {
                    ApiError::refused(PublicCode::NotFound, "no such policy content")
                })?;
            Answer::ok(&document)
        }
        .await,
    )
}

/// How long a range member's entry holds.
pub const MEMBER_VALID_SECS: u64 = 120;
/// The most nodes one page of members names.
pub const MEMBERS_PER_PAGE: usize = 128;

/// The turn that rotates equal providers across discovery answers.
static HINT_TURN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// `artifacts/ranges:discover`: the cell's range members, each an admitted node incarnation that
/// registered its peer endpoint, valid 120 s. A caller that names the generation it holds is
/// answered no member while that is the cell's. The caller must be a member: its consumer endpoint
/// is the one its incarnation registered. Each interest the caller posts is answered with the
/// peers whose provider inventory, as this replica's facts last saw it, holds its digest. A node
/// asks every few seconds, so it hears here first that the store lost its registration.
async fn ranges_discover(
    Axum(s): Axum<State>,
    Extension(node): Extension<NodeId>,
    body: Received,
) -> Response {
    let answer = async {
        let request: internal::RangeDiscoveryRequest = decode_internal("range discovery", body)?;
        known(&s, &node).await?;
        let view = s.nodes.view();
        let caller = view.get(&node).and_then(|entry| entry.peer.as_ref());
        if caller.map(|peer| &peer.endpoint_id) != Some(&request.consumer_endpoint) {
            return Err(ApiError::refused(
                PublicCode::Forbidden,
                "the consumer endpoint is not the one this node registered",
            ));
        }
        let now_ms = s.service.clock().unix_ms();
        let expires = now_ms / 1000 + MEMBER_VALID_SECS;
        let members = view.members();
        let (page, next) = if request.members_generation.as_deref() == Some(members.generation()) {
            (&[][..], None)
        } else {
            members.page(request.member_cursor.as_deref(), MEMBERS_PER_PAGE)
        };
        Answer::ok(&internal::RangeDiscoveryResponse {
            members: page
                .iter()
                .map(|member| internal::RangePeerMember {
                    identity: internal::ArtifactProviderIdentity {
                        node_instance_key: member.node_instance.clone(),
                        endpoint_id: member.endpoint_id.clone(),
                    },
                    expires_at_unix_seconds: expires,
                })
                .collect(),
            members_generation: members.generation().to_owned(),
            members_expire_at_unix_seconds: expires,
            next_member_cursor: next.map(str::to_owned),
            // Equal providers take turns.
            interests: s.facts.providers().hints(
                &request.interests,
                &node,
                i64::try_from(now_ms).unwrap_or(i64::MAX),
                HINT_TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ),
        })
    };
    internal_respond(answer.await)
}

/// The tenant a warm controller's call acts for, one that may have sandboxes made for it.
fn warm_tenant(s: &State, tenant: &str) -> Result<crate::policy::TenantCaller> {
    let caller = stocked_tenant(s, tenant)?;
    if caller.policy.revoked {
        return Err(ApiError::refused(
            PublicCode::Forbidden,
            "the tenant is revoked",
        ));
    }
    Ok(caller)
}

/// The tenant whose stock is listed and ended, under its policy as this replica holds it. A revoked
/// one too: idle stock has no deadline, so it would hold its node's memory until the node drains.
fn stocked_tenant(s: &State, tenant: &str) -> Result<crate::policy::TenantCaller> {
    let tenant = agentrun_identity::TenantId::parse(tenant)
        .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
    let policy = s.auth.policies().get(tenant).ok_or_else(|| {
        ApiError::refused(
            PublicCode::CapacityUnavailable,
            format!("the policy of tenant {tenant} has not arrived"),
        )
    })?;
    Ok(crate::policy::TenantCaller {
        tenant,
        epoch: policy.auth_epoch,
        policy,
    })
}

async fn warm_resolve(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let request: internal::WarmResolveRequest = decode_internal("warm resolve", body)?;
            let caller = warm_tenant(&s, &request.tenant_id)?;
            let resolution = s
                .service
                .creator()
                .resolve_stock(&caller, &request.source)
                .await?;
            Answer::ok(&resolution)
        }
        .await,
    )
}

async fn warm_create(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let request: internal::WarmCreateRequest = decode_internal("warm create", body)?;
            let caller = warm_tenant(&s, &request.tenant_id)?;
            let sandbox = s
                .service
                .creator()
                .create_stock(
                    &caller,
                    agentrun_identity::OperationId::from_uuid(request.operation_id),
                    &request.source,
                    &request.key,
                )
                .await?;
            Answer::json(
                StatusCode::CREATED,
                &internal::WarmCreated {
                    sandbox_id: sandbox.to_string(),
                },
            )
        }
        .await,
    )
}

async fn warm_list(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let request: internal::WarmStockListRequest = decode_internal("warm list", body)?;
            let caller = stocked_tenant(&s, &request.tenant_id)?;
            let list = s
                .service
                .creator()
                .list_stock(&caller, &request.key)
                .await?;
            Answer::ok(&list)
        }
        .await,
    )
}

async fn warm_kill(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let request: internal::WarmStockKillRequest = decode_internal("warm kill", body)?;
            let caller = stocked_tenant(&s, &request.tenant_id)?;
            let killed = s
                .service
                .creator()
                .kill_stock(&caller, &request.sandbox_ids)
                .await?;
            Answer::ok(&killed)
        }
        .await,
    )
}

async fn start_migration(Axum(s): Axum<State>, headers: HeaderMap, body: Received) -> Response {
    internal_respond(
        async {
            let answered: Result<Answer> = async {
                let request: internal::MigrationRequest = decode_internal("migration", body)?;
                let key = headers
                    .get(crate::answer::IDEMPOTENCY_KEY)
                    .and_then(|value| value.to_str().ok())
                    .filter(|key| !key.is_empty() && key.len() <= 256)
                    .ok_or_else(|| {
                        ApiError::refused(
                            PublicCode::InvalidRequest,
                            "a migration names its idempotency key",
                        )
                    })?
                    .to_owned();
                let sandbox = SandboxId::parse(&request.sandbox_id)
                    .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
                let caller = warm_tenant(&s, sandbox.tenant().as_str())?;
                let view = s.service.start_migration(caller, &request, &key).await?;
                Answer::json(StatusCode::ACCEPTED, &view)
            }
            .await;
            if let Err(error) = &answered {
                tracing::debug!(error = %error, "a migration was refused");
            }
            answered
        }
        .await,
    )
}

fn migration_id(text: &str) -> Result<agentrun_identity::Uuid> {
    agentrun_identity::Uuid::parse(text)
        .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such migration"))
}

async fn get_migration(Axum(s): Axum<State>, Path(segment): Path<String>) -> Response {
    internal_respond(
        async {
            let view = s.service.migration(migration_id(&segment)?).await?;
            Answer::ok(&view)
        }
        .await,
    )
}

async fn migration_verb(Axum(s): Axum<State>, Path(segment): Path<String>) -> Response {
    internal_respond(
        async {
            let view = match split_verb(&segment) {
                Some((id, "abort")) => s.service.abort_migration(migration_id(id)?).await?,
                Some((id, "advance")) => s.service.advance_migration(migration_id(id)?).await?,
                _ => return Err(ApiError::refused(PublicCode::NotFound, "no such route")),
            };
            Answer::ok(&view)
        }
        .await,
    )
}

async fn recover(Axum(s): Axum<State>, Path(segment): Path<String>) -> Response {
    internal_respond(
        async {
            let Some((id, "recover")) = split_verb(&segment) else {
                return Err(ApiError::refused(PublicCode::NotFound, "no such route"));
            };
            let sandbox = SandboxId::parse(id)
                .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such sandbox"))?;
            let caller = warm_tenant(&s, sandbox.tenant().as_str())?;
            s.service.recover(&caller, sandbox).await?;
            Ok(Answer::no_content())
        }
        .await,
    )
}

/// Which incarnations are named does not matter to the answer: one this replica knows nothing of
/// was never heard.
async fn nodes_heard(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let query: internal::NodeContactQuery = decode_internal("nodes heard", body)?;
            let placer = s.service.creator().placer();
            let nodes = query.instances.into_iter().map(|instance| {
                let node = NodeId::parse(&instance.node_id).ok();
                let silent = node.and_then(|node| {
                    let incarnation = InstanceId::from_uuid(instance.instance_uid);
                    placer.silent_for(&NodeKey::new(node, incarnation))
                });
                internal::NodeHeard {
                    instance,
                    silent_ms: silent.map(|s| u64::try_from(s.as_millis()).unwrap_or(u64::MAX)),
                }
            });
            Answer::ok(&internal::NodesHeard {
                nodes: nodes.collect(),
            })
        }
        .await,
    )
}

async fn start_evacuation(Axum(s): Axum<State>, body: Received) -> Response {
    internal_respond(
        async {
            let request: internal::EvacuationRequest = decode_internal("evacuation", body)?;
            let node = NodeId::parse(&request.node_id)
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
            if s.service.migration_settings().is_none() {
                return Err(not_offered(
                    "an evacuation (the cell states no migration settings)",
                ));
            }
            let entry =
                s.nodes.view().get(&node).cloned().ok_or_else(|| {
                    ApiError::refused(PublicCode::NotFound, "no such admitted node")
                })?;
            let key = NodeKey::new(node.clone(), InstanceId::from_uuid(entry.instance));
            match s.service.creator().placer().operator_drain(&key) {
                Some(true) => {}
                Some(false) => {
                    return Err(ApiError::refused(
                        PublicCode::LifecycleConflict,
                        format!("{node} is not drained by its operator: it still admits creates"),
                    ));
                }
                None => {
                    return Err(ApiError::refused(
                        PublicCode::OwnerUnavailable,
                        format!("{node} states no drain to this server now"),
                    ));
                }
            }
            let now = i64::try_from(s.service.clock().unix_ms()).unwrap_or(i64::MAX);
            let start = internal::EvacuationStart {
                node_id: request.node_id,
                instance_uid: entry.instance,
                deadline_at: now.saturating_add(
                    i64::try_from(request.deadline_secs.saturating_mul(1_000)).unwrap_or(i64::MAX),
                ),
                on_timeout: request.on_timeout,
            };
            let (_, evacuation) = s
                .store
                .call::<internal::Evacuation>(
                    Method::POST,
                    &InternalPath::new("/internal/v1/node-evacuations"),
                    Some(encode("evacuation", &start)?),
                )
                .await?;
            // The admin worker's sweep carries it out from here.
            Answer::json(StatusCode::ACCEPTED, &evacuation)
        }
        .await,
    )
}

async fn get_evacuation(Axum(s): Axum<State>, Path(segment): Path<String>) -> Response {
    internal_respond(
        async {
            NodeId::parse(&segment)
                .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such evacuation"))?;
            relay::<internal::Evacuation>(
                &s,
                Method::GET,
                &InternalPath::new("/internal/v1/node-evacuations").segment(&segment),
                None,
            )
            .await
        }
        .await,
    )
}

async fn cancel_evacuation(Axum(s): Axum<State>, Path(segment): Path<String>) -> Response {
    internal_respond(
        async {
            let Some((node, "cancel")) = split_verb(&segment) else {
                return Err(ApiError::refused(PublicCode::NotFound, "no such route"));
            };
            NodeId::parse(node)
                .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such evacuation"))?;
            relay::<internal::Evacuation>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/node-evacuations")
                    .segment(node)
                    .verb("cancel"),
                None,
            )
            .await
        }
        .await,
    )
}

#[cfg(test)]
#[path = "internal.test.rs"]
mod tests;

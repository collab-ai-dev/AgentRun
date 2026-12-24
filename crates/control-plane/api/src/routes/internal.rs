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
use axum::body::Bytes;
use axum::extract::{Path, State as Axum};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{State, internal_respond, split_verb};
use crate::answer::{Answer, decode_internal};
use crate::error::{ApiError, Result};
use crate::keyring::Role;
use crate::store::{decode_reply, encode, refusal_of};
use agentrun_error::PublicCode;

/// The internal router.
pub fn internal_router() -> Router<State> {
    Router::new()
        .route("/internal/v1/metrics", get(metrics))
        .route("/internal/v1/data-plane/nodes", get(data_plane_nodes))
        .route(
            "/internal/v1/data-plane/sandboxes/{sandbox_id}/owner",
            get(data_plane_owner),
        )
        .route("/internal/v1/nodes/register", post(register))
        .route("/internal/v1/archives:commit", post(archive_commit))
        .route("/internal/v1/archives:handoff", post(archive_handoff))
        .route("/internal/v1/archives:abandon", post(archive_abandon))
        .route("/internal/v1/archives:fail", post(archive_fail))
        .route(
            "/internal/v1/archives:handoff-round",
            post(archive_handoff_round),
        )
        .route("/internal/v1/replicas:commit", post(replica_commit))
        .route("/internal/v1/replicas:release", post(replica_release))
        .route(
            "/internal/v1/artifacts/ranges:discover",
            post(ranges_discover),
        )
        .route("/internal/v1/artifacts/{segment}", post(artifact_verb))
        .route(
            "/internal/v1/origins/{origin_id}/copies:present",
            post(copies_present),
        )
        .route(
            "/internal/v1/nodes/network-policy-catalog:sync",
            post(policy_sync),
        )
        .route(
            "/internal/v1/nodes/network-policy-content:read",
            post(policy_content),
        )
        .route("/internal/v1/warm-stock:resolve", post(warm_resolve))
        .route("/internal/v1/warm-stock:create", post(warm_create))
        .route("/internal/v1/warm-stock:list", post(warm_list))
        .route("/internal/v1/warm-stock:kill", post(warm_kill))
        .route("/internal/v1/migrations", post(start_migration))
        .route(
            "/internal/v1/migrations/{segment}",
            get(get_migration).post(migration_verb),
        )
        .route("/internal/v1/sandboxes/{segment}", post(recover))
        .route("/internal/v1/evacuations", post(start_evacuation))
        .route(
            "/internal/v1/evacuations/{segment}",
            get(get_evacuation).post(cancel_evacuation),
        )
}

fn not_offered(what: &str) -> ApiError {
    ApiError::refused(
        PublicCode::UnsupportedCombination,
        format!("{what} is not offered by this cell"),
    )
}

async fn metrics(Axum(s): Axum<State>, headers: HeaderMap) -> Response {
    if let Err(error) = s.auth.role(&headers, &[Role::MetricsScraper]) {
        return super::internal_error(&error);
    }
    s.auth.policies().note_age();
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

async fn data_plane_nodes(Axum(s): Axum<State>, headers: HeaderMap) -> Response {
    internal_respond((|| {
        s.auth.role(&headers, &[Role::DataPlane])?;
        let view = s.nodes.view();
        let mut nodes: Vec<internal::DataPlaneNode> = view
            .nodes()
            .map(|node| internal::DataPlaneNode {
                node_tag: node.tag.to_string(),
                data_plane_address: node.data_plane_address.clone(),
            })
            .collect();
        nodes.sort_by(|a, b| a.node_tag.cmp(&b.node_tag));
        Answer::ok(&internal::DataPlaneNodeTable { nodes })
    })())
}

async fn data_plane_owner(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::DataPlane])?;
            let sandbox = SandboxId::parse(&id)
                .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such sandbox"))?;
            Answer::ok(&s.service.data_plane_owner(sandbox).await?)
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

async fn register(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let request: internal::NodeRegistrationRequest =
                decode_internal("registration", &body)?;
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
                last_contact_at: now,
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
            s.store.register_node(&record).await?;
            let (_, decided): (_, internal::CondemnationList) = s
                .store
                .call(
                    Method::GET,
                    &InternalPath::new("/internal/v1/decided-condemnations"),
                    None,
                )
                .await?;
            if let Err(why) = s.service.owner().refresh_nodes().await {
                tracing::warn!(reason = %why, "the node table was not read after a registration");
            }
            Answer::ok(&internal::NodeRegistrationAccepted {
                view_epoch: s.nodes.view().revision(),
                condemnations: decided.condemnations,
            })
        }
        .await,
    )
}

async fn archive_commit(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let commit: internal::ArchiveCommitRequest = decode_internal("archive commit", &body)?;
            let wrapped = internal::StoreArchiveCommit {
                caller: caller_of(&s, &node)?,
                commit,
            };
            relay::<internal::ArchiveCommitAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/archives/commits"),
                Some(encode("archive commit", &wrapped)?),
            )
            .await
        }
        .await,
    )
}

async fn archive_handoff(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let request: internal::HandoffCommitRequest = decode_internal("handoff commit", &body)?;
            let caller = caller_of(&s, &node)?;
            let answer = s.service.handoff_commit(caller, request).await?;
            Answer::ok(&answer)
        }
        .await,
    )
}

async fn archive_handoff_round(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let request: internal::HandoffRoundRequest = decode_internal("handoff round", &body)?;
            let caller = caller_of(&s, &node)?;
            let answer = s.service.handoff_round(caller, request).await?;
            Answer::ok(&answer)
        }
        .await,
    )
}

async fn archive_abandon(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let abandon: internal::ArchiveAbandonRequest =
                decode_internal("archive abandon", &body)?;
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
/// stays as it ended.
async fn archive_fail(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            caller_of(&s, &node)?;
            let request: internal::ArchiveFailRequest = decode_internal("archive failure", &body)?;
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
                    )
                    .await
                {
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
                        &internal::OperationFailureRequest { error },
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
    let (code, retryable) = match request.failure {
        internal::ArchiveFailure::PublicationFailed => {
            (internal::InternalErrorCode::PublicationFailed, false)
        }
        internal::ArchiveFailure::Expired => (internal::InternalErrorCode::AttemptExpired, true),
        internal::ArchiveFailure::Resumed => {
            (internal::InternalErrorCode::LifecycleConflict, false)
        }
        internal::ArchiveFailure::NotConverging | internal::ArchiveFailure::TargetFailed => {
            (internal::InternalErrorCode::CapacityUnavailable, true)
        }
    };
    internal::InternalError {
        code,
        message: if request.message.is_empty() {
            format!("the archive did not commit: {:?}", request.failure)
        } else {
            request.message.clone()
        },
        retryable,
        request_id: agentrun_telemetry::request_id_or_new().uuid(),
    }
}

async fn replica_commit(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let commit: internal::ReplicaCommitRequest = decode_internal("replica commit", &body)?;
            let wrapped = internal::StoreReplicaCommit {
                caller: caller_of(&s, &node)?,
                commit,
            };
            relay::<internal::ReplicaCommitAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/replicas/commits"),
                Some(encode("replica commit", &wrapped)?),
            )
            .await
        }
        .await,
    )
}

async fn replica_release(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let release: internal::ReplicaReleaseRequest =
                decode_internal("replica release", &body)?;
            let wrapped = internal::StoreReplicaRelease {
                caller: caller_of(&s, &node)?,
                release,
            };
            relay::<internal::ReplicaReleaseAnswer>(
                &s,
                Method::POST,
                &InternalPath::new("/internal/v1/replicas/releases"),
                Some(encode("replica release", &wrapped)?),
            )
            .await
        }
        .await,
    )
}

async fn artifact_verb(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    internal_respond(
        async {
            let node = s.auth.node(&headers)?;
            let (artifact, verb) = split_verb(&segment)
                .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such route"))?;
            if verb != "index" {
                return Err(ApiError::refused(PublicCode::NotFound, "no such route"));
            }
            agentrun_identity::ArtifactId::parse(artifact)
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
            let index: internal::ArtifactIndexRequest = decode_internal("artifact index", &body)?;
            let wrapped = internal::StoreArtifactIndex {
                caller: caller_of(&s, &node)?,
                index,
            };
            let reply = s
                .store
                .send(
                    Method::POST,
                    &InternalPath::new("/internal/v1/artifacts")
                        .segment(artifact)
                        .fixed("objects"),
                    Some(encode("artifact index", &wrapped)?),
                )
                .await?;
            if !reply.status.is_success() {
                return Err(refusal_of(crate::Peer::Store, &reply));
            }
            let body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap_or_default();
            Answer::json(reply.status, &body)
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

/// A publishing node asks which of its object names have a `present` copy on its origin: the
/// store's copy rows answer each name's present copy, or none. Read-only.
async fn copies_present(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(origin_id): Path<String>,
    body: Bytes,
) -> Response {
    internal_respond(
        async {
            s.auth.node(&headers)?;
            if !matches!(
                agentrun_internal_api::validate::validate(
                    "OriginId",
                    &serde_json::Value::String(origin_id.clone())
                ),
                Some(Ok(()))
            ) {
                return Err(ApiError::refused(
                    PublicCode::InvalidRequest,
                    format!("{origin_id:?} is not an origin ID"),
                ));
            }
            let request: internal::OriginCopiesRequest = decode_internal("copies lookup", &body)?;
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
async fn policy_sync(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.node(&headers)?;
            let request: internal::NetworkPolicySyncRequest =
                decode_internal("policy sync", &body)?;
            let tenant = agentrun_identity::TenantId::parse(&request.tenant_id)
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
            let policy = s.auth.policies().get(tenant).ok_or_else(|| {
                ApiError::refused_when(
                    PublicCode::Internal,
                    agentrun_error::Condition::RetryableDependency,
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

async fn policy_content(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.node(&headers)?;
            let request: internal::NetworkPolicyContentRequest =
                decode_internal("policy content", &body)?;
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

/// `artifacts/ranges:discover`: one page of the cluster's range members, each an admitted node
/// incarnation that registered its peer endpoint, valid 120 s. The caller must be a member: its
/// consumer endpoint is the one its incarnation registered. Each interest the caller posts is
/// answered with the peers whose provider inventory, as this replica's facts last saw it, holds
/// its digest.
async fn ranges_discover(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond((|| {
        let node = s.auth.node(&headers)?;
        let request: internal::RangeDiscoveryRequest = decode_internal("range discovery", &body)?;
        let view = s.nodes.view();
        let caller = view.get(&node).and_then(|entry| entry.peer.clone());
        if caller.map(|peer| peer.endpoint_id) != Some(request.consumer_endpoint.clone()) {
            return Err(ApiError::refused(
                PublicCode::Forbidden,
                "the consumer endpoint is not the one this node registered",
            ));
        }
        let mut entries: Vec<_> = view
            .nodes()
            .filter_map(|entry| entry.peer.as_ref().map(|peer| (entry, peer)))
            .map(|(entry, peer)| {
                (
                    format!("{}/{}", entry.node_id, entry.instance),
                    peer.endpoint_id.clone(),
                )
            })
            .collect();
        entries.sort();
        let start = request.member_cursor.as_deref().map_or(0, |cursor| {
            entries.partition_point(|(key, _)| key.as_str() <= cursor)
        });
        let page: Vec<_> = entries.iter().skip(start).take(MEMBERS_PER_PAGE).collect();
        let next = (start + page.len() < entries.len())
            .then(|| page.last().map(|(key, _)| key.clone()))
            .flatten();
        let expires = s.service.clock().unix_ms() / 1000 + MEMBER_VALID_SECS;
        // Each interest is answered from this replica's index of the inventories its facts
        // last saw; equal providers take turns.
        let interests = if request.interests.is_empty() {
            Vec::new()
        } else {
            let nodes: Vec<crate::nodes::NodeEntry> =
                view.nodes().map(|entry| entry.as_ref().clone()).collect();
            let caller = view
                .get(&node)
                .map(|entry| crate::discovery::key_of(entry.as_ref()))
                .ok_or_else(|| {
                    ApiError::refused(PublicCode::Forbidden, "the caller is not an admitted node")
                })?;
            crate::discovery::hints(
                &request.interests,
                &s.service.creator().placer().range_inventories(),
                &nodes,
                &caller,
                i64::try_from(s.service.clock().unix_ms()).unwrap_or(i64::MAX),
                HINT_TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            )
        };
        Answer::ok(&internal::RangeDiscoveryResponse {
            members: page
                .into_iter()
                .map(|(key, endpoint)| internal::RangePeerMember {
                    identity: internal::ArtifactProviderIdentity {
                        node_instance_key: key.clone(),
                        endpoint_id: endpoint.clone(),
                    },
                    expires_at_unix_seconds: expires,
                })
                .collect(),
            next_member_cursor: next,
            interests,
        })
    })())
}

/// The tenant a warm controller's call acts for, under its policy as this replica holds it.
fn warm_tenant(s: &State, tenant: &str) -> Result<crate::policy::TenantCaller> {
    let tenant = agentrun_identity::TenantId::parse(tenant)
        .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
    let policy = s.auth.policies().get(tenant).ok_or_else(|| {
        ApiError::refused_when(
            PublicCode::Internal,
            agentrun_error::Condition::RetryableDependency,
            format!("the policy of tenant {tenant} has not arrived"),
        )
    })?;
    if policy.revoked {
        return Err(ApiError::refused(
            PublicCode::Forbidden,
            "the tenant is revoked",
        ));
    }
    Ok(crate::policy::TenantCaller {
        tenant,
        epoch: policy.auth_epoch,
        policy,
    })
}

async fn warm_resolve(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::WarmController])?;
            let request: internal::WarmResolveRequest = decode_internal("warm resolve", &body)?;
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

async fn warm_create(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::WarmController])?;
            let request: internal::WarmCreateRequest = decode_internal("warm create", &body)?;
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

async fn warm_list(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::WarmController])?;
            let request: internal::WarmStockListRequest = decode_internal("warm list", &body)?;
            let caller = warm_tenant(&s, &request.tenant_id)?;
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

async fn warm_kill(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::WarmController])?;
            let request: internal::WarmStockKillRequest = decode_internal("warm kill", &body)?;
            let caller = warm_tenant(&s, &request.tenant_id)?;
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

async fn start_migration(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            let answered: Result<Answer> = async {
                s.auth.role(&headers, &[Role::Migrator])?;
                let request: internal::MigrationRequest = decode_internal("migration", &body)?;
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

async fn get_migration(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(segment): Path<String>,
) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::Migrator, Role::Operator])?;
            let view = s.service.migration(migration_id(&segment)?).await?;
            Answer::ok(&view)
        }
        .await,
    )
}

async fn migration_verb(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(segment): Path<String>,
) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::Migrator, Role::Operator])?;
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

async fn recover(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(segment): Path<String>,
) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::Migrator])?;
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

async fn start_evacuation(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::Operator, Role::Migrator])?;
            let request: internal::EvacuationRequest = decode_internal("evacuation", &body)?;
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

async fn get_evacuation(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(segment): Path<String>,
) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::Operator, Role::Migrator])?;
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

async fn cancel_evacuation(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(segment): Path<String>,
) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::Operator, Role::Migrator])?;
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

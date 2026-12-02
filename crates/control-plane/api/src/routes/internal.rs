//! The internal routes: the calls nodes make to the cell (with their identity token), the public
//! ingress's reads (data plane), the metrics scrape, the operators' and services' routes. Each takes
//! a token of its own role; an error answers the internal error body.

use agentrun_identity::{NodeId, NodeTag, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::validate::Validated;
use agentrun_metrics::TextEncoder;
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
        .route("/internal/v1/archives:fail", post(node_not_offered))
        .route(
            "/internal/v1/archives:handoff-round",
            post(node_not_offered),
        )
        .route("/internal/v1/replicas:commit", post(replica_commit))
        .route("/internal/v1/replicas:release", post(replica_release))
        .route(
            "/internal/v1/artifacts/ranges:discover",
            post(node_not_offered),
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
        .route("/internal/v1/warm-stock:resolve", post(warm_not_offered))
        .route("/internal/v1/warm-stock:create", post(warm_not_offered))
        .route("/internal/v1/warm-stock:list", post(warm_not_offered))
        .route("/internal/v1/warm-stock:kill", post(warm_not_offered))
        .route("/internal/v1/migrations", post(migration_not_offered))
        .route(
            "/internal/v1/migrations/{segment}",
            get(migration_not_offered).post(migration_not_offered),
        )
        .route(
            "/internal/v1/sandboxes/{segment}",
            post(migration_not_offered),
        )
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
    path: &str,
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
            };
            s.store.register_node(&record).await?;
            let (_, decided): (_, internal::CondemnationList) = s
                .store
                .call(Method::GET, "/internal/v1/decided-condemnations", None)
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
                "/internal/v1/archives/commits",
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
            let wrapped = internal::StoreHandoffCommit {
                caller: caller_of(&s, &node)?,
                request,
            };
            relay::<internal::ArchiveCommitAnswer>(
                &s,
                Method::POST,
                "/internal/v1/archives/handoffs",
                Some(encode("handoff commit", &wrapped)?),
            )
            .await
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
                "/internal/v1/archives/abandonments",
                Some(encode("archive abandon", &wrapped)?),
            )
            .await
        }
        .await,
    )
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
                "/internal/v1/replicas/commits",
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
                "/internal/v1/replicas/releases",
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
                    &format!("/internal/v1/artifacts/{artifact}/objects"),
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
                &format!("/internal/v1/origins/{origin_id}/present-copies"),
                Some(encode("copies lookup", &request)?),
            )
            .await
        }
        .await,
    )
}

async fn policy_sync(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.node(&headers)?;
            let request: internal::NetworkPolicySyncRequest =
                decode_internal("policy sync", &body)?;
            let (_, answer): (_, internal::NetworkPolicySyncResponse) = s
                .store
                .call(
                    Method::POST,
                    "/internal/v1/network-policy-catalog:sync",
                    Some(encode("policy sync", &request)?),
                )
                .await?;
            Answer::ok(&answer)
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
            let path = format!(
                "/internal/v1/tenants/{}/network-policy-objects/{}",
                request.tenant_id, request.digest
            );
            let document: internal::NetworkPolicyDocument =
                s.store.find(&path).await?.ok_or_else(|| {
                    ApiError::refused(PublicCode::NotFound, "no such policy content")
                })?;
            Answer::ok(&document)
        }
        .await,
    )
}

async fn node_not_offered(Axum(s): Axum<State>, headers: HeaderMap) -> Response {
    internal_respond((|| {
        s.auth.node(&headers)?;
        Err(not_offered("this node call"))
    })())
}

async fn warm_not_offered(Axum(s): Axum<State>, headers: HeaderMap) -> Response {
    internal_respond((|| {
        s.auth.role(&headers, &[Role::WarmController])?;
        Err(not_offered("the warm controller's stock"))
    })())
}

async fn migration_not_offered(Axum(s): Axum<State>, headers: HeaderMap) -> Response {
    internal_respond((|| {
        s.auth.role(&headers, &[Role::Migrator])?;
        Err(not_offered("migration"))
    })())
}

async fn start_evacuation(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    internal_respond(
        async {
            s.auth.role(&headers, &[Role::Operator, Role::Migrator])?;
            let request: internal::EvacuationRequest = decode_internal("evacuation", &body)?;
            let node = NodeId::parse(&request.node_id)
                .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
            let entry =
                s.nodes.view().get(&node).cloned().ok_or_else(|| {
                    ApiError::refused(PublicCode::NotFound, "no such admitted node")
                })?;
            let now = i64::try_from(s.service.clock().unix_ms()).unwrap_or(i64::MAX);
            let start = internal::EvacuationStart {
                node_id: request.node_id,
                instance_uid: entry.instance,
                deadline_at: now.saturating_add(
                    i64::try_from(request.deadline_secs.saturating_mul(1_000)).unwrap_or(i64::MAX),
                ),
            };
            relay::<internal::Evacuation>(
                &s,
                Method::POST,
                "/internal/v1/node-evacuations",
                Some(encode("evacuation", &start)?),
            )
            .await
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
                &format!("/internal/v1/node-evacuations/{segment}"),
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
                &format!("/internal/v1/node-evacuations/{node}:cancel"),
                None,
            )
            .await
        }
        .await,
    )
}

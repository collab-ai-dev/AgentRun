//! The public tenant API, `/v1`: the gate of the router proves the tenant, authorizes it against
//! its policy and checks the route group's rate; then the route reads its body and runs.

use std::sync::Arc;

use agentrun_api::models as public;
use agentrun_domain::WarmProfileId;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{ArtifactId, SandboxId};
use axum::Router;
use axum::extract::{Extension, Path, State as Axum};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use axum::routing::{get, post, put};

use super::gate::tenant_gate;
use super::query::{self, boolean, number, only, pairs, single};
use super::{State, idempotency_key, tenant_route};
use crate::answer::{Answer, decode_public};
use crate::body::Received;
use crate::error::{ApiError, Result};
use crate::events::Opener;
use crate::list::Gaps;
use crate::policy::TenantCaller;
use crate::service::disk_version_index::DiskVersionQuery;
use crate::service::{ForkPlan, ListQuery, Paused};

const OTHER: OperationKind = OperationKind::Other;

fn sandbox_id(text: &str) -> Result<SandboxId> {
    SandboxId::parse(text).map_err(|_| ApiError::refused(PublicCode::NotFound, "no such sandbox"))
}

/// The ID of a snapshot or a toolkit. Its canonical text is the whole input: nothing of the path
/// goes on that the ID does not hold.
fn artifact_id(text: &str) -> Result<ArtifactId> {
    ArtifactId::parse(text)
        .ok()
        .filter(|id| id.to_string() == text)
        .ok_or_else(|| {
            ApiError::refused(PublicCode::InvalidRequest, "the ID is not an artifact ID")
        })
}

fn profile_id(text: &str) -> Result<WarmProfileId> {
    WarmProfileId::parse(text)
        .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))
}

fn no_route() -> ApiError {
    ApiError::refused(PublicCode::NotFound, "no such route")
}

/// A `202` with the operation a mutation started, located at its route.
fn operation_answer(reply: crate::service::Reply<public::Operation>) -> Result<Answer> {
    let location = format!("/v1/operations/{}", reply.body.operation_id);
    Ok(Answer::json(reply.status, &reply.body)?
        .replayed(reply.replayed)
        .located(location))
}

fn record(reply: crate::service::Reply<public::Sandbox>) -> Result<Answer> {
    Ok(Answer::json(reply.status, &reply.body)?.replayed(reply.replayed))
}

/// The public router.
pub fn public_router(state: &State) -> Router<State> {
    Router::new()
        .route("/v1/sandboxes", post(create).get(list))
        .route(
            "/v1/sandboxes/{id}",
            get(read).patch(patch).delete(kill).post(action),
        )
        .route(
            "/v1/sandboxes/{id}/environment",
            get(environment).put(update_environment),
        )
        .route("/v1/sandboxes/{id}/application", get(application))
        .route(
            "/v1/sandboxes/{id}/application/restart",
            post(restart_application),
        )
        .route(
            "/v1/sandboxes/{id}/network-policy",
            get(network_policy).put(update_network_policy),
        )
        .route("/v1/sandboxes/{id}/usage", get(usage))
        .route("/v1/sandboxes/{id}/diagnostics", get(diagnostics))
        .route(
            "/v1/sandboxes/{id}/diagnostics/sentry-dumps",
            post(sentry_dumps),
        )
        .route(
            "/v1/sandboxes/{id}/exports",
            get(exports).post(create_export),
        )
        .route(
            "/v1/sandboxes/{id}/disk-versions",
            post(take_disk_version).get(disk_versions),
        )
        .route(
            "/v1/sandboxes/{id}/disk-versions/rules",
            put(put_disk_version_rules),
        )
        .route(
            "/v1/sandboxes/{id}/disk-versions/{version}",
            axum::routing::patch(amend_disk_version).delete(delete_disk_version),
        )
        .route("/v1/disk-versions", get(tenant_disk_versions))
        .route(
            "/v1/disk-versions/{version}",
            get(tenant_disk_version)
                .patch(amend_tenant_disk_version)
                .delete(delete_tenant_disk_version),
        )
        .route("/v1/disk-version-usage", get(disk_version_usage))
        .route("/v1/sandboxes/{id}/connect", post(connect))
        .route("/v1/sandboxes/{id}/ingress", post(ingress))
        .route("/v1/sandboxes/{id}/ports/{port}/ticket", post(port_ticket))
        .route("/v1/operations/{id}", get(operation))
        .route("/v1/operations/{id}/events", get(operation_events))
        .route("/v1/snapshots", get(list_snapshots))
        .route(
            "/v1/snapshots/{artifact_id}",
            get(get_snapshot).delete(delete_snapshot),
        )
        .route("/v1/templates", get(list_templates))
        .route(
            "/v1/templates/{owner}/{name}",
            put(register_template)
                .get(get_template)
                .delete(delete_template),
        )
        .route(
            "/v1/templates/{owner}/{name}/versions",
            get(template_versions),
        )
        .route(
            "/v1/templates/{owner}/{name}/startup",
            post(template_startup),
        )
        .route(
            "/v1/templates/{owner}/{name}/distribution",
            put(set_distribution)
                .get(get_distribution)
                .delete(withdraw_distribution),
        )
        .route("/v1/warm-profiles", get(list_warm_profiles))
        .route(
            "/v1/warm-profiles/{profile_id}",
            put(put_warm_profile)
                .get(get_warm_profile)
                .delete(delete_warm_profile),
        )
        .route("/v1/network-policies", get(list_policies))
        .route(
            "/v1/network-policies/{policy_id}/versions/{version}",
            put(publish_policy).get(get_policy).delete(retire_policy),
        )
        .route(
            "/v1/network-policies/{policy_id}/versions/{version}/revoke",
            post(revoke_policy),
        )
        .route("/v1/toolkits", post(create_toolkit).get(list_toolkits))
        .route(
            "/v1/toolkits/{toolkit_id}",
            get(get_toolkit).delete(delete_toolkit),
        )
        .route(
            "/v1/toolkits/{toolkit_id}/distribution",
            put(distribute_toolkit),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            tenant_gate,
        ))
}

// ---- sandboxes

async fn create(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    body: Received,
) -> Response {
    tenant_route(caller, OperationKind::Create, async |caller| {
        let request: public::CreateSandboxRequest = decode_public(body)?;
        let sandbox = s.service.create(&caller, request).await?;
        let location = format!("/v1/sandboxes/{}", sandbox.sandbox_id);
        Ok(Answer::json(StatusCode::CREATED, &sandbox)?.located(location))
    })
    .await
}

fn label_of(filter: &str) -> Result<(String, String)> {
    let pair = filter.split_once('=').filter(|(key, _)| !key.is_empty());
    let (key, value) = pair.ok_or_else(|| {
        ApiError::refused(PublicCode::InvalidRequest, "a label filter is key=value")
    })?;
    Ok((key.to_owned(), value.to_owned()))
}

/// The page size that a query names, where a number too large for one is out of range as any other.
fn limit_of(pairs: &[(String, String)]) -> Result<Option<u32>> {
    Ok(number(pairs, "limit")?.map(|limit| u32::try_from(limit).unwrap_or(u32::MAX)))
}

fn list_query(uri: &Uri) -> Result<ListQuery> {
    let pairs = pairs(uri.query())?;
    only(&pairs, &["cursor", "limit", "state", "label", "consistent"])?;
    let mut states = Vec::new();
    let mut labels = Vec::new();
    for (name, value) in &pairs {
        match name.as_str() {
            "state" => states.push(
                serde_json::from_value::<public::SandboxState>(serde_json::Value::String(
                    value.clone(),
                ))
                .map_err(|_| {
                    ApiError::refused(
                        PublicCode::InvalidRequest,
                        format!("{value} is not a state"),
                    )
                })?,
            ),
            "label" => labels.push(label_of(value)?),
            _ => {}
        }
    }
    Ok(ListQuery {
        limit: limit_of(&pairs)?,
        cursor: single(&pairs, "cursor")?.map(str::to_owned),
        states,
        labels,
        gaps: if boolean(&pairs, "consistent")? {
            Gaps::None
        } else {
            Gaps::Any
        },
    })
}

async fn list(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let query = list_query(&uri)?;
        Answer::ok(&s.service.list(&caller, query).await?)
    })
    .await
}

async fn read(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        if id.contains(':') {
            return Err(no_route());
        }
        Answer::ok(&s.service.get(&caller, sandbox_id(&id)?).await?)
    })
    .await
}

async fn patch(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::PatchSandboxRequest = decode_public(body)?;
        record(s.service.patch(&caller, sandbox, request, &key).await?)
    })
    .await
}

async fn kill(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        record(s.service.kill(&caller, sandbox, &key).await?)
    })
    .await
}

async fn action(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let (id, verb) = super::split_verb(&segment).ok_or_else(no_route)?;
        let sandbox = sandbox_id(id)?;
        match verb {
            "pause" => {
                let key = idempotency_key(&headers)?;
                let request: public::PauseRequest = decode_public(body)?;
                let reply = s.service.pause(&caller, sandbox, request, &key).await?;
                match reply.body {
                    Paused::Record(sandbox) => {
                        Ok(Answer::json(reply.status, &sandbox)?.replayed(reply.replayed))
                    }
                    Paused::Operation(operation) => {
                        let location = format!("/v1/operations/{}", operation.operation_id);
                        Ok(Answer::json(StatusCode::ACCEPTED, &operation)?
                            .replayed(reply.replayed)
                            .located(location))
                    }
                }
            }
            "resume" => {
                let key = idempotency_key(&headers)?;
                let request: public::ResumeRequest = decode_public(body)?;
                record(s.service.resume(&caller, sandbox, request, &key).await?)
            }
            "resize" => {
                let key = idempotency_key(&headers)?;
                let request: public::ResizeRequest = decode_public(body)?;
                record(s.service.resize(&caller, sandbox, request, &key).await?)
            }
            "touch" => {
                let key = idempotency_key(&headers)?;
                record(s.service.touch(&caller, sandbox, &key).await?)
            }
            "snapshot" => {
                let key = idempotency_key(&headers)?;
                let request: public::SnapshotRequest = decode_public(body)?;
                if request.publish == Some(false) {
                    return Err(ApiError::refused(
                        PublicCode::UnsupportedCombination,
                        "a cell's snapshot is always published",
                    ));
                }
                let plan = ForkPlan {
                    route: agentrun_identity::DigestRoute::SandboxesSnapshot,
                    body: serde_json::to_value(&request).unwrap_or_default(),
                    count: 0,
                    publish: true,
                    labels: None,
                    spread: None,
                    memory_compression: request.memory_compression,
                    remote_memory: None,
                    root: None,
                    hook_timeout_ms: request.hook_timeout_ms,
                    drop_page_cache: request.drop_page_cache,
                };
                operation_answer(s.service.fork(&caller, sandbox, plan, &key).await?)
            }
            "fork" => {
                let key = idempotency_key(&headers)?;
                let request: public::ForkRequest = decode_public(body)?;
                if request.count == 0 || request.count > caller.policy.fork_max {
                    return Err(ApiError::refused(
                        PublicCode::InvalidRequest,
                        format!("count is not 1 to {}", caller.policy.fork_max),
                    ));
                }
                let plan = ForkPlan {
                    route: agentrun_identity::DigestRoute::SandboxesFork,
                    body: serde_json::to_value(&request).unwrap_or_default(),
                    count: request.count,
                    publish: request.publish.unwrap_or(false),
                    labels: request.labels.clone(),
                    spread: request.spread.clone(),
                    memory_compression: request.memory_compression,
                    remote_memory: request.remote_memory.clone(),
                    root: request.root.clone(),
                    hook_timeout_ms: request.hook_timeout_ms,
                    drop_page_cache: request.drop_page_cache,
                };
                operation_answer(s.service.fork(&caller, sandbox, plan, &key).await?)
            }
            "rollback" => {
                let key = idempotency_key(&headers)?;
                let request: public::RollbackRequest = decode_public(body)?;
                record(s.service.rollback(&caller, sandbox, request, &key).await?)
            }
            "template" => {
                let key = idempotency_key(&headers)?;
                let request: public::PublishTemplateRequest = decode_public(body)?;
                operation_answer(
                    s.service
                        .publish_template(&caller, sandbox, request, &key)
                        .await?,
                )
            }
            _ => Err(no_route()),
        }
    })
    .await
}

async fn document(
    caller: TenantCaller,
    id: &str,
    run: impl AsyncFnOnce(TenantCaller, SandboxId) -> Result<Answer>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(id)?;
        run(caller, sandbox).await
    })
    .await
}

async fn environment(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    document(caller, &id, async |caller, sandbox| {
        let status: public::EnvironmentStatus = s
            .service
            .read_document::<agentrun_internal_api::models::EnvironmentStatus, _>(
                &caller,
                sandbox,
                "environment",
                &[],
            )
            .await?;
        Answer::ok(&status)
    })
    .await
}

async fn update_environment(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::UpdateEnvironmentRequest = decode_public(body)?;
        let reply = s
            .service
            .update_environment(&caller, sandbox, request, &key)
            .await?;
        Ok(Answer::ok(&reply.body)?.replayed(reply.replayed))
    })
    .await
}

async fn application(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    document(caller, &id, async |caller, sandbox| {
        let status: public::ApplicationStatus = s
            .service
            .read_document::<agentrun_internal_api::models::ApplicationStatus, _>(
                &caller,
                sandbox,
                "application",
                &[],
            )
            .await?;
        Answer::ok(&status)
    })
    .await
}

async fn restart_application(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::RestartApplicationRequest = decode_public(body)?;
        let reply = s
            .service
            .restart_application(&caller, sandbox, request, &key)
            .await?;
        Ok(Answer::ok(&reply.body)?.replayed(reply.replayed))
    })
    .await
}

async fn network_policy(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    document(caller, &id, async |caller, sandbox| {
        let status: public::NetworkBindingStatus = s
            .service
            .read_document::<agentrun_internal_api::models::NetworkBindingStatus, _>(
                &caller,
                sandbox,
                "network-policy",
                &[],
            )
            .await?;
        Answer::ok(&status)
    })
    .await
}

async fn update_network_policy(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::UpdateNetworkPolicyRequest = decode_public(body)?;
        let reply = s
            .service
            .update_network_policy(&caller, sandbox, request, &key)
            .await?;
        Ok(Answer::ok(&reply.body)?.replayed(reply.replayed))
    })
    .await
}

async fn usage(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    document(caller, &id, async |caller, sandbox| {
        let usage: public::SandboxUsage = s
            .service
            .read_document::<agentrun_internal_api::models::SandboxUsage, _>(
                &caller,
                sandbox,
                "usage",
                &[],
            )
            .await?;
        Answer::ok(&usage)
    })
    .await
}

async fn diagnostics(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
    uri: Uri,
) -> Response {
    document(caller, &id, async |caller, sandbox| {
        let pairs = pairs(uri.query())?;
        only(&pairs, &["from_ms", "to_ms", "limit"])?;
        let mut extra = Vec::new();
        for name in ["from_ms", "to_ms", "limit"] {
            if let Some(value) = number(&pairs, name)? {
                if name == "limit" && !(1..=2_000).contains(&value) {
                    return Err(ApiError::refused(
                        PublicCode::InvalidRequest,
                        "limit is not 1 to 2000",
                    ));
                }
                extra.push((name, value));
            }
        }
        let diagnostics: public::SandboxDiagnostics =
            s.service.read_diagnostics(&caller, sandbox, &extra).await?;
        Answer::ok(&diagnostics)
    })
    .await
}

async fn sentry_dumps(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let request: public::SandboxSentryDumpsRequest = decode_public(body)?;
        Answer::ok(&s.service.sentry_dumps(&caller, sandbox, request).await?)
    })
    .await
}

async fn take_disk_version(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::TakeDiskVersionRequest = decode_public(body)?;
        let reply = s
            .service
            .take_disk_version(&caller, sandbox, request, &key)
            .await?;
        Ok(Answer::json(reply.status, &reply.body)?.replayed(reply.replayed))
    })
    .await
}

async fn disk_versions(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let pairs = pairs(uri.query())?;
        only(&pairs, &["cursor", "limit"])?;
        let (cursor, limit) = (single(&pairs, "cursor")?, single(&pairs, "limit")?);
        Answer::ok(
            &s.service
                .disk_versions(&caller, sandbox, cursor, limit)
                .await?,
        )
    })
    .await
}

async fn put_disk_version_rules(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::DiskVersionRules = decode_public(body)?;
        let reply = s
            .service
            .set_disk_version_rules(&caller, sandbox, request, &key)
            .await?;
        Ok(Answer::ok(&reply.body)?.replayed(reply.replayed))
    })
    .await
}

async fn amend_disk_version(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((id, version)): Path<(String, String)>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::AmendDiskVersionRequest = decode_public(body)?;
        let amended = s
            .service
            .amend_disk_version(&caller, sandbox, &version, request, &key)
            .await?;
        Ok(Answer::ok(&amended.body)?.replayed(amended.replayed))
    })
    .await
}

async fn delete_disk_version(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((id, version)): Path<(String, String)>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let dropped = s
            .service
            .delete_disk_version(&caller, sandbox, &version, &key)
            .await?;
        Ok(Answer::ok(&dropped.body)?.replayed(dropped.replayed))
    })
    .await
}

fn disk_version_query(uri: &Uri) -> Result<DiskVersionQuery> {
    let pairs = pairs(uri.query())?;
    let known = [
        "cursor",
        "limit",
        "sandbox_id",
        "label",
        "state",
        "taken_from_ms",
        "taken_before_ms",
    ];
    only(&pairs, &known)?;
    let state = single(&pairs, "state")?.map(|state| {
        serde_json::from_value(serde_json::Value::String(state.to_owned())).map_err(|_| {
            ApiError::refused(
                PublicCode::InvalidRequest,
                format!("{state} is not a state of a disk version"),
            )
        })
    });
    let labels = pairs.iter().filter(|(name, _)| name == "label");
    Ok(DiskVersionQuery {
        cursor: single(&pairs, "cursor")?.map(str::to_owned),
        limit: limit_of(&pairs)?,
        sandbox: single(&pairs, "sandbox_id")?.map(sandbox_id).transpose()?,
        labels: labels
            .map(|(_, filter)| label_of(filter))
            .collect::<Result<_>>()?,
        state: state.transpose()?,
        taken_from_ms: number(&pairs, "taken_from_ms")?,
        taken_before_ms: number(&pairs, "taken_before_ms")?,
    })
}

async fn tenant_disk_versions(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let query = disk_version_query(&uri)?;
        Answer::ok(&s.service.tenant_disk_versions(&caller, query).await?)
    })
    .await
}

async fn tenant_disk_version(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(version): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        Answer::ok(&s.service.tenant_disk_version(&caller, &version).await?)
    })
    .await
}

async fn amend_tenant_disk_version(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(version): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        let request: public::AmendDiskVersionRequest = decode_public(body)?;
        let amended = s
            .service
            .amend_tenant_disk_version(&caller, &version, request, &key)
            .await?;
        Ok(Answer::ok(&amended.body)?.replayed(amended.replayed))
    })
    .await
}

async fn delete_tenant_disk_version(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(version): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        let dropped = s
            .service
            .delete_tenant_disk_version(&caller, &version, &key)
            .await?;
        Ok(Answer::ok(&dropped.body)?.replayed(dropped.replayed))
    })
    .await
}

async fn disk_version_usage(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let pairs = pairs(uri.query())?;
        only(&pairs, &["cursor", "limit"])?;
        let (cursor, limit) = (single(&pairs, "cursor")?, limit_of(&pairs)?);
        Answer::ok(&s.service.disk_version_usage(&caller, cursor, limit).await?)
    })
    .await
}

async fn exports(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    document(caller, &id, async |caller, sandbox| {
        let exports: public::SandboxExports = s
            .service
            .read_document::<agentrun_internal_api::models::NodeSandboxExports, _>(
                &caller,
                sandbox,
                "exports",
                &[],
            )
            .await?;
        Answer::ok(&exports)
    })
    .await
}

async fn create_export(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::ExportRequest = decode_public(body)?;
        Answer::ok(
            &s.service
                .create_export(&caller, sandbox, request, &key)
                .await?,
        )
    })
    .await
}

async fn connect(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        Answer::ok(&s.service.connect(&caller, sandbox_id(&id)?)?)
    })
    .await
}

async fn ingress(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let request: public::IngressTicketRequest = decode_public(body)?;
        Answer::ok(&s.service.ingress(&caller, sandbox, &request)?)
    })
    .await
}

async fn port_ticket(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path((id, port)): Path<(String, String)>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let sandbox = sandbox_id(&id)?;
        let port = port
            .parse()
            .map_err(|_| ApiError::refused(PublicCode::InvalidRequest, "port is not 1 to 65535"))?;
        let request: public::PortTicketRequest = decode_public(body)?;
        Answer::ok(&s.service.port_ticket(&caller, sandbox, port, &request)?)
    })
    .await
}

// ---- operations

fn operation_id(text: &str) -> Result<agentrun_identity::Uuid> {
    agentrun_identity::Uuid::parse(text)
        .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such operation"))
}

async fn operation(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        Answer::ok(
            &s.service
                .operation(caller.tenant, operation_id(&id)?)
                .await?,
        )
    })
    .await
}

async fn operation_events(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let last = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().parse::<u64>());
    let opened = async {
        let id = operation_id(&id)?;
        let last = match last {
            None => 0,
            Some(Ok(n)) => n,
            Some(Err(_)) => {
                return Err(ApiError::refused(
                    PublicCode::InvalidRequest,
                    "Last-Event-ID is not a u64",
                ));
            }
        };
        let place = s.events.place(caller.tenant)?;
        let first = s.service.operation(caller.tenant, id).await?;
        if last > first.revision {
            return Err(ApiError::refused(
                PublicCode::RevisionGap,
                "the operation has no such revision; refetch it",
            ));
        }
        let opener = Opener {
            credential: headers
                .get(header::AUTHORIZATION)
                .map(|bearer| (header::AUTHORIZATION, bearer.clone()))
                .into_iter()
                .collect(),
            auth: Arc::clone(&s.auth),
            stopping: s.stopping.clone(),
        };
        Ok(crate::events::stream(place, opener, id, first, last))
    }
    .await;
    opened.unwrap_or_else(|error| crate::answer::error_response(&error, OTHER))
}

// ---- snapshots

/// A page query: every pair, the cursor and the limit.
type Page = (Vec<(String, String)>, Option<String>, Option<u64>);

fn page(uri: &Uri, extra: &[&str]) -> Result<Page> {
    let pairs = pairs(uri.query())?;
    let mut known = vec!["cursor", "limit"];
    known.extend_from_slice(extra);
    only(&pairs, &known)?;
    let cursor = single(&pairs, "cursor")?.map(str::to_owned);
    let limit = number(&pairs, "limit")?;
    Ok((pairs, cursor, limit))
}

async fn list_snapshots(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let (_, cursor, limit) = page(&uri, &[])?;
        s.resources
            .list_snapshots(&caller, cursor.as_deref(), limit)
            .await
    })
    .await
}

async fn get_snapshot(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let artifact = artifact_id(&id)?;
        s.resources.get_snapshot(&caller, artifact).await
    })
    .await
}

async fn delete_snapshot(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let artifact = artifact_id(&id)?;
        let key = idempotency_key(&headers)?;
        s.resources.delete_snapshot(&caller, artifact, &key).await
    })
    .await
}

// ---- templates

async fn list_templates(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let (_, cursor, limit) = page(&uri, &[])?;
        let nodes = s.service.creator().census(&caller.policy);
        s.resources
            .list_templates(&caller, cursor.as_deref(), limit, nodes.as_ref())
            .await
    })
    .await
}

async fn register_template(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path((owner, name)): Path<(String, String)>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let request: public::TemplateRegistration = decode_public(body)?;
        let nodes = s.service.creator().census(&caller.policy);
        s.resources
            .register_template(&caller, &owner, &name, request, nodes.as_ref())
            .await
    })
    .await
}

async fn get_template(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path((owner, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let pairs = pairs(uri.query())?;
        only(&pairs, &["version"])?;
        let version = query::version(&pairs)?;
        let nodes = s.service.creator().census(&caller.policy);
        s.resources
            .get_template(&caller, &owner, &name, version, nodes.as_ref())
            .await
    })
    .await
}

async fn delete_template(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        let pairs = pairs(uri.query())?;
        only(&pairs, &["version"])?;
        let version = query::version(&pairs)?;
        let nodes = s.service.creator().census(&caller.policy);
        s.resources
            .delete_template(&caller, &owner, &name, version, &key, nodes.as_ref())
            .await
    })
    .await
}

async fn template_versions(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path((owner, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let (_, cursor, limit) = page(&uri, &[])?;
        let nodes = s.service.creator().census(&caller.policy);
        s.resources
            .template_versions(
                &caller,
                &owner,
                &name,
                cursor.as_deref(),
                limit,
                nodes.as_ref(),
            )
            .await
    })
    .await
}

async fn template_startup(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        let request: public::TemplateStartupRequest = decode_public(body)?;
        operation_answer(
            s.service
                .template_startup(&caller, &owner, &name, request, &key)
                .await?,
        )
    })
    .await
}

async fn set_distribution(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        let request: public::TemplateDistributionRequest = decode_public(body)?;
        s.resources
            .set_template_distribution(
                &caller,
                &owner,
                &name,
                Some(request),
                &key,
                &s.service.creator().placer().node_facts(),
            )
            .await
    })
    .await
}

async fn get_distribution(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path((owner, name)): Path<(String, String)>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        s.resources
            .template_distribution(
                &caller,
                &owner,
                &name,
                &s.service.creator().placer().node_facts(),
            )
            .await
    })
    .await
}

async fn withdraw_distribution(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        s.resources
            .set_template_distribution(
                &caller,
                &owner,
                &name,
                None,
                &key,
                &s.service.creator().placer().node_facts(),
            )
            .await
    })
    .await
}

// ---- warm profiles

async fn list_warm_profiles(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        page(&uri, &[])?;
        s.resources
            .warm_profiles(&caller, None, s.service.creator())
            .await
    })
    .await
}

async fn get_warm_profile(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let profile = profile_id(&id)?;
        s.resources
            .warm_profiles(&caller, Some(&profile), s.service.creator())
            .await
    })
    .await
}

async fn put_warm_profile(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let profile = profile_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::WarmProfileRequest = decode_public(body)?;
        s.resources
            .put_warm_profile(&caller, &profile, request, &key, s.service.creator())
            .await
    })
    .await
}

async fn delete_warm_profile(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let profile = profile_id(&id)?;
        let key = idempotency_key(&headers)?;
        s.resources
            .delete_warm_profile(&caller, &profile, &key)
            .await
    })
    .await
}

// ---- network policies

async fn list_policies(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let (pairs, cursor, limit) = page(&uri, &["policy_id"])?;
        let policy = query::single(&pairs, "policy_id")?;
        s.resources
            .list_policies(&caller, cursor.as_deref(), limit, policy)
            .await
    })
    .await
}

async fn publish_policy(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path((policy, version)): Path<(String, String)>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let document: public::NetworkPolicyDocument = decode_public(body)?;
        s.resources
            .publish_policy(&caller, &policy, &version, document)
            .await
    })
    .await
}

async fn get_policy(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path((policy, version)): Path<(String, String)>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        s.resources.get_policy(&caller, &policy, &version).await
    })
    .await
}

async fn retire_policy(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((policy, version)): Path<(String, String)>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        s.resources
            .end_policy(&caller, &policy, &version, false, &key)
            .await
    })
    .await
}

async fn revoke_policy(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path((policy, version)): Path<(String, String)>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        s.resources
            .end_policy(&caller, &policy, &version, true, &key)
            .await
    })
    .await
}

// ---- toolkits

async fn create_toolkit(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let key = idempotency_key(&headers)?;
        let request: public::ToolkitRequest = decode_public(body)?;
        let reply = s.service.create_toolkit(&caller, request, &key).await?;
        let location = format!("/v1/operations/{}", reply.body.operation.operation_id);
        Ok(Answer::json(reply.status, &reply.body)?
            .replayed(reply.replayed)
            .located(location))
    })
    .await
}

async fn list_toolkits(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    uri: Uri,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        page(&uri, &[])?;
        s.resources.toolkits(&caller, None).await
    })
    .await
}

async fn get_toolkit(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let toolkit = artifact_id(&id)?;
        s.resources.toolkits(&caller, Some(toolkit)).await
    })
    .await
}

async fn delete_toolkit(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let toolkit = artifact_id(&id)?;
        let key = idempotency_key(&headers)?;
        s.resources.delete_toolkit(&caller, toolkit, &key).await
    })
    .await
}

async fn distribute_toolkit(
    Axum(s): Axum<State>,
    Extension(caller): Extension<TenantCaller>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Received,
) -> Response {
    tenant_route(caller, OTHER, async |caller| {
        let toolkit = artifact_id(&id)?;
        let key = idempotency_key(&headers)?;
        let request: public::ToolkitDistributionRequest = decode_public(body)?;
        s.resources
            .distribute_toolkit(&caller, toolkit, request, &key)
            .await
    })
    .await
}

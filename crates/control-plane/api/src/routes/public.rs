//! The public tenant API, `/v1`: every route authenticates the tenant's bearer, authorizes it
//! against the tenant's policy, checks the route group's rate, then runs.

use agentrun_api::models as public;
use agentrun_cp_e2b::RateGroup;
use agentrun_domain::WarmProfileId;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{ArtifactId, SandboxId};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State as Axum};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use axum::routing::{get, post, put};

use super::query::{self, boolean, number, only, pairs, single};
use super::{State, idempotency_key, tenant_route};
use crate::answer::{Answer, decode_public};
use crate::error::{ApiError, Result};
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
pub fn public_router() -> Router<State> {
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
        .route("/v1/sandboxes/{id}/connect", post(connect))
        .route("/v1/sandboxes/{id}/ingress", post(ingress))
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
}

// ---- sandboxes

async fn create(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Create,
        OperationKind::Create,
        async |caller| {
            let request: public::CreateSandboxRequest = decode_public(&body)?;
            let sandbox = s.service.create(&caller, request).await?;
            let location = format!("/v1/sandboxes/{}", sandbox.sandbox_id);
            Ok(Answer::json(StatusCode::CREATED, &sandbox)?.located(location))
        },
    )
    .await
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
            "label" => {
                let (k, v) = value.split_once('=').ok_or_else(|| {
                    ApiError::refused(PublicCode::InvalidRequest, "a label filter is key=value")
                })?;
                labels.push((k.to_owned(), v.to_owned()));
            }
            _ => {}
        }
    }
    Ok(ListQuery {
        limit: number(&pairs, "limit")?.map(|l| u32::try_from(l).unwrap_or(u32::MAX)),
        cursor: single(&pairs, "cursor")?.map(str::to_owned),
        states,
        labels,
        consistent: boolean(&pairs, "consistent")?,
    })
}

async fn list(Axum(s): Axum<State>, headers: HeaderMap, uri: Uri) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::List,
        OTHER,
        async |caller| {
            let query = list_query(&uri)?;
            Answer::ok(&s.service.list(&caller, query).await?)
        },
    )
    .await
}

async fn read(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            if id.contains(':') {
                return Err(no_route());
            }
            Answer::ok(&s.service.get(&caller, sandbox_id(&id)?).await?)
        },
    )
    .await
}

async fn patch(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let key = idempotency_key(&headers)?;
            let request: public::PatchSandboxRequest = decode_public(&body)?;
            record(s.service.patch(&caller, sandbox, request, &key).await?)
        },
    )
    .await
}

async fn kill(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Delete,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let key = idempotency_key(&headers)?;
            record(s.service.kill(&caller, sandbox, &key).await?)
        },
    )
    .await
}

fn action_group(segment: &str) -> RateGroup {
    match super::split_verb(segment) {
        Some((id, "pause")) => SandboxId::parse(id).map_or(RateGroup::Mutate, RateGroup::Pause),
        Some((_, "fork")) => RateGroup::Create,
        _ => RateGroup::Mutate,
    }
}

async fn action(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    let group = action_group(&segment);
    tenant_route(
        &s,
        &headers,
        |_| group,
        OTHER,
        async |caller| {
            let (id, verb) = super::split_verb(&segment).ok_or_else(no_route)?;
            let sandbox = sandbox_id(id)?;
            match verb {
                "pause" => {
                    let key = idempotency_key(&headers)?;
                    let request: public::PauseRequest = decode_public(&body)?;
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
                    let request: public::ResumeRequest = decode_public(&body)?;
                    record(s.service.resume(&caller, sandbox, request, &key).await?)
                }
                "resize" => {
                    let key = idempotency_key(&headers)?;
                    let request: public::ResizeRequest = decode_public(&body)?;
                    record(s.service.resize(&caller, sandbox, request, &key).await?)
                }
                "touch" => {
                    let key = idempotency_key(&headers)?;
                    record(s.service.touch(&caller, sandbox, &key).await?)
                }
                "snapshot" => {
                    let key = idempotency_key(&headers)?;
                    let request: public::SnapshotRequest = decode_public(&body)?;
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
                    let request: public::ForkRequest = decode_public(&body)?;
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
                    let request: public::RollbackRequest = decode_public(&body)?;
                    record(s.service.rollback(&caller, sandbox, request, &key).await?)
                }
                "template" => {
                    let key = idempotency_key(&headers)?;
                    let request: public::PublishTemplateRequest = decode_public(&body)?;
                    operation_answer(
                        s.service
                            .publish_template(&caller, sandbox, request, &key)
                            .await?,
                    )
                }
                _ => Err(no_route()),
            }
        },
    )
    .await
}

async fn document(
    s: &State,
    headers: &HeaderMap,
    id: &str,
    run: impl AsyncFnOnce(crate::policy::TenantCaller, SandboxId) -> Result<Answer>,
) -> Response {
    tenant_route(
        s,
        headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(id)?;
            run(caller, sandbox).await
        },
    )
    .await
}

async fn environment(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    document(&s, &headers, &id, async |caller, sandbox| {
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
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let key = idempotency_key(&headers)?;
            let request: public::UpdateEnvironmentRequest = decode_public(&body)?;
            let reply = s
                .service
                .update_environment(&caller, sandbox, request, &key)
                .await?;
            Ok(Answer::ok(&reply.body)?.replayed(reply.replayed))
        },
    )
    .await
}

async fn application(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    document(&s, &headers, &id, async |caller, sandbox| {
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
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let key = idempotency_key(&headers)?;
            let request: public::RestartApplicationRequest = decode_public(&body)?;
            let reply = s
                .service
                .restart_application(&caller, sandbox, request, &key)
                .await?;
            Ok(Answer::ok(&reply.body)?.replayed(reply.replayed))
        },
    )
    .await
}

async fn network_policy(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    document(&s, &headers, &id, async |caller, sandbox| {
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
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let key = idempotency_key(&headers)?;
            let request: public::UpdateNetworkPolicyRequest = decode_public(&body)?;
            let reply = s
                .service
                .update_network_policy(&caller, sandbox, request, &key)
                .await?;
            Ok(Answer::ok(&reply.body)?.replayed(reply.replayed))
        },
    )
    .await
}

async fn usage(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    document(&s, &headers, &id, async |caller, sandbox| {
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
    headers: HeaderMap,
    Path(id): Path<String>,
    uri: Uri,
) -> Response {
    document(&s, &headers, &id, async |caller, sandbox| {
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
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let request: public::SandboxSentryDumpsRequest = decode_public(&body)?;
            Answer::ok(&s.service.sentry_dumps(&caller, sandbox, request).await?)
        },
    )
    .await
}

async fn exports(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    document(&s, &headers, &id, async |caller, sandbox| {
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
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let key = idempotency_key(&headers)?;
            let request: public::ExportRequest = decode_public(&body)?;
            Answer::ok(
                &s.service
                    .create_export(&caller, sandbox, request, &key)
                    .await?,
            )
        },
    )
    .await
}

async fn connect(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Ticket,
        OTHER,
        async |caller| Answer::ok(&s.service.connect(&caller, sandbox_id(&id)?)?),
    )
    .await
}

async fn ingress(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Ticket,
        OTHER,
        async |caller| {
            let sandbox = sandbox_id(&id)?;
            let request: public::IngressTicketRequest = decode_public(&body)?;
            Answer::ok(&s.service.ingress(&caller, sandbox, &request)?)
        },
    )
    .await
}

// ---- operations

fn operation_id(text: &str) -> Result<agentrun_identity::Uuid> {
    agentrun_identity::Uuid::parse(text)
        .map_err(|_| ApiError::refused(PublicCode::NotFound, "no such operation"))
}

async fn operation(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            Answer::ok(
                &s.service
                    .operation(caller.tenant, operation_id(&id)?)
                    .await?,
            )
        },
    )
    .await
}

async fn operation_events(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let caller = match s.auth.tenant(&headers) {
        Ok(caller) => caller,
        Err(error) => return crate::answer::error_response(&error, OTHER),
    };
    let decision = s.auth.check_rate(caller.tenant, RateGroup::Read);
    if let Some(refused) = super::rate_limited(decision, OTHER) {
        return refused;
    }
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
        let first = s.service.operation(caller.tenant, id).await?;
        if last > first.revision || (last != 0 && first.revision - last > 1) {
            return Err(ApiError::refused(
                PublicCode::RevisionGap,
                "the revision is no longer held; refetch the operation",
            ));
        }
        Ok((id, first, last))
    }
    .await;
    match opened {
        Ok((id, first, last)) => crate::events::stream(s.clone(), caller.tenant, id, first, last),
        Err(error) => crate::answer::error_response(&error, OTHER),
    }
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

async fn list_snapshots(Axum(s): Axum<State>, headers: HeaderMap, uri: Uri) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::List,
        OTHER,
        async |caller| {
            let (_, cursor, limit) = page(&uri, &[])?;
            s.resources
                .list_snapshots(&caller, cursor.as_deref(), limit)
                .await
        },
    )
    .await
}

async fn get_snapshot(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            let artifact = artifact_id(&id)?;
            s.resources.get_snapshot(&caller, artifact).await
        },
    )
    .await
}

async fn delete_snapshot(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Delete,
        OTHER,
        async |caller| {
            let artifact = artifact_id(&id)?;
            let key = idempotency_key(&headers)?;
            s.resources.delete_snapshot(&caller, artifact, &key).await
        },
    )
    .await
}

// ---- templates

async fn list_templates(Axum(s): Axum<State>, headers: HeaderMap, uri: Uri) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::List,
        OTHER,
        async |caller| {
            let (_, cursor, limit) = page(&uri, &[])?;
            s.resources
                .list_templates(&caller, cursor.as_deref(), limit)
                .await
        },
    )
    .await
}

async fn register_template(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let request: public::TemplateRegistration = decode_public(&body)?;
            s.resources
                .register_template(&caller, &owner, &name, request)
                .await
        },
    )
    .await
}

async fn get_template(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            let pairs = pairs(uri.query())?;
            only(&pairs, &["version"])?;
            let version = number(&pairs, "version")?;
            s.resources
                .get_template(&caller, &owner, &name, version)
                .await
        },
    )
    .await
}

async fn delete_template(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Delete,
        OTHER,
        async |caller| {
            let key = idempotency_key(&headers)?;
            let pairs = pairs(uri.query())?;
            only(&pairs, &["version"])?;
            let version = number(&pairs, "version")?;
            s.resources
                .delete_template(&caller, &owner, &name, version, &key)
                .await
        },
    )
    .await
}

async fn template_versions(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::List,
        OTHER,
        async |caller| {
            let (_, cursor, limit) = page(&uri, &[])?;
            s.resources
                .template_versions(&caller, &owner, &name, cursor.as_deref(), limit)
                .await
        },
    )
    .await
}

async fn template_startup(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let key = idempotency_key(&headers)?;
            let request: public::TemplateStartupRequest = decode_public(&body)?;
            operation_answer(
                s.service
                    .template_startup(&caller, &owner, &name, request, &key)
                    .await?,
            )
        },
    )
    .await
}

async fn set_distribution(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let key = idempotency_key(&headers)?;
            let request: public::TemplateDistributionRequest = decode_public(&body)?;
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
        },
    )
    .await
}

async fn get_distribution(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            s.resources
                .template_distribution(
                    &caller,
                    &owner,
                    &name,
                    &s.service.creator().placer().node_facts(),
                )
                .await
        },
    )
    .await
}

async fn withdraw_distribution(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Delete,
        OTHER,
        async |caller| {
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
        },
    )
    .await
}

// ---- warm profiles

async fn list_warm_profiles(Axum(s): Axum<State>, headers: HeaderMap, uri: Uri) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::List,
        OTHER,
        async |caller| {
            page(&uri, &[])?;
            s.resources
                .warm_profiles(&caller, None, s.service.creator())
                .await
        },
    )
    .await
}

async fn get_warm_profile(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            let profile = profile_id(&id)?;
            s.resources
                .warm_profiles(&caller, Some(&profile), s.service.creator())
                .await
        },
    )
    .await
}

async fn put_warm_profile(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let profile = profile_id(&id)?;
            let key = idempotency_key(&headers)?;
            let request: public::WarmProfileRequest = decode_public(&body)?;
            s.resources
                .put_warm_profile(&caller, &profile, request, &key)
                .await
        },
    )
    .await
}

async fn delete_warm_profile(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Delete,
        OTHER,
        async |caller| {
            let profile = profile_id(&id)?;
            let key = idempotency_key(&headers)?;
            s.resources
                .delete_warm_profile(&caller, &profile, &key)
                .await
        },
    )
    .await
}

// ---- network policies

async fn list_policies(Axum(s): Axum<State>, headers: HeaderMap, uri: Uri) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::List,
        OTHER,
        async |caller| {
            let (pairs, cursor, limit) = page(&uri, &["policy_id"])?;
            let policy = query::single(&pairs, "policy_id")?;
            s.resources
                .list_policies(&caller, cursor.as_deref(), limit, policy)
                .await
        },
    )
    .await
}

async fn publish_policy(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((policy, version)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let document: public::NetworkPolicyDocument = decode_public(&body)?;
            s.resources
                .publish_policy(&caller, &policy, &version, document)
                .await
        },
    )
    .await
}

async fn get_policy(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((policy, version)): Path<(String, String)>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| s.resources.get_policy(&caller, &policy, &version).await,
    )
    .await
}

async fn retire_policy(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((policy, version)): Path<(String, String)>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Delete,
        OTHER,
        async |caller| {
            let key = idempotency_key(&headers)?;
            s.resources
                .end_policy(&caller, &policy, &version, false, &key)
                .await
        },
    )
    .await
}

async fn revoke_policy(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path((policy, version)): Path<(String, String)>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let key = idempotency_key(&headers)?;
            s.resources
                .end_policy(&caller, &policy, &version, true, &key)
                .await
        },
    )
    .await
}

// ---- toolkits

async fn create_toolkit(Axum(s): Axum<State>, headers: HeaderMap, body: Bytes) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let key = idempotency_key(&headers)?;
            let request: public::ToolkitRequest = decode_public(&body)?;
            let reply = s.service.create_toolkit(&caller, request, &key).await?;
            let location = format!("/v1/operations/{}", reply.body.operation.operation_id);
            Ok(Answer::json(reply.status, &reply.body)?
                .replayed(reply.replayed)
                .located(location))
        },
    )
    .await
}

async fn list_toolkits(Axum(s): Axum<State>, headers: HeaderMap, uri: Uri) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::List,
        OTHER,
        async |caller| {
            page(&uri, &[])?;
            s.resources.toolkits(&caller, None).await
        },
    )
    .await
}

async fn get_toolkit(Axum(s): Axum<State>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Read,
        OTHER,
        async |caller| {
            let toolkit = artifact_id(&id)?;
            s.resources.toolkits(&caller, Some(toolkit)).await
        },
    )
    .await
}

async fn delete_toolkit(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Delete,
        OTHER,
        async |caller| {
            let toolkit = artifact_id(&id)?;
            let key = idempotency_key(&headers)?;
            s.resources.delete_toolkit(&caller, toolkit, &key).await
        },
    )
    .await
}

async fn distribute_toolkit(
    Axum(s): Axum<State>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    tenant_route(
        &s,
        &headers,
        |_| RateGroup::Mutate,
        OTHER,
        async |caller| {
            let toolkit = artifact_id(&id)?;
            let key = idempotency_key(&headers)?;
            let request: public::ToolkitDistributionRequest = decode_public(&body)?;
            s.resources
                .distribute_toolkit(&caller, toolkit, request, &key)
                .await
        },
    )
    .await
}

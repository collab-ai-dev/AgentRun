//! The public API on a standalone node: the cell's shape, with the tenants' bearers of the
//! node's configuration.
//!
//! Every mutation but a create and a ticket's issue carries `Idempotency-Key`: its operation is
//! derived from the tenant, the sandbox and the key, its digest from the route and the body, and
//! a repeat under the same digest replays the first answer (`Idempotency-Replayed: true`). A
//! create mints a fresh sandbox ID. A fork runs on this node, each child a restore of the
//! parent's checkpoint. A create of a boot tries a take of the tenant's warm stock first unless it
//! refuses warm delivery; the tenant's warm profiles of the node's own templates are served here
//! and kept by the node. What a standalone node cannot do (a published fork, archive, migration,
//! registered templates, snapshots' catalog, toolkits, network policies, operations, the disk
//! versions of all sandboxes) and what the
//! engine does not run yet answers `unsupported_combination`; an unknown action `501`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_api::models as public;
use agentrun_domain::IdempotencyKey;
use agentrun_error::{InternalCode, OperationKind};
use agentrun_identity::{DigestRoute, OperationId, SandboxId, TenantId, request_digest};
use agentrun_node::{
    ApplicationRestartRequest, CreateOutcome, CreateRequest, Engine, EngineError, ForkRequest,
    KillOutcome, LaneKind, LifecyclePolicy, Mutation, PatchRequest, PauseRequest, ResizeRequest,
    ResumeRequest, RollbackRequest, SandboxView, SnapshotRequest, StartSource,
};
use agentrun_node::{PHASES, PhaseLabel};
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use http::header::LOCATION;
use http::{HeaderMap, HeaderValue, StatusCode};
use snafu::ResultExt;

use crate::answer::{public_response, replayable};
use crate::boundary::public as decode;
use crate::control::{param, query_params, sandbox_id, split_action};
use crate::error::{
    DomainSnafu, IdentitySnafu, NodeApiError, Result, TicketSnafu, UnknownActionSnafu,
};
use crate::record::{Owner, beside, disk_mib, public_created, public_resumed, public_sandbox};
use crate::server::{Shared, journaled};
use crate::start::{CREATE_WAIT, digest_of, public_start};

/// The header that names a mutation's idempotency key.
const IDEMPOTENCY_KEY: &str = "idempotency-key";

/// The public routes of a standalone node.
#[derive(Debug)]
pub struct PublicRoutes;

impl PublicRoutes {
    /// The public router, behind the inventory gate; each handler resolves its tenant.
    pub(crate) fn router<D: Driver + 'static>(shared: Arc<Shared<D>>) -> Router {
        Router::new()
            .route("/v1/sandboxes", post(create::<D>).get(list::<D>))
            .route(
                "/v1/sandboxes/{target}",
                get(get_one::<D>)
                    .patch(patch::<D>)
                    .delete(delete::<D>)
                    .post(action::<D>),
            )
            .route("/v1/sandboxes/{target}/connect", post(connect::<D>))
            .route("/v1/sandboxes/{target}/ingress", post(ingress::<D>))
            .route(
                "/v1/sandboxes/{target}/ports/{port}/ticket",
                post(port_ticket::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/environment",
                get(environment_read::<D>).put(environment_update::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/application",
                get(application_read::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/application/restart",
                post(application_restart::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/network-policy",
                get(network_policy_read::<D>).put(network_policy_update::<D>),
            )
            .route("/v1/sandboxes/{target}/usage", get(usage_read::<D>))
            .route(
                "/v1/sandboxes/{target}/diagnostics",
                get(diagnostics_read::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/diagnostics/sentry-dumps",
                post(sentry_dumps::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/exports",
                get(exports_read::<D>).post(sub_resource::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/disk-versions",
                post(crate::disk_versions::take::<D>).get(crate::disk_versions::list::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/disk-versions/rules",
                axum::routing::put(crate::disk_versions::rules::<D>),
            )
            .route(
                "/v1/sandboxes/{target}/disk-versions/{version}",
                axum::routing::patch(crate::disk_versions::amend::<D>)
                    .delete(crate::disk_versions::delete::<D>),
            )
            // The list of all sandboxes, a version by its ID alone and the usage are of the
            // cell's index.
            .route("/v1/disk-versions", any(not_offered::<D>))
            .route("/v1/disk-versions/{*rest}", any(not_offered::<D>))
            .route("/v1/disk-version-usage", any(not_offered::<D>))
            .route("/v1/operations/{*rest}", any(not_offered::<D>))
            .route("/v1/snapshots", get(list_snapshots::<D>))
            .route(
                "/v1/snapshots/{artifact}",
                get(get_snapshot::<D>).delete(delete_snapshot::<D>),
            )
            .route("/v1/templates", get(empty_catalog::<D>))
            .route(
                "/v1/templates/{first}/{second}",
                get(no_registered_template::<D>)
                    .delete(no_registered_template::<D>)
                    .put(not_offered::<D>),
            )
            .route(
                "/v1/templates/{first}/{second}/versions",
                get(no_registered_template::<D>),
            )
            .route(
                "/v1/templates/{first}/{second}/{*rest}",
                any(not_offered::<D>),
            )
            .route("/v1/warm-profiles", get(list_profiles::<D>))
            .route(
                "/v1/warm-profiles/{profile}",
                get(get_profile::<D>)
                    .put(put_profile::<D>)
                    .delete(delete_profile::<D>),
            )
            .route("/v1/network-policies", get(empty_catalog::<D>))
            .route("/v1/network-policies/{*rest}", any(not_offered::<D>))
            .route(
                "/v1/toolkits",
                get(empty_catalog::<D>).post(not_offered::<D>),
            )
            .route("/v1/toolkits/{*rest}", any(not_offered::<D>))
            .route_layer(from_fn_with_state(shared.clone(), gate::<D>))
            .with_state(shared)
    }
}

async fn gate<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    request: Request,
    next: Next,
) -> Response {
    if let Err(error) = shared.credentials.tenant(request.headers()) {
        return public_response(&error, OperationKind::Other);
    }
    if let Err(error) = shared.serving() {
        return public_response(&error, OperationKind::Other);
    }
    next.run(request).await
}

fn answer(result: Result<Response>, kind: OperationKind) -> Response {
    match result {
        Ok(response) => response,
        Err(NodeApiError::UnknownAction { action, .. }) => (
            StatusCode::NOT_IMPLEMENTED,
            format!("unknown sandbox action {action}"),
        )
            .into_response(),
        Err(error) => public_response(&error, kind),
    }
}

/// The caller's tenant, and the sandbox a path names, which must be the tenant's.
pub(crate) fn sandbox_of<D: Driver + 'static>(
    shared: &Shared<D>,
    headers: &HeaderMap,
    id: &str,
) -> Result<(TenantId, SandboxId)> {
    let tenant = shared.credentials.tenant(headers)?;
    let sandbox = sandbox_id(id).map_err(|_| NodeApiError::not_found(format!("sandbox {id}")))?;
    if sandbox.tenant() != tenant {
        return Err(NodeApiError::not_found(format!("sandbox {sandbox}")));
    }
    Ok((tenant, sandbox))
}

/// The mutation of a keyed request: its operation from the tenant, the sandbox and the key, its
/// digest from the route and the body.
pub(crate) fn mutation_of<T: serde::Serialize>(
    headers: &HeaderMap,
    tenant: TenantId,
    sandbox: &SandboxId,
    route: DigestRoute,
    body: &T,
) -> Result<Mutation> {
    let key = headers
        .get(IDEMPOTENCY_KEY)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| NodeApiError::invalid("Idempotency-Key is required"))?;
    let key = IdempotencyKey::parse(key).context(DomainSnafu)?;
    let value =
        serde_json::to_value(body).map_err(|error| NodeApiError::invalid(error.to_string()))?;
    Ok(Mutation {
        operation_id: OperationId::mutation(tenant, &sandbox.to_string(), key.as_str()),
        digest: request_digest(route, &value).context(IdentitySnafu { what: "request" })?,
        run: None,
    })
}

fn sandbox_answer<D: Driver + 'static>(
    engine: &Engine<D>,
    view: &SandboxView,
    owner: &Owner,
) -> Result<public::Sandbox> {
    public_sandbox(view, owner, beside(engine, view))
}

/// Runs a keyed mutation in `lane` and answers the public record it leaves.
async fn record_verb<D, F>(
    shared: &Shared<D>,
    lane: LaneKind,
    sandbox: SandboxId,
    mutation: Mutation,
    call: F,
) -> Result<Response>
where
    D: Driver + 'static,
    F: FnOnce(&Engine<D>) -> Result<SandboxView> + Send + 'static,
{
    answered_verb(shared, lane, sandbox, mutation, call, sandbox_answer).await
}

/// Runs a keyed start of a sandbox that stood still, and answers its public record with the
/// outcome of its application's start. `restarted` where the caller asked for the application
/// replaced.
async fn resumed_verb<D, F>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    mutation: Mutation,
    restarted: bool,
    call: F,
) -> Result<Response>
where
    D: Driver + 'static,
    F: FnOnce(&Engine<D>) -> Result<SandboxView> + Send + 'static,
{
    answered_verb(
        shared,
        LaneKind::Starts,
        sandbox,
        mutation,
        call,
        move |engine, view, owner| public_resumed(view, owner, beside(engine, view), restarted),
    )
    .await
}

/// Runs a keyed mutation in `lane` and answers what `shape` makes of the row it leaves.
async fn answered_verb<D, F, S>(
    shared: &Shared<D>,
    lane: LaneKind,
    sandbox: SandboxId,
    mutation: Mutation,
    call: F,
    shape: S,
) -> Result<Response>
where
    D: Driver + 'static,
    F: FnOnce(&Engine<D>) -> Result<SandboxView> + Send + 'static,
    S: FnOnce(&Engine<D>, &SandboxView, &Owner) -> Result<public::Sandbox> + Send + 'static,
{
    let owner = shared.owner.clone();
    let (record, replayed) = shared
        .run(lane, move |engine| {
            let replayed = journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
            let view = call(engine)?;
            Ok((shape(engine, &view, &owner)?, replayed))
        })
        .await?;
    Ok(replayable(StatusCode::OK, &record, replayed))
}

// ---- create, list, get, patch, delete

async fn create<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match create_inner(&shared, &headers, &body).await {
        Ok(response) => response,
        Err(error) => {
            crate::placement::count_refused(&error);
            crate::control::wire(&error, OperationKind::Create)
        }
    }
}

async fn create_inner<D: Driver + 'static>(
    shared: &Arc<Shared<D>>,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Response, Arc<NodeApiError>> {
    let entered = Instant::now();
    let tenant = shared.credentials.tenant(headers)?;
    let request: public::CreateSandboxRequest = decode(body, false)?;
    let wait = request
        .timeout_secs
        .map_or(CREATE_WAIT, Duration::from_secs)
        .min(CREATE_WAIT)
        .min(shared.engine.settings().max_create_budget);
    if wait.is_zero() {
        return Err(NodeApiError::invalid("timeout_secs is at least 1").into());
    }
    let sandbox = SandboxId::standalone_create(tenant, shared.engine.identity().node_tag());
    let mut start = public_start(
        &request,
        sandbox,
        digest_of("a create", &request)?,
        wait,
        shared.settings.native(),
    )?;
    let owner = shared.owner.clone();
    let left = crate::placement::with_version(shared, &start.create, &start.options, wait).await;
    start.create.budget = left?;
    let submitted = Instant::now();
    let request_took = submitted.saturating_duration_since(entered);
    let (mut record, sandbox, dispatch_took, returned) = shared
        .run(LaneKind::Starts, move |engine| {
            let dispatch_took = submitted.elapsed();
            start.sized(|reference| engine.template_size(reference))?;
            let profile = crate::profiles::cover(engine, &mut start);
            start.default_unbound();
            let restarted = start.options.restart_application;
            let taken = match &profile {
                Some(profile) if start.take_first => {
                    crate::profiles::take_first(engine, &start, profile, wait)
                }
                _ => None,
            };
            let outcome: CreateOutcome = match taken {
                Some(outcome) => outcome,
                None => engine.create_with_options(start.create, start.options)?,
            };
            let sandbox = outcome.sandbox.sandbox_id();
            let known = beside(engine, &outcome.sandbox);
            let answer = public_created(&outcome.sandbox, &owner, known, restarted)?;
            Ok((answer, sandbox, dispatch_took, Instant::now()))
        })
        .await?;
    if let Some(tickets) = &shared.tickets {
        let issued = tickets.issue_connect(sandbox, now_secs());
        record.ticket_expires_at = Some(expires_ms(issued.expires_at()));
        record.connect_ticket = Some(issued.into_token());
    }
    let mut response = replayable(StatusCode::CREATED, &record, false);
    if let Ok(location) = HeaderValue::from_str(&format!("/v1/sandboxes/{sandbox}")) {
        response.headers_mut().insert(LOCATION, location);
    }
    // The route's stages are phases of their own, outside the create's timeline.
    let answer_took = returned.elapsed();
    PHASES.observe(PhaseLabel::ApiCreateRequest, request_took);
    PHASES.observe(PhaseLabel::ApiCreateDispatch, dispatch_took);
    PHASES.observe(PhaseLabel::ApiCreateAnswer, answer_took);
    let micros = |took: Duration| u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
    tracing::debug!(
        target: "perf",
        %sandbox,
        request_us = micros(request_took),
        dispatch_us = micros(dispatch_took),
        answer_us = micros(answer_took),
        total_us = micros(entered.elapsed()),
        "the route's create"
    );
    Ok(response)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

fn expires_ms(expires_at_secs: i64) -> u64 {
    u64::try_from(expires_at_secs)
        .unwrap_or(0)
        .saturating_mul(1_000)
}

async fn list<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    answer(
        list_inner(&shared, &headers, raw.as_deref()).await,
        OperationKind::Other,
    )
}

async fn list_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    headers: &HeaderMap,
    raw: Option<&str>,
) -> Result<Response> {
    let tenant = shared.credentials.tenant(headers)?;
    let params = query_params(raw);
    let state = param(&params, "state")
        .map(|text| {
            crate::record::spelled::<public::SandboxState>(text)
                .ok_or_else(|| NodeApiError::invalid(format!("an unknown state {text}")))
        })
        .transpose()?;
    let labels: Vec<(String, String)> = params
        .iter()
        .filter(|(name, _)| name == "label")
        .map(|(_, value)| match value.split_once(':') {
            Some((key, value)) => Ok((key.to_owned(), value.to_owned())),
            None => Err(NodeApiError::invalid("a label filter is key:value")),
        })
        .collect::<Result<_>>()?;
    agentrun_domain::check_label_filters(labels.len()).context(DomainSnafu)?;
    let limit = match param(&params, "limit") {
        Some(text) => text
            .parse::<usize>()
            .ok()
            .filter(|limit| (1..=1_000).contains(limit))
            .ok_or_else(|| NodeApiError::invalid("limit is 1 to 1,000"))?,
        None => 100,
    };
    let after = param(&params, "cursor").map(str::to_owned);
    let owner = shared.owner.clone();
    let list = shared
        .run(LaneKind::Reads, move |engine| {
            let mut rows: Vec<_> = engine
                .store()
                .live_rows()
                .into_iter()
                .filter(|row| row.record.tenant_id == tenant)
                // Stock no take has handed over is listed to nobody.
                .filter(|row| !agentrun_node::is_stock(row))
                .filter(|row| {
                    state.is_none_or(|state| crate::record::public_state(row.state) == state)
                })
                .filter(|row| {
                    labels
                        .iter()
                        .all(|(key, value)| row.record.labels.get(key) == Some(value))
                })
                .map(|row| (row.sandbox_id.to_string(), row))
                .filter(|(id, _)| after.as_ref().is_none_or(|after| id > after))
                .collect();
            rows.sort_by(|left, right| left.0.cmp(&right.0));
            let more = rows.len() > limit;
            rows.truncate(limit);
            let next_cursor = more
                .then(|| rows.last().map(|(id, _)| id.clone()))
                .flatten();
            let mut sandboxes = Vec::with_capacity(rows.len());
            for (_, row) in rows {
                let view = engine.get(row.sandbox_id)?;
                let mut sandbox = sandbox_answer(engine, &view, &owner)?;
                // Only the answer of one sandbox names where its data plane is.
                sandbox.data_plane = None;
                sandboxes.push(sandbox);
            }
            Ok(public::SandboxList {
                sandboxes,
                next_cursor,
                unreached_nodes: 0,
                anchors_unread: false,
            })
        })
        .await?;
    Ok(replayable(StatusCode::OK, &list, false))
}

async fn get_one<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let (id, action) = split_action(&target);
        if let Some(action) = action {
            return UnknownActionSnafu { action }.fail();
        }
        let (_, sandbox) = sandbox_of(&shared, &headers, id)?;
        let owner = shared.owner.clone();
        let record = shared
            .run(LaneKind::Reads, move |engine| {
                let view = engine.get(sandbox)?;
                // Stock no take has handed over is read by nobody: it answers as absent.
                if agentrun_node::is_stock(view.entry()) {
                    return Err(NodeApiError::not_found(format!("sandbox {sandbox}")));
                }
                if view.state() == NodeState::Ended {
                    return Err(NodeApiError::gone(format!("sandbox {sandbox}")));
                }
                sandbox_answer(engine, &view, &owner)
            })
            .await?;
        Ok(replayable(StatusCode::OK, &record, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn patch<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::PatchSandboxRequest = decode(&body, false)?;
        let mutation = mutation_of(
            &headers,
            sandbox.tenant(),
            &sandbox,
            DigestRoute::SandboxesPatch,
            &request,
        )?;
        if let Some(labels) = &request.labels {
            crate::start::check_labels(labels)?;
        }
        let patch = PatchRequest {
            mutation,
            labels: request.labels.map(|labels| labels.into_iter().collect()),
            lifecycle: request
                .lifecycle
                .as_ref()
                .map(crate::start::public_lifecycle_patch),
        };
        record_verb(
            &shared,
            LaneKind::Mutations,
            sandbox,
            mutation,
            move |engine| Ok(engine.patch(sandbox, patch)?),
        )
        .await
    };
    answer(result.await, OperationKind::Other)
}

async fn delete<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let empty = serde_json::Map::new();
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesKill,
            &empty,
        )?;
        record_verb(
            &shared,
            LaneKind::Mutations,
            sandbox,
            mutation,
            move |engine| match engine.kill(sandbox, mutation) {
                Ok(KillOutcome::Ended(view)) => Ok(view),
                Ok(KillOutcome::Unrecorded(_)) => Ok(engine.get(sandbox)?),
                // A repeat under another key of an ended sandbox answers its final record.
                Err(EngineError::NotHeld { .. } | EngineError::Ended { .. }) => {
                    Ok(engine.get(sandbox)?)
                }
                Err(error) => Err(error.into()),
            },
        )
        .await
    };
    answer(result.await, OperationKind::Other)
}

// ---- actions

async fn action<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    answer(
        action_inner(&shared, &headers, &target, &body).await,
        OperationKind::Other,
    )
}

async fn action_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    headers: &HeaderMap,
    target: &str,
    body: &[u8],
) -> Result<Response> {
    let (id, action) = split_action(target);
    let action = action.unwrap_or_default();
    let known = matches!(
        action,
        "pause" | "resume" | "snapshot" | "fork" | "rollback" | "resize" | "touch" | "template"
    );
    if !known {
        return UnknownActionSnafu { action }.fail();
    }
    let (tenant, sandbox) = sandbox_of(shared, headers, id)?;
    match action {
        "pause" => {
            let request: public::PauseRequest = decode(body, true)?;
            let mutation = mutation_of(
                headers,
                tenant,
                &sandbox,
                DigestRoute::SandboxesPause,
                &request,
            )?;
            if request.retention == Some(public::PauseRetention::Archived)
                || request.archive_after_secs.is_some()
            {
                return Err(NodeApiError::unsupported(
                    "an archived pause: a standalone node archives nothing",
                ));
            }
            let pause = PauseRequest {
                mutation,
                filesystem_only: request.kind == Some(public::PauseKind::FilesystemOnly),
                drop_page_cache: request.drop_page_cache.unwrap_or(false),
                hook_timeout_ms: request.hook_timeout_ms,
                archived: false,
            };
            record_verb(
                shared,
                LaneKind::Mutations,
                sandbox,
                mutation,
                move |engine| Ok(engine.pause(sandbox, pause)?),
            )
            .await
        }
        "resume" => {
            let request: public::ResumeRequest = decode(body, true)?;
            let mutation = mutation_of(
                headers,
                tenant,
                &sandbox,
                DigestRoute::SandboxesResume,
                &request,
            )?;
            // A standalone node is the only place a sandbox resumes: `local` and `any` both
            // resume here.
            let resume = ResumeRequest {
                mutation,
                vcpus: request.vcpus,
                mem_mib: request.mem_mib,
                restart_application: request.restart_application == Some(true),
            };
            let restarted = resume.restart_application;
            resumed_verb(shared, sandbox, mutation, restarted, move |engine| {
                let resumed = engine.resume_with(sandbox, resume)?;
                // The node is its own API server: a memory restore that names another size is
                // resized after, once, under an operation derived from the resume's.
                let Some(target) =
                    agentrun_node::resume_size(resumed.entry(), resume.vcpus, resume.mem_mib)?
                else {
                    return Ok(resumed);
                };
                let resize = ResizeRequest {
                    mutation: resume_resize(mutation, target)?,
                    vcpus: Some(target.vcpus()),
                    mem_mib: Some(target.mem_mib()),
                    limits: None,
                    budget: None,
                };
                Ok(engine.resize(sandbox, resize)?.sandbox)
            })
            .await
        }
        "snapshot" => snapshot(shared, headers, tenant, sandbox, body).await,
        "rollback" => {
            let request: public::RollbackRequest = decode(body, false)?;
            let mutation = mutation_of(
                headers,
                tenant,
                &sandbox,
                DigestRoute::SandboxesRollback,
                &request,
            )?;
            let artifact_id = agentrun_identity::ArtifactId::parse(&request.snapshot_id)
                .context(IdentitySnafu { what: "snapshot" })?;
            resumed_verb(shared, sandbox, mutation, false, move |engine| {
                Ok(engine.rollback(
                    sandbox,
                    RollbackRequest {
                        mutation,
                        artifact_id,
                    },
                )?)
            })
            .await
        }
        "resize" => {
            let request: public::ResizeRequest = decode(body, false)?;
            let mutation = mutation_of(
                headers,
                tenant,
                &sandbox,
                DigestRoute::SandboxesResize,
                &request,
            )?;
            let resize = ResizeRequest {
                mutation,
                vcpus: request.vcpus,
                mem_mib: request.mem_mib,
                limits: None,
                budget: None,
            };
            record_verb(
                shared,
                LaneKind::Mutations,
                sandbox,
                mutation,
                move |engine| Ok(engine.resize(sandbox, resize)?.sandbox),
            )
            .await
        }
        "touch" => {
            let empty = serde_json::Map::new();
            let mutation = mutation_of(
                headers,
                tenant,
                &sandbox,
                DigestRoute::SandboxesTouch,
                &empty,
            )?;
            record_verb(
                shared,
                LaneKind::Mutations,
                sandbox,
                mutation,
                move |engine| Ok(engine.touch(sandbox, mutation)?),
            )
            .await
        }
        "fork" => fork(shared, headers, tenant, sandbox, body).await,
        _ => {
            let _: public::PublishTemplateRequest = decode(body, false)?;
            Err(NodeApiError::unsupported("a template publication"))
        }
    }
}

/// A fork on this node: a snapshot of the parent under the fork's operation, then each child
/// restored from it in slot order. A child the node refuses ends the fork with its own error;
/// the children already restored stay, and a retry of the same key answers them again.
async fn fork<D: Driver + 'static>(
    shared: &Shared<D>,
    headers: &HeaderMap,
    tenant: TenantId,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: public::ForkRequest = decode(body, true)?;
    if request.publish == Some(true) {
        return Err(NodeApiError::unsupported(
            "a published fork: a standalone node publishes nothing",
        ));
    }
    if request.spread.is_some() || request.memory_compression.is_some() {
        return Err(NodeApiError::unsupported(
            "a spread or a compressed fork: a standalone node forks onto itself",
        ));
    }
    if let Some(labels) = &request.labels {
        crate::start::check_labels(labels)?;
    }
    let mutation = mutation_of(
        headers,
        tenant,
        &sandbox,
        DigestRoute::SandboxesFork,
        &request,
    )?;
    let owner = shared.owner.clone();
    let (result, replayed) = shared
        .run(LaneKind::Starts, move |engine| {
            let replayed = journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
            let parent = engine.get(sandbox)?;
            let record = &parent.entry().record;
            let lifecycle = &record.lifecycle;
            let child = CreateRequest {
                sandbox_id: sandbox,
                placement_operation_id: None,
                target_instance: None,
                not_after_ms: None,
                budget: engine.settings().max_create_budget.min(CREATE_WAIT),
                digest: mutation.digest,
                source: StartSource::Template {
                    reference: String::new(),
                },
                size: None,
                vcpus_resize: None,
                mem_resize: None,
                class: (record.class).unwrap_or(agentrun_domain::SandboxClass::LatencySensitive),
                limits: record.limits(),
                lifecycle: LifecyclePolicy {
                    ttl_secs: lifecycle.ttl_secs,
                    on_expiry: lifecycle.on_expiry,
                    expiry_pause_kind: lifecycle.expiry_pause_kind.clone(),
                    auto_resume: lifecycle.auto_resume,
                    idle_timeout_secs: lifecycle.idle_timeout_secs,
                },
                labels: match &request.labels {
                    Some(labels) => labels.clone().into_iter().collect(),
                    None => record.labels.clone(),
                },
                metadata: record.metadata.clone(),
                disk_mib: None,
            };
            let outcome = engine.fork(
                sandbox,
                ForkRequest {
                    mutation,
                    count: request.count,
                    hook_timeout_ms: request.hook_timeout_ms,
                    child,
                },
            )?;
            if let Some(failure) = outcome.failure {
                return Err(failure.into());
            }
            let sandboxes = outcome
                .children
                .iter()
                .map(|view| public_created(view, &owner, beside(engine, view), false))
                .collect::<Result<Vec<_>>>()?;
            Ok((
                public::ForkResult {
                    operation_id: mutation.operation_id.to_string(),
                    sandboxes,
                },
                replayed,
            ))
        })
        .await?;
    // A standalone node answers every child settled: `201`.
    Ok(replayable(StatusCode::CREATED, &result, replayed))
}

async fn snapshot<D: Driver + 'static>(
    shared: &Shared<D>,
    headers: &HeaderMap,
    tenant: TenantId,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: public::SnapshotRequest = decode(body, true)?;
    let mutation = mutation_of(
        headers,
        tenant,
        &sandbox,
        DigestRoute::SandboxesSnapshot,
        &request,
    )?;
    if request.publish == Some(true) {
        return Err(NodeApiError::unsupported(
            "a published snapshot: a standalone node publishes nothing",
        ));
    }
    let snapshot = SnapshotRequest {
        mutation,
        hook_timeout_ms: request.hook_timeout_ms,
    };
    let (answer, replayed) = shared
        .run(LaneKind::Mutations, move |engine| {
            let replayed = journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
            let outcome = engine.snapshot(sandbox, snapshot)?;
            let view = &outcome.sandbox;
            let at = u64::try_from(view.entry().updated_at_ms).unwrap_or(0);
            Ok((
                public::Snapshot {
                    artifact_id: outcome.artifact_id.to_string(),
                    tenant_id: tenant.to_string(),
                    state: public::ArtifactState::Ready,
                    sandbox_id: Some(sandbox.to_string()),
                    vcpus: Some(view.size().vcpus()),
                    mem_mib: Some(view.size().mem_mib()),
                    disk_mib: Some(disk_mib(engine, view)),
                    created_at_ms: at,
                    updated_at_ms: at,
                },
                replayed,
            ))
        })
        .await?;
    Ok(replayable(StatusCode::OK, &answer, replayed))
}

// ---- tickets: issued by the standalone signer, reading no owner and no store

async fn connect<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = (|| {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let tickets = shared
            .tickets
            .as_ref()
            .ok_or_else(|| NodeApiError::unsupported("tickets: the node holds no signer"))?;
        let issued = tickets.issue_connect(sandbox, now_secs());
        Ok(replayable(
            StatusCode::OK,
            &public::ConnectTicket {
                sandbox_id: sandbox.to_string(),
                expires_at_ms: expires_ms(issued.expires_at()),
                ticket: issued.into_token(),
            },
            false,
        ))
    })();
    answer(result, OperationKind::Other)
}

async fn ingress<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = (|| {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::IngressTicketRequest = decode(&body, false)?;
        let tickets = shared
            .tickets
            .as_ref()
            .ok_or_else(|| NodeApiError::unsupported("tickets: the node holds no signer"))?;
        let port = u16::try_from(request.port)
            .map_err(|_| NodeApiError::invalid("port is 1 to 65,535"))?;
        let ttl = request
            .ttl_secs
            .map(|secs| u32::try_from(secs).unwrap_or(u32::MAX));
        let issued = tickets
            .issue_ingress(sandbox, port, ttl, now_secs())
            .context(TicketSnafu)?;
        let token = issued.token().to_owned();
        Ok(replayable(
            StatusCode::OK,
            &public::IngressTicket {
                url: format!(
                    "{}/sandbox/{sandbox}/{port}/?cap={token}",
                    shared.settings.data_plane_address.trim_end_matches('/')
                ),
                expires_at_ms: expires_ms(issued.expires_at()),
                ticket: token,
            },
            false,
        ))
    })();
    answer(result, OperationKind::Other)
}

/// The node knows every profile that it signs, so this needs no setting as a cell does.
async fn port_ticket<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path((target, port)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let result = (|| {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let port: u16 = port
            .parse()
            .map_err(|_| NodeApiError::invalid("port is 1 to 65,535"))?;
        let request: public::PortTicketRequest = decode(&body, false)?;
        let tickets = shared
            .tickets
            .as_ref()
            .ok_or_else(|| NodeApiError::unsupported("tickets: the node holds no signer"))?;
        let ttl = request
            .ttl_secs
            .map(|secs| u32::try_from(secs).unwrap_or(u32::MAX));
        let issued = tickets
            .issue_port(sandbox, port, ttl, now_secs())
            .context(TicketSnafu)?;
        Ok(replayable(
            StatusCode::OK,
            &public::PortTicket {
                sandbox_id: sandbox.to_string(),
                port: u32::from(port),
                expires_at_ms: expires_ms(issued.expires_at()),
                ticket: issued.into_token(),
            },
            false,
        ))
    })();
    answer(result, OperationKind::Other)
}

// ---- warm profiles: the tenant's stock of the node's own templates

/// The idempotency key a mutation of a resource that names no sandbox carries: required, and
/// checked against its route and body; the mutation itself is idempotent by its content.
fn keyed<T: serde::Serialize>(headers: &HeaderMap, route: DigestRoute, body: &T) -> Result<()> {
    let key = headers
        .get(IDEMPOTENCY_KEY)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| NodeApiError::invalid("Idempotency-Key is required"))?;
    IdempotencyKey::parse(key).context(DomainSnafu)?;
    let value =
        serde_json::to_value(body).map_err(|error| NodeApiError::invalid(error.to_string()))?;
    request_digest(route, &value).context(IdentitySnafu { what: "request" })?;
    Ok(())
}

async fn list_profiles<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let tenant = shared.credentials.tenant(&headers)?;
        let params = query_params(raw.as_deref());
        let limit = match param(&params, "limit") {
            Some(text) => text
                .parse::<usize>()
                .ok()
                .filter(|limit| (1..=1_000).contains(limit))
                .ok_or_else(|| NodeApiError::invalid("limit is 1 to 1,000"))?,
            None => 100,
        };
        let after = param(&params, "cursor").map(str::to_owned);
        let native = shared.settings.native();
        let list = shared
            .run(LaneKind::Reads, move |engine| {
                crate::profiles::list(engine, tenant, after.as_deref(), limit, &native)
            })
            .await?;
        Ok(replayable(StatusCode::OK, &list, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn get_profile<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(profile): Path<String>,
) -> Response {
    let result = async {
        let tenant = shared.credentials.tenant(&headers)?;
        let native = shared.settings.native();
        let found = shared
            .run(LaneKind::Reads, move |engine| {
                crate::profiles::get(engine, tenant, &profile, &native)
            })
            .await?;
        Ok(replayable(StatusCode::OK, &found, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn put_profile<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(profile): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let tenant = shared.credentials.tenant(&headers)?;
        let request: public::WarmProfileRequest = decode(&body, false)?;
        keyed(&headers, DigestRoute::WarmProfilesPut, &request)?;
        let native = shared.settings.native();
        let set = shared
            .run(LaneKind::Mutations, move |engine| {
                crate::profiles::put(engine, tenant, &profile, request, &native)
            })
            .await?;
        Ok(replayable(StatusCode::OK, &set, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn delete_profile<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(profile): Path<String>,
) -> Response {
    let result = async {
        let tenant = shared.credentials.tenant(&headers)?;
        keyed(
            &headers,
            DigestRoute::WarmProfilesDelete,
            &serde_json::Map::new(),
        )?;
        let native = shared.settings.native();
        let last = shared
            .run(LaneKind::Mutations, move |engine| {
                crate::profiles::delete(engine, tenant, &profile, &native)
            })
            .await?;
        Ok(replayable(StatusCode::OK, &last, false))
    };
    answer(result.await, OperationKind::Other)
}

// ---- what a standalone node does not offer

/// The resize after a resume that named a size: its operation is derived from the resume's,
/// so a retried resume resizes once.
fn resume_resize(resume: Mutation, target: agentrun_domain::Size) -> Result<Mutation> {
    let body = serde_json::json!({"vcpus": target.vcpus(), "mem_mib": target.mem_mib()});
    Ok(Mutation {
        operation_id: OperationId::resume_resize(resume.operation_id),
        digest: request_digest(DigestRoute::SandboxesResize, &body)
            .context(IdentitySnafu { what: "request" })?,
        run: None,
    })
}

// ---- the environment and the application

async fn environment_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let view = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.environment(sandbox)?)
            })
            .await?;
        let status: public::EnvironmentStatus = crate::record::same_shape(
            "an environment",
            &crate::control::environment_status(&view),
        )?;
        Ok(replayable(StatusCode::OK, &status, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn environment_update<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::UpdateEnvironmentRequest = decode(&body, false)?;
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesEnvironmentUpdate,
            &request,
        )?;
        let internal_request = agentrun_internal_api::models::UpdateEnvironmentRequest {
            operation_id: mutation.operation_id.uuid(),
            expected_epoch: request.expected_epoch.clone(),
            expected_revision: request.expected_revision,
            mode: crate::record::same_shape("an environment update mode", &request.mode)?,
            env: request.env.clone(),
            remove: request.remove.clone(),
            reader_gid: request.reader_gid,
        };
        let update = crate::control::environment_update_of(mutation, &internal_request)?;
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((engine.update_environment(sandbox, update)?, replayed))
            })
            .await?;
        let status: public::EnvironmentStatus = crate::record::same_shape(
            "an environment",
            &crate::control::environment_status(&view),
        )?;
        Ok(replayable(StatusCode::OK, &status, replayed))
    };
    answer(result.await, OperationKind::Other)
}

async fn application_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let view = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.application(sandbox)?)
            })
            .await?;
        let status: public::ApplicationStatus = crate::record::same_shape(
            "an application",
            &crate::control::application_status(&view)?,
        )?;
        Ok(replayable(StatusCode::OK, &status, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn application_restart<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::RestartApplicationRequest = decode(&body, false)?;
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesApplicationRestart,
            &request,
        )?;
        let restart = ApplicationRestartRequest {
            mutation,
            expected_epoch: request.expected_epoch.clone(),
            expected_revision: request.expected_revision,
            expected_generation: request.expected_generation,
            timeout: request.timeout_ms.map(Duration::from_millis),
        };
        let (view, replayed) = shared
            .run(LaneKind::Starts, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((engine.restart_application(sandbox, restart)?, replayed))
            })
            .await?;
        let status: public::ApplicationStatus = crate::record::same_shape(
            "an application",
            &crate::control::application_status(&view)?,
        )?;
        Ok(replayable(StatusCode::OK, &status, replayed))
    };
    answer(result.await, OperationKind::Other)
}

async fn network_policy_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let view = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.network_binding(sandbox)?)
            })
            .await?;
        let status: public::NetworkBindingStatus =
            crate::reads::public_of("a network binding", &crate::reads::binding_status(&view)?)?;
        Ok(replayable(StatusCode::OK, &status, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn network_policy_update<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::UpdateNetworkPolicyRequest = decode(&body, false)?;
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesNetworkPolicyUpdate,
            &request,
        )?;
        let native = shared.settings.native();
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                let current = engine.network_binding(sandbox)?.active_digest;
                let (mut binding, bound) = crate::start::public_update_binding(
                    &request.policy,
                    current.as_deref(),
                    &native,
                )?;
                let stated = agentrun_node::row_network(engine.get(sandbox)?.entry())
                    .and_then(|row| row.stated);
                binding.stated =
                    crate::start::restated(stated, &request.policy, &binding.policy_digest)?;
                if !replayed {
                    crate::start::check_update(&native, current.as_deref(), bound.as_ref())?;
                }
                let update = agentrun_node::PolicyUpdate {
                    mutation,
                    expected_revision: request.expected_revision,
                    binding,
                    budget: agentrun_node::MAX_POLICY_BUDGET,
                };
                Ok((engine.update_network_policy(sandbox, update)?, replayed))
            })
            .await?;
        let status: public::NetworkBindingStatus =
            crate::reads::public_of("a network binding", &crate::reads::binding_status(&view)?)?;
        Ok(replayable(StatusCode::OK, &status, replayed))
    };
    answer(result.await, OperationKind::Other)
}

async fn usage_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let view = shared
            .run(LaneKind::Reads, move |engine| Ok(engine.usage(sandbox)?))
            .await?;
        let usage: public::SandboxUsage =
            crate::reads::public_of("a usage reading", &crate::reads::usage_status(&view))?;
        Ok(replayable(StatusCode::OK, &usage, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn diagnostics_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let (from_ms, to_ms, limit) =
            crate::reads::diagnostics_query(&crate::control::query_params(raw.as_deref()))?;
        let range = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.read_diagnostics(sandbox, from_ms, to_ms, limit)?)
            })
            .await?;
        let read: public::SandboxDiagnostics = crate::reads::public_of(
            "a diagnostics read",
            &crate::reads::diagnostics_status(sandbox, &range)?,
        )?;
        Ok(replayable(StatusCode::OK, &read, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn exports_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let view = shared
            .run(LaneKind::Reads, move |engine| Ok(engine.exports(sandbox)?))
            .await?;
        let exports: public::SandboxExports =
            crate::reads::public_of("the exports", &crate::reads::exports_status(&view))?;
        Ok(replayable(StatusCode::OK, &exports, false))
    };
    answer(result.await, OperationKind::Other)
}

async fn sentry_dumps<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::SandboxSentryDumpsRequest = decode(&body, true)?;
        let answer = crate::control::sentry_dumps_of(&shared, sandbox, request.containers).await?;
        let dumps: public::SandboxSentryDumps = crate::reads::public_of("a sentry dump", &answer)?;
        Ok(replayable(StatusCode::OK, &dumps, false))
    };
    answer(result.await, OperationKind::Other)
}

// ---- snapshots: the tenant's checkpoints this node sealed

/// A page's `limit` (1 to 1,000, 100 by default) and `cursor`.
fn page_of(raw: Option<&str>) -> Result<(usize, Option<String>)> {
    let params = query_params(raw);
    let limit = match param(&params, "limit") {
        Some(text) => text
            .parse::<usize>()
            .ok()
            .filter(|limit| (1..=1_000).contains(limit))
            .ok_or_else(|| NodeApiError::invalid("limit is 1 to 1,000"))?,
        None => 100,
    };
    Ok((limit, param(&params, "cursor").map(str::to_owned)))
}

async fn list_snapshots<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let tenant = shared.credentials.tenant(&headers)?;
        let (limit, after) = page_of(raw.as_deref())?;
        let views = shared
            .run(LaneKind::Reads, move |engine| Ok(engine.snapshots(tenant)?))
            .await?;
        let mut snapshots: Vec<public::Snapshot> = views
            .iter()
            .map(crate::reads::snapshot_answer)
            .filter(|snapshot| {
                after
                    .as_ref()
                    .is_none_or(|after| snapshot.artifact_id.as_str() > after.as_str())
            })
            .collect();
        let more = snapshots.len() > limit;
        snapshots.truncate(limit);
        let next_cursor = more
            .then(|| snapshots.last().map(|last| last.artifact_id.clone()))
            .flatten();
        Ok(replayable(
            StatusCode::OK,
            &public::SnapshotList {
                snapshots,
                next_cursor,
            },
            false,
        ))
    };
    answer(result.await, OperationKind::Other)
}

/// The tenant's snapshot a path names; another tenant's, or one the node does not hold, is not
/// found.
fn snapshot_target<D: Driver + 'static>(
    shared: &Shared<D>,
    headers: &HeaderMap,
    artifact: &str,
) -> Result<(TenantId, agentrun_identity::ArtifactId)> {
    let tenant = shared.credentials.tenant(headers)?;
    let id = agentrun_identity::ArtifactId::parse(artifact)
        .map_err(|_| NodeApiError::not_found(format!("snapshot {artifact}")))?;
    if id.tenant() != tenant {
        return Err(NodeApiError::not_found(format!("snapshot {artifact}")));
    }
    Ok((tenant, id))
}

async fn get_snapshot<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(artifact): Path<String>,
) -> Response {
    let result = async {
        let (tenant, id) = snapshot_target(&shared, &headers, &artifact)?;
        let view = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.snapshot_of(tenant, id)?)
            })
            .await?
            .ok_or_else(|| NodeApiError::not_found(format!("snapshot {artifact}")))?;
        Ok(replayable(
            StatusCode::OK,
            &crate::reads::snapshot_answer(&view),
            false,
        ))
    };
    answer(result.await, OperationKind::Other)
}

/// A delete of a snapshot: the node drops its checkpoint and answers the final record,
/// `purged`. A snapshot a sandbox still stands on, or a publication runs on, is refused.
async fn delete_snapshot<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(artifact): Path<String>,
) -> Response {
    let result = async {
        let (tenant, id) = snapshot_target(&shared, &headers, &artifact)?;
        keyed(
            &headers,
            DigestRoute::SnapshotsDelete,
            &serde_json::Map::new(),
        )?;
        let view = shared
            .run(LaneKind::Mutations, move |engine| {
                let Some(view) = engine.snapshot_of(tenant, id)? else {
                    return Ok(None);
                };
                match engine.release_artifact(tenant, id) {
                    Ok(_) => Ok(Some(view)),
                    // A sandbox that stands on it, an archive or a publication holds it.
                    Err(EngineError::Unsupported { what, .. }) => {
                        Err(NodeApiError::refused(InternalCode::Conflict, what))
                    }
                    Err(error) => Err(error.into()),
                }
            })
            .await?
            .ok_or_else(|| NodeApiError::not_found(format!("snapshot {artifact}")))?;
        let mut answer = crate::reads::snapshot_answer(&view);
        answer.state = public::ArtifactState::Purged;
        answer.updated_at_ms = u64::try_from(now_secs()).unwrap_or(0).saturating_mul(1_000);
        Ok(replayable(StatusCode::OK, &answer, false))
    };
    answer(result.await, OperationKind::Other)
}

// ---- catalogs a standalone node keeps nothing in

/// The caller's own registered templates, network policy versions and toolkits: a standalone
/// node keeps none of these catalogs (its templates are bare names of its own configuration,
/// its policies inline documents, and a toolkit is built only for a cell), so each list is an
/// empty page; a write answers `unsupported_combination`.
async fn empty_catalog<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let result = (|| {
        shared.credentials.tenant(&headers)?;
        page_of(request.uri().query())?;
        let body = match request.uri().path() {
            "/v1/templates" => serde_json::to_value(public::TemplateList {
                templates: Vec::new(),
                next_cursor: None,
            }),
            "/v1/toolkits" => serde_json::to_value(public::ToolkitList {
                toolkits: Vec::new(),
                next_cursor: None,
            }),
            _ => serde_json::to_value(public::NetworkPolicyVersionList {
                versions: Vec::new(),
                next_cursor: None,
            }),
        }
        .map_err(|error| NodeApiError::invalid(error.to_string()))?;
        Ok(replayable(StatusCode::OK, &body, false))
    })();
    answer(result, OperationKind::Other)
}

/// A registered template (`owner/name`) on a standalone node: it holds none.
async fn no_registered_template<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
) -> Response {
    let result = shared.credentials.tenant(&headers).and_then(|_| {
        Err::<Response, _>(NodeApiError::not_found(format!(
            "template {owner}/{name}: a standalone node holds no registered template"
        )))
    });
    answer(result, OperationKind::Other)
}

async fn sub_resource<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
) -> Response {
    let result = sandbox_of(&shared, &headers, &target).and_then(|_| {
        Err::<Response, _>(NodeApiError::refused(
            InternalCode::Unsupported,
            "this sub-resource: its subsystem does not run on this node",
        ))
    });
    answer(result, OperationKind::Other)
}

async fn not_offered<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
) -> Response {
    let result = shared.credentials.tenant(&headers).and_then(|_| {
        Err::<Response, _>(NodeApiError::unsupported(
            "this resource on a standalone node",
        ))
    });
    answer(result, OperationKind::Other)
}

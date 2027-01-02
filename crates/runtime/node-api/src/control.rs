//! The node control routes (`/internal/v1/...`): the cell's verbs on this node, with its control
//! token.
//!
//! Every journaled mutation names its operation and its canonical request digest; the engine
//! journals the operation before its side effect, a replay under the same digest answers the
//! recorded outcome (`Idempotency-Replayed: true`) and another digest is `idempotency_conflict`.
//! A verb that names an incarnation or a run is refused at a mismatch, never guessed. Every
//! engine call runs in its lane. A create binds its live mounts and network beside its request;
//! a registered template or a published snapshot is resolved first. An archived resume's
//! restore, its fence and its status, a warm take, and the publication jobs of artifacts the
//! node holds run on the engine. A verb whose subsystem the engine does not run yet (templates
//! and toolkits, migrations, materializations) decodes its body and answers
//! `unsupported_combination`.

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::{Disposition, OperationKind, StackError};
use agentrun_identity::{
    ArtifactId, ExecutionId, InstanceId, OperationId, SandboxId, SemanticDigest, Tenancy, TenantId,
};
use agentrun_internal_api::models as internal;
use agentrun_metrics::Registry;
use agentrun_node::{
    ApplicationRestartRequest, ArchiveOwner, ArchivePlan, ArchivedLease, CancelOutcome,
    CondemnationMode, CreateOutcome, CreateRequest, DiscardOutcome, Engine, EnvironmentChange,
    EnvironmentUpdate, FenceOutcome, JobPhase, KillOutcome, LaneKind, Mutation, PatchRequest,
    PauseRequest, PublicationKind, PublicationOrder, PublicationStatus, RemoteCheckpoint,
    RemoteDisk, ResizeRequest, RestoreStatus, ResumeRequest, RollbackRequest, SandboxView,
    StartOptions, StartSource, WarmKillOutcome,
};
use agentrun_node_store::{NodeState, OperationPhase};
use agentrun_vmm_driver::Driver;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use http::StatusCode;
use snafu::ResultExt;

use crate::answer::{json, node_answer, replayable};
use crate::boundary::internal as decode;
use crate::error::{
    IdentitySnafu, NodeApiError, Result, StaleInstanceSnafu, StaleRunSnafu, StoreSnafu,
    UnknownActionSnafu,
};
use crate::facts::inventory::check_kind;
use crate::record::{
    Owner, beside, created_record, node_record, node_state, parse_uuid, resume_ready,
    served_from_of, spelled,
};
use crate::resolve::ArtifactResolver;
use crate::server::{Shared, journaled};
use crate::start::{
    Attempt, Registered, WorkloadStart, descriptor_artifact, lifecycle_policy, limits, live_mounts,
    network_binding, workload_start,
};

/// The node control routes.
#[derive(Debug)]
pub struct ControlVerbs;

impl ControlVerbs {
    /// The router of the node control routes, behind the control token and the inventory gate;
    /// `/metrics` serves `metrics` where given.
    pub(crate) fn router<D: Driver + 'static>(
        shared: Arc<Shared<D>>,
        metrics: Option<&'static Registry>,
    ) -> Router {
        let mut router = Router::new()
            .route("/internal/v1/sandboxes", post(create::<D>))
            .route("/internal/v1/sandboxes/query", post(query::<D>))
            .route("/internal/v1/sandboxes:materialize", post(materialize::<D>))
            .route(
                "/internal/v1/sandboxes/{target}",
                get(get_one::<D>)
                    .patch(patch::<D>)
                    .delete(delete::<D>)
                    .post(action::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/environment",
                get(environment_read::<D>).put(environment_update::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/application",
                get(application_read::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/application/restart",
                post(application_restart::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/network-policy",
                get(network_policy_read::<D>).put(network_policy_update::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/exports",
                get(exports_read::<D>).post(export::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/disk-versions",
                post(crate::disk_versions::cell_take::<D>)
                    .get(crate::disk_versions::cell_list::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/disk-versions/rules",
                put(crate::disk_versions::cell_rules::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/disk-versions/{version}",
                axum::routing::patch(crate::disk_versions::cell_amend::<D>)
                    .delete(crate::disk_versions::cell_delete::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/usage",
                get(usage_read::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/diagnostics",
                get(diagnostics_read::<D>),
            )
            .route(
                "/internal/v1/sandboxes/{target}/diagnostics/sentry-dumps",
                post(sentry_dumps::<D>),
            )
            .route("/internal/v1/warm:take", post(warm_take::<D>))
            .route("/internal/v1/warm:kill", post(warm_kill::<D>))
            .route("/internal/v1/warm:list", post(warm_list::<D>))
            .route("/internal/v1/template-targets", put(template_targets::<D>))
            .route(
                "/internal/v1/templates:prepare-startup",
                post(prepare_startup::<D>),
            )
            .route("/internal/v1/toolkits:build", post(toolkit_build::<D>))
            .route(
                "/internal/v1/toolkits/builds/{operation_id}",
                get(toolkit_build_status::<D>),
            )
            .route(
                "/internal/v1/operations/{operation_id}/disposition",
                get(disposition::<D>),
            )
            .route(
                "/internal/v1/artifacts/{target}/publication",
                put(publication_start::<D>)
                    .get(publication_status::<D>)
                    .delete(publication_cancel::<D>),
            )
            .route(
                "/internal/v1/artifacts/{target}",
                post(artifact_action::<D>),
            )
            .route(
                "/internal/v1/condemnations/{origin_id}/{condemnation_id}",
                put(condemnation::<D>).delete(condemnation_forget::<D>),
            )
            .route("/internal/v1/objects:verify", post(objects_verify::<D>))
            .route(
                "/internal/v1/network-policies:prepare",
                post(network_policies_prepare::<D>),
            );
        if let Some(registry) = metrics {
            router = router.route(
                "/metrics",
                get(move |State(shared): State<Arc<Shared<D>>>| async move {
                    metrics_read(&shared, registry).await
                }),
            );
        }
        router
            .route_layer(from_fn_with_state(shared.clone(), gate::<D>))
            .with_state(shared)
    }
}

/// The process's metrics: the engine states its gauges in the reads lane first, and reads there
/// what each VMM uses. A lane that closed for the stop leaves them as they were last stated.
async fn metrics_read<D: Driver + 'static>(
    shared: &Shared<D>,
    registry: &'static Registry,
) -> Response {
    let noted = shared
        .run(LaneKind::Reads, |engine| {
            engine.note_state();
            engine.note_usage();
            Ok(())
        })
        .await;
    if let Err(error) = noted {
        tracing::debug!(%error, "a scrape reads the gauges as they were last stated");
    }
    agentrun_telemetry::render_metrics(registry).await
}

/// The control token and the inventory gate.
async fn gate<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    request: Request,
    next: Next,
) -> Response {
    if let Err(error) = shared.credentials.control(request.headers()) {
        return refused(error);
    }
    if let Err(error) = shared.serving() {
        return refused(error);
    }
    next.run(request).await
}

/// The wire answer of an error of an operation that is not a create.
fn refused(error: NodeApiError) -> Response {
    wire(&error, OperationKind::Other)
}

/// The wire answer of an error; an unknown action answers `501`, never `404`.
pub(crate) fn wire(error: &NodeApiError, kind: OperationKind) -> Response {
    let mut answer = node_answer(error, kind);
    if matches!(error, NodeApiError::UnknownAction { .. }) {
        answer.status = StatusCode::NOT_IMPLEMENTED;
    }
    answer.into_response()
}

/// The answer of a handler's result.
pub(crate) fn answer(result: Result<Response>, kind: OperationKind) -> Response {
    match result {
        Ok(response) => response,
        Err(error) => wire(&error, kind),
    }
}

/// A sandbox ID of a path.
pub(crate) fn sandbox_id(text: &str) -> Result<SandboxId> {
    SandboxId::parse(text).context(IdentitySnafu { what: "sandbox ID" })
}

/// A path's last segment as a resource and its action (`{id}:{action}`).
pub(crate) fn split_action(target: &str) -> (&str, Option<&str>) {
    match target.split_once(':') {
        Some((id, action)) => (id, Some(action)),
        None => (target, None),
    }
}

/// The parameters of a query string; values are tokens that need no decoding.
pub(crate) fn query_params(raw: Option<&str>) -> Vec<(String, String)> {
    raw.unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((name, value)) => (name.to_owned(), value.to_owned()),
            None => (pair.to_owned(), String::new()),
        })
        .collect()
}

/// One parameter of a query string.
pub(crate) fn param<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

pub(crate) fn tenant_of(params: &[(String, String)]) -> Result<TenantId> {
    let text =
        param(params, "tenant_id").ok_or_else(|| NodeApiError::invalid("tenant_id is required"))?;
    TenantId::parse(text).context(IdentitySnafu { what: "tenant" })
}

/// A sandbox of another tenant than the request's is not here.
pub(crate) fn check_tenant(sandbox: &SandboxId, tenant: &str) -> Result<()> {
    if sandbox.tenant().as_str() == tenant {
        Ok(())
    } else {
        Err(NodeApiError::not_found(format!("sandbox {sandbox}")))
    }
}

/// The engine's mutation of a node mutation request.
pub(crate) fn mutation_of(
    request: &internal::NodeMutationRequest,
    sandbox: &SandboxId,
    run: Option<ExecutionId>,
) -> Result<Mutation> {
    check_tenant(sandbox, &request.tenant_id)?;
    Ok(Mutation {
        operation_id: OperationId::from_uuid(request.operation_id),
        digest: SemanticDigest::parse(&request.operation_digest).context(IdentitySnafu {
            what: "operation digest",
        })?,
        run,
    })
}

fn execution(id: agentrun_identity::Uuid) -> ExecutionId {
    ExecutionId::from_uuid(id)
}

fn tenancy(text: &str) -> Result<Tenancy> {
    text.parse::<u64>()
        .map(Tenancy)
        .map_err(|_| NodeApiError::invalid("a tenancy is a decimal u64"))
}

/// The wire record of a view, with the disk its row is charged.
fn record_of<D: Driver + 'static>(
    engine: &Engine<D>,
    view: &SandboxView,
    owner: &Owner,
) -> Result<internal::NodeSandboxRecord> {
    node_record(view, owner, beside(engine, view))
}

/// Runs a mutation of `sandbox` in `lane` and answers the record it leaves.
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
    let owner = shared.owner.clone();
    let work = move |engine: &Engine<D>| {
        let replayed = journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
        let view = call(engine)?;
        Ok((record_of(engine, &view, &owner)?, replayed))
    };
    let (record, replayed) = match lane {
        LaneKind::Captures => shared.run_capture(&sandbox, work).await?,
        lane => shared.run(lane, work).await?,
    };
    Ok(replayable(StatusCode::OK, &record, replayed))
}

// ---- create, query, get, patch, delete

async fn create<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    let created = create_inner(&shared, &body).await;
    if let Err(error) = &created {
        crate::placement::count_refused(error);
    }
    answer(created, OperationKind::Create)
}

async fn create_inner<D: Driver + 'static>(shared: &Shared<D>, body: &[u8]) -> Result<Response> {
    let request: internal::NodeCreateRequest = decode(body)?;
    let identity = shared.engine.identity();
    if request.expected_instance.node_id != identity.node_id().as_str()
        || request.expected_instance.instance_uid != identity.instance().uuid()
    {
        return StaleInstanceSnafu.fail();
    }
    let tenant =
        TenantId::parse(&request.workload.tenant_id).context(IdentitySnafu { what: "tenant" })?;
    let operation = OperationId::from_uuid(request.request_id);
    let sandbox =
        SandboxId::create_attempt(tenant, operation, identity.instance(), identity.node_tag());
    let digest = crate::start::digest_of("a create", &request)?;
    crate::start::ensure_policies(
        &shared.settings.native(),
        shared.settings.policy_sync.as_ref(),
        &tenant,
        &request.workload.network,
        Duration::from_millis(request.workload.budget_ms),
    )
    .await?;
    let not_after_ms = request
        .not_after
        .map(|ms| i64::try_from(ms).unwrap_or(i64::MAX));
    let start = workload_start(
        &request.workload,
        Some(&request.resources),
        Attempt {
            sandbox,
            placement_operation_id: None,
            target_instance: Some(identity.instance()),
            not_after_ms,
            digest,
        },
        shared.engine.settings().max_create_budget,
        shared.settings.native(),
    )?;
    let resolver = shared.settings.resolver.clone();
    let owner = shared.owner.clone();
    let restarted = start.options.restart_application;
    let (response, replayed) = shared
        .run(LaneKind::Starts, move |engine| {
            let outcome = start_workload(engine, resolver.as_deref(), start)?;
            let view = &outcome.sandbox;
            let record = created_record(view, &owner, beside(engine, view), restarted)?;
            Ok((
                internal::NodeCreateResponse {
                    outcome: internal::NodeCreateOutcome::Ready,
                    sandbox: Some(record),
                    error: None,
                    boot: None,
                    timing: None,
                    served_from: served_from_of(&outcome.sandbox),
                },
                outcome.replayed,
            ))
        })
        .await?;
    Ok(replayable(StatusCode::CREATED, &response, replayed))
}

/// The resolver of a registered artifact, or the refusal of a node that has none.
fn resolver_of(resolver: Option<&dyn ArtifactResolver>) -> Result<&dyn ArtifactResolver> {
    resolver.ok_or_else(|| {
        NodeApiError::unsupported(
            "a registered artifact the node does not hold: this node resolves none",
        )
    })
}

/// The pull of the registered template `template` names, or none where the node holds it: its
/// documents read through the resolver, its VM built by the engine.
pub(crate) fn registered_pull<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: Option<&dyn ArtifactResolver>,
    template: &internal::RegisteredTemplateRef,
    reference: &str,
    budget: std::time::Duration,
) -> Result<Option<agentrun_node::TemplatePull>> {
    if engine.holds_template(reference) {
        return Ok(None);
    }
    let pulled = resolver_of(resolver)?
        .template(template, reference, deadline_of(budget))
        .context(crate::error::ResolveSnafu {
            what: "a registered template",
        })
        .and_then(|root| Ok(engine.registered_pull(root)?));
    if let Err(error) = &pulled {
        tracing::warn!(template = %reference, %error, "a registered template's pull is refused");
    }
    pulled.map(Some)
}

/// The pull of `create`'s boot of the registered template `template`, or none where the node
/// holds it: the boot then opens the tools files the version pins, which are held first, within
/// the create's budget. The tools pool lets go of a file no push names while the node still
/// holds a template that pins it.
fn boot_pull<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: Option<&dyn ArtifactResolver>,
    template: &internal::RegisteredTemplateRef,
    create: &mut CreateRequest,
) -> Result<Option<agentrun_node::TemplatePull>> {
    let StartSource::Template { reference } = &create.source else {
        return Err(NodeApiError::invalid("a boot names its template"));
    };
    let pull = registered_pull(engine, resolver, template, reference, create.budget)?;
    if pull.is_none() {
        let started = std::time::Instant::now();
        engine.hold_pinned_files(template, create.budget)?;
        create.budget = create.budget.saturating_sub(started.elapsed());
        if create.budget.is_zero() {
            return Err(NodeApiError::from(
                agentrun_node::EngineError::BudgetExhausted {
                    what: "the fetch of the template's tools files spent the attempt's budget"
                        .to_owned(),
                    location: snafu::location!(),
                },
            ));
        }
    }
    Ok(pull)
}

/// The Unix milliseconds at which a start of `budget` from now gives up.
pub(crate) fn deadline_of(budget: std::time::Duration) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
    now.saturating_add(u64::try_from(budget.as_millis()).unwrap_or(u64::MAX))
}

/// Runs a workload's start: a create with what it binds beside its request, a pull of the
/// registered template it boots, or a fetch of the published snapshot it restores.
pub(crate) fn start_workload<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: Option<&dyn ArtifactResolver>,
    start: WorkloadStart,
) -> Result<CreateOutcome> {
    let WorkloadStart {
        mut create,
        options,
        registered,
        warm,
        closure,
        unbound,
    } = start;
    if unbound.is_some() {
        return Err(NodeApiError::invalid(
            "a start runs once the policies of its network are read",
        ));
    }
    if let Some(build) = warm {
        let pull = match registered {
            None => None,
            Some(Registered::Template(template)) => {
                boot_pull(engine, resolver, &template, &mut create)?
            }
            // Stock restored from a registered template's startup checkpoint: the node that
            // holds it restores it as it lies, any other fetches it as a restore does.
            Some(Registered::Snapshot(source, template)) => {
                let StartSource::Checkpoint { artifact_id } = &create.source else {
                    return Err(NodeApiError::invalid("a restore names its checkpoint"));
                };
                if engine.holds_artifact(artifact_id) {
                    return Ok(engine.build_stock(create, build, None, options)?);
                }
                let Closure {
                    remote,
                    disks,
                    held: _held,
                } = match closure {
                    Some(closure) => closure,
                    None => published_restore(
                        engine,
                        resolver,
                        &source,
                        template.as_deref(),
                        &mut create,
                        &options,
                    )?,
                };
                return Ok(
                    engine.build_stock_from_published(create, build, remote, disks, options)?
                );
            }
        };
        return Ok(engine.build_stock(create, build, pull, options)?);
    }
    match registered {
        None => Ok(engine.create_placed(create, options)?),
        Some(Registered::Template(template)) => {
            let pulled = boot_pull(engine, resolver, &template, &mut create)?;
            match pulled {
                Some(pull) => Ok(engine.create_pulling_with(create, pull, options)?),
                None => Ok(engine.create_placed(create, options)?),
            }
        }
        Some(Registered::Snapshot(source, template)) => {
            if let StartSource::Checkpoint { artifact_id } = &create.source
                && engine.holds_artifact(artifact_id)
            {
                return Ok(engine.create_placed(create, options)?);
            }
            let Closure {
                remote,
                disks,
                held: _held,
            } = match closure {
                Some(closure) => closure,
                None => published_restore(
                    engine,
                    resolver,
                    &source,
                    template.as_deref(),
                    &mut create,
                    &options,
                )?,
            };
            Ok(engine.create_from_published_with(create, remote, disks, options)?)
        }
    }
}

/// What a restore fetches of a published checkpoint.
#[derive(Clone, Debug)]
pub(crate) struct Closure {
    /// The checkpoint, by its files.
    pub(crate) remote: RemoteCheckpoint,
    /// Its chained disks.
    pub(crate) disks: Vec<RemoteDisk>,
    /// What keeps the closure on the node, where it was laid out before its restore.
    pub(crate) held: Option<Arc<agentrun_node_store::SealGuard>>,
}

/// Resolves the published checkpoint `source` names for a restore on a node that does not hold
/// it, and readies its template within the start's budget, which it spends.
fn published_restore<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: Option<&dyn ArtifactResolver>,
    source: &internal::AuthorizedArtifactDescriptor,
    template: Option<&internal::RegisteredTemplateRef>,
    create: &mut CreateRequest,
    options: &StartOptions,
) -> Result<Closure> {
    let started = std::time::Instant::now();
    let budget = create.budget;
    let (closure, pull) =
        resolve_published(engine, resolver, source, template, create, options, budget)?;
    if let Some(pull) = pull {
        engine.pull_for_restore(&pull, budget.saturating_sub(started.elapsed()))?;
    }
    if template.is_some() {
        create.budget = budget.saturating_sub(started.elapsed());
        if create.budget.is_zero() {
            return Err(NodeApiError::from(
                agentrun_node::EngineError::BudgetExhausted {
                    what: "the template's pull spent the attempt's budget".to_owned(),
                    location: snafu::location!(),
                },
            ));
        }
    }
    Ok(closure)
}

/// Resolves the published checkpoint `source` names for the restore `create`, within `budget`:
/// its closure, and the pull of its template the restore waits for, where it waits for one. The
/// checkpoint lies over its template's images and tools image, so a node that does not hold the
/// template holds its tools image and maps each image from the device that serves it while the
/// template's pull runs in the background, where it serves the images; otherwise it pulls the
/// template first.
pub(crate) fn resolve_published<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: Option<&dyn ArtifactResolver>,
    source: &internal::AuthorizedArtifactDescriptor,
    template: Option<&internal::RegisteredTemplateRef>,
    create: &CreateRequest,
    options: &StartOptions,
    budget: std::time::Duration,
) -> Result<(Closure, Option<agentrun_node::TemplatePull>)> {
    let started = std::time::Instant::now();
    let left = || budget.saturating_sub(started.elapsed());
    let (mut remote, disks) = resolver_of(resolver)?
        .checkpoint(
            source,
            create.sandbox_id,
            internal::ResumeMode::MemoryRestore,
            deadline_of(budget),
        )
        .context(crate::error::ResolveSnafu {
            what: "a published snapshot",
        })?;
    let mut waits = None;
    if let Some(template) = template {
        let reference = template.artifact_id.clone();
        if let Some(pull) = registered_pull(engine, resolver, template, &reference, left())? {
            if engine.serve_images_for_restore(&pull, remote.served.as_mut(), options, left())? {
                engine.pull_in_background(pull, crate::distribution::PULL_BUDGET);
            } else {
                waits = Some(pull);
            }
        }
    }
    let closure = Closure {
        remote,
        disks,
        held: None,
    };
    Ok((closure, waits))
}

async fn query<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>, body: Bytes) -> Response {
    answer(query_inner(&shared, &body).await, OperationKind::Other)
}

async fn query_inner<D: Driver + 'static>(shared: &Shared<D>, body: &[u8]) -> Result<Response> {
    let request: internal::NodeSandboxQueryRequest = decode(body)?;
    let tenant = TenantId::parse(&request.tenant_id).context(IdentitySnafu { what: "tenant" })?;
    let after = request
        .cursor
        .as_deref()
        .map(|cursor| sandbox_id(cursor).map(|id| id.to_string()))
        .transpose()?;
    let states: Option<Vec<NodeState>> = request
        .states
        .as_ref()
        .map(|states| states.iter().copied().map(node_state).collect());
    let labels = request.labels.clone().unwrap_or_default();
    let limit = usize::try_from(request.limit.clamp(1, 1_000)).unwrap_or(1_000);
    let owner = shared.owner.clone();
    let page = shared
        .run(LaneKind::Reads, move |engine| {
            let mut rows: Vec<_> = engine
                .store()
                .live_rows()
                .into_iter()
                .filter(|row| row.record.tenant_id == tenant)
                .filter(|row| {
                    states
                        .as_ref()
                        .is_none_or(|states| states.contains(&row.state))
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
                sandboxes.push(record_of(engine, &view, &owner)?);
            }
            Ok(internal::NodeSandboxQueryResponse {
                sandboxes,
                next_cursor,
            })
        })
        .await?;
    Ok(json(StatusCode::OK, &page))
}

async fn get_one<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    answer(
        get_inner(&shared, &target, raw.as_deref()).await,
        OperationKind::Other,
    )
}

async fn get_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    target: &str,
    raw: Option<&str>,
) -> Result<Response> {
    let (id, action) = split_action(target);
    if let Some(action) = action {
        return UnknownActionSnafu { action }.fail();
    }
    let sandbox = sandbox_id(id)?;
    let params = query_params(raw);
    check_tenant(&sandbox, tenant_of(&params)?.as_str())?;
    let owner = shared.owner.clone();
    let record = shared
        .run(LaneKind::Reads, move |engine| {
            let view = engine.get(sandbox)?;
            record_of(engine, &view, &owner)
        })
        .await?;
    Ok(json(StatusCode::OK, &record))
}

async fn patch<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    answer(
        patch_inner(&shared, &target, &body).await,
        OperationKind::Other,
    )
}

async fn patch_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    target: &str,
    body: &[u8],
) -> Result<Response> {
    let (id, action) = split_action(target);
    if let Some(action) = action {
        return UnknownActionSnafu { action }.fail();
    }
    let sandbox = sandbox_id(id)?;
    let request: internal::NodeSandboxPatchRequest = decode(body)?;
    let mutation = mutation_of(&request.mutation, &sandbox, None)?;
    let patch = PatchRequest {
        mutation,
        labels: request.labels.map(|labels| labels.into_iter().collect()),
        lifecycle: request
            .lifecycle
            .as_ref()
            .map(crate::start::lifecycle_patch),
    };
    record_verb(
        shared,
        LaneKind::Mutations,
        sandbox,
        mutation,
        move |engine| Ok(engine.patch(sandbox, patch)?),
    )
    .await
}

async fn delete<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    answer(
        delete_inner(&shared, &target, raw.as_deref()).await,
        OperationKind::Other,
    )
}

async fn delete_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    target: &str,
    raw: Option<&str>,
) -> Result<Response> {
    let (id, action) = split_action(target);
    if let Some(action) = action {
        return UnknownActionSnafu { action }.fail();
    }
    let sandbox = sandbox_id(id)?;
    let params = query_params(raw);
    let fence = match (param(&params, "tenancy"), param(&params, "execution_id")) {
        (None, None) => None,
        (Some(tenancy_text), Some(execution_text)) => {
            let execution = ExecutionId::from_uuid(parse_uuid("execution_id", execution_text)?);
            Some((tenancy(tenancy_text)?, execution))
        }
        _ => {
            return Err(NodeApiError::invalid(
                "tenancy and execution_id are named together or not at all",
            ));
        }
    };
    shared
        .run(LaneKind::Mutations, move |engine| {
            let view = engine.get(sandbox)?;
            let record = &view.entry().record;
            if let Some((tenancy, execution)) = fence
                && (record.tenancy != tenancy
                    || record.execution_id.is_some_and(|held| held != execution))
            {
                return StaleRunSnafu {
                    sandbox: sandbox.to_string(),
                }
                .fail();
            }
            engine.delete_row(sandbox, Some(view.generation()))?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ---- the actions of a sandbox

async fn action<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    answer(
        action_inner(&shared, &target, &body).await,
        OperationKind::Other,
    )
}

async fn action_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    target: &str,
    body: &[u8],
) -> Result<Response> {
    let (id, action) = split_action(target);
    let action = action.unwrap_or_default();
    let known = matches!(
        action,
        "kill"
            | "pause"
            | "resume"
            | "rollback"
            | "resize"
            | "touch"
            | "cancel-create"
            | "checkpoint-rootfs"
            | "fork-source"
            | "hold-inbound"
            | "release-inbound"
            | "restore"
            | "restore-status"
            | "fence-restore"
            | "discard-superseded-run"
            | "publish-template"
    );
    if !known {
        return UnknownActionSnafu { action }.fail();
    }
    let sandbox = sandbox_id(id)?;
    match action {
        "kill" => kill(shared, sandbox, body).await,
        "pause" => pause(shared, sandbox, body).await,
        "resume" => resume(shared, sandbox, body).await,
        "rollback" => rollback(shared, sandbox, body).await,
        "resize" => resize(shared, sandbox, body).await,
        "touch" => {
            let request: internal::NodeMutationRequest = decode(body)?;
            let mutation = mutation_of(&request, &sandbox, None)?;
            record_verb(
                shared,
                LaneKind::Mutations,
                sandbox,
                mutation,
                move |engine| Ok(engine.touch(sandbox, mutation)?),
            )
            .await
        }
        "cancel-create" => cancel_create(shared, sandbox, body).await,
        "checkpoint-rootfs" => checkpoint_rootfs(shared, sandbox, body).await,
        "fork-source" => fork_source(shared, sandbox, body).await,
        "hold-inbound" => crate::mobility::hold_inbound(shared, sandbox, body).await,
        "release-inbound" => crate::mobility::release_inbound(shared, body).await,
        "restore" => restore(shared, sandbox, body).await,
        "restore-status" => restore_status(shared, sandbox, body).await,
        "fence-restore" => fence_restore(shared, sandbox, body).await,
        "discard-superseded-run" => discard_superseded_run(shared, sandbox, body).await,
        _ => publish_template(shared, sandbox, body).await,
    }
}

/// A publication of the running sandbox as a template version: started on a thread of its
/// own and answered `202`; the cell reads its outcome from the operation's disposition.
async fn publish_template<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeTemplatePublishRequest = decode(body)?;
    let Some(publications) = shared.settings.publications.clone() else {
        return Err(NodeApiError::unsupported("a template publication"));
    };
    shared.serving()?;
    if request.sandbox_id != sandbox.to_string() {
        return Err(NodeApiError::invalid(
            "the request names another sandbox than its route",
        ));
    }
    let mutation = mutation_of(&request.mutation, &sandbox, None)?;
    let network = published_network(shared, &sandbox.tenant(), request.startup.as_ref()).await?;
    publications.start(
        shared.engine.clone(),
        shared.settings.resolver.clone(),
        shared.owner.clone(),
        sandbox,
        mutation,
        request,
        network,
    )?;
    let operation = mutation.operation_id.uuid();
    Ok(json(
        StatusCode::ACCEPTED,
        &internal::NodeOperationAccepted {
            operation_id: operation,
            disposition_url: format!(
                "node://{}/internal/v1/operations/{operation}/disposition",
                shared.engine.identity().node_id()
            ),
            current_phase: internal::NodeOperationPhase::Checkpointing,
        },
    ))
}

/// What the guest that a publication boots for `startup` is bound to, its policies read first;
/// none where none boots, or where this node runs no native network.
async fn published_network<D: Driver + 'static>(
    shared: &Shared<D>,
    tenant: &TenantId,
    startup: Option<&internal::NodePublishStartup>,
) -> Result<Option<agentrun_node::NetworkBinding>> {
    let boots =
        |s: &&internal::NodePublishStartup| s.snapshot_of != internal::StartupSnapshotOf::Source;
    let Some(startup) = startup.filter(boots) else {
        return Ok(None);
    };
    let native = shared.settings.native();
    let Some(network) = &startup.network else {
        if native.enabled {
            return Err(NodeApiError::invalid(
                "a publication that boots its version names the guest's network",
            ));
        }
        return Ok(None);
    };
    let sync = shared.settings.policy_sync.as_ref();
    let budget = shared.engine.settings().max_create_budget;
    crate::start::ensure_policies(&native, sync, tenant, network, budget).await?;
    crate::start::network_binding(network, tenant, &native)
}

/// A persistent root-disk checkpoint: the frozen cut and its hold, answered `202` once the
/// node owns the capture and its guest runs again; the export is the maintenance loop's.
async fn checkpoint_rootfs<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeRootfsCheckpointRequest = decode(body)?;
    let mutation = mutation_of(&request.mutation, &sandbox, None)?;
    let accepted = shared
        .run(LaneKind::Mutations, move |engine| {
            Ok(engine.checkpoint_rootfs(sandbox, mutation)?)
        })
        .await?;
    Ok(json(
        StatusCode::ACCEPTED,
        &internal::NodeRootfsCheckpointAccepted {
            operation_id: accepted.operation.uuid(),
            blocks: accepted.blocks,
            installs_revision: accepted.installs_revision,
        },
    ))
}

async fn kill<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeKillRequest = decode(body)?;
    let fence = request
        .run
        .as_ref()
        .map(|run| Ok::<_, NodeApiError>((tenancy(&run.tenancy)?, execution(run.execution_id))))
        .transpose()?;
    let mutation = mutation_of(&request.mutation, &sandbox, fence.map(|(_, run)| run))?;
    record_verb(shared, LaneKind::Ends, sandbox, mutation, move |engine| {
        if let Some((tenancy, _)) = fence {
            let held = engine.get(sandbox)?;
            if held.entry().record.tenancy != tenancy
                && !journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?
            {
                return StaleRunSnafu {
                    sandbox: sandbox.to_string(),
                }
                .fail();
            }
        }
        match engine.kill(sandbox, mutation)? {
            KillOutcome::Ended(view) => Ok(view),
            KillOutcome::Unrecorded(_) => Ok(engine.get(sandbox)?),
        }
    })
    .await
}

async fn pause<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodePauseRequest = decode(body)?;
    if let Some(plan) = &request.handoff {
        return crate::mobility::handoff_pause(shared, sandbox, &request, plan).await;
    }
    // `reuse` is a hint of how often the snapshot is restored, never a promise: the node prices
    // a clone of the checkpoint at its first restore either way.
    let mutation = mutation_of(&request.mutation, &sandbox, None)?;
    let guests = shared.engine.settings().guest_profile();
    let archives = guests.admits(agentrun_artifact_format::GuestOperation::Archive);
    let plan = pause_plan(&request)?.filter(|plan| {
        let by_tenant = plan.owner == ArchiveOwner::Node && request.tenant_delay == Some(true);
        archives || !by_tenant
    });
    let pause = PauseRequest {
        mutation,
        filesystem_only: request.kind == internal::PauseKind::FilesystemOnly,
        drop_page_cache: request.drop_page_cache.unwrap_or(false),
        hook_timeout_ms: request.hook_timeout_ms.map(u64::from),
        archived: plan.is_some(),
    };
    record_verb(
        shared,
        LaneKind::Captures,
        sandbox,
        mutation,
        move |engine| Ok(engine.pause_archived(sandbox, pause, plan)?),
    )
    .await
}

/// The archive a pause owes: an archived pause archives at once and answers to its operation;
/// a local pause with a delay is archived by the node itself that many seconds after its seal.
/// A delay beside an archived retention, and either with no archive target, is refused.
pub(crate) fn pause_plan(request: &internal::NodePauseRequest) -> Result<Option<ArchivePlan>> {
    let target = request
        .archive_target
        .unwrap_or(internal::ArchiveTarget::ObjectStorage);
    let plan = match (request.retention, request.archive_after_secs) {
        (internal::PauseRetention::Archived, Some(_)) => {
            return Err(NodeApiError::unsupported(
                "an archive delay beside an archived retention",
            ));
        }
        (internal::PauseRetention::Archived, None) => Some(ArchivePlan {
            owner: ArchiveOwner::Operation,
            delay_secs: 0,
        }),
        (internal::PauseRetention::NodeLocal, Some(delay_secs)) => Some(ArchivePlan {
            owner: ArchiveOwner::Node,
            delay_secs,
        }),
        (internal::PauseRetention::NodeLocal, None) => None,
    };
    if plan.is_some() && target == internal::ArchiveTarget::None {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Conflict,
            "an archive needs the tenant's archive target",
        ));
    }
    Ok(plan)
}

/// Runs a start of `sandbox` and answers its ready answer. `restarted` says the start replaced
/// the application, which the ready guest then started anew.
async fn ready_verb<D, F>(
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
    let owner = shared.owner.clone();
    let (ready, replayed) = shared
        .run(LaneKind::Starts, move |engine| {
            let replayed = journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
            let view = call(engine)?;
            let ready = resume_ready(&view, &owner, beside(engine, &view), restarted)?;
            Ok((ready, replayed))
        })
        .await?;
    Ok(replayable(StatusCode::OK, &ready, replayed))
}

async fn resume<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeResumeRequest = decode(body)?;
    check_tenant(&sandbox, &request.tenant_id)?;
    if let Some(limits_asked) = &request.limits {
        // Limits come with a vCPU count: the API server resizes with them after the resume.
        limits(limits_asked)?;
        if request.vcpus.is_none() {
            return Err(NodeApiError::invalid("a resume names limits with vcpus"));
        }
    }
    let mutation = Mutation {
        operation_id: OperationId::from_uuid(request.operation_id),
        digest: SemanticDigest::parse(&request.operation_digest).context(IdentitySnafu {
            what: "operation digest",
        })?,
        run: None,
    };
    let restart_application = request.restart_application == Some(true);
    let resume = ResumeRequest {
        mutation,
        vcpus: request.vcpus,
        mem_mib: request.mem_mib,
        restart_application,
    };
    let owner = shared.owner.clone();
    let (restored, paused) = shared
        .run(LaneKind::Reads, move |engine| {
            let Ok(view) = engine.get(sandbox) else {
                return Ok((None, None));
            };
            match archived_replay(&view, &mutation) {
                // The replay answers as the restore it replays did.
                Some(Ok(())) => {
                    let known = beside(engine, &view);
                    let ready = resume_ready(&view, &owner, known, restart_application)?;
                    Ok((Some(ready), None))
                }
                Some(Err(error)) => Err(error),
                None if view.state() == NodeState::Running => Ok((None, None)),
                None => Ok((None, crate::record::stated_network(view.entry())?)),
            }
        })
        .await?;
    if let Some(ready) = restored {
        return Ok(replayable(StatusCode::OK, &ready, true));
    }
    let authority = request.network_authority;
    if let Some(kept) = paused {
        // The tenant's ceiling may have changed since the sandbox was paused.
        let network = crate::start::restored_network(&kept, &authority);
        if network.policy != kept.policy {
            crate::start::ensure_policies(
                &shared.settings.native(),
                shared.settings.policy_sync.as_ref(),
                &sandbox.tenant(),
                &network,
                shared.engine.settings().max_create_budget,
            )
            .await?;
        }
    }
    ready_verb(
        shared,
        sandbox,
        mutation,
        restart_application,
        move |engine| Ok(engine.resume_under(sandbox, resume, Some(&authority))?),
    )
    .await
}

/// A resume that replays an archived resume this node restored: the row's run is the execution
/// derived from an attempt of the resume's operation at the row's tenancy. The same digest answers
/// the run; another is `idempotency_conflict`. None where the row is no such run.
fn archived_replay(view: &SandboxView, mutation: &Mutation) -> Option<Result<()>> {
    let record = &view.entry().record;
    if view.state() != NodeState::Running || record.tenancy == Tenancy::BIRTH {
        return None;
    }
    let attempt = OperationId::resume_attempt(mutation.operation_id, record.tenancy.0);
    if record.execution_id != Some(ExecutionId::resume_execution(attempt)) {
        return None;
    }
    if record.create_digest == Some(mutation.digest) {
        Some(Ok(()))
    } else {
        Some(Err(NodeApiError::from(
            agentrun_node::EngineError::IdempotencyConflict {
                operation: mutation.operation_id,
                location: snafu::location!(),
            },
        )))
    }
}

async fn rollback<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeRollbackRequest = decode(body)?;
    let artifact_id = descriptor_artifact(&request.source)?;
    let mutation = mutation_of(
        &request.mutation,
        &sandbox,
        Some(execution(request.execution_id)),
    )?;
    ready_verb(shared, sandbox, mutation, false, move |engine| {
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

async fn resize<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeResizeRequest = decode(body)?;
    let mutation = mutation_of(&request.mutation, &sandbox, None)?;
    let resize = ResizeRequest {
        mutation,
        vcpus: request.vcpus,
        mem_mib: request.mem_mib,
        limits: Some(limits(&request.limits)?),
        budget: Some(Duration::from_millis(request.budget_ms.max(1))),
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

/// The engine's create of an archived resume's restore.
fn restore_create<D: Driver + 'static>(
    engine: &Engine<D>,
    sandbox: SandboxId,
    request: &internal::NodeRestoreRequest,
) -> Result<CreateRequest> {
    let spec = &request.restore_spec;
    Ok(CreateRequest {
        sandbox_id: sandbox,
        placement_operation_id: None,
        target_instance: Some(engine.identity().instance()),
        not_after_ms: None,
        budget: engine.settings().max_create_budget,
        digest: SemanticDigest::parse(&request.operation_digest).context(IdentitySnafu {
            what: "operation digest",
        })?,
        source: StartSource::Checkpoint {
            artifact_id: descriptor_artifact(&request.source)?,
        },
        size: None,
        vcpus_resize: None,
        mem_resize: None,
        class: match spec.class {
            internal::SandboxClass::LatencySensitive => {
                agentrun_domain::SandboxClass::LatencySensitive
            }
            internal::SandboxClass::BestEffort => agentrun_domain::SandboxClass::BestEffort,
        },
        limits: limits(&spec.limits)?,
        lifecycle: lifecycle_policy(&spec.effective_lifecycle),
        labels: spec.labels.clone().into_iter().collect(),
        metadata: std::collections::BTreeMap::new(),
        disk_mib: None,
    })
}

/// The running deadline an inherited restore keeps: the one its request states, at least 1 s
/// ahead of `now_ms`. The run's TTL stays what its lifecycle says, for the next run that starts
/// it. None where the restore starts the TTL again, and for a deadline past the longest TTL,
/// which no run counts down.
fn kept_deadline(request: &internal::NodeRestoreRequest, now_ms: i64) -> Option<i64> {
    let longest = i64::try_from(agentrun_domain::TTL_SECS_MAX).unwrap_or(i64::MAX) * 1_000;
    (request.expiry == Some(internal::RestoreExpiry::Inherited)
        && request.expires_at > 0
        && request.expires_at.saturating_sub(now_ms) <= longest)
        .then(|| request.expires_at.max(now_ms.saturating_add(1_000)))
}

async fn restore<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeRestoreRequest = decode(body)?;
    check_tenant(&sandbox, &request.tenant_id)?;
    if InstanceId::from_uuid(request.instance_uid) != shared.engine.identity().instance() {
        return StaleInstanceSnafu.fail();
    }
    check_kind(&shared.engine, &shared.settings, request.virt)?;
    let activation_pause = request.activation == Some(internal::RestoreActivation::Pause);
    // The application is replaced once the restored guest is ready, under the environment its
    // memory kept; a restore that stays paused runs no application to replace.
    let restart_application = request.restart_application == Some(true);
    if restart_application && activation_pause {
        return Err(NodeApiError::invalid(
            "a restore that stays paused restarts no application",
        ));
    }
    let diagnostics = crate::start::diagnostics_of(
        request
            .diagnostics
            .as_ref()
            .or(request.restore_spec.diagnostics.as_ref()),
    )?;
    if request
        .replica_period_secs
        .is_some_and(|period| period < crate::mobility::MIN_REPLICA_PERIOD_SECS)
    {
        return Err(NodeApiError::invalid(
            "a replica period is at least 30 seconds",
        ));
    }
    let lease = ArchivedLease {
        tenancy: tenancy(&request.tenancy)?,
        lease_until_ms: request.lease_expires_at,
        execution: Some(ExecutionId::from_uuid(request.execution_id)),
    };
    // Its place in the restore gate before its wait for the lane: past the bound another node is
    // asked at once. A restore the node knows is asked again for its answer, and needs none.
    let known = shared
        .run(LaneKind::Reads, move |engine| {
            Ok(engine.restore_status(sandbox, lease.tenancy)? != RestoreStatus::Unknown)
        })
        .await?;
    let place = (!known).then(|| shared.engine.hold_restore()).transpose()?;
    let spec = &request.restore_spec;
    // The restored guest's egress is admitted as its start's was: with no binding it has none.
    let tenant = sandbox.tenant();
    let network =
        crate::start::restored_network(&spec.effective_network, &request.network_authority);
    let native = shared.settings.native();
    crate::start::ensure_restored(
        shared,
        &request.source,
        sandbox,
        &network,
        shared.engine.settings().max_create_budget,
    )
    .await?;
    let options = StartOptions {
        mounts: live_mounts(spec.mounts.as_ref(), spec.live_fs.as_ref())?,
        network: crate::start::restored_binding(
            &spec.effective_network,
            &network,
            &tenant,
            &native,
        )?,
        // The restored guest holds its toolkit mounts and exports: the run serves them again.
        toolkits: crate::start::restored_toolkits(
            spec.toolkit_mounts.as_ref(),
            spec.export_path.as_ref(),
            spec.exports.as_ref(),
        ),
        archive_target: Some(request.archive_target.to_string()),
        archive_after_secs: request.archive_after_secs,
        replica_period_secs: request.replica_period_secs,
        activation_pause,
        place_held: place.is_some(),
        inbound_hold: request.inbound_hold,
        deadline_ms: kept_deadline(&request, shared.engine.now_ms()),
        created_at_ms: Some(spec.created_at),
        restart_application,
        diagnostics,
        early_kill: spec.memory_guard.as_ref().map(|guard| guard.early_kill),
        idle_reclaim: crate::start::idle_reclaim_of(spec.idle_reclaim.as_ref())?,
        roots: crate::start::root_set(&request.rootfs),
        envd: spec.envd.clone().map(|daemon| agentrun_node::EnvdDefaults {
            user: daemon.user,
            workdir: daemon.cwd,
        }),
        ..StartOptions::default()
    };
    let resolver = shared.settings.resolver.clone();
    let owner = shared.owner.clone();
    let (ready, replayed) = shared
        .run(LaneKind::Starts, move |engine| {
            let _place = place;
            let create = restore_create(engine, sandbox, &request)?;
            let artifact = descriptor_artifact(&request.source)?;
            // The kept copy restores as it lies; a checkpoint the node does not hold is
            // fetched from its publication.
            let resolve = |left| {
                let resolver = resolver.as_deref();
                let Some(resolver) = resolver.filter(|_| !engine.holds_artifact(&artifact)) else {
                    return Ok(None);
                };
                let closure = resolver
                    .checkpoint(
                        &request.source,
                        sandbox,
                        request.resume_mode,
                        deadline_of(left),
                    )
                    .context(crate::error::ResolveSnafu {
                        what: "an archived checkpoint",
                    })?;
                Ok::<_, NodeApiError>(Some(closure))
            };
            let outcome = engine.restore_archived_from(create, lease, options, resolve)?;
            let view = outcome.sandbox;
            let known = beside(engine, &view);
            let ready = resume_ready(&view, &owner, known, restart_application)?;
            Ok((ready, outcome.replayed))
        })
        .await?;
    Ok(replayable(StatusCode::OK, &ready, replayed))
}

async fn restore_status<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeRestoreAttempt = decode(body)?;
    let tenancy = tenancy(&request.tenancy)?;
    let owner = shared.owner.clone();
    let answer = shared
        .run(LaneKind::Reads, move |engine| {
            let state = engine.restore_status(sandbox, tenancy)?;
            let ready = match state {
                RestoreStatus::Running => {
                    let view = engine.get(sandbox)?;
                    Some(resume_ready(&view, &owner, beside(engine, &view), false)?)
                }
                _ => None,
            };
            Ok(internal::NodeRestoreStatus {
                state: match state {
                    RestoreStatus::Running => internal::NodeRestoreState::Running,
                    RestoreStatus::Restoring => internal::NodeRestoreState::Restoring,
                    RestoreStatus::Failed => internal::NodeRestoreState::Failed,
                    RestoreStatus::Unknown => internal::NodeRestoreState::Unknown,
                },
                ready,
            })
        })
        .await?;
    Ok(json(StatusCode::OK, &answer))
}

async fn fence_restore<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeRestoreFence = decode(body)?;
    let tenancy = tenancy(&request.tenancy)?;
    let owner = shared.owner.clone();
    let answer = shared
        .run(LaneKind::Ends, move |engine| {
            let (outcome, ready) = match engine.fence_restore(sandbox, tenancy)? {
                FenceOutcome::Fenced => (internal::NodeRestoreFenceOutcome::Fenced, None),
                FenceOutcome::Failed => (internal::NodeRestoreFenceOutcome::Failed, None),
                FenceOutcome::Restoring => (internal::NodeRestoreFenceOutcome::Restoring, None),
                FenceOutcome::Restored => {
                    let view = engine.get(sandbox)?;
                    let ready = resume_ready(&view, &owner, beside(engine, &view), false)?;
                    (internal::NodeRestoreFenceOutcome::Running, Some(ready))
                }
            };
            Ok(internal::NodeRestoreFenceAnswer { outcome, ready })
        })
        .await?;
    Ok(json(StatusCode::OK, &answer))
}

async fn discard_superseded_run<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeDiscardRunRequest = decode(body)?;
    let tenancy = tenancy(&request.tenancy)?;
    let execution = agentrun_identity::ExecutionId::from_uuid(request.execution_id);
    // A discard names the exact incarnation: another one's run is not this node's.
    let outcome =
        if InstanceId::from_uuid(request.instance_uid) != shared.engine.identity().instance() {
            internal::NodeDiscardRunOutcome::Stale
        } else {
            shared
                .run(LaneKind::Ends, move |engine| {
                    Ok(
                        match engine.discard_superseded_run(sandbox, tenancy, execution)? {
                            DiscardOutcome::Discarded => internal::NodeDiscardRunOutcome::Discarded,
                            DiscardOutcome::AlreadyEnded => {
                                internal::NodeDiscardRunOutcome::AlreadyEnded
                            }
                            DiscardOutcome::Stale => internal::NodeDiscardRunOutcome::Stale,
                        },
                    )
                })
                .await?
        };
    Ok(json(
        StatusCode::OK,
        &internal::NodeDiscardRunAnswer { outcome },
    ))
}

async fn cancel_create<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeCancelCreateRequest = decode(body)?;
    let instance = InstanceId::from_uuid(request.instance_uid);
    if instance != shared.engine.identity().instance() {
        return StaleInstanceSnafu.fail();
    }
    let owner = shared.owner.clone();
    let answer = shared
        .run(LaneKind::Ends, move |engine| {
            Ok(match engine.cancel_create(sandbox, None)? {
                CancelOutcome::Ended => internal::NodeCancelCreateAnswer {
                    outcome: internal::NodeCancelCreateOutcome::Ended,
                    sandbox: None,
                },
                CancelOutcome::Ready(view) => internal::NodeCancelCreateAnswer {
                    outcome: internal::NodeCancelCreateOutcome::Ready,
                    sandbox: Some(record_of(engine, &view, &owner)?),
                },
            })
        })
        .await?;
    Ok(json(StatusCode::OK, &answer))
}

// ---- warm stock

async fn warm_take<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    answer(warm_take_inner(&shared, &body).await, OperationKind::Create)
}

async fn warm_take_inner<D: Driver + 'static>(shared: &Shared<D>, body: &[u8]) -> Result<Response> {
    let request: internal::NodeTakeRequest = decode(body)?;
    let Some(named) = &request.expected_instance else {
        return Err(NodeApiError::invalid("a take names the node it asks"));
    };
    if !crate::take::names_this_node(shared, named) {
        // A take at another incarnation is retried once the owner is known again.
        return Err(crate::error::NotServingSnafu {
            phase: "another incarnation",
        }
        .build());
    }
    let answer = match crate::take::run(shared, &request, None, None).await? {
        crate::take::Took::Sandbox { record, .. } => internal::NodeTakeResponse {
            outcome: internal::NodeTakeOutcome::Taken,
            sandbox: Some(*record),
            stock: None,
            error: None,
        },
        // Stock held by a probe is named, so the caller asks this node again at once; a plain
        // `no_warm` carries no error.
        crate::take::Took::NoWarm { stock_held } => internal::NodeTakeResponse {
            outcome: internal::NodeTakeOutcome::NoWarm,
            sandbox: None,
            stock: None,
            error: stock_held.then(|| internal::InternalError {
                code: internal::InternalErrorCode::StockHeld,
                message: "a probe holds the idle stock of the key".to_owned(),
                public_detail: None,
                retryable: true,
                request_id: crate::answer::request_id(),
            }),
        },
        // The caller counts what it is charged for: it has to hear which stock went.
        crate::take::Took::Lost {
            sandbox,
            ended,
            error,
        } => {
            tracing::warn!(%sandbox, ended, %error, cause = %StackError::last(&*error),
                "a take failed and lost its stock");
            internal::NodeTakeResponse {
                outcome: internal::NodeTakeOutcome::Failed,
                sandbox: None,
                stock: Some(internal::NodeTakeLostStock {
                    sandbox_id: sandbox.to_string(),
                    ended,
                }),
                error: Some(
                    crate::answer::node_answer(&*error, OperationKind::Create)
                        .body(crate::answer::request_id()),
                ),
            }
        }
    };
    Ok(json(StatusCode::OK, &answer))
}

async fn warm_kill<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    answer(warm_kill_inner(&shared, &body).await, OperationKind::Other)
}

async fn warm_kill_inner<D: Driver + 'static>(shared: &Shared<D>, body: &[u8]) -> Result<Response> {
    let request: internal::NodeWarmKillRequest = decode(body)?;
    let sandbox = sandbox_id(&request.sandbox_id)?;
    check_tenant(&sandbox, &request.tenant_id)?;
    let tenant = sandbox.tenant();
    let owner = shared.owner.clone();
    let answer = shared
        .run(LaneKind::Ends, move |engine| {
            let record = |engine: &Engine<D>| -> Result<Option<internal::NodeSandboxRecord>> {
                match engine.store().row(&sandbox) {
                    Some(_) => Ok(Some(record_of(engine, &engine.get(sandbox)?, &owner)?)),
                    None => Ok(None),
                }
            };
            Ok(match engine.kill_warm(tenant, sandbox)? {
                WarmKillOutcome::Ended => internal::NodeWarmKillResponse {
                    outcome: internal::NodeWarmKillOutcome::Killed,
                    sandbox: record(engine)?,
                },
                WarmKillOutcome::Taken => internal::NodeWarmKillResponse {
                    outcome: internal::NodeWarmKillOutcome::Taken,
                    sandbox: record(engine)?,
                },
                WarmKillOutcome::HeldForOffer => internal::NodeWarmKillResponse {
                    outcome: internal::NodeWarmKillOutcome::HeldForOffer,
                    sandbox: None,
                },
                WarmKillOutcome::Busy => internal::NodeWarmKillResponse {
                    outcome: internal::NodeWarmKillOutcome::Busy,
                    sandbox: None,
                },
                // A row of the ID that is no stock was taken, or never was stock.
                WarmKillOutcome::NotFound => match engine.store().row(&sandbox) {
                    Some(row) if row.state != NodeState::Ended => internal::NodeWarmKillResponse {
                        outcome: internal::NodeWarmKillOutcome::Taken,
                        sandbox: record(engine)?,
                    },
                    _ => internal::NodeWarmKillResponse {
                        outcome: internal::NodeWarmKillOutcome::NotFound,
                        sandbox: None,
                    },
                },
            })
        })
        .await?;
    Ok(json(StatusCode::OK, &answer))
}

/// The most sandboxes a warm listing answers.
const WARM_LIST_MAX: usize = 1_024;

async fn warm_list<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    answer(warm_list_inner(&shared, &body), OperationKind::Other)
}

/// The idle stock of a tenant and key, oldest first: what no take, probe or kill claims.
fn warm_list_inner<D: Driver + 'static>(shared: &Shared<D>, body: &[u8]) -> Result<Response> {
    let request: internal::NodeWarmListRequest = decode(body)?;
    let tenant = TenantId::parse(&request.tenant_id).context(IdentitySnafu { what: "tenant" })?;
    let now_ms = shared.engine.wall_clock_ms();
    let mut idle: Vec<_> = shared
        .engine
        .warm_index()
        .list()
        .into_iter()
        .filter(|stock| stock.tenant == tenant && stock.key == request.key)
        .filter(|stock| stock.claim.is_none())
        .collect();
    idle.sort_by_key(|stock| stock.ready_at_ms);
    let truncated = idle.len() > WARM_LIST_MAX;
    idle.truncate(WARM_LIST_MAX);
    let sandboxes = idle
        .into_iter()
        .map(|stock| internal::NodeWarmListed {
            sandbox_id: stock.sandbox_id.to_string(),
            ready_age_secs: u64::try_from(now_ms.saturating_sub(stock.ready_at_ms) / 1_000)
                .unwrap_or(0),
            held_for_offer: stock.held_for_offer.is_some(),
        })
        .collect();
    Ok(json(
        StatusCode::OK,
        &internal::NodeWarmListResponse {
            sandboxes,
            truncated,
        },
    ))
}

// ---- the operations' dispositions

async fn disposition<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(operation): Path<String>,
) -> Response {
    answer(
        disposition_inner(&shared, &operation).await,
        OperationKind::Other,
    )
}

fn wire_disposition(disposition: Disposition) -> internal::Disposition {
    match disposition {
        Disposition::NotApplied => internal::Disposition::NotApplied,
        Disposition::Applied => internal::Disposition::Applied,
        Disposition::Gone => internal::Disposition::Gone,
        Disposition::StillRunning | Disposition::Indeterminate => {
            internal::Disposition::Indeterminate
        }
    }
}

fn wire_phase(phase: OperationPhase) -> internal::NodeOperationPhase {
    match phase {
        OperationPhase::Prepared => internal::NodeOperationPhase::Prepared,
        OperationPhase::Checkpointing => internal::NodeOperationPhase::Checkpointing,
        OperationPhase::Sealed => internal::NodeOperationPhase::Sealed,
        OperationPhase::Restoring => internal::NodeOperationPhase::Restoring,
        OperationPhase::Applied => internal::NodeOperationPhase::Applied,
        OperationPhase::Failed => internal::NodeOperationPhase::Failed,
    }
}

async fn disposition_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    operation: &str,
) -> Result<Response> {
    let operation = OperationId::from_uuid(parse_uuid("an operation", operation)?);
    if let Some(answer) = shared
        .settings
        .publications
        .as_ref()
        .and_then(|publications| publications.disposition(operation.uuid()))
    {
        return Ok(json(StatusCode::OK, &answer));
    }
    if let Some(answer) = shared.prepares.disposition(operation.uuid()) {
        return Ok(json(StatusCode::OK, &answer));
    }
    if let Some(answer) = shared.sources.disposition(operation.uuid()) {
        return Ok(json(StatusCode::OK, &answer));
    }
    let owner = shared.owner.clone();
    let policies = shared.settings.policies.clone();
    let request_id = crate::answer::request_id();
    let answer = shared
        .run(LaneKind::Reads, move |engine| {
            let store = engine.store();
            for shard in store.shards() {
                let Some(entry) = shard.journal().get(&operation).context(StoreSnafu)? else {
                    continue;
                };
                let sandbox = entry.record.sandbox_id;
                let view = engine.get(sandbox).ok();
                let disposition = match (entry.record.disposition, entry.in_flight()) {
                    (Some(disposition), _) => wire_disposition(disposition),
                    (None, true) => internal::Disposition::Indeterminate,
                    (None, false) if entry.record.phase == OperationPhase::Applied => {
                        internal::Disposition::Applied
                    }
                    (None, false) => internal::Disposition::NotApplied,
                };
                let error = entry.record.error.as_ref().and_then(|section| {
                    let value = serde_json::to_value(section).ok()?;
                    let code = value.get("code")?.as_str()?;
                    let code = code
                        .parse::<agentrun_error::InternalCode>()
                        .map(|code| {
                            crate::answer::node_answer(
                                &NodeApiError::refused(code, ""),
                                OperationKind::Other,
                            )
                            .code
                        })
                        .ok()
                        .or_else(|| spelled(code))?;
                    Some(internal::InternalError {
                        code,
                        message: value
                            .get("message")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        public_detail: None,
                        retryable: value
                            .get("retryable")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                        request_id,
                    })
                });
                let record = view
                    .as_ref()
                    .map(|view| record_of(engine, view, &owner))
                    .transpose()?;
                let (pause_sealed, fork_source_sealed) = sealed_of(
                    engine,
                    &owner,
                    policies.as_ref(),
                    &entry,
                    view.as_ref(),
                    record.as_ref(),
                );
                return Ok(internal::NodeOperationDisposition {
                    operation_id: operation.uuid(),
                    disposition,
                    phase: wire_phase(entry.record.phase),
                    execution_id: view
                        .as_ref()
                        .and_then(SandboxView::execution_id)
                        .map(|id| id.uuid()),
                    sandbox: record,
                    pause_sealed,
                    fork_source_sealed,
                    checkpoint_failure: None,
                    error,
                    updated_at: entry
                        .completed_at_ms
                        .or_else(|| view.as_ref().map(|view| view.entry().updated_at_ms))
                        .unwrap_or(0),
                    template_published: engine.publication_outcome(&entry),
                });
            }
            // A root-disk checkpoint's operation names its cut row.
            if let Some(cut) = engine.rootfs_disposition(operation)? {
                let view = engine.get(cut.sandbox).ok();
                return Ok(internal::NodeOperationDisposition {
                    operation_id: operation.uuid(),
                    disposition: wire_disposition(cut.disposition),
                    phase: wire_phase(cut.phase),
                    execution_id: view
                        .as_ref()
                        .and_then(SandboxView::execution_id)
                        .map(|id| id.uuid()),
                    sandbox: view
                        .as_ref()
                        .map(|view| record_of(engine, view, &owner))
                        .transpose()?,
                    pause_sealed: None,
                    fork_source_sealed: None,
                    checkpoint_failure: None,
                    error: cut.reason.map(|message| internal::InternalError {
                        code: internal::InternalErrorCode::PublicationFailed,
                        message,
                        public_detail: None,
                        retryable: false,
                        request_id,
                    }),
                    updated_at: cut.changed_at_ms,
                    template_published: None,
                });
            }
            // A create's operation names its row.
            for shard in store.shards() {
                let Some(row) = shard
                    .read(|view| view.row_by_placement(&operation))
                    .context(StoreSnafu)?
                else {
                    continue;
                };
                let view = engine.get(row.sandbox_id)?;
                let in_flight = matches!(row.state, NodeState::Creating | NodeState::Restoring);
                return Ok(internal::NodeOperationDisposition {
                    operation_id: operation.uuid(),
                    disposition: if in_flight {
                        internal::Disposition::Indeterminate
                    } else {
                        internal::Disposition::Applied
                    },
                    phase: if in_flight {
                        internal::NodeOperationPhase::Restoring
                    } else {
                        internal::NodeOperationPhase::Applied
                    },
                    execution_id: view.execution_id().map(|id| id.uuid()),
                    sandbox: Some(record_of(engine, &view, &owner)?),
                    pause_sealed: None,
                    fork_source_sealed: None,
                    checkpoint_failure: None,
                    error: None,
                    updated_at: row.updated_at_ms,
                    template_published: None,
                });
            }
            // A take of running stock journals nothing: its operation names the row it took.
            for shard in store.shards() {
                let Some(row) = shard
                    .read(|view| view.row_by_take(&operation))
                    .context(StoreSnafu)?
                else {
                    continue;
                };
                let view = engine.get(row.sandbox_id)?;
                return Ok(internal::NodeOperationDisposition {
                    operation_id: operation.uuid(),
                    disposition: internal::Disposition::Applied,
                    phase: internal::NodeOperationPhase::Applied,
                    execution_id: view.execution_id().map(|id| id.uuid()),
                    sandbox: Some(record_of(engine, &view, &owner)?),
                    pause_sealed: None,
                    fork_source_sealed: None,
                    checkpoint_failure: None,
                    error: None,
                    updated_at: row.updated_at_ms,
                    template_published: None,
                });
            }
            Err(NodeApiError::not_found(format!("operation {operation}")))
        })
        .await?;
    Ok(json(StatusCode::OK, &answer))
}

/// What an applied pause or fork source sealed, as its disposition names it: the paused row's
/// checkpoint, or the snapshot a fork source captured with its parent running on.
fn sealed_of<D: Driver + 'static>(
    engine: &Engine<D>,
    owner: &Owner,
    policies: Option<&agentrun_node::policies::PolicyCatalog>,
    entry: &agentrun_node_store::OperationEntry,
    view: Option<&SandboxView>,
    record: Option<&internal::NodeSandboxRecord>,
) -> (
    Option<internal::NodePauseSealed>,
    Option<internal::NodeForkSourceSealed>,
) {
    if entry.record.phase != OperationPhase::Applied {
        return (None, None);
    }
    let Ok(request) = agentrun_node::OperationRequest::of(entry) else {
        return (None, None);
    };
    match request {
        agentrun_node::OperationRequest::Pause { artifact_id, .. } => {
            let Some(view) = view.filter(|view| view.checkpoint() == Some(artifact_id)) else {
                return (None, None);
            };
            let Ok(artifact) = crate::cell::sealed_descriptor(engine, owner, &artifact_id) else {
                return (None, None);
            };
            let Ok(checkpoint) = engine.checkpoint_record(&artifact_id) else {
                return (None, None);
            };
            let sealed = internal::NodePauseSealed {
                sandbox_id: view.sandbox_id().to_string(),
                source_execution_id: record
                    .and_then(|record| record.execution_id)
                    .unwrap_or_else(|| entry.operation_id.uuid()),
                tenancy: checkpoint.tenancy.to_string(),
                state: internal::node_pause_sealed::State::PausedLocalReady,
                resume_mode: if checkpoint.memory_form == "filesystem_only" {
                    internal::ResumeMode::ColdBoot
                } else {
                    internal::ResumeMode::MemoryRestore
                },
                artifact,
                expires_at: record.map_or(0, |record| record.expires_at),
            };
            (Some(sealed), None)
        }
        agentrun_node::OperationRequest::ForkSource { artifact_id, .. } => {
            let (Some(view), Ok(artifact)) = (
                view,
                crate::cell::sealed_descriptor(engine, owner, &artifact_id),
            ) else {
                return (None, None);
            };
            let Some(execution) = view.execution_id() else {
                return (None, None);
            };
            // A child on another node binds the parent's inline policy from this document.
            let content = record.map_or(Ok(None), |record| {
                crate::start::inline_content(policies, &record.effective_network)
            });
            let network_policy_content = content.unwrap_or_else(|error| {
                tracing::warn!(%error, "a fork source's inline policy does not read");
                None
            });
            let sealed = internal::NodeForkSourceSealed {
                network_policy_content,
                sandbox_id: view.sandbox_id().to_string(),
                execution_id: execution.uuid(),
                continuation: internal::ParentContinuation::Continued,
                artifact,
            };
            (None, Some(sealed))
        }
        _ => (None, None),
    }
}

// ---- a cell's fork: its source and its children

/// A cell's fork source: an online capture of the parent under the fork's operation, as a
/// snapshot is, whose checkpoint is the artifact the operation derives. What is refused at once is
/// answered here. The rest is answered `202` before the capture, which waits for the sandbox and
/// its guest's hook: the coordinator reads the seal, or why there is none, from the disposition. A
/// redelivery starts nothing beside a capture that runs, and replays a sealed checkpoint.
async fn fork_source<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeForkSourceRequest = decode(body)?;
    let mutation = mutation_of(&request.mutation, &sandbox, None)?;
    let expected = ArtifactId::of_operation(
        false,
        sandbox.tenant(),
        mutation.operation_id,
        agentrun_identity::ArtifactPurpose::ForkSource,
    );
    if request.artifact_id != expected.to_string() {
        return Err(NodeApiError::invalid(format!(
            "a fork source of operation {} seals {expected}, not {}",
            mutation.operation_id, request.artifact_id
        )));
    }
    let snapshot = agentrun_node::SnapshotRequest {
        mutation,
        hook_timeout_ms: request.hook_timeout_ms.map(u64::from),
    };
    let operation = mutation.operation_id.uuid();
    if let Some(taken) = shared.sources.take(operation)? {
        shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.check_fork_source(sandbox, &mutation)?)
            })
            .await?;
        let engine = shared.engine.clone();
        tokio::spawn(capture_source(
            engine,
            taken,
            sandbox,
            snapshot,
            request.not_after_ms,
        ));
    }
    Ok(json(
        StatusCode::ACCEPTED,
        &internal::NodeOperationAccepted {
            operation_id: operation,
            // The node by its ID: the cell reaches it at the address its table holds.
            disposition_url: format!(
                "node://{}/internal/v1/operations/{operation}/disposition",
                shared.engine.identity().node_id()
            ),
            current_phase: internal::NodeOperationPhase::Prepared,
        },
    ))
}

/// Captures a fork source that was answered `202`, in the lane of captures. A refusal that
/// passes is forgotten, as one that the journal has: the coordinator asks again, or reads it there.
async fn capture_source<D: Driver + 'static>(
    engine: Engine<D>,
    taken: crate::sources::Taken,
    sandbox: SandboxId,
    request: agentrun_node::SnapshotRequest,
    not_after_ms: Option<i64>,
) {
    let operation = request.mutation.operation_id;
    let source = engine.clone();
    let capture = move || {
        let captured = source.fork_source(sandbox, request, not_after_ms);
        let error = captured.err()?;
        let known = source.has_operation(sandbox, operation).unwrap_or(true);
        Some((error, known))
    };
    let lanes = engine.lanes();
    match lanes.run_capture(sandbox.tenant(), capture).await {
        Ok(None) => {}
        Ok(Some((error, known))) => {
            tracing::info!(%sandbox, %operation, %error, "a fork source was not captured");
            let error = NodeApiError::from(error);
            if !known && !agentrun_error::ErrorExt::is_retryable(&error) {
                taken.refuse(&error);
            }
        }
        Err(error) => {
            tracing::warn!(%sandbox, %operation, %error, "a fork source found no place in its lane");
        }
    }
}

async fn materialize<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    answer(
        materialize_inner(&shared, &body).await,
        OperationKind::Create,
    )
}

/// A cell fork's child: an ordinary restore of the fork's checkpoint under the child's derived
/// ID, from the sealed checkpoint where this node holds it, else from its publication. The
/// child's create digest derives from the fork's operation and the slot, so a redelivery answers
/// the child already restored. A refusal answers `rejected` with its error (the coordinator
/// moves a retryable one to its next candidate); a start whose outcome the node cannot say is
/// an error, which the coordinator holds unknown.
async fn materialize_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeMaterializeRequest = decode(body)?;
    let identity = shared.engine.identity();
    if request.expected_instance.node_id != identity.node_id().as_str()
        || request.expected_instance.instance_uid != identity.instance().uuid()
    {
        return StaleInstanceSnafu.fail();
    }
    let sandbox = sandbox_id(&request.sandbox_id)?;
    check_tenant(&sandbox, &request.tenant_id)?;
    if let Err(error) = check_kind(&shared.engine, &shared.settings, request.virt) {
        return Ok(json(StatusCode::OK, &rejected(request.slot, &error)));
    }
    crate::start::ensure_restored(
        shared,
        &request.source,
        sandbox,
        &request.network,
        shared.engine.settings().max_create_budget,
    )
    .await?;
    let network = network_binding(
        &request.network,
        &sandbox.tenant(),
        &shared.settings.native(),
    )?;
    let slot = request.slot;
    let create = CreateRequest {
        sandbox_id: sandbox,
        placement_operation_id: None,
        target_instance: Some(identity.instance()),
        not_after_ms: None,
        budget: shared.engine.settings().max_create_budget,
        digest: SemanticDigest::of_bytes(format!("{}:{slot}", request.operation_id).as_bytes()),
        source: StartSource::Checkpoint {
            artifact_id: descriptor_artifact(&request.source)?,
        },
        size: None,
        vcpus_resize: None,
        mem_resize: None,
        class: crate::start::class(request.class),
        limits: limits(&request.limits)?,
        lifecycle: lifecycle_policy(&request.effective_lifecycle),
        labels: request.labels.clone().into_iter().collect(),
        metadata: std::collections::BTreeMap::new(),
        disk_mib: None,
    };
    let mut start = WorkloadStart {
        create,
        options: StartOptions {
            network,
            archive_target: Some(request.archive_target.to_string()),
            archive_after_secs: request.archive_after_secs,
            replica_period_secs: request.replica_period_secs,
            fork_child: true,
            early_kill: request.memory_guard.as_ref().map(|guard| guard.early_kill),
            idle_reclaim: crate::start::idle_reclaim_of(request.idle_reclaim.as_ref())?,
            roots: crate::start::root_set(&request.rootfs),
            ..StartOptions::default()
        },
        registered: Some(Registered::Snapshot(Box::new(request.source.clone()), None)),
        warm: None,
        closure: None,
        unbound: None,
    };
    let resolver = shared.settings.resolver.clone();
    let owner = shared.owner.clone();
    // The child waits for its place before it waits for the lane, and holds neither meanwhile:
    // what the lane starts goes on.
    let until = std::time::Instant::now() + start.create.budget;
    let started = match shared.engine.hold_child(until).await {
        Err(error) => Err(error.into()),
        Ok(place) => {
            start.options.place_held = true;
            shared
                .run(LaneKind::Starts, move |engine| {
                    let _place = place;
                    start.create.budget =
                        until.saturating_duration_since(std::time::Instant::now());
                    let outcome = start_workload(engine, resolver.as_deref(), start)?;
                    record_of(engine, &outcome.sandbox, &owner)
                })
                .await
        }
    };
    let result = match started {
        Ok(record) => internal::NodeMaterializeResult {
            outcome: internal::NodeMaterializeOutcome::Ready,
            slot,
            sandbox: Some(record),
            error: None,
        },
        Err(error) if refused_before_start(&error) => rejected(slot, &error),
        Err(error) => return Err(error),
    };
    Ok(json(StatusCode::OK, &result))
}

/// A child that this node refused, with its error.
fn rejected(slot: u32, error: &NodeApiError) -> internal::NodeMaterializeResult {
    let wire = node_answer(error, OperationKind::Create);
    internal::NodeMaterializeResult {
        outcome: internal::NodeMaterializeOutcome::Rejected,
        slot,
        sandbox: None,
        error: Some(wire.body(crate::answer::request_id())),
    }
}

/// Whether a child's start was refused before it took any effect: a refusal the node answers
/// with a closed code that is not ambiguous. Anything else leaves the child unknown.
fn refused_before_start(error: &NodeApiError) -> bool {
    use agentrun_error::ErrorExt;
    match error.status_code() {
        agentrun_error::StatusCode::Internal(code) => {
            use agentrun_error::InternalCode as C;
            !matches!(
                code,
                C::Ambiguous
                    | C::VmmFailed
                    | C::StartFailed
                    | C::GuestNotReady
                    | C::BudgetExhausted
                    | C::StoreFailed
                    | C::BackingFailed
            )
        }
        agentrun_error::StatusCode::Public(answer) => !matches!(
            answer.code,
            agentrun_error::PublicCode::Internal
                | agentrun_error::PublicCode::CreateOutcomeAmbiguous
                | agentrun_error::PublicCode::OperationOutcomeAmbiguous
        ),
    }
}

// ---- reads of a sandbox's network binding, usage and exports

/// The sandbox a read's path names, checked against the tenant its query names.
fn read_target(target: &str, raw: Option<&str>) -> Result<SandboxId> {
    let sandbox = sandbox_id(target)?;
    check_tenant(&sandbox, tenant_of(&query_params(raw))?.as_str())?;
    Ok(sandbox)
}

async fn network_policy_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let sandbox = read_target(&target, raw.as_deref())?;
        let view = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.network_binding(sandbox)?)
            })
            .await?;
        Ok(json(StatusCode::OK, &crate::reads::binding_status(&view)?))
    };
    answer(result.await, OperationKind::Other)
}

async fn usage_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let sandbox = read_target(&target, raw.as_deref())?;
        let view = shared
            .run(LaneKind::Reads, move |engine| Ok(engine.usage(sandbox)?))
            .await?;
        Ok(json(StatusCode::OK, &crate::reads::usage_status(&view)))
    };
    answer(result.await, OperationKind::Other)
}

async fn diagnostics_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let sandbox = read_target(&target, raw.as_deref())?;
        let (from_ms, to_ms, limit) =
            crate::reads::diagnostics_query(&query_params(raw.as_deref()))?;
        let range = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.read_diagnostics(sandbox, from_ms, to_ms, limit)?)
            })
            .await?;
        Ok(json(
            StatusCode::OK,
            &crate::reads::diagnostics_status(sandbox, &range)?,
        ))
    };
    answer(result.await, OperationKind::Other)
}

async fn exports_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let sandbox = read_target(&target, raw.as_deref())?;
        let view = shared
            .run(LaneKind::Reads, move |engine| Ok(engine.exports(sandbox)?))
            .await?;
        Ok(json(StatusCode::OK, &crate::reads::exports_status(&view)))
    };
    answer(result.await, OperationKind::Other)
}

// ---- the environment and the application

/// The wire status of an environment view.
pub(crate) fn environment_status(
    view: &agentrun_node::EnvironmentView,
) -> internal::EnvironmentStatus {
    internal::EnvironmentStatus {
        epoch: view.epoch.clone(),
        revision: view.revision,
        names: view.names.clone(),
        agent_applied: view.agent_applied,
        file_applied: view.file_applied,
        envd_applied: view.envd_applied,
        envd_pending: view.envd_pending.then_some(true),
        operation_id: view.operation_id.map(|operation| operation.uuid()),
        failure: view.failure.clone(),
        reader_gid: view.reader_gid.map(u64::from),
    }
}

/// The wire status of an application view.
pub(crate) fn application_status(
    view: &agentrun_node::ApplicationView,
) -> Result<internal::ApplicationStatus> {
    let phase = spelled::<internal::ApplicationPhase>(&view.phase)
        .ok_or_else(|| NodeApiError::invalid(format!("an application phase {}", view.phase)))?;
    Ok(internal::ApplicationStatus {
        generation: view.generation,
        phase,
        environment_epoch: view.environment_epoch.clone(),
        environment_revision: view.environment_revision,
        execution_id: None,
        failure: view.failure.clone(),
        operation_id: view.operation_id.map(|operation| operation.to_string()),
    })
}

/// The engine's update of the wire's environment update.
pub(crate) fn environment_update_of(
    mutation: Mutation,
    update: &internal::UpdateEnvironmentRequest,
) -> Result<EnvironmentUpdate> {
    let reader_gid = update
        .reader_gid
        .map(|gid| {
            u32::try_from(gid)
                .ok()
                .filter(|gid| *gid != u32::MAX)
                .ok_or_else(|| NodeApiError::invalid("a reader group is at most 4294967294"))
        })
        .transpose()?;
    let entries: std::collections::BTreeMap<String, String> =
        update.env.clone().into_iter().collect();
    agentrun_node::check_environment(&entries)
        .map_err(|error| NodeApiError::invalid(error.to_string()))?;
    let change = match update.mode {
        internal::EnvironmentUpdateMode::Replace => {
            if !update.remove.is_empty() {
                return Err(NodeApiError::invalid("a replace removes no name"));
            }
            EnvironmentChange::Replace
        }
        internal::EnvironmentUpdateMode::Patch => EnvironmentChange::Patch,
    };
    Ok(EnvironmentUpdate {
        mutation,
        expected_epoch: update.expected_epoch.clone(),
        expected_revision: update.expected_revision,
        change,
        entries,
        remove: update.remove.clone(),
        reader_gid,
    })
}

/// Refuses a verb that names another incarnation, or another run than the row's.
fn check_incarnation<D: Driver + 'static>(
    shared: &Shared<D>,
    expected: &internal::NodeInstanceKey,
) -> Result<()> {
    let identity = shared.engine.identity();
    if expected.node_id != identity.node_id().as_str()
        || expected.instance_uid != identity.instance().uuid()
    {
        return StaleInstanceSnafu.fail();
    }
    Ok(())
}

fn run_of(fence: &internal::NodeRunFence) -> Result<(Tenancy, ExecutionId)> {
    Ok((tenancy(&fence.tenancy)?, execution(fence.execution_id)))
}

/// Refuses a run fence of another tenancy than the row's.
fn check_tenancy<D: Driver + 'static>(
    engine: &Engine<D>,
    sandbox: SandboxId,
    tenancy: Tenancy,
) -> Result<()> {
    if engine.get(sandbox)?.entry().record.tenancy != tenancy {
        return StaleRunSnafu {
            sandbox: sandbox.to_string(),
        }
        .fail();
    }
    Ok(())
}

async fn environment_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let sandbox = sandbox_id(&target)?;
        check_tenant(&sandbox, tenant_of(&query_params(raw.as_deref()))?.as_str())?;
        let view = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.environment(sandbox)?)
            })
            .await?;
        Ok(json(StatusCode::OK, &environment_status(&view)))
    };
    answer(result.await, OperationKind::Other)
}

async fn environment_update<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = sandbox_id(&target)?;
        let request: internal::NodeUpdateEnvironmentRequest = decode(&body)?;
        check_incarnation(&shared, &request.expected_instance)?;
        let (tenancy, run) = run_of(&request.run)?;
        let mutation = mutation_of(&request.mutation, &sandbox, Some(run))?;
        let update = environment_update_of(mutation, &request.update)?;
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                check_tenancy(engine, sandbox, tenancy)?;
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((engine.update_environment(sandbox, update)?, replayed))
            })
            .await?;
        Ok(replayable(
            StatusCode::OK,
            &environment_status(&view),
            replayed,
        ))
    };
    answer(result.await, OperationKind::Other)
}

async fn application_read<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let sandbox = sandbox_id(&target)?;
        check_tenant(&sandbox, tenant_of(&query_params(raw.as_deref()))?.as_str())?;
        let view = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.application(sandbox)?)
            })
            .await?;
        Ok(json(StatusCode::OK, &application_status(&view)?))
    };
    answer(result.await, OperationKind::Other)
}

async fn application_restart<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (id, _) = split_action(&target);
        let sandbox = sandbox_id(id)?;
        let request: internal::NodeRestartApplicationRequest = decode(&body)?;
        check_incarnation(&shared, &request.expected_instance)?;
        let (tenancy, run) = run_of(&request.run)?;
        let mutation = mutation_of(&request.mutation, &sandbox, Some(run))?;
        let restart = ApplicationRestartRequest {
            mutation,
            expected_epoch: request.restart.expected_epoch.clone(),
            expected_revision: request.restart.expected_revision,
            expected_generation: request.restart.expected_generation,
            timeout: request.restart.timeout_ms.map(Duration::from_millis),
        };
        let (view, replayed) = shared
            .run(LaneKind::Starts, move |engine| {
                check_tenancy(engine, sandbox, tenancy)?;
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((engine.restart_application(sandbox, restart)?, replayed))
            })
            .await?;
        Ok(replayable(
            StatusCode::OK,
            &application_status(&view)?,
            replayed,
        ))
    };
    answer(result.await, OperationKind::Other)
}

async fn network_policy_update<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = sandbox_id(&target)?;
        let request: internal::NodeUpdateNetworkPolicyRequest = decode(&body)?;
        check_incarnation(&shared, &request.expected_instance)?;
        let (tenancy, run) = run_of(&request.run)?;
        let mutation = mutation_of(&request.mutation, &sandbox, Some(run))?;
        let tenant = sandbox.tenant();
        let budget = Duration::from_millis(u64::from(request.budget_ms.max(1)))
            .min(agentrun_node::MAX_POLICY_BUDGET);
        let native = shared.settings.native();
        crate::start::ensure_policies(
            &native,
            shared.settings.policy_sync.as_ref(),
            &tenant,
            &request.network,
            budget,
        )
        .await?;
        let (binding, bound) = crate::start::update_binding(&request.network, &tenant, &native)?;
        let expected_revision = request.expected_revision;
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                check_tenancy(engine, sandbox, tenancy)?;
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                if !replayed {
                    let current = engine.network_binding(sandbox)?.active_digest;
                    crate::start::check_update(&native, current.as_deref(), bound.as_ref())?;
                }
                let update = agentrun_node::PolicyUpdate {
                    mutation,
                    expected_revision,
                    binding,
                    budget,
                };
                Ok((engine.update_network_policy(sandbox, update)?, replayed))
            })
            .await?;
        Ok(replayable(
            StatusCode::OK,
            &crate::reads::binding_status(&view)?,
            replayed,
        ))
    };
    answer(result.await, OperationKind::Other)
}

/// The budget of an export call's image fetch.
const EXPORT_BUDGET: std::time::Duration = std::time::Duration::from_secs(60);

async fn export<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = sandbox_id(&target)?;
        let request: internal::NodeExportRequest = decode(&body)?;
        check_tenant(&sandbox, &request.tenant_id)?;
        let tenant = agentrun_identity::TenantId::parse(&request.tenant_id)
            .map_err(|error| NodeApiError::invalid(error.to_string()))?;
        let asked = agentrun_node::ExportRequest {
            tenant,
            toolkit: request.toolkit,
            name: request.name,
            digest: request.digest,
            size_bytes: request.size_bytes,
            copy: request.copy,
            budget: EXPORT_BUDGET,
        };
        let view = shared
            .run(LaneKind::Mutations, move |engine| {
                Ok(engine.export(sandbox, asked)?)
            })
            .await?;
        Ok(json(StatusCode::OK, &crate::reads::exports_status(&view)))
    };
    answer(result.await, OperationKind::Other)
}

async fn sentry_dumps<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = read_target(&target, raw.as_deref())?;
        let request: internal::SandboxSentryDumpsRequest = decode(&body)?;
        let answer = sentry_dumps_of(&shared, sandbox, request.containers).await?;
        Ok(json(StatusCode::OK, &answer))
    };
    answer(result.await, OperationKind::Other)
}

/// A dump of each sentry of a running sandbox's guest, at most 64 containers named.
pub(crate) async fn sentry_dumps_of<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    containers: Option<Vec<String>>,
) -> Result<internal::SandboxSentryDumps> {
    if containers
        .as_ref()
        .is_some_and(|names| names.len() > crate::reads::MAX_SENTRIES)
    {
        return Err(NodeApiError::invalid("at most 64 containers"));
    }
    let sentries = shared
        .run(LaneKind::Reads, move |engine| {
            Ok(engine.sentry_dumps(sandbox, containers)?)
        })
        .await?;
    crate::reads::sentry_dumps_status(&sandbox.to_string(), &sentries)
}

async fn template_targets<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    let result = (|| {
        let push: internal::TemplateTargetPush = decode(&body)?;
        let files = crate::tools_push::PushedFiles::of(&push);
        let (answer, chains, templates) = {
            let mut targets = shared.targets.lock();
            let answer = targets.accept(
                push,
                shared.owner.backend,
                shared.engine.virt(),
                &shared.settings.origins,
            )?;
            (
                answer,
                crate::targets::flat_memory_chains(targets.templates()),
                targets.templates().to_vec(),
            )
        };
        shared.engine.distribute_flat(&chains);
        let named = templates
            .iter()
            .map(|template| template.artifact_id.clone());
        shared.engine.keep_templates(named);
        shared.startups.push(
            &shared.engine,
            shared.settings.resolver.as_ref(),
            &templates,
            &node_class(&shared),
        );
        // A node with a durable origin and a remote disk plane holds its targets ahead: at
        // their head or whole, as their level asks.
        if let Some(resolver) = &shared.settings.resolver
            && !shared.settings.origins.is_empty()
            && shared
                .settings
                .root_realizations
                .contains(&internal::RootfsRealization::Served)
        {
            let puller = crate::distribution::EnginePuller::new(
                shared.engine.clone(),
                Arc::clone(resolver),
                Some(Arc::clone(&shared.startups)),
            );
            shared.templates.push(Arc::new(puller), &templates);
        }
        // A node that reads an origin holds the pushed tools, kernels and toolkit images ahead
        // of any start, and lets go of those nothing keeps; one that reads none boots only what
        // its pool holds.
        if !shared.settings.origins.is_empty() {
            let set = files.set(
                &templates,
                crate::tools_push::GuestArchitecture::host(),
                shared.owner.backend,
                shared.engine.virt(),
            );
            let holder = crate::tools_push::EngineHolder::new(shared.engine.clone());
            shared.tools.push(Arc::new(holder), set);
        }
        Ok(json(StatusCode::OK, &answer))
    })();
    answer(result, OperationKind::Other)
}

/// The class the node lays out pushed startup checkpoints of, and the planes it serves them by.
fn node_class<D: Driver + 'static>(shared: &Shared<D>) -> crate::startups::NodeClass {
    let settings = &shared.settings;
    let (current, mut cpu_templates) =
        crate::facts::inventory::cpu_templates(&shared.engine, settings);
    cpu_templates.push(current);
    crate::startups::NodeClass {
        cpu_templates: Some(cpu_templates),
        restore_format: crate::facts::inventory::restore_format(&shared.engine),
        agent_wires: settings.agent_wires.clone(),
        origins: settings.origins.clone(),
        memory_plane: !settings.memory_backends.is_empty(),
        disk_plane: settings
            .root_realizations
            .contains(&internal::RootfsRealization::Served),
    }
}

async fn prepare_startup<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    answer(
        prepare_startup_inner(&shared, &body).await,
        OperationKind::Other,
    )
}

/// A startup build of a template: checked, then started on a thread of its own and answered
/// `202`; the cell reads its outcome from the operation's disposition.
async fn prepare_startup_inner<D: Driver + 'static>(
    shared: &Shared<D>,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeTemplatePrepareRequest = decode(body)?;
    shared.serving()?;
    // A build that would fill its images before it maps them refuses `hydrate: false`.
    shared
        .engine
        .startup_image_facts()
        .build_images(request.hydrate.unwrap_or(true))?;
    let identity = shared.engine.identity();
    let order = crate::prepare::order_of(&request, identity.instance(), identity.node_tag())?;
    let (current, _) = crate::facts::inventory::cpu_templates(&shared.engine, &shared.settings);
    crate::prepare::check_class(
        request.class.as_ref(),
        &crate::facts::inventory::restore_format(&shared.engine),
        &current,
    )?;
    let tenant = order.sandbox.tenant();
    let budget = Duration::from_millis(request.workload.budget_ms);
    crate::start::ensure_policies(
        &shared.settings.native(),
        shared.settings.policy_sync.as_ref(),
        &tenant,
        &request.workload.network,
        budget,
    )
    .await?;
    let mut start = workload_start(
        &request.workload,
        Some(&request.resources),
        Attempt {
            sandbox: order.sandbox,
            placement_operation_id: None,
            target_instance: Some(identity.instance()),
            not_after_ms: None,
            digest: crate::start::digest_of("a startup build", &request)?,
        },
        shared.engine.settings().max_create_budget,
        shared.settings.native(),
    )?;
    // A build sandbox lives at most its build's budget, the time of its template's commands and
    // hook and a grace, whatever lifecycle the request names, and carries the role a restart's
    // inventory ends.
    let declared = start.options.start.as_ref();
    let prime = crate::prepare::prime_of(declared)?;
    let work = agentrun_node::build_work(declared, prime.as_ref());
    start.create.lifecycle = agentrun_node::build_lifecycle(start.create.budget + work);
    start.options.role = Some(agentrun_node_store::SandboxRole::Build);
    shared.prepares.start(
        shared.engine.clone(),
        shared.settings.resolver.clone(),
        shared.owner.clone(),
        order,
        start,
    )?;
    let operation = order.operation.uuid();
    Ok(json(
        StatusCode::ACCEPTED,
        &internal::NodeOperationAccepted {
            operation_id: operation,
            disposition_url: format!(
                "node://{}/internal/v1/operations/{operation}/disposition",
                identity.node_id()
            ),
            current_phase: internal::NodeOperationPhase::Checkpointing,
        },
    ))
}

async fn toolkit_build<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    let Some(builds) = shared.settings.toolkit_builds.clone() else {
        return unsupported::<internal::NodeToolkitBuildRequest>(&body, "a toolkit build");
    };
    let result = (|| {
        shared.serving()?;
        let request: internal::NodeToolkitBuildRequest = decode(&body)?;
        match builds.start(request) {
            Ok(status) => Ok(json(StatusCode::ACCEPTED, &status)),
            Err(crate::toolkits::NotStarted::Late) => Err(NodeApiError::refused(
                agentrun_error::InternalCode::BudgetExhausted,
                "the toolkit build's deadline passed",
            )),
            Err(crate::toolkits::NotStarted::Busy) => Err(NodeApiError::refused(
                agentrun_error::InternalCode::CapacityUnavailable,
                "every toolkit build place is taken: ask again",
            )),
        }
    })();
    answer(result, OperationKind::Other)
}

async fn toolkit_build_status<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(operation): Path<String>,
) -> Response {
    let result = (|| {
        let id = agentrun_identity::Uuid::parse(&operation)
            .map_err(|_| NodeApiError::invalid(format!("{operation:?} is no operation")))?;
        shared
            .settings
            .toolkit_builds
            .as_ref()
            .and_then(|builds| builds.status(id))
            .map(|status| json(StatusCode::OK, &status))
            .ok_or_else(|| NodeApiError::not_found(format!("toolkit build {operation}")))
    })();
    answer(result, OperationKind::Other)
}

fn artifact_of(target: &str) -> Result<agentrun_identity::ArtifactId> {
    agentrun_identity::ArtifactId::parse(target).context(IdentitySnafu { what: "artifact" })
}

/// The shape a publication's checkpoint was captured at: vCPUs, memory and disk in MiB, where
/// the node holds its record.
type CapturedShape = Option<(u32, u64, u64)>;

fn captured_shape<D: Driver + 'static>(engine: &Engine<D>, artifact: &ArtifactId) -> CapturedShape {
    engine
        .checkpoint_record(artifact)
        .ok()
        .map(|record| (record.size.vcpus(), record.size.mem_mib(), record.disk_mib))
}

/// This node as a holder of what it publishes, where its remote process serves its peers: a child
/// on another node reads from it from its first read, before any discovery.
fn as_holder<D: Driver + 'static>(shared: &Shared<D>) -> Option<internal::PeerHolder> {
    let endpoint = shared.settings.peer_endpoint.get()?;
    let identity = shared.engine.identity();
    Some(internal::PeerHolder {
        instance: internal::NodeInstanceKey {
            node_id: identity.node_id().to_string(),
            instance_uid: identity.instance().uuid(),
        },
        endpoint_id: endpoint.endpoint_id,
        direct_addresses: endpoint.direct_addresses,
    })
}

/// The wire status of a publication job.
fn publication_wire(
    status: &PublicationStatus,
    shape: CapturedShape,
    holder: Option<internal::PeerHolder>,
) -> internal::NodePublicationStatus {
    let content = status.content.as_ref();
    let phase = match status.phase {
        JobPhase::Encoding => internal::NodePublicationPhase::Encoding,
        JobPhase::Sending => internal::NodePublicationPhase::Uploading,
        JobPhase::Blocked if content.is_some() => internal::NodePublicationPhase::Uploading,
        JobPhase::Blocked => internal::NodePublicationPhase::Encoding,
        JobPhase::Published | JobPhase::Ready => internal::NodePublicationPhase::Published,
        JobPhase::Failed => internal::NodePublicationPhase::Failed,
        JobPhase::Cancelled => internal::NodePublicationPhase::Cancelled,
    };
    let class = match status.phase {
        JobPhase::Blocked => Some(internal::NodePublicationFailureClass::Blocked),
        JobPhase::Failed => Some(internal::NodePublicationFailureClass::Terminal),
        JobPhase::Encoding | JobPhase::Sending if status.attempt > 0 => {
            Some(internal::NodePublicationFailureClass::Retryable)
        }
        _ => None,
    };
    let failure = class.map(|class| internal::NodePublicationFailure {
        class,
        reason: status.reason.clone().unwrap_or_default(),
    });
    internal::NodePublicationStatus {
        artifact_id: status.artifact_id.to_string(),
        operation_id: status.operation_id.uuid(),
        manifest: content.and_then(|content| serde_json::from_str(&content.manifest).ok()),
        manifest_digest: content.map(|content| content.manifest_digest.to_string()),
        fence: status.fence,
        phase,
        vcpus: shape.map(|(vcpus, _, _)| vcpus),
        mem_mib: shape.map(|(_, mem_mib, _)| mem_mib),
        disk_mib: shape.map(|(_, _, disk_mib)| disk_mib),
        durable_location: status.location.clone(),
        memory_chain: content
            .and_then(|content| content.memory_chain.as_ref())
            .map(|chain| internal::MemoryChainRef {
                document_digest: chain.to_string(),
            }),
        rootfs_chain: content
            .and_then(|content| content.rootfs_chain.as_ref())
            .map(|chain| internal::RootfsChainRef {
                document_digest: chain.to_string(),
            }),
        object_digests: status
            .bound_copies()
            .map(|copy| copy.name.to_string())
            .collect(),
        copies: crate::cell::copy_list(&status.bound_copies().collect::<Vec<_>>(), |c| {
            (c.name.to_string(), c.copy.to_string(), c.new)
        }),
        object_count: status.object_count(),
        failure,
        holder,
    }
}

async fn publication_start<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let request: internal::NodePublicationRequest = decode(&body)?;
        if request.fence == 0 {
            return Err(NodeApiError::invalid("a publication's fence is above 0"));
        }
        let artifact = artifact_of(&target)?;
        let order = PublicationOrder::as_it_lies(
            artifact,
            OperationId::from_uuid(request.operation_id),
            PublicationKind::Snapshot,
        );
        let stale = request.stale.as_deref().map(|names| {
            crate::cell::object_names(names)
                .ok_or_else(|| NodeApiError::invalid("a stale object's name does not parse"))
        });
        let stale = stale.transpose()?;
        let (status, shape) = shared
            .run(LaneKind::Mutations, move |engine| {
                if request.ready == Some(true) {
                    let known = engine.publication_status(artifact)?.is_some();
                    return if known {
                        Ok((engine.publication_readied(artifact)?, None))
                    } else {
                        let what = format!("a publication job of {artifact}");
                        Err(NodeApiError::not_found(what))
                    };
                }
                let mut status = engine.ensure_publication(order)?;
                // A commit of the published root was refused: its send is owed again.
                if let Some(stale) = stale
                    && engine.publication_stale(artifact, &stale)?
                {
                    status = engine.publication_status(artifact)?.unwrap_or(status);
                }
                Ok((status, captured_shape(engine, &artifact)))
            })
            .await?;
        let holder = as_holder(&shared);
        Ok(json(
            StatusCode::OK,
            &publication_wire(&status, shape, holder),
        ))
    }
    .await;
    answer(result, OperationKind::Other)
}

async fn publication_status<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
) -> Response {
    let result = async {
        let artifact = artifact_of(&target)?;
        let (status, shape) = shared
            .run(LaneKind::Reads, move |engine| {
                let status = engine.publication_status(artifact)?;
                Ok((status, captured_shape(engine, &artifact)))
            })
            .await?;
        let status = status
            .ok_or_else(|| NodeApiError::not_found(format!("a publication job of {target}")))?;
        let holder = as_holder(&shared);
        Ok(json(
            StatusCode::OK,
            &publication_wire(&status, shape, holder),
        ))
    }
    .await;
    answer(result, OperationKind::Other)
}

async fn publication_cancel<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let artifact = artifact_of(&target)?;
        let params = query_params(raw.as_deref());
        let fence = param(&params, "fence")
            .ok_or_else(|| NodeApiError::invalid("fence is required"))?
            .parse::<u64>()
            .map_err(|_| NodeApiError::invalid("a fence is a decimal u64"))?;
        let status = shared
            .run(LaneKind::Mutations, move |engine| {
                let Some(held) = engine.publication_status(artifact)? else {
                    return Ok(None);
                };
                if held.phase.is_ended() {
                    return Ok(Some(held));
                }
                if fence < held.fence {
                    return Err(NodeApiError::refused(
                        agentrun_error::InternalCode::Conflict,
                        format!("fence {fence} is below the job's {}", held.fence),
                    ));
                }
                Ok(engine.cancel_publication(artifact)?)
            })
            .await?
            .ok_or_else(|| NodeApiError::not_found(format!("a publication job of {target}")))?;
        Ok(json(StatusCode::OK, &publication_wire(&status, None, None)))
    }
    .await;
    answer(result, OperationKind::Other)
}

async fn artifact_action<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let (id, action) = split_action(&target);
    match action {
        Some("release") => answer(
            artifact_release(&shared, id, &body).await,
            OperationKind::Other,
        ),
        Some("hold") => answer(
            crate::mobility::artifact_hold(&shared, id, &body).await,
            OperationKind::Other,
        ),
        Some("prefetch") => answer(
            crate::mobility::artifact_prefetch(&shared, id, &body).await,
            OperationKind::Other,
        ),
        other => refused(
            UnknownActionSnafu {
                action: other.unwrap_or_default(),
            }
            .build(),
        ),
    }
}

/// Drops the node's row of an artifact nothing will consume here again: idempotent.
async fn artifact_release<D: Driver + 'static>(
    shared: &Shared<D>,
    id: &str,
    body: &[u8],
) -> Result<Response> {
    let artifact = artifact_of(id)?;
    let request: internal::NodeArtifactReleaseRequest = decode(body)?;
    let tenant = TenantId::parse(&request.tenant_id).context(IdentitySnafu { what: "tenant" })?;
    let dropped = shared
        .run(LaneKind::Mutations, move |engine| {
            Ok(engine.release_artifact(tenant, artifact)?)
        })
        .await?;
    Ok(json(
        StatusCode::OK,
        &internal::NodeArtifactReleaseResult {
            artifact_id: artifact.to_string(),
            dropped,
        },
    ))
}

/// A condemnation's number, as its route names it.
fn condemnation_id(text: &str) -> Result<u64> {
    text.parse()
        .map_err(|_| NodeApiError::invalid(format!("{text:?} is not a condemnation's number")))
}

/// `PUT /internal/v1/condemnations/{origin}/{id}`: the node records the condemnation before it
/// answers the candidates it may still read.
async fn condemnation<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path((origin, id)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let result = async {
        let id = condemnation_id(&id)?;
        let request: internal::NodeCondemnation = decode(&body)?;
        let mode = match request.mode {
            internal::CondemnationMode::DryRun => CondemnationMode::DryRun,
            internal::CondemnationMode::Observe => CondemnationMode::Observe,
            internal::CondemnationMode::Enforce => CondemnationMode::Enforce,
        };
        let candidates = crate::cell::condemned(&request.candidates)?;
        let claimed = shared
            .run(LaneKind::Mutations, move |engine| {
                Ok(engine.hold_condemnation(&origin, id, mode, candidates)?)
            })
            .await?;
        let identity = shared.engine.identity();
        Ok(json(
            StatusCode::OK,
            &internal::NodeCondemnationAck {
                instance: internal::NodeInstanceKey {
                    node_id: identity.node_id().to_string(),
                    instance_uid: identity.instance().uuid(),
                },
                claimed,
            },
        ))
    }
    .await;
    answer(result, OperationKind::Other)
}

/// `DELETE /internal/v1/condemnations/{origin}/{id}`: the collector purged it; the node forgets
/// its record. A condemnation the node does not hold is forgotten already.
async fn condemnation_forget<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path((origin, id)): Path<(String, String)>,
) -> Response {
    let result = async {
        let id = condemnation_id(&id)?;
        shared
            .run(LaneKind::Mutations, move |engine| {
                Ok(engine.forget_condemnation(&origin, id)?)
            })
            .await?;
        Ok(StatusCode::NO_CONTENT.into_response())
    }
    .await;
    answer(result, OperationKind::Other)
}

/// `objects:verify`: reads copies at the node's durable origin whole, and answers the names whose
/// copy holds their bytes.
async fn objects_verify<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    let result = async {
        let request: internal::NodeObjectVerification = decode(&body)?;
        let Some(objects) = &shared.settings.object_checks else {
            return Err(NodeApiError::refused(
                agentrun_error::InternalCode::ArtifactUnavailable,
                "the node reads no durable origin",
            ));
        };
        let verified = objects.verify(request).await?;
        Ok(json(
            StatusCode::OK,
            &internal::NodeObjectsVerified { verified },
        ))
    }
    .await;
    answer(result, OperationKind::Other)
}

/// `network-policies:prepare`: queues the hint for the node's policy maintenance and answers
/// `202`; `network_unavailable` where the node has no policy source, or where its queue holds
/// its most tenants and this one is not among them. A newer hint of a tenant replaces an older.
async fn network_policies_prepare<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    body: Bytes,
) -> Response {
    let result = decode::<internal::NodeNetworkPolicyPrepareRequest>(&body).and_then(|request| {
        let Some(catalog) = &shared.settings.policies else {
            return Err(NodeApiError::refused(
                agentrun_error::InternalCode::NetworkUnavailable,
                "the node has no network policy source",
            ));
        };
        let tenant =
            TenantId::parse(&request.tenant_id).context(IdentitySnafu { what: "tenant ID" })?;
        if request.required.len() > agentrun_node::policies::MAX_REQUIRED {
            return Err(NodeApiError::invalid(format!(
                "a hint names at most {} versions",
                agentrun_node::policies::MAX_REQUIRED
            )));
        }
        catalog.hint(tenant, request.required).map_err(|_| {
            NodeApiError::refused(
                agentrun_error::InternalCode::NetworkUnavailable,
                format!(
                    "{} tenants wait for preparation",
                    agentrun_node::policies::MAX_QUEUED_TENANTS
                ),
            )
        })?;
        Ok(StatusCode::ACCEPTED.into_response())
    });
    answer(result, OperationKind::Other)
}

/// Decodes a body of `T` and refuses the verb as not offered here.
fn unsupported<T>(body: &[u8], what: &str) -> Response
where
    T: agentrun_internal_api::validate::Validated + serde::de::DeserializeOwned,
{
    let result = decode::<T>(body).and_then(|_| {
        Err(NodeApiError::unsupported(format!(
            "{what}: not offered by this node"
        )))
    });
    answer(result, OperationKind::Other)
}

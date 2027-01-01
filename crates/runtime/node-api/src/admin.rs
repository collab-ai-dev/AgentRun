//! The node admin routes, with the node admin token, and the health routes, with none.
//!
//! - `POST /v1/drain` holds the operator's drain (stored before the answer); `DELETE` ends it.
//!   Running sandboxes stay.
//! - `GET /v1/info`: the build's version, the drain, the backend and what it offers, the host.
//! - `GET /v1/network`: what the native network holds, from the node's memory: its stock of slots,
//!   its addresses, the last sweep. With `?slots=true` it adds the slots that runs hold, `limit`
//!   (100) of them after the sandbox `after`, and where the next page goes on. `404` on a node
//!   without a native network.
//! - `PUT /v1/templates/{name}` registers a node-configured template (a standalone node's
//!   first template): `{backend, rootfs: {path}, mounts}`, the path the absolute path of the
//!   root's manifest in a complete-local origin. A name is an alias for one identity: `201` with
//!   `{template}` where the name is new, `200` where it held the same content, `409` where it holds
//!   other content. The engine reads the manifests, decodes the images, saves the row and holds
//!   the template.
//! - `POST /v1/templates/{name}/startup` `{vcpus (1), mem_mib (512)}` builds the template's
//!   startup checkpoint synchronously in a place of the mutations lane and answers
//!   `{template, vcpus, mem_mib, built_at}`; a later build replaces it, a request during a build
//!   is told to retry, and until one exists a start of the template from it answers
//!   `snapshot_not_ready`.
//! - `GET /livez` answers `200` while the engine runs and makes progress; `GET /readyz` `200` in
//!   the serving phase. Both carry the phase, the fence reasons, the step the recovery is at, the
//!   sandboxes that wait since the restart, `traffic_degraded` and the age of the last sweep;
//!   `livez` also what does not move.

use std::sync::Arc;

use agentrun_error::{InternalCode, OperationKind};
use agentrun_node::progress::{self, Stall};
use agentrun_node::subsystems::{HeldSlotState, NetworkState};
use agentrun_node::{GateState, LaneKind, Phase, RegisterOutcome, TemplateRegistration};
use agentrun_vmm_driver::Driver;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use axum::routing::{get, post, put};
use http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::answer::{json, node_answer};
use crate::control::{param, query_params, sandbox_id};
use crate::error::{NodeApiError, Result};
use crate::server::Shared;
use crate::settings::HostFacts;

/// The node admin and health routes.
#[derive(Debug)]
pub struct OperatorRoutes;

/// The drain as an answer states it.
#[derive(Serialize)]
struct DrainAnswer {
    draining: bool,
    drain_progress: &'static str,
}

/// What `GET /v1/info` answers.
#[derive(Serialize)]
struct InfoAnswer {
    version: String,
    draining: bool,
    backends: std::collections::BTreeMap<String, Vec<&'static str>>,
    host: HostFacts,
}

/// What `GET /v1/network` answers.
#[derive(Serialize)]
struct NetworkAnswer {
    #[serde(flatten)]
    state: NetworkState,
    /// The page of slots, where one was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    slots: Option<Vec<HeldSlotState>>,
    /// The `after` of the next page; none after the last one.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
}

/// What a health route answers.
#[derive(Serialize)]
struct HealthAnswer {
    phase: &'static str,
    fence_reasons: Vec<&'static str>,
    /// What the start or the recovery is at, while one runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<String>,
    /// What has not moved for the process's bound: it is why the process counts as hung.
    #[serde(skip_serializing_if = "Option::is_none")]
    stalled: Option<Stalled>,
    sandboxes: Waiting,
    traffic_degraded: bool,
    /// The age of the last lifecycle sweep; none before the first. It is stated and not judged.
    #[serde(skip_serializing_if = "Option::is_none")]
    last_sweep_secs: Option<u64>,
}

/// A mark that stands. What it is at is in the log: these routes ask for no credential.
#[derive(Serialize)]
struct Stalled {
    name: &'static str,
    secs: u64,
}

/// The sandboxes that wait since the restart.
#[derive(Serialize)]
struct Waiting {
    /// Their recovery told nothing yet.
    retrying: usize,
    /// Their guest has not answered yet.
    unanswered: usize,
    /// An operation of theirs that the restart interrupted is not finished yet.
    unfinished: usize,
}

impl OperatorRoutes {
    /// The health routes: no credential, no inventory gate.
    pub(crate) fn health<D: Driver + 'static>(shared: Arc<Shared<D>>) -> Router {
        Router::new()
            .route("/livez", get(livez::<D>))
            .route("/readyz", get(readyz::<D>))
            .with_state(shared)
    }

    /// The admin routes, behind the admin token and the inventory gate.
    pub(crate) fn admin<D: Driver + 'static>(shared: Arc<Shared<D>>) -> Router {
        Router::new()
            .route("/v1/drain", post(drain::<D>).delete(undrain::<D>))
            .route("/v1/info", get(info::<D>))
            .route("/v1/network", get(network::<D>))
            .route("/v1/templates/{first}", put(template_register::<D>))
            .route("/v1/templates/{first}/startup", post(template_startup::<D>))
            .route_layer(from_fn_with_state(shared.clone(), gate::<D>))
            .with_state(shared)
    }
}

async fn gate<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    request: Request,
    next: Next,
) -> Response {
    if let Err(error) = shared.credentials.admin(request.headers()) {
        return refused(error);
    }
    if let Err(error) = shared.serving() {
        return refused(error);
    }
    next.run(request).await
}

fn refused(error: NodeApiError) -> Response {
    node_answer(&error, OperationKind::Other).into_response()
}

fn answer(result: Result<Response>) -> Response {
    result.unwrap_or_else(refused)
}

fn fence_reasons<D: Driver + 'static>(shared: &Shared<D>) -> Vec<&'static str> {
    shared
        .engine
        .fence()
        .reasons()
        .into_iter()
        .map(|reason| reason.as_str())
        .collect()
}

fn health<D: Driver + 'static>(shared: &Shared<D>, stalled: Option<Stall>) -> HealthAnswer {
    let engine = &shared.engine;
    let waiting = |state| engine.gate().count(state);
    HealthAnswer {
        phase: engine.phase().as_str(),
        fence_reasons: fence_reasons(shared),
        step: (engine.progress().at(progress::START)).or(engine.progress().at(progress::RECOVERY)),
        stalled: stalled.map(|stall| Stalled {
            name: stall.name,
            secs: stall.stands.as_secs(),
        }),
        sandboxes: Waiting {
            retrying: waiting(GateState::Unheld),
            unanswered: waiting(GateState::Unsettled),
            unfinished: waiting(GateState::Unfinished),
        },
        traffic_degraded: engine.traffic_degraded(),
        last_sweep_secs: engine.last_sweep().map(|age| age.as_secs()),
    }
}

async fn livez<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>) -> Response {
    let stalled = shared.engine.stalled();
    let status = if shared.engine.is_alive() && stalled.is_none() {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    json(status, &health(&shared, stalled))
}

async fn readyz<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>) -> Response {
    let status = if shared.engine.phase() == Phase::Serving {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    json(status, &health(&shared, None))
}

async fn drain<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>) -> Response {
    answer(set_drain(&shared, true).await)
}

async fn undrain<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>) -> Response {
    answer(set_drain(&shared, false).await)
}

async fn set_drain<D: Driver + 'static>(shared: &Shared<D>, hold: bool) -> Result<Response> {
    let progress = shared
        .run(LaneKind::Mutations, move |engine| {
            if hold {
                engine.hold_drain("operator")?;
            } else {
                engine.end_drain()?;
            }
            Ok(engine.drain_progress())
        })
        .await?;
    Ok(json(
        StatusCode::OK,
        &DrainAnswer {
            draining: hold,
            drain_progress: progress.as_str(),
        },
    ))
}

/// The capabilities a backend's matrix names.
fn capabilities<D: Driver + 'static>(shared: &Shared<D>) -> Vec<&'static str> {
    let matrix = shared.engine.driver().capabilities();
    let mut names = Vec::new();
    for (offered, name) in [
        (matrix.overlay_root, "overlay_root"),
        (matrix.whole_disk_root, "whole_disk_root"),
        (matrix.overlay_pmem, "overlay_pmem"),
        (matrix.restore_private_map, "restore_private_map"),
        (matrix.dirty_tracking, "dirty_tracking"),
        (matrix.disk_capture, "disk_capture"),
        (matrix.disk_versions, "disk_versions"),
        (matrix.restored_clock_continues, "restored_clock_continues"),
        (matrix.cpu_template_catalog, "cpu_template_catalog"),
        (matrix.process_pool, "process_pool"),
        (matrix.in_process, "in_process"),
    ] {
        if offered {
            names.push(name);
        }
    }
    names
}

async fn info<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>) -> Response {
    let backend = shared.engine.driver().capabilities().backend.as_str();
    let mut backends = std::collections::BTreeMap::new();
    backends.insert(backend.to_owned(), capabilities(&shared));
    json(
        StatusCode::OK,
        &InfoAnswer {
            version: shared.settings.version.clone(),
            draining: shared.engine.fence().has(agentrun_node::FenceReason::Drain),
            backends,
            host: shared.settings.host,
        },
    )
}

/// The slots of a page, where the request does not say, and at most.
const SLOTS_PAGE: usize = 100;
const SLOTS_PAGE_MOST: usize = 500;

async fn network<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    RawQuery(raw): RawQuery,
) -> Response {
    answer(network_inner(&shared, raw.as_deref()))
}

fn network_inner<D: Driver + 'static>(shared: &Shared<D>, raw: Option<&str>) -> Result<Response> {
    let params = query_params(raw);
    let is_paged = match param(&params, "slots") {
        None | Some("false") => false,
        Some("true") => true,
        Some(_) => return Err(NodeApiError::invalid("slots is true or false")),
    };
    let after = param(&params, "after").map(sandbox_id).transpose()?;
    let limit = param(&params, "limit").map_or(Ok(SLOTS_PAGE), |text| {
        let limit = text
            .parse()
            .ok()
            .filter(|limit| (1..=SLOTS_PAGE_MOST).contains(limit));
        limit.ok_or_else(|| NodeApiError::invalid(format!("limit is 1 to {SLOTS_PAGE_MOST}")))
    })?;
    let state = (shared.engine.network_state())
        .ok_or_else(|| NodeApiError::not_found("a native network of this node"))?;
    let slots = is_paged.then(|| shared.engine.held_slots(after, limit));
    let last = slots.as_ref().filter(|slots| slots.len() == limit);
    let next = last.and_then(|slots| Some(slots.last()?.sandbox.to_string()));
    Ok(json(StatusCode::OK, &NetworkAnswer { state, slots, next }))
}

/// The most mount slots a registration names.
const MOUNTS_MAX: usize = 64;

/// What `PUT /v1/templates/{name}` takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterBody {
    backend: String,
    rootfs: RootfsBody,
    #[serde(default)]
    mounts: Vec<serde_json::Value>,
    #[serde(default)]
    scratch_disks: Vec<serde_json::Value>,
}

/// The root a registration names: its manifest's absolute path.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RootfsBody {
    path: String,
}

/// What a registration answers.
#[derive(Serialize)]
struct RegisterAnswer {
    template: String,
    backend: String,
    root: String,
}

/// The backend a registration names, as the node's capabilities spell it: the node file's
/// spelling of Cloud Hypervisor is taken too.
fn backend_name(name: &str) -> String {
    match name {
        "cloud-hv" | "cloud_hv" => "cloud-hypervisor".to_owned(),
        other => other.to_owned(),
    }
}

async fn template_register<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(name): Path<String>,
    body: Bytes,
) -> Response {
    answer(register(&shared, name, &body).await)
}

async fn register<D: Driver + 'static>(
    shared: &Shared<D>,
    name: String,
    body: &[u8],
) -> Result<Response> {
    let body: RegisterBody = serde_json::from_slice(body)
        .map_err(|error| NodeApiError::invalid(format!("the body: {error}")))?;
    if body.mounts.len() > MOUNTS_MAX {
        return Err(NodeApiError::invalid(format!(
            "at most {MOUNTS_MAX} mount slots"
        )));
    }
    let registration = TemplateRegistration {
        name,
        backend: backend_name(&body.backend),
        manifest: std::path::PathBuf::from(body.rootfs.path),
        mounts: body.mounts,
        scratch_disks: body.scratch_disks,
        start: None,
    };
    let outcome = shared
        .run(LaneKind::Mutations, move |engine| {
            Ok((engine.register_template(&registration)?, registration.name))
        })
        .await?;
    let (status, identity, name) = match outcome {
        (RegisterOutcome::Registered(identity), name) => (StatusCode::CREATED, identity, name),
        (RegisterOutcome::Held(identity), name) => (StatusCode::OK, identity, name),
        (RegisterOutcome::Conflict { held }, name) => {
            return Err(NodeApiError::refused(
                InternalCode::Conflict,
                format!(
                    "template {name} is {} on {}; other content takes another name",
                    held.root, held.backend
                ),
            ));
        }
    };
    Ok(json(
        status,
        &RegisterAnswer {
            template: name,
            backend: identity.backend,
            root: identity.root.to_string(),
        },
    ))
}

/// What `POST /v1/templates/{name}/startup` takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartupBody {
    #[serde(default = "one")]
    vcpus: u32,
    #[serde(default = "five_twelve")]
    mem_mib: u64,
}

fn one() -> u32 {
    1
}

fn five_twelve() -> u64 {
    512
}

/// What a startup build answers.
#[derive(Serialize)]
struct StartupAnswer {
    template: String,
    vcpus: u32,
    mem_mib: u64,
    built_at: i64,
}

async fn template_startup<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(name): Path<String>,
    body: Bytes,
) -> Response {
    answer(startup(&shared, name, &body).await)
}

async fn startup<D: Driver + 'static>(
    shared: &Shared<D>,
    name: String,
    body: &[u8],
) -> Result<Response> {
    let body: StartupBody = if body.is_empty() {
        StartupBody {
            vcpus: one(),
            mem_mib: five_twelve(),
        }
    } else {
        serde_json::from_slice(body)
            .map_err(|error| NodeApiError::invalid(format!("the body: {error}")))?
    };
    let size = agentrun_domain::Size::new(body.vcpus, body.mem_mib)
        .map_err(|error| NodeApiError::invalid(error.to_string()))?;
    // The startup build boots under the node's default network, so its checkpoint holds a
    // configured guest link.
    let network = shared.settings.native().default_binding()?;
    let built = shared
        .run(LaneKind::Mutations, move |engine| {
            Ok(engine.build_startup_under(&name, size, network)?)
        })
        .await?;
    Ok(json(
        StatusCode::OK,
        &StartupAnswer {
            template: built.template,
            vcpus: built.vcpus,
            mem_mib: built.mem_mib,
            built_at: built.built_at_ms,
        },
    ))
}

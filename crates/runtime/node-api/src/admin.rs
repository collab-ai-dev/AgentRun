//! The node admin routes, with the node admin token, and the health routes, with none.
//!
//! - `POST /v1/drain` holds the operator's drain (stored before the answer); `DELETE` ends it.
//!   Running sandboxes stay.
//! - `GET /v1/info`: the build's version, the drain, the backend and what it offers, the host.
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
//! - `GET /livez` answers `200` while the engine runs; `GET /readyz` `200` in the serving phase.
//!   Both carry the phase and the fence reasons; `readyz` also `traffic_degraded`.

use std::sync::Arc;

use agentrun_error::{InternalCode, OperationKind};
use agentrun_node::{LaneKind, Phase, RegisterOutcome, TemplateRegistration};
use agentrun_vmm_driver::Driver;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use axum::routing::{get, post, put};
use http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::answer::{json, node_answer};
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

/// What a health route answers.
#[derive(Serialize)]
struct HealthAnswer {
    phase: &'static str,
    fence_reasons: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    traffic_degraded: Option<bool>,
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

async fn livez<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>) -> Response {
    let status = if shared.engine.is_alive() {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    json(
        status,
        &HealthAnswer {
            phase: shared.engine.phase().as_str(),
            fence_reasons: fence_reasons(&shared),
            traffic_degraded: None,
        },
    )
}

async fn readyz<D: Driver + 'static>(State(shared): State<Arc<Shared<D>>>) -> Response {
    let phase = shared.engine.phase();
    let status = if phase == Phase::Serving {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    json(
        status,
        &HealthAnswer {
            phase: phase.as_str(),
            fence_reasons: fence_reasons(&shared),
            traffic_degraded: Some(shared.engine.traffic_degraded()),
        },
    )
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
    // The cell places by the drain: it hears of it now, not at the next beat.
    shared.report_now();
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

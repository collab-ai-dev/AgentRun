#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The official E2B SDKs, the Python and the JavaScript one, against the facade over the in-memory
//! backend (templates `base`, `snap` and `plain`), served on a loopback listener: the same suites that a
//! cell runs, against a target with no guest and with a clock, native creates, tenants, a rate verdict and
//! native refusals that a suite reads and sets.
//!
//! A suite runs only where the environment names its SDK: `AGENTRUN_E2B_SDK_PYTHON` a Python interpreter
//! with the pinned one installed, `AGENTRUN_E2B_SDK_JS` a directory whose `node_modules` holds it (the
//! verification script makes both); elsewhere the test reports that it did not run. Beside
//! the facade, the server answers a few simulator routes under `/_sim` that the suite drives: the clock
//! (advancing it acts on every passed deadline), the native creates the facade made, the rate verdict, the
//! refusal of the next native pause and a sandbox's native record.

#[allow(dead_code)]
mod support;

use std::ffi::OsStr;
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use agentrun_cp_e2b::{NativeError, RateDecision, RateHeaders, RateVerdict};
use axum::Json;
use axum::Router;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use support::{Harness, Memory, SDK_DOMAIN, alice, bob, revoked};

/// The interpreter that runs the Python suite.
const PYTHON: &str = "AGENTRUN_E2B_SDK_PYTHON";

/// The directory the JavaScript suite takes its SDK from.
const JAVASCRIPT: &str = "AGENTRUN_E2B_SDK_JS";

/// Where the facade is mounted, as an API server nests it.
const PREFIX: &str = "/e2b";

type Sim = Arc<Memory>;

async fn now(State(sim): State<Sim>) -> Json<Value> {
    Json(json!({ "now_ms": sim.now() }))
}

async fn advance(State(sim): State<Sim>, Json(body): Json<Value>) -> Json<Value> {
    sim.advance_ms(body["ms"].as_u64().unwrap_or(0));
    sim.expire_due();
    Json(json!({ "now_ms": sim.now() }))
}

async fn creates(State(sim): State<Sim>) -> Json<Value> {
    Json(serde_json::to_value(sim.creates()).unwrap())
}

async fn rate(State(sim): State<Sim>, Json(body): Json<Value>) -> StatusCode {
    let decision = if body["limited"].as_bool().unwrap_or(false) {
        RateDecision {
            verdict: RateVerdict::Limited {
                retry_after_secs: 1,
            },
            headers: None,
        }
    } else {
        RateDecision {
            verdict: RateVerdict::Admitted,
            headers: Some(RateHeaders {
                limit: 10,
                remaining: 9,
                reset_secs: 1,
            }),
        }
    };
    sim.set_rate(decision);
    StatusCode::NO_CONTENT
}

/// Has the next native pause refused with `code`, its sandbox running on.
async fn refuse_pause(State(sim): State<Sim>, Json(body): Json<Value>) -> StatusCode {
    let Some(code) = body["code"].as_str().and_then(|code| code.parse().ok()) else {
        return StatusCode::BAD_REQUEST;
    };
    let message = body["message"].as_str().unwrap_or("refused");
    sim.fail("pause", NativeError::code(code, message));
    StatusCode::NO_CONTENT
}

async fn sandbox(State(sim): State<Sim>, UrlPath(id): UrlPath<String>) -> Response {
    match sim.sandbox(&id) {
        Some(record) => Json(serde_json::to_value(record).unwrap()).into_response(),
        None if sim.is_ended(&id) => {
            (StatusCode::GONE, Json(json!({ "ended": true }))).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn simulator(sim: Sim) -> Router {
    Router::new()
        .route("/_sim/now", get(now))
        .route("/_sim/advance", post(advance))
        .route("/_sim/creates", get(creates))
        .route("/_sim/rate", post(rate))
        .route("/_sim/refuse-pause", post(refuse_pause))
        .route("/_sim/sandboxes/{id}", get(sandbox))
        .with_state(sim)
}

/// Serves `app` on a loopback listener of a runtime of its own; the runtime lives as long as the guard.
fn serve(app: Router) -> (SocketAddr, tokio::runtime::Runtime) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime.spawn(async move {
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        axum::serve(listener, app).await.unwrap();
    });
    (address, runtime)
}

/// Runs the suite `file` with `program` against a fresh facade.
fn passes(program: &OsStr, file: &str, arguments: &[&str]) {
    let harness = Harness::mounted(Some(PREFIX));
    let app = harness.app().merge(simulator(Arc::clone(&harness.backend)));
    let (address, runtime) = serve(app);
    let suite = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("conformance")
        .join(file);
    let status = Command::new(program)
        .arg(&suite)
        .args(arguments)
        .env("E2B_API_URL", format!("http://{address}{PREFIX}"))
        .env("E2B_API_KEY", alice())
        .env("E2B_DOMAIN", SDK_DOMAIN)
        .env("E2B_COMPAT_TEMPLATE", "base")
        .env("E2B_COMPAT_PLAIN_TEMPLATE", "plain")
        .env("E2B_COMPAT_SNAPSHOT_TEMPLATE", "snap")
        .env(
            "E2B_COMPAT_CAPABILITIES",
            "clock,native,tenants,rate,refusals,snapshot",
        )
        .env("AGENTRUN_E2B_SIM_URL", format!("http://{address}"))
        .env("AGENTRUN_E2B_OTHER_KEY", bob())
        .env("AGENTRUN_E2B_REVOKED_KEY", revoked())
        .env("NO_PROXY", "127.0.0.1,localhost")
        .env("no_proxy", "127.0.0.1,localhost")
        .status()
        .unwrap();
    runtime.shutdown_background();
    assert!(
        status.success(),
        "the E2B SDK suite {file} failed: {status}"
    );
}

#[test]
fn the_official_sdk_passes_the_simulated_qualification_suite() {
    let Some(python) = std::env::var_os(PYTHON) else {
        eprintln!(
            "the E2B SDK suite did not run: {PYTHON} names no interpreter with the pinned SDK"
        );
        return;
    };
    passes(&python, "run.py", &["-v"]);
}

#[test]
fn the_official_javascript_sdk_passes_the_same_cases() {
    if std::env::var_os(JAVASCRIPT).is_none() {
        eprintln!(
            "the E2B JavaScript SDK suite did not run: {JAVASCRIPT} names no directory with the pinned SDK"
        );
        return;
    }
    passes(OsStr::new("node"), "js/suite.mjs", &[]);
}

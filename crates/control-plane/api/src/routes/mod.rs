//! The routers of one listener: the public tenant API (`/v1`), the internal routes of nodes,
//! operators and platform services (`/internal/v1`), the health probes, and the E2B facade under
//! its prefix.

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_e2b::{RateDecision, RateHeaders, RateVerdict};
use agentrun_domain::IdempotencyKey;
use agentrun_error::{HttpStatus, OperationKind, PublicAnswer, PublicCode};
use agentrun_internal_api::models::{InternalError, InternalErrorCode};
use agentrun_metrics::Registry;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio_util::sync::CancellationToken;

use crate::addresses::NodeAddresses;
use crate::answer::{
    Answer, IDEMPOTENCY_KEY, RATE_LIMIT_LIMIT, RATE_LIMIT_REMAINING, RATE_LIMIT_RESET,
    error_response, respond,
};
use crate::audit::Audit;
use crate::auth::Auth;
use crate::body::BodyMemory;
use crate::error::{ApiError, Result};
use crate::events::OperationWatch;
use crate::facts::FactPlane;
use crate::nodes::{NodeClient, NodeTable};
use crate::placement::Placer;
use crate::policy::TenantCaller;
use crate::resources::Resources;
use crate::service::ApiService;
use crate::store::StoreClient;

pub mod gate;
mod internal;
mod public;
pub mod query;

pub use internal::internal_router;
pub use public::public_router;

/// What every handler shares.
#[derive(Debug)]
pub struct Shared {
    /// The native operations.
    pub service: Arc<ApiService>,
    /// The store-backed resources.
    pub resources: Arc<Resources>,
    /// Authorization.
    pub auth: Arc<Auth>,
    /// The node table.
    pub nodes: Arc<NodeTable>,
    /// What the nodes say of themselves on their fact streams.
    pub facts: Arc<FactPlane>,
    /// The node client.
    pub client: Arc<NodeClient>,
    /// The store client.
    pub store: Arc<StoreClient>,
    /// The placement step, for readiness.
    pub placer: Arc<dyn Placer>,
    /// The replica stops: it is not ready, whatever its placement step says, and its event
    /// streams end.
    pub stopping: CancellationToken,
    /// The operations that have an event stream here.
    pub events: Arc<OperationWatch>,
    /// The memory request bodies are read into.
    pub bodies: Arc<BodyMemory>,
    /// The registry the metrics route encodes.
    pub registry: &'static Registry,
    /// The audit file, where the configuration names one.
    pub audit: Option<Arc<Audit>>,
    /// Which addresses a node may state.
    pub node_addresses: NodeAddresses,
    /// The freshness window a node's beats must fit three times.
    pub placement_max_staleness_secs: u64,
}

/// The state of every router.
pub type State = Arc<Shared>;

/// Which routes a listener serves beside the probes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Served {
    /// The public API and the internal routes.
    All,
    /// The public API.
    Public,
    /// The routes of nodes and platform services.
    Internal,
}

/// The router of one listener. The caller nests the E2B facade under its prefix where the public
/// API is served.
pub fn router(state: State, served: Served) -> Router {
    let mut router = Router::new();
    if served != Served::Internal {
        router = router.merge(public_router(&state));
    }
    if served != Served::Public {
        router = router.merge(internal_router(&state));
    }
    // How many nodes a cell has is no business of a tenant.
    let with_nodes = served == Served::Internal;
    router
        .route("/healthz", axum::routing::get(healthz))
        .route(
            "/readyz",
            axum::routing::get(move |state, asked| readyz(state, asked, with_nodes)),
        )
        .fallback(fallback)
        .method_not_allowed_fallback(method_not_allowed)
        .with_state(state)
}

async fn healthz() -> Response {
    (StatusCode::OK, "ok").into_response()
}

/// Whether the replica takes requests, and in a word why not. `without_nodes`, a replica that
/// reaches no live node takes them too.
fn readiness(state: &Shared, without_nodes: bool) -> (StatusCode, &'static str) {
    if state.stopping.is_cancelled() {
        (StatusCode::SERVICE_UNAVAILABLE, "the replica stops")
    } else if state.placer.is_ready() || (without_nodes && state.placer.turns()) {
        (StatusCode::OK, "ready")
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "the placement engine cannot run a round",
        )
    }
}

/// Whether a probe asked for `exclude=nodes`: what the nodes register through must not wait for
/// one of them.
fn excludes_nodes(asked: Option<&str>) -> Result<bool> {
    let mut excluded = false;
    for (name, value) in query::pairs(asked)? {
        if name == "exclude" {
            if value != "nodes" {
                let reason = "exclude names what readiness leaves out: nodes";
                return Err(ApiError::refused(PublicCode::InvalidRequest, reason));
            }
            excluded = true;
        }
    }
    Ok(excluded)
}

/// The replica's readiness; `with_nodes`, also how many of the admitted nodes stated what they hold
/// since the replica started. A node that did not is no reason to take the replica out of service.
async fn readyz(
    axum::extract::State(state): axum::extract::State<State>,
    axum::extract::RawQuery(asked): axum::extract::RawQuery,
    with_nodes: bool,
) -> Response {
    let without_nodes = match excludes_nodes(asked.as_deref()) {
        Ok(excluded) => excluded,
        Err(error) => return error_response(&error, OperationKind::Other),
    };
    let (status, state_word) = readiness(&state, without_nodes);
    if !with_nodes {
        return (status, state_word).into_response();
    }
    let (reported, admitted) = state.facts.reported();
    let body = serde_json::json!({
        "state": state_word,
        "nodes_admitted": admitted,
        "nodes_reported": reported,
    });
    (status, axum::Json(body)).into_response()
}

async fn fallback() -> Response {
    error_response(
        &ApiError::refused(PublicCode::NotFound, "no such route"),
        OperationKind::Other,
    )
}

/// A method a known path does not serve; the router adds the `Allow` header.
async fn method_not_allowed(method: axum::http::Method) -> Response {
    let answer = PublicAnswer {
        code: PublicCode::InvalidRequest,
        status: HttpStatus(405),
        retryable: false,
    };
    error_response(
        &ApiError::answer(answer, format!("{method} is not served here")),
        OperationKind::Other,
    )
}

/// The idempotency key a mutation must carry.
pub fn idempotency_key(headers: &HeaderMap) -> Result<IdempotencyKey> {
    let value = headers.get(IDEMPOTENCY_KEY).ok_or_else(|| {
        ApiError::refused(PublicCode::InvalidRequest, "Idempotency-Key is required")
    })?;
    IdempotencyKey::from_bytes(value.as_bytes()).map_err(|_| {
        ApiError::refused(
            PublicCode::InvalidRequest,
            "Idempotency-Key is not 1 to 256 bytes of visible ASCII",
        )
    })
}

fn insert_rate_headers(response: &mut Response, headers: Option<RateHeaders>) {
    let Some(rate) = headers else { return };
    let h = response.headers_mut();
    for (name, value) in [
        (RATE_LIMIT_LIMIT, rate.limit),
        (RATE_LIMIT_REMAINING, rate.remaining),
        (RATE_LIMIT_RESET, rate.reset_secs),
    ] {
        if let Ok(value) = HeaderValue::from_str(&value.to_string()) {
            h.insert(name, value);
        }
    }
}

/// The answer of a request its budget refused.
pub fn rate_limited(decision: RateDecision, kind: OperationKind) -> Option<Response> {
    let RateVerdict::Limited { retry_after_secs } = decision.verdict else {
        return None;
    };
    let error = ApiError::refused(
        PublicCode::RateLimited,
        format!("retry after {retry_after_secs} s"),
    )
    .with_retry_after(Duration::from_secs(retry_after_secs));
    let mut response = error_response(&error, kind);
    insert_rate_headers(&mut response, decision.headers);
    Some(response)
}

/// Runs a tenant's route behind its gate and answers its result.
pub async fn tenant_route<F>(caller: TenantCaller, kind: OperationKind, run: F) -> Response
where
    F: AsyncFnOnce(TenantCaller) -> Result<Answer>,
{
    respond(run(caller).await, kind)
}

/// The internal error code of a public code; a code the internal enumeration lacks is
/// `internal`.
fn internal_code(code: PublicCode) -> InternalErrorCode {
    // Said on an internal route of the stock its guest was to be: the one start a peer asks for.
    if code == PublicCode::SandboxNotReady {
        return InternalErrorCode::WarmNotReady;
    }
    serde_json::from_value(serde_json::Value::String(code.as_str().to_owned()))
        .unwrap_or(InternalErrorCode::Internal)
}

/// The internal error body of an error, on an internal route: a peer's answer passes through,
/// but for its refusal of this server's credential, which says nothing of the caller's.
pub fn internal_error(error: &ApiError) -> Response {
    let (code, message, retryable, wait) = match error {
        ApiError::Answered {
            code,
            message,
            retryable,
            retry_after,
            ..
        } if !error.is_peer_credential_refused() => {
            (*code, message.clone(), *retryable, *retry_after)
        }
        other => {
            let answer = other.public_answer(OperationKind::Other);
            other.note(OperationKind::Other);
            (
                internal_code(answer.code),
                other.public_message(OperationKind::Other),
                answer.retryable,
                agentrun_error::ErrorExt::retry_after(other),
            )
        }
    };
    let body = InternalError {
        code,
        message,
        public_detail: match error {
            ApiError::Answered { detail, .. } => detail.clone(),
            _ => None,
        },
        retryable,
        request_id: agentrun_telemetry::request_id_or_new().uuid(),
    };
    let status = match code {
        InternalErrorCode::InvalidRequest | InternalErrorCode::UnsupportedCombination => {
            StatusCode::BAD_REQUEST
        }
        InternalErrorCode::Unauthenticated => StatusCode::UNAUTHORIZED,
        InternalErrorCode::Forbidden => StatusCode::FORBIDDEN,
        InternalErrorCode::NotFound => StatusCode::NOT_FOUND,
        InternalErrorCode::Gone => StatusCode::GONE,
        InternalErrorCode::QuotaExceeded => StatusCode::TOO_MANY_REQUESTS,
        InternalErrorCode::SandboxNotReady => StatusCode::UNPROCESSABLE_ENTITY,
        InternalErrorCode::Internal
        | InternalErrorCode::CreateOutcomeAmbiguous
        | InternalErrorCode::OperationOutcomeAmbiguous => {
            if retryable {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
        _ if retryable => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::CONFLICT,
    };
    let mut response = Response::new(Body::from(serde_json::to_vec(&body).unwrap_or_default()));
    // For the audit's line.
    let public = error.public_answer(OperationKind::Other).code;
    response.extensions_mut().insert(public);
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if retryable {
        let secs = wait.map_or(1, |w| w.as_millis().div_ceil(1000).max(1));
        if let Ok(value) = HeaderValue::from_str(&secs.to_string()) {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
    }
    response
}

/// The answer of an internal route.
pub fn internal_respond(result: Result<Answer>) -> Response {
    match result {
        Ok(answer) => answer.into_response(),
        Err(error) => internal_error(&error),
    }
}

/// Splits a path segment `{id}:{verb}`.
pub fn split_verb(segment: &str) -> Option<(&str, &str)> {
    segment.rsplit_once(':')
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;

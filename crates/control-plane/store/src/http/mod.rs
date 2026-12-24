//! The store API over JSON/HTTP: every route of the store, its role, its request model and its
//! answer. Every JSON body enters through the generated models' boundary; a refusal answers an
//! internal error body, with `Retry-After` on a retryable one.

use std::sync::Arc;

use agentrun_internal_api::boundary;
use agentrun_internal_api::models::InternalError;
use agentrun_internal_api::validate::Validated;
use agentrun_metrics::Registry;
use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::ResultExt;

use crate::backend::{Access, Tx};
use crate::call::Store;
use crate::error::{DecodeSnafu, Refusal, Result, StoreError, refusal};

mod roles;
mod routes;

pub use roles::{AccessRole, Tokens};
pub(crate) use routes::healthz;

/// The header that carries the template generation beside a policy snapshot.
pub const TEMPLATE_GENERATION_HEADER: &str = "agentrun-template-generation";

/// The header a write that changed what a template read answers carries: a feed whose template
/// generation is at least this carries the write.
pub const TEMPLATE_MARK_HEADER: &str = "agentrun-template-mark";

/// The header a write of a toolkit or of the hosts carries: a toolkit list of at least this
/// revision carries the write.
pub const TOOLKIT_REVISION_HEADER: &str = "agentrun-toolkit-revision";

/// What every handler shares.
#[derive(Clone, Debug)]
pub struct AppState {
    pub store: Store,
    pub tokens: Arc<Tokens>,
    pub registry: &'static Registry,
}

/// The store API's router. Every request passes the edge: it runs under its ID (kept or
/// minted, and echoed in the answer) and is counted and timed in the request series, which the
/// state's registry exports with the event series.
pub fn router(state: AppState) -> Router {
    crate::metrics::register_edge(state.registry);
    routes::router()
        .layer(axum::extract::DefaultBodyLimit::max(BODY_LIMIT))
        .layer(agentrun_telemetry::RequestLayer::new(
            &crate::metrics::REQUESTS,
            &crate::metrics::EVENTS,
        ))
        .with_state(state)
}

/// The largest request body the store reads: a condemnation's candidates and a manifest of
/// 16,384 blobs fit well within it.
pub const BODY_LIMIT: usize = 32 << 20;

/// An answer with its status.
pub(crate) struct Answer<T> {
    pub status: StatusCode,
    pub body: T,
}

impl<T> Answer<T> {
    pub fn ok(body: T) -> Self {
        Answer {
            status: StatusCode::OK,
            body,
        }
    }

    pub fn created(body: T, created: bool) -> Self {
        Answer {
            status: if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            body,
        }
    }
}

/// The JSON answer of a model.
pub(crate) fn json<T: Serialize>(status: StatusCode, body: &T) -> Response {
    match serde_json::to_vec(body) {
        Ok(bytes) => (
            status,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            bytes,
        )
            .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "an answer does not encode");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// An answer whose JSON body is encoded already.
pub(crate) fn encoded(body: Bytes) -> Response {
    let kind = HeaderValue::from_static("application/json");
    (StatusCode::OK, [(header::CONTENT_TYPE, kind)], body).into_response()
}

/// The internal error body of an error.
pub(crate) fn error(e: &StoreError) -> Response {
    let status = StatusCode::from_u16(e.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if status.is_server_error() {
        tracing::warn!(error = ?e, "a store call failed");
    }
    let body = InternalError {
        code: e.wire_code(),
        message: e.to_string(),
        retryable: e.retryable(),
        request_id: agentrun_telemetry::request_id_or_new().uuid(),
    };
    let mut response = json(status, &body);
    if e.retryable() {
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    }
    response
}

/// Admits a caller to a route of `roles` by its bearer token.
pub(crate) fn admit(
    state: &AppState,
    headers: &HeaderMap,
    roles: &[AccessRole],
) -> std::result::Result<AccessRole, Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let Some(token) = token else {
        return Err(error(&refusal(Refusal::Unauthenticated, "no bearer token")));
    };
    match state.tokens.role_of(token) {
        Some(role) if roles.contains(&role) => Ok(role),
        Some(_) => Err(error(&refusal(
            Refusal::Forbidden,
            "the caller's role does not reach this route",
        ))),
        None => Err(error(&refusal(
            Refusal::Unauthenticated,
            "the bearer token names no role",
        ))),
    }
}

/// Decodes a body through the generated model's boundary.
pub(crate) fn decode<T: Validated + DeserializeOwned>(
    bytes: &Bytes,
) -> std::result::Result<T, Response> {
    boundary::from_slice::<T>(bytes)
        .context(DecodeSnafu)
        .map_err(|e| error(&e))
}

/// Runs one store call and answers its model.
pub(crate) async fn respond<T, F>(state: &AppState, access: Access, body: F) -> Response
where
    T: Serialize + Send + 'static,
    F: Fn(&mut dyn Tx) -> Result<Answer<T>> + Send + Sync + 'static,
{
    match state.store.call(access, body).await {
        Ok(answer) => json(answer.status, &answer.body),
        Err(e) => error(&e),
    }
}

/// Runs one write that may change what a feed answers: its answer carries what `mark` finds in
/// `header`, for a reader that waits until its copy of the feed carries the write.
pub(crate) async fn respond_marked<T, F, M>(
    state: &AppState,
    header: &'static str,
    body: F,
    mark: M,
) -> Response
where
    T: Serialize + Send + 'static,
    F: Fn(&mut dyn Tx) -> Result<Answer<T>> + Send + Sync + 'static,
    M: Fn(&mut dyn Tx) -> Result<Option<i64>> + Send + Sync + 'static,
{
    let call = move |tx: &mut dyn Tx| Ok((body(tx)?, mark(tx)?));
    marked(header, state.store.call(Access::Write, call).await)
}

/// The answer of one write, naming in `header` the mark it left.
pub(crate) fn marked<T: Serialize>(
    header: &'static str,
    answer: Result<(Answer<T>, Option<i64>)>,
) -> Response {
    match answer {
        Ok((answer, mark)) => {
            let mut response = json(answer.status, &answer.body);
            if let Some(mark) = mark {
                response
                    .headers_mut()
                    .insert(header, HeaderValue::from(mark));
            }
            response
        }
        Err(e) => error(&e),
    }
}

/// Runs one commit that binds copies. One a condemnation took is a decision of the commit, not
/// an error: `stale` makes its answer of the objects' names, and nothing was written.
pub(crate) async fn respond_commit<T, F>(
    state: &AppState,
    stale: fn(Vec<String>) -> T,
    body: F,
) -> Response
where
    T: Serialize + Send + 'static,
    F: Fn(&mut dyn Tx) -> Result<T> + Send + Sync + 'static,
{
    match state.store.call(Access::Write, body).await {
        Ok(answer) => json(StatusCode::OK, &answer),
        Err(StoreError::StaleCopies { mut objects, .. }) => {
            // A root has no object name: the publication writes it again with any new copy.
            objects.retain(|object| !object.starts_with("roots/"));
            json(StatusCode::OK, &stale(objects))
        }
        Err(e) => error(&e),
    }
}

/// Runs one store call that answers no body.
pub(crate) async fn respond_empty<F>(state: &AppState, access: Access, body: F) -> Response
where
    F: Fn(&mut dyn Tx) -> Result<()> + Send + Sync + 'static,
{
    match state.store.call(access, body).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(&e),
    }
}

/// A `400` for a path or query the route cannot read.
pub(crate) fn bad_request(message: impl Into<String>) -> Response {
    error(&refusal(Refusal::InvalidRequest, message))
}

/// A `404` for a path the route does not serve.
pub(crate) fn not_found() -> Response {
    error(&refusal(Refusal::NotFound, "no such route"))
}

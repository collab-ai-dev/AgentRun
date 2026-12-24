//! The store API over JSON/HTTP. The route table ([`ROUTES`]) names every route once: its method
//! and path, the roles it admits, the most its body holds, and what serves it.
//!
//! A request passes in this order: its route is found and its caller admitted by the head alone, so
//! a caller nobody knows sends no body; the body is read under the route's limit; then one call
//! thread decodes it, runs its transactions and encodes the answer. The threads that carry the
//! connections touch no document. Every JSON body enters through the generated models' boundary; a
//! refusal answers an internal error body, with `Retry-After` on a retryable one.

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::boundary;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{InternalError, InternalErrorCode};
use agentrun_internal_api::validate::Validated;
use agentrun_metrics::Registry;
use axum::Router;
use axum::body::{Bytes, HttpBody};
use axum::extract::{RawPathParams, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Version, header};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;
use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::ResultExt;

use crate::backend::{Access, Tx};
use crate::call::{Running, Store};
use crate::error::{DecodeSnafu, Refusal, Result, StoreError, invariant, refusal};
use crate::metrics::METRICS;

mod body;
mod roles;
mod routes;
mod table;

pub use body::Size;
pub use roles::{AccessRole, RoleTokens, TOKEN_MAX_BYTES, TOKEN_MIN_BYTES, Tokens, tokens_of};
pub use table::{CallName, ROUTES, Route};

use body::BodyMemory;

/// The header that carries the template generation beside a policy snapshot, after the feed epoch
/// and a full stop.
pub const TEMPLATE_GENERATION_HEADER: &str = "agentrun-template-generation";

/// The header a write that changed what a template read answers carries: a feed whose template
/// generation is at least this carries the write.
pub const TEMPLATE_MARK_HEADER: &str = "agentrun-template-mark";

/// The header a write of a toolkit or of the hosts carries: a toolkit list of at least this
/// revision carries the write.
pub const TOOLKIT_REVISION_HEADER: &str = "agentrun-toolkit-revision";

/// A call past this is logged by its route.
const SLOW: Duration = Duration::from_secs(1);

/// What every call shares.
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
    let memory = BodyMemory::default();
    let mut paths: Vec<&'static str> = ROUTES.iter().map(|route| route.path).collect();
    paths.sort_unstable();
    paths.dedup();
    let on = |path| {
        let here = ROUTES.iter().filter(move |route| route.path == path);
        here.map(|route| (route.method, route.filter))
    };
    let mut api: Router<AppState> = Router::new();
    for path in paths {
        let mut methods = MethodRouter::new();
        let mut served = Vec::new();
        for (method, filter) in on(path) {
            if served.contains(&method) {
                continue;
            }
            served.push(method);
            let rows: Rows = CallName::all()
                .filter(|(_, route)| route.path == path && route.method == method)
                .collect();
            let memory = memory.clone();
            methods = methods.on(
                filter,
                move |State(state): State<AppState>, params: RawPathParams, request: Request| {
                    serve(rows, state, memory, params, request)
                },
            );
        }
        api = api.route(path, methods);
    }
    let probes = probes(&state.store);
    api.with_state(state)
        .merge(probes)
        .fallback(|| async { not_found() })
        .method_not_allowed_fallback(|| async {
            refused(
                StatusCode::METHOD_NOT_ALLOWED,
                "the route does not take this method",
            )
        })
        .layer(agentrun_telemetry::RequestLayer::new(
            &crate::metrics::REQUESTS,
            &crate::metrics::EVENTS,
        ))
}

/// The probes, which need no token: `/healthz` says that the process answers, and `/readyz` whether
/// it reached its database a moment ago.
pub fn probes(store: &Store) -> Router {
    let store = store.clone();
    let ready = move || async move {
        if store.is_ready() {
            (StatusCode::OK, "ready")
        } else {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "the database is not reached",
            )
        }
    };
    Router::new()
        .route("/healthz", axum::routing::get(|| async { "ok" }))
        .route("/readyz", axum::routing::get(ready))
}

/// The routes of one path and method, which differ in their verb.
type Rows = Arc<[(CallName, &'static Route)]>;

/// Serves one request of a path and method.
async fn serve(
    rows: Rows,
    state: AppState,
    memory: BodyMemory,
    params: RawPathParams,
    request: Request,
) -> Response {
    // A body that is not read ends its HTTP/1 connection, which could carry no other request.
    let unread = request.version() < Version::HTTP_2 && !request.body().is_end_stream();
    let close = move |mut answer: Response| {
        if unread {
            let close = HeaderValue::from_static("close");
            answer.headers_mut().insert(header::CONNECTION, close);
        }
        answer
    };
    let (head, body) = request.into_parts();
    let mut params: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let Some((name, route)) = pick(&rows, &mut params) else {
        return close(match admit(&state, &head.headers, None) {
            Ok(_) => not_found(),
            Err(refused) => error(&refused),
        });
    };
    let role = match admit(&state, &head.headers, Some(route)) {
        Ok(role) => role,
        Err(refused) => return close(error(&refused)),
    };
    let Some(run) = route.run else {
        return metrics(state.registry);
    };
    let body = match memory.read(&head.headers, body, route.body).await {
        Ok(body) => body,
        Err(reason) => {
            let (status, message) = reason.answer(route.body);
            return close(refused(status, message));
        }
    };
    let span = tracing::Span::current();
    let called = state.store.work(name, move |running| {
        let _entered = span.enter();
        let call = Call {
            running,
            role,
            params,
            query: head.uri,
            query_read: Cell::new(false),
            headers: head.headers,
            body: body.bytes.clone(),
        };
        let answer = run(&call);
        // The body's part of the memory is taken until its call ends.
        drop(body);
        answer
    });
    let started = std::time::Instant::now();
    let answer = called.await;
    let took = started.elapsed();
    if took > SLOW {
        tracing::warn!(call = route.name, ?took, "a slow call");
    }
    match answer {
        Ok(reply) => reply.into_response(),
        Err(e) => {
            if e.http_status() >= 500 {
                tracing::warn!(call = route.name, error = ?e, "a call failed");
            }
            error(&e)
        }
    }
}

/// The metrics in the text format.
fn metrics(registry: &Registry) -> Response {
    let text = agentrun_metrics::TextEncoder::encode_to_string(registry);
    Reply::of(StatusCode::OK, "text/plain; version=0.0.4", text).into_response()
}

/// The route a request names among those of its path and method; a verb leaves the last parameter.
fn pick(
    rows: &[(CallName, &'static Route)],
    params: &mut [(String, String)],
) -> Option<(CallName, &'static Route)> {
    if let Some((_, last)) = params.last_mut()
        && let Some((id, verb)) = last.rsplit_once(':')
        && let Some(row) = rows.iter().find(|(_, route)| route.verb == Some(verb))
    {
        *last = id.to_owned();
        return Some(*row);
    }
    let plain = rows.iter().find(|(_, route)| route.verb.is_none());
    plain.copied()
}

/// Admits a caller to a route by its bearer token; to none, when no route is named.
fn admit(state: &AppState, headers: &HeaderMap, route: Option<&Route>) -> Result<AccessRole> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let Some(token) = token else {
        return Err(refusal(Refusal::Unauthenticated, "no bearer token"));
    };
    let Some(known) = state.tokens.role_of(token) else {
        return Err(refusal(
            Refusal::Unauthenticated,
            "the bearer token names no role",
        ));
    };
    METRICS.role_requests_total.with(known).inc();
    if route.is_some_and(|route| !route.roles.contains(&known.role)) {
        return Err(refusal(
            Refusal::Forbidden,
            "the caller's role does not reach this route",
        ));
    }
    Ok(known.role)
}

/// One request on its call thread.
pub(crate) struct Call<'a> {
    running: &'a Running<'a>,
    pub role: AccessRole,
    params: Vec<(String, String)>,
    query: axum::http::Uri,
    query_read: Cell<bool>,
    pub headers: HeaderMap,
    body: Bytes,
}

impl Call<'_> {
    /// The store.
    pub fn store(&self) -> &Store {
        self.running.store()
    }

    /// A parameter of the route's path.
    pub fn param(&self, name: &'static str) -> Result<&str> {
        match self.params.iter().find(|(n, _)| n == name) {
            Some((_, value)) if value.contains(char::is_control) => Err(bad_request(format!(
                "the path's {name} holds a control character"
            ))),
            Some((_, value)) => Ok(value),
            None => invariant("route", format!("its path has no parameter {name}")),
        }
    }

    /// A number in the route's path.
    pub fn number(&self, name: &'static str, what: &str) -> Result<i64> {
        let value = self.param(name)?;
        value
            .parse()
            .map_err(|_| bad_request(format!("{what} is an integer")))
    }

    /// The query, whole: a parameter the route does not know refuses it.
    pub fn query<T: DeserializeOwned>(&self) -> Result<T> {
        self.query_read.set(true);
        axum::extract::Query::try_from_uri(&self.query)
            .map(|axum::extract::Query(query)| query)
            .map_err(|refused| bad_request(refused.body_text()))
    }

    /// The body, through the generated model's boundary.
    pub fn body<T: Validated + DeserializeOwned>(&self) -> Result<T> {
        boundary::from_slice::<T>(&self.body).context(DecodeSnafu)
    }

    /// Runs one transaction of the call.
    pub fn transaction<T>(
        &self,
        access: Access,
        body: impl Fn(&mut dyn Tx) -> Result<T>,
    ) -> Result<T> {
        if !self.query_read.get() && self.query.query().is_some_and(|q| !q.is_empty()) {
            return Err(bad_request("the route takes no query"));
        }
        self.running.transaction(access, &body)
    }

    /// Answers what a read transaction finds.
    pub fn read<T: Serialize>(&self, body: impl Fn(&mut dyn Tx) -> Result<T>) -> Result<Reply> {
        Reply::json(StatusCode::OK, &self.transaction(Access::Read, body)?)
    }

    /// Answers what a write transaction wrote.
    pub fn write<T: Serialize>(&self, body: impl Fn(&mut dyn Tx) -> Result<T>) -> Result<Reply> {
        Reply::json(StatusCode::OK, &self.transaction(Access::Write, body)?)
    }

    /// Answers what a write transaction made, or found made: whether it made it is the second value.
    pub fn create<T: Serialize>(
        &self,
        body: impl Fn(&mut dyn Tx) -> Result<(T, bool)>,
    ) -> Result<Reply> {
        let (made, created) = self.transaction(Access::Write, body)?;
        Reply::json(made_status(created), &made)
    }

    /// Runs a write transaction that answers nothing.
    pub fn change(&self, body: impl Fn(&mut dyn Tx) -> Result<()>) -> Result<Reply> {
        self.transaction(Access::Write, body)?;
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    }

    /// Runs one write that may change what a feed answers: its answer carries what `mark` finds in
    /// `header`, for a reader that waits until its copy of the feed carries the write.
    pub fn marked<T: Serialize>(
        &self,
        header: &'static str,
        body: impl Fn(&mut dyn Tx) -> Result<T>,
        mark: impl Fn(&mut dyn Tx) -> Result<Option<i64>>,
    ) -> Result<Reply> {
        let write = |tx: &mut dyn Tx| Ok((body(tx)?, mark(tx)?));
        let (written, mark) = self.transaction(Access::Write, write)?;
        Ok(Reply::json(StatusCode::OK, &written)?.with_mark(header, mark))
    }

    /// Runs one commit that binds copies. One a condemnation took is a decision of the commit, not
    /// an error: `stale` makes its answer of the objects' names, and nothing was written.
    pub fn commit<T: Serialize>(
        &self,
        stale: fn(Vec<String>) -> T,
        body: impl Fn(&mut dyn Tx) -> Result<T>,
    ) -> Result<Reply> {
        let answer = match self.transaction(Access::Write, body) {
            Err(StoreError::StaleCopies { mut objects, .. }) => {
                // A root has no object name: the publication writes it again with any new copy.
                objects.retain(|object| !object.starts_with("roots/"));
                stale(objects)
            }
            other => other?,
        };
        Reply::json(StatusCode::OK, &answer)
    }
}

/// The status of a record that a call made, or found made.
pub(crate) fn made_status(created: bool) -> StatusCode {
    if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    }
}

/// An answer, encoded.
#[derive(Debug)]
pub(crate) struct Reply {
    status: StatusCode,
    kind: Option<&'static str>,
    body: Bytes,
    headers: Vec<(HeaderName, HeaderValue)>,
}

impl Reply {
    /// The JSON answer of a model.
    pub fn json<T: Serialize>(status: StatusCode, model: &T) -> Result<Self> {
        match serde_json::to_vec(model) {
            Ok(body) => Ok(Self::of(status, "application/json", body)),
            Err(error) => invariant("answer", format!("it does not encode: {error}")),
        }
    }

    /// An answer whose body is encoded already.
    pub fn of(status: StatusCode, kind: &'static str, body: impl Into<Bytes>) -> Self {
        Reply {
            status,
            kind: Some(kind),
            body: body.into(),
            headers: Vec::new(),
        }
    }

    /// An answer with no body.
    pub fn empty(status: StatusCode) -> Self {
        Reply {
            status,
            kind: None,
            body: Bytes::new(),
            headers: Vec::new(),
        }
    }

    /// The answer with one more header.
    pub fn with(mut self, name: &'static str, value: HeaderValue) -> Self {
        self.headers.push((HeaderName::from_static(name), value));
        self
    }

    /// The answer naming in `header` the mark a write left, where it left one.
    pub fn with_mark(self, header: &'static str, mark: Option<i64>) -> Self {
        match mark {
            Some(mark) => self.with(header, HeaderValue::from(mark)),
            None => self,
        }
    }

    /// The answer under the entity tag of its place in a feed.
    pub fn tagged(self, mark: &FeedMark) -> Self {
        match HeaderValue::from_str(&mark.etag()) {
            Ok(tag) => self.with("etag", tag),
            Err(_) => self,
        }
    }
}

impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        let mut response = Response::new(axum::body::Body::from(self.body));
        *response.status_mut() = self.status;
        let headers = response.headers_mut();
        if let Some(kind) = self.kind {
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        }
        headers.extend(self.headers);
        response
    }
}

fn error_answer(status: StatusCode, body: &InternalError) -> Response {
    let mut response = match Reply::json(status, body) {
        Ok(reply) => reply.into_response(),
        Err(_) => status.into_response(),
    };
    if body.retryable {
        let soon = HeaderValue::from_static("1");
        response.headers_mut().insert(header::RETRY_AFTER, soon);
    }
    response
}

/// The internal error body of an error.
fn error(e: &StoreError) -> Response {
    let status = StatusCode::from_u16(e.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = InternalError {
        code: e.wire_code(),
        message: e.to_string(),
        public_detail: agentrun_error::ErrorExt::public_detail(e),
        retryable: e.retryable(),
        request_id: agentrun_telemetry::request_id_or_new().uuid(),
    };
    error_answer(status, &body)
}

/// The internal error body of a request whose route or body was refused before any call.
fn refused(status: StatusCode, message: impl Into<String>) -> Response {
    let retryable = status.is_server_error();
    let body = InternalError {
        code: if retryable {
            InternalErrorCode::Internal
        } else {
            InternalErrorCode::InvalidRequest
        },
        message: message.into(),
        public_detail: None,
        retryable,
        request_id: agentrun_telemetry::request_id_or_new().uuid(),
    };
    error_answer(status, &body)
}

/// A `400` for a path or query the route cannot read.
pub(crate) fn bad_request(message: impl Into<String>) -> StoreError {
    refusal(Refusal::InvalidRequest, message)
}

/// A `404` for a path the store does not serve.
fn not_found() -> Response {
    error(&refusal(Refusal::NotFound, "no such route"))
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;

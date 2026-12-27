//! The facade as an axum router.
//!
//! Middleware order, outermost first: the body limit on every route; authentication; the `501` fallback for
//! an unserved path or method (so an unauthenticated unserved path answers `401`); the per-tenant rate
//! check, on served routes only (so a `501` spends no rate budget); then the route's handler. Every
//! extractor rejection answers in the E2B body.

use std::sync::Arc;

use agentrun_error::{ErrorExt as _, OperationKind};
use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, PathRejection, RawPathParamsRejection};
use axum::extract::{DefaultBodyLimit, Extension, Path, RawPathParams, RawQuery, Request, State};
use axum::http::header::{CONTENT_LENGTH, RETRY_AFTER};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, delete, get, post};

use crate::backend::{Caller, FacadeBackend, RateGroup, RateVerdict};
use crate::config::{BODY_LIMIT, FacadeConfig};
use crate::create::{AskedSize, DEFAULT_TIMEOUT_SECS_V2, of_v2};
use crate::error::{
    FacadeError, InvalidSnafu, NotServedSnafu, RateLimitedSnafu, Result, TooLargeSnafu, invalid,
};
use crate::list::{check_metrics_query, parse_list_query};
use crate::named::CreateKey;
use crate::ops::{AskedResume, Connected, Facade};
use crate::route::E2bRoute;
use crate::wire::{self, models};

/// The header of the next page's token.
pub const NEXT_TOKEN_HEADER: &str = "x-next-token";

/// The header by which a release of the SDK from 2.60.0 on decides whether it sends a refused call again; where
/// it is absent, any 429, 502, 503 and 504 is sent again.
pub const SHOULD_RETRY_HEADER: &str = "should-retry";

const RATE_LIMIT_LIMIT: HeaderName = HeaderName::from_static("ratelimit-limit");
const RATE_LIMIT_REMAINING: HeaderName = HeaderName::from_static("ratelimit-remaining");
const RATE_LIMIT_RESET: HeaderName = HeaderName::from_static("ratelimit-reset");

/// The facade's router over `backend`, unprefixed: the API server nests it under its configured path
/// prefix.
pub fn router<B: FacadeBackend>(backend: Arc<B>, config: FacadeConfig) -> Router {
    let facade = Arc::new(Facade::new(backend, config));
    let rate = |route: E2bRoute| {
        from_fn_with_state(
            RateState {
                facade: Arc::clone(&facade),
                route,
            },
            rate_check::<B>,
        )
    };
    Router::new()
        .route(
            E2bRoute::Create.path(),
            post(create::<B>).route_layer(rate(E2bRoute::Create)),
        )
        .route(
            E2bRoute::List.path(),
            get(list::<B>)
                .route_layer(rate(E2bRoute::List))
                .merge(post(create_v2::<B>).route_layer(rate(E2bRoute::CreateV2))),
        )
        .route(
            E2bRoute::Get.path(),
            get(read::<B>)
                .route_layer(rate(E2bRoute::Get))
                .merge(delete(kill::<B>).route_layer(rate(E2bRoute::Kill))),
        )
        .route(
            E2bRoute::Pause.path(),
            post(pause::<B>).route_layer(rate(E2bRoute::Pause)),
        )
        .route(
            E2bRoute::Connect.path(),
            post(connect::<B>).route_layer(rate(E2bRoute::Connect)),
        )
        .route(
            E2bRoute::ConnectV2.path(),
            post(connect_v2::<B>).route_layer(rate(E2bRoute::ConnectV2)),
        )
        .route(
            E2bRoute::SetTimeout.path(),
            post(set_timeout::<B>).route_layer(rate(E2bRoute::SetTimeout)),
        )
        .route(
            E2bRoute::Metrics.path(),
            get(metrics::<B>).route_layer(rate(E2bRoute::Metrics)),
        )
        // A static path the sandbox parameter would otherwise take: the team metrics of the E2B client.
        .route("/sandboxes/metrics", any(not_served))
        .fallback(not_served)
        .method_not_allowed_fallback(not_served)
        .layer(from_fn_with_state(Arc::clone(&facade), authenticate::<B>))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(from_fn(limit_body))
        .with_state(facade)
}

impl IntoResponse for FacadeError {
    fn into_response(self) -> Response {
        let answer = self.answer();
        if answer.status >= 500 && answer.status != 501 {
            tracing::warn!(status = answer.status, error = ?self, "the E2B facade answers a server error");
        }
        let status =
            StatusCode::from_u16(answer.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut body = models::Error::new(u64::from(answer.status), answer.message);
        body.error_code = Some(answer.error_code.to_owned());
        let mut response = (status, Json(body)).into_response();
        // For whoever counts the answers.
        if let Some(public) = self.status_code().public_answer(OperationKind::Other) {
            response.extensions_mut().insert(public.code);
        }
        let headers = response.headers_mut();
        headers.insert(
            HeaderName::from_static(SHOULD_RETRY_HEADER),
            HeaderValue::from_static(if answer.should_retry { "true" } else { "false" }),
        );
        if let Some(secs) = answer.retry_after_secs {
            headers.insert(RETRY_AFTER, HeaderValue::from(secs));
        }
        response
    }
}

/// A body above the limit is refused before anything reads it, by its declared length; a body that
/// declares none is cut at the limit by the body extractors.
async fn limit_body(request: Request, next: Next) -> Response {
    let declared = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if declared.is_some_and(|length| length > BODY_LIMIT as u64) {
        return TooLargeSnafu { limit: BODY_LIMIT }.build().into_response();
    }
    next.run(request).await
}

async fn authenticate<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    mut request: Request,
    next: Next,
) -> Response {
    match facade.authenticate(request.headers()) {
        Ok(caller) => {
            request.extensions_mut().insert(caller);
            next.run(request).await
        }
        Err(error) => error.into_response(),
    }
}

struct RateState<B> {
    facade: Arc<Facade<B>>,
    route: E2bRoute,
}

impl<B> Clone for RateState<B> {
    fn clone(&self) -> Self {
        RateState {
            facade: Arc::clone(&self.facade),
            route: self.route,
        }
    }
}

/// Checks the call against the tenant's budget of the route's group, and sets the `RateLimit-*` headers on
/// every answer the check let through.
async fn rate_check<B: FacadeBackend>(
    State(state): State<RateState<B>>,
    Extension(caller): Extension<Caller>,
    params: std::result::Result<RawPathParams, RawPathParamsRejection>,
    request: Request,
    next: Next,
) -> Response {
    // A pause's budget is its sandbox's: a path that names none of the caller's answers 404 unbudgeted.
    let sandbox = if state.route == E2bRoute::Pause {
        let raw = params.ok().and_then(|params| {
            params
                .iter()
                .find(|(name, _)| *name == "sandboxID")
                .map(|(_, value)| value.to_owned())
        });
        let Some(raw) = raw else {
            return path_rejected().into_response();
        };
        match state.facade.sandbox_id(&caller, &raw) {
            Ok(id) => Some(id),
            Err(error) => return error.into_response(),
        }
    } else {
        None
    };
    let Some(group) = state.route.rate_group(sandbox) else {
        return path_rejected().into_response();
    };
    let decision = state.facade.backend.check_rate(&caller, group);
    let mut response = match decision.verdict {
        RateVerdict::Admitted => match state.facade.backend.enter(&caller, group) {
            Ok(_place) => next.run(request).await,
            Err(error) => {
                let kind = match group {
                    RateGroup::Create => OperationKind::Create,
                    _ => OperationKind::Other,
                };
                FacadeError::native("the call", kind, error).into_response()
            }
        },
        RateVerdict::Limited { retry_after_secs } => RateLimitedSnafu {
            retry_after_secs: retry_after_secs.max(1),
        }
        .build()
        .into_response(),
    };
    if let Some(rate) = decision.headers {
        let headers = response.headers_mut();
        headers.insert(RATE_LIMIT_LIMIT, HeaderValue::from(rate.limit));
        headers.insert(RATE_LIMIT_REMAINING, HeaderValue::from(rate.remaining));
        headers.insert(RATE_LIMIT_RESET, HeaderValue::from(rate.reset_secs));
    }
    response.extensions_mut().insert(caller);
    response
}

/// Every route this deployment does not serve, and every method a served path does not serve.
async fn not_served(method: Method, uri: Uri) -> Response {
    NotServedSnafu {
        method: method.to_string(),
        path: uri.path().to_owned(),
    }
    .build()
    .into_response()
}

fn path_rejected() -> FacadeError {
    InvalidSnafu {
        reason: "the sandbox ID in the path does not decode",
    }
    .build()
}

fn sandbox_path(path: std::result::Result<Path<String>, PathRejection>) -> Result<String> {
    path.map(|Path(raw)| raw).map_err(|_| path_rejected())
}

/// The bytes of a body; an extractor rejection answers in the E2B body.
fn body_bytes(body: std::result::Result<Bytes, BytesRejection>) -> Result<Bytes> {
    match body {
        Ok(bytes) => Ok(bytes),
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            TooLargeSnafu { limit: BODY_LIMIT }.fail()
        }
        Err(_) => invalid("the body cannot be read"),
    }
}

/// The request `bytes` hold. A field the qualified SDK release does not send is counted: the first sign of
/// a client with a later one.
fn decode<B, T>(facade: &Facade<B>, bytes: &[u8]) -> Result<T>
where
    B: FacadeBackend,
    T: wire::validate::Validated + serde::de::DeserializeOwned,
{
    wire::decode(bytes).inspect_err(|error| {
        if let FacadeError::UnknownField { field, .. } = error {
            facade.backend().refuses_field(field);
        }
    })
}

/// A body a route requires.
fn required<B, T>(facade: &Facade<B>, body: std::result::Result<Bytes, BytesRejection>) -> Result<T>
where
    B: FacadeBackend,
    T: wire::validate::Validated + serde::de::DeserializeOwned,
{
    let bytes = body_bytes(body)?;
    if bytes.is_empty() {
        return invalid("a JSON body is required");
    }
    decode(facade, &bytes)
}

fn respond(result: Result<Response>) -> Response {
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn create<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let body: models::NewSandbox = required(&facade, body)?;
            let sandbox = facade.create(&caller, body, AskedSize::default()).await?;
            Ok((StatusCode::CREATED, Json(sandbox)).into_response())
        }
        .await,
    )
}

async fn create_v2<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let key = CreateKey::of(&headers)?;
            let (body, size) = of_v2(required(&facade, body)?)?;
            let sandbox = match key {
                Some(key) => facade.create_named(&caller, key, body, size).await?,
                None => facade.create(&caller, body, size).await?,
            };
            Ok((StatusCode::CREATED, Json(sandbox)).into_response())
        }
        .await,
    )
}

async fn list<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    RawQuery(query): RawQuery,
) -> Response {
    respond(
        async {
            let request = parse_list_query(query.as_deref())?;
            let (sandboxes, next) = facade.list(&caller, request).await?;
            let mut response = Json(sandboxes).into_response();
            if let Some(token) = next.and_then(|t| HeaderValue::from_str(&t).ok()) {
                response
                    .headers_mut()
                    .insert(HeaderName::from_static(NEXT_TOKEN_HEADER), token);
            }
            Ok(response)
        }
        .await,
    )
}

async fn read<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    path: std::result::Result<Path<String>, PathRejection>,
) -> Response {
    respond(
        async {
            let raw = sandbox_path(path)?;
            let detail = facade.get(&caller, &raw).await?;
            Ok(Json(detail).into_response())
        }
        .await,
    )
}

async fn kill<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    path: std::result::Result<Path<String>, PathRejection>,
) -> Response {
    respond(
        async {
            let raw = sandbox_path(path)?;
            facade.kill(&caller, &raw).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        .await,
    )
}

async fn pause<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    path: std::result::Result<Path<String>, PathRejection>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let raw = sandbox_path(path)?;
            // The SDK sends no body; a body, where one is sent, is `{"memory": bool}`.
            let bytes = body_bytes(body)?;
            let body: Option<models::PauseSandbox> = if bytes.is_empty() {
                None
            } else {
                Some(decode(&facade, &bytes)?)
            };
            facade.pause(&caller, &raw, body).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        .await,
    )
}

async fn connect<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    path: std::result::Result<Path<String>, PathRejection>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let raw = sandbox_path(path)?;
            let body: models::ConnectSandbox = required(&facade, body)?;
            let as_it_is = AskedResume::default();
            let connected = (facade.connect(&caller, &raw, body.timeout, as_it_is)).await?;
            Ok(connected_answer(connected))
        }
        .await,
    )
}

async fn connect_v2<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    path: std::result::Result<Path<String>, PathRejection>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let raw = sandbox_path(path)?;
            let bytes = body_bytes(body)?;
            let body: models::ConnectSandboxV2 = if bytes.is_empty() {
                models::ConnectSandboxV2::new()
            } else {
                decode(&facade, &bytes)?
            };
            let timeout = body.timeout.unwrap_or(DEFAULT_TIMEOUT_SECS_V2);
            let asked = AskedResume {
                memory: body.memory,
                size: AskedSize::new(body.cpu_count, body.memory_mb)?,
            };
            let connected = facade.connect(&caller, &raw, timeout, asked).await?;
            Ok(connected_answer(connected))
        }
        .await,
    )
}

fn connected_answer((connected, sandbox): (Connected, models::Sandbox)) -> Response {
    let status = match connected {
        Connected::Running => StatusCode::OK,
        Connected::Resumed => StatusCode::CREATED,
    };
    (status, Json(sandbox)).into_response()
}

async fn set_timeout<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    path: std::result::Result<Path<String>, PathRejection>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let raw = sandbox_path(path)?;
            let body: models::SandboxTimeout = required(&facade, body)?;
            facade.set_timeout(&caller, &raw, body).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        .await,
    )
}

async fn metrics<B: FacadeBackend>(
    State(facade): State<Arc<Facade<B>>>,
    Extension(caller): Extension<Caller>,
    path: std::result::Result<Path<String>, PathRejection>,
    RawQuery(query): RawQuery,
) -> Response {
    respond(
        async {
            let raw = sandbox_path(path)?;
            check_metrics_query(query.as_deref())?;
            let sample = facade.metrics(&caller, &raw).await?;
            Ok(Json(sample).into_response())
        }
        .await,
    )
}

//! The public API as the operator calls it, with one tenant's bearer token, behind a trait so the
//! reconcile decisions are tested against a fake ([`HttpPublicApi`] in production). The operator
//! never calls a node and never joins placement.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_api::models::{
    CreateSandboxRequest, ErrorBody, ErrorCode, PauseKind, PauseRequest, PauseRetention,
    ResumeRequest, Sandbox, SandboxList,
};
use agentrun_secret_file::Token;
use bytes::Bytes;
use http::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue, RETRY_AFTER};
use http::{Method, Request};
use http_body_util::{BodyExt, Full, Limited};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::Notify;

use crate::connect::Dialer;
use crate::metrics::{AnswerCode, CallLabels, METRICS, Route};

/// The header that carries a mutation's idempotency key.
pub const IDEMPOTENCY_KEY: &str = "idempotency-key";

/// The header that carries a request's ID, by which the API's log names it.
pub const REQUEST_ID: &str = "x-agentrun-request-id";

/// The entries of one page of a list: the most the API gives.
pub const LIST_LIMIT: u32 = 1_000;

/// The longest a call waits that no guest's start is part of.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// The largest answer the operator reads.
const MAX_ANSWER: usize = 16 << 20;

/// A call that did not answer what was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// No answer, or one that does not read.
    Transport(String),
    /// A list that is not the whole of what it lists, so nothing follows from what it leaves out.
    Incomplete {
        /// What is missing.
        reason: String,
        /// The wait the API advises.
        retry_after: Option<Duration>,
    },
    /// The API answered a refusal.
    Refused {
        /// The HTTP status.
        status: u16,
        /// The public error code, when the body read.
        code: Option<ErrorCode>,
        /// The message.
        message: String,
        /// Whether the same request may succeed later.
        retryable: bool,
        /// The wait the API advises.
        retry_after: Option<Duration>,
    },
}

impl ApiError {
    /// The wait before the reconcile asks again: the API's advice, else 10 s.
    pub fn requeue(&self) -> Duration {
        match self {
            ApiError::Refused {
                retry_after: Some(d),
                ..
            }
            | ApiError::Incomplete {
                retry_after: Some(d),
                ..
            } => *d,
            _ => Duration::from_secs(10),
        }
    }

    /// Whether the API answered that the sandbox is not there. Such a status without the API's own
    /// code is another server's answer, and says nothing of a sandbox.
    pub fn absent(&self) -> bool {
        matches!(
            self,
            ApiError::Refused {
                code: Some(ErrorCode::NotFound | ErrorCode::Gone),
                ..
            }
        )
    }

    /// Whether the token is refused: the API does not know it, or it may not do this.
    pub fn unauthorized(&self) -> bool {
        matches!(
            self,
            ApiError::Refused {
                status: 401 | 403,
                ..
            }
        )
    }

    /// Whether a create that ended so left no sandbox behind and none on its way. Every refusal of
    /// the API says so but those that name an outcome it does not know itself; a lost answer and
    /// one that is not the API's say nothing.
    pub fn settles_a_create(&self) -> bool {
        matches!(
            self,
            ApiError::Refused { code: Some(code), .. } if !matches!(
                code,
                ErrorCode::CreateOutcomeAmbiguous
                    | ErrorCode::OperationOutcomeAmbiguous
                    | ErrorCode::OwnerUnavailable
                    | ErrorCode::Internal
            )
        )
    }

    /// Whether the same request will be refused again.
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            ApiError::Refused {
                retryable: false,
                ..
            }
        )
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Transport(reason) => write!(f, "no answer: {reason}"),
            ApiError::Incomplete { reason, .. } => write!(f, "the list is not whole: {reason}"),
            ApiError::Refused {
                status,
                code,
                message,
                ..
            } => match code {
                Some(code) => write!(f, "{status} {code}: {message}"),
                None => write!(f, "{status}: {message}"),
            },
        }
    }
}

/// A call's result.
pub type ApiResult<T> = std::result::Result<T, ApiError>;

/// The public API routes the operator calls.
pub trait SandboxApi: Send + Sync + 'static {
    /// Creates a sandbox and answers once it is ready.
    fn create(
        &self,
        request: &CreateSandboxRequest,
    ) -> impl Future<Output = ApiResult<Sandbox>> + Send;

    /// A page of the tenant's sandboxes whose label `key` is `value`, of a list that asks every
    /// node and fails where one does not answer.
    fn list(
        &self,
        key: &str,
        value: &str,
        cursor: Option<&str>,
    ) -> impl Future<Output = ApiResult<SandboxList>> + Send;

    /// One sandbox.
    fn get(&self, sandbox_id: &str) -> impl Future<Output = ApiResult<Sandbox>> + Send;

    /// Pauses a sandbox on its node, under an idempotency key.
    fn pause(&self, sandbox_id: &str, key: &str) -> impl Future<Output = ApiResult<()>> + Send;

    /// Resumes a paused sandbox, under an idempotency key. The answer names no state: a repeat is
    /// answered as the first call was, whatever has become of the sandbox since.
    fn resume(&self, sandbox_id: &str, key: &str) -> impl Future<Output = ApiResult<()>> + Send;

    /// Kills a sandbox, under an idempotency key.
    fn kill(&self, sandbox_id: &str, key: &str) -> impl Future<Output = ApiResult<()>> + Send;
}

/// The public API over HTTPS, or over HTTP where something else encrypts the path.
#[derive(Clone)]
pub struct HttpPublicApi {
    dialer: Dialer,
    base: String,
    token: Token,
    /// Told when the API refuses the token: the file may hold a newer one.
    refused: Arc<Notify>,
    create_timeout: Duration,
}

impl std::fmt::Debug for HttpPublicApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpPublicApi")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

/// Escapes a path segment or a query value.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

impl HttpPublicApi {
    /// The API at `base` with `token`. A create waits for its guest, `create_timeout` at most;
    /// every other call has 30 s, or `create_timeout` where that is shorter.
    pub fn new(base: &str, token: Token, dialer: Dialer, create_timeout: Duration) -> Self {
        HttpPublicApi {
            dialer,
            base: base.trim_end_matches('/').to_owned(),
            token,
            refused: Arc::default(),
            create_timeout,
        }
    }

    /// Told each time the API refuses the token.
    pub fn refusals(&self) -> Arc<Notify> {
        Arc::clone(&self.refused)
    }

    async fn call<B: Serialize, T: DeserializeOwned>(
        &self,
        route: Route,
        method: Method,
        path: &str,
        body: Option<&B>,
        key: Option<&str>,
    ) -> ApiResult<Option<T>> {
        let started = Instant::now();
        let result = self.exchange(route, method, path, body, key).await;
        METRICS
            .api_call_seconds
            .with(route)
            .observe_duration(started.elapsed());
        let code = AnswerCode::of(&result);
        METRICS
            .api_calls_total
            .with(CallLabels { route, code })
            .inc();
        if code == AnswerCode::Unauthenticated {
            self.refused.notify_one();
        }
        result
    }

    async fn exchange<B: Serialize, T: DeserializeOwned>(
        &self,
        route: Route,
        method: Method,
        path: &str,
        body: Option<&B>,
        key: Option<&str>,
    ) -> ApiResult<Option<T>> {
        let request_id = agentrun_identity::RequestId::new_v7().to_string();
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base))
            .header(REQUEST_ID, &request_id)
            .header(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {}", self.token.get())).map_err(|_| {
                    ApiError::Transport("the token is not a header value".to_owned())
                })?,
            );
        if let Some(key) = key {
            builder = builder.header(IDEMPOTENCY_KEY, key);
        }
        let body = match body {
            Some(b) => {
                builder = builder.header(CONTENT_TYPE, "application/json");
                Full::new(Bytes::from(
                    serde_json::to_vec(b).map_err(|e| ApiError::Transport(e.to_string()))?,
                ))
            }
            None => Full::new(Bytes::new()),
        };
        let request = builder
            .body(body)
            .map_err(|e| ApiError::Transport(e.to_string()))?;
        let exchange = async {
            let response = self
                .dialer
                .client()
                .request(request)
                .await
                .map_err(|e| ApiError::Transport(whole(&e)))?;
            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            let bytes = Limited::new(response.into_body(), MAX_ANSWER)
                .collect()
                .await
                .map_err(|e| ApiError::Transport(e.to_string()))?
                .to_bytes();
            Ok::<_, ApiError>((status, retry_after, bytes))
        };
        let longest = match route {
            Route::Create => self.create_timeout,
            _ => self.create_timeout.min(READ_TIMEOUT),
        };
        let (status, retry_after, bytes) = tokio::time::timeout(longest, exchange)
            .await
            .map_err(|_| ApiError::Transport("the call timed out".to_owned()))??;
        let answer = decode_answer(status, retry_after, &bytes);
        if let Err(error) = &answer {
            tracing::debug!(%error, route = ?route, %request_id, "the public API refused a call");
        }
        answer
    }
}

/// An error with what caused it: the client's own text ends at "client error (Connect)".
fn whole(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut next = error.source();
    while let Some(cause) = next {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        next = cause.source();
    }
    text
}

/// Reads an answer: a model on `2xx` (none on an empty body), a refusal otherwise.
pub fn decode_answer<T: DeserializeOwned>(
    status: u16,
    retry_after: Option<Duration>,
    bytes: &[u8],
) -> ApiResult<Option<T>> {
    if (200..300).contains(&status) {
        if bytes.is_empty() {
            return Ok(None);
        }
        return serde_json::from_slice(bytes)
            .map(Some)
            .map_err(|e| ApiError::Transport(format!("the answer does not read: {e}")));
    }
    let body: Option<ErrorBody> = serde_json::from_slice(bytes).ok();
    let retry_after = retry_after.or_else(|| {
        body.as_ref()
            .and_then(|b| b.retry_after_ms)
            .map(Duration::from_millis)
    });
    Err(ApiError::Refused {
        status,
        code: body.as_ref().map(|b| b.code),
        message: body
            .as_ref()
            .map_or_else(|| format!("status {status}"), |b| b.message.clone()),
        retryable: body.as_ref().is_some_and(|b| b.retryable) || status == 429 || status >= 500,
        retry_after,
    })
}

fn required<T>(answer: Option<T>) -> ApiResult<T> {
    answer.ok_or_else(|| ApiError::Transport("an empty answer".to_owned()))
}

const NO_BODY: Option<&()> = None;

impl SandboxApi for HttpPublicApi {
    async fn create(&self, request: &CreateSandboxRequest) -> ApiResult<Sandbox> {
        let path = "/v1/sandboxes";
        required(
            self.call(Route::Create, Method::POST, path, Some(request), None)
                .await?,
        )
    }

    async fn list(&self, key: &str, value: &str, cursor: Option<&str>) -> ApiResult<SandboxList> {
        let label = escape(&format!("{key}={value}"));
        let mut path = format!("/v1/sandboxes?consistent=true&limit={LIST_LIMIT}&label={label}");
        if let Some(cursor) = cursor {
            path.push_str(&format!("&cursor={}", escape(cursor)));
        }
        required(
            self.call(Route::List, Method::GET, &path, NO_BODY, None)
                .await?,
        )
    }

    async fn get(&self, sandbox_id: &str) -> ApiResult<Sandbox> {
        let path = format!("/v1/sandboxes/{}", escape(sandbox_id));
        required(
            self.call(Route::Get, Method::GET, &path, NO_BODY, None)
                .await?,
        )
    }

    async fn pause(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let path = format!("/v1/sandboxes/{}:pause", escape(sandbox_id));
        let request = PauseRequest {
            kind: Some(PauseKind::Memory),
            retention: Some(PauseRetention::NodeLocal),
            ..PauseRequest::default()
        };
        self.call::<_, serde_json::Value>(
            Route::Pause,
            Method::POST,
            &path,
            Some(&request),
            Some(key),
        )
        .await
        .map(|_| ())
    }

    async fn resume(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let path = format!("/v1/sandboxes/{}:resume", escape(sandbox_id));
        let request = ResumeRequest::default();
        self.call::<_, serde_json::Value>(
            Route::Resume,
            Method::POST,
            &path,
            Some(&request),
            Some(key),
        )
        .await
        .map(|_| ())
    }

    async fn kill(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let path = format!("/v1/sandboxes/{}", escape(sandbox_id));
        self.call::<(), serde_json::Value>(Route::Kill, Method::DELETE, &path, None, Some(key))
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
#[path = "api.test.rs"]
mod tests;

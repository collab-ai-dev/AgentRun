//! The public API as the operator calls it, with one tenant's bearer token, behind a trait so the
//! reconcile decisions are tested against a fake ([`HttpPublicApi`] in production). The operator
//! never calls a node and never joins placement.

use std::future::Future;
use std::time::Duration;

use agentrun_api::models::{
    CreateSandboxRequest, ErrorBody, ErrorCode, PauseKind, PauseRequest, PauseRetention,
    ResumeRequest, Sandbox, SandboxList,
};
use bytes::Bytes;
use http::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue, RETRY_AFTER};
use http::{Method, Request};
use http_body_util::{BodyExt, Full, Limited};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The header that carries a mutation's idempotency key.
pub const IDEMPOTENCY_KEY: &str = "idempotency-key";

/// The largest answer the operator reads.
const MAX_ANSWER: usize = 16 << 20;

/// A call that did not answer what was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// No answer, or one that does not read.
    Transport(String),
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
            } => *d,
            _ => Duration::from_secs(10),
        }
    }

    /// Whether the API answered `not_found` or `gone`.
    pub fn absent(&self) -> bool {
        matches!(
            self,
            ApiError::Refused {
                status: 404 | 410,
                ..
            }
        )
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Transport(reason) => write!(f, "no answer: {reason}"),
            ApiError::Refused {
                status,
                code,
                message,
                ..
            } => match code {
                Some(code) => write!(f, "{status} {code:?}: {message}"),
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

    /// A page of the tenant's sandboxes whose label `key` is `value`.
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

    /// Resumes a paused sandbox, under an idempotency key.
    fn resume(
        &self,
        sandbox_id: &str,
        key: &str,
    ) -> impl Future<Output = ApiResult<Sandbox>> + Send;

    /// Kills a sandbox, under an idempotency key.
    fn kill(&self, sandbox_id: &str, key: &str) -> impl Future<Output = ApiResult<()>> + Send;
}

/// The public API over HTTPS (or HTTP inside a cluster).
#[derive(Clone)]
pub struct HttpPublicApi {
    client: Client<HttpsConnector<HttpConnector>, Full<Bytes>>,
    base: String,
    token: String,
    timeout: Duration,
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
    /// The API at `base` with `token`; every call bounded by `timeout` (a create waits for its
    /// guest, so the operator's timeout covers a start).
    pub fn new(base: &str, token: String, timeout: Duration) -> std::io::Result<Self> {
        let connector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_native_roots()?
            .https_or_http()
            .enable_http1()
            .build();
        Ok(HttpPublicApi {
            client: Client::builder(TokioExecutor::new()).build(connector),
            base: base.trim_end_matches('/').to_owned(),
            token,
            timeout,
        })
    }

    async fn call<B: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
        key: Option<&str>,
    ) -> ApiResult<Option<T>> {
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base))
            .header(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {}", self.token)).map_err(|_| {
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
                .client
                .request(request)
                .await
                .map_err(|e| ApiError::Transport(e.to_string()))?;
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
        let (status, retry_after, bytes) = tokio::time::timeout(self.timeout, exchange)
            .await
            .map_err(|_| ApiError::Transport("the call timed out".to_owned()))??;
        decode_answer(status, retry_after, &bytes)
    }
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
        required(
            self.call(Method::POST, "/v1/sandboxes", Some(request), None)
                .await?,
        )
    }

    async fn list(&self, key: &str, value: &str, cursor: Option<&str>) -> ApiResult<SandboxList> {
        let mut path = format!("/v1/sandboxes?label={}", escape(&format!("{key}={value}")));
        if let Some(cursor) = cursor {
            path.push_str(&format!("&cursor={}", escape(cursor)));
        }
        required(self.call(Method::GET, &path, NO_BODY, None).await?)
    }

    async fn get(&self, sandbox_id: &str) -> ApiResult<Sandbox> {
        let path = format!("/v1/sandboxes/{}", escape(sandbox_id));
        required(self.call(Method::GET, &path, NO_BODY, None).await?)
    }

    async fn pause(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let path = format!("/v1/sandboxes/{}:pause", escape(sandbox_id));
        let request = PauseRequest {
            kind: Some(PauseKind::Memory),
            retention: Some(PauseRetention::NodeLocal),
            ..PauseRequest::default()
        };
        self.call::<_, serde_json::Value>(Method::POST, &path, Some(&request), Some(key))
            .await
            .map(|_| ())
    }

    async fn resume(&self, sandbox_id: &str, key: &str) -> ApiResult<Sandbox> {
        let path = format!("/v1/sandboxes/{}:resume", escape(sandbox_id));
        required(
            self.call(
                Method::POST,
                &path,
                Some(&ResumeRequest::default()),
                Some(key),
            )
            .await?,
        )
    }

    async fn kill(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let path = format!("/v1/sandboxes/{}", escape(sandbox_id));
        self.call::<(), serde_json::Value>(Method::DELETE, &path, None, Some(key))
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
#[path = "api.test.rs"]
mod tests;

//! The client: its configuration, and the one path every call takes (headers, idempotency key,
//! retries, error mapping).

use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::IdempotencyKey;
use agentrun_error::ErrorBody;
use agentrun_identity::RequestId;
use bytes::Bytes;
use http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, Response};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::{IntoError, ResultExt};

use crate::data_plane::ConnectPolicy;
use crate::endpoint::Endpoint;
use crate::error::{
    ApiSnafu, DecodeSnafu, EncodeSnafu, Error, InvalidArgumentSnafu, ReadBodySnafu, Result,
    TimeoutSnafu, TransportSnafu, UnexpectedAnswerSnafu,
};
use crate::retry::{Failure, Replay, RetryPolicy, Verdict, advised_wait, judge};
use crate::transport::{ClientIdentity, Roots, Transport, parse_pem};

/// The request header that names a request.
pub const REQUEST_ID_HEADER: &str = "x-agentrun-request-id";
/// The request header that names a mutation's operation.
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";
/// The answer header set on a replay of an earlier request.
pub const IDEMPOTENCY_REPLAYED_HEADER: &str = "idempotency-replayed";

/// The largest answer body the client reads.
const MAX_BODY_BYTES: usize = 128 << 20;

/// What a create does with the attempts a `create_outcome_ambiguous` answer lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AmbiguousCreate {
    /// Delete each listed attempt (a delete of each is safe), then return the error.
    #[default]
    DeleteAttempts,
    /// Leave them, and return the error with every attempt listed.
    Keep,
}

/// Builds a [`Client`].
#[derive(Clone)]
pub struct ClientBuilder {
    endpoint: String,
    token: Option<String>,
    retry: RetryPolicy,
    request_timeout: Duration,
    connect_timeout: Duration,
    connect: ConnectPolicy,
    agent_timeout: Duration,
    helper_timeout: Duration,
    roots: Roots,
    identity: Option<ClientIdentity>,
    ambiguous_create: AmbiguousCreate,
    user_agent: String,
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("endpoint", &self.endpoint)
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .field("retry", &self.retry)
            .field("request_timeout", &self.request_timeout)
            .field("connect_timeout", &self.connect_timeout)
            .field("roots", &self.roots)
            .field("identity", &self.identity)
            .field("ambiguous_create", &self.ambiguous_create)
            .finish()
    }
}

impl ClientBuilder {
    /// The tenant's bearer token.
    pub fn token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    /// How calls are retried.
    pub fn retry_policy(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    /// The bound of one attempt, its answer's body included. The default is 90 s: a create
    /// waits for its guest up to 60 s on the server.
    pub fn request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// The bound of one connection's TCP connect.
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// How long an agent that a stream reached may take to answer it, and how often it is asked
    /// over a new one.
    pub fn connect_policy(mut self, policy: ConnectPolicy) -> Self {
        self.connect = policy;
        self
    }

    /// How long a guest's agent may take to answer a request, 60 s by default: the start of a
    /// process, a file's metadata, the open of a transfer. What a process or a transfer takes
    /// itself has no bound.
    pub fn agent_request_timeout(mut self, timeout: Duration) -> Self {
        self.agent_timeout = timeout;
        self
    }

    /// The bound of one call of a guest's one-shot helper, such as the one that opens a desktop
    /// ([`HELPER_TIMEOUT`](crate::HELPER_TIMEOUT) by default).
    pub fn helper_timeout(mut self, timeout: Duration) -> Self {
        self.helper_timeout = timeout;
        self
    }

    /// Trusts only the certificate authorities of this PEM bundle, in place of the host's.
    pub fn root_certificates_pem(mut self, pem: &[u8]) -> Result<Self> {
        self.roots = Roots::Only(parse_pem(pem)?);
        Ok(self)
    }

    /// Shows this certificate to a server that asks for one, as a cell's own listeners do: the
    /// certificate with its chain, and its private key, each PEM text.
    pub fn client_certificate_pem(mut self, chain: &[u8], key: &[u8]) -> Result<Self> {
        self.identity = Some(ClientIdentity::parse(chain, key)?);
        Ok(self)
    }

    /// What a create does with the attempts of an ambiguous outcome.
    pub fn ambiguous_create(mut self, policy: AmbiguousCreate) -> Self {
        self.ambiguous_create = policy;
        self
    }

    /// The `User-Agent` the client sends.
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// The client. It starts no runtime; it must be used inside a Tokio runtime.
    pub fn build(self) -> Result<Client> {
        let endpoint = Endpoint::parse(&self.endpoint)?;
        let token = match self.token {
            Some(token) => {
                let token = token.trim();
                let mut value = HeaderValue::from_str(&format!("Bearer {token}"))
                    .ok()
                    .filter(|_| !token.is_empty())
                    .ok_or_else(|| {
                        InvalidArgumentSnafu {
                            what: "token",
                            reason: "a token is visible ASCII text".to_string(),
                        }
                        .build()
                    })?;
                value.set_sensitive(true);
                Some(value)
            }
            None => None,
        };
        let user_agent = HeaderValue::from_str(&self.user_agent).map_err(|_| {
            InvalidArgumentSnafu {
                what: "user agent",
                reason: "it is visible ASCII text".to_string(),
            }
            .build()
        })?;
        if self.retry.max_attempts == 0 {
            return InvalidArgumentSnafu {
                what: "retry policy",
                reason: "a call makes at least one attempt".to_string(),
            }
            .fail();
        }
        let connect = [
            self.connect.answer,
            self.connect.pause,
            self.connect.total,
            self.agent_timeout,
        ];
        if connect.contains(&Duration::ZERO) {
            return InvalidArgumentSnafu {
                what: "connect policy",
                reason: "each of its times and an agent's request timeout is above zero"
                    .to_string(),
            }
            .fail();
        }
        let transport = Transport::new(&self.roots, self.identity.as_ref(), self.connect_timeout)?;
        Ok(Client {
            inner: Arc::new(Inner {
                endpoint,
                token,
                transport,
                retry: self.retry,
                request_timeout: self.request_timeout,
                connect: self.connect,
                agent_timeout: self.agent_timeout,
                helper_timeout: self.helper_timeout,
                user_agent,
                ambiguous_create: self.ambiguous_create,
            }),
            key: None,
        })
    }
}

/// A typed client of the public API, for a cell's API servers and a standalone node alike.
///
/// A clone shares the connection pool. Each mutation carries a fresh idempotency key, reused
/// across its retries; [`Client::with_idempotency_key`] names the key instead.
#[derive(Clone)]
pub struct Client {
    pub(crate) inner: Arc<Inner>,
    pub(crate) key: Option<IdempotencyKey>,
}

pub(crate) struct Inner {
    pub(crate) endpoint: Endpoint,
    pub(crate) token: Option<HeaderValue>,
    pub(crate) transport: Transport,
    pub(crate) retry: RetryPolicy,
    pub(crate) request_timeout: Duration,
    pub(crate) connect: ConnectPolicy,
    pub(crate) agent_timeout: Duration,
    pub(crate) helper_timeout: Duration,
    pub(crate) user_agent: HeaderValue,
    pub(crate) ambiguous_create: AmbiguousCreate,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("endpoint", &self.inner.endpoint)
            .field("token", &self.inner.token.as_ref().map(|_| "<redacted>"))
            .field("retry", &self.inner.retry)
            .field("request_timeout", &self.inner.request_timeout)
            .field("key", &self.key)
            .finish()
    }
}

/// One call of a route.
#[derive(Debug)]
pub(crate) struct Call {
    pub(crate) method: Method,
    /// The path from `/v1`, each segment encoded.
    pub(crate) path: String,
    /// The encoded query, without `?`.
    pub(crate) query: String,
    pub(crate) body: Option<Bytes>,
    pub(crate) key: Option<IdempotencyKey>,
    pub(crate) replay: Replay,
    /// The statuses the route answers on success.
    pub(crate) expect: &'static [u16],
    pub(crate) accept: &'static str,
    pub(crate) last_event_id: Option<u64>,
}

/// A successful answer, its body read.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) body: Bytes,
}

impl Answer {
    /// The body decoded as the model `T`.
    pub(crate) fn json<T: DeserializeOwned>(&self, what: &'static str) -> Result<T> {
        serde_json::from_slice(&self.body).context(DecodeSnafu { what })
    }
}

/// How one attempt failed.
enum AttemptError {
    /// The server answered an error.
    Answer(Error),
    /// No connection: nothing left the client.
    Connect(Error),
    /// The request may have reached the server.
    Sent(Error),
    /// Not worth a retry.
    Fatal(Error),
}

/// A random value for jitter, from the operating system's randomness behind UUIDv4.
pub(crate) fn random() -> u64 {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    let mut out = [0u8; 8];
    out.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(out)
}

/// A fresh idempotency key: `sdk-` and a UUIDv7, 36 bytes of lowercase letters, digits and a
/// hyphen.
pub(crate) fn fresh_key() -> Result<IdempotencyKey> {
    let text = format!("sdk-{}", agentrun_identity::Uuid::now_v7());
    IdempotencyKey::parse(&text).map_err(|error| {
        InvalidArgumentSnafu {
            what: "idempotency key",
            reason: error.to_string(),
        }
        .build()
    })
}

/// The error a non-success answer stands for.
pub(crate) fn answer_error(status: u16, headers: &HeaderMap, body: &[u8]) -> Error {
    match serde_json::from_slice::<ErrorBody>(body) {
        Ok(error) => {
            let retry_after = advised_wait(Some(&error), headers);
            ApiSnafu {
                status,
                body: Box::new(error),
                retry_after,
            }
            .build()
        }
        Err(_) => {
            let mut text = String::from_utf8_lossy(body).into_owned();
            if text.len() > 512 {
                let mut cut = 512;
                while !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                text.truncate(cut);
            }
            UnexpectedAnswerSnafu { status, text }.build()
        }
    }
}

impl Client {
    /// A builder for a client of the API at `endpoint` (`http` or `https`).
    pub fn builder(endpoint: impl Into<String>) -> ClientBuilder {
        ClientBuilder {
            endpoint: endpoint.into(),
            token: None,
            retry: RetryPolicy::default(),
            request_timeout: Duration::from_secs(90),
            connect_timeout: Duration::from_secs(10),
            connect: ConnectPolicy::default(),
            agent_timeout: crate::data_plane::REQUEST_TIMEOUT,
            helper_timeout: crate::HELPER_TIMEOUT,
            roots: Roots::Native,
            identity: None,
            ambiguous_create: AmbiguousCreate::default(),
            user_agent: concat!("agentrun-sdk/", env!("CARGO_PKG_VERSION")).to_string(),
        }
    }

    /// The endpoint of the API.
    pub fn endpoint(&self) -> &Endpoint {
        &self.inner.endpoint
    }

    /// A client whose keyed mutations carry `key` instead of a fresh one: a repeat of the same
    /// mutation with the same key replays its first answer, even from another process. One key
    /// names one mutation: another mutation on the same resource with it answers
    /// `idempotency_conflict`.
    pub fn with_idempotency_key(&self, key: IdempotencyKey) -> Client {
        Client {
            inner: Arc::clone(&self.inner),
            key: Some(key),
        }
    }

    /// The key of a keyed mutation.
    pub(crate) fn mutation_key(&self) -> Result<IdempotencyKey> {
        match &self.key {
            Some(key) => Ok(key.clone()),
            None => fresh_key(),
        }
    }

    /// A call of `method` on `path`, expecting `expect`.
    pub(crate) fn call(&self, method: Method, path: String, expect: &'static [u16]) -> Call {
        Call {
            method,
            path,
            query: String::new(),
            body: None,
            key: None,
            replay: Replay::Safe,
            expect,
            accept: "application/json",
            last_event_id: None,
        }
    }

    /// A keyed mutation: it carries an idempotency key, reused across its retries.
    pub(crate) fn keyed(
        &self,
        method: Method,
        path: String,
        expect: &'static [u16],
    ) -> Result<Call> {
        Ok(Call {
            key: Some(self.mutation_key()?),
            ..self.call(method, path, expect)
        })
    }

    fn request(&self, call: &Call, request_id: &RequestId) -> Result<Request<Full<Bytes>>> {
        let inner = &self.inner;
        let uri = inner.endpoint.uri(&call.path, &call.query)?;
        let mut builder = Request::builder()
            .method(call.method.clone())
            .uri(uri)
            .header(USER_AGENT, inner.user_agent.clone())
            .header(ACCEPT, call.accept)
            .header(REQUEST_ID_HEADER, request_id.to_string());
        if let Some(token) = &inner.token {
            builder = builder.header(AUTHORIZATION, token.clone());
        }
        if let Some(key) = &call.key {
            builder = builder.header(IDEMPOTENCY_KEY_HEADER, key.as_str());
        }
        if let Some(id) = call.last_event_id {
            builder = builder.header(HeaderName::from_static("last-event-id"), id.to_string());
        }
        let body = match &call.body {
            Some(body) => {
                builder = builder.header(CONTENT_TYPE, "application/json");
                Full::new(body.clone())
            }
            None => Full::new(Bytes::new()),
        };
        builder.body(body).map_err(|error| {
            InvalidArgumentSnafu {
                what: "request",
                reason: error.to_string(),
            }
            .build()
        })
    }

    /// Sends one attempt and answers its head; an error status's body is read into its error.
    async fn head(
        &self,
        call: &Call,
        request_id: &RequestId,
    ) -> std::result::Result<Response<Incoming>, AttemptError> {
        let request = self
            .request(call, request_id)
            .map_err(AttemptError::Fatal)?;
        let response = match self.inner.transport.client.request(request).await {
            Ok(response) => response,
            Err(error) => {
                let connect = error.is_connect();
                let error = TransportSnafu {
                    endpoint: self.inner.endpoint.to_string(),
                }
                .into_error(error);
                return Err(if connect {
                    AttemptError::Connect(error)
                } else {
                    AttemptError::Sent(error)
                });
            }
        };
        let status = response.status().as_u16();
        if call.expect.contains(&status) {
            return Ok(response);
        }
        let (parts, body) = response.into_parts();
        let bytes = read_body(body).await.map_err(AttemptError::Sent)?;
        if (200..300).contains(&status) {
            return Err(AttemptError::Fatal(
                UnexpectedAnswerSnafu {
                    status,
                    text: String::from_utf8_lossy(&bytes).into_owned(),
                }
                .build(),
            ));
        }
        Err(AttemptError::Answer(answer_error(
            status,
            &parts.headers,
            &bytes,
        )))
    }

    /// Runs `attempt` under the retry policy: each attempt bounded by the request timeout, a
    /// retryable failure tried again after its wait.
    async fn retrying<T, F, Fut>(&self, call: &Call, mut attempt: F) -> Result<T>
    where
        F: FnMut(RequestId) -> Fut,
        Fut: Future<Output = std::result::Result<T, AttemptError>>,
    {
        let inner = &self.inner;
        // One request ID names the logical call across its attempts.
        let request_id = RequestId::new_v7();
        let mut number = 0u32;
        loop {
            number += 1;
            let outcome =
                match tokio::time::timeout(inner.request_timeout, attempt(request_id)).await {
                    Ok(outcome) => outcome,
                    Err(_) => Err(AttemptError::Sent(
                        TimeoutSnafu {
                            timeout: inner.request_timeout,
                        }
                        .build(),
                    )),
                };
            let error = match outcome {
                Ok(value) => return Ok(value),
                Err(error) => error,
            };
            let (verdict, error) = match error {
                AttemptError::Fatal(error) => (Verdict::Stop, error),
                AttemptError::Connect(error) => (
                    judge(
                        &inner.retry,
                        call.replay,
                        number,
                        Failure::Connect,
                        random(),
                    ),
                    error,
                ),
                AttemptError::Sent(error) => (
                    judge(&inner.retry, call.replay, number, Failure::Sent, random()),
                    error,
                ),
                AttemptError::Answer(error) => {
                    let failure = Failure::Answer {
                        status: error.status().unwrap_or(500),
                        body: error.body(),
                        retry_after: agentrun_error::ErrorExt::retry_after(&error),
                    };
                    (
                        judge(&inner.retry, call.replay, number, failure, random()),
                        error,
                    )
                }
            };
            match verdict {
                Verdict::Stop => return Err(error),
                Verdict::Retry(wait) => {
                    tracing::debug!(
                        method = %call.method,
                        path = %call.path,
                        attempt = number,
                        wait_ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX),
                        error = %error,
                        "retrying a call"
                    );
                    tokio::time::sleep(wait).await;
                }
            }
        }
    }

    /// Sends `call` and reads its whole answer.
    pub(crate) async fn send(&self, call: Call) -> Result<Answer> {
        self.retrying(&call, |request_id| {
            let call = &call;
            async move {
                let response = self.head(call, &request_id).await?;
                let status = response.status().as_u16();
                let body = read_body(response.into_body())
                    .await
                    .map_err(AttemptError::Sent)?;
                Ok(Answer { status, body })
            }
        })
        .await
    }

    /// Sends `call` and answers the head of its successful answer, the body unread.
    pub(crate) async fn open(&self, call: Call) -> Result<Response<Incoming>> {
        self.retrying(&call, |request_id| {
            let call = &call;
            async move { self.head(call, &request_id).await }
        })
        .await
    }

    /// Serializes `body` as the call's JSON body.
    pub(crate) fn json_body<T: Serialize>(mut call: Call, body: &T) -> Result<Call> {
        call.body = Some(Bytes::from(serde_json::to_vec(body).context(EncodeSnafu)?));
        Ok(call)
    }
}

/// Reads a whole body, bounded.
async fn read_body(body: Incoming) -> Result<Bytes> {
    Limited::new(body, MAX_BODY_BYTES)
        .collect()
        .await
        .map(|collected| collected.to_bytes())
        .context(ReadBodySnafu)
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;

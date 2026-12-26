//! JSON over HTTP to the store, the nodes and the API servers: a bearer token on every call, a
//! deadline on every call, every answer decoded through the generated models' boundary, and every
//! refusal read as an internal error body.
//!
//! An `http://` URL goes over a plain HTTP/1.1 pool (the loopback store); an `https://` URL over
//! the process's mutual-TLS pool, which needs the process's identity.

use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::boundary;
use agentrun_internal_api::models::InternalError;
use agentrun_internal_api::path::InternalUrl;
use agentrun_internal_api::validate::Validated;
use agentrun_tls::{
    ConnectorSettings, GuardedConnector, HopIdentity, PeerGuard, PooledConnector, StatedNodes,
};
use bytes::Bytes;
use http::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue, RETRY_AFTER};
use http::{HeaderMap, Method, Request};
use http_body_util::{BodyExt, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{CallError, CallResult, DecodeSnafu, RefusedSnafu, TimedOutSnafu};

/// The largest answer a call reads.
pub const MAX_ANSWER_BYTES: usize = 32 << 20;

/// An answer as it arrived.
#[derive(Clone, Debug)]
pub struct Raw {
    /// The status.
    pub status: u16,
    /// The headers.
    pub headers: HeaderMap,
    /// The whole body.
    pub body: Bytes,
}

/// One call.
#[derive(Clone, Debug)]
pub struct Call {
    /// What the call is, for errors and logs.
    pub what: &'static str,
    /// The method.
    pub method: Method,
    /// The whole URL.
    pub url: InternalUrl,
    /// The bearer token.
    pub token: Arc<str>,
    /// The JSON body, if any.
    pub body: Option<Bytes>,
    /// Further headers.
    pub headers: Vec<(HeaderName, String)>,
    /// The call's deadline.
    pub timeout: Duration,
}

/// The process's HTTP client: one plain pool and, with an identity, one mutual-TLS pool. Its peers
/// are those that its operator named, or nodes, which said themselves where they are.
#[derive(Clone, Debug)]
pub struct HttpClient {
    plain: Plain,
    tls: Option<PooledConnector<Full<Bytes>>>,
    nodes: Option<Arc<StatedNodes>>,
}

#[derive(Clone, Debug)]
enum Plain {
    Named(Client<HttpConnector, Full<Bytes>>),
    Stated(Client<GuardedConnector, Full<Bytes>>),
}

fn pool<C>(connector: C) -> Client<C, Full<Bytes>>
where
    C: hyper_util::client::legacy::connect::Connect + Clone,
{
    Client::builder(TokioExecutor::new())
        .pool_idle_timeout(Duration::from_secs(90))
        .build(connector)
}

fn options<R>(connector: &mut HttpConnector<R>) {
    connector.set_nodelay(true);
    connector.set_connect_timeout(Some(Duration::from_secs(1)));
}

/// An error with each of its causes: the outer one alone does not say which address was refused.
fn whole(error: &dyn std::error::Error) -> String {
    let causes = std::iter::successors(error.source(), |cause| cause.source());
    causes.fold(error.to_string(), |text, cause| format!("{text}: {cause}"))
}

impl HttpClient {
    /// A client; `identity` enables `https://` URLs. Spawns its connections on the current
    /// runtime.
    pub fn new(identity: Option<HopIdentity>) -> Self {
        let mut connector = HttpConnector::new();
        options(&mut connector);
        HttpClient {
            plain: Plain::Named(pool(connector)),
            tls: identity.map(|id| PooledConnector::new(id, ConnectorSettings::default())),
            nodes: None,
        }
    }

    /// The same for calls to nodes alone: a connection opens only where `nodes` admits it.
    pub fn to_nodes(identity: Option<HopIdentity>, nodes: Arc<StatedNodes>) -> Self {
        let connector = GuardedConnector::new(Arc::clone(nodes.addresses()), options);
        let tls = identity.map(|identity| {
            let guard: Arc<dyn PeerGuard> = Arc::clone(&nodes) as _;
            PooledConnector::guarded(identity, ConnectorSettings::default(), Some(guard))
        });
        HttpClient {
            plain: Plain::Stated(pool(connector)),
            tls,
            nodes: Some(nodes),
        }
    }

    /// The node `node_id` said that it is at `url`: the peer of a call there shows its name, where
    /// certificates are asked for one.
    pub fn expect(&self, url: &InternalUrl, node_id: &str) {
        if let Some(nodes) = &self.nodes {
            nodes.expect(url.as_str(), node_id);
        }
    }

    /// Whether `https://` URLs can be called.
    pub fn speaks_tls(&self) -> bool {
        self.tls.is_some()
    }

    /// Sends one call and reads its whole answer. A `2xx` or `304` answer is returned; anything
    /// else is a refusal read from its internal error body.
    pub async fn call(&self, call: Call) -> CallResult<Raw> {
        let what = call.what;
        let timeout = call.timeout;
        let run = self.exchange(call);
        let raw = match tokio::time::timeout(timeout, run).await {
            Ok(result) => result?,
            Err(_) => {
                return TimedOutSnafu {
                    what,
                    timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
                }
                .fail();
            }
        };
        if (200..300).contains(&raw.status) || raw.status == 304 {
            return Ok(raw);
        }
        Err(refusal(what, &raw))
    }

    async fn exchange(&self, call: Call) -> CallResult<Raw> {
        let what = call.what;
        let request = build(&call)?;
        let response = if call.url.as_str().starts_with("https://") {
            let Some(tls) = &self.tls else {
                return Err(CallError::transport(
                    what,
                    "an https URL needs the process's TLS identity",
                ));
            };
            tls.request(request).await
        } else {
            match &self.plain {
                Plain::Named(pool) => pool.request(request).await,
                Plain::Stated(pool) => pool.request(request).await,
            }
        }
        .map_err(|e| CallError::transport(what, whole(&e)))?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let body = Limited::new(response.into_body(), MAX_ANSWER_BYTES)
            .collect()
            .await
            .map_err(|e| CallError::transport(what, format!("the answer's body: {e}")))?
            .to_bytes();
        Ok(Raw {
            status,
            headers,
            body,
        })
    }
}

fn build(call: &Call) -> CallResult<Request<Full<Bytes>>> {
    let bad = |reason: String| DecodeSnafu {
        what: call.what,
        reason,
    };
    let mut builder = Request::builder()
        .method(call.method.clone())
        .uri(call.url.as_str());
    let bearer = HeaderValue::from_str(&format!("Bearer {}", call.token))
        .map_err(|_| bad("the token is not a header value".to_owned()).build())?;
    builder = builder.header(AUTHORIZATION, bearer);
    for (name, value) in &call.headers {
        let value = HeaderValue::from_str(value)
            .map_err(|_| bad(format!("header {name} is not a header value")).build())?;
        builder = builder.header(name, value);
    }
    let body = match &call.body {
        Some(bytes) => {
            builder = builder.header(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            Full::new(bytes.clone())
        }
        None => Full::new(Bytes::new()),
    };
    builder
        .body(body)
        .map_err(|e| bad(format!("the request does not build: {e}")).build())
}

/// The refusal an answer carries.
pub fn refusal(what: &'static str, raw: &Raw) -> CallError {
    let retry_after_secs = raw
        .headers
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    match boundary::from_slice::<InternalError>(&raw.body) {
        Ok(body) => RefusedSnafu {
            what,
            status: raw.status,
            body,
            retry_after_secs,
        }
        .build(),
        Err(e) => DecodeSnafu {
            what,
            reason: format!("a {} answer without an error body: {e}", raw.status),
        }
        .build(),
    }
}

/// Encodes a request body.
pub fn encode<T: Serialize>(what: &'static str, value: &T) -> CallResult<Bytes> {
    serde_json::to_vec(value).map(Bytes::from).map_err(|e| {
        DecodeSnafu {
            what,
            reason: format!("the request does not encode: {e}"),
        }
        .build()
    })
}

/// Decodes an answer's body through the model's boundary.
pub fn decode<T: Validated + DeserializeOwned>(what: &'static str, raw: &Raw) -> CallResult<T> {
    boundary::from_slice::<T>(&raw.body).map_err(|e| {
        DecodeSnafu {
            what,
            reason: e.to_string(),
        }
        .build()
    })
}

#[cfg(test)]
#[path = "http.test.rs"]
mod tests;

//! The collector's calls to the control store and to nodes: JSON with a bearer token, over HTTP/1
//! to a cleartext peer or over pooled HTTP/2 with mutual TLS to an `https` peer. Every call is
//! bounded by the call timeout, and every answer is decoded through its model's schema.

use std::time::Duration;

use agentrun_internal_api::boundary;
use agentrun_internal_api::models::InternalError;
use agentrun_internal_api::path::InternalUrl;
use agentrun_internal_api::validate::Validated;
use agentrun_tls::{ConnectorSettings, HopIdentity, PooledConnector};
use bytes::Bytes;
use http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use http::{Method, Request, Uri};
use http_body_util::{BodyExt, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::{OptionExt, ResultExt};

use crate::error::{
    CallError, DecodeSnafu, EncodeSnafu, NoIdentitySnafu, ReadBodySnafu, RequestSnafu, SendSnafu,
    StatusSnafu, TimedOutSnafu, UrlSnafu,
};

/// The longest answer read: a node snapshot or a condemnation of 50,000 keys fits.
pub const MAX_ANSWER_BYTES: usize = 64 << 20;

/// How a request carries its body.
type CallBody = Full<Bytes>;

/// The transports of the collector's calls.
pub struct HttpCaller {
    cleartext: Client<HttpConnector, CallBody>,
    tls: Option<PooledConnector<CallBody>>,
    timeout: Duration,
}

impl std::fmt::Debug for HttpCaller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpCaller")
            .field("tls", &self.tls.is_some())
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl HttpCaller {
    /// A caller whose every call is bounded by `timeout`; an `https` peer needs `identity`. It
    /// spawns its connections' tasks on the current runtime.
    pub fn new(identity: Option<HopIdentity>, timeout: Duration) -> Self {
        let mut connector = HttpConnector::new();
        connector.set_nodelay(true);
        connector.set_connect_timeout(Some(timeout));
        let cleartext = Client::builder(TokioExecutor::new())
            .pool_idle_timeout(Duration::from_secs(90))
            .build(connector);
        let tls = identity.map(|identity| {
            PooledConnector::new(
                identity,
                ConnectorSettings {
                    connect_timeout: timeout,
                    ..ConnectorSettings::default()
                },
            )
        });
        HttpCaller {
            cleartext,
            tls,
            timeout,
        }
    }

    /// The bound of every call.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Sends `body` as JSON and decodes the answer as `T`.
    pub async fn call<T, B>(
        &self,
        what: &'static str,
        method: Method,
        url: &InternalUrl,
        token: &str,
        body: Option<&B>,
    ) -> Result<T, CallError>
    where
        T: Validated + DeserializeOwned,
        B: Serialize,
    {
        let encoded = match body {
            Some(body) => Some(serde_json::to_vec(body).context(EncodeSnafu { what })?),
            None => None,
        };
        let answer = self.exchange(what, method, url, token, encoded).await?;
        boundary::from_slice(&answer).context(DecodeSnafu { what })
    }

    /// Sends a request with no body and expects an answer with none worth reading.
    pub async fn call_empty(
        &self,
        what: &'static str,
        method: Method,
        url: &InternalUrl,
        token: &str,
    ) -> Result<(), CallError> {
        self.exchange(what, method, url, token, None)
            .await
            .map(|_| ())
    }

    /// One exchange: the body of a success, or the refusal.
    async fn exchange(
        &self,
        what: &'static str,
        method: Method,
        url: &InternalUrl,
        token: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Bytes, CallError> {
        let url = url.as_str();
        let uri: Uri = url.parse().ok().context(UrlSnafu { what, url })?;
        let mut builder = Request::builder()
            .method(method)
            .uri(uri.clone())
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(ACCEPT, "application/json");
        if body.is_some() {
            builder = builder.header(CONTENT_TYPE, "application/json");
        }
        let request = builder
            .body(Full::new(Bytes::from(body.unwrap_or_default())))
            .context(RequestSnafu { what })?;
        let sent = async {
            let response = match uri.scheme_str() {
                Some("http") => self.cleartext.request(request).await,
                Some("https") => {
                    let tls = self.tls.as_ref().context(NoIdentitySnafu { what })?;
                    tls.request(request).await
                }
                _ => return UrlSnafu { what, url }.fail(),
            }
            .context(SendSnafu { what })?;
            let status = response.status().as_u16();
            let bytes = Limited::new(response.into_body(), MAX_ANSWER_BYTES)
                .collect()
                .await
                .context(ReadBodySnafu { what })?
                .to_bytes();
            Ok((status, bytes))
        };
        let (status, bytes) = tokio::time::timeout(self.timeout, sent)
            .await
            .ok()
            .context(TimedOutSnafu {
                what,
                waited: self.timeout,
            })??;
        if (200..300).contains(&status) {
            return Ok(bytes);
        }
        match boundary::from_slice::<InternalError>(&bytes) {
            Ok(refusal) => Err(CallError::refused(
                what,
                status,
                &refusal.code.to_string(),
                &refusal.message,
                refusal.retryable,
            )),
            Err(_) => StatusSnafu { what, status }.fail(),
        }
    }
}

#[cfg(test)]
#[path = "http.test.rs"]
mod tests;

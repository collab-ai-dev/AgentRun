//! The ingress's only calls to the control plane: two read-only routes of the API servers, with
//! the data plane role's token. Each call is bounded by the lookup timeout and goes to the API
//! servers in turn; a refusal an API server decodes is its answer, and a server that does not
//! answer passes the call to the next.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_identity::{NodeTag, SandboxId};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{DataPlaneNodeTable, DataPlaneOwner, InternalError};
use agentrun_internal_api::validate::Validated;
use agentrun_tls::{ConnectorSettings, HopIdentity, PooledConnector};
use bytes::Bytes;
use http::header::{ACCEPT, AUTHORIZATION, RETRY_AFTER};
use http::{Method, Request};
use http_body_util::{BodyExt, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::de::DeserializeOwned;

use crate::error::ApiError;
use crate::owners::ControlPlane;

/// The longest answer read: a node table of many nodes fits.
pub const MAX_API_ANSWER_BYTES: usize = 16 << 20;

/// The API servers, as the ingress reads them.
pub struct ApiClient {
    endpoints: Vec<String>,
    token: String,
    timeout: Duration,
    cleartext: Client<HttpConnector, Full<Bytes>>,
    tls: Option<PooledConnector<Full<Bytes>>>,
    next: AtomicUsize,
}

impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiClient")
            .field("endpoints", &self.endpoints)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl ApiClient {
    /// A client of `endpoints` with the service `token`; an `https` endpoint needs `identity`.
    pub fn new(
        endpoints: Vec<String>,
        token: String,
        timeout: Duration,
        identity: Option<HopIdentity>,
    ) -> Self {
        let mut connector = HttpConnector::new();
        connector.set_nodelay(true);
        connector.set_connect_timeout(Some(timeout));
        ApiClient {
            endpoints: endpoints
                .into_iter()
                .map(|e| e.trim_end_matches('/').to_owned())
                .collect(),
            token,
            timeout,
            cleartext: Client::builder(TokioExecutor::new()).build(connector),
            tls: identity.map(|identity| {
                PooledConnector::new(
                    identity,
                    ConnectorSettings {
                        connect_timeout: timeout,
                        ..ConnectorSettings::default()
                    },
                )
            }),
            next: AtomicUsize::new(0),
        }
    }

    async fn get_one<T: Validated + DeserializeOwned>(
        &self,
        endpoint: &str,
        path: &str,
    ) -> Result<T, ApiError> {
        let url = format!("{endpoint}{path}");
        let request = Request::builder()
            .method(Method::GET)
            .uri(&url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .header(ACCEPT, "application/json")
            .body(Full::new(Bytes::new()))
            .map_err(|e| ApiError::unavailable(format!("{url}: {e}")))?;
        let sent = async {
            let response = if url.starts_with("https://") {
                match &self.tls {
                    Some(tls) => tls.request(request).await,
                    None => return Err(ApiError::unavailable("an https API server needs [tls]")),
                }
            } else {
                self.cleartext.request(request).await
            }
            .map_err(|e| ApiError::unavailable(format!("{endpoint}: {e}")))?;
            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            let bytes = Limited::new(response.into_body(), MAX_API_ANSWER_BYTES)
                .collect()
                .await
                .map_err(|e| ApiError::unavailable(format!("{endpoint}: {e}")))?
                .to_bytes();
            Ok((status, retry_after, bytes))
        };
        let (status, retry_after, bytes) = tokio::time::timeout(self.timeout, sent)
            .await
            .map_err(|_| ApiError::unavailable(format!("{endpoint} did not answer in time")))??;
        if (200..300).contains(&status) {
            return boundary::from_slice(&bytes)
                .map_err(|e| ApiError::unavailable(format!("{endpoint}: {e}")));
        }
        match boundary::from_slice::<InternalError>(&bytes) {
            Ok(refusal) => Err(ApiError::refused(
                &refusal.code.to_string(),
                status,
                retry_after,
            )),
            Err(_) => Err(ApiError::unavailable(format!(
                "{endpoint} answered {status} without an error body"
            ))),
        }
    }

    async fn get<T: Validated + DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let count = self.endpoints.len();
        if count == 0 {
            return Err(ApiError::unavailable("no API server is configured"));
        }
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        let mut last = None;
        for i in 0..count {
            let endpoint = &self.endpoints[(start + i) % count];
            match self.get_one(endpoint, path).await {
                Ok(answer) => return Ok(answer),
                Err(refused @ ApiError::Refused { .. }) => return Err(refused),
                Err(error) => {
                    tracing::debug!(endpoint = %endpoint, error = %error, "an API server did not answer");
                    last = Some(error);
                }
            }
        }
        Err(last.unwrap_or_else(|| ApiError::unavailable("no API server answered")))
    }
}

impl ControlPlane for ApiClient {
    async fn node_table(&self) -> Result<DataPlaneNodeTable, ApiError> {
        self.get("/internal/v1/data-plane/nodes").await
    }

    async fn owner(
        &self,
        sandbox: &SandboxId,
        not_here: &[NodeTag],
    ) -> Result<DataPlaneOwner, ApiError> {
        let mut path = format!("/internal/v1/data-plane/sandboxes/{sandbox}/owner");
        if !not_here.is_empty() {
            let tags: Vec<String> = not_here.iter().map(ToString::to_string).collect();
            path.push_str("?not_here=");
            path.push_str(&tags.join(","));
        }
        self.get(&path).await
    }
}

#[cfg(test)]
#[path = "api.test.rs"]
mod tests;

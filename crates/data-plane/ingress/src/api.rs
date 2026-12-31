//! The ingress's only calls to the control plane: two read-only routes of the API servers, with
//! the data plane role's token.
//!
//! One bound covers a call, whatever the number of API servers. The server that answered last is
//! asked first, and each gets an equal share of the time that is left, so a silent one cannot spend
//! the time of the others and costs its share once. What an answer means is read from its code,
//! never from its status:
//!
//! | Class | Then |
//! |---|---|
//! | About the sandbox ([`AnswerClass::Sandbox`]) | It is the answer |
//! | About this proxy's credential ([`AnswerClass::Credential`]) | The next server: a new token may not have reached this one |
//! | No answer ([`AnswerClass::Unanswered`]): every other code, a body outside the contract, a connect error, a timeout | The next server |

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_identity::{NodeTag, RequestId, SandboxId};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{
    DataPlaneNodeTable, DataPlaneOwner, InternalError, InternalErrorCode,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::validate::Validated;
use agentrun_telemetry::REQUEST_ID_HEADER;
use agentrun_tls::{ConnectorSettings, HopIdentity, PooledConnector};
use arc_swap::ArcSwap;
use bytes::Bytes;
use http::header::{ACCEPT, AUTHORIZATION, RETRY_AFTER};
use http::{Method, Request};
use http_body_util::{BodyExt, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use tokio::time::Instant;

use crate::error::ApiError;
use crate::metrics::{ApiOutcome, METRICS};
use crate::owners::{ControlPlane, Refusal, TableAnswer};
use crate::refresh::WARN_EVERY;

/// The longest answer read: a node table of many nodes fits.
pub const MAX_API_ANSWER_BYTES: usize = 16 << 20;

/// The most nodes a question names as passed; the answer is a hint, so what is left out costs
/// nothing.
const MAX_NOT_HERE: usize = 8;

/// What a refusal of an API server speaks of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerClass {
    /// The sandbox: the refusal is the answer.
    Sandbox(Refusal),
    /// The data plane's token, as this server knows it.
    Credential,
    /// Nothing that answers the question: another server may.
    Unanswered,
}

impl AnswerClass {
    /// The class of `code`. Every code has its place here, so a new one does not compile until it
    /// is given one.
    pub fn of(code: InternalErrorCode) -> Self {
        match code {
            InternalErrorCode::NotFound | InternalErrorCode::AttemptCancelled => {
                AnswerClass::Sandbox(Refusal::NotFound)
            }
            InternalErrorCode::Gone => AnswerClass::Sandbox(Refusal::Gone),
            InternalErrorCode::ExplicitResumeRequired => {
                AnswerClass::Sandbox(Refusal::OwnerUnresolved)
            }
            InternalErrorCode::Restoring => AnswerClass::Sandbox(Refusal::Restoring),
            InternalErrorCode::OwnerUnavailable => AnswerClass::Sandbox(Refusal::OwnerUnavailable),
            InternalErrorCode::Unauthenticated | InternalErrorCode::Forbidden => {
                AnswerClass::Credential
            }
            InternalErrorCode::InvalidRequest
            | InternalErrorCode::UnsupportedCombination
            | InternalErrorCode::LifecycleConflict
            | InternalErrorCode::NotCapturable
            | InternalErrorCode::NodeRegistrationRequired
            | InternalErrorCode::IdempotencyConflict
            | InternalErrorCode::OperationSuperseded
            | InternalErrorCode::AnchorSuperseded
            | InternalErrorCode::AuthEpochConflict
            | InternalErrorCode::QuotaExceeded
            | InternalErrorCode::CapacityUnavailable
            | InternalErrorCode::CreateOutcomeAmbiguous
            | InternalErrorCode::OperationOutcomeAmbiguous
            | InternalErrorCode::ArtifactUnavailable
            | InternalErrorCode::PublicationFailed
            | InternalErrorCode::RevisionGap
            | InternalErrorCode::NodeTagConflict
            | InternalErrorCode::NodeTagTaken
            | InternalErrorCode::NotHere
            | InternalErrorCode::AttemptExpired
            | InternalErrorCode::SandboxNotReady
            | InternalErrorCode::SnapshotNotReady
            | InternalErrorCode::SnapshotNotRestorable
            | InternalErrorCode::NoWarm
            | InternalErrorCode::StockHeld
            | InternalErrorCode::WarmCeiling
            | InternalErrorCode::WarmNotReady
            | InternalErrorCode::Internal => AnswerClass::Unanswered,
        }
    }
}

/// The API servers, as the ingress reads them.
pub struct ApiClient {
    servers: ArcSwap<Servers>,
    /// The endpoint that answered last.
    preferred: AtomicUsize,
    /// When the refused credential was last reported.
    credential_reported: Mutex<Option<Instant>>,
}

/// Whom to ask, and with what. A call keeps the one it began with.
struct Servers {
    endpoints: Vec<String>,
    token: String,
    timeout: Duration,
    cleartext: Client<HttpConnector, Full<Bytes>>,
    tls: Option<PooledConnector<Full<Bytes>>>,
}

impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let servers = self.servers.load();
        f.debug_struct("ApiClient")
            .field("endpoints", &servers.endpoints)
            .field("timeout", &servers.timeout)
            .finish_non_exhaustive()
    }
}

impl Servers {
    fn new(
        endpoints: Vec<String>,
        token: String,
        timeout: Duration,
        identity: Option<HopIdentity>,
    ) -> Self {
        let mut connector = HttpConnector::new();
        connector.set_nodelay(true);
        connector.set_connect_timeout(Some(timeout));
        Servers {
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
        }
    }

    async fn get_one<T: Validated + DeserializeOwned>(
        &self,
        endpoint: &str,
        path: &str,
        request_id: Option<RequestId>,
        share: Duration,
    ) -> Result<T, ApiError> {
        let url = format!("{endpoint}{path}");
        let mut request = Request::builder()
            .method(Method::GET)
            .uri(&url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .header(ACCEPT, "application/json");
        if let Some(id) = request_id {
            request = request.header(REQUEST_ID_HEADER, id.to_string());
        }
        let request = request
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
        let (status, retry_after, bytes) = tokio::time::timeout(share, sent)
            .await
            .map_err(|_| ApiError::unavailable(format!("{endpoint} did not answer in time")))??;
        if (200..300).contains(&status) {
            return boundary::from_slice(&bytes)
                .map_err(|e| ApiError::unavailable(format!("{endpoint}: {e}")));
        }
        match boundary::from_slice::<InternalError>(&bytes) {
            Ok(refusal) => Err(ApiError::refused(refusal.code, status, retry_after)),
            Err(_) => Err(ApiError::unavailable(format!(
                "{endpoint} answered {status} without an error body"
            ))),
        }
    }
}

impl ApiClient {
    /// A client of `endpoints` with the service `token`, whose calls each end within `timeout`; an
    /// `https` endpoint needs `identity`.
    pub fn new(
        endpoints: Vec<String>,
        token: String,
        timeout: Duration,
        identity: Option<HopIdentity>,
    ) -> Self {
        let servers = Servers::new(endpoints, token, timeout, identity);
        ApiClient {
            servers: ArcSwap::from_pointee(servers),
            preferred: AtomicUsize::new(0),
            credential_reported: Mutex::new(None),
        }
    }

    /// Asks these from the next call on, over new connections.
    pub fn install(
        &self,
        endpoints: Vec<String>,
        token: String,
        timeout: Duration,
        identity: Option<HopIdentity>,
    ) {
        let servers = Servers::new(endpoints, token, timeout, identity);
        self.servers.store(Arc::new(servers));
        self.preferred.store(0, Ordering::Relaxed);
        // The next refusal is about another token.
        *self.credential_reported.lock() = None;
    }

    /// Asks the endpoints outside `passed` until one answers; answers which one did.
    async fn get<T: Validated + DeserializeOwned>(
        &self,
        path: &str,
        passed: &[usize],
        request_id: Option<RequestId>,
        refusal_answers: bool,
    ) -> Result<(T, usize), ApiError> {
        let servers = self.servers.load_full();
        let count = servers.endpoints.len();
        let start = self.preferred.load(Ordering::Relaxed);
        let asked: Vec<usize> = (0..count)
            .map(|i| (start + i) % count)
            .filter(|endpoint| !passed.contains(endpoint))
            .collect();
        let deadline = Instant::now() + servers.timeout;
        let mut credential = None;
        let mut last = None;
        for (i, &index) in asked.iter().enumerate() {
            let left = deadline.saturating_duration_since(Instant::now());
            let share = left / u32::try_from(asked.len() - i).unwrap_or(1);
            if share.is_zero() {
                break;
            }
            let endpoint = &servers.endpoints[index];
            let error = match servers.get_one(endpoint, path, request_id, share).await {
                Ok(answer) => {
                    self.preferred.store(index, Ordering::Relaxed);
                    METRICS.api_calls_total.with(ApiOutcome::Ok).inc();
                    return Ok((answer, index));
                }
                Err(error) => error,
            };
            tracing::debug!(endpoint = %endpoint, error = %error, "an API server refused or did not answer");
            match error.class() {
                AnswerClass::Sandbox(_) if refusal_answers => {
                    self.preferred.store(index, Ordering::Relaxed);
                    METRICS.api_calls_total.with(ApiOutcome::Final).inc();
                    return Err(error);
                }
                AnswerClass::Credential => credential = Some(error),
                AnswerClass::Sandbox(_) | AnswerClass::Unanswered => last = Some(error),
            }
        }
        if let Some(error) = credential {
            METRICS.api_calls_total.with(ApiOutcome::Credential).inc();
            self.report_credential(&error);
            return Err(error);
        }
        METRICS.api_calls_total.with(ApiOutcome::Unanswered).inc();
        Err(match last {
            // A refusal that answers nothing here must not be taken for one about a sandbox.
            Some(error @ ApiError::Refused { .. }) => ApiError::unavailable(error.to_string()),
            Some(error) => error,
            None => ApiError::unavailable("no API server is left to ask"),
        })
    }

    /// One error line in a while: a client sees a 503 only, and nothing else names the cause.
    fn report_credential(&self, error: &ApiError) {
        let mut reported = self.credential_reported.lock();
        if reported.is_none_or(|at| at.elapsed() >= WARN_EVERY) {
            *reported = Some(Instant::now());
            tracing::error!(error = %error, "the API servers refuse this ingress's service token; sandboxes away from their birth node cannot be found");
        }
    }
}

impl ControlPlane for ApiClient {
    fn endpoints(&self) -> usize {
        self.servers.load().endpoints.len()
    }

    async fn node_table(&self, passed: &[usize]) -> Result<TableAnswer, ApiError> {
        let path = InternalPath::new("/internal/v1/data-plane/nodes");
        let (table, endpoint) = self
            .get::<DataPlaneNodeTable>(path.as_str(), passed, None, false)
            .await?;
        Ok(TableAnswer { table, endpoint })
    }

    async fn owner(
        &self,
        sandbox: &SandboxId,
        not_here: &[NodeTag],
        request_id: Option<RequestId>,
    ) -> Result<DataPlaneOwner, ApiError> {
        let mut path = InternalPath::new("/internal/v1/data-plane/sandboxes")
            .segment(sandbox)
            .fixed("owner");
        for tag in not_here.iter().take(MAX_NOT_HERE) {
            path = path.query("not_here", tag);
        }
        let (owner, _) = self.get(path.as_str(), &[], request_id, true).await?;
        Ok(owner)
    }
}

#[cfg(test)]
#[path = "api.test.rs"]
mod tests;

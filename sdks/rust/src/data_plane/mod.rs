//! The data plane: a guest reached through owner ingress with a connect ticket.
//!
//! A sandbox's record names its owner's data-plane address (`data_plane`); a connect ticket
//! grants its agent stream and every guest port. Each stream is an HTTP/1.1 `GET` with
//! `Upgrade: agentrun-vsock` and the ticket as a bearer: `/v1/sandboxes/{id}/agent` reaches the
//! guest agent, `/v1/sandboxes/{id}/ports/{port}` a guest TCP port. A desktop guest's screen and
//! pointer are plain requests with the same ticket. A refusal answers the data-plane error body.

mod agent;
mod desktop;
mod port;
mod wire;

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentrun_api::models::{PortTicketRequest, Sandbox};
use agentrun_error::{BodyCode, DataPlaneCode, ErrorExt, PublicCode};
use agentrun_identity::{RequestId, SandboxId};
use bytes::Bytes;
use http::header::{AUTHORIZATION, CONNECTION, HOST, UPGRADE, USER_AGENT};
use http::{HeaderMap, HeaderValue, Method, Request, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::upgrade::Upgraded;
use hyper_util::rt::TokioIo;
use snafu::ResultExt;

pub use agent::{
    AgentConnection, ExecEvent, ExecEvents, ExecInput, ExecOutput, Execution, Session,
    SessionEvent, SessionEvents, SessionInputHandle, agent_key,
};
pub use agentrun_guest_wire::{AgentError, AgentErrorCode, GuestWireVersion, IdempotencyKey};
pub use desktop::{ACCESSIBILITY_TIMEOUT, Screen};
pub use port::PortStream;
pub use wire::{
    DownloadOptions, ExecAccepted, ExecRequest, ExecResult, FileKind, FileStat, HttpLivenessProbe,
    Liveness, LivenessProbe, OutputStream, RestartPolicy, RunAs, SessionCreated, SessionExit,
    SessionKind, SessionRequest, Supervision, TcpLivenessProbe, TransferCommit, TransferResult,
    UploadOptions,
};

use crate::client::{Client, REQUEST_ID_HEADER, answer_error, random};
use crate::endpoint::Endpoint;
use crate::error::{ConnectSnafu, Error, InvalidArgumentSnafu, ReadBodySnafu, Result};
use crate::retry::{Failure, Replay, Verdict, judge};

/// The protocol a data-plane stream upgrades to.
pub const UPGRADE_PROTOCOL: &str = "agentrun-vsock";

/// The header of [`PortOptions::idle`].
const STREAM_IDLE_HEADER: &str = "x-agentrun-stream-idle-secs";

/// The largest answer a data-plane request reads: a screen as PNG, whatever it shows.
const MAX_ANSWER_BYTES: usize = 16 << 20;

/// A ticket is renewed once less than this is left of it.
const RENEW_MARGIN: Duration = Duration::from_secs(30);

/// Which route renews a target's ticket: the one that issued it, so that a renewal never opens more
/// than the first ticket did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetTicket {
    Connect,
    Port { port: u16, ttl_secs: Option<u32> },
}

/// Where a sandbox's data plane is and the ticket that opens it.
#[derive(Clone)]
pub struct DataPlaneTarget {
    pub sandbox_id: SandboxId,
    /// The owner's data-plane address.
    pub endpoint: Endpoint,
    ticket: String,
    kind: TargetTicket,
    /// The ticket's end, in Unix milliseconds.
    pub expires_at_ms: u64,
}

impl fmt::Debug for DataPlaneTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataPlaneTarget")
            .field("sandbox_id", &self.sandbox_id)
            .field("endpoint", &self.endpoint)
            .field("ticket", &"<redacted>")
            .field("kind", &self.kind)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

impl DataPlaneTarget {
    /// A target from its parts.
    pub fn new(
        sandbox_id: SandboxId,
        endpoint: Endpoint,
        ticket: impl Into<String>,
        expires_at_ms: u64,
    ) -> Self {
        DataPlaneTarget {
            sandbox_id,
            endpoint,
            ticket: ticket.into(),
            kind: TargetTicket::Connect,
            expires_at_ms,
        }
    }

    /// The target a create's or a take's answer names: its data-plane address and its first
    /// connect ticket. `None` where the record carries either not.
    pub fn from_record(sandbox: &Sandbox) -> Result<Option<Self>> {
        let (Some(data_plane), Some(ticket), Some(expires_at_ms)) = (
            sandbox.data_plane.as_ref(),
            sandbox.connect_ticket.as_ref(),
            sandbox.ticket_expires_at,
        ) else {
            return Ok(None);
        };
        Ok(Some(DataPlaneTarget {
            sandbox_id: parse_sandbox_id(&sandbox.sandbox_id)?,
            endpoint: Endpoint::parse(&data_plane.endpoint)?,
            ticket: ticket.clone(),
            kind: TargetTicket::Connect,
            expires_at_ms,
        }))
    }

    /// The ticket.
    pub fn ticket(&self) -> &str {
        &self.ticket
    }

    fn fresh(&self) -> bool {
        let margin = u64::try_from(RENEW_MARGIN.as_millis()).unwrap_or(u64::MAX);
        self.expires_at_ms > now_ms().saturating_add(margin)
    }
}

pub(crate) fn parse_sandbox_id(text: &str) -> Result<SandboxId> {
    SandboxId::parse(text).map_err(|error| {
        InvalidArgumentSnafu {
            what: "sandbox ID",
            reason: error.to_string(),
        }
        .build()
    })
}

/// Whether a refusal means the address or the ticket should be fetched again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refresh {
    Nothing,
    Ticket,
    Owner,
}

fn refresh_for(error: &Error) -> Refresh {
    match error.code() {
        Some(BodyCode::DataPlane(DataPlaneCode::CapabilityExpired)) => Refresh::Ticket,
        Some(BodyCode::DataPlane(DataPlaneCode::OwnerUnavailable))
        | Some(BodyCode::Public(PublicCode::OwnerUnavailable)) => Refresh::Owner,
        _ => Refresh::Nothing,
    }
}

/// What a caller asks of a port stream beside its port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortOptions {
    /// How long the owner lets the stream live without a byte either way, 60 s to a day; the
    /// node's own bound where it is `None`. It is for a caller that knows by other means whether
    /// its peer is there.
    pub idle: Option<Duration>,
    /// The request's ID, which the owner's log names too.
    pub request_id: Option<RequestId>,
}

impl PortOptions {
    fn headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(idle) = self.idle {
            headers.insert(STREAM_IDLE_HEADER, HeaderValue::from(idle.as_secs()));
        }
        if let Some(id) = self.request_id
            && let Ok(id) = HeaderValue::try_from(id.to_string())
        {
            headers.insert(REQUEST_ID_HEADER, id);
        }
        headers
    }
}

/// A data-plane request, beside its target's address and ticket.
struct Call<'a> {
    method: Method,
    path: &'a str,
    headers: HeaderMap,
    body: Bytes,
    /// Whether it may be sent again once the owner may have it.
    replay: Replay,
    /// How long the owner may take for what is asked, beside the time of any request.
    takes: Duration,
}

/// The owner's answer to a request that it took.
enum Answer {
    /// It switched protocols.
    Stream(TokioIo<Upgraded>),
    /// A success, or a `304`.
    Whole {
        status: StatusCode,
        headers: HeaderMap,
        body: Bytes,
    },
}

impl Client {
    /// Resolves a sandbox's data plane: its owner's address from a fresh read of its record,
    /// and a renewed connect ticket.
    pub async fn data_plane(&self, id: &SandboxId) -> Result<DataPlaneTarget> {
        self.target(id, TargetTicket::Connect).await
    }

    /// Resolves one guest port: the owner's address, and a ticket that opens a raw stream to this
    /// port and nothing else, for `ttl_secs` (60 to 86,400; 28,800 where it is `None`).
    pub async fn data_plane_port(
        &self,
        id: &SandboxId,
        port: u16,
        ttl_secs: Option<u32>,
    ) -> Result<DataPlaneTarget> {
        self.target(id, TargetTicket::Port { port, ttl_secs }).await
    }

    async fn target(&self, id: &SandboxId, kind: TargetTicket) -> Result<DataPlaneTarget> {
        let sandbox = self.get_sandbox(id).await?;
        let mut target = DataPlaneTarget {
            sandbox_id: *id,
            endpoint: owner_endpoint(&sandbox)?,
            ticket: String::new(),
            kind,
            expires_at_ms: 0,
        };
        self.renew(&mut target).await?;
        Ok(target)
    }

    /// Takes a new ticket of the target's kind.
    async fn renew(&self, target: &mut DataPlaneTarget) -> Result<()> {
        (target.ticket, target.expires_at_ms) = match target.kind {
            TargetTicket::Connect => {
                let ticket = self.issue_connect_ticket(&target.sandbox_id).await?;
                (ticket.ticket, ticket.expires_at_ms)
            }
            TargetTicket::Port { port, ttl_secs } => {
                let request = PortTicketRequest {
                    ttl_secs: ttl_secs.map(Into::into),
                };
                let ticket = self
                    .issue_port_ticket(&target.sandbox_id, port, &request)
                    .await?;
                (ticket.ticket, ticket.expires_at_ms)
            }
        };
        Ok(())
    }

    /// Opens the agent stream of `target`'s sandbox and runs the handshake. A ticket about to
    /// expire is renewed first; a retryable refusal is retried after its wait, an expired
    /// ticket renewed, and an unreachable owner looked up again.
    pub async fn connect_agent(&self, target: &mut DataPlaneTarget) -> Result<AgentConnection> {
        let path = format!("/v1/sandboxes/{}/agent", target.sandbox_id);
        let io = self.upgrade(target, &path, &HeaderMap::new()).await?;
        AgentConnection::handshake(io).await
    }

    /// Opens a byte stream to guest TCP `port` of `target`'s sandbox.
    pub async fn connect_port(
        &self,
        target: &mut DataPlaneTarget,
        port: u16,
    ) -> Result<PortStream> {
        self.connect_port_with(target, port, &PortOptions::default())
            .await
    }

    /// [`connect_port`](Self::connect_port), with what `options` ask of the stream.
    pub async fn connect_port_with(
        &self,
        target: &mut DataPlaneTarget,
        port: u16,
        options: &PortOptions,
    ) -> Result<PortStream> {
        if port == 0 {
            return InvalidArgumentSnafu {
                what: "port",
                reason: "a guest port is 1 to 65535".to_string(),
            }
            .fail();
        }
        let path = format!("/v1/sandboxes/{}/ports/{port}", target.sandbox_id);
        let io = self.upgrade(target, &path, &options.headers()).await?;
        Ok(PortStream::new(io))
    }

    /// The agent stream of a sandbox, resolved from its ID.
    pub async fn agent(&self, id: &SandboxId) -> Result<AgentConnection> {
        let mut target = self.data_plane(id).await?;
        self.connect_agent(&mut target).await
    }

    async fn upgrade(
        &self,
        target: &mut DataPlaneTarget,
        path: &str,
        headers: &HeaderMap,
    ) -> Result<TokioIo<Upgraded>> {
        let mut headers = headers.clone();
        headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(UPGRADE, HeaderValue::from_static(UPGRADE_PROTOCOL));
        let call = Call {
            method: Method::GET,
            path,
            headers,
            body: Bytes::new(),
            replay: Replay::Safe,
            takes: Duration::ZERO,
        };
        match self.exchange(target, &call).await? {
            Answer::Stream(io) => Ok(io),
            Answer::Whole {
                status,
                headers,
                body,
            } => Err(answer_error(status.as_u16(), &headers, &body)),
        }
    }

    /// Sends `call`, again where that is safe: with a renewed ticket after the old one expired, and
    /// to the address that the record names after an owner went away.
    async fn exchange(&self, target: &mut DataPlaneTarget, call: &Call<'_>) -> Result<Answer> {
        let policy = self.inner.retry;
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            if !target.fresh() {
                self.renew(target).await?;
            }
            let error = match self.exchange_once(target, call).await {
                Ok(answer) => return Ok(answer),
                Err(error) => error,
            };
            let failure = match &error {
                Error::Api { status, body, .. } => Failure::Answer {
                    status: *status,
                    body: Some(body),
                    retry_after: error.retry_after(),
                },
                Error::UnexpectedAnswer { status, .. } => Failure::Answer {
                    status: *status,
                    body: None,
                    retry_after: None,
                },
                Error::Dial { .. } => Failure::Connect,
                Error::Connect { .. } | Error::Timeout { .. } | Error::ReadBody { .. } => {
                    Failure::Sent
                }
                _ => return Err(error),
            };
            let refresh = refresh_for(&error);
            let verdict = match (
                refresh,
                judge(&policy, call.replay, attempt, failure, random()),
            ) {
                // An expired ticket is not retryable as such, but a renewed one may pass.
                (Refresh::Ticket, _) if attempt < policy.max_attempts => {
                    Verdict::Retry(Duration::ZERO)
                }
                (_, verdict) => verdict,
            };
            let Verdict::Retry(wait) = verdict else {
                return Err(error);
            };
            match refresh {
                Refresh::Ticket => target.expires_at_ms = 0,
                Refresh::Owner => {
                    if let Ok(sandbox) = self.get_sandbox(&target.sandbox_id).await
                        && let Ok(endpoint) = owner_endpoint(&sandbox)
                    {
                        target.endpoint = endpoint;
                    }
                }
                Refresh::Nothing => {}
            }
            tokio::time::sleep(wait).await;
        }
    }

    async fn exchange_once(&self, target: &DataPlaneTarget, call: &Call<'_>) -> Result<Answer> {
        let uri = target.endpoint.uri(call.path, "")?;
        let authority = target.endpoint.authority().to_string();
        let timeout = self.inner.request_timeout + call.takes;
        let exchange = async {
            let io = self.inner.transport.dial(&uri).await?;
            let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
                .await
                .context(ConnectSnafu {
                    endpoint: authority.clone(),
                })?;
            tokio::spawn(async move {
                // The connection ends when the upgraded stream does; its error is the stream's.
                let _ = connection.with_upgrades().await;
            });
            let mut bearer =
                HeaderValue::from_str(&format!("Bearer {}", target.ticket)).map_err(|_| {
                    InvalidArgumentSnafu {
                        what: "ticket",
                        reason: "a ticket is visible ASCII text".to_string(),
                    }
                    .build()
                })?;
            bearer.set_sensitive(true);
            let mut request = Request::builder()
                .method(call.method.clone())
                .uri(call.path)
                .header(HOST, authority.as_str())
                .header(AUTHORIZATION, bearer)
                .header(USER_AGENT, self.inner.user_agent.clone())
                .body(Full::new(call.body.clone()))
                .map_err(|error| {
                    InvalidArgumentSnafu {
                        what: "request",
                        reason: error.to_string(),
                    }
                    .build()
                })?;
            request.headers_mut().extend(call.headers.clone());
            let mut response = sender.send_request(request).await.context(ConnectSnafu {
                endpoint: authority.clone(),
            })?;
            if response.status() == StatusCode::SWITCHING_PROTOCOLS {
                let upgraded = hyper::upgrade::on(&mut response)
                    .await
                    .context(ConnectSnafu {
                        endpoint: authority.clone(),
                    })?;
                return Ok(Answer::Stream(TokioIo::new(upgraded)));
            }
            let (parts, body) = response.into_parts();
            if parts.status.is_success() || parts.status == StatusCode::NOT_MODIFIED {
                let body = Limited::new(body, MAX_ANSWER_BYTES)
                    .collect()
                    .await
                    .context(ReadBodySnafu)?
                    .to_bytes();
                return Ok(Answer::Whole {
                    status: parts.status,
                    headers: parts.headers,
                    body,
                });
            }
            let bytes = Limited::new(body, 64 << 10)
                .collect()
                .await
                .map(|collected| collected.to_bytes())
                .unwrap_or_default();
            Err(answer_error(parts.status.as_u16(), &parts.headers, &bytes))
        };
        match tokio::time::timeout(timeout, exchange).await {
            Ok(outcome) => outcome,
            Err(_) => crate::error::TimeoutSnafu { timeout }.fail(),
        }
    }
}

/// The owner's data-plane address a record names.
fn owner_endpoint(sandbox: &Sandbox) -> Result<Endpoint> {
    match &sandbox.data_plane {
        Some(data_plane) => Endpoint::parse(&data_plane.endpoint),
        None => InvalidArgumentSnafu {
            what: "sandbox",
            reason: format!(
                "the record of {} names no data plane: it is archived or not served",
                sandbox.sandbox_id
            ),
        }
        .fail(),
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;

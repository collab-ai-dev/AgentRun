//! The node the bench measures: its public API through the SDK, and its metrics through a bare
//! HTTP/1.1 exchange with its control bearer.
//!
//! Routes: `POST /v1/sandboxes` (creates, boots and restores), `DELETE /v1/sandboxes/{id}`,
//! `POST /v1/sandboxes/{id}:snapshot`, `:pause` and `:resume`, the guest agent's exec,
//! `GET /v1/warm-profiles` and `PUT|GET|DELETE /v1/warm-profiles/{name}`, all under the tenant's
//! bearer; `GET /metrics` under the control bearer; and the remote process's `GET /metrics` on its
//! own listener, which asks no bearer.
//!
//! The client retries nothing, as the reference's: a refusal or a failed call is the run's first
//! error, never a number that hides its retries.

use std::net::{SocketAddr, ToSocketAddrs as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{ExecRequest, RunAs};
use agentrun_sdk::models::{CreateSandboxRequest, PauseRequest, ResumeRequest, WarmProfileRequest};
use agentrun_sdk::{Client, PageQuery, PauseOutcome, RetryPolicy, SandboxId, SnapshotOutcome};
use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::levels::error::{NodeSnafu, Result, TimeoutSnafu, UsageSnafu};
use crate::levels::metrics::{self, Scrape};
use crate::levels::report::CreateCounts;

/// The longest answer the bench reads from a metrics route.
const MAX_ANSWER: usize = 64 << 20;
/// The warm profiles a page of the list holds.
const PROFILE_PAGE: u32 = 100;
/// How long the build of a startup snapshot may take: a boot, its readiness, a settle, a capture.
const BUILD_BOUND: Duration = Duration::from_secs(900);
/// The pages of warm profiles the bench reads before it gives up.
const PROFILE_PAGES: usize = 100;

/// What a create answered.
#[derive(Clone, Debug)]
pub struct Created {
    pub id: SandboxId,
    /// From just before the request to its decoded answer.
    pub span: Duration,
    /// `warm`, `snapshot` or `template`.
    pub served_from: String,
}

/// Counts creates by how they ended. The clones of a [`Node`] share one.
#[derive(Debug, Default)]
struct Tally {
    answered: AtomicU64,
    refused: AtomicU64,
    failed: AtomicU64,
}

/// Whether an answer of `status` refuses a create, so that nothing broke: the request, the
/// tenant's limits or the room there is did not allow it.
pub fn refuses(status: Option<u16>) -> bool {
    status.is_some_and(|status| (400..500).contains(&status) || status == 503)
}

/// The node under measurement.
#[derive(Clone, Debug)]
pub struct Node {
    tally: Arc<Tally>,
    client: Client,
    control: Option<(SocketAddr, String)>,
    remote: Option<SocketAddr>,
    create_timeout: Duration,
}

/// The address of an `http://host:port` endpoint.
pub fn http_address(endpoint: &str) -> Result<SocketAddr> {
    let rest = endpoint.strip_prefix("http://").ok_or_else(|| {
        UsageSnafu {
            message: format!(
                "{endpoint}: the metrics route is read over http; front a TLS listener with a loopback one"
            ),
        }
        .build()
    })?;
    let authority = rest.split('/').next().unwrap_or(rest);
    authority
        .to_socket_addrs()
        .ok()
        .and_then(|mut addresses| addresses.next())
        .ok_or_else(|| {
            UsageSnafu {
                message: format!("{endpoint}: no address"),
            }
            .build()
        })
}

impl Node {
    /// The node at `endpoint` under the tenant's bearer; its metrics under `control_token`.
    pub fn new(
        endpoint: &str,
        token: &str,
        control_token: Option<String>,
        remote_metrics: Option<&str>,
        create_timeout: Duration,
    ) -> Result<Node> {
        let client = Client::builder(endpoint)
            .token(token)
            .retry_policy(RetryPolicy::NONE)
            .request_timeout(create_timeout)
            .build()
            .map_err(|error| {
                UsageSnafu {
                    message: format!("{endpoint}: {error}"),
                }
                .build()
            })?;
        let control = match control_token {
            Some(token) => Some((http_address(endpoint)?, token)),
            None => None,
        };
        let remote = remote_metrics.map(http_address).transpose()?;
        Ok(Node {
            tally: Arc::default(),
            client,
            control,
            remote,
            create_timeout,
        })
    }

    /// The SDK client, under the tenant's bearer.
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// The same node, whose creates are counted apart from this one's.
    pub fn counted_apart(&self) -> Node {
        Node {
            tally: Arc::default(),
            ..self.clone()
        }
    }

    /// What the creates so far came to.
    pub fn creates(&self) -> CreateCounts {
        CreateCounts {
            answered: self.tally.answered.load(Ordering::Relaxed),
            refused: self.tally.refused.load(Ordering::Relaxed),
            failed: self.tally.failed.load(Ordering::Relaxed),
        }
    }

    /// Whether the run reads the node's metrics: it names the control bearer.
    pub fn reads_metrics(&self) -> bool {
        self.control.is_some()
    }

    /// Creates by `request`; the span is the request's alone.
    pub async fn create(&self, request: &CreateSandboxRequest) -> Result<Created> {
        let start = Instant::now();
        let answer =
            tokio::time::timeout(self.create_timeout, self.client.create_sandbox(request)).await;
        let span = start.elapsed();
        let end = match &answer {
            Ok(Ok(_)) => &self.tally.answered,
            Ok(Err(error)) if refuses(error.status()) => &self.tally.refused,
            Ok(Err(_)) | Err(_) => &self.tally.failed,
        };
        end.fetch_add(1, Ordering::Relaxed);
        let answer = answer
            .map_err(|_| {
                TimeoutSnafu {
                    what: "a create",
                    secs: self.create_timeout.as_secs(),
                }
                .build()
            })?
            .map_err(|error| node_error("a create", &error))?;
        let id = SandboxId::parse(&answer.sandbox_id).map_err(|error| {
            NodeSnafu {
                what: "a create's answer",
                reason: error.to_string(),
            }
            .build()
        })?;
        let served_from = serde_json::to_value(answer.served_from)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        Ok(Created {
            id,
            span,
            served_from,
        })
    }

    /// Deletes `id`; a sandbox already gone is no error.
    pub async fn delete(&self, id: &SandboxId) -> Result<()> {
        match self.client.delete_sandbox(id).await {
            Ok(_) => Ok(()),
            Err(error) if error.status() == Some(404) || error.status() == Some(410) => Ok(()),
            Err(error) => Err(node_error("a delete", &error)),
        }
    }

    /// Pauses `id` with its memory; answers the pause's span. A pause that archives the guest
    /// fails the run: its resume would read a store and not this node.
    pub async fn pause(&self, id: &SandboxId) -> Result<Duration> {
        let start = Instant::now();
        let paused = self
            .client
            .pause_sandbox(id, &PauseRequest::default())
            .await
            .map_err(|error| node_error("a pause", &error))?;
        let span = start.elapsed();
        match paused {
            PauseOutcome::Paused(_) => Ok(span),
            PauseOutcome::Archiving(_) => NodeSnafu {
                what: "a pause",
                reason: "the node archives it, and the level times a pause that stays on its node",
            }
            .fail(),
        }
    }

    /// Resumes `id`; answers the resume's span.
    pub async fn resume(&self, id: &SandboxId) -> Result<Duration> {
        let start = Instant::now();
        self.client
            .resume_sandbox(id, &ResumeRequest::default())
            .await
            .map_err(|error| node_error("a resume", &error))?;
        Ok(start.elapsed())
    }

    /// Takes a snapshot of `id`; answers its artifact.
    pub async fn snapshot(&self, id: &SandboxId) -> Result<String> {
        let request = serde_json::from_value(serde_json::json!({})).map_err(|error| {
            NodeSnafu {
                what: "a snapshot request",
                reason: error.to_string(),
            }
            .build()
        })?;
        match self
            .client
            .snapshot_sandbox(id, &request)
            .await
            .map_err(|error| node_error("a snapshot", &error))?
        {
            SnapshotOutcome::Sealed(snapshot) => Ok(snapshot.artifact_id),
            SnapshotOutcome::Accepted(operation) => {
                let done = self
                    .client
                    .wait_operation(
                        &operation.operation_id,
                        Duration::from_millis(200),
                        self.create_timeout,
                    )
                    .await
                    .map_err(|error| node_error("a snapshot's operation", &error))?;
                serde_json::to_value(&done)
                    .ok()
                    .and_then(|value| value["result"]["artifact_id"].as_str().map(str::to_owned))
                    .ok_or_else(|| {
                        NodeSnafu {
                            what: "a snapshot",
                            reason: "its operation names no artifact",
                        }
                        .build()
                    })
            }
        }
    }

    /// Runs `argv` in `id`, as `user` where named; answers the exec's span. A command that
    /// exits non-zero fails the run.
    pub async fn exec(
        &self,
        id: &SandboxId,
        argv: &[String],
        user: Option<&str>,
    ) -> Result<Duration> {
        self.run(id, &exec_request(argv, user)).await
    }

    /// Runs a command in `id` as `request` says; answers its span as [`Node::exec`] does.
    pub async fn run(&self, id: &SandboxId, request: &ExecRequest) -> Result<Duration> {
        let agent = self
            .client
            .agent(id)
            .await
            .map_err(|error| node_error("the guest agent", &error))?;
        let start = Instant::now();
        let output = agent
            .run(request)
            .await
            .map_err(|error| node_error("an exec", &error))?;
        let span = start.elapsed();
        if output.exit_code != 0 {
            return NodeSnafu {
                what: "an exec",
                reason: format!("{:?} exited {}", request.argv, output.exit_code),
            }
            .fail();
        }
        Ok(span)
    }

    /// Sets warm profile `name`.
    pub async fn set_warm_profile(&self, name: &str, profile: &WarmProfileRequest) -> Result<()> {
        self.client
            .set_warm_profile(name, profile)
            .await
            .map(drop)
            .map_err(|error| node_error("the warm profile", &error))
    }

    /// The ready stock of warm profile `name`: 0 while it holds none or is not set.
    pub async fn warm_ready(&self, name: &str) -> u64 {
        match self.client.get_warm_profile(name).await {
            Ok(profile) => profile.ready,
            Err(_) => 0,
        }
    }

    /// Every warm profile of the tenant, by name, with the stock it holds or builds: running and
    /// frozen, ready and being made.
    pub async fn warm_stock(&self) -> Result<Vec<(String, u64)>> {
        let mut stock = Vec::new();
        let mut page = PageQuery::limit(PROFILE_PAGE);
        for _ in 0..PROFILE_PAGES {
            let list = self
                .client
                .list_warm_profiles(&page)
                .await
                .map_err(|error| node_error("the warm profiles", &error))?;
            stock.extend(list.profiles.into_iter().map(|profile| {
                (
                    profile.profile_id,
                    profile
                        .ready
                        .saturating_add(profile.creating)
                        .saturating_add(profile.frozen_ready)
                        .saturating_add(profile.frozen_creating),
                )
            }));
            match list.next_cursor {
                Some(cursor) => page.cursor = Some(cursor),
                None => return Ok(stock),
            }
        }
        NodeSnafu {
            what: "the warm profiles",
            reason: format!("more than {PROFILE_PAGES} pages"),
        }
        .fail()
    }

    /// Removes warm profile `name`; one not set is no error.
    pub async fn delete_warm_profile(&self, name: &str) {
        let _ = self.client.delete_warm_profile(name).await;
    }

    /// A scrape of the control process's metrics, with the remote process's merged in; empty
    /// where the run names no control bearer.
    pub async fn metrics(&self) -> Result<Scrape> {
        let Some((address, token)) = &self.control else {
            return Ok(Scrape::new());
        };
        let control = metrics::parse(&get_text(*address, "/metrics", Some(token)).await?);
        Ok(match self.remote {
            Some(remote) => metrics::merge(
                control,
                metrics::parse(&get_text(remote, "/metrics", None).await?),
            ),
            None => control,
        })
    }
}

/// The node's error, as the run reports it.
fn node_error(what: &str, error: &agentrun_sdk::Error) -> crate::levels::error::LevelsError {
    NodeSnafu {
        what,
        reason: error.to_string(),
    }
    .build()
}

/// `GET path` at `address`; answers the body of a 200 as text.
pub async fn get_text(address: SocketAddr, path: &str, token: Option<&str>) -> Result<String> {
    ask("GET", address, path, token, None, Duration::from_secs(30)).await
}

/// Has the node at `endpoint` build `template`'s startup snapshot at one size, or take the one it
/// has: an admin's request.
pub async fn build_startup(
    endpoint: &str,
    admin: &str,
    template: &str,
    vcpus: u32,
    mem_mib: u64,
) -> Result<()> {
    let body = serde_json::json!({"vcpus": vcpus, "mem_mib": mem_mib}).to_string();
    let path = format!("/v1/templates/{template}/startup");
    let address = http_address(endpoint)?;
    ask(
        "POST",
        address,
        &path,
        Some(admin),
        Some(&body),
        BUILD_BOUND,
    )
    .await
    .map(drop)
}

/// One request of its own connection; answers the body of a 200 as text.
async fn ask(
    method: &str,
    address: SocketAddr,
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
    bound: Duration,
) -> Result<String> {
    let what = format!("{method} {path} at {address}");
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(body) = body {
        request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    request.push_str("\r\n");
    request.push_str(body.unwrap_or_default());
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(address).await?;
        stream.write_all(request.as_bytes()).await?;
        let mut bytes = Vec::new();
        (&mut stream)
            .take(MAX_ANSWER as u64)
            .read_to_end(&mut bytes)
            .await?;
        Ok::<_, std::io::Error>(bytes)
    };
    let bytes = tokio::time::timeout(bound, exchange)
        .await
        .map_err(|_| {
            TimeoutSnafu {
                what: what.clone(),
                secs: bound.as_secs(),
            }
            .build()
        })?
        .map_err(|error| error.to_string())
        .map_err(|reason| {
            NodeSnafu {
                what: what.clone(),
                reason,
            }
            .build()
        })?;
    let (status, body) = decode_answer(&bytes).map_err(|reason| {
        NodeSnafu {
            what: what.clone(),
            reason,
        }
        .build()
    })?;
    if status != 200 {
        return NodeSnafu {
            what,
            reason: format!("answered {status}: {}", String::from_utf8_lossy(&body)),
        }
        .fail();
    }
    String::from_utf8(body)
        .map_err(|error| error.to_string())
        .map_err(|reason| NodeSnafu { what, reason }.build())
}

/// An HTTP/1.1 answer read to its end: its status and its body, a chunked one decoded.
pub fn decode_answer(bytes: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or("the answer has no end of headers")?;
    let head = std::str::from_utf8(&bytes[..end]).map_err(|_| "the headers are not text")?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("the answer has no status")?;
    let chunked = lines.any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case("transfer-encoding")
                && value.trim().eq_ignore_ascii_case("chunked")
        })
    });
    let body = &bytes[end + 4..];
    if !chunked {
        return Ok((status, body.to_vec()));
    }
    let mut decoded = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or("a chunk has no size line")?;
        let size_text =
            std::str::from_utf8(&rest[..line_end]).map_err(|_| "a chunk size is not text")?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| format!("a chunk size `{size_text}` is not hex"))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok((status, decoded));
        }
        let chunk = rest.get(..size).ok_or("a chunk is cut short")?;
        decoded.extend_from_slice(chunk);
        rest = rest.get(size + 2..).ok_or("a chunk has no end")?;
    }
}

/// The request to run `argv`, as `user` where named.
pub fn exec_request(argv: &[String], user: Option<&str>) -> ExecRequest {
    let mut request = ExecRequest::new(argv.iter().map(String::as_str));
    request.run_as = user.map(|name| RunAs::User {
        name: name.to_owned(),
    });
    request
}

/// A create request of the level's source: the guest's shape, the native network where asked, no
/// warm stock unless `warm` is `prefer`, and the further members the run names.
pub fn create_request(
    source: Value,
    warm: &str,
    network: bool,
    members: serde_json::Map<String, Value>,
) -> Result<CreateSandboxRequest> {
    let mut request = serde_json::json!({"source": source, "delivery": {"warm": warm}});
    if network {
        request["network"] = native_network();
    }
    for (name, value) in members {
        request[name] = value;
    }
    serde_json::from_value(request.clone()).map_err(|error| {
        UsageSnafu {
            message: format!("the create request {request}: {error}"),
        }
        .build()
    })
}

/// The node's native network with no restriction, as the reference names on every create.
pub fn native_network() -> Value {
    serde_json::json!({
        "egress_mode": "native",
        "adapter_profile_version": 1,
        "inspection": "http_tls_sni",
        "policy": {"restrictions": []}
    })
}

/// `request` as the run's JSON, for the report.
pub fn request_json(request: &CreateSandboxRequest) -> Value {
    serde_json::to_value(request).unwrap_or(Value::Null)
}

#[cfg(test)]
#[path = "node.test.rs"]
mod tests;

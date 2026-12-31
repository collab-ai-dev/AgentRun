//! The node-to-cell calls of a managed node: a client of the API servers at
//! `node.control_plane_url` with the node's `nodeIdentity` token (mutual TLS where the URL is
//! https, cleartext otherwise), and over it:
//!
//! - the engine's [`ArchiveAuthority`] (`archives:commit`, `archives:abandon`, `archives:fail`);
//!   its calls for disk versions are in [`crate::version_calls`];
//! - the control-plane link ([`start_link`]): the registration loop, which registers until the
//!   cell accepts and adopts what the answer carries, and registers again only when a call is
//!   answered `node_registration_required` (a transport failure never drops a registered node
//!   back); and the network policy maintenance loop over the node's policy catalog.
//!
//! Each attempt of an archive is named by an [`ArchiveAttemptId`] minted once and kept under
//! `<system_dir>/archive-attempts/`, so a call sent again after a lost answer or a restart names
//! the same attempt; a decided answer forgets it. A transport error or an answer that does not
//! decode is never an answer: the engine sends the call again.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::{ArchiveAttemptId, ArtifactId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::policies::{self, PolicyCatalog};
use agentrun_node::subsystems::{
    ArchiveAnswer, ArchiveAttempt, ArchiveAuthority, FailedCommit, ReplicaAnswer, ReplicaRound,
};
use agentrun_node::{DrainProgress, Engine, PolicyReadSource};
use agentrun_node_api::cell::{
    NodeAddresses, abandon_answer, archive_abandon, archive_fail, commit_answer, ended_run,
    replica_answer,
};
use agentrun_node_api::{
    NodeApi, NodeApiSettings, PeerKey, PolicyMiss, PolicyRead, TemplateHoldings, WeakNodeApi,
};
use agentrun_node_channel::records::discovery::{POLICY_RECORD, Policy};
use agentrun_node_config::{GuestProfile, NodeConfiguration, Origin, Transport as Listened};
use agentrun_tls::{ConnectorSettings, HopIdentity, IdentityFiles, PooledConnector};
use ahash::AHashSet;
use bytes::Bytes;
use http::{Method, Request, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::error::{DaemonError, Result};

/// The most bytes of an answer a node-to-cell call reads.
pub const MAX_ANSWER_BYTES: usize = 4 << 20;

/// The most bytes of a policy catalog sync's answer.
pub const MAX_POLICY_SYNC_BYTES: usize = 18 << 20;

/// The directory of the archive attempts' names under the system directory.
pub const ATTEMPTS_DIR: &str = "archive-attempts";

#[derive(Debug, Clone)]
enum Transport {
    Tls(Box<PooledConnector<Full<Bytes>>>),
    Cleartext(Box<Client<HttpConnector, Full<Bytes>>>),
}

/// A client of the cell's API servers. A client that carries the node's [`Registration`] drops
/// it back to registering on every answer `node_registration_required`, whichever call met it:
/// the archive calls and the link share one client.
#[derive(Clone)]
pub struct CellClient {
    base: String,
    token: String,
    transport: Transport,
    timeout: Duration,
    registration: Option<Arc<Registration>>,
}

impl std::fmt::Debug for CellClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CellClient")
            .field("base", &self.base)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// A call that got no answer the node can act on: the engine sends it again.
fn unanswered(reason: impl Into<String>) -> BoxError {
    BoxError::new(DaemonError::refused(format!(
        "the cell did not answer: {}",
        reason.into()
    )))
}

impl CellClient {
    /// A client of the API servers at `base` (`http://` or `https://`), with the node's
    /// `token`; an https URL dials with `identity`. Each call is bounded by `timeout`.
    pub fn new(
        base: &str,
        token: String,
        identity: Option<HopIdentity>,
        timeout: Duration,
    ) -> Result<CellClient> {
        let base = base.trim_end_matches('/').to_owned();
        let transport = if base.starts_with("https://") {
            let identity = identity.ok_or_else(|| {
                DaemonError::refused("an https control_plane_url needs the node's [tls] identity")
            })?;
            Transport::Tls(Box::new(PooledConnector::new(
                identity,
                ConnectorSettings::default(),
            )))
        } else if base.starts_with("http://") {
            Transport::Cleartext(Box::new(Client::builder(TokioExecutor::new()).build_http()))
        } else {
            return Err(DaemonError::refused(
                "node.control_plane_url is an http or https URL",
            ));
        };
        Ok(CellClient {
            base,
            token,
            transport,
            timeout,
            registration: None,
        })
    }

    /// The client that reports a `node_registration_required` answer to `registration`.
    pub fn with_registration(mut self, registration: Arc<Registration>) -> Self {
        self.registration = Some(registration);
        self
    }

    /// The registration the client reports to, where it carries one.
    pub fn registration(&self) -> Option<&Arc<Registration>> {
        self.registration.as_ref()
    }

    /// POSTs `body` as JSON to `path`; answers the status and the body, at most
    /// [`MAX_ANSWER_BYTES`].
    pub async fn post<T: serde::Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> std::result::Result<(StatusCode, Bytes), BoxError> {
        self.post_bounded(path, body, MAX_ANSWER_BYTES).await
    }

    /// [`CellClient::post`], bounded by `timeout` instead of the client's own.
    pub async fn post_within<T: serde::Serialize>(
        &self,
        path: &str,
        body: &T,
        timeout: Duration,
    ) -> std::result::Result<(StatusCode, Bytes), BoxError> {
        let bytes = serde_json::to_vec(body).map_err(|error| unanswered(error.to_string()))?;
        let json = Some(Bytes::from(bytes));
        self.send_within(Method::POST, path, json, MAX_ANSWER_BYTES, timeout)
            .await
    }

    /// GETs `path`; answers the body of a success, at most [`MAX_ANSWER_BYTES`], and refuses
    /// any other status.
    pub async fn get(&self, path: &str) -> std::result::Result<Bytes, BoxError> {
        let (status, body) = self.send(Method::GET, path, None, MAX_ANSWER_BYTES).await?;
        if !status.is_success() {
            return Err(BoxError::new(DaemonError::refused(format!(
                "the cell answered {status}: {}",
                String::from_utf8_lossy(&body)
            ))));
        }
        Ok(body)
    }

    /// POSTs `body` as JSON to `path`; answers the status and the body, at most `limit` bytes.
    pub async fn post_bounded<T: serde::Serialize>(
        &self,
        path: &str,
        body: &T,
        limit: usize,
    ) -> std::result::Result<(StatusCode, Bytes), BoxError> {
        let bytes = serde_json::to_vec(body).map_err(|error| unanswered(error.to_string()))?;
        self.send(Method::POST, path, Some(Bytes::from(bytes)), limit)
            .await
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        json: Option<Bytes>,
        limit: usize,
    ) -> std::result::Result<(StatusCode, Bytes), BoxError> {
        self.send_within(method, path, json, limit, self.timeout)
            .await
    }

    async fn send_within(
        &self,
        method: Method,
        path: &str,
        json: Option<Bytes>,
        limit: usize,
        timeout: Duration,
    ) -> std::result::Result<(StatusCode, Bytes), BoxError> {
        let uri: Uri = format!("{}{path}", self.base)
            .parse()
            .map_err(|error: http::uri::InvalidUri| unanswered(error.to_string()))?;
        let mut builder = Request::builder().method(method).uri(uri).header(
            http::header::AUTHORIZATION,
            format!("Bearer {}", self.token),
        );
        if json.is_some() {
            builder = builder.header(http::header::CONTENT_TYPE, "application/json");
        }
        let request = builder
            .body(Full::new(json.unwrap_or_default()))
            .map_err(|error| unanswered(error.to_string()))?;
        let exchange = async {
            let response = match &self.transport {
                Transport::Tls(pool) => pool.request(request).await,
                Transport::Cleartext(client) => client.request(request).await,
            }
            .map_err(|error| unanswered(error.to_string()))?;
            let status = response.status();
            let limited = http_body_util::Limited::new(response.into_body(), limit);
            let body = limited
                .collect()
                .await
                .map_err(|error| unanswered(error.to_string()))?
                .to_bytes();
            Ok((status, body))
        };
        let (status, body) = tokio::time::timeout(timeout, exchange)
            .await
            .map_err(|_| unanswered(format!("no answer within {timeout:?}")))??;
        if let Some(registration) = &self.registration
            && registration_required(status, &body)
        {
            tracing::warn!(path, "the cell requires the node to register again");
            registration.require();
        }
        Ok((status, body))
    }
}

impl agentrun_remote::copies::CellCalls for CellClient {
    fn post<'a>(
        &'a self,
        path: &'a str,
        body: &'a serde_json::Value,
    ) -> std::pin::Pin<
        Box<dyn Future<Output = std::result::Result<(u16, Bytes), BoxError>> + Send + 'a>,
    > {
        Box::pin(async move {
            let (status, answer) = CellClient::post(self, path, body).await?;
            Ok((status.as_u16(), answer))
        })
    }
}

/// The names of archive attempts, kept on disk: one file per (sandbox, checkpoint, attempt).
#[derive(Debug, Clone)]
pub struct AttemptNames {
    dir: PathBuf,
}

impl AttemptNames {
    /// The names kept under `system_dir`.
    pub fn under(system_dir: &Path) -> Self {
        AttemptNames {
            dir: system_dir.join(ATTEMPTS_DIR),
        }
    }

    fn path(&self, attempt: &ArchiveAttempt) -> PathBuf {
        self.dir.join(format!(
            "{}.{}.{}",
            attempt.sandbox, attempt.artifact, attempt.attempt
        ))
    }

    /// The attempt's name: the one kept, else one minted and kept.
    pub fn name(&self, attempt: &ArchiveAttempt) -> std::result::Result<Uuid, BoxError> {
        let path = self.path(attempt);
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(id) = Uuid::parse(text.trim())
        {
            return Ok(id);
        }
        std::fs::create_dir_all(&self.dir).map_err(|error| unanswered(error.to_string()))?;
        let id = ArchiveAttemptId::new_v7().uuid();
        let staged = path.with_extension("tmp");
        std::fs::write(&staged, id.to_string())
            .and_then(|()| std::fs::rename(&staged, &path))
            .map_err(|error| unanswered(error.to_string()))?;
        Ok(id)
    }

    /// The attempt is decided: its name is forgotten.
    pub fn forget(&self, attempt: &ArchiveAttempt) {
        let _ = std::fs::remove_file(self.path(attempt));
    }
}

/// The engine's archive calls to the cell, over `client`, with bodies the node's interfaces
/// build once they exist. The engine holds the archives and the interfaces hold the engine, so
/// the archives hold the interfaces weakly: a stopped node's engine and interfaces are freed.
pub struct CellArchives<B: agentrun_vmm_driver::Driver + 'static> {
    client: CellClient,
    names: AttemptNames,
    api: Arc<OnceLock<WeakNodeApi<B>>>,
    runtime: Handle,
}

impl<B: agentrun_vmm_driver::Driver + 'static> std::fmt::Debug for CellArchives<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CellArchives")
            .field("client", &self.client)
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}

impl<B: agentrun_vmm_driver::Driver + 'static> CellArchives<B> {
    /// The archives of a node whose interfaces `api` will hold, calling the cell through
    /// `client` on `runtime`.
    pub fn new(
        client: CellClient,
        names: AttemptNames,
        api: Arc<OnceLock<WeakNodeApi<B>>>,
        runtime: Handle,
    ) -> Self {
        CellArchives {
            client,
            names,
            api,
            runtime,
        }
    }

    /// The node's interfaces: none before they are built or after the process let them go.
    fn interfaces(&self) -> std::result::Result<NodeApi<B>, BoxError> {
        let api = self
            .api
            .get()
            .ok_or_else(|| unanswered("the node's interfaces are not built yet"))?;
        api.upgrade()
            .ok_or_else(|| unanswered("the node's interfaces are gone"))
    }

    fn call<T: serde::Serialize, A: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &T,
    ) -> std::result::Result<A, BoxError> {
        self.answer(path, self.runtime.block_on(self.client.post(path, body))?)
    }

    fn answer<A: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        (status, bytes): (StatusCode, Bytes),
    ) -> std::result::Result<A, BoxError> {
        if !status.is_success() {
            return Err(unanswered(format!(
                "{path} answered {status}: {}",
                String::from_utf8_lossy(&bytes)
            )));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| unanswered(format!("{path} answered an undecodable body: {error}")))
    }
}

/// Whether an answer to a commit leaves its attempt open: the attempt's name goes into the
/// abandon, or into the next commit.
fn undecided(answer: &ArchiveAnswer) -> bool {
    matches!(
        answer,
        ArchiveAnswer::Expired | ArchiveAnswer::Refused | ArchiveAnswer::StaleCopies(_)
    )
}

/// The least time a handoff's commit is given for its answer.
const LEAST_COMMIT: Duration = Duration::from_secs(1);

/// The time until `at_ms`, Unix milliseconds: none once it passed.
fn until(at_ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(at_ms.saturating_sub(now_ms())).unwrap_or(0))
}

impl<B: agentrun_vmm_driver::Driver + 'static> ArchiveAuthority for CellArchives<B> {
    fn available(&self) -> bool {
        true
    }

    /// A handoff goes to its target over the peer transport only where the cell holds the peer
    /// endpoint the node states now: a target the cell names no endpoint to could import
    /// nothing, and the closure would reach no origin either.
    fn handoffs_to_peers(&self) -> bool {
        let Some(peer) = self
            .api
            .get()
            .and_then(WeakNodeApi::upgrade)
            .and_then(|api| api.peer_endpoint())
        else {
            return false;
        };
        self.client
            .registration()
            .is_some_and(|registration| registration.states_peer(&peer))
    }

    fn commit(&self, attempt: &ArchiveAttempt) -> std::result::Result<ArchiveAnswer, BoxError> {
        let api = self.interfaces()?;
        let id = self.names.name(attempt)?;
        let request = api.archive_commit(attempt, id).map_err(BoxError::new)?;
        let answer: internal::ArchiveCommitAnswer =
            self.call("/internal/v1/archives:commit", &request)?;
        let decided = commit_answer(&answer)
            .ok_or_else(|| unanswered("the cell refused the commit for now"))?;
        if !undecided(&decided) {
            self.names.forget(attempt);
        }
        Ok(decided)
    }

    fn abandon(&self, attempt: &ArchiveAttempt) -> std::result::Result<ArchiveAnswer, BoxError> {
        let id = self.names.name(attempt)?;
        let answer: internal::ArchiveAbandonAnswer = self.call(
            "/internal/v1/archives:abandon",
            &archive_abandon(attempt, id),
        )?;
        self.names.forget(attempt);
        Ok(abandon_answer(&answer))
    }

    fn handoff(&self, attempt: &ArchiveAttempt) -> std::result::Result<ArchiveAnswer, BoxError> {
        let api = self.interfaces()?;
        let id = self.names.name(attempt)?;
        let request = api.handoff_commit(attempt, id).map_err(BoxError::new)?;
        // The target imports the closure within the call: it may last as long as the attempt,
        // where the client's own bound would cut a large import off and send it again.
        let path = "/internal/v1/archives:handoff";
        let within = until(attempt.commit_not_after_ms).max(LEAST_COMMIT);
        let answered = (self.runtime).block_on(self.client.post_within(path, &request, within))?;
        let answer: internal::ArchiveCommitAnswer = self.answer(path, answered)?;
        // A refusal of a handoff is the target's refusal to hold: the node settles it by an
        // abandon under the same attempt.
        let decided = commit_answer(&answer).unwrap_or(ArchiveAnswer::Refused);
        if !undecided(&decided) {
            self.names.forget(attempt);
        }
        Ok(decided)
    }

    fn handoff_round(
        &self,
        round: &agentrun_node::subsystems::HandoffRound,
    ) -> std::result::Result<agentrun_node::subsystems::RoundFetched, BoxError> {
        let request = internal::HandoffRoundRequest {
            migration_id: round.migration,
            sandbox_id: round.sandbox.to_string(),
            artifact_id: round.artifact.to_string(),
            round: round.round,
            memory_chain: round.memory_chain.to_string(),
            deadline_at: u64::try_from(round.deadline_ms).unwrap_or(0),
            rootfs_chain: round.rootfs_chain.map(|chain| chain.to_string()),
            rootfs_base: round.rootfs_base.map(|base| internal::RootfsChainBase {
                layers: base.layers,
                image: base.image.to_string(),
                image_size: base.size,
            }),
            rootfs_drive: round.rootfs_drive,
        };
        // The target fetches the round within the call: it lasts as long as the round may, where
        // the client's own bound would cut off the first and largest one.
        let path = "/internal/v1/archives:handoff-round";
        let within = until(round.deadline_ms);
        let answered = (self.runtime).block_on(self.client.post_within(path, &request, within))?;
        let answer: internal::NodeArtifactPrefetchResult = self.answer(path, answered)?;
        Ok(agentrun_node::subsystems::RoundFetched {
            objects: answer.objects,
            bytes: answer.bytes,
            fetched_bytes: answer.fetched_bytes,
        })
    }

    fn replica_commit(&self, round: &ReplicaRound) -> std::result::Result<ReplicaAnswer, BoxError> {
        let api = self.interfaces()?;
        let request = api.replica_commit(round).map_err(BoxError::new)?;
        let answer: internal::ReplicaCommitAnswer =
            self.call("/internal/v1/replicas:commit", &request)?;
        Ok(replica_answer(&answer))
    }

    fn copy_needed(
        &self,
        sandbox: SandboxId,
        artifact: ArtifactId,
    ) -> std::result::Result<bool, BoxError> {
        let query = internal::KeptCopyQuery {
            sandbox_id: sandbox.to_string(),
            artifact_id: artifact.to_string(),
        };
        let answer: internal::KeptCopyAnswer =
            self.call("/internal/v1/kept-copies:check", &query)?;
        Ok(answer.needed)
    }

    fn run_ended(
        &self,
        run: &agentrun_node::subsystems::EndedRun,
    ) -> std::result::Result<bool, BoxError> {
        let answer: internal::EndedRunAnswer =
            self.call("/internal/v1/runs:ended", &ended_run(run))?;
        Ok(answer.outcome == internal::EndedRunOutcome::Settled)
    }

    fn replica_release(
        &self,
        sandbox: agentrun_identity::SandboxId,
        tenancy: u64,
    ) -> std::result::Result<bool, BoxError> {
        let answer: internal::ReplicaReleaseAnswer = self.call(
            "/internal/v1/replicas:release",
            &internal::ReplicaReleaseRequest {
                sandbox_id: sandbox.to_string(),
                tenancy: tenancy.to_string(),
            },
        )?;
        Ok(answer.outcome == internal::ReplicaReleaseOutcome::Released)
    }

    fn fail(&self, failed: &FailedCommit) -> std::result::Result<bool, BoxError> {
        let path = "/internal/v1/archives:fail";
        let request = archive_fail(failed);
        let (status, bytes) = self.runtime.block_on(self.client.post(path, &request))?;
        if status.is_success() {
            return Ok(true);
        }
        let answer = String::from_utf8_lossy(&bytes);
        if status.is_server_error() || registration_required(status, &bytes) {
            return Err(unanswered(format!("{path} answered {status}: {answer}")));
        }
        tracing::info!(operation = %failed.operation, %status, %answer, "the cell refused the report of a failed commit");
        // Nothing waits there for a word that is unknown, malformed or too late. Any other
        // refusal may pass: a node that started again is not admitted yet.
        Ok(matches!(
            status,
            StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST | StatusCode::CONFLICT
        ))
    }
}

// ---------------------------------------------------------------- the control-plane link

/// Where the node's registration stands, shared by every call of the link.
#[derive(Debug, Default)]
pub struct Registration {
    registered: AtomicBool,
    accepted: AtomicU64,
    required: Notify,
    /// The peer endpoint the last accepted registration stated: the one the cell names to a
    /// handoff's target.
    peer: parking_lot::Mutex<Option<internal::NodePeerEndpoint>>,
}

impl Registration {
    /// Whether the cell accepted this process's registration and the node adopted its answer.
    pub fn is_registered(&self) -> bool {
        self.registered.load(Ordering::SeqCst)
    }

    /// The registrations this process sent that the cell accepted.
    pub fn accepted(&self) -> u64 {
        self.accepted.load(Ordering::SeqCst)
    }

    /// A call was answered `node_registration_required`: the node registers again.
    pub fn require(&self) {
        self.registered.store(false, Ordering::SeqCst);
        self.required.notify_one();
    }

    fn accept(&self, peer: Option<internal::NodePeerEndpoint>) {
        *self.peer.lock() = peer;
        self.accepted.fetch_add(1, Ordering::SeqCst);
        self.registered.store(true, Ordering::SeqCst);
    }

    /// Whether the cell holds `peer` as the node's peer endpoint: an accepted registration
    /// stated it.
    pub fn states_peer(&self, peer: &internal::NodePeerEndpoint) -> bool {
        self.is_registered() && self.peer.lock().as_ref() == Some(peer)
    }

    /// Whether the endpoint the node states now differs from the one the cell holds.
    fn peer_moved(&self, now: Option<&internal::NodePeerEndpoint>) -> bool {
        self.peer.lock().as_ref() != now
    }
}

/// The internal code of a refusal's body, where it is one.
fn refusal_code(body: &[u8]) -> Option<internal::InternalErrorCode> {
    serde_json::from_slice::<internal::InternalError>(body)
        .ok()
        .map(|error| error.code)
}

/// Whether an answer is the typed `node_registration_required`: the only answer that drops a
/// registered node back to registering.
pub fn registration_required(status: StatusCode, body: &[u8]) -> bool {
    !status.is_success()
        && refusal_code(body) == Some(internal::InternalErrorCode::NodeRegistrationRequired)
}

/// What one registration came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Registered {
    /// The cell accepted it and the node adopted its answer, holding these condemnations.
    Accepted {
        /// The condemnations the answer carried that the node now holds.
        condemnations: usize,
        /// The peer endpoint the registration stated.
        peer: Option<internal::NodePeerEndpoint>,
    },
    /// The tag names another node: the node drew another before the next registration.
    TagTaken,
    /// The node ID is bound to another tag: the admission fence is closed until a later
    /// registration is accepted.
    TagConflict,
    /// The cell refused it, or its answer could not be adopted.
    Refused(String),
    /// No answer the node can act on.
    Unanswered(String),
}

fn scheme_of(transport: Listened) -> &'static str {
    match transport {
        Listened::LoopbackCleartext | Listened::TrustedProxy => "http",
        Listened::Permissive | Listened::Tls => "https",
    }
}

/// Where the cell reaches the node: the control listener as a URL (its advertised address, else
/// the bound one), the data plane as the network process serves it, and the fact listener as
/// `host:port` (its advertised address, else the bound one), which the cell dials over TLS.
pub fn node_addresses(
    configuration: &NodeConfiguration,
    control: SocketAddr,
    facts: Option<SocketAddr>,
) -> NodeAddresses {
    let authority = configuration
        .api
        .advertise
        .clone()
        .unwrap_or_else(|| control.to_string());
    NodeAddresses {
        control: format!("{}://{authority}", scheme_of(configuration.api.transport)),
        data_plane: crate::control::data_plane_address(configuration),
        fact: configuration
            .node
            .fact_advertise
            .clone()
            .or_else(|| facts.map(|address| address.to_string())),
    }
}

/// The smallest MTU a registration states.
const MIN_MTU: u32 = 576;

/// The node's network as its registration states it: what the node file configures for native
/// networking. The control process runs no network probe of its own, so the probe's generation
/// is the first and its observation is the registration's.
pub fn network_capability(
    configuration: &NodeConfiguration,
    now_ms: i64,
) -> internal::NetworkCapability {
    let native = &configuration.network.native;
    let mut families = std::collections::HashSet::new();
    if native.enabled {
        if native.guest_profile.ipv4() {
            families.insert(internal::network_capability::NativeGuestFamilies::Ipv4);
        }
        if native.guest_profile.ipv6() {
            families.insert(internal::network_capability::NativeGuestFamilies::Ipv6);
        }
    }
    let beats = i64::try_from(
        configuration
            .node
            .heartbeat_interval_secs
            .saturating_mul(3_000),
    )
    .unwrap_or(i64::MAX);
    internal::NetworkCapability {
        egress_connect_v4: native.enabled && native.guest_profile != GuestProfile::Ipv6Only,
        egress_connect_v6: native.enabled && native.guest_profile != GuestProfile::Ipv4Only,
        nat64: false,
        native_guest_families: families,
        dns: native.enabled,
        mtu: native.mtu.max(MIN_MTU),
        probe_generation: 1,
        observed_at: now_ms,
        valid_until: now_ms.saturating_add(beats),
    }
}

/// The host's CPU as `/proc/cpuinfo` names it, `unknown` where it does not, and its kernel's line
/// on Meltdown: a host whose KVM is PVM runs without the mitigation, and its operators see it.
pub fn cpu_label() -> internal::NodeCpuLabel {
    let text = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let field = |names: &[&str]| {
        text.lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                names.contains(&key.trim()).then(|| value.trim().to_owned())
            })
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "unknown".to_owned())
    };
    internal::NodeCpuLabel {
        vendor: field(&["vendor_id", "CPU implementer"]),
        family: field(&["cpu family", "CPU architecture"]),
        model: field(&["model", "CPU part"]),
        meltdown: agentrun_capability::meltdown_line(),
        current_template: String::new(),
        qualified_templates: Vec::new(),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// The client of a managed node's cell, with its `nodeIdentity` token and, for an https URL, the
/// node's `[tls]` identity, reporting to a fresh [`Registration`]; none on a standalone node.
pub fn cell_client(configuration: &NodeConfiguration) -> Result<Option<CellClient>> {
    let node = &configuration.node;
    if !node.managed {
        return Ok(None);
    }
    let (Some(url), Some(token_file)) = (&node.control_plane_url, &node.node_token_file) else {
        return Err(DaemonError::refused(
            "a managed node names node.control_plane_url and node.node_token_file",
        ));
    };
    let token = agentrun_tls::read_secret_file(token_file)
        .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
        .map_err(crate::error::boxed("read node.node_token_file"))?;
    let identity = configuration
        .tls
        .as_ref()
        .map(|tls| {
            HopIdentity::load(&IdentityFiles {
                certificate: tls.cert_file.clone(),
                key: tls.key_file.clone(),
                ca: tls.ca_file.clone(),
            })
        })
        .transpose()
        .map_err(crate::error::boxed("load the node's TLS identity"))?;
    CellClient::new(
        url,
        token,
        identity,
        Duration::from_secs(node.control_request_timeout_secs.max(1)),
    )
    .map(|client| Some(client.with_registration(Arc::new(Registration::default()))))
}

/// The directory of the node's policy catalog: `network.native.policy_directory`, else
/// `<system_dir>/network-policies`.
pub fn policy_directory(configuration: &NodeConfiguration) -> PathBuf {
    configuration
        .network
        .native
        .policy_directory
        .clone()
        .unwrap_or_else(|| configuration.node.system_dir.join("network-policies"))
}

/// The fact streams a node serves at once: two for each consumer replica that can be up during
/// a rolling update at a 25 % surge, counting the replicas it replaces, and four besides.
pub fn fact_streams(consumer_replicas: u64) -> usize {
    let surge = consumer_replicas.div_ceil(4);
    usize::try_from(2 * (consumer_replicas + 2 * surge) + 4).unwrap_or(usize::MAX)
}

/// The remote process's peer endpoint, as its record states it: its ID, and the address a peer
/// dials. A listener bound to every address of the host is reached at the node's advertised
/// data-plane host where that is an IP address; none where the record is absent.
pub fn peer_endpoint(
    record: &std::path::Path,
    advertised: &str,
) -> Option<internal::NodePeerEndpoint> {
    let bytes = std::fs::read(record).ok()?;
    let record: agentrun_node_channel::records::peer::PeerEndpointRecord =
        serde_json::from_slice(&bytes).ok()?;
    let stated = |addresses| internal::NodePeerEndpoint {
        endpoint_id: record.endpoint.clone(),
        direct_addresses: addresses,
    };
    let address = if record.bound.ip().is_unspecified() {
        let host = advertised
            .split_once("://")
            .map_or(advertised, |(_, rest)| rest);
        let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
        let ip = (host.trim_matches(['[', ']']).parse::<std::net::IpAddr>())
            .ok()
            .filter(|ip| !ip.is_unspecified());
        let Some(ip) = ip else {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| {
                tracing::warn!(
                    advertised,
                    bound = %record.bound,
                    "no peer can read from this node: its data plane's address is no IP address, and its peer endpoint is bound to every address; bind the endpoint to one"
                );
            });
            // Its key is stated all the same: a provider serves only the members it knows.
            return Some(stated(Vec::new()));
        };
        std::net::SocketAddr::new(ip, record.bound.port())
    } else {
        record.bound
    };
    Some(stated(vec![address.to_string()]))
}

/// How often a managed node reads its cell's range members, give or take a tenth: a node posts to
/// discovery every 2 s, so a peer that joined the cell is admitted by the providers within seconds.
pub const MEMBERS_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// The least time between two asks for digests that were just noted.
pub const INTERESTS_APART: std::time::Duration = std::time::Duration::from_millis(200);

/// How far ahead of their earliest expiry the same members are written again: half the 120 s
/// the cell gives an entry, well within the 125 s a member entry may hold.
pub const MEMBERS_REWRITE: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether a complete read of `members` is written at `now_unix` (Unix seconds): the first, one
/// whose members (endpoint and incarnation) differ from the last written, and one within
/// [`MEMBERS_REWRITE`] of the last written entries' earliest expiry. Expiries are wall-clock
/// times the provider compares with its own wall clock, so the rewrite is judged on it too: a
/// clock that steps forward rewrites at once.
pub fn members_due(
    written: Option<(&[(String, String)], u64)>,
    members: &[(String, String)],
    now_unix: u64,
) -> bool {
    match written {
        None => true,
        Some((last, earliest_expiry)) => {
            last != members || now_unix.saturating_add(MEMBERS_REWRITE.as_secs()) >= earliest_expiry
        }
    }
}

/// The interests the remote process recorded under `run_dir`, as the cell's discovery takes
/// them: at most 64, each of a manifest, a publication root or a chain document. A manifest's or
/// a root's names the tenant it reads for and the artifact where its read knew it; a document's
/// names neither.
pub fn posted_interests(run_dir: &std::path::Path) -> Vec<internal::RangeDiscoveryInterest> {
    use agentrun_node_channel::records::discovery::{
        INTERESTS_RECORD, InterestsRecord, MAX_INTERESTS,
    };
    let Some(record) = std::fs::read(run_dir.join(INTERESTS_RECORD))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<InterestsRecord>(&bytes).ok())
    else {
        return Vec::new();
    };
    record
        .interests
        .into_iter()
        .take(MAX_INTERESTS)
        // A manifest's or a root's interest names the tenant it reads for; one with none is not
        // posted. A document's admission needs only its digest.
        .filter(|interest| {
            (interest.blob_document || interest.tenant.is_some())
                && !interest.blob.is_empty()
                && interest.blob.len() <= 240
        })
        .map(|interest| internal::RangeDiscoveryInterest {
            publication_root: interest.publication_root && !interest.blob_document,
            blob_document: interest.blob_document,
            artifact_id: interest
                .artifact_id
                .filter(|_| !interest.blob_document)
                .map(|artifact| artifact.to_string()),
            manifest_digest: interest
                .digest
                .as_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            tenant_id: interest
                .tenant
                .filter(|_| !interest.blob_document)
                .map(|tenant| tenant.to_string()),
            blob: interest.blob,
            operation_id: None,
        })
        .collect()
}

/// The hints record the remote process reloads, of the cell's answer `covered`: each digest's
/// providers by the kind of digest it is.
pub fn hints_record(covered: &[internal::RangeDiscoveryCoverage]) -> serde_json::Value {
    let mut record = serde_json::json!({ "manifests": {}, "roots": {}, "documents": {} });
    for coverage in covered
        .iter()
        .filter(|coverage| !coverage.providers.is_empty())
    {
        let kind = if coverage.blob_document {
            "documents"
        } else if coverage.publication_root {
            "roots"
        } else {
            "manifests"
        };
        let providers: Vec<serde_json::Value> = coverage
            .providers
            .iter()
            .map(|hint| {
                serde_json::json!({
                    "endpoint": hint.identity.endpoint_id,
                    "node_instance": hint.identity.node_instance_key,
                    "direct_addresses": hint.direct_addresses,
                    "read_permits": hint.available_read_permits.min(u64::from(u32::MAX)),
                    "expires_at": hint.expires_at_unix_seconds,
                })
            })
            .collect();
        record[kind][coverage.manifest_digest.as_str()] = serde_json::Value::Array(providers);
    }
    record
}

/// The longest pause between two reads while the cell answers none.
pub const MEMBERS_BACKOFF: std::time::Duration = std::time::Duration::from_secs(30);

/// How long a node waits for its next read of the members after `failed` reads in a row the cell
/// did not answer. A cell's nodes start together, so each pause differs by up to a tenth.
pub fn members_pause(failed: u32) -> std::time::Duration {
    let doubled = MEMBERS_EVERY.saturating_mul(2u32.saturating_pow(failed.min(8)));
    agentrun_fact_wire::follow::spread(doubled.min(MEMBERS_BACKOFF), 0.1)
}

/// The cell's range members as this node last read them whole.
#[derive(Debug, Default)]
pub struct RangeMembers {
    /// What the cell named them; none where the pages of one read named different ones.
    generation: Option<String>,
    /// The endpoint and the node incarnation of each, in order.
    keys: Vec<(String, String)>,
    /// The members last written and when they expire.
    written: Option<(Vec<(String, String)>, u64)>,
}

/// One read of the members: every page of them, or the word that they did not change.
#[derive(Debug, Default)]
pub struct MembersRead {
    pages: usize,
    generation: Option<String>,
    unchanged: bool,
    keys: Vec<(String, String)>,
    expires_at: u64,
}

impl MembersRead {
    /// Takes the next page of a node that holds the generation `held`.
    pub fn page(&mut self, held: Option<&str>, page: &internal::RangeDiscoveryResponse) {
        let generation = Some(page.members_generation.as_str());
        let expires = page.members_expire_at_unix_seconds;
        self.pages += 1;
        if self.pages == 1 {
            self.generation = generation.map(str::to_owned);
            self.unchanged = generation == held;
            self.expires_at = expires;
        } else {
            self.expires_at = self.expires_at.min(expires);
            if self.generation.as_deref() != generation {
                self.generation = None;
            }
        }
        self.keys.extend(page.members.iter().map(|member| {
            (
                member.identity.endpoint_id.clone(),
                member.identity.node_instance_key.clone(),
            )
        }));
    }
}

impl RangeMembers {
    /// The generation this node holds whole.
    pub fn generation(&self) -> Option<&str> {
        self.generation.as_deref()
    }

    /// Takes a whole read; answers the record to write, where the members changed or the written
    /// ones come near their expiry.
    pub fn take(&mut self, read: MembersRead, now_unix: u64) -> Option<serde_json::Value> {
        if !read.unchanged {
            self.generation = read.generation;
            self.keys = read.keys;
            self.keys.sort();
        }
        let last = self
            .written
            .as_ref()
            .map(|(k, expiry)| (k.as_slice(), *expiry));
        if !members_due(last, &self.keys, now_unix) {
            return None;
        }
        self.written = Some((self.keys.clone(), read.expires_at));
        let members: Vec<serde_json::Value> = self
            .keys
            .iter()
            .map(|(endpoint, node_instance)| {
                serde_json::json!({
                    "endpoint": endpoint,
                    "node_instance": node_instance,
                    "expires_at": read.expires_at,
                })
            })
            .collect();
        Some(serde_json::json!({ "members": members }))
    }

    /// The record was not written: the next read writes it.
    pub fn not_written(&mut self) {
        self.written = None;
    }
}

/// Reads the members past the generation `held`, posting `interests` with the first page. Answers
/// the hints of the interests, once the cell answered, and the members where every page was read.
async fn read_members(
    client: &CellClient,
    consumer: &str,
    held: Option<&str>,
    mut interests: Vec<internal::RangeDiscoveryInterest>,
) -> (
    Option<Vec<internal::RangeDiscoveryCoverage>>,
    Option<MembersRead>,
) {
    let mut cursor: Option<String> = None;
    let mut covered = None;
    let mut read = MembersRead::default();
    loop {
        let request = internal::RangeDiscoveryRequest {
            consumer_endpoint: consumer.to_owned(),
            member_cursor: cursor.take(),
            // A page after the first belongs to a whole read.
            members_generation: held.filter(|_| covered.is_none()).map(str::to_owned),
            interests: std::mem::take(&mut interests),
        };
        let answer = client
            .post("/internal/v1/artifacts/ranges:discover", &request)
            .await;
        let page: internal::RangeDiscoveryResponse = match answer {
            Ok((status, body)) if status.is_success() => match serde_json::from_slice(&body) {
                Ok(page) => page,
                Err(error) => {
                    tracing::warn!(%error, "the range members do not decode");
                    return (covered, None);
                }
            },
            Ok((status, _)) => {
                tracing::debug!(%status, "the cell answered no range members");
                return (covered, None);
            }
            Err(error) => {
                tracing::debug!(%error, "the range members were not read");
                return (covered, None);
            }
        };
        read.page(held, &page);
        if covered.is_none() {
            covered = Some(page.interests);
        }
        match page.next_member_cursor {
            Some(next) => cursor = Some(next),
            None => return (covered, Some(read)),
        }
    }
}

/// Keeps the remote process's view of the cluster's range members and of the peers that hold
/// what it reads: every 2 s a managed node asks its cell (`artifacts/ranges:discover`) for the
/// members, posting with the first page the interests its remote process recorded
/// (`remote.range-interests.json`). It names the members it holds, so a cell where nothing moved
/// answers none. It writes the members, when they changed or each minute, where the remote process
/// reloads them (`remote.range-members.json`), so a peer of the cell reads what this node holds;
/// and the hints answered, when they changed, beside them (`remote.range-hints.json`). A digest the
/// remote process records that was not posted last is asked about at once, [`INTERESTS_APART`]
/// apart: a restore reads its checkpoint now. A node with no peer endpoint yet asks nothing, and
/// one whose cell does not answer asks less often. Each round also tells the remote process where
/// the operator's drain stands, as `policy` says (`remote.range-policy.json`), when that changed: a
/// node that empties is sent no reader, and one that is empty serves none.
pub async fn keep_members(
    client: CellClient,
    endpoint: agentrun_node_api::PeerEndpointSource,
    policy: impl Fn() -> Policy + Send + Sync + 'static,
    members: std::path::PathBuf,
    stop: CancellationToken,
) {
    let mut held = RangeMembers::default();
    let run_dir = members
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let hints_path = run_dir.join("remote.range-hints.json");
    let policy_path = run_dir.join(POLICY_RECORD);
    let policy = Arc::new(policy);
    let mut policy_written = None;
    let mut hints_written: Option<serde_json::Value> = None;
    let mut failed = 0u32;
    let mut noted = agentrun_remote::wake::DirWake::new(
        &run_dir,
        &[agentrun_node_channel::records::discovery::INTERESTS_RECORD],
    );
    let mut posted: AHashSet<String> = AHashSet::new();
    // The nodes of a cell that starts ask one after the other.
    let mut due = Instant::now() + agentrun_fact_wire::follow::spread(MEMBERS_EVERY / 2, 1.0);
    let mut next_at = Instant::now();
    loop {
        let woken = tokio::select! {
            () = tokio::time::sleep_until(due) => false,
            () = noted.woken(), if failed == 0 => true,
            () = stop.cancelled() => return,
        };
        if woken {
            tokio::select! {
                () = tokio::time::sleep_until(next_at) => {}
                () = stop.cancelled() => return,
            }
        }
        let now = Arc::clone(&policy);
        let now = tokio::task::spawn_blocking(move || now()).await.ok();
        if let Some(now) = now.filter(|now| policy_written != Some(*now)) {
            match agentrun_remote::records::store(&policy_path, &now) {
                Ok(()) => policy_written = Some(now),
                Err(error) => tracing::warn!(%error, "the range policy was not written"),
            }
        }
        let Some(own) = endpoint.get() else {
            if !woken {
                due = Instant::now() + members_pause(0);
            }
            continue;
        };
        let interests = {
            let run_dir = run_dir.clone();
            tokio::task::spawn_blocking(move || posted_interests(&run_dir))
                .await
                .unwrap_or_default()
        };
        // The record changes too when a digest was answered.
        if woken && (interests.iter()).all(|interest| posted.contains(&interest.manifest_digest)) {
            continue;
        }
        posted = (interests.iter())
            .map(|interest| interest.manifest_digest.clone())
            .collect();
        next_at = Instant::now() + INTERESTS_APART;
        let (covered, read) =
            read_members(&client, &own.endpoint_id, held.generation(), interests).await;
        due = Instant::now() + members_pause(0);
        // The hints of the answered interests, written when they changed.
        if let Some(covered) = covered.filter(|covered| !covered.is_empty()) {
            let record = hints_record(&covered);
            if hints_written.as_ref() != Some(&record) {
                match agentrun_remote::records::store(&hints_path, &record) {
                    Ok(()) => hints_written = Some(record),
                    Err(error) => tracing::warn!(%error, "the range hints were not written"),
                }
            }
        }
        let Some(read) = read else {
            failed = failed.saturating_add(1);
            due = Instant::now() + members_pause(failed);
            continue;
        };
        failed = 0;
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        if let Some(record) = held.take(read, now_unix)
            && let Err(error) = agentrun_remote::records::store(&members, &record)
        {
            held.not_written();
            tracing::warn!(%error, "the range members were not written");
        }
    }
}

/// What `engine`'s node is to its peers under the operator's drain. While guests or checkpoints
/// are left the targets of their moves read from it, so it goes on serving them.
pub fn provider_policy<D: agentrun_vmm_driver::Driver + 'static>(engine: &Engine<D>) -> Policy {
    let drain = engine.drain_progress();
    Policy {
        leaving: drain != DrainProgress::Open,
        draining: drain == DrainProgress::Empty && !engine.keeps_checkpoints(),
    }
}

/// The durable origin the node file names, by ID: the origins the node reads.
pub fn origins_of(configuration: &NodeConfiguration) -> Vec<String> {
    match &configuration.artifact_storage.origin {
        Some(Origin::S3(s3)) => vec![s3.id.clone()],
        Some(Origin::Filesystem { id, .. }) => vec![id.clone()],
        None => Vec::new(),
    }
}

/// The root realizations the node file's set names, in its order: a served root stands on a
/// device of the remote process, an assembled one on what the node lays out.
pub fn root_realizations(
    realizations: &[agentrun_node_config::Realization],
) -> Vec<internal::RootfsRealization> {
    realizations
        .iter()
        .map(|realization| match realization {
            agentrun_node_config::Realization::Served => internal::RootfsRealization::Served,
            agentrun_node_config::Realization::Assembled => internal::RootfsRealization::Assembled,
        })
        .collect()
}

/// Fills what the node's interfaces state of the node beside the engine: the durable origin the
/// node file names, the root realizations and memory backends its starts serve (the remote
/// process's withdrawn while it is down), the mount plane's live providers,
/// the template holdings under the system directory, the remote process's peer key (read where
/// its range identity is), the fact stream bound, and on a node with native networking the
/// network policy catalog its starts bind in (which a managed node's cell fills).
pub fn fill_settings(
    settings: &mut NodeApiSettings,
    configuration: &NodeConfiguration,
    mounts: &crate::mounts::NodeMounts,
    policies: Option<PolicyCatalog>,
) {
    let node = &configuration.node;
    settings.origins = origins_of(configuration);
    settings.root_realizations = root_realizations(&configuration.remote_block.realizations);
    // A closure the node does not hold whole has its memory served on a device of the remote
    // process; the inventory states it withdrawn while that process is down.
    settings.memory_backends = vec![internal::RemoteMemoryBackend::Device];
    settings.mount_plane = Some(Arc::clone(mounts.plane()));
    settings.templates = Some(Arc::new(TemplateHoldings::new(
        node.system_dir.join("templates"),
    )));
    let identity = configuration
        .remote_block
        .range_identity_path
        .clone()
        .unwrap_or_else(|| node.system_dir.join("range-identity.key"));
    settings.peer_key = PeerKey::new(move || {
        agentrun_remote::peer::identity::RangeIdentity::load(&identity)
            .ok()
            .map(|identity| identity.public_key())
    });
    let record = node
        .run_dir
        .join(agentrun_node_channel::records::peer::PEER_ENDPOINT_RECORD);
    let advertised = crate::control::data_plane_address(configuration);
    settings.peer_endpoint =
        agentrun_node_api::PeerEndpointSource::new(move || peer_endpoint(&record, &advertised));
    // The facts state the remote process's provider inventory, which it writes beside its
    // endpoint, on a node whose remote process serves its peers.
    settings.range_inventory = configuration.remote_block.range_provider.enabled.then(|| {
        std::sync::Arc::new(agentrun_node_api::ProviderInventorySource::under(
            &node.run_dir,
        ))
    });
    settings.fact_streams = fact_streams(node.consumer_replicas);
    settings.policies = policies;
}

/// The node's network policy catalog, on a node with native networking: the one kept under
/// [`policy_directory`], else (a directory that does not open) one that keeps nothing. Every
/// native start binds its network in it; a managed node's cell fills it.
pub fn open_policies(configuration: &NodeConfiguration) -> Option<PolicyCatalog> {
    if !configuration.network.native.enabled {
        return None;
    }
    let dir = policy_directory(configuration);
    Some(match PolicyCatalog::open(&dir) {
        Ok((catalog, skipped)) => {
            if skipped > 0 {
                tracing::warn!(
                    skipped,
                    "kept policy scopes that do not read are synchronized again"
                );
            }
            catalog
        }
        Err(error) => {
            tracing::warn!(%error, "the policy directory does not open: the catalog keeps nothing");
            PolicyCatalog::in_memory()
        }
    })
}

/// Holds the policy bindings of the runs that survived the last process again, from their rows
/// where a file does not read. A run whose policy nobody can tell stays denied, and is named.
pub fn restate_policies(catalog: &PolicyCatalog, store: &agentrun_node_store::NodeStore) {
    let lost = agentrun_node::restate_bindings(catalog, store);
    if !lost.is_empty() {
        let first: Vec<String> = lost.iter().take(10).map(ToString::to_string).collect();
        tracing::error!(
            runs = lost.len(),
            ?first,
            "the policies of runs that survived are gone: they have no network until a live policy update"
        );
    }
}

/// Keeps what a standalone node's catalog binds, every [`policies::PASS_PERIOD`] until `stop`,
/// then once more: a standalone node has no cell to synchronize with.
pub async fn keep_policies(catalog: PolicyCatalog, stop: CancellationToken) {
    let mut tick = tokio::time::interval(policies::PASS_PERIOD);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => break,
        }
        let keeper = catalog.clone();
        let _ =
            tokio::task::spawn_blocking(move || keeper.persist(policies::PERSIST_PER_PASS)).await;
    }
    let _ = tokio::task::spawn_blocking(move || {
        while !catalog.is_persisted() && catalog.persist(policies::PERSIST_PER_PASS) > 0 {}
    })
    .await;
}

/// The wait after `failures` failed registrations in a row: a beat, doubling to 30 s (or the
/// beat where it is longer), less up to a fifth so a fleet does not register in step.
pub fn backoff(beat: Duration, failures: u32, spread: u8) -> Duration {
    let cap = beat.max(Duration::from_secs(30));
    let wait = beat
        .saturating_mul(1u32 << failures.saturating_sub(1).min(5))
        .min(cap);
    wait.saturating_sub(wait * u32::from(spread % 20) / 100)
}

/// Sends one registration and adopts its answer.
pub async fn register_once<D: agentrun_vmm_driver::Driver + 'static>(
    api: &NodeApi<D>,
    client: &CellClient,
    addresses: &NodeAddresses,
    network: internal::NetworkCapability,
    cpu: internal::NodeCpuLabel,
) -> Registered {
    let request = match api.registration(addresses, network, cpu, now_ms()) {
        Ok(request) => request,
        Err(error) => {
            return Registered::Refused(format!("the registration does not build: {error}"));
        }
    };
    let (status, body) = match client.post("/internal/v1/nodes/register", &request).await {
        Ok(answer) => answer,
        Err(error) => return Registered::Unanswered(error.to_string()),
    };
    if !status.is_success() {
        return match refusal_code(&body) {
            Some(internal::InternalErrorCode::NodeTagTaken) => match api.redraw_tag().await {
                Ok(tag) => {
                    tracing::warn!(%tag, "the node tag names another node: drawn again");
                    Registered::TagTaken
                }
                Err(error) => Registered::Refused(format!("the tag is not drawn again: {error}")),
            },
            Some(internal::InternalErrorCode::NodeTagConflict) => {
                api.tag_conflict();
                Registered::TagConflict
            }
            _ => Registered::Refused(format!(
                "the cell answered {status}: {}",
                String::from_utf8_lossy(&body)
            )),
        };
    }
    let answer: internal::NodeRegistrationAccepted = match serde_json::from_slice(&body) {
        Ok(answer) => answer,
        Err(error) => return Registered::Unanswered(format!("an undecodable answer: {error}")),
    };
    match api.adopt_registration(&answer).await {
        Ok(condemnations) => Registered::Accepted {
            condemnations,
            peer: request.peer,
        },
        Err(error) => Registered::Refused(format!("the answer was not adopted: {error}")),
    }
}

/// How often a registered node checks that the cell holds the peer endpoint it states now.
pub const PEER_RECHECK: Duration = Duration::from_secs(1);

/// Registers until the cell accepts, then waits until a call is answered
/// `node_registration_required` and registers again; ends at `stop`.
async fn register_loop<D: agentrun_vmm_driver::Driver + 'static>(
    api: NodeApi<D>,
    client: CellClient,
    addresses: NodeAddresses,
    configuration: Arc<NodeConfiguration>,
    registration: Arc<Registration>,
    stop: CancellationToken,
) {
    let beat = Duration::from_secs(configuration.node.heartbeat_interval_secs.max(1));
    let spread = api.engine().identity().instance().uuid().as_bytes()[15];
    let cpu = cpu_label();
    let mut failures = 0u32;
    let mut taken = 0u32;
    loop {
        // A registered node registers again when a call asks, or when the peer endpoint it
        // states moved (the remote process opened it after the registration, or opened
        // another): the cell names it to handoffs' targets.
        if registration.is_registered() && !registration.peer_moved(api.peer_endpoint().as_ref()) {
            tokio::select! {
                () = registration.required.notified() => continue,
                () = tokio::time::sleep(PEER_RECHECK) => continue,
                () = stop.cancelled() => return,
            }
        }
        let network = network_capability(&configuration, now_ms());
        let outcome = register_once(&api, &client, &addresses, network, cpu.clone()).await;
        taken = if outcome == Registered::TagTaken {
            taken + 1
        } else {
            0
        };
        let wait = match &outcome {
            Registered::Accepted {
                condemnations,
                peer,
            } => {
                failures = 0;
                registration.accept(peer.clone());
                tracing::info!(condemnations, tag = %api.engine().identity().node_tag(), "the cell accepted the node's registration");
                continue;
            }
            // A tag drawn again is sent at once; one taken again waits, so a cell that refuses
            // every tag is not asked in a loop.
            Registered::TagTaken if taken == 1 => Duration::ZERO,
            Registered::TagTaken => {
                failures = failures.saturating_add(1);
                backoff(beat, failures, spread)
            }
            Registered::TagConflict => {
                failures = failures.saturating_add(1);
                tracing::error!("the cell binds the node ID to another tag: admissions are fenced");
                backoff(beat, failures, spread)
            }
            Registered::Refused(why) | Registered::Unanswered(why) => {
                failures = failures.saturating_add(1);
                tracing::warn!(reason = %why, "the registration was not accepted");
                backoff(beat, failures, spread)
            }
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = stop.cancelled() => return,
        }
    }
}

/// The path of the node's policy catalog sync.
const POLICY_SYNC: &str = "/internal/v1/nodes/network-policy-catalog:sync";

/// The path of the node's policy content read.
const POLICY_CONTENT: &str = "/internal/v1/nodes/network-policy-content:read";

/// The most pages one tenant's sync reads in one visit.
const SYNC_PAGES: usize = 64;

/// A sync answer: the node's, or the bare catalog an API server may answer, which states no
/// mandatory epoch, revocation or ceiling.
fn sync_answer(
    body: &[u8],
) -> std::result::Result<internal::NodeNetworkPolicySyncResponse, String> {
    match serde_json::from_slice::<internal::NodeNetworkPolicySyncResponse>(body) {
        Ok(answer) => Ok(answer),
        Err(error) => serde_json::from_slice::<internal::NetworkPolicySyncResponse>(body)
            .map(|catalog| internal::NodeNetworkPolicySyncResponse {
                catalog,
                mandatory_epoch: 0,
                revoked: false,
                ceiling: None,
            })
            .map_err(|_| format!("an undecodable sync answer: {error}")),
    }
}

/// Synchronizes one tenant within [`policies::SYNC_DEADLINE`]: its catalog from where the node
/// stands (asking for `required`), page after page, then up to
/// [`policies::CONTENTS_PER_VISIT`] contents it lacks. Refused where the sync gate has no place
/// for it.
pub async fn sync_tenant(
    catalog: &PolicyCatalog,
    client: &CellClient,
    registration: &Registration,
    tenant: TenantId,
    required: &[internal::NetworkPolicyReference],
) -> std::result::Result<(), String> {
    let Some(_place) = catalog.begin_sync(tenant) else {
        return Err(format!(
            "tenant {tenant} synchronizes already, or the gate is full"
        ));
    };
    tokio::time::timeout(
        policies::SYNC_DEADLINE,
        sync_held(catalog, client, registration, tenant, required),
    )
    .await
    .map_err(|_| format!("the sync of {tenant} took longer than its deadline"))?
}

/// A start's synchronization of its tenant's catalog where its binding misses, over the cell's
/// client: the same visit as the maintenance pass's, under the place the start took in the
/// sync gate and within the start's deadline.
#[derive(Debug, Clone)]
pub struct CellPolicySync {
    catalog: PolicyCatalog,
    client: CellClient,
    registration: Arc<Registration>,
}

impl CellPolicySync {
    /// The sync of `catalog` over `client`, reporting a lost registration to `registration`.
    pub fn new(
        catalog: PolicyCatalog,
        client: CellClient,
        registration: Arc<Registration>,
    ) -> Self {
        CellPolicySync {
            catalog,
            client,
            registration,
        }
    }
}

impl agentrun_node_api::PolicySync for CellPolicySync {
    fn sync<'a>(
        &'a self,
        _place: &'a policies::SyncPlace,
        tenant: TenantId,
        required: Vec<internal::NetworkPolicyReference>,
        deadline: tokio::time::Instant,
    ) -> PolicyRead<'a> {
        Box::pin(async move {
            tokio::time::timeout_at(
                deadline,
                sync_held(
                    &self.catalog,
                    &self.client,
                    &self.registration,
                    tenant,
                    &required,
                ),
            )
            .await
            .map_err(|_| format!("the sync of {tenant} took longer than the start's deadline"))??;
            Ok(())
        })
    }

    fn content<'a>(
        &'a self,
        tenant: TenantId,
        digest: &'a str,
        deadline: tokio::time::Instant,
    ) -> PolicyRead<'a> {
        Box::pin(async move {
            let read = read_content(&self.client, &self.registration, &tenant, digest);
            let document = tokio::time::timeout_at(deadline, read)
                .await
                .map_err(|_| "its read took longer than the start's deadline".to_owned())??
                .ok_or_else(|| PolicyMiss::Absent("the cell keeps none".to_owned()))?;
            count_policy_read(PolicyReadSource::ControlPlane);
            self.catalog
                .insert_document(digest, &document)
                .map(drop)
                .map_err(|error| PolicyMiss::Unanswered(error.to_string()))
        })
    }
}

/// Counts a policy document read from `source`.
fn count_policy_read(source: PolicyReadSource) {
    agentrun_node::METRICS
        .network_policy_content_reads_total
        .with(source)
        .inc();
}

/// The document the cell keeps for `tenant` under `digest`, none where it keeps none; not yet
/// checked against the digest.
async fn read_content(
    client: &CellClient,
    registration: &Registration,
    tenant: &TenantId,
    digest: &str,
) -> std::result::Result<Option<internal::NetworkPolicyDocument>, String> {
    let request = internal::NetworkPolicyContentRequest {
        tenant_id: tenant.to_string(),
        digest: digest.to_owned(),
    };
    let (status, body) = client
        .post(POLICY_CONTENT, &request)
        .await
        .map_err(|error| error.to_string())?;
    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if registration_required(status, &body) {
        registration.require();
    }
    if !status.is_success() {
        return Err(format!("the content {digest} answered {status}"));
    }
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|error| format!("an undecodable content {digest}: {error}"))
}

/// One visit of a tenant whose place in the sync gate the caller holds: its catalog from where
/// the node stands (asking for `required`), page after page, then up to
/// [`policies::CONTENTS_PER_VISIT`] contents it lacks.
async fn sync_held(
    catalog: &PolicyCatalog,
    client: &CellClient,
    registration: &Registration,
    tenant: TenantId,
    required: &[internal::NetworkPolicyReference],
) -> std::result::Result<(), String> {
    let visit = async {
        let mut asked = required;
        for _ in 0..SYNC_PAGES {
            let request = catalog.sync_request(&tenant, asked);
            asked = &[];
            let (status, body) = client
                .post_bounded(POLICY_SYNC, &request, MAX_POLICY_SYNC_BYTES)
                .await
                .map_err(|error| error.to_string())?;
            if registration_required(status, &body) {
                registration.require();
            }
            if !status.is_success() {
                return Err(format!(
                    "the sync of {tenant} answered {status}: {}",
                    String::from_utf8_lossy(&body)
                ));
            }
            let answer = sync_answer(&body)?;
            let applied = catalog
                .apply_sync(&tenant, &request, &answer)
                .map_err(|error| {
                    let refused = &agentrun_node::METRICS.network_policy_syncs_refused_total;
                    refused.inc();
                    error.to_string()
                })?;
            if !applied.has_more {
                break;
            }
        }
        for digest in catalog.missing_contents(&tenant, policies::CONTENTS_PER_VISIT) {
            let Some(document) = read_content(client, registration, &tenant, &digest).await? else {
                continue;
            };
            count_policy_read(PolicyReadSource::Catalog);
            if let Err(error) = catalog.insert_document(&digest, &document) {
                tracing::warn!(%tenant, %digest, %error, "a policy content refused");
            }
        }
        Ok(())
    };
    visit.await
}

/// What one maintenance pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PassReport {
    /// Objects kept on disk.
    pub persisted: usize,
    /// Hints synchronized.
    pub hinted: usize,
    /// Hints that failed and wait again.
    pub requeued: usize,
    /// Tenants visited.
    pub visited: usize,
    /// Visits that failed.
    pub failed: usize,
}

/// One maintenance pass: keeps what waits to be kept (on a blocking thread), synchronizes up to
/// [`policies::HINTS_PER_PASS`] hints (a failed one waits again unless a newer came), then visits
/// up to [`policies::TENANTS_PER_PASS`] tenants round-robin, all at once.
pub async fn policy_pass(
    catalog: &PolicyCatalog,
    client: &CellClient,
    registration: &Arc<Registration>,
) -> PassReport {
    let mut report = PassReport::default();
    let keeper = catalog.clone();
    report.persisted =
        tokio::task::spawn_blocking(move || keeper.persist(policies::PERSIST_PER_PASS))
            .await
            .unwrap_or(0);
    let hints = catalog.take_hints(policies::HINTS_PER_PASS);
    let hinted: std::collections::HashSet<TenantId> =
        hints.iter().map(|hint| hint.tenant).collect();
    let visits: Vec<TenantId> = catalog
        .next_visits(policies::TENANTS_PER_PASS)
        .into_iter()
        .filter(|tenant| !hinted.contains(tenant))
        .collect();
    let mut work = tokio::task::JoinSet::new();
    for hint in hints {
        let (catalog, client, registration) =
            (catalog.clone(), client.clone(), Arc::clone(registration));
        work.spawn(async move {
            let done = sync_tenant(
                &catalog,
                &client,
                &registration,
                hint.tenant,
                &hint.required,
            )
            .await;
            if let Err(why) = &done {
                tracing::debug!(reason = %why, "a preparation hint waits again");
                catalog.requeue(hint);
            }
            (true, done.is_ok())
        });
    }
    for tenant in visits {
        let (catalog, client, registration) =
            (catalog.clone(), client.clone(), Arc::clone(registration));
        work.spawn(async move {
            let done = sync_tenant(&catalog, &client, &registration, tenant, &[]).await;
            if let Err(why) = &done {
                tracing::debug!(reason = %why, "a tenant's policy sync failed");
            }
            (false, done.is_ok())
        });
    }
    while let Some(joined) = work.join_next().await {
        match joined {
            Ok((true, true)) => report.hinted += 1,
            Ok((true, false)) => report.requeued += 1,
            Ok((false, true)) => report.visited += 1,
            Ok((false, false)) | Err(_) => report.failed += 1,
        }
    }
    report
}

/// The network policy maintenance loop: a pass every [`policies::PASS_PERIOD`], missed ticks
/// skipped, until `stop`; then what waits to be kept is kept.
async fn policy_loop(
    catalog: PolicyCatalog,
    client: CellClient,
    registration: Arc<Registration>,
    stop: CancellationToken,
) {
    let mut tick = tokio::time::interval(policies::PASS_PERIOD);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => break,
        }
        policy_pass(&catalog, &client, &registration).await;
    }
    let _ = tokio::task::spawn_blocking(move || {
        while !catalog.is_persisted() && catalog.persist(policies::PERSIST_PER_PASS) > 0 {}
    })
    .await;
}

/// Starts a managed node's control-plane link over `client` (none on a standalone node): the
/// registration loop, with the node's addresses (`control` and `facts` as bound), and the
/// network policy maintenance loop where the node holds a policy catalog. Both end at `stop`.
pub fn start_link<D: agentrun_vmm_driver::Driver + 'static>(
    configuration: &NodeConfiguration,
    api: &NodeApi<D>,
    control: SocketAddr,
    facts: Option<SocketAddr>,
    stop: &CancellationToken,
    client: Option<CellClient>,
) -> Result<Option<Arc<Registration>>> {
    let Some(client) = client else {
        return Ok(None);
    };
    // The registration the client already reports to (the one the archive calls share), else
    // a fresh one.
    let (client, registration) = match client.registration().cloned() {
        Some(registration) => (client, registration),
        None => {
            let registration = Arc::new(Registration::default());
            (
                client.with_registration(Arc::clone(&registration)),
                registration,
            )
        }
    };
    let addresses = node_addresses(configuration, control, facts);
    tokio::spawn(register_loop(
        api.clone(),
        client.clone(),
        addresses,
        Arc::new(configuration.clone()),
        Arc::clone(&registration),
        stop.clone(),
    ));
    if let Some(catalog) = api.policy_catalog() {
        tokio::spawn(policy_loop(
            catalog,
            client,
            Arc::clone(&registration),
            stop.clone(),
        ));
    }
    Ok(Some(registration))
}

#[cfg(test)]
#[path = "cell.test.rs"]
mod tests;

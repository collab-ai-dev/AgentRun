//! Providers: what hands out sessions. Each implements five verbs, idempotent by identity and
//! operation: acquire, disposition (what an acquire whose answer was lost did), probe,
//! reacquire and release.
//!
//! Host directories, external sockets and scratch bases are registered always; the exporter
//! when the node has a virtiofsd; one live mount provider per configured name.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use agentrun_domain::ProviderName;
use agentrun_error::BoxError;
use agentrun_identity::{MountSessionKind, OperationId};

use crate::credential::Credential;
use crate::error::{MountError, Result};
use crate::scratch::ScratchBases;
use crate::session::{Endpoint, SessionIdentity, SessionRecord, prove_directory, prove_socket};

/// What an acquire asks of a provider.
#[derive(Debug)]
pub struct AcquireRequest<'a> {
    /// The session, as the ledger records it before the provider acts.
    pub session: &'a SessionRecord,
    /// The operation the acquire belongs to.
    pub operation: OperationId,
    /// The credential a live mount names, read from the node's credentials directory.
    pub credential: Option<&'a Credential>,
    /// The endpoint of the session this one stands on: an exporter's directory.
    pub inner: Option<&'a Endpoint>,
    /// When the sandbox's acquires must have ended.
    pub deadline: Instant,
}

/// What an acquire whose answer was lost did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcquireDisposition {
    /// The endpoint exists: the session becomes ready.
    Applied(Endpoint),
    /// Nothing exists: the identity is free.
    NotApplied,
    /// The acquire goes on without its caller: a release waits for it and ends what it made.
    Underway,
    /// The provider cannot say: the session stays quarantined and refuses its mounts.
    Unknown,
}

/// What a probe of a ready session found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Health {
    /// The endpoint serves.
    Healthy,
    /// The endpoint exists and does not serve (a daemon that hangs, a changed file).
    Stale,
    /// The endpoint is gone.
    Missing,
}

/// What a release did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Release {
    /// Nothing of the session is left.
    Done,
    /// The session's server ended with this many changes its store lacks. An acquire of the
    /// session with its credential takes them up, and a release then sends them.
    Owes { changes: u64 },
}

/// A provider of sessions. Errors cross the boundary boxed; the plane scrubs every credential
/// from their text before it answers.
pub trait Provider: Send + Sync + fmt::Debug {
    /// Makes the session's endpoint, or answers the one an earlier acquire of the same identity
    /// made.
    fn acquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError>;

    /// What an acquire of `session` did, where its answer was lost.
    fn disposition(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<AcquireDisposition, BoxError>;

    /// Whether a ready session's endpoint still serves.
    fn probe(&self, session: &SessionRecord) -> std::result::Result<Health, BoxError>;

    /// Makes a stale or missing endpoint again, where no live device stands on it. A live
    /// mount's server is started again under its guests too: each file handle they hold names
    /// what it named, and what they wrote is there.
    fn reacquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError>;

    /// Has the session's server send its store everything it holds, by `deadline`, and serve on;
    /// answers the changes the store still lacks. A provider that keeps nothing back lacks none.
    fn flush(
        &self,
        _session: &SessionRecord,
        _deadline: Instant,
    ) -> std::result::Result<u64, BoxError> {
        Ok(0)
    }

    /// Whether the provider's server just failed to run on this node, whatever a session asks:
    /// the node then offers it to no start.
    fn is_away(&self) -> bool {
        false
    }

    /// Releases the session, which no attachment holds and no session stands on, by `deadline`.
    /// It ends what the session's own operation started and nothing of a later one: a call its
    /// caller gave up may be carried out after the session was acquired again.
    fn release(
        &self,
        session: &SessionRecord,
        deadline: Instant,
    ) -> std::result::Result<Release, BoxError>;
}

fn probe_by_proof(proof: Result<Endpoint>, recorded: Option<&Endpoint>) -> Health {
    match proof {
        Ok(endpoint) if recorded.is_none_or(|recorded| *recorded == endpoint) => Health::Healthy,
        Ok(_) => Health::Stale,
        Err(error) if is_missing(&error) => Health::Missing,
        Err(_) => Health::Stale,
    }
}

fn is_missing(error: &MountError) -> bool {
    matches!(error, MountError::Endpoint { reason, .. } if reason.starts_with("no such"))
}

/// Host directories: the endpoint is the directory itself, proved at each acquire.
#[derive(Debug, Default)]
pub struct DirectoryProvider;

impl DirectoryProvider {
    fn path(session: &SessionRecord) -> std::result::Result<&agentrun_vmm_ir::HostPath, BoxError> {
        match &session.identity {
            SessionIdentity::Directory { path, .. } => Ok(path),
            _ => Err(BoxError::new(wrong_kind(
                session,
                MountSessionKind::Directory,
            ))),
        }
    }
}

impl Provider for DirectoryProvider {
    fn acquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        prove_directory(Self::path(request.session)?).map_err(BoxError::new)
    }

    fn disposition(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<AcquireDisposition, BoxError> {
        Ok(match prove_directory(Self::path(session)?) {
            Ok(endpoint) => AcquireDisposition::Applied(endpoint),
            Err(_) => AcquireDisposition::NotApplied,
        })
    }

    fn probe(&self, session: &SessionRecord) -> std::result::Result<Health, BoxError> {
        Ok(probe_by_proof(
            prove_directory(Self::path(session)?),
            session.endpoint.as_ref(),
        ))
    }

    fn reacquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        self.acquire(request)
    }

    fn release(
        &self,
        _session: &SessionRecord,
        _deadline: Instant,
    ) -> std::result::Result<Release, BoxError> {
        Ok(Release::Done)
    }
}

/// External sockets: someone else's daemon serves; the node proves the socket and never
/// starts or stops the daemon.
#[derive(Debug, Default)]
pub struct SocketProvider;

impl SocketProvider {
    fn path(session: &SessionRecord) -> std::result::Result<&agentrun_vmm_ir::HostPath, BoxError> {
        match &session.identity {
            SessionIdentity::Socket { path, .. } => Ok(path),
            _ => Err(BoxError::new(wrong_kind(session, MountSessionKind::Socket))),
        }
    }
}

impl Provider for SocketProvider {
    fn acquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        prove_socket(Self::path(request.session)?).map_err(BoxError::new)
    }

    fn disposition(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<AcquireDisposition, BoxError> {
        Ok(match prove_socket(Self::path(session)?) {
            Ok(endpoint) => AcquireDisposition::Applied(endpoint),
            Err(_) => AcquireDisposition::NotApplied,
        })
    }

    fn probe(&self, session: &SessionRecord) -> std::result::Result<Health, BoxError> {
        Ok(probe_by_proof(
            prove_socket(Self::path(session)?),
            session.endpoint.as_ref(),
        ))
    }

    fn reacquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        self.acquire(request)
    }

    fn release(
        &self,
        _session: &SessionRecord,
        _deadline: Instant,
    ) -> std::result::Result<Release, BoxError> {
        Ok(Release::Done)
    }
}

pub(crate) fn wrong_kind(session: &SessionRecord, expected: MountSessionKind) -> MountError {
    crate::error::MisplacedSnafu {
        what: format!("session {}", session.id),
        reason: match expected {
            MountSessionKind::Directory => "not a directory session",
            MountSessionKind::Socket => "not a socket session",
            MountSessionKind::Exporter => "not an exporter session",
            MountSessionKind::Provider => "not a provider session",
            MountSessionKind::ScratchBase => "not a scratch base session",
        },
    }
    .build()
}

/// What the node knows of a live mount provider besides its verbs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LiveProviderSpec {
    /// The provider's driver (`s3`): part of each session's identity.
    pub driver: String,
    /// The most live mounts the provider serves on this node at once.
    pub max_mounts: u32,
    /// Whether the provider's volumes live on this node alone, so no move may carry them.
    pub node_local: bool,
}

/// A registered live mount provider.
#[derive(Clone, Debug)]
pub struct LiveProvider {
    pub spec: LiveProviderSpec,
    pub provider: Arc<dyn Provider>,
}

/// The providers a node registers.
#[derive(Clone, Debug)]
pub struct Providers {
    directory: Arc<dyn Provider>,
    socket: Arc<dyn Provider>,
    scratch: Arc<ScratchBases>,
    exporter: Option<Arc<dyn Provider>>,
    live: BTreeMap<ProviderName, LiveProvider>,
}

impl Providers {
    /// The providers every node registers: host directories, external sockets and the scratch
    /// bases. No exporter and no live mount provider.
    pub fn new(scratch: Arc<ScratchBases>) -> Self {
        Providers {
            directory: Arc::new(DirectoryProvider),
            socket: Arc::new(SocketProvider),
            scratch,
            exporter: None,
            live: BTreeMap::new(),
        }
    }

    /// Registers the exporter (the node has a virtiofsd).
    pub fn with_exporter(mut self, exporter: Arc<dyn Provider>) -> Self {
        self.exporter = Some(exporter);
        self
    }

    /// Registers a live mount provider (`mounts.providers.<name>`).
    pub fn with_live(
        mut self,
        name: ProviderName,
        spec: LiveProviderSpec,
        provider: Arc<dyn Provider>,
    ) -> Self {
        self.live.insert(name, LiveProvider { spec, provider });
        self
    }

    /// The scratch bases.
    pub fn scratch(&self) -> &Arc<ScratchBases> {
        &self.scratch
    }

    /// Whether the node runs an exporter.
    pub fn has_exporter(&self) -> bool {
        self.exporter.is_some()
    }

    /// The live mount provider of `name`.
    pub fn live(&self, name: &ProviderName) -> Option<&LiveProvider> {
        self.live.get(name)
    }

    /// The registered live mount providers.
    pub fn live_providers(&self) -> impl Iterator<Item = (&ProviderName, &LiveProvider)> {
        self.live.iter()
    }

    /// The provider of a session's identity; none where the node does not register it.
    pub fn for_identity(&self, identity: &SessionIdentity) -> Option<Arc<dyn Provider>> {
        match identity {
            SessionIdentity::Directory { .. } => Some(Arc::clone(&self.directory)),
            SessionIdentity::Socket { .. } => Some(Arc::clone(&self.socket)),
            SessionIdentity::Exporter { .. } => self.exporter.clone(),
            SessionIdentity::Provider { provider, .. } => self
                .live
                .get(provider)
                .map(|live| Arc::clone(&live.provider)),
            SessionIdentity::ScratchBase { .. } => {
                Some(Arc::clone(&self.scratch) as Arc<dyn Provider>)
            }
        }
    }

    /// The name a session's provider goes by in errors and logs.
    pub fn label(identity: &SessionIdentity) -> String {
        match identity {
            SessionIdentity::Provider { provider, .. } => provider.to_string(),
            other => other.kind().as_str().to_string(),
        }
    }
}

#[cfg(test)]
#[path = "provider.test.rs"]
mod tests;

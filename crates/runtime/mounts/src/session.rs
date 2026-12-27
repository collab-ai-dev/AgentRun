//! Sessions: shared host resources a provider hands out. A session's ID is a digest of its
//! identity with a kind prefix, so two mounts share a session only when their identities are
//! equal, domain included. Its phase changes by compare-and-set in the ledger.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::Path;

use agentrun_domain::{MountAccess, ProviderName, Volume};
use agentrun_identity::{
    MountSessionId, MountSessionKind, OperationId, ProviderSession, SandboxId,
};
use agentrun_vmm_ir::HostPath;
use serde::{Deserialize, Serialize};

use crate::declaration::{CachePreset, MAX_SOCKET_PATH_BYTES, SecretRef, SourceKind, Subpath};
use crate::domain::MountDomain;
use crate::error::{EndpointSnafu, Result};
use crate::scratch::ScratchShape;

/// What makes two mounts share a session.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionIdentity {
    /// A host directory.
    Directory {
        path: HostPath,
        access: MountAccess,
        domain: MountDomain,
    },
    /// An external daemon's socket.
    Socket {
        path: HostPath,
        access: MountAccess,
        domain: MountDomain,
    },
    /// The node's exporter over a directory session.
    Exporter {
        inner: MountSessionId,
        access: MountAccess,
        cache: CachePreset,
        /// The sandbox whose VM is the daemon's one vhost-user frontend.
        holder: SandboxId,
    },
    /// A live mount provider's NFS server. An `exclusive` mount names its holder, so two
    /// sandboxes never share its server; a `read_only` or `shared_write` volume is served once
    /// per node to every sandbox of the domain that names it.
    Provider {
        provider: ProviderName,
        driver: String,
        volume: Volume,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subpath: Option<Subpath>,
        access: MountAccess,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential: Option<SecretRef>,
        domain: MountDomain,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        holder: Option<SandboxId>,
    },
    /// The base of a scratch disk shape, which every guest of the shape shares.
    ScratchBase { shape: ScratchShape },
}

impl SessionIdentity {
    /// The session's kind.
    pub const fn kind(&self) -> MountSessionKind {
        match self {
            SessionIdentity::Directory { .. } => MountSessionKind::Directory,
            SessionIdentity::Socket { .. } => MountSessionKind::Socket,
            SessionIdentity::Exporter { .. } => MountSessionKind::Exporter,
            SessionIdentity::Provider { .. } => MountSessionKind::Provider,
            SessionIdentity::ScratchBase { .. } => MountSessionKind::ScratchBase,
        }
    }

    /// The domain, where the identity names one.
    pub const fn domain(&self) -> Option<MountDomain> {
        match self {
            SessionIdentity::Directory { domain, .. }
            | SessionIdentity::Socket { domain, .. }
            | SessionIdentity::Provider { domain, .. } => Some(*domain),
            SessionIdentity::Exporter { .. } | SessionIdentity::ScratchBase { .. } => None,
        }
    }

    /// The session this one stands on: an exporter's directory session.
    pub fn inner(&self) -> Option<&MountSessionId> {
        match self {
            SessionIdentity::Exporter { inner, .. } => Some(inner),
            _ => None,
        }
    }

    /// The live mount provider, where the session is a provider's.
    pub fn provider(&self) -> Option<&ProviderName> {
        match self {
            SessionIdentity::Provider { provider, .. } => Some(provider),
            _ => None,
        }
    }

    /// The session's ID, derived from the identity.
    pub fn id(&self) -> MountSessionId {
        match self {
            SessionIdentity::Directory {
                path,
                access,
                domain,
            } => MountSessionId::directory(path.as_str(), access.as_str(), domain.tenant()),
            SessionIdentity::Socket {
                path,
                access,
                domain,
            } => MountSessionId::socket(path.as_str(), access.as_str(), domain.tenant()),
            SessionIdentity::Exporter {
                inner,
                access,
                cache,
                holder,
            } => MountSessionId::exporter(inner, access.as_str(), cache.as_str(), *holder),
            SessionIdentity::Provider {
                provider,
                driver,
                volume,
                subpath,
                access,
                credential,
                domain,
                holder,
            } => MountSessionId::provider(&ProviderSession {
                provider: provider.as_str(),
                driver,
                volume: volume.as_str(),
                subpath: subpath.as_ref().map(Subpath::as_str),
                access: access.as_str(),
                credential: credential.as_ref().map(SecretRef::as_str),
                tenant: domain.tenant(),
                holder: *holder,
            }),
            SessionIdentity::ScratchBase { shape } => {
                MountSessionId::scratch_base(shape.fs().as_str(), shape.size_bytes())
            }
        }
    }
}

/// A session's phase.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, agentrun_metrics::LabelSet,
)]
#[serde(rename_all = "snake_case")]
#[label(name = "phase")]
pub enum SessionPhase {
    /// The acquire is recorded; its outcome is not.
    Acquiring,
    /// The endpoint is proved and recorded.
    Ready,
    /// Teardown is recorded.
    Releasing,
    /// The outcome is unknown.
    Quarantined,
}

impl SessionPhase {
    /// Every phase.
    pub const ALL: [SessionPhase; 4] = [
        SessionPhase::Acquiring,
        SessionPhase::Ready,
        SessionPhase::Releasing,
        SessionPhase::Quarantined,
    ];

    /// Whether a session in this phase may move to `next`.
    pub const fn can_become(self, next: SessionPhase) -> bool {
        use SessionPhase::{Acquiring, Quarantined, Ready, Releasing};
        matches!(
            (self, next),
            (Acquiring, Ready | Releasing | Quarantined)
                | (Ready, Releasing | Quarantined)
                | (Releasing, Quarantined)
                | (Quarantined, Releasing | Ready)
        )
    }

    /// The phase's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            SessionPhase::Acquiring => "acquiring",
            SessionPhase::Ready => "ready",
            SessionPhase::Releasing => "releasing",
            SessionPhase::Quarantined => "quarantined",
        }
    }
}

/// A proved endpoint: what a session hands its mounts.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Endpoint {
    /// A real directory, opened without following a link.
    Directory { path: HostPath },
    /// A vhost-user socket with a virtio-fs binding, owned by the node's user.
    Socket { path: HostPath },
    /// A plain read-only file of the shape's size, which no teardown deletes.
    ScratchBase { path: HostPath, size_bytes: u64 },
    /// A loopback port of the node that only a node process reaches.
    NfsServer { port: u16 },
}

impl Endpoint {
    /// The endpoint's path, where it has one.
    pub fn path(&self) -> Option<&HostPath> {
        match self {
            Endpoint::Directory { path }
            | Endpoint::Socket { path }
            | Endpoint::ScratchBase { path, .. } => Some(path),
            Endpoint::NfsServer { .. } => None,
        }
    }
}

/// A session as the ledger holds it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionRecord {
    pub id: MountSessionId,
    pub identity: SessionIdentity,
    pub phase: SessionPhase,
    /// The proved endpoint, from `ready` on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<Endpoint>,
    /// The operation whose acquire the row records: a replay of it builds nothing, and its
    /// release ends no server of a later one.
    pub operation: OperationId,
    /// When the session was first acquired, Unix milliseconds.
    pub opened_at_ms: i64,
    /// Whether the session keeps a place of its provider's room: the sandbox that held it has
    /// ended, and the server is still to be released.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owes_place: bool,
    /// Why the session is quarantined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl SessionRecord {
    /// A session being acquired.
    pub fn acquiring(identity: SessionIdentity, operation: OperationId, now_ms: i64) -> Self {
        SessionRecord {
            id: identity.id(),
            identity,
            phase: SessionPhase::Acquiring,
            endpoint: None,
            operation,
            opened_at_ms: now_ms,
            owes_place: false,
            reason: None,
        }
    }

    /// The same session in `phase`.
    pub fn with_phase(&self, phase: SessionPhase) -> Self {
        SessionRecord {
            phase,
            reason: None,
            ..self.clone()
        }
    }

    /// The same session, quarantined for `reason`.
    pub fn quarantined(&self, reason: impl Into<String>) -> Self {
        SessionRecord {
            phase: SessionPhase::Quarantined,
            reason: Some(reason.into()),
            ..self.clone()
        }
    }

    /// The same session, ready at `endpoint`.
    pub fn ready(&self, endpoint: Endpoint) -> Self {
        SessionRecord {
            phase: SessionPhase::Ready,
            endpoint: Some(endpoint),
            owes_place: false,
            reason: None,
            ..self.clone()
        }
    }
}

/// The kind of session a source's mounts take.
pub const fn session_kind(source: SourceKind) -> Option<MountSessionKind> {
    match source {
        SourceKind::HostDirectory => Some(MountSessionKind::Exporter),
        SourceKind::ExternalSocket => Some(MountSessionKind::Socket),
        SourceKind::Ephemeral => Some(MountSessionKind::ScratchBase),
        SourceKind::Provider => Some(MountSessionKind::Provider),
        SourceKind::InBand => None,
    }
}

fn refuse<T>(path: &Path, reason: &'static str) -> Result<T> {
    EndpointSnafu {
        endpoint: path.display().to_string(),
        reason,
    }
    .fail()
}

/// Proves a directory endpoint: absolute, opened with `O_NOFOLLOW` and `O_DIRECTORY`, a real
/// directory.
pub fn prove_directory(path: &HostPath) -> Result<Endpoint> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let fd = match rustix::fs::open(path.as_path(), flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return refuse(path.as_path(), "no such directory"),
        Err(rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP) => {
            return refuse(path.as_path(), "not a real directory");
        }
        Err(_) => return refuse(path.as_path(), "the directory cannot be opened"),
    };
    let stat = rustix::fs::fstat(&fd).or_else(|_| refuse(path.as_path(), "cannot be observed"))?;
    if rustix::fs::FileType::from_raw_mode(stat.st_mode) != rustix::fs::FileType::Directory {
        return refuse(path.as_path(), "not a real directory");
    }
    Ok(Endpoint::Directory { path: path.clone() })
}

/// Proves a socket endpoint: an absolute path of at most 107 bytes, a socket, owned by the
/// node's user, not writable by the group or the world.
pub fn prove_socket(path: &HostPath) -> Result<Endpoint> {
    if path.as_str().len() > MAX_SOCKET_PATH_BYTES {
        return refuse(path.as_path(), "a socket path is at most 107 bytes");
    }
    let metadata = match fs::symlink_metadata(path.as_path()) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return refuse(path.as_path(), "no such socket");
        }
        Err(_) => return refuse(path.as_path(), "the socket cannot be observed"),
    };
    if !metadata.file_type().is_socket() {
        return refuse(path.as_path(), "not a socket");
    }
    if metadata.uid() != rustix::process::geteuid().as_raw() {
        return refuse(path.as_path(), "not owned by the node's user");
    }
    if metadata.permissions().mode() & 0o022 != 0 {
        return refuse(path.as_path(), "writable by the group or the world");
    }
    Ok(Endpoint::Socket { path: path.clone() })
}

/// Proves a scratch base: a plain read-only file of the shape's size.
pub fn prove_scratch_base(path: &HostPath, size_bytes: u64) -> Result<Endpoint> {
    let metadata = match fs::symlink_metadata(path.as_path()) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return refuse(path.as_path(), "no such scratch base");
        }
        Err(_) => return refuse(path.as_path(), "the scratch base cannot be observed"),
    };
    if !metadata.file_type().is_file() {
        return refuse(path.as_path(), "not a plain file");
    }
    if metadata.len() != size_bytes {
        return refuse(path.as_path(), "not of its shape's size");
    }
    if metadata.permissions().mode() & 0o222 != 0 {
        return refuse(path.as_path(), "writable");
    }
    Ok(Endpoint::ScratchBase {
        path: path.clone(),
        size_bytes,
    })
}

/// Proves an NFS server endpoint: a port of the node's loopback.
pub fn prove_nfs_server(port: u16) -> Result<Endpoint> {
    if port == 0 {
        return EndpointSnafu {
            endpoint: "an NFS server".to_string(),
            reason: "port 0 is no port",
        }
        .fail();
    }
    Ok(Endpoint::NfsServer { port })
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;

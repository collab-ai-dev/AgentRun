//! Mount session IDs: the node-local ledger keys of the host resources a mount provider hands
//! out, derived from what makes two mounts share one.

use std::fmt;
use std::str::FromStr;

use crate::error::{IdentityError, Refusal, Result, refuse};
use crate::hash::SharedHash;
use crate::names::TenantId;
use crate::sandbox::SandboxId;
use crate::uuid::text_serde;

const KIND: &str = "mount session ID";

/// The domain of every mount session ID's hash.
const DOMAIN: &str = "agentrun-mount-session";

/// The kind of a mount session; its prefix starts the session's ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MountSessionKind {
    /// A host directory, proved at construction (`dir-`).
    Directory,
    /// An external daemon's socket (`sock-`).
    Socket,
    /// The node's virtiofsd over a directory session (`exp-`).
    Exporter,
    /// A live mount provider's NFS server (`prov-`).
    Provider,
    /// The shared read-only base of a scratch disk shape (`base-`).
    ScratchBase,
}

impl MountSessionKind {
    /// Every kind.
    pub const ALL: [MountSessionKind; 5] = [
        MountSessionKind::Directory,
        MountSessionKind::Socket,
        MountSessionKind::Exporter,
        MountSessionKind::Provider,
        MountSessionKind::ScratchBase,
    ];

    /// The prefix of the kind's IDs.
    pub const fn prefix(self) -> &'static str {
        match self {
            MountSessionKind::Directory => "dir-",
            MountSessionKind::Socket => "sock-",
            MountSessionKind::Exporter => "exp-",
            MountSessionKind::Provider => "prov-",
            MountSessionKind::ScratchBase => "base-",
        }
    }

    /// The kind's text, the first field of its IDs' hash.
    pub const fn as_str(self) -> &'static str {
        match self {
            MountSessionKind::Directory => "directory",
            MountSessionKind::Socket => "socket",
            MountSessionKind::Exporter => "exporter",
            MountSessionKind::Provider => "provider",
            MountSessionKind::ScratchBase => "scratch_base",
        }
    }

    fn of_text(text: &str) -> Option<(MountSessionKind, &str)> {
        MountSessionKind::ALL
            .into_iter()
            .find_map(|kind| text.strip_prefix(kind.prefix()).map(|rest| (kind, rest)))
    }
}

/// What a live mount provider's session is made of: two mounts share its server only when every
/// field is equal. A writable mount names its holder, so two sandboxes never share its server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProviderSession<'a> {
    /// The provider's name.
    pub provider: &'a str,
    /// The provider's driver.
    pub driver: &'a str,
    /// The volume it serves.
    pub volume: &'a str,
    /// The subpath of the volume, if the mount names one.
    pub subpath: Option<&'a str>,
    /// The mount's access.
    pub access: &'a str,
    /// The credential's reference, if the mount names one.
    pub credential: Option<&'a str>,
    /// The tenant whose mounts may share the session.
    pub tenant: TenantId,
    /// The sandbox that holds a writable mount.
    pub holder: Option<SandboxId>,
}

/// A mount session's ID: its kind's prefix and the 64 lower-case hexadecimal digits of
/// `H("agentrun-mount-session", kind, fields...)`. An optional field is a one-byte presence
/// field (0 or 1) followed, when present, by the field. The ID is a node-local ledger key; it
/// never leaves the node.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MountSessionId(Box<str>);

impl MountSessionId {
    fn derive(kind: MountSessionKind, fields: impl FnOnce(SharedHash) -> SharedHash) -> Self {
        let digest = fields(SharedHash::new(DOMAIN).text(kind.as_str())).finish();
        MountSessionId(format!("{}{}", kind.prefix(), hex::encode(digest)).into())
    }

    /// A host directory's session: its path, the mount's access and the tenant.
    pub fn directory(path: &str, access: &str, tenant: TenantId) -> Self {
        MountSessionId::derive(MountSessionKind::Directory, |h| {
            h.text(path).text(access).bytes(tenant.as_ascii())
        })
    }

    /// An external daemon's socket's session: its path, the mount's access and the tenant.
    pub fn socket(path: &str, access: &str, tenant: TenantId) -> Self {
        MountSessionId::derive(MountSessionKind::Socket, |h| {
            h.text(path).text(access).bytes(tenant.as_ascii())
        })
    }

    /// The exporter's session over the directory session `inner`, with the mount's access and
    /// cache preset, for the one sandbox `holder` whose VM is its daemon's frontend: a daemon
    /// serves one vhost-user frontend, so two sandboxes share the directory session but never an
    /// exporter.
    pub fn exporter(inner: &MountSessionId, access: &str, cache: &str, holder: SandboxId) -> Self {
        let holder = holder.to_string();
        MountSessionId::derive(MountSessionKind::Exporter, |h| {
            h.text(inner.as_str())
                .text(access)
                .text(cache)
                .text(&holder)
        })
    }

    /// A live mount provider's session.
    pub fn provider(session: &ProviderSession<'_>) -> Self {
        let holder = session.holder.map(|holder| holder.to_string());
        MountSessionId::derive(MountSessionKind::Provider, |h| {
            h.text(session.provider)
                .text(session.driver)
                .text(session.volume)
                .optional(session.subpath.map(str::as_bytes))
                .text(session.access)
                .optional(session.credential.map(str::as_bytes))
                .bytes(session.tenant.as_ascii())
                .optional(holder.as_deref().map(str::as_bytes))
        })
    }

    /// The session of the base of a scratch disk shape: its filesystem and its size in bytes.
    pub fn scratch_base(fs: &str, size_bytes: u64) -> Self {
        MountSessionId::derive(MountSessionKind::ScratchBase, |h| {
            h.text(fs).u64(size_bytes)
        })
    }

    /// Parses a kind's prefix and 64 lower-case hexadecimal digits.
    pub fn parse(text: &str) -> Result<Self> {
        let Some((_, digest)) = MountSessionKind::of_text(text) else {
            return refuse(KIND, Refusal::InvalidFormat);
        };
        if digest.len() != 64 {
            return refuse(KIND, Refusal::InvalidLength);
        }
        if !digest
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        {
            return refuse(KIND, Refusal::InvalidCharacter);
        }
        Ok(MountSessionId(text.into()))
    }

    /// The ID's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The session's kind.
    pub fn kind(&self) -> MountSessionKind {
        // Every ID starts with a kind's prefix by construction.
        MountSessionKind::of_text(&self.0).map_or(MountSessionKind::Directory, |(kind, _)| kind)
    }
}

impl fmt::Display for MountSessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for MountSessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MountSessionId({})", self.0)
    }
}

impl FromStr for MountSessionId {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        MountSessionId::parse(text)
    }
}

text_serde!(MountSessionId);

#[cfg(test)]
#[path = "mount.test.rs"]
mod tests;

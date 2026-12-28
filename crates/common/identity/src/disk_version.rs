//! The ID of a disk version, `dv1-{sandbox}-{uuid}`.

use std::fmt;
use std::str::FromStr;

use crate::error::{IdentityError, Refusal, Result, refuse};
use crate::names::{NodeTag, TenantId};
use crate::sandbox::{SANDBOX_ID_LEN, SandboxId};
use crate::uuid::{Uuid, text_serde};

const KIND: &str = "disk version ID";

/// The length of a disk version ID: `3 + 1 + 47 + 1 + 32`.
pub const DISK_VERSION_ID_LEN: usize = 84;

/// The ID of one version of a sandbox's disks: `dv1-{sandbox}-{uuid}`. The sandbox comes first,
/// so all versions of a sandbox are one key range. The UUID is minted for each attempt and is
/// never derived from an idempotency key: a repeat is found by the journal's row and by the
/// record's digest, not by guessing the ID a key would give.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiskVersionId {
    sandbox: SandboxId,
    uuid: Uuid,
}

impl DiskVersionId {
    /// The ID of these parts.
    pub const fn new(sandbox: SandboxId, uuid: Uuid) -> Self {
        DiskVersionId { sandbox, uuid }
    }

    /// Parses a disk version ID: the prefix, then the sandbox ID and the UUID, split at the last
    /// hyphen. Nothing before or after.
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() != DISK_VERSION_ID_LEN {
            return refuse(KIND, Refusal::InvalidLength);
        }
        let Some(rest) = text.strip_prefix("dv1-") else {
            return refuse(KIND, Refusal::InvalidFormat);
        };
        let Some((sandbox, uuid)) = rest.rsplit_once('-') else {
            return refuse(KIND, Refusal::InvalidFormat);
        };
        if sandbox.len() != SANDBOX_ID_LEN {
            return refuse(KIND, Refusal::InvalidFormat);
        }
        Ok(DiskVersionId {
            sandbox: SandboxId::parse(sandbox)?,
            uuid: Uuid::parse_kind(KIND, uuid)?,
        })
    }

    /// The sandbox whose disks the version holds.
    pub const fn sandbox(&self) -> SandboxId {
        self.sandbox
    }

    /// The tenant that owns it.
    pub const fn tenant(&self) -> TenantId {
        self.sandbox.tenant()
    }

    /// The tag of the node where the sandbox was born: a routing hint, never an authority.
    pub const fn tag(&self) -> NodeTag {
        self.sandbox.tag()
    }

    /// The `{uuid}`: the attempt that took the version.
    pub const fn uuid(&self) -> Uuid {
        self.uuid
    }
}

impl fmt::Display for DiskVersionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "dv1-{}-{}", self.sandbox, self.uuid)
    }
}

impl fmt::Debug for DiskVersionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for DiskVersionId {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        DiskVersionId::parse(text)
    }
}

text_serde!(DiskVersionId);

#[cfg(test)]
#[path = "disk_version.test.rs"]
mod tests;

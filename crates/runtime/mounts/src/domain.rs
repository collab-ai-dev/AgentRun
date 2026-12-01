//! The mount domain: whose mounts may share a host session. It is never a declaration field: the
//! node mints it from the authenticated tenant, so no request can name another tenant's domain.

use std::fmt;

use agentrun_identity::{SandboxId, TenantId};
use serde::{Deserialize, Serialize};

/// The domain of a mount: two mounts share a session only where their domains are equal.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MountDomain(TenantId);

impl MountDomain {
    /// The domain of the authenticated tenant.
    pub const fn of_tenant(tenant: TenantId) -> Self {
        MountDomain(tenant)
    }

    /// The domain of a sandbox: its tenant's, which its ID carries.
    pub const fn of_sandbox(sandbox: &SandboxId) -> Self {
        MountDomain(sandbox.tenant())
    }

    /// The tenant the domain was minted from.
    pub const fn tenant(&self) -> TenantId {
        self.0
    }
}

impl fmt::Display for MountDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for MountDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MountDomain({})", self.0)
    }
}

#[cfg(test)]
#[path = "domain.test.rs"]
mod tests;

//! Attachments: one frozen declaration bound to one sandbox and to the session it holds. A
//! session's holders are the attachments that name it, counted, never stored.

use agentrun_identity::{MountSessionId, SandboxId};
use agentrun_vmm_ir::HostPath;
use serde::{Deserialize, Serialize};

use crate::declaration::{Declaration, MountName};
use crate::domain::MountDomain;
use crate::session::{Endpoint, SessionPhase};

/// An attachment's phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentPhase {
    /// The declaration is frozen; no VMM side effect.
    Prepared,
    /// The device is in the VM specification, or an attach call is issued.
    Armed,
    /// The guest proved the mount works.
    Active,
    /// The backend died under a live device; never remounted.
    Degraded,
    /// Teardown is recorded.
    Releasing,
    /// The outcome is unknown.
    Quarantined,
}

impl AttachmentPhase {
    /// Whether an attachment in this phase may move to `next`.
    pub const fn can_become(self, next: AttachmentPhase) -> bool {
        use AttachmentPhase::{Active, Armed, Degraded, Prepared, Quarantined, Releasing};
        matches!(
            (self, next),
            (Prepared, Armed | Releasing | Quarantined)
                | (Armed, Active | Degraded | Releasing | Quarantined)
                | (Active, Degraded | Releasing | Quarantined)
                | (Degraded, Armed | Releasing | Quarantined)
                | (Releasing, Quarantined)
                | (Quarantined, Releasing)
        )
    }

    /// Whether a VM may hold the attachment's device.
    pub const fn may_hold_device(self) -> bool {
        matches!(
            self,
            AttachmentPhase::Armed | AttachmentPhase::Active | AttachmentPhase::Degraded
        )
    }

    /// The phase's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            AttachmentPhase::Prepared => "prepared",
            AttachmentPhase::Armed => "armed",
            AttachmentPhase::Active => "active",
            AttachmentPhase::Degraded => "degraded",
            AttachmentPhase::Releasing => "releasing",
            AttachmentPhase::Quarantined => "quarantined",
        }
    }
}

/// How an attachment reaches its VM.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    /// A drive: the sandbox's delta over the shape's base.
    ScratchDisk { delta: HostPath, size_bytes: u64 },
    /// A filesystem device: its tag and the vhost-user socket.
    Filesystem { tag: String, socket: HostPath },
    /// An NFS export: the server's loopback port, which the admission forwards.
    LiveMount { server_port: u16 },
}

/// An attachment as the ledger holds it, keyed by (sandbox, mount) and indexed by session.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentRecord {
    pub sandbox: SandboxId,
    pub domain: MountDomain,
    /// The declaration, frozen when the row was written.
    pub declaration: Declaration,
    pub session: MountSessionId,
    pub phase: AttachmentPhase,
    /// The session's endpoint, recorded once acquired: a replayed acquire answers it and
    /// builds nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<Endpoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<Binding>,
    /// The per-sandbox files of the attachment, recorded before each is made; teardown
    /// deletes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<HostPath>,
}

impl AttachmentRecord {
    /// Whether a VM may use the mount over session `id`, which was `phase` until now. A session
    /// that no acquire finished serves none.
    pub fn stands_on(&self, id: &MountSessionId, phase: SessionPhase) -> bool {
        self.session == *id
            && self.phase.may_hold_device()
            && matches!(phase, SessionPhase::Ready | SessionPhase::Releasing)
    }

    /// A prepared row: the declaration frozen, nothing acquired.
    pub fn prepared(
        sandbox: SandboxId,
        domain: MountDomain,
        declaration: Declaration,
        session: MountSessionId,
    ) -> Self {
        AttachmentRecord {
            sandbox,
            domain,
            declaration,
            session,
            phase: AttachmentPhase::Prepared,
            endpoint: None,
            binding: None,
            files: Vec::new(),
        }
    }

    /// The mount's name.
    pub fn name(&self) -> &MountName {
        self.declaration.name()
    }

    /// The same row in `phase`.
    pub fn with_phase(&self, phase: AttachmentPhase) -> Self {
        AttachmentRecord {
            phase,
            ..self.clone()
        }
    }
}

#[cfg(test)]
#[path = "attachment.test.rs"]
mod tests;

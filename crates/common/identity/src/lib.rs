//! Every identity of AgentRun, defined once.
//!
//! Two parties that must name one thing alike derive the name; neither mints it alone. Every
//! derivation uses the shared hash ([`SharedHash`]) and one of the layouts [`v8`], [`v7`] and
//! [`keep`]. An identity has one spelling: every parser refuses every other spelling, and no
//! identity is case insensitive. A name carries no authority.
//!
//! The time in an identity is a time hint: it orders identities and keeps store keys local, and
//! no admission, retention, fencing or lateness decision reads it.

#![forbid(unsafe_code)]

mod artifact;
pub mod base36;
mod counters;
mod digest;
mod disk_version;
mod error;
mod hash;
pub mod link;
mod mount;
mod names;
mod operation;
mod sandbox;
mod uuid;

pub use artifact::{ArtifactId, ArtifactPurpose, AssignedName};
pub use counters::{
    Condemnation, ExecutionGeneration, ROSTER_COUNTER_BITS, ROSTER_EPOCH_UNIX_MS,
    ROSTER_FLOOR_AHEAD_MS, RosterSequence, RosterSequencer, Run, Tenancy,
};
pub use digest::{
    ChainIdentity, ContentDigest, DigestRoute, ObjectDigest, SemanticDigest, canon, request_digest,
};
pub use disk_version::{DISK_VERSION_ID_LEN, DiskVersionId};
pub use error::{IdentityError, Refusal, Result};
pub use hash::{SharedHash, follow_on, keep, v7, v8};
pub use mount::{MountSessionId, MountSessionKind, ProviderSession};
pub use names::{
    BackendId, BackendKind, NodeId, NodeTag, TemplateName, TemplateVersion, TenantId, TenantName,
    ToolsRelease, parse_u64_text,
};
pub use operation::{
    ArchiveAttemptId, CopyId, ExecutionId, InstanceId, InternalKill, OfferId, OperationId,
    OwnPauseCause, ProcessEpoch, RequestId, SchedulerInstanceId, WaitTicketId,
};
pub use sandbox::{SANDBOX_ID_LEN, SandboxId};
pub use uuid::Uuid;

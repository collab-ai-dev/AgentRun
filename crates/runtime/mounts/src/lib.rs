//! The mount plane: directories whose data lives outside a guest's root.
//!
//! - [`declaration`]: declarations, their snapshot policy and device profile, and the set of one
//!   start's mounts ([`MountSet`]); the mount domain ([`MountDomain`]) is minted from the
//!   authenticated tenant, never declared.
//! - [`support`]: what each backend serves, which start carries which mounts, the compatibility
//!   fingerprint of filesystem devices.
//! - [`slots`]: the binding of a create's live mounts to its version's mount slots.
//! - [`session`], [`provider`]: sessions, their identities and endpoints, and the providers
//!   that hand them out with five verbs.
//! - [`ledger`]: the mount ledger port the node store implements, and an in-memory ledger.
//! - [`exporter`]: the node-owned virtiofsd that serves a host directory.
//! - [`plane`]: the orchestrator: admission, the create flow, teardown, the pause and resume of
//!   live mounts; [`finish`]: the end of a release that failed; [`reconcile`]: reconciliation at
//!   start.
//! - [`scratch`]: scratch disks, their shared bases and per-sandbox deltas.
//! - [`live`]: live mounts: provider room, guest mount options, remount generations.
//! - [`capture`]: capture eligibility (`not_capturable` and its reasons).
//! - [`checkpoint`]: a checkpoint of a VM with live filesystems.
//!
//! Every step is recorded in the ledger before it acts, so a restart replays a half-done mount
//! or teardown. The plane owns no SQL and no VM's lifecycle.

#![forbid(unsafe_code)]

pub mod attachment;
pub mod capture;
pub mod checkpoint;
pub mod credential;
pub mod declaration;
mod domain;
mod error;
pub mod exporter;
pub mod finish;
pub mod ledger;
pub mod live;
mod metrics;
pub mod plane;
pub mod provider;
pub mod reconcile;
pub mod revive;
pub mod scratch;
pub mod session;
pub mod slots;
pub mod support;

#[cfg(test)]
mod test_support;

pub use attachment::{AttachmentPhase, AttachmentRecord, Binding};
pub use capture::{
    CaptureKind, KEEPS_THE_DISK, KeptVersions, LiveFsCapture, LiveMountFacts, NotCapturable,
    NotCapturableReason, Unattended, Verdict, versions_verdict,
};
pub use declaration::{
    CacheLookups, Declaration, DeclarationFields, LiveCache, MountName, MountSet, Source,
    SourceKind,
};
pub use domain::MountDomain;
pub use error::{CredentialFault, MountError, Result, UNRECONCILED_RETRY_AFTER};
pub use ledger::{LedgerResult, MemoryLedger, MountLedger};
pub use live::{LiveRoom, RemountGeneration};
pub use metrics::{METRICS, MountMetrics, ReconcileClass};
pub use plane::{
    AdmissionRequest, Admitted, ArmedMounts, GuestMountPlan, GuestScratch, MountPlane,
    PlaneSettings, Teardown,
};
pub use provider::{LiveProviderSpec, Provider, Providers};
pub use scratch::{ScratchBases, ScratchShape};
pub use session::{Endpoint, SessionIdentity, SessionPhase, SessionRecord};
pub use support::StartKind;

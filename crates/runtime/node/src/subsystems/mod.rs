//! The subsystems the engine drives through its primitives, each behind a trait its owner
//! implements: the guest agent link, the realization of a start (templates, disks and memory),
//! the native network, the mount plane, data-plane session activity and publication, and the
//! node's own implementations of them: the local disk chains and memory layers
//! ([`LocalAssembly`]), the network channel ([`NetPlane`]), the mount plane ([`PlaneMounts`]) and
//! the remote channel ([`RemoteChannel`]).
//!
//! A subsystem calls only the engine's primitives: nothing here names the restore path, an entry
//! point or recovery. The traits whose planes arrive at later milestones come with a type that
//! does nothing, which is what a node without that plane runs.

mod assembly;
mod guest;
mod link;
mod local;
mod mounts;
mod net;
mod planes;
mod published;
mod remote;
mod runs;

pub use assembly::{
    LaidOutRestore, LayeredMemory, PublishedDisk, ResolvedTemplate, RestoreMemory, StartAssembly,
    TemplateHooks,
};
pub use guest::{
    ApplicationRestart, CancelFlag, EnvironmentDelivery, EnvironmentMode, GuestAgent,
    GuestApplication, GuestEnvironment, GuestError, GuestTarget, HookOutcome, HookPoint,
};
pub use link::LinkedGuest;
pub use local::{
    HeldChains, HeldDrive, LocalAssembly, LocalSettings, MEMORY_BASE, MEMORY_WRITER, TemplateRecord,
};
pub use mounts::{PlaneMounts, StoreLedger};
pub use net::{
    FRAMEBUFFER, KeptLink, MOUSE, NetConnection, NetLink, NetPlane, NoLink, ResumeAnswer,
    SlotFacts, TABLET, route_of,
};
pub use planes::{
    ArchiveAnswer, ArchiveAttempt, ArchiveAuthority, EgressAdmission, LentNetwork, LiveMounts,
    MountPlane, MountRefusal, MountedLive, NetworkPlane, NoArchives, NoMounts, NoNetwork,
    NoPublication, NoSessions, Publication, ReplicaAnswer, ReplicaRound, SessionActivity,
};
pub use published::{KEPT_ROOT_BYTES, PublicationReads, PublishedCheckpoint, PublishedReader};
pub use remote::{
    ANSWER_BOUND, CANCEL_BOUND, NoRemote, RemoteChannel, RemoteFile, RemotePublication,
    RemoteStore, RootRead,
};
pub use runs::derive as derive_run_table;

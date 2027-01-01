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
mod backings;
pub(crate) mod chain_documents;
pub mod disk_import;
mod guest;
mod health;
mod link;
mod local;
mod lookups;
mod mounts;
mod net;
mod network_state;
mod planes;
mod published;
mod read_roots;
mod remote;
mod rounds;
mod run_tables;
mod runs;
pub(crate) mod served;
pub(crate) mod shared_work;

/// The discovery records the remote process states: its provider inventory and its interests.
pub use agentrun_node_channel::records::discovery::{
    INTERESTS_RECORD, INVENTORY_RECORD, Interest as RangeInterest, InterestsRecord,
    MAX_INVENTORY_VALID_SECS, ProviderInventoryRecord,
};
/// The records of reads from named peers the node sends.
pub use agentrun_node_channel::records::peer::{
    ImportLimits, MAX_SOURCE_ADDRESSES, NamedPeer, PeerImport, PeerImported, PeerSeed, SeedPeer,
    is_endpoint_id,
};
pub use assembly::{
    BootVersion, BootVersions, ChainWrites, HeldTemplate, KeptDevice, LaidOutRestore,
    LayeredMemory, PublishedDisk, RecordingImage, ResolvedTemplate, RestoreMemory, RunningClosure,
    SERVED_CLOSURE, ServedChain, ServedClosure, ServedDisk, ServedImage, StagedDelta,
    StartAssembly, TemplateHooks,
};
pub use backings::{
    BackingConnection, BackingHold, BackingKind, DeviceIncarnation, ExpectedVmm, OpenedMemory,
    OpenedRoot, PendingMemory, RemoteBackings, SentMemory, ServedBackings, ServedMemory,
    ServedRoot, records_dir,
};
pub use guest::{
    ApplicationRestart, CancelFlag, CommandEnd, EnvdInit, EnvdLaunch, EnvdSession, EnvdWatchEnd,
    EnvironmentDelivery, EnvironmentMode, GuestAgent, GuestApplication, GuestEnvironment,
    GuestError, GuestHello, GuestTarget, HeldLine, HookOutcome, HookPoint, HttpAnswer, ReadyParts,
    RestoreHello, ready_expectation,
};
pub use health::{BEAT, HUNG_AFTER, Health, MISSED_BEATS, RemoteHealth, UNANSWERED_HUNG};
pub use link::LinkedGuest;
pub use local::{
    HeadDisk, HeldChains, HeldDrive, LocalAssembly, LocalSettings, MEMORY_BASE, MEMORY_READS,
    MEMORY_WRITER, TemplateHead, TemplateHeadRecord, TemplateRecord, drive_reads_name,
    template_heads_dir,
};
pub(crate) use local::{kept_memory_reads, run_dir_name};
pub use mounts::{PlaneMounts, StoreLedger};
pub use net::{
    DrainedHook, Guests, KeptLink, NetConnection, NetLink, NetPlane, NoLink, ResumeAnswer,
    ResumeReply, SlotFacts, digest_bytes, export_entry, route_of,
};
pub use network_state::{
    AddressState, HeldSlotState, NetworkState, StockState, SweepPassState, SweepState, TakenSlots,
};
pub use planes::{
    ArchiveAnswer, ArchiveAttempt, ArchiveAuthority, CaptureUnmounts, Cut, EgressAdmission,
    EndedRun, ExportTableEntry, ExportTree, FailedCommit, HeldSlot, IdleHold, LentNetwork,
    LiveMounts, MountPlane, MountRefusal, MountedLive, NET_BEAT_BOUND, NET_GRACE, NativeGuest,
    NetworkPlane, NetworkTraffic, NoArchives, NoMounts, NoNetwork, NoPublication, NoSessions,
    PolicyEvidence, PolicyStep, PolicyTransfer, Publication, ReplicaAnswer, ReplicaRound,
    SessionActivity,
};
pub use planes::{EncodedRound, HandoffRound, RoundEncode, RoundFetched, StopEncode};
pub use published::{
    KEPT_ROOT_BYTES, PublicationReads, PublishedCheckpoint, PublishedReader, SEED_LIFE_SECS,
    seed_of,
};
pub use remote::{
    ANSWER_BOUND, BACKGROUND_BOUND, CANCEL_BOUND, FetchPurpose, FillTarget, Forgotten, NoRemote,
    OPEN_BOUND, RELEASE_BOUND, RemoteChannel, RemoteFile, RemotePublication, RemoteStore,
    RemoteWatch, RootRead, StatedObject, StoredObjects,
};
pub use rounds::{ROUND_MEMORY, RoundEncoder};
pub use runs::derive as derive_run_table;
pub use served::MemoryOpen;

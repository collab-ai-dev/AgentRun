//! The engine's metric families. The binary registers [`METRICS`] and [`PHASES`] with its
//! registry.
//!
//! [`PHASES`] times the phases of a create, a restore, a take and a kill: each operation is a
//! [`Timeline`], each phase a lap of it or a phase nested in one (a driver's steps, the agent's
//! parts of readiness), and a `perf` line of its parts where `perf=debug` is on.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_agent_link::{ServiceBound, Unready};
use agentrun_guest_wire::operations::{ReclaimResult, ReclaimStep};
use agentrun_launch::{HostObject, RefusalCode};
use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};
use agentrun_node_store::NodeState;
use agentrun_telemetry::{PhaseMetrics, PhaseTimer};
use agentrun_vmm_driver::{StartStep, StartSteps, VmUsage};

use crate::store_sizes::StoreLabel;
use crate::subsystems::{HookOutcome, HookPoint, ReadyParts};
use crate::usage_series::{SandboxUsage, UsageSeries};

/// A lane of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "lane")]
pub enum LaneLabel {
    /// Gets, queries and metrics.
    Reads,
    /// Kills, deletes, cancels and fences.
    Ends,
    /// Touches, patches, resizes and network policies.
    Mutations,
    /// Pauses, snapshots, fork sources and the pauses of moves.
    Captures,
    /// Everything that starts a guest.
    Starts,
    /// Work after an answer.
    Background,
    /// Takes of disk versions.
    Versions,
}

/// Whether the log tells a slow start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "line")]
pub enum SlowStartLine {
    /// One line tells it with its stages.
    Told,
    /// Too many were slow at once.
    LeftOut,
}

/// What the disk guard evicted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "kind")]
pub enum EvictedLabel {
    /// Decoded memory chains.
    FlatMemory,
    /// The filled parts of memory chains.
    MemoryParts,
    /// Entries of the chunk cache.
    SparseChunks,
    /// Objects filled whole, and what ended fills left staged.
    Hydrated,
    /// Disks laid out of a published closure.
    LaidDisks,
    /// Publications that landed.
    Published,
    /// The empty disks that scratch disks lie over.
    ScratchBases,
    /// Decoded images.
    Images,
    /// Checkpoints that an archive keeps too.
    KeptCopies,
}

/// Why a disk version left its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum VersionDropLabel {
    /// No rule of its sandbox held it any more.
    Rule,
    /// The versions were over their space.
    Space,
    /// Its end time passed.
    Expired,
    /// Its sandbox ended.
    Ended,
    /// Its tenant deleted it.
    Deleted,
    /// The host was reset: a file of before it may lack what its header says it has.
    HostReset,
}

/// Where a take of a disk version was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "at")]
pub enum VersionTakeAt {
    /// The call, or what the sandbox is.
    Request,
    /// The room of the sandbox's versions.
    Space,
    /// A disk has as many files as it can: the folds are behind, or cannot go into it.
    Chain,
    /// The guest did not write its file systems back.
    Guest,
    /// Another operation of the sandbox, or another run of it.
    Sandbox,
    /// The node's disk, or its database.
    Node,
    /// The cut: a request of the disk did not end.
    Cut,
    /// The record.
    Record,
}

/// A step of a take of a disk version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "step")]
pub enum VersionTakeStep {
    /// The guest writes its file systems back, and runs on.
    WriteBack,
    /// The wait for the sandbox's lock, and the open row.
    Journal,
    /// The cut of the disks.
    Cut,
    /// The files and the record of the version.
    Record,
    /// The whole time under the sandbox's lock.
    Lock,
}

/// How the upload of a disk version ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "end")]
pub enum VersionUploadEnd {
    /// The version is durable.
    Durable,
    /// Its tenant's quota has no room for it.
    OverQuota,
    /// A file of it is lost, or its content is refused.
    Failed,
    /// It was deleted, or its end time passed.
    Deleted,
}

/// How a call that tells the cell of disk versions ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "end")]
pub enum VersionReportEnd {
    /// The cell answered it.
    Answered,
    /// It had no answer: it is told again.
    Unanswered,
}

/// How the import of a disk version ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "end")]
pub enum VersionImportEnd {
    /// It was read from the origin.
    Fetched,
    /// It was copied from another data directory of the node.
    Copied,
    /// It was not made: the starts that waited for it are refused.
    Failed,
}

/// Which part of an upload of a disk version is tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "step")]
pub enum VersionUploadRetry {
    /// The encode.
    Encode,
    /// A send.
    Send,
    /// The cell gave no answer, a layer has no copy for now, or the disk has no room.
    Wait,
    /// Nothing helps before an operator acts.
    Operator,
}

/// A background loop of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "loop")]
pub enum BackgroundLoop {
    Sweep,
    OwnPause,
    Disk,
    Probe,
    Warm,
    Refill,
    Publish,
    Archives,
    Diagnostics,
    Replicas,
    VersionUpload,
    VersionIndex,
    Maintenance,
    Hydration,
    Networks,
    Encodes,
    Flat,
    Chore,
    Death,
    Envd,
    Settle,
    Finish,
    Meminfo,
}

/// Why a VMM's death ended its run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum DeathReason {
    /// The kernel's OOM killer acted in the VMM's leaf.
    OomKilled,
    /// The VMM exited on its own.
    VmmExited,
    /// A keeper ended it: the backing it read through ended or stopped answering.
    BackingLost,
}

/// The judgement of the remote process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum RemoteHealthLabel {
    /// No beat read yet.
    Unknown,
    /// It serves and presents devices.
    Serving,
    /// It recovers, or presents no device.
    NotServing,
    /// It stopped beating, or its shared state stalls.
    Hung,
    /// It ended.
    Down,
    /// It speaks another major version of the channel.
    OtherVersion,
}

/// How the sentry of a sandbox ended, as its guest's agent says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "kind")]
pub enum SentryEndLabel {
    /// Its code panicked.
    Panic,
    /// It made a call that its own filter refuses.
    RefusedCall,
    /// It met a memory or an instruction fault.
    Fault,
    /// The guest kernel or a program outside it killed it, for memory above all.
    Killed,
    /// The agent ended it, whose control connection had ended.
    Stopped,
    /// Any other end.
    Exit,
}

/// Why a keeper of the remote process's backings ended a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum BackingEnd {
    /// A device its backing reads through held requests and answered none for its limit.
    Hung,
    /// The backing ended.
    Ended,
    /// A serving replacement did not reopen it.
    NotReopened,
}

/// What one probe of a guest agent found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum CheckOutcome {
    /// The agent answered.
    Answered,
    /// The agent did not answer within the probe's bound.
    Missed,
}

/// What a startup build did not do, though its checkpoint is right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "short")]
pub enum StartupShort {
    /// It runs no reclaim: no sandbox of the checkpoint gives back a file page it no longer reads.
    NoReclaim,
    /// It gave back fewer free pages than it was asked for: the checkpoint is larger.
    PagesKept,
    /// What a first restore reads was not recorded: every cold restore of the checkpoint waits
    /// for each of its pages.
    NoFirstReads,
    /// The guest still read when the recording reached its bound: the list is longer than what
    /// a first restore needs.
    FirstReadsUnsettled,
}

/// Where a pushed startup checkpoint of the node's class stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum StartupFillState {
    /// Its lay-out is due.
    Wanted,
    /// Its lay-out runs.
    Laying,
    /// Laid out: its jobs are filled.
    Held,
    /// Held, and every flat form its ask names is settled.
    Ready,
    /// Not laid out, for a reason.
    Declined,
}

/// Where a pushed template target stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum TemplateTargetState {
    /// Its pull is due.
    Wanted,
    /// Its pull runs.
    Pulling,
    /// The node holds it.
    Held,
    /// Its last pull failed; it waits for its retry.
    Failed,
}

/// A stream of the node's facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "plane")]
pub enum FactPlane {
    /// An admin worker's or an API server's fact stream.
    Facts,
    /// A scheduler's placement channel.
    Placement,
}

/// What a state report holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "kind")]
pub enum ReportKind {
    /// The whole state.
    Full,
    /// What changed since the report before.
    Change,
}

/// Whether a write of a sandbox's row changed what the roster shows of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "visible")]
pub enum RosterWrite {
    /// Its entry changed: every stream is sent it.
    True,
    /// Nothing the roster shows changed: nothing is sent.
    False,
}

/// What on the node names an object it may still read. Every kind has its case in the tests of a
/// condemnation's claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "holder")]
pub enum Holder {
    /// A publication's record.
    Publication,
    /// A root-disk cut that is not finished.
    Cut,
    /// A rootfs head.
    Head,
    /// A VM that stands on devices of the remote process.
    Run,
    /// A checkpoint whose closure the remote process serves.
    Checkpoint,
    /// A decoded image.
    Image,
    /// The chain of a memory base that a checkpoint was published over lately.
    MemoryBase,
    /// A memory encode the node owes, or a checkpoint whose memory is the chain of one.
    MemoryEncode,
    /// A sandbox or a checkpoint whose guest mounts a toolkit, or a start that is about to.
    Toolkit,
    /// An import in custody.
    Custody,
    /// An import's kept entry.
    Import,
    /// A read of an origin that ran while the answer was gathered: a fetch, a fill, a decode, or
    /// the whole closure of a start.
    Read,
    /// A version of a disk that is at the origin, or on its way there.
    DiskVersion,
    /// A file of the node's own stores.
    File,
}

/// What a due reclaim of the publication store's objects waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum ReclaimWait {
    /// An encoder writes to the store.
    Encoding,
    /// A maintenance job runs, whose output no row names yet.
    Maintenance,
    /// A record that names what it holds does not read.
    Unreadable,
    /// The store or the node's records did not answer.
    Failed,
}

impl ReclaimWait {
    /// Every one.
    pub const ALL: [ReclaimWait; 4] = [
        ReclaimWait::Encoding,
        ReclaimWait::Maintenance,
        ReclaimWait::Unreadable,
        ReclaimWait::Failed,
    ];
}

/// How one round of a sandbox's replica ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ReplicaOutcome {
    /// The round captured a checkpoint of the guest.
    Captured,
    /// The guest was idle: the round captured nothing.
    Idle,
    /// The round's capture or publication failed.
    Failed,
    /// The cell committed the round's checkpoint as the replica.
    Committed,
    /// The cell refused the round's checkpoint: stale, superseded, or the sandbox gone.
    Refused,
}

/// Why a take found no warm stock to serve it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum NoWarmReason {
    /// The node holds no idle stock of the key.
    NoStock,
    /// The request's shape fits no stock of the key.
    Shape,
    /// The request's source policy fits no stock of the key.
    Source,
    /// The only idle stock of the key is held for another operation's offer.
    Held,
    /// The request's effective network does not hold on the node.
    Network,
    /// The stock picked ended before the take moved it, at every pick.
    Ended,
    /// The request's live mounts find no room with their providers.
    Mounts,
    /// The take found no capacity: its restart's place, or its frozen stock's restore.
    Capacity,
}

/// The state of a row the node counts: every state but the ended one, whose rows only keep an
/// end's reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum RowState {
    /// A boot is starting.
    Creating,
    /// A start from an artifact.
    Restoring,
    /// Idle warm stock.
    Warm,
    /// A guest the node vouches for.
    Running,
    /// An online capture with no children.
    Snapshotting,
    /// An online capture with children.
    Forking,
    /// A pause capture.
    Pausing,
    /// A sealed checkpoint on this node.
    Paused,
    /// An archive commit may have been sent.
    Archiving,
    /// A restore of the sandbox's own checkpoint.
    Resuming,
    /// A rollback is replacing the VM.
    RollingBack,
    /// A kill is ending the run.
    Killing,
    /// The node cannot prove that no VM runs under the row.
    Quarantined,
}

impl RowState {
    /// The counted state of a row in `state`; none for an ended row.
    pub fn of(state: NodeState) -> Option<Self> {
        Some(match state {
            NodeState::Creating => RowState::Creating,
            NodeState::Restoring => RowState::Restoring,
            NodeState::Warm => RowState::Warm,
            NodeState::Running => RowState::Running,
            NodeState::Snapshotting => RowState::Snapshotting,
            NodeState::Forking => RowState::Forking,
            NodeState::Pausing => RowState::Pausing,
            NodeState::Paused => RowState::Paused,
            NodeState::Archiving => RowState::Archiving,
            NodeState::Resuming => RowState::Resuming,
            NodeState::RollingBack => RowState::RollingBack,
            NodeState::Killing => RowState::Killing,
            NodeState::Quarantined => RowState::Quarantined,
            NodeState::Ended => return None,
        })
    }
}

/// Why the node refused a create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "code")]
pub enum CreateRefusal {
    /// No room: the ledger, host memory, the restore gate or a full data filesystem.
    CapacityUnavailable,
    /// The node cannot take the create now.
    NodeBusy,
    /// The node failed before admission.
    NodeFault,
    /// A constraint or the launch plan refuses the create here.
    NodeInfeasible,
    /// The admission fence is closed.
    NodeDraining,
    /// Warm stock would pass the warm ceiling.
    WarmCeiling,
    /// The snapshot the create restores is not ready.
    SnapshotNotReady,
    /// The request is malformed.
    InvalidRequest,
    /// The create was cancelled.
    CreateCancelled,
    /// The create's deadline passed.
    RequestDeadlineExceeded,
    /// Any other refusal: a shape no node of this kind fits, a stale name of the node, of the
    /// scheduler, the offer or the operation.
    Other,
}

impl From<RefusalCode> for CreateRefusal {
    fn from(code: RefusalCode) -> Self {
        match code {
            RefusalCode::CapacityUnavailable => CreateRefusal::CapacityUnavailable,
            RefusalCode::NodeBusy => CreateRefusal::NodeBusy,
            RefusalCode::NodeFault => CreateRefusal::NodeFault,
            RefusalCode::NodeInfeasible => CreateRefusal::NodeInfeasible,
            RefusalCode::NodeDraining => CreateRefusal::NodeDraining,
            RefusalCode::WarmCeiling => CreateRefusal::WarmCeiling,
            RefusalCode::SnapshotNotReady => CreateRefusal::SnapshotNotReady,
            RefusalCode::InvalidRequest => CreateRefusal::InvalidRequest,
            RefusalCode::CreateCancelled => CreateRefusal::CreateCancelled,
            RefusalCode::RequestDeadlineExceeded => CreateRefusal::RequestDeadlineExceeded,
            RefusalCode::StaticInfeasible
            | RefusalCode::CatalogIncompatible
            | RefusalCode::SenderMismatch
            | RefusalCode::StaleGeneration
            | RefusalCode::DuplicateConflict
            | RefusalCode::NodeIncarnationMismatch
            | RefusalCode::OfferInvalidOrExpired
            | RefusalCode::DiskVersionNotFound => CreateRefusal::Other,
        }
    }
}

/// Where the node read the document of a network policy it did not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "source")]
pub enum PolicyReadSource {
    /// The closure of the checkpoint a start restores: the inline policy its run was under.
    Closure,
    /// The cell, for a start: an inline policy the checkpoint's closure did not give.
    ControlPlane,
    /// The cell, for the tenant's catalog: a version its synchronization named.
    Catalog,
}

/// What a hydration job fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "kind")]
pub enum FilledKind {
    /// A memory chain's objects, or the hot part of one.
    Memory,
    /// A disk's layers, an image's, or a template that is pulled whole.
    Disk,
}

/// What woke the archives' loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "by")]
pub enum ArchiveWake {
    /// A seal, the end of a publication, of a step or of a sandbox, or an archive brought
    /// forward.
    Event,
    /// The time an archive was due, or the end of the loop's longest sleep.
    Timer,
    /// An archive found at its own look that its publication had ended: the event that tells it
    /// was missed, or the process restarted meanwhile.
    Missed,
}

/// What a restore maps as its guest's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "form")]
pub enum RestoredMemory {
    /// A flat image with the filled part of the chain's newer generations over it.
    ImagePart,
    /// A flat image with a device of the newer generations over it.
    ImagePartDevice,
    /// A flat image alone.
    Image,
    /// A device of a part alone.
    PartDevice,
    /// The checkpoint's layers over the device of its chain.
    LayersDevice,
    /// The device of its chain.
    Device,
    /// Nothing: a pager gives its guest each page of its chain.
    Paged,
    /// The checkpoint's layers over their base.
    Layers,
    /// The checkpoint's own memory file.
    File,
}

impl RestoredMemory {
    /// The form as a start's line names it.
    pub const fn text(self) -> &'static str {
        match self {
            RestoredMemory::ImagePart => "image+part",
            RestoredMemory::ImagePartDevice => "image+part-device",
            RestoredMemory::Image => "image",
            RestoredMemory::PartDevice => "part-device",
            RestoredMemory::LayersDevice => "layers+device",
            RestoredMemory::Device => "device",
            RestoredMemory::Paged => "paged",
            RestoredMemory::Layers => "layers",
            RestoredMemory::File => "file",
        }
    }
}

/// What a writable disk of a restore stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "form")]
pub enum RestoredDisk {
    /// The device of its chain.
    Device,
    /// The layers that the node holds, over the device of the chain below them.
    LayersDevice,
    /// The layers that the node holds, over an image.
    Layers,
    /// One flat image.
    Image,
}

/// How a delta ended that the rounds of a handoff filled at its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "end")]
pub enum RoundDiskEnd {
    /// The restore took it as the closure's disk.
    Used,
    /// It was removed: an import failed, the stop's chain did not extend it, or no restore came.
    Dropped,
}

/// What the target of a running handoff made of a round that its source offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "target")]
pub enum RoundOffer {
    /// It holds what the round names.
    Held,
    /// It refused the round, or could not be asked.
    Missed,
    /// It was still at work when the time of the round's call was over.
    Late,
}

/// Why a running handoff ended before its guest stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum HandoffUnstopped {
    /// Its rounds did not converge, and its plan aborts then.
    NotConverging,
    /// Its target did not take the last round.
    TargetFailed,
    /// The source could not take or keep what the stop needs.
    SourceFailed,
    /// The guest's `before_checkpoint` hook aborted, after the rounds.
    HookAborted,
}

/// How a publication sends the registered image that a disk stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "how")]
pub enum PublishedBase {
    /// Its layers are named, at the copies the origin holds, and not sent.
    Referenced,
    /// Encoded: the node was not told the image's chain.
    Untold,
    /// Encoded: the disk has another size than the image.
    Resized,
    /// Encoded: the node knows no copy of its layers.
    NoCopies,
    /// Encoded: its layers are at another origin than the node's, or the node has none.
    OtherOrigin,
    /// Encoded: its chain is so deep that a layer above it would be folded into it.
    Deep,
    /// Encoded after all: the origin no longer held a layer that the publication named.
    Lost,
}

/// A phase of a handoff at its source, while the guest is stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "phase")]
pub enum HandoffPhase {
    /// From the call that stops the guest to the order of its publication: its capture and its seal.
    Seal,
    /// The encode of what the last round left.
    Encode,
    /// The closure laid out for the target, or sent to the origin.
    Layout,
    /// The commit's call, the target's import within it.
    Commit,
}

/// Why the origin cannot give a toolkit image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "cause")]
pub enum ImageLoss {
    /// It holds no object under the image's copy.
    Missing,
    /// Its bytes are not the image's.
    Damaged,
}

/// How a fetch of a toolkit image ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ImageFetch {
    /// The node holds it.
    Held,
    /// It has not: the origin, the disk or the budget failed.
    Failed,
}

/// 10 edges from 10 ms to an hour.
pub const PUBLICATION_TURN_WAIT_EDGES: [f64; 10] = [
    0.01, 0.1, 1.0, 5.0, 15.0, 60.0, 180.0, 600.0, 1800.0, 3600.0,
];

/// 12 edges from 1 ms to 60 s.
pub const HANDOFF_PHASE_EDGES: [f64; 12] = [
    0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 5.0, 20.0, 60.0,
];

/// 10 edges from 5 ms, the exit of a small VMM, to 10 s.
pub const EXIT_RELEASE_EDGES: [f64; 10] =
    [0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 10.0];

/// 7 edges from a hundredth of what was held to all of it, in thousandths.
pub const WRITTEN_PERMILLE_EDGES: [f64; 7] = [10.0, 50.0, 100.0, 250.0, 500.0, 750.0, 1_000.0];

/// 9 edges from 256 bytes to the frame bound of 4 MiB.
pub const REPORT_BYTES_EDGES: [f64; 9] = [
    256.0,
    1_024.0,
    4_096.0,
    16_384.0,
    65_536.0,
    262_144.0,
    1_048_576.0,
    2_097_152.0,
    4_194_304.0,
];

/// A part of the time an SDK daemon takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "phase")]
pub enum EnvdPart {
    /// The guest's variables read for it.
    Defaults,
    /// Its metadata document given and its start asked for, until the node is attached to it.
    Launch,
    /// Its initialization, from the first try to its answer.
    Init,
    /// The wait for the word that nothing is left on its closed route.
    Drain,
    /// From the end of one daemon, as the node saw it, to the open route of the next.
    Outage,
}

/// What an SDK daemon is brought up for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "start")]
pub enum EnvdStart {
    /// A new sandbox, a fork child included.
    Create,
    /// A sandbox that comes back: a resume, a rollback, or a restore of its archive.
    Resume,
    /// Warm stock.
    Warm,
    /// The next daemon of a sandbox that runs.
    Replacement,
}

/// A part of the time an SDK daemon takes, at a kind of start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct EnvdTimed {
    /// The part.
    pub phase: EnvdPart,
    /// The start.
    pub start: EnvdStart,
}

/// Why the SDK route of a running sandbox closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum EnvdClosed {
    /// The daemon ended: its own exit, or its liveness ended it.
    Exited,
    /// The guest's kernel ended it for memory.
    OomKilled,
    /// It was gone when the node looked: it ended while nobody watched it.
    Gone,
    /// The start of its sandbox left it closed: it did not come up, or did not take the
    /// sandbox's variables.
    NotUp,
}

/// A host object that the admitted launches hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectLabel(pub HostObject);

impl LabelSet for ObjectLabel {
    const CARDINALITY: usize = HostObject::ALL.len();
    const NAMES: &'static [&'static str] = &["object"];

    fn index(&self) -> usize {
        self.0 as usize
    }

    fn value(series: usize, _label: usize) -> &'static str {
        HostObject::ALL
            .get(series)
            .map_or("", |object| object.as_str())
    }
}

/// How the node's ask for a hook ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum HookEnd {
    /// It ran, or the guest has none for the point.
    Ran,
    /// It failed or took too long, and the operation went on.
    Ignored,
    /// It failed or took too long, and the operation was given up for it.
    Aborted,
    /// The guest did not answer in time.
    Unanswered,
    /// The guest could not be asked.
    Unreached,
}

impl HookEnd {
    /// The label of a hook's run.
    pub fn of<E>(ran: &Result<HookOutcome, E>) -> Self {
        match ran {
            Ok(HookOutcome::Ran) => HookEnd::Ran,
            Ok(HookOutcome::Ignored) => HookEnd::Ignored,
            Ok(HookOutcome::Aborted { .. }) => HookEnd::Aborted,
            Ok(HookOutcome::Unanswered) => HookEnd::Unanswered,
            Err(_) => HookEnd::Unreached,
        }
    }
}

/// Why a guest was not ready within its start's time, by the last connection to its agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "cause")]
pub enum UnreadyLabel {
    /// The VMM has no vsock socket.
    NoSocket,
    /// The VMM did not open the agent's port: nobody listens there.
    VmmRefused,
    /// The guest took the connection and said nothing.
    Silent,
    /// The connection ended before the agent was ready.
    Closed,
    /// The agent refused, or answered as another guest than the one expected.
    Refused,
    /// The agent sent what the wire does not hold.
    Wire,
}

impl From<Unready> for UnreadyLabel {
    fn from(cause: Unready) -> Self {
        match cause {
            Unready::NoSocket => UnreadyLabel::NoSocket,
            Unready::VmmRefused => UnreadyLabel::VmmRefused,
            Unready::Silent => UnreadyLabel::Silent,
            Unready::Closed => UnreadyLabel::Closed,
            Unready::Refused => UnreadyLabel::Refused,
            Unready::Wire => UnreadyLabel::Wire,
        }
    }
}

/// The point of a hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "point")]
pub enum HookAt {
    /// Before a capture.
    BeforeCheckpoint,
    /// After a restore.
    AfterRestore,
    /// On a source whose capture went on with it running.
    SourceResumed,
}

impl From<HookPoint> for HookAt {
    fn from(point: HookPoint) -> Self {
        match point {
            HookPoint::BeforeCheckpoint => HookAt::BeforeCheckpoint,
            HookPoint::AfterRestore => HookAt::AfterRestore,
            HookPoint::SourceResumed => HookAt::SourceResumed,
        }
    }
}

/// One hook's run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct HookRun {
    /// Where it ran.
    pub point: HookAt,
    /// How it ended.
    pub outcome: HookEnd,
}

/// A step of a guest before its capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "step")]
pub enum CaptureStepOf {
    /// Its filesystems were written back.
    Sync,
    /// Its clean page cache was dropped.
    DropCaches,
    /// Its free memory was gathered into whole blocks.
    CompactMemory,
    /// The free blocks of its disks were discarded.
    Fstrim,
    /// Its reclaim was held until the restore.
    StopReclaim,
}

/// How a step of a guest before its capture ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum CaptureStepEnd {
    /// It ended within its budget.
    Ran,
    /// Its budget ran out.
    TimedOut,
    /// The guest's kernel cannot do it.
    Unsupported,
    /// The guest's kernel refused it.
    Failed,
    /// The guest's agent gave no answer.
    Unanswered,
}

/// One step of a guest before its capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct CaptureStep {
    /// The step.
    pub step: CaptureStepOf,
    /// How it ended.
    pub outcome: CaptureStepEnd,
}

impl CaptureStep {
    /// The labels of `step`, which the guest says ended as `outcome`; `None`: it said nothing.
    pub fn of(step: ReclaimStep, outcome: Option<ReclaimResult>) -> CaptureStep {
        CaptureStep {
            step: match step {
                ReclaimStep::Sync => CaptureStepOf::Sync,
                ReclaimStep::DropCaches => CaptureStepOf::DropCaches,
                ReclaimStep::CompactMemory => CaptureStepOf::CompactMemory,
                ReclaimStep::Fstrim => CaptureStepOf::Fstrim,
                ReclaimStep::StopReclaim => CaptureStepOf::StopReclaim,
            },
            outcome: match outcome {
                Some(ReclaimResult::Ran) => CaptureStepEnd::Ran,
                Some(ReclaimResult::TimedOut) => CaptureStepEnd::TimedOut,
                Some(ReclaimResult::Unsupported) => CaptureStepEnd::Unsupported,
                Some(ReclaimResult::Failed) => CaptureStepEnd::Failed,
                None => CaptureStepEnd::Unanswered,
            },
        }
    }
}

/// How an ask of a guest for its diagnostics ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum DrainEnd {
    /// It answered.
    Answered,
    /// It did not, or its answer could not be kept.
    Failed,
}

/// 12 edges from 250 µs to 30 s.
pub const ENVD_PHASE_EDGES: [f64; 12] = [
    0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.05, 0.25, 1.0, 5.0, 10.0, 30.0,
];

/// 10 edges from a quarter of a second to ten minutes.
pub const VERSION_IMPORT_EDGES: [f64; 10] =
    [0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 180.0, 600.0];

/// 10 edges from 10 ms to two minutes.
pub const IMAGE_DECODE_EDGES: [f64; 10] = [0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 10.0, 30.0, 120.0];

/// 12 edges from 250 µs to a minute.
pub const VERSION_TAKE_EDGES: [f64; 12] = [
    0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.025, 0.1, 0.5, 2.5, 10.0, 60.0,
];

/// 12 edges from a millisecond to the longest that a hook may take.
pub const HOOK_EDGES: [f64; 12] = [
    0.001, 0.005, 0.025, 0.1, 0.25, 0.5, 1.0, 5.0, 10.0, 30.0, 60.0, 600.0,
];

/// 10 edges from 250 µs to a check's bound.
pub const AGENT_CHECK_EDGES: [f64; 10] = [
    0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.05, 0.25, 1.0, 5.0,
];

/// 14 edges from 10 µs to 10 s.
pub const LANE_WAIT_EDGES: [f64; 14] = [
    0.000_01, 0.000_025, 0.000_05, 0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.01, 0.05, 0.25,
    1.0, 2.5, 10.0,
];

/// The engine's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct EngineMetrics {
    /// Each lane's bound.
    pub lane_limit: Gauge<LaneLabel, { LaneLabel::CARDINALITY }>,
    /// The calls each lane runs.
    pub lane_running: Gauge<LaneLabel, { LaneLabel::CARDINALITY }>,
    /// The calls waiting for a place of each lane.
    pub lane_waiting: Gauge<LaneLabel, { LaneLabel::CARDINALITY }>,
    /// Each call's wait for its lane.
    #[metric(buckets = LANE_WAIT_EDGES)]
    pub lane_wait_seconds: Histogram<14, LaneLabel, { LaneLabel::CARDINALITY }>,
    /// The stores of disk versions that this process has open.
    pub disk_version_stores: Gauge,
    /// Disk versions recorded.
    pub disk_versions_taken_total: Counter,
    /// Takes of disk versions that recorded none, by where they were refused.
    pub disk_version_takes_refused_total: Counter<VersionTakeAt, { VersionTakeAt::CARDINALITY }>,
    /// How long each step of a take took.
    #[metric(buckets = VERSION_TAKE_EDGES)]
    pub disk_version_take_step_seconds:
        Histogram<12, VersionTakeStep, { VersionTakeStep::CARDINALITY }>,
    /// Bytes of the files that takes of disk versions sealed.
    pub disk_version_sealed_bytes_total: Counter,
    /// Bytes that folds of disk versions wrote: something is folded twice where they are many
    /// times what was sealed.
    pub disk_version_folded_bytes_total: Counter,
    /// Bytes of files that a fold replaced and that a running VMM still reads: no sandbox is
    /// charged for them.
    pub disk_version_replaced_bytes: Gauge,
    /// Guests that a cut of two disks may have left stopped, which the sweep runs again.
    pub stopped_guests: Gauge,
    /// Disk versions that left the node, by why: whether tenants lose versions to the space.
    pub disk_versions_dropped_total: Counter<VersionDropLabel, { VersionDropLabel::CARDINALITY }>,
    /// Folds that a compaction of disk versions placed.
    pub disk_version_folds_total: Counter,
    /// Bytes that sealed files of disk versions had on the disk, never wrote and gave back.
    pub disk_version_given_back_bytes_total: Counter,
    /// The stores of disk versions that wait for a turn of their compaction.
    pub disk_version_compactions_waiting: Gauge,
    /// How long the first of them has waited: one thread is too few where this grows.
    pub disk_version_compaction_oldest_seconds: Gauge,
    /// Files that name objects of disk versions at the origin and cannot be read: until there is
    /// none, this node answers no claim, and the origin's collector takes nothing.
    pub disk_version_documents_unreadable: Gauge,
    /// Disk versions that wait for the origin.
    pub disk_version_uploads_waiting: Gauge,
    /// How long ago the oldest of them was taken.
    pub disk_version_upload_oldest_seconds: Gauge,
    /// Uploads of disk versions that ended, by how.
    pub disk_version_uploads_ended_total:
        Counter<VersionUploadEnd, { VersionUploadEnd::CARDINALITY }>,
    /// Turns of uploads that failed and come again, by the part that failed.
    pub disk_version_upload_retries_total:
        Counter<VersionUploadRetry, { VersionUploadRetry::CARDINALITY }>,
    /// Disk versions brought to where a start needs them, by how that ended.
    pub disk_version_imports_ended_total:
        Counter<VersionImportEnd, { VersionImportEnd::CARDINALITY }>,
    /// How long each of them took, whoever waited.
    #[metric(buckets = VERSION_IMPORT_EDGES)]
    pub disk_version_import_seconds: Histogram<10>,
    /// The sandboxes whose disk versions changed and that the cell is not told of yet.
    pub disk_version_lists_waiting: Gauge,
    /// How long ago the oldest change came that the cell has not said it knows.
    pub disk_version_list_oldest_seconds: Gauge,
    /// Calls that told the cell of disk versions, by how they ended.
    pub disk_version_reports_total: Counter<VersionReportEnd, { VersionReportEnd::CARDINALITY }>,
    /// Sandboxes whose versions the cell asked for whole: after a restart it has some otherwise,
    /// and while both run that is rare.
    pub disk_version_lists_asked_whole_total: Counter,
    /// The rows the node holds, by state; ended rows are not counted.
    pub sandboxes: Gauge<RowState, { RowState::CARDINALITY }>,
    /// Writes of sandbox rows, by whether the roster shows them.
    pub node_roster_writes_total: Counter<RosterWrite, { RosterWrite::CARDINALITY }>,
    /// Times a stream had given every tenant or warm key number it has and began its
    /// dictionaries again with a full message.
    pub stream_dictionary_restarts_total: Counter<FactPlane, { FactPlane::CARDINALITY }>,
    /// The size of each state report before it is deflated.
    #[metric(buckets = REPORT_BYTES_EDGES)]
    pub stream_report_bytes: Histogram<9, ReportKind, { ReportKind::CARDINALITY }>,
    /// Startup builds whose guest did less than it was asked for, by what it did not do.
    pub startup_builds_short_total: Counter<StartupShort, { StartupShort::CARDINALITY }>,
    /// Creates the node refused, by code: placed ones, and those of its own routes.
    pub create_refusals_total: Counter<CreateRefusal, { CreateRefusal::CARDINALITY }>,
    /// The restore gate's bound.
    pub restores_limit: Gauge,
    /// The restores the gate holds, running or waiting for a place of the starts lane.
    pub restores_held: Gauge,
    /// The most restores the gate held at once.
    pub restores_held_peak: Gauge,
    /// Fork children waiting in the restore gate for a place.
    pub restores_waiting: Gauge,
    /// Restores the gate refused.
    pub restores_refused_total: Counter,
    /// Restores whose memory device, opened beside their disks, was not the one their layout
    /// maps: the early one was closed and the right one opened.
    pub memory_open_reopened_total: Counter,
    /// The sandboxes whose recovery told nothing since the restart: each is recovered again.
    pub sandboxes_unheld: Gauge,
    /// The adopted sandboxes whose guest has not answered since the restart.
    pub sandboxes_unsettled: Gauge,
    /// The sandboxes with an operation that the restart interrupted and that is not finished.
    pub sandboxes_unfinished: Gauge,
    /// The times the whole recovery waited for a call that told nothing.
    pub recovery_waits_total: Counter,
    /// VMMs that a start left before it named them, ended by the next.
    pub nameless_vmms_ended_total: Counter,
    /// Runs a VMM's death ended, by reason.
    pub vmm_deaths_total: Counter<DeathReason, { DeathReason::CARDINALITY }>,
    /// Running rows that a sweep found with no VMM and no operation on them, ended by it.
    pub runs_without_vmm_total: Counter,
    /// Sentries of sandboxes that ended and took the SDK daemon with them, by how.
    pub sentry_ends_total: Counter<SentryEndLabel, { SentryEndLabel::CARDINALITY }>,
    /// Panics of a sentry at a place where another sandbox's panicked within the hour.
    pub sentry_panics_again_total: Counter,
    /// Turns of the background loops that panicked, by loop.
    pub background_panics_total: Counter<BackgroundLoop, { BackgroundLoop::CARDINALITY }>,
    /// Runs a keeper of the remote process's backings ended, by why.
    pub backing_ends_total: Counter<BackingEnd, { BackingEnd::CARDINALITY }>,
    /// The longest a device of the remote process has held requests without answering one, as
    /// of the keepers' last pass.
    pub backing_oldest_unanswered_seconds: Gauge,
    /// Probes of guest agents, by outcome.
    pub agent_checks_total: Counter<CheckOutcome, { CheckOutcome::CARDINALITY }>,
    /// The time that an agent took to answer its check.
    #[metric(buckets = AGENT_CHECK_EDGES)]
    pub agent_check_seconds: Histogram<10>,
    /// Running guests whose agent is reported unresponsive.
    pub agents_unresponsive: Gauge,
    /// Running sandboxes whose guest lacks a live mount, a scratch disk or its exports: the node
    /// tries again.
    pub runs_without_mounts: Gauge,
    /// The parts of the time the SDK daemons take, by what they are brought up for.
    #[metric(buckets = ENVD_PHASE_EDGES)]
    pub envd_phase_seconds: Histogram<12, EnvdTimed, { EnvdTimed::CARDINALITY }>,
    /// SDK routes of running sandboxes that closed, by reason: each has its daemon replaced.
    pub envd_routes_closed_total: Counter<EnvdClosed, { EnvdClosed::CARDINALITY }>,
    /// Starts of SDK daemons asked of guests, repeated ones included.
    pub envd_starts_total: Counter,
    /// Initializations posted to SDK daemons, repeated ones included.
    pub envd_init_tries_total: Counter,
    /// Looks at a closed SDK route whose owner had not said in time that nothing is left on it.
    pub envd_drains_late_total: Counter,
    /// Running sandboxes whose SDK route is closed: they have no SDK.
    pub envd_routes_closed: Gauge,
    /// How long the longest of them has been closed, as this process saw it.
    pub envd_route_closed_oldest_seconds: Gauge,
    /// The memory that each restore mapped, by its form.
    pub restore_memory_total: Counter<RestoredMemory, { RestoredMemory::CARDINALITY }>,
    /// The writable disks that restores laid out, by what each stands on.
    pub restore_disks_total: Counter<RestoredDisk, { RestoredDisk::CARDINALITY }>,
    /// Boots over the devices that serve a template which the node did not hold whole.
    pub served_boots_total: Counter,
    /// Flat images made of a template's layers: one for each image, however many starts wait.
    pub images_decoded_total: Counter,
    /// How long each took to decode, without the fetch of its layers.
    #[metric(buckets = IMAGE_DECODE_EDGES)]
    pub image_decode_seconds: Histogram<10>,
    /// Decoded images that nothing wanted, taken by the disk guard.
    pub decoded_images_evicted_total: Counter,
    /// How long the deletion of objects that nothing names has been due and could not run, by
    /// what it waits on now.
    pub object_reclaim_waits_seconds: Gauge<ReclaimWait, { ReclaimWait::CARDINALITY }>,
    /// Steps asked of guests before their captures (a sync, the drop of the page cache), by step and
    /// by how each ended.
    pub capture_steps_total: Counter<CaptureStep, { CaptureStep::CARDINALITY }>,
    /// Pauses whose checkpoint was not recorded: their guests were given their pages and disks
    /// back.
    pub pauses_taken_back_total: Counter,
    /// The bytes of guest memory that pauses held on the node's disks before they stopped their
    /// guests: each guest's whole memory.
    pub pause_memory_reserved_bytes_total: Counter,
    /// The bytes of guest memory that those pauses wrote.
    pub pause_memory_written_bytes_total: Counter,
    /// What each of them wrote of the memory it held, in thousandths.
    #[metric(buckets = WRITTEN_PERMILLE_EDGES)]
    pub pause_memory_written_permille: Histogram<7>,
    /// How long the room of a run that ended or was paused stayed with its VMM: from the commit of
    /// the end to the VMM's exit. A create that takes the place of another waits that long.
    #[metric(buckets = EXIT_RELEASE_EDGES)]
    pub exit_release_seconds: Histogram<10>,
    /// Pauses refused with their guests running, since a disk had no room for what they may write.
    pub pauses_without_room_total: Counter,
    /// Own pauses that failed and wait for a retry.
    pub own_pause_failures_total: Counter,
    /// Own pauses waiting for their retry.
    pub own_pause_waiting: Gauge,
    /// How long the own pause that is due the longest, waiting or running, has been due at the last
    /// pass of the sweep.
    pub own_pause_overdue_seconds: Gauge,
    /// Passes over the unclaimed checkpoints that were not whole, since a claim or a directory did
    /// not read.
    pub orphan_sweeps_incomplete_total: Counter,
    /// How long ago the last whole pass over the unclaimed checkpoints ended, from the process's
    /// start where none has.
    pub orphan_sweep_age_seconds: Gauge,
    /// Wakes of the archives' loop, by what woke it.
    pub archive_wakes_total: Counter<ArchiveWake, { ArchiveWake::CARDINALITY }>,
    /// Commits of a published root refused for copies a condemnation took.
    pub publication_stale_copies_total: Counter,
    /// Checkpoints not published since a disk's writes could not go with them.
    pub publication_disks_refused_total: Counter,
    /// Registered images under the disks of publications, by how each is sent.
    pub publication_bases_total: Counter<PublishedBase, { PublishedBase::CARDINALITY }>,
    /// The deltas that the rounds of inbound handoffs filled, by how each ended.
    pub handoff_disks_total: Counter<RoundDiskEnd, { RoundDiskEnd::CARDINALITY }>,
    /// The rounds that running handoffs offered to their targets, by what became of each.
    pub handoff_rounds_total: Counter<RoundOffer, { RoundOffer::CARDINALITY }>,
    /// Running handoffs that ended before their guest stopped.
    pub handoffs_unstopped_total: Counter<HandoffUnstopped, { HandoffUnstopped::CARDINALITY }>,
    /// The phases of a handoff at its source, each while the guest is stopped.
    #[metric(buckets = HANDOFF_PHASE_EDGES)]
    pub handoff_phase_seconds: Histogram<12, HandoffPhase, { HandoffPhase::CARDINALITY }>,
    /// From when a publication's job was due to when it began a turn.
    #[metric(buckets = PUBLICATION_TURN_WAIT_EDGES)]
    pub publication_turn_wait_seconds: Histogram<10>,
    /// Replica rounds, by how each ended.
    pub replica_rounds_total: Counter<ReplicaOutcome, { ReplicaOutcome::CARDINALITY }>,
    /// Replica rounds that began more than one period after they were due.
    pub replica_rounds_late_total: Counter,
    /// The age of the oldest replica of a guest that did something since: 0 where every busy
    /// guest's replica is current.
    pub replica_age_seconds: Gauge,
    /// VMMs that were killed and have not exited yet: each holds the memory and the host objects
    /// of its launch.
    pub launch_release_waiting: Gauge,
    /// How long the one of them that was killed first has not exited.
    pub launch_release_oldest_wait_seconds: Gauge,
    /// VMMs that exited later than the kill exit bound after their kill.
    pub launch_release_slow_exits_total: Counter,
    /// The host objects that the admitted launches hold.
    pub launch_committed: Gauge<ObjectLabel, { ObjectLabel::CARDINALITY }>,
    /// The host memory that the latest reading found available.
    pub host_memory_available_bytes: Gauge,
    /// The host memory that starts reserve until their guests have touched it.
    pub host_memory_reserved_bytes: Gauge,
    /// The logical CPUs of the host that are on.
    pub host_cpus: Gauge,
    /// How many of them ran something over the last 10 s, in thousandths of a CPU.
    pub host_cpus_busy: Gauge,
    /// The CPU time of every VMM of the node together, those that ended included.
    #[metric(scale = 1_000_000)]
    pub vmm_cpu_seconds_total: Counter,
    /// The memory that every VMM of the node uses together.
    pub vmm_memory_bytes: Gauge,
    /// Guests that were not ready within their start's time, by what the last connection to
    /// their agent met.
    pub guest_ready_failures_total: Counter<UnreadyLabel, { UnreadyLabel::CARDINALITY }>,
    /// Hooks asked of guests, by point and by how each ended.
    pub hook_runs_total: Counter<HookRun, { HookRun::CARDINALITY }>,
    /// The time that a guest took to answer for a hook, by point.
    #[metric(buckets = HOOK_EDGES)]
    pub hook_seconds: Histogram<12, HookAt, { HookAt::CARDINALITY }>,
    /// Guests asked for the diagnostics they recorded.
    pub diagnostics_drains_total: Counter<DrainEnd, { DrainEnd::CARDINALITY }>,
    /// Samples of guests' diagnostics handed to the writer.
    pub diagnostics_samples_total: Counter,
    /// Answers of guests that the writer's full queue refused: the guest offers them again.
    pub diagnostics_batches_refused_total: Counter,
    /// Launches admitted on the launch ledger.
    pub launch_plans: Gauge,
    /// 1 while the remote process serves, judged by its beats; 0 otherwise.
    pub remote_up: Gauge,
    /// 1 for the judgement of the remote process that holds now.
    pub remote_health: Gauge<RemoteHealthLabel, { RemoteHealthLabel::CARDINALITY }>,
    /// 1 while the network process serves, judged by its beats; 0 otherwise.
    pub net_up: Gauge,
    /// 1 while the node reports its traffic degraded: its mark epoch is retiring, or its
    /// network process has not served for its grace.
    pub net_traffic_degraded: Gauge,
    /// Documents of network policies the node did not hold and read, by where from.
    pub network_policy_content_reads_total:
        Counter<PolicyReadSource, { PolicyReadSource::CARDINALITY }>,
    /// Answers of a policy sync that were refused as a whole: they contradict themselves or what
    /// the node holds. The node keeps its catalog and asks again.
    pub network_policy_syncs_refused_total: Counter,
    /// 1 while the node cannot answer a condemnation, since a record of what it holds does not
    /// read: the collector waits for it, and the log names the record.
    pub condemnation_holders_unreadable: Gauge,
    /// The candidates the node claimed, each by the first holder that names it.
    pub condemnation_claims_total: Counter<Holder, { Holder::CARDINALITY }>,
    /// Collector condemnations the node holds.
    pub condemnations_held: Gauge,
    /// Reads of a copy an enforced condemnation took that the node refused itself.
    pub condemned_reads_refused_total: Counter,
    /// Reads that named a copy a delivered condemnation took, in `observe` and `enforce`: the
    /// node had not claimed it.
    pub condemned_object_touches_total: Counter,
    /// Toolkit images a start needed that the origin cannot give any more.
    pub toolkit_images_lost_total: Counter<ImageLoss, { ImageLoss::CARDINALITY }>,
    /// The fetches of toolkit images the node lacked, from the first byte asked to the image
    /// checked and kept, by how they ended.
    #[metric(buckets = HANDOFF_PHASE_EDGES)]
    pub toolkit_fetch_seconds: Histogram<12, ImageFetch, { ImageFetch::CARDINALITY }>,
    /// The bytes of the images those fetches brought.
    pub toolkit_fetched_bytes_total: Counter,
    /// The bytes captures' trims had their guests discard.
    pub capture_trim_bytes_total: Counter,
    /// Captures whose disk others read block for block, before which the guest did not sweep every
    /// free extent.
    pub capture_sweeps_unfinished_total: Counter,
    /// Captures' trims the guest did not run to their end (out of budget, unsupported, failed).
    pub capture_trims_unfinished_total: Counter,
    /// Captures' trims the guest did not answer.
    pub capture_trims_failed_total: Counter,
    /// Captures that took the trim that ran already for their own.
    pub capture_trims_joined_total: Counter,
    /// The disk's pressure: 0 normal, 1 elevated, 2 high, 3 critical.
    pub disk_pressure: Gauge,
    /// The disk's reading, in millionths used.
    pub disk_used_ppm: Gauge,
    /// The free inodes of the data directory that has the fewest: a chain is many small files,
    /// and a file system without inodes is full with room to spare.
    pub data_dir_free_inodes: Gauge,
    /// The checkpoints of moved sandboxes that this node keeps until the sandbox runs elsewhere.
    pub handoff_exports_held: Gauge,
    /// What each of the node's stores holds of the disks, once a walk has seen all of it.
    pub node_store_bytes: Gauge<StoreLabel, { StoreLabel::CARDINALITY }>,
    /// What the entries of the chunk cache that readers held occupied when the disk guard last asked
    /// the cache for room: it cannot free these.
    pub sparse_held_bytes: Gauge,
    /// The bytes the disk guard evicted, by what they were.
    pub disk_evicted_bytes_total: Counter<EvictedLabel, { EvictedLabel::CARDINALITY }>,
    /// Delayed archives the disk's relief brought forward.
    pub disk_archived_early_total: Counter,
    /// Pauses the disk's relief deleted, frozen stock included.
    pub disk_paused_deleted_total: Counter,
    /// The bytes of the pauses the disk's relief deleted.
    pub disk_paused_deleted_bytes_total: Counter,
    /// The bytes that the running sandboxes hold of the node's disks, each file with one name
    /// alone, as each was last looked at.
    pub sandbox_host_bytes: Gauge,
    /// The bytes of the one of them that holds the most.
    pub sandbox_host_bytes_largest: Gauge,
    /// Leases of flat memory images held by executions that map them.
    pub flat_memory_leases: Gauge,
    /// Decodes of flat memory images running.
    pub flat_memory_decoding: Gauge,
    /// Flat memory images installed into the catalog.
    pub flat_memory_installed_total: Counter,
    /// The bytes on disk of the flat memory images installed.
    pub flat_memory_installed_bytes_total: Counter,
    /// Flat memory images the disk guard evicted.
    pub flat_memory_evicted_total: Counter,
    /// The bytes on disk of the flat memory images evicted.
    pub flat_memory_evicted_bytes_total: Counter,
    /// Restores of a checkpoint with a chain that found no flat memory image of it: none
    /// offered at the plan, or the planned one gone at the lease.
    pub flat_memory_misses_total: Counter,
    /// Builds of flat memory images that failed, a cancelled decode included.
    pub flat_memory_build_failures_total: Counter,
    /// Filled memory parts copied to the data directory of a run on another filesystem: one for
    /// each part and data directory.
    pub memory_part_copies_total: Counter,
    /// Maintenance jobs the maintenance ledger refused: no room, or a foreground job waiting.
    pub maintenance_ledger_refused_total: Counter,
    /// Hydration fills running.
    pub hydration_fills: Gauge<FilledKind, { FilledKind::CARDINALITY }>,
    /// Hydration jobs the last pass left waiting.
    pub hydration_waiting: Gauge<FilledKind, { FilledKind::CARDINALITY }>,
    /// The bytes the last pass's jobs lacked.
    pub hydration_missing_bytes: Gauge,
    /// The bytes hydration fills brought in: objects filled whole and extents warmed.
    pub hydration_filled_bytes_total: Counter,
    /// The bytes of the objects a hydration fill found its store held whole already.
    pub hydration_cached_bytes_total: Counter,
    /// Hydration fills that did not finish: an object failed or was busy, no outcome came, or
    /// the fill's thread did not start.
    pub hydration_failed_total: Counter,
    /// Pushed startup checkpoints of the node's class, by state.
    pub startup_fill_checkpoints: Gauge<StartupFillState, { StartupFillState::CARDINALITY }>,
    /// Pushed template targets, by state.
    pub template_targets: Gauge<TemplateTargetState, { TemplateTargetState::CARDINALITY }>,
    /// The bytes the hot entries may hold in the sparse cache.
    pub hot_budget_bytes: Gauge,
    /// Hot entries held.
    pub hot_entries: Gauge,
    /// The bytes the hot entries hold, each chunk once.
    pub hot_held_bytes: Gauge,
    /// The bytes of the hot entries' records that their caps left out: a start waits for these.
    pub hot_cut_bytes: Gauge,
    /// The bytes of the hot entries let go: not derived, idle, or beyond the budget.
    pub hot_let_go_bytes_total: Counter<crate::hot::Gone, { crate::hot::Gone::CARDINALITY }>,
    /// The bytes withdrawing let-go hot entries handed back to the sparse cache.
    pub hot_reclaimed_bytes_total: Counter,
    /// Hot jobs not started because the ledger had no room for them.
    pub hot_skipped_for_budget_total: Counter,
    /// Takes of warm stock in flight.
    pub warm_takes_in_flight: Gauge,
    /// The most takes of warm stock in flight at once since the start.
    pub warm_takes_in_flight_peak: Gauge,
    /// Idle warm stock no offer holds.
    pub warm_ready: Gauge,
    /// Warm stock being built.
    pub warm_creating: Gauge,
    /// The tenants' keys the node holds warm stock of.
    pub warm_keys: Gauge,
    /// Starts that took as long as `node.slow_start_ms` or failed, by whether a line told them.
    pub slow_starts_total: Counter<SlowStartLine, { SlowStartLine::CARDINALITY }>,
    /// Runs whose network slot was gone: each was paused and resumed over another.
    pub network_slots_lost_total: Counter,
    /// Takes that handed warm stock over.
    pub warm_takes_total: Counter,
    /// Takes that failed once they picked their stock: the stock destroyed or settled.
    pub warm_take_failures_total: Counter,
    /// Warm stock built: running stock ready, frozen stock prepared.
    pub warm_stock_built_total: Counter,
    /// Probes of idle running stock.
    pub warm_probes_total: Counter,
    /// Idle stock a probe round destroyed: its guest did not answer, or the host's pressure.
    pub warm_probe_destroyed_total: Counter,
    /// Idle stock whose VMM exited.
    pub warm_vmm_exits_total: Counter,
    /// Takes that found no warm stock to serve them, by reason.
    pub warm_no_warm_total: Counter<NoWarmReason, { NoWarmReason::CARDINALITY }>,
    /// The CPU time of a sandbox's VMM since it started.
    #[metric(scale = 1_000_000)]
    pub sandbox_cpu_seconds_total: UsageSeries<true>,
    /// The memory a sandbox's VMM uses.
    pub sandbox_memory_bytes: UsageSeries<false>,
    /// The most memory a sandbox's VMM used since it started.
    pub sandbox_memory_peak_bytes: UsageSeries<false>,
    /// The shadow page tables that KVM keeps for a sandbox's guest on a PVM host.
    pub sandbox_shadow_page_table_bytes: UsageSeries<false>,
    /// The most memory a sandbox's VMM may have, on a PVM host.
    pub sandbox_memory_limit_bytes: UsageSeries<false>,
    /// The bytes a sandbox's VMM read from its devices since it started.
    pub sandbox_io_read_bytes_total: UsageSeries<true>,
    /// The bytes a sandbox's VMM wrote to its devices since it started.
    pub sandbox_io_write_bytes_total: UsageSeries<true>,
}

/// The CPU time of every VMM together that was counted last, in microseconds.
static VMMS_CPU_USEC: AtomicU64 = AtomicU64::new(0);

impl EngineMetrics {
    /// This is what every VMM uses together from now on. The host counts their CPU time, over
    /// this process's restarts too: what it counted since the last reading is added.
    pub(crate) fn show_usage_of_all(&self, usage: &VmUsage) {
        let before = VMMS_CPU_USEC.fetch_max(usage.cpu_usec, Ordering::AcqRel);
        self.vmm_cpu_seconds_total
            .add(usage.cpu_usec.saturating_sub(before));
        self.vmm_memory_bytes
            .set(i64::try_from(usage.memory_bytes).unwrap_or(i64::MAX));
    }

    /// These are the VMMs' readings from now on.
    pub(crate) fn show_usage(&self, readings: &[SandboxUsage]) {
        self.sandbox_cpu_seconds_total
            .replace(readings, |usage| Some(usage.cpu_usec));
        self.sandbox_memory_bytes
            .replace(readings, |usage| Some(usage.memory_bytes));
        self.sandbox_memory_peak_bytes
            .replace(readings, |usage| usage.memory_peak_bytes);
        self.sandbox_shadow_page_table_bytes
            .replace(readings, |usage| Some(usage.shadow_pages?.bytes));
        self.sandbox_memory_limit_bytes
            .replace(readings, |usage| usage.shadow_pages?.limit_bytes);
        self.sandbox_io_read_bytes_total
            .replace(readings, |usage| Some(usage.io?.read_bytes));
        self.sandbox_io_write_bytes_total
            .replace(readings, |usage| Some(usage.io?.write_bytes));
    }
}

impl std::fmt::Debug for EngineMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineMetrics").finish_non_exhaustive()
    }
}

/// The process's engine families.
pub static METRICS: EngineMetrics = EngineMetrics::new();

/// A phase of an operation the node times.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "phase")]
pub enum PhaseLabel {
    /// The driver's create.
    Boot,
    /// The driver's restore.
    Restore,
    /// The binding of a guest whose agent is a service of its own system: its boot is in it.
    ServiceBind,
    /// The part of the binding until the guest's port answered: the boot of its system, or the
    /// return of its network stack after a restore.
    ServiceConnect,
    /// The part of the binding from the first request to the answer that binds: what the guest's
    /// service does for it, its network above all.
    ServiceAnswer,
    /// The wait for the guest's agent.
    Readiness,
    /// A capture (a frozen warm build's last phase).
    Capture,
    /// The start's mounts.
    Mount,
    /// The network lent to the start.
    Network,
    /// The run's egress admission opened.
    NetworkAdmit,
    /// The wait until the run's egress worker serves it, before its guest mounts through it.
    NetworkServed,
    /// What a start waited for before it was put to its lane: a placement worker.
    QueueWait,
    /// What a start waited for while the node fetched what it lacked.
    FetchWait,
    /// A start's wait for a place of its lane.
    LaneWait,
    /// A fork child's wait for a place of the restore gate.
    GateWait,
    /// The wait of a resume or a rollback for its sandbox's lock.
    LockWait,
    /// A resume's wait until its previous VMM gave its room back, within `preflight`.
    ReleaseWait,
    /// The checks before anything is written.
    Preflight,
    /// The commit of the row before a VM starts: `creating`, `resuming`, `rolling_back`.
    CreatingCommit,
    /// The restore's description checked.
    Validate,
    /// The VMM process taken.
    VmmProcess,
    /// The row's `running` commit.
    RunningCommit,
    /// The resume of a restored guest, after the driver's.
    CreateResume,
    /// The network handed to the started VM.
    CreateNetworkActivate,
    /// The restored guest's I/O reconnected.
    CreateIoReconnect,
    /// The restored guest resumed.
    CreateGuestResume,
    /// The guest's setup after it answered.
    CreateGuestSetup,
    /// The template's `after_restore` hook, within the guest's setup.
    CreateAfterRestore,
    /// The wait until Android has booted, within the guest's setup.
    CreateAndroidBoot,
    /// The scratch disks mounted, within the guest's setup.
    CreateScratchMount,
    /// The live, placeholder and toolkit mounts, within the guest's setup.
    CreateLiveMounts,
    /// The servers of a run's live mounts, acquired: at a start, a take, or after a capture.
    LiveMountAcquire,
    /// A guest's mount of its live mounts, those of servers that were replaced among them.
    LiveMountGuest,
    /// The part of it that the guest's kernel took for the mounts themselves.
    LiveMountSyscall,
    /// A guest's unmount of its live mounts before a capture that keeps none.
    LiveMountUnmount,
    /// The end of a run's mount servers: each sends its store what it is owed.
    LiveMountRelease,
    /// A guest's mount of its toolkits.
    ToolkitMountGuest,
    /// The part of it that the guest's kernel took for the mounts themselves.
    ToolkitMountSyscall,
    /// A guest's unmounts of its scratch disks before a capture that drops them.
    ScratchUnmount,
    /// A guest's stop of its workload and the write-back of the live mounts a capture keeps.
    WorkloadHold,
    /// A guest's mounts of its scratch disks again, after such a capture or a restore.
    ScratchMount,
    /// The start's environment delivered with its memory guard, within the guest's setup.
    CreateEnvironment,
    /// The disks laid out in their order.
    RootfsDeviceOrder,
    /// The memory a restore reads served: its layers and read-ahead.
    MemoryServingStart,
    /// The connection to the guest's agent.
    AgentConnect,
    /// The handshake with the guest's agent.
    AgentHandshake,
    /// The agent's hello, after its accept.
    AgentMarkHello,
    /// The agent's ready, after its accept.
    AgentMarkReady,
    /// The driver's checks and plans.
    VmmPrepare,
    /// The driver's process claim.
    VmmClaim,
    /// The driver's staged files.
    VmmStage,
    /// The VMM's load.
    VmmLoad,
    /// The VMM's configuration and boot calls.
    VmmConfigure,
    /// What the driver keeps after the VMM answered.
    VmmSettle,
    /// A take's pick of stock.
    TakePick,
    /// A kill's `killing` write.
    KillJournal,
    /// The end of the VMM of a kill or a rollback.
    KillVmm,
    /// The release of the network and mounts of a kill or a rollback.
    NetworkRelease,
    /// A kill's `ended` commit.
    EndedCommit,
    /// A route's create from its submission to its lane's start.
    ApiCreateDispatch,
    /// A route's create from its entry to its submission.
    ApiCreateRequest,
    /// A route's create from its lane's return to its answer.
    ApiCreateAnswer,
    /// A placed create from its start's return to the channel writer taking its frame.
    PlacedCreateSettle,
    /// A turn of the placement actor that took a millisecond or more.
    PlacementActorTurn,
    /// A capture's trim of the guest's disks, asked before the capture.
    CaptureTrim,
}

/// An operation the node times.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "operation")]
pub enum OperationLabel {
    /// A create that boots its template.
    TemplateCreate,
    /// A create that restores the startup checkpoint of its template.
    StartupCreate,
    /// A create that restores a checkpoint.
    CheckpointCreate,
    /// A fork child.
    ForkChild,
    /// A resume of an archived sandbox.
    ArchivedResume,
    /// A resume of a paused sandbox.
    Resume,
    /// A rollback to a checkpoint.
    Rollback,
    /// A resume or a rollback that a restart interrupted, run again.
    Recovery,
    /// A take of warm stock.
    WarmTake,
    /// A build of warm stock.
    WarmBuild,
    /// A kill.
    Kill,
}

impl OperationLabel {
    /// The operation's text.
    pub fn as_str(self) -> &'static str {
        <Self as LabelSet>::value(self.index(), 0)
    }
}

/// The node's phase and operation families.
pub type NodePhases = PhaseMetrics<
    PhaseLabel,
    { PhaseLabel::CARDINALITY },
    OperationLabel,
    { OperationLabel::CARDINALITY },
>;

/// The timeline of one operation.
pub type Timeline<'m> = PhaseTimer<
    'm,
    PhaseLabel,
    { PhaseLabel::CARDINALITY },
    OperationLabel,
    { OperationLabel::CARDINALITY },
>;

/// The process's phase families.
pub static PHASES: NodePhases = NodePhases::new();

/// The phase a driver's step is recorded as.
const fn step_phase(step: StartStep) -> PhaseLabel {
    match step {
        StartStep::Prepare => PhaseLabel::VmmPrepare,
        StartStep::Claim => PhaseLabel::VmmClaim,
        StartStep::Stage => PhaseLabel::VmmStage,
        StartStep::Load => PhaseLabel::VmmLoad,
        StartStep::Configure => PhaseLabel::VmmConfigure,
        StartStep::Settle => PhaseLabel::VmmSettle,
    }
}

/// Records each step a driver timed as a phase nested in the `boot` or `restore` lap that holds
/// it: never attributed.
pub fn record_steps(timeline: &mut Timeline<'_>, steps: &StartSteps) {
    for (step, took) in steps.timed() {
        timeline.record_nested(step_phase(step), took);
    }
}

/// Records how a readiness wait of `waited` was spent, nested in its `readiness` lap: the
/// connection (the wait less the handshake), the handshake, and the agent's marks. A wait with
/// no attempt records nothing.
pub fn record_ready(timeline: &mut Timeline<'_>, waited: Duration, parts: &ReadyParts) {
    if parts.attempts == 0 {
        return;
    }
    timeline.record_nested(
        PhaseLabel::AgentConnect,
        waited.saturating_sub(parts.handshake),
    );
    timeline.record_nested(PhaseLabel::AgentHandshake, parts.handshake);
    if let Some(hello) = parts.agent_hello {
        timeline.record_nested(PhaseLabel::AgentMarkHello, hello);
    }
    if let Some(ready) = parts.agent_ready {
        timeline.record_nested(PhaseLabel::AgentMarkReady, ready);
    }
    tracing::Span::current().record("attempts", parts.attempts);
}

/// Ends the lap of a guest service's binding, its two parts nested in it. A guest whose agent is
/// its init has no binding, and records nothing.
pub fn record_bound(timeline: &mut Timeline<'_>, bound: Option<&ServiceBound>) {
    let Some(bound) = bound else { return };
    timeline.record_nested(PhaseLabel::ServiceConnect, bound.connect);
    timeline.record_nested(PhaseLabel::ServiceAnswer, bound.request);
    timeline.lap(PhaseLabel::ServiceBind);
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;

//! The engine's error: every refusal and failure a lifecycle call answers, each with its closed
//! code, and for a call with a side effect, what is known of that effect.

use std::any::Any;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{
    BoxError, Disposition, ErrorExt, InternalCode, PUBLIC_DETAIL_MAX, PublicCode, StatusCode,
    stack_trace_debug,
};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_launch::{LaunchError, Refusal, RefusalCode};
use agentrun_node_store::{NodeState, StoreError};
use agentrun_vmm_driver::DriverError;
use snafu::{IntoError, Location, Snafu};

/// What a refused or failed call asked the caller to wait before it retries.
pub const RECOVERING_RETRY_AFTER: Duration = Duration::from_secs(1);

/// An error of the engine.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum EngineError {
    #[snafu(display("the request names another incarnation of this node"))]
    StaleInstance {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{refusal}"))]
    Refused {
        refusal: Refusal,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid request: {what}"))]
    InvalidRequest {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("unsupported: {what}"))]
    Unsupported {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} is not on this node"))]
    NotFound {
        sandbox: SandboxId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} is {} and refuses {command}", state.short_name()))]
    Conflict {
        sandbox: SandboxId,
        state: NodeState,
        command: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} holds no run"))]
    NotHeld {
        sandbox: SandboxId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the run of sandbox {sandbox} ended here"))]
    Ended {
        sandbox: SandboxId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} runs another run than the request names"))]
    StaleRun {
        sandbox: SandboxId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("operation {operation} was recorded with another request"))]
    IdempotencyConflict {
        operation: OperationId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the create of {sandbox} was cancelled"))]
    Cancelled {
        sandbox: SandboxId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the attempt's budget ran out: {what}"))]
    BudgetExhausted {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node is recovering {what}"))]
    Recovering {
        what: String,
        /// When it is worth another call: the next try of what is recovered.
        after: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the guest of {sandbox} is not ready: {reason}"))]
    GuestNotReady {
        sandbox: SandboxId,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The guest of a startup build was whole when it was ready, and is not at its capture.
    #[snafu(display("the guest of the startup build {sandbox} is not captured: {reason}"))]
    BuildSpoiled {
        sandbox: SandboxId,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("template {template} has no startup checkpoint on this node yet"))]
    SnapshotNotReady {
        template: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("template {template} is not held here"))]
    TemplateNotFound {
        template: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the application of {sandbox} did not start: {reason}"))]
    StartFailed {
        sandbox: SandboxId,
        reason: String,
        /// The last the application wrote to its standard error: told to who asked for the
        /// start, and to no log.
        output: Option<String>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the SDK daemon of {sandbox} did not come up: {reason}"))]
    EnvdNotReady {
        sandbox: SandboxId,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the SDK daemon of {sandbox} answered its initialization with {status}: {excerpt}"
    ))]
    EnvdRefused {
        sandbox: SandboxId,
        status: u16,
        excerpt: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the SDK cannot run a command in {sandbox}: {reason}"))]
    SdkCommand {
        sandbox: SandboxId,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} cannot be captured: {reason}"))]
    NotCapturable {
        sandbox: SandboxId,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// Somebody came to a sandbox that was to pause because nobody uses it. No caller sees it:
    /// the node alone asks for such a pause.
    #[snafu(display("sandbox {sandbox} is used again and does not pause for being idle"))]
    UsedAgain {
        sandbox: SandboxId,
        #[snafu(implicit)]
        location: Location,
    },

    /// What the sandbox's own application asks for: another node would do no better, and nothing
    /// is tried again.
    #[snafu(display("the guest of {sandbox} aborted the operation in its hook: {reason}"))]
    HookAborted {
        sandbox: SandboxId,
        reason: String,
        /// The hook asks, at an expiry, for a pause of the disks alone in place of the kill.
        disks_alone_at_expiry: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("checkpoint unavailable: {what}"))]
    ArtifactUnavailable {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("operation {operation} ended {code}: {message}"))]
    Recorded {
        operation: OperationId,
        code: InternalCode,
        message: String,
        retryable: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network of {sandbox} does not open: {why}"))]
    PolicyRevoked {
        sandbox: SandboxId,
        why: crate::policies::Revocation,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the outcome of {what} is not known"))]
    Ambiguous {
        what: String,
        create: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the start left nothing on this node: {source}"))]
    Undone {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a take failed and its stock {sandbox} is gone with it: {source}"))]
    TakeFailed {
        /// The stock the take picked: no other take gets it.
        sandbox: SandboxId,
        /// Whether it ended for certain. One that did not is quarantined, and holds the node's
        /// memory.
        ended: bool,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the VMM failed to {operation}"))]
    Driver {
        operation: &'static str,
        source: DriverError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node store failed"))]
    Store {
        source: StoreError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the capacity bookkeeping failed"))]
    Launch {
        source: LaunchError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} {}", path.display()))]
    Io {
        what: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {subsystem} failed to {what}"))]
    Subsystem {
        subsystem: &'static str,
        what: &'static str,
        #[snafu(source)]
        error: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a record of the engine does not encode or decode: {what}"))]
    Record {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no warm stock serves the take{}", if *stock_held { ": every idle sandbox of the key is held by a probe" } else { "" }))]
    NoWarm {
        stock_held: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the taken stock {sandbox} is not ready: {reason}"))]
    WarmNotReady {
        sandbox: SandboxId,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "{what} is refused: the node's disk is {used_percent} % used, above its refusal \
         watermark capacity.disk.refuse_above ({refuse_percent} %)"
    ))]
    DiskFull {
        what: &'static str,
        used_percent: String,
        refuse_percent: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "{what} is refused: it may write {asked_mib} MiB on the filesystem of {dir}, which is \
         {missing_mib} MiB short of that under its refusal watermark capacity.disk.refuse_above"
    ))]
    NoRoom {
        what: &'static str,
        dir: String,
        asked_mib: u64,
        missing_mib: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "{what} is refused: its data directory {shard} is on a filesystem {used_percent} % used, \
         above its refusal watermark capacity.disk.refuse_above ({refuse_percent} %)"
    ))]
    RootFull {
        what: &'static str,
        shard: String,
        used_percent: String,
        refuse_percent: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "split_roots: {what} stands on files of two data directories ({shards}), and a VM's \
         files are in one"
    ))]
    SplitRoots {
        what: &'static str,
        shards: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{who} does not read, so what it holds is not known: {reason}"))]
    HolderUnreadable {
        who: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the remote process refused {what}: {reason}"))]
    RemoteRefused {
        what: String,
        reason: String,
        retryable: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the remote process is of another version: {source}"))]
    RemoteVersion {
        source: agentrun_node_channel::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the disk chains failed to {what}"))]
    Chain {
        what: String,
        source: agentrun_chains::ChainError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("sandbox {sandbox} is archived: its resume takes the archived path"))]
    Archived {
        sandbox: SandboxId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("only an explicit resume resumes {sandbox}: {why}"))]
    OnlyExplicit {
        sandbox: SandboxId,
        why: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the archive of {sandbox} settles: {reason}"))]
    ArchiveSettling {
        sandbox: SandboxId,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}"))]
    DiskVersions {
        /// What the refusal is to its caller: a version that is not here, a conflict that only
        /// a change of the sandbox ends, or a refusal that the same call meets no more later.
        code: InternalCode,
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the engine is stopped"))]
    Halted {
        #[snafu(implicit)]
        location: Location,
    },
}

impl EngineError {
    /// The same refusal again, where this is a placement's (`root_full`, `split_roots`): what a
    /// boxed refusal of the assembly answers as.
    pub(crate) fn placement_refusal(&self) -> Option<EngineError> {
        match self {
            EngineError::RootFull {
                what,
                shard,
                used_percent,
                refuse_percent,
                location,
            } => Some(EngineError::RootFull {
                what,
                shard: shard.clone(),
                used_percent: used_percent.clone(),
                refuse_percent: refuse_percent.clone(),
                location: *location,
            }),
            EngineError::SplitRoots {
                what,
                shards,
                location,
            } => Some(EngineError::SplitRoots {
                what,
                shards: shards.clone(),
                location: *location,
            }),
            _ => None,
        }
    }

    /// The typed refusal this error carries, where it is one.
    pub fn refusal(&self) -> Option<&Refusal> {
        match self {
            EngineError::Refused { refusal, .. } => Some(refusal),
            _ => None,
        }
    }

    /// What is known of the call's side effect: `not_applied` for every refusal before an
    /// effect, the driver's disposition for a VMM failure, `indeterminate` where the outcome is
    /// unknown.
    pub fn disposition(&self) -> Disposition {
        match self {
            EngineError::Driver { source, .. } => source.disposition(),
            EngineError::Ambiguous { .. } => Disposition::Indeterminate,
            EngineError::Store { .. }
            | EngineError::Io { .. }
            | EngineError::Subsystem { .. }
            | EngineError::Record { .. }
            | EngineError::HolderUnreadable { .. }
            | EngineError::Chain { .. }
            | EngineError::Launch { .. } => Disposition::Indeterminate,
            _ => Disposition::NotApplied,
        }
    }

    /// This failure of a start whose row is gone or ended: an error of a step, which by itself
    /// says nothing of the start's effect, is one with none. An error of the store stays as it
    /// is: what it wrote is not known.
    pub(crate) fn with_nothing_left(self) -> EngineError {
        match self {
            EngineError::Driver { ref source, .. }
                if source.disposition() == Disposition::NotApplied =>
            {
                self
            }
            EngineError::Io { .. }
            | EngineError::Driver { .. }
            | EngineError::Subsystem { .. }
            | EngineError::Record { .. }
            | EngineError::HolderUnreadable { .. }
            | EngineError::Chain { .. }
            | EngineError::Launch { .. } => UndoneSnafu.into_error(BoxError::new(self)),
            other => other,
        }
    }

    /// Whether the store refused the write because its filesystem refuses writes.
    pub fn is_store_degraded(&self) -> bool {
        matches!(self, EngineError::Store { source, .. } if source.degraded_reason().is_some())
    }

    pub(crate) fn conflict(sandbox: SandboxId, state: NodeState, command: &'static str) -> Self {
        ConflictSnafu {
            sandbox,
            state,
            command,
        }
        .build()
    }

    pub(crate) fn refused(refusal: Refusal) -> Self {
        RefusedSnafu { refusal }.build()
    }

    pub(crate) fn invalid(what: impl Into<String>) -> Self {
        InvalidRequestSnafu { what: what.into() }.build()
    }

    /// `what`, whose bytes are the ones its name says, does not decode. Another copy of it has the
    /// same bytes, so no later try and no other node of this build reads it; a version this build
    /// does not know is one that another node may read.
    pub(crate) fn undecoded(
        what: impl std::fmt::Display,
        error: &agentrun_artifact_format::FormatError,
    ) -> Self {
        let text = format!("{what} does not decode: {error}");
        match error.status_code() {
            StatusCode::Internal(InternalCode::NodeInfeasible) => {
                EngineError::refused(Refusal::new(RefusalCode::NodeInfeasible, text))
            }
            StatusCode::Internal(InternalCode::Unsupported) => {
                UnsupportedSnafu { what: text }.build()
            }
            _ => ArtifactUnavailableSnafu { what: text }.build(),
        }
    }

    pub(crate) fn recovering(what: impl Into<String>) -> Self {
        Self::recovering_for(what, None)
    }

    /// The refusal of a call that is worth another one after `wait`, where that is known.
    pub(crate) fn recovering_for(what: impl Into<String>, wait: Option<Duration>) -> Self {
        RecoveringSnafu {
            what: what.into(),
            after: wait
                .unwrap_or(RECOVERING_RETRY_AFTER)
                .max(RECOVERING_RETRY_AFTER),
        }
        .build()
    }

    pub(crate) fn ambiguous(what: impl Into<String>) -> Self {
        AmbiguousSnafu {
            what: what.into(),
            create: false,
        }
        .build()
    }
}

/// The internal code of a typed refusal.
pub fn refusal_code(code: RefusalCode) -> InternalCode {
    match code {
        RefusalCode::CapacityUnavailable
        | RefusalCode::NodeBusy
        | RefusalCode::NodeDraining
        | RefusalCode::StaticInfeasible
        | RefusalCode::CatalogIncompatible => InternalCode::CapacityUnavailable,
        RefusalCode::NodeFault => InternalCode::VmmFailed,
        RefusalCode::WarmCeiling => InternalCode::WarmCeiling,
        RefusalCode::NodeInfeasible => InternalCode::NodeInfeasible,
        RefusalCode::SnapshotNotReady => InternalCode::ArtifactUnavailable,
        RefusalCode::DiskVersionNotFound => InternalCode::DiskVersionNotFound,
        RefusalCode::CreateCancelled => InternalCode::AttemptCancelled,
        RefusalCode::RequestDeadlineExceeded | RefusalCode::OfferInvalidOrExpired => {
            InternalCode::RequestDeadlineExceeded
        }
        RefusalCode::StaleGeneration => InternalCode::StaleRun,
        RefusalCode::NodeIncarnationMismatch => InternalCode::StaleInstance,
        RefusalCode::SenderMismatch
        | RefusalCode::DuplicateConflict
        | RefusalCode::InvalidRequest => InternalCode::InvalidRequest,
    }
}

impl ErrorExt for EngineError {
    fn status_code(&self) -> StatusCode {
        use InternalCode as I;
        let code = match self {
            EngineError::StaleInstance { .. } => I::StaleInstance,
            EngineError::Refused { refusal, .. } => refusal_code(refusal.code()),
            EngineError::InvalidRequest { .. } => I::InvalidRequest,
            EngineError::Unsupported { .. } => I::Unsupported,
            EngineError::DiskVersions { code, .. } => *code,
            EngineError::NotFound { .. } => {
                return StatusCode::Public(PublicCode::NotFound.answer());
            }
            EngineError::Ended { .. } => {
                return StatusCode::Public(PublicCode::Gone.answer());
            }
            EngineError::Conflict { .. } => I::Conflict,
            EngineError::NotHeld { .. } => I::NotHeld,
            EngineError::StaleRun { .. } => I::StaleRun,
            EngineError::IdempotencyConflict { .. } => I::IdempotencyConflict,
            EngineError::Cancelled { .. } => I::AttemptCancelled,
            EngineError::BudgetExhausted { .. } => I::BudgetExhausted,
            EngineError::Recovering { .. } => {
                return StatusCode::Public(PublicCode::OwnerUnavailable.answer());
            }
            EngineError::GuestNotReady { .. } => I::GuestNotReady,
            EngineError::BuildSpoiled { .. } => I::BuildSpoiled,
            EngineError::StartFailed { .. }
            | EngineError::EnvdNotReady { .. }
            | EngineError::EnvdRefused { .. }
            | EngineError::SdkCommand { .. }
            | EngineError::HookAborted { .. } => I::StartFailed,
            EngineError::SnapshotNotReady { .. } => {
                return StatusCode::Public(PublicCode::SnapshotNotReady.answer());
            }
            EngineError::TemplateNotFound { .. } => {
                return StatusCode::Public(PublicCode::NotFound.answer());
            }
            EngineError::NotCapturable { .. } | EngineError::UsedAgain { .. } => {
                return StatusCode::Public(PublicCode::NotCapturable.answer());
            }
            EngineError::ArtifactUnavailable { .. } => I::ArtifactUnavailable,
            EngineError::Recorded { code, .. } => *code,
            EngineError::PolicyRevoked { .. } => I::NetworkUnavailable,
            EngineError::Ambiguous { .. } => I::Ambiguous,
            // Its cause may not know what it did; the row that is gone says it did nothing.
            EngineError::Undone { source, .. } | EngineError::TakeFailed { source, .. } => {
                match source.status_code() {
                    StatusCode::Internal(I::Ambiguous) => I::VmmFailed,
                    known => return known,
                }
            }
            EngineError::Driver { source, .. } => return source.status_code(),
            EngineError::Store { source, .. } => return source.status_code(),
            EngineError::Launch { source, .. } => return source.status_code(),
            EngineError::Io { .. }
            | EngineError::Record { .. }
            | EngineError::HolderUnreadable { .. } => I::StoreFailed,
            EngineError::Subsystem { error, .. } => return error.status_code(),
            EngineError::RemoteVersion { source, .. } => return source.status_code(),
            EngineError::Chain { source, .. } => return source.status_code(),
            EngineError::NoWarm { stock_held, .. } => {
                if *stock_held {
                    I::StockHeld
                } else {
                    I::NoWarm
                }
            }
            EngineError::WarmNotReady { .. } => I::WarmNotReady,
            EngineError::DiskFull { .. } | EngineError::NoRoom { .. } => I::DiskFull,
            EngineError::RootFull { .. } => I::RootFull,
            // No wire code names a launch over two data directories: a conflict of its files.
            EngineError::SplitRoots { .. } => I::Conflict,
            EngineError::RemoteRefused { retryable, .. } => {
                if *retryable {
                    I::RemoteUnavailable
                } else {
                    I::ArtifactUnavailable
                }
            }
            EngineError::Archived { .. } | EngineError::OnlyExplicit { .. } => {
                return StatusCode::Public(PublicCode::ExplicitResumeRequired.answer());
            }
            EngineError::ArchiveSettling { .. } => I::ArchiveSettling,
            EngineError::Halted { .. } => {
                return StatusCode::Public(PublicCode::OwnerUnavailable.answer());
            }
        };
        StatusCode::Internal(code)
    }

    fn is_retryable(&self) -> bool {
        match self {
            EngineError::Refused { refusal, .. } => refusal.code().is_retryable(),
            EngineError::Recorded { retryable, .. } => *retryable,
            // No later try finds the policy given back.
            EngineError::PolicyRevoked { .. } => false,
            EngineError::Recovering { .. } | EngineError::Halted { .. } => true,
            EngineError::NoWarm { stock_held, .. } => *stock_held,
            EngineError::RemoteRefused { retryable, .. } => *retryable,
            EngineError::Ambiguous { create, .. } => !create,
            EngineError::Undone { source, .. } | EngineError::TakeFailed { source, .. } => {
                source.is_retryable()
            }
            EngineError::Driver { source, .. } => source.disposition() == Disposition::NotApplied,
            _ => self
                .status_code()
                .public_answer(agentrun_error::OperationKind::Other)
                .is_some_and(|answer| answer.retryable),
        }
    }

    fn public_detail(&self) -> Option<String> {
        match self {
            // What the sandbox's own guest did or said, or what holds its mounts.
            EngineError::NotCapturable { reason, .. } => Some(reason.clone()),
            EngineError::DiskVersions { what, .. } => Some(what.clone()),
            EngineError::HookAborted { reason, .. } => {
                Some(format!("the guest's hook aborted the operation: {reason}"))
            }
            EngineError::StartFailed { reason, output, .. } => Some(match output {
                // The end of what it wrote says more than its beginning, which a bound would keep.
                Some(output) => format!(
                    "the application did not start: {reason}; it wrote: {}",
                    last_of(output, PUBLIC_DETAIL_MAX.saturating_sub(64 + reason.len()))
                ),
                None => format!("the application did not start: {reason}"),
            }),
            EngineError::EnvdNotReady { reason, .. } => {
                Some(format!("the SDK daemon did not come up: {reason}"))
            }
            EngineError::BuildSpoiled { reason, .. } => Some(format!(
                "the build's guest was ready and is no longer whole, so nothing was captured: \
                 {reason}; the next build boots another guest"
            )),
            EngineError::SdkCommand { reason, .. } => Some(format!(
                "the SDK could run no command in the template: {reason}"
            )),
            EngineError::Conflict { state, command, .. } => Some(format!(
                "the sandbox is {} and refuses {command}",
                state.short_name()
            )),
            // The tenant's own policy.
            EngineError::PolicyRevoked { why, .. } => {
                Some(format!("the sandbox's network does not open: {why}"))
            }
            EngineError::Subsystem { error, .. } => error.public_detail(),
            EngineError::Undone { source, .. } | EngineError::TakeFailed { source, .. } => {
                source.public_detail()
            }
            _ => None,
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            EngineError::Recovering { after, .. } => Some(*after),
            EngineError::Halted { .. } => Some(RECOVERING_RETRY_AFTER),
            EngineError::Refused { refusal, .. } => {
                refusal.retry_after_ms().map(Duration::from_millis)
            }
            EngineError::Driver { source, .. } => source.retry_after(),
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of an engine call.
pub type Result<T, E = EngineError> = std::result::Result<T, E>;

/// The text of `error` and of each cause under it, outermost first: what a row keeps for the
/// operator who reads why its sandbox stands as it does.
pub(crate) fn with_causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(under) = cause {
        text.push_str(": ");
        text.push_str(&under.to_string());
        cause = under.source();
    }
    text
}

/// The last `max` bytes of `text`, from the start of a character.
fn last_of(text: &str, max: usize) -> &str {
    let mut from = text.len().saturating_sub(max);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;

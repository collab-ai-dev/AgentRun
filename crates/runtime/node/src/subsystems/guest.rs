//! What the engine needs of a guest's agent: the opening exchange of a start (with a restore's
//! seed), the probe, the hooks around a capture and a restore, the memory shed before a capture,
//! and the onlining of a resized guest.
//!
//! The agent link implements it over the VMM's hybrid vsock socket; the engine never speaks the
//! guest wire itself.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_guest_wire::{HelloAck, RestoreSeed};
use agentrun_identity::{BackendId, ExecutionGeneration, ExecutionId, SandboxId, Tenancy};
use agentrun_mounts::live::GuestLiveMount;

/// A flag a call polls to learn that its attempt was cancelled. Cloning it shares it.
#[derive(Clone, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    /// A flag not set.
    pub fn new() -> Self {
        CancelFlag::default()
    }

    /// Sets the flag.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the flag is set.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl fmt::Debug for CancelFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("CancelFlag")
            .field(&self.is_cancelled())
            .finish()
    }
}

/// The run of a guest the engine addresses: the agent answers only the run it is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestTarget {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The run's tenancy.
    pub tenancy: Tenancy,
    /// The run's execution.
    pub execution_id: ExecutionId,
    /// The row's execution generation of the start.
    pub generation: ExecutionGeneration,
    /// The VMM.
    pub backend_id: BackendId,
    /// The VMM's hybrid vsock socket.
    pub vsock: PathBuf,
}

/// Where a hook runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HookPoint {
    /// Before a capture.
    BeforeCheckpoint,
    /// After a restore.
    AfterRestore,
    /// On a source whose capture went on with it running.
    SourceResumed,
}

impl HookPoint {
    /// The point's text in a hook's key.
    pub const fn as_str(self) -> &'static str {
        match self {
            HookPoint::BeforeCheckpoint => "before_checkpoint",
            HookPoint::AfterRestore => "after_restore",
            HookPoint::SourceResumed => "source_resumed",
        }
    }
}

/// What a hook's run gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookOutcome {
    /// It ran (`none`, `passed` or `started`).
    Ran,
    /// It failed or timed out where the hook does not declare `on_failure: abort`: recorded,
    /// and the operation goes on.
    Ignored,
    /// It failed or timed out and declares `on_failure: abort`.
    Aborted {
        /// What the guest said.
        reason: String,
    },
    /// No answer within the bound: recorded as a failure, and the operation goes on.
    Unanswered,
}

/// Why the engine could not have what it asked of a guest.
#[derive(Debug)]
pub enum GuestError {
    /// The agent did not answer within the bound, or its socket refused: the outcome says
    /// nothing about the guest's health.
    Unanswered {
        /// What was asked and why it has no answer.
        reason: String,
    },
    /// The guest answered and disqualified itself (another wire major, another run bound): only
    /// such evidence quarantines a sandbox.
    Disqualified {
        /// What the guest answered.
        reason: String,
    },
    /// The attempt that asked was cancelled.
    Cancelled,
    /// The link failed.
    Failed {
        /// The link's error.
        error: BoxError,
    },
}

impl fmt::Display for GuestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GuestError::Unanswered { reason } => write!(f, "the agent did not answer: {reason}"),
            GuestError::Disqualified { reason } => {
                write!(f, "the guest disqualified itself: {reason}")
            }
            GuestError::Cancelled => f.write_str("the attempt was cancelled"),
            GuestError::Failed { error } => write!(f, "the agent link failed: {error}"),
        }
    }
}

/// The engine's link to guest agents.
pub trait GuestAgent: Send + Sync {
    /// Waits until the agent answers the opening exchange bound to `target`, with the restore's
    /// `seed` where the start restored a checkpoint, before `deadline`, polling `cancel`.
    fn wait_ready(
        &self,
        target: &GuestTarget,
        seed: Option<&RestoreSeed>,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<HelloAck, GuestError>;

    /// One probe: the opening exchange of a connection, bounded by `bound`.
    fn probe(&self, target: &GuestTarget, bound: Duration) -> Result<(), GuestError>;

    /// Runs the guest's hook at `point` under `key`, bounded by `bound`.
    fn run_hook(
        &self,
        target: &GuestTarget,
        point: HookPoint,
        key: &str,
        bound: Duration,
    ) -> Result<HookOutcome, GuestError>;

    /// Asks the guest to shed memory before a capture, dropping its clean page cache where
    /// `drop_page_cache` says.
    fn prepare_capture(
        &self,
        target: &GuestTarget,
        drop_page_cache: bool,
        bound: Duration,
    ) -> Result<(), GuestError>;

    /// Has the guest online exactly `vcpus` vCPUs and at least `plugged_mib` of plugged memory
    /// before `deadline`.
    fn apply_size(
        &self,
        target: &GuestTarget,
        vcpus: u32,
        plugged_mib: u64,
        deadline: Instant,
    ) -> Result<(), GuestError>;

    /// Has the guest mount its live mounts, before `deadline`. A link that speaks no mount
    /// answers as having mounted nothing.
    fn mount_live(
        &self,
        _target: &GuestTarget,
        _mounts: &[GuestLiveMount],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Ok(())
    }

    /// Restarts the template's application under `key` with the caller's `environment`, and
    /// waits for its readiness check, before `deadline`. A link that speaks no application
    /// start answers that it has no answer.
    fn restart_application(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _environment: &std::collections::BTreeMap<String, String>,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link restarts no application".to_owned(),
        })
    }
}

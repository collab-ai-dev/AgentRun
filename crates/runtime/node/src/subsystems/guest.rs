//! What the engine needs of a guest's agent: the opening exchange of a start (with a restore's
//! seed), the probe, the hooks around a capture and a restore, the memory shed before a capture,
//! the onlining of a resized guest, the sandbox environment and the template's application, and
//! the memory guard a create asks for.
//!
//! The agent link implements it over the VMM's hybrid vsock socket; the engine never speaks the
//! guest wire itself.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_guest_wire::operations::RootfsTransport;
use agentrun_guest_wire::{
    HelloAck, LowerExpectation, ReadyExpectation, RestoreSeed, RootExpectation, VolumeExpectation,
};
use agentrun_identity::{BackendId, ExecutionGeneration, ExecutionId, SandboxId, Tenancy};
use agentrun_mounts::live::GuestLiveMount;
use agentrun_vmm_driver::{ExitStatus, ExitWatch};

use crate::guest_settings::GuestSettings;

/// The flag by which a call learns that its attempt was cancelled. Cloning it shares it.
#[derive(Clone, Default)]
pub struct CancelFlag {
    cancelled: Arc<AtomicBool>,
    /// Wakes the calls that wait in [`CancelFlag::ended`].
    woken: Arc<tokio::sync::Notify>,
    /// The VMM whose exit ends the call too.
    vmm: Option<ExitWatch>,
}

impl CancelFlag {
    /// A flag not set.
    pub fn new() -> Self {
        CancelFlag::default()
    }

    /// Sets the flag.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.woken.notify_waiters();
    }

    /// Waits until the call has nothing to wait for.
    pub async fn ended(&self) {
        loop {
            let woken = self.woken.notified();
            tokio::pin!(woken);
            // Counted before the look, so that no wake between the two is missed.
            woken.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            woken.await;
        }
    }

    /// Whether the call has nothing to wait for: its attempt was cancelled, or the VMM it
    /// follows has exited.
    pub fn is_cancelled(&self) -> bool {
        self.is_set() || self.vmm_exit().is_some()
    }

    /// This flag for a call to the guest of the VMM that `vmm` watches: no agent answers from a
    /// guest that is gone, so its exit ends the call and not the attempt's budget.
    pub fn or_exit(&self, vmm: ExitWatch) -> Self {
        let woken = Arc::clone(&self.woken);
        vmm.on_exit(move |_| woken.notify_waiters());
        CancelFlag {
            cancelled: Arc::clone(&self.cancelled),
            woken: Arc::clone(&self.woken),
            vmm: Some(vmm),
        }
    }

    /// Whether the attempt itself was cancelled.
    pub fn is_set(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// How the VMM that the call follows ended.
    pub fn vmm_exit(&self) -> Option<ExitStatus> {
        self.vmm.as_ref()?.status()
    }
}

impl fmt::Debug for CancelFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("CancelFlag")
            .field(&self.is_cancelled())
            .finish()
    }
}

/// What a restored guest's hello carries: the restore's seed, and its class's reclaim age.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoreHello<'a> {
    /// The restore's seed.
    pub seed: &'a RestoreSeed,
    /// The class's reclaim age, in milliseconds.
    pub reclaim_min_age_ms: u64,
}

/// What the first hello of a run says, in one value, so that no start forgets a part of it. The
/// default says nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuestHello<'a> {
    /// What a restored guest takes; none for a boot.
    pub restore: Option<RestoreHello<'a>>,
    /// What the guest does while it rests.
    pub settings: GuestSettings,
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
    /// The guest port at which the agent answers the node.
    pub agent_port: u32,
    /// The address the guest reaches the node's servers at: its gateway, on a node with a
    /// native network.
    pub gateway: Option<std::net::IpAddr>,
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
        /// The hook's declaration asks, at an expiry, for a pause of the disks alone in place
        /// of the kill (`on_expiry_abort: filesystem_only`).
        disks_alone_at_expiry: bool,
    },
    /// No answer within the bound: recorded as a failure, and the operation goes on.
    Unanswered,
}

/// How a delivery of the sandbox environment applies its entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnvironmentMode {
    /// Answers the guest's map as it stands; the entries are ignored.
    Read,
    /// Overlays the entries on the guest's map.
    Merge,
    /// The entries are the whole map.
    Replace,
}

/// A delivery of the sandbox environment to the guest: a versioned map. The agent refuses
/// another guest run than `epoch` names and a revision below the one it holds; an equal revision
/// needs equal values, so a retry of a delivery that landed is answered as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentDelivery {
    /// How the entries apply.
    pub mode: EnvironmentMode,
    /// The entries.
    pub entries: std::collections::BTreeMap<String, String>,
    /// The guest run the delivery is for; none for a run's first delivery.
    pub epoch: Option<String>,
    /// The revision the guest's map reaches; none lets the agent count.
    pub revision: Option<u64>,
    /// The group that may read the guest's environment file; none keeps the agent's.
    pub reader_gid: Option<u32>,
}

impl EnvironmentDelivery {
    /// The delivery that changes nothing: it answers what the guest holds.
    pub fn read() -> Self {
        EnvironmentDelivery {
            mode: EnvironmentMode::Read,
            entries: std::collections::BTreeMap::new(),
            epoch: None,
            revision: None,
            reader_gid: None,
        }
    }
}

/// The guest's environment once a delivery ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestEnvironment {
    /// The guest run's epoch.
    pub epoch: String,
    /// The map's revision.
    pub revision: u64,
    /// The map; its values never leave the engine.
    pub entries: std::collections::BTreeMap<String, String>,
    /// The group that may read the guest's environment file, where one is configured.
    pub reader_gid: Option<u32>,
}

/// The template's application as the guest reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestApplication {
    /// The application's generation: one more at each launch or replacement.
    pub generation: u64,
    /// Its phase: `absent`, `running`, `stopping`, `starting`, `ready` or `failed`.
    pub phase: String,
    /// The environment epoch of its launch.
    pub environment_epoch: String,
    /// The environment revision of its launch.
    pub environment_revision: u64,
    /// Why the last launch or replacement failed.
    pub failure: Option<String>,
    /// The last its process wrote to its standard error, where its end is why it failed: the
    /// workload's own text, which no log takes.
    pub last_output: Option<String>,
}

/// A replacement of the template's application under the environment version it expects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationRestart {
    /// The environment epoch the guest must hold.
    pub expected_epoch: String,
    /// The environment revision the guest must hold.
    pub expected_revision: u64,
    /// The application generation the guest must be at; none takes any.
    pub expected_generation: Option<u64>,
}

/// How much of a command's standard error its end carries.
pub const STDERR_KEPT: usize = 512;

/// How a command the node ran in a guest ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandEnd {
    /// It exited with this code within its bound.
    Exited {
        /// Its exit code.
        exit_code: i64,
        /// The last [`STDERR_KEPT`] bytes of its standard error, as text.
        stderr: String,
    },
    /// The guest did not run it: refused, or its setup failed.
    Refused {
        /// What the guest said.
        reason: String,
    },
    /// It ran past its bound, the node ended it, and saw it end.
    TimedOut,
    /// It started and the node did not see it end: it may run on.
    Unseen {
        /// Why its end was not seen.
        reason: String,
    },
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
    /// The agent answered that it does not do what was asked, so nothing of it runs in the guest.
    /// Only the replacement of the application tells this apart from no answer.
    Refused {
        /// What the agent said.
        reason: String,
    },
    /// The attempt that asked was cancelled.
    Cancelled,
    /// The link failed.
    Failed {
        /// The link's error.
        error: BoxError,
    },
    /// The agent's wire cannot carry the request: the agent is older than the request needs,
    /// so no retry against this guest succeeds. Nothing was sent.
    Unsupported {
        /// What the request needs that the agent lacks.
        reason: String,
    },
}

impl fmt::Display for GuestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GuestError::Unanswered { reason } => write!(f, "the agent did not answer: {reason}"),
            GuestError::Refused { reason } => write!(f, "the agent refused: {reason}"),
            GuestError::Disqualified { reason } => {
                write!(f, "the guest disqualified itself: {reason}")
            }
            GuestError::Unsupported { reason } => {
                write!(f, "the agent cannot take the request: {reason}")
            }
            GuestError::Cancelled => f.write_str("the attempt was cancelled"),
            GuestError::Failed { error } => write!(f, "the agent link failed: {error}"),
        }
    }
}

/// How a readiness wait was spent, as the link that waited measured it, and what the agent said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadyParts {
    /// The opening exchange of the connection that answered, on the node's clock.
    pub handshake: Duration,
    /// The connections tried; none where the link timed nothing.
    pub attempts: u32,
    /// The agent's hello, after its accept, on the agent's clock.
    pub agent_hello: Option<Duration>,
    /// The agent's ready, after its accept, on the agent's clock.
    pub agent_ready: Option<Duration>,
    /// The hooks the guest holds, as its agent said; none where the link does not hear it.
    pub hooks: Option<agentrun_guest_wire::operations::HookPoints>,
}

/// The connection that the steps of one start share. Dropped, it ends.
#[derive(Default)]
pub struct HeldLine(Option<Box<dyn FnOnce() + Send>>);

impl HeldLine {
    /// A line that `end` ends.
    pub fn new(end: impl FnOnce() + Send + 'static) -> Self {
        HeldLine(Some(Box::new(end)))
    }
}

impl fmt::Debug for HeldLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("HeldLine").field(&self.0.is_some()).finish()
    }
}

impl Drop for HeldLine {
    fn drop(&mut self) {
        if let Some(end) = self.0.take() {
            end();
        }
    }
}

pub trait GuestAgent: Send + Sync {
    /// Has the asks of this run's guest share a connection for as long as the answer lives: a
    /// start asks for many things, one after the other. It ends with the start, since a capture
    /// cuts a guest's connections without a word to the node.
    fn hold_line(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> HeldLine {
        let _ = (sandbox, generation);
        HeldLine::default()
    }

    /// Waits until the agent answers the opening exchange bound to `target`, which says `hello`,
    /// before `deadline`, polling `cancel`.
    /// A `Ready` that differs from `expected` disqualifies the guest.
    fn wait_ready(
        &self,
        target: &GuestTarget,
        hello: GuestHello<'_>,
        expected: &ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<HelloAck, GuestError>;

    /// [`GuestAgent::wait_ready`], with how the wait was spent. A link that times nothing
    /// answers no attempt.
    fn wait_ready_timed(
        &self,
        target: &GuestTarget,
        hello: GuestHello<'_>,
        expected: &ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<(HelloAck, ReadyParts), GuestError> {
        self.wait_ready(target, hello, expected, deadline, cancel)
            .map(|ack| (ack, ReadyParts::default()))
    }

    /// Binds the guest's service to `binding`, before `deadline`, polling `cancel`: asked only of
    /// a guest whose agent is one, before its first hello of a run.
    fn bind_service(
        &self,
        target: &GuestTarget,
        binding: &agentrun_agent_link::ServiceBinding,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<agentrun_agent_link::ServiceBound, GuestError> {
        let _ = (target, binding, deadline, cancel);
        Err(GuestError::Unsupported {
            reason: "this link binds no guest's service".to_owned(),
        })
    }

    /// One probe: the opening exchange of a connection, bounded by `bound`.
    fn probe(&self, target: &GuestTarget, bound: Duration) -> Result<(), GuestError>;

    /// As [`GuestPlane::probe`], with whether the guest answered told to `done`: a plane that
    /// can wait beside its caller returns before.
    fn probe_then(
        self: Arc<Self>,
        target: GuestTarget,
        bound: Duration,
        done: Box<dyn FnOnce(bool) + Send>,
    ) {
        done(self.probe(&target, bound).is_ok());
    }

    /// Runs the guest's hook at `point` under `key`, bounded by `bound`.
    fn run_hook(
        &self,
        target: &GuestTarget,
        point: HookPoint,
        key: &str,
        bound: Duration,
    ) -> Result<HookOutcome, GuestError>;

    /// Asks the guest to shed memory before a capture with `steps`, in their order, each within
    /// `step_budget`. Answers each step's outcome: one that did not end in time is no error.
    fn prepare_capture(
        &self,
        target: &GuestTarget,
        steps: &[agentrun_guest_wire::operations::ReclaimStep],
        step_budget: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError>;

    /// Has the guest stop its workload under `key` and write back what it stored in the live
    /// mounts at `paths`, all of it within `budget`. An error left the workload running, or left
    /// no answer: the caller then releases it. A link that speaks no hold answers that it has no
    /// answer.
    fn hold_workload(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _paths: &[String],
        _budget: Duration,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link holds no workload".to_owned(),
        })
    }

    /// Lets a workload that [`GuestAgent::hold_workload`] stopped run on, bounded by `bound`;
    /// answers whether a hold stood.
    fn release_workload(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _bound: Duration,
    ) -> Result<bool, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link releases no workload".to_owned(),
        })
    }

    /// Runs the guest reclaim `request` under `key`, bounded by `bound`; answers each step's
    /// outcome in request order. A link that speaks no reclaim answers that it has no answer.
    fn reclaim(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _request: &agentrun_guest_wire::ReclaimGuestRequest,
        _bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link runs no reclaim".to_owned(),
        })
    }

    /// Runs `argv` as root under `key`, as [`GuestLink::run_exec`] does.
    fn run_command(
        &self,
        target: &GuestTarget,
        key: &str,
        argv: &[String],
        bound: Duration,
    ) -> Result<CommandEnd, GuestError> {
        use agentrun_guest_wire::operations::{ExecRequest, RunAs, RunAsRoot};
        let exec = ExecRequest {
            argv: argv.to_vec(),
            cwd: None,
            env: None,
            run_as: Some(RunAs::Root(RunAsRoot {})),
            confinement: None,
            name: None,
            supervision: None,
            whole_tree: None,
            oom_score_adj: None,
            output_window: None,
        };
        self.run_exec(target, key, exec, bound)
    }

    /// Runs `exec` under `key` and waits for its end within `bound`; one that runs past it is
    /// ended. A guest answers a key it has seen with its first answer. A link that runs no
    /// command answers that it has no answer.
    fn run_exec(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _exec: agentrun_guest_wire::operations::ExecRequest,
        _bound: Duration,
    ) -> Result<CommandEnd, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link runs no command".to_owned(),
        })
    }

    /// Has the guest freeze its filesystems under `key`, bounded by `bound`: a capture of its
    /// disks alone, which keeps no page cache, then reads whole filesystems. A link that speaks
    /// no freeze answers that it has no answer.
    fn freeze_filesystems(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link freezes no filesystem".to_owned(),
        })
    }

    /// Thaws what a freeze under `key` froze, bounded by `bound`.
    fn thaw_filesystems(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link thaws no filesystem".to_owned(),
        })
    }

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

    /// Has the guest mount its live mounts under `key`, before `deadline`, where other servers
    /// answer behind them than those an earlier request of this run named: a mount the guest made
    /// of those is detached and mounted again.
    fn mount_live_of_new_servers(
        &self,
        target: &GuestTarget,
        _key: &str,
        mounts: &[GuestLiveMount],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        self.mount_live(target, mounts, deadline)
    }

    /// Has the guest place a read-only placeholder at each of `paths` where nothing is mounted,
    /// before `deadline`. A link that speaks no mount answers as having placed nothing.
    fn place_placeholders(
        &self,
        _target: &GuestTarget,
        _paths: &[String],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Ok(())
    }

    /// Has the guest mount its toolkit mounts from the export server on `port` of its gateway,
    /// before `deadline`.
    fn mount_toolkits(
        &self,
        _target: &GuestTarget,
        _port: u16,
        _mounts: &[agentrun_guest_wire::operations::ToolkitGuestMount],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link mounts no toolkit".to_owned(),
        })
    }

    /// Has the guest mount the tree of exports at `path` where it is not mounted, from the
    /// export server on `port` of its gateway, and look the export `name` up through it, under
    /// `key` and before `deadline`.
    fn mount_export(
        &self,
        _target: &GuestTarget,
        _port: u16,
        _path: &str,
        _name: &str,
        _key: &str,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link mounts no export".to_owned(),
        })
    }

    /// Has the guest mount its live filesystems (virtio-fs) by their tags at the readiness
    /// barrier of the run at `generation`, waiting for each device, before `deadline`.
    fn mount_filesystems(
        &self,
        _target: &GuestTarget,
        _generation: u64,
        _filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link mounts no live filesystem".to_owned(),
        })
    }

    /// Has the guest unmount its live filesystems strictly before a checkpoint detaches their
    /// devices (a busy one refuses, naming its holders), under `key`, before `deadline`.
    fn unmount_filesystems(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link unmounts no live filesystem".to_owned(),
        })
    }

    /// Has the guest mount its live filesystems again once their devices are attached again
    /// (after a checkpoint, or at a restore whose checkpoint holds none), waiting for each
    /// device, under `key`, before `deadline`.
    fn remount_filesystems(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link mounts no live filesystem".to_owned(),
        })
    }

    /// Has the guest mount a scratch disk from its device, before `deadline`.
    fn mount_block(
        &self,
        _target: &GuestTarget,
        _request: &agentrun_guest_wire::operations::MountBlockRequest,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link mounts no scratch disk".to_owned(),
        })
    }

    /// Has the guest unmount the live mounts `names` strictly (a busy one refuses, naming its
    /// holders), at the mounts' `generation`, under `key`, before `deadline`. A link that speaks
    /// no mount answers as having unmounted them.
    fn unmount_live(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _generation: u64,
        _names: &[String],
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Ok(())
    }

    /// Has the guest write the filesystem of the scratch disk `name` back to its device while
    /// every program runs on, before `deadline`: what was dirty when the guest took the request
    /// is on the device when this answers, so a cut of the disk after it holds each write that
    /// had returned in the guest before the call. `key` is new for each call: no answer of an
    /// earlier write-back stands for this one. A guest whose agent cannot do it refuses, and
    /// the caller then takes no cut: without the write-back the cut would lack the last
    /// seconds, and nobody could tell.
    /// `name` is none for the root: the agent writes back the filesystem under the root's
    /// overlay, where the overlay's upper files live.
    fn write_back_block(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _name: Option<&str>,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link writes no disk back".to_owned(),
        })
    }

    /// Has the guest unmount a scratch disk strictly under `key` (a busy one refuses, naming its
    /// holders; the path is parked on an empty read-only `tmpfs`), before `deadline`. Answers
    /// the device it was mounted from, where the guest mounted it.
    fn unmount_block(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _request: &agentrun_guest_wire::operations::UnmountBlockRequest,
        _deadline: Instant,
    ) -> Result<Option<String>, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link unmounts no scratch disk".to_owned(),
        })
    }

    /// Has the guest mount its live mounts and scratch disks again under `key`, after a capture
    /// that unmounted them and that it runs on from, before `deadline`.
    fn mount_again(
        &self,
        target: &GuestTarget,
        _key: &str,
        live: &[GuestLiveMount],
        blocks: &[agentrun_guest_wire::operations::MountBlockRequest],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        for block in blocks {
            self.mount_block(target, block, deadline)?;
        }
        self.mount_live(target, live, deadline)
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

    /// Delivers the sandbox environment under `key` before `deadline`, and answers the guest's
    /// map once it is published. A link that speaks no environment answers that it has no
    /// answer.
    fn set_environment(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _delivery: &EnvironmentDelivery,
        _deadline: Instant,
    ) -> Result<GuestEnvironment, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link delivers no environment".to_owned(),
        })
    }

    /// Reads the template's application, bounded by `bound`.
    fn application(
        &self,
        _target: &GuestTarget,
        _bound: Duration,
    ) -> Result<GuestApplication, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link reads no application".to_owned(),
        })
    }

    /// Declares and launches the template's application under `key`, bounded by `bound`;
    /// answers it `running`, whose readiness the node owns.
    fn start_application(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _request: &agentrun_guest_wire::operations::StartApplicationRequest,
        _bound: Duration,
    ) -> Result<GuestApplication, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link starts no application".to_owned(),
        })
    }

    /// Runs one try of the application's readiness probe from the host, bounded by `bound`:
    /// a TCP or HTTP probe through the guest's port forward, a command through the agent, as the
    /// application's user and in its directory.
    fn probe_application(
        &self,
        _target: &GuestTarget,
        _application: &agentrun_guest_wire::operations::StartApplicationRequest,
        _bound: Duration,
    ) -> Result<bool, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link probes no application".to_owned(),
        })
    }

    /// Replaces the template's application under `key`, under the environment version
    /// `restart` expects, and waits for its readiness check before `deadline`; answers the
    /// application as it then stands.
    fn replace_application(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _restart: &ApplicationRestart,
        _deadline: Instant,
    ) -> Result<GuestApplication, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link restarts no application".to_owned(),
        })
    }

    /// Tells the guest's memory guard whether it ends processes early, bounded by `bound`.
    fn set_memory_guard(
        &self,
        _target: &GuestTarget,
        _early_kill: bool,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link sets no memory guard".to_owned(),
        })
    }

    /// Tells the running guest of `target` its `settings`, bounded by `bound`: a hello on a
    /// connection of its own, since every other connection says a hello that changes nothing.
    fn tell_settings(
        &self,
        _target: &GuestTarget,
        _settings: GuestSettings,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link tells no settings".to_owned(),
        })
    }

    /// Hands the template's hooks to a booted guest before its start, under `key`, bounded by
    /// `bound`.
    fn set_hooks(
        &self,
        _target: &GuestTarget,
        _key: &str,
        _hooks: &agentrun_guest_wire::operations::SetHooksRequest,
        _bound: Duration,
    ) -> Result<(), GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link hands over no hooks".to_owned(),
        })
    }

    /// Reads a dump of each sentry of the guest (only those of `containers` where named),
    /// bounded by `bound`.
    fn sentry_dumps(
        &self,
        _target: &GuestTarget,
        _containers: Option<Vec<String>>,
        _bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::SentryDiagnostics>, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link reads no sentry dump".to_owned(),
        })
    }

    /// Takes what the guest recorded since the offer `request` confirms and renews the
    /// recording's lease, bounded by `bound`.
    fn diagnostics(
        &self,
        _target: &GuestTarget,
        _request: &agentrun_guest_wire::operations::GetDiagnosticsRequest,
        _bound: Duration,
    ) -> Result<agentrun_guest_wire::operations::GetDiagnosticsResponse, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link records no diagnostics".to_owned(),
        })
    }

    /// Reads the guest's counters: uptime, load, memory, processes, its kernel's OOM kills, the
    /// supervised commands and the hooks it ran, bounded by `bound`.
    fn metrics(
        &self,
        _target: &GuestTarget,
        _bound: Duration,
    ) -> Result<agentrun_guest_wire::operations::MetricsResponse, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link reads no metrics".to_owned(),
        })
    }

    /// A session with the guest's agent for its SDK daemon, opened within `bound`: the daemon is
    /// brought up on it, then watched on it.
    fn open_envd(
        &self,
        _target: &GuestTarget,
        _bound: Duration,
    ) -> Result<Box<dyn EnvdSession>, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link starts no SDK daemon".to_owned(),
        })
    }

    /// Posts `body` to `/init` of the daemon on the guest's `port` through the agent's
    /// forward, which waits for the port to accept, bounded by `bound`; answers the status and
    /// the start of the body.
    fn initialize_envd(
        &self,
        _target: &GuestTarget,
        _port: u16,
        _body: &str,
        _bound: Duration,
    ) -> Result<HttpAnswer, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link initializes no SDK daemon".to_owned(),
        })
    }

    /// Runs `argv` through the SDK daemon on the guest's `port` as the SDK runs a command: with
    /// the daemon's `credential` and as its default user. Answers how it ended, within `bound`.
    fn envd_command(
        &self,
        _target: &GuestTarget,
        _port: u16,
        _credential: &str,
        _argv: &[&str],
        _bound: Duration,
    ) -> Result<crate::envd::CommandAnswer, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link runs no command of an SDK daemon".to_owned(),
        })
    }

    /// Asks the daemon on the guest's `port` for `/metrics` with its `credential`, bounded by
    /// `bound`; answers the status and the body.
    fn envd_metrics(
        &self,
        _target: &GuestTarget,
        _port: u16,
        _credential: &str,
        _bound: Duration,
    ) -> Result<HttpAnswer, GuestError> {
        Err(GuestError::Unanswered {
            reason: "the agent link asks no SDK daemon".to_owned(),
        })
    }
}

/// One session with a guest's agent for its SDK daemon. A launch or an attach that finds the
/// daemon running holds its execution from then on, so that an end between any two calls is
/// not missed.
pub trait EnvdSession: Send {
    /// One start of the daemon within `bound`: the agent is given `document` to serve at the
    /// guest's metadata address first, then asked to execute `request` under `key` (whose name
    /// finds a daemon that the guest already runs). A key that the agent may have seen (`again`)
    /// is followed by an attach: the agent answers such a key from its memory, with an execution
    /// that may have ended since.
    fn launch(
        &mut self,
        key: &str,
        again: bool,
        document: &str,
        request: &agentrun_guest_wire::operations::ExecRequest,
        bound: Duration,
    ) -> Result<EnvdLaunch, GuestError>;

    /// Attaches to the daemon's `execution` within `bound`; answers whether it still runs.
    fn attach(&mut self, execution: u64, bound: Duration) -> Result<bool, GuestError>;

    /// The variables the guest's agent holds, read within `bound`.
    fn environment(&mut self, bound: Duration) -> Result<GuestEnvironment, GuestError>;

    /// Posts `body` to `/init` of the daemon on the guest's `port`, within `bound`. The end of
    /// the daemon ends the wait, and an answer after it is not the daemon's: another program may
    /// listen on its port.
    fn initialize(
        &mut self,
        port: u16,
        body: &str,
        bound: Duration,
    ) -> Result<EnvdInit, GuestError>;

    /// Holds the session without a thread of its own, and calls `ended` once with how the hold
    /// ended: the daemon's exit, or the session's loss.
    fn watch(self: Box<Self>, ended: Box<dyn FnOnce(EnvdWatchEnd) + Send>);
}

/// What the daemon made of an initialization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvdInit {
    /// It answered.
    Answered(HttpAnswer),
    /// It ended first; with the end of what it said on its standard error.
    Ended(String),
    /// The session ended first: whether the daemon runs is not known.
    Lost,
}

/// What one start of the SDK daemon found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvdLaunch {
    /// The daemon runs.
    Running {
        /// Its execution.
        execution: u64,
        /// Whether this start made it: false of a daemon found under its name, which holds what
        /// it was initialized with.
        started: bool,
    },
    /// The execution the start answered ended before the attach: it is started again.
    Ended,
}

/// How a watch of the SDK daemon ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvdWatchEnd {
    /// The daemon's execution ended: its own exit, or its liveness ended it.
    Exited,
    /// The guest's kernel ended the daemon for memory.
    OomKilled,
    /// The connection ended first: the guest went, or the link broke.
    Lost,
}

/// The status and the start of the body of an HTTP answer from a guest's port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpAnswer {
    /// The status code.
    pub status: u16,
    /// The body's first bytes, as text: a few hundred of an initialization's, a few thousand of
    /// a reading's.
    pub excerpt: String,
}

/// Where a guest of `os` that brings its own disk runs from: the place its agent names, and the
/// volume there. None for a system with no such disk.
fn system_volume(os: agentrun_vmm_ir::GuestOs) -> Option<(String, VolumeExpectation)> {
    use agentrun_vmm_ir::GuestOs;

    let (device, filesystem, source_prefix) = match os {
        GuestOs::Windows => ("C:", "NTFS", r"\\?\Volume{"),
        GuestOs::Macos => ("/System/Volumes/Data", "apfs", "/dev/disk"),
        GuestOs::Linux | GuestOs::Android => return None,
    };
    let volume = VolumeExpectation {
        filesystem,
        source_prefix,
    };
    Some((device.to_owned(), volume))
}

/// What the `Ready` of a guest of `description` must show of it on `backend`: the root its
/// layout gives, and a bound VM generation device where its kernel has a driver for one. The
/// simulated backend boots no guest kernel and is held to nothing.
pub fn ready_expectation(
    description: &agentrun_vmm_ir::VmDescription,
    backend: agentrun_vmm_ir::Backend,
) -> ReadyExpectation {
    use agentrun_vmm_ir::{Backend, DriveRole, GuestOs, PmemRole, Root, RootLayout};
    let spec = description.spec();
    let generation_device = match backend {
        Backend::Simulated => return ReadyExpectation::default(),
        Backend::Firecracker => true,
        // macOS has no driver for one.
        Backend::CloudHypervisor => matches!(
            spec.runtime.os,
            GuestOs::Linux | GuestOs::Android | GuestOs::Windows
        ),
    };
    let layout = description.layout();
    let root = match spec.root.layout() {
        RootLayout::WholeDisk => {
            let (device, volume) = system_volume(spec.runtime.os).unzip();
            RootExpectation {
                transport: RootfsTransport::WholeDisk,
                device,
                volume,
                writable: Some(true),
                dax: false,
                lower: LowerExpectation::Absent,
            }
        }
        RootLayout::OverlayUpper => {
            let (transport, device) = match &spec.root {
                Root::Block { .. } => (
                    RootfsTransport::Block,
                    layout
                        .drive(DriveRole::TemplateDisk)
                        .map(agentrun_vmm_ir::DriveSlot::guest_name),
                ),
                // The wire has no word for a pmem root.
                Root::Pmem { .. } => (
                    RootfsTransport::Unknown,
                    layout
                        .pmem()
                        .iter()
                        .find(|slot| slot.role == PmemRole::Root)
                        .map(|slot| format!("pmem{}", slot.index)),
                ),
            };
            // A sentry guest runs on a read-only root of its own, the overlay beneath it.
            let (writable, lower) = if spec.sentry {
                (None, LowerExpectation::Unreported)
            } else {
                let (devices, dax) = layout.lower_devices();
                let mut names = devices
                    .iter()
                    .map(|path| path.strip_prefix("/dev/").unwrap_or(path).to_owned());
                let lower = match names.next() {
                    None => LowerExpectation::Absent,
                    Some(device) => LowerExpectation::Present {
                        device,
                        devices: names.collect(),
                        dax,
                    },
                };
                (Some(true), lower)
            };
            RootExpectation {
                transport,
                device,
                volume: None,
                writable,
                dax: false,
                lower,
            }
        }
    };
    ReadyExpectation {
        root: Some(root),
        generation_device,
        restored: None,
    }
}

#[cfg(test)]
#[path = "guest.test.rs"]
mod tests;

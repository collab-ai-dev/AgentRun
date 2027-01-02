//! The platform interface: what a guest system gives the core. The core runs the protocol, the
//! state and every stream; a platform starts processes, opens files, takes a restore seed, holds
//! the readiness evidence, and runs the operations that are its own.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::time::Duration;

use agentrun_agent_state::SeedPlan;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, BootMarks, Confinement, FileStatRequest, FileStatResponse,
    FileWatchRequest, HookPoints, IdleReclaim, OutputStream, RootfsState, RunAs, SentryEnd,
    TransferCommit, WatchEventKind,
};
use agentrun_guest_wire::{AgentError, IdempotencyKey};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::error::unsupported;
use crate::writer::AnswerData;

/// A boxed future the platform answers with.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// A process's input, as the core writes it.
pub type ProcessInput = Box<dyn AsyncWrite + Send + Unpin>;

/// A process's output stream, as the core reads it.
pub type ProcessOutput = Box<dyn AsyncRead + Send + Unpin>;

/// An operation the platform runs: the request as the wire carries it, checked against the
/// operation schema, and its idempotency key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformOperation {
    /// The request.
    pub request: AgentRequest,
    /// The request's idempotency key.
    pub idempotency_key: IdempotencyKey,
}

impl PlatformOperation {
    /// The operation's name.
    pub fn name(&self) -> &'static str {
        self.request.operation()
    }
}

/// What `Ready` reports beside the handshake's own marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadyEvidence {
    /// The agent's boot marks.
    pub boot: BootMarks,
    /// The guest-observed root mount.
    pub rootfs: RootfsState,
    /// Whether the kernel binds a VM generation device.
    pub vm_generation_device: bool,
    /// The hook points the agent holds; the core answers its own where the platform names
    /// none.
    pub hooks: Option<HookPoints>,
}

/// How a process's streams are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchKind {
    /// A stdin pipe, stdout and stderr, in a process group of its own.
    Pipes,
    /// One PTY master, in a session of its own with the PTY as its terminal.
    Pty {
        /// Rows.
        rows: u16,
        /// Columns.
        columns: u16,
    },
}

/// One process to start, built from a request before anything starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchSpec {
    /// Its streams.
    pub kind: LaunchKind,
    /// The program and its arguments.
    pub argv: Vec<String>,
    /// The request's environment, over the platform's defaults.
    pub env: Vec<(String, String)>,
    /// The working directory.
    pub cwd: Option<String>,
    /// Who it runs as.
    pub run_as: Option<RunAs>,
    /// How it is confined.
    pub confinement: Option<Confinement>,
    /// Its OOM score adjustment.
    pub oom_score_adj: Option<i32>,
    /// Whether it is held together with everything it starts.
    pub whole_tree: WholeTree,
}

/// Whether a process is held together with everything it starts: a kill then reaches all of it,
/// also a program that began a session of its own, and its CPU time is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WholeTree {
    /// A kill reaches its group, or its session.
    Unasked,
    /// Where the platform can.
    Preferred,
    /// A start that cannot is refused.
    Required,
}

/// A signal the core sends a process's group or session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// SIGTERM.
    Terminate,
    /// SIGKILL.
    Kill,
}

/// How a process's leader ended. It has no default: 0 says that it did well, which nobody may make
/// up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    /// Its exit status, or 128 plus the signal that ended it; -1 when it never ran, or when how it
    /// ended is not known.
    pub code: i64,
    /// Why it never ran, or why its end is not known.
    pub setup_error: Option<String>,
}

impl ExitInfo {
    /// The end by `code`.
    pub fn ended(code: i64) -> ExitInfo {
        ExitInfo {
            code,
            setup_error: None,
        }
    }

    /// An end that nobody saw, or a process that never ran.
    pub fn unknown(why: impl Into<String>) -> ExitInfo {
        ExitInfo {
            code: -1,
            setup_error: Some(why.into()),
        }
    }
}

/// The handle of a started process.
pub trait ProcessControl: Send + Sync + 'static {
    /// Signals the process's group, and the whole session of one that leads a session. SIGKILL
    /// reaches everything that a process of a whole tree started. A leader that was reaped names
    /// nobody any more: nothing is signalled.
    fn signal(&self, signal: Signal) -> io::Result<()>;

    /// Sets a PTY's size.
    fn resize(&self, rows: u16, columns: u16) -> io::Result<()>;

    /// Resolves once the leader ended, without releasing its status: a leader stays unreaped
    /// until its output drains. Called once.
    fn exited(&self) -> BoxFuture<ExitInfo>;

    /// Releases the leader once its output drained.
    fn reap(&self);

    /// Ends what the process left running, after its leader was reaped: what is still of its
    /// group, of the session of one that led a session, and of a whole tree. Answers whether it
    /// ended anything. A platform that cannot tell them from another's processes ends nothing.
    fn end_left(&self) -> bool {
        false
    }

    /// Resolves once nothing of a whole tree runs, or after `most`: what was killed may hold its
    /// ports for a moment. At once for any other process.
    fn emptied(&self, most: Duration) -> BoxFuture<()> {
        let _ = most;
        Box::pin(std::future::ready(()))
    }

    /// Whether the leader ended for memory as `ended`: by the kernel, whose log may tell it after
    /// the end is seen, or by the platform itself (a process the sentry ended for memory). Asked
    /// once the leader ended, before its end is told and before it is reaped.
    fn oom_killed(&self, ended: &ExitInfo) -> bool {
        let _ = ended;
        false
    }

    /// The CPU time that a whole tree used, in processes that ended as well; none where the
    /// platform does not count it. Asked before the leader is reaped.
    fn cpu_time(&self) -> Option<Duration> {
        None
    }

    /// How the sentry ended that the process ran in, where that ended the process. Asked once the
    /// leader ended.
    fn sentry_end(&self) -> Option<SentryEnd> {
        None
    }
}

/// A started process: its leader's PID, its streams and its handle.
pub struct SpawnedProcess {
    /// The leader's PID; 0 for a leader with no guest PID (a process inside the sentry), which
    /// no OOM kill of the kernel's log names.
    pub pid: u32,
    /// Its input: the stdin pipe or the PTY master.
    pub input: Option<ProcessInput>,
    /// Its output streams.
    pub outputs: Vec<(OutputStream, ProcessOutput)>,
    /// Its handle.
    pub control: Box<dyn ProcessControl>,
}

impl std::fmt::Debug for SpawnedProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpawnedProcess")
            .field("pid", &self.pid)
            .field("input", &self.input.is_some())
            .field(
                "outputs",
                &self
                    .outputs
                    .iter()
                    .map(|(stream, _)| *stream)
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// Why a start failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnError {
    /// The refusal.
    pub error: AgentError,
    /// Whether a child may exist: the start's outcome cannot be known.
    pub indeterminate: bool,
}

impl SpawnError {
    /// A start that failed before any child existed.
    pub fn refused(error: AgentError) -> SpawnError {
        SpawnError {
            error,
            indeterminate: false,
        }
    }
}

/// How an upload opens its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadOpen {
    /// The file.
    pub path: String,
    /// In place or atomic.
    pub commit: TransferCommit,
    /// Whether a missing file is created.
    pub create: bool,
    /// Whether an in-place upload first cuts the file.
    pub truncate: bool,
    /// The permission bits of a file it creates.
    pub mode: Option<u32>,
    /// The transfer, which names an atomic upload's file beside the target.
    pub transfer_id: u64,
}

/// An upload's file. Its calls block; the core makes them on the blocking pool, one job of an
/// upload at a time, and never calls `fsync`. One that is dropped without a commit leaves no more
/// behind than one that was aborted.
pub trait UploadSink: Send + 'static {
    /// Writes `data` at `offset`.
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()>;

    /// The last byte was written: an atomic upload renames its file over the target.
    fn commit(self: Box<Self>) -> io::Result<()>;

    /// The upload failed or was reclaimed: an atomic upload removes its file.
    fn abort(self: Box<Self>);
}

/// A download's file. Its calls block.
pub trait DownloadSource: Send + 'static {
    /// Reads at `offset` into `buf`; 0 at the end of the file.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize>;
}

/// A change under a file watch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// What happened.
    pub kind: WatchEventKind,
    /// What it happened to, below the path that the watch names.
    pub path: String,
}

/// A watch of a file or a directory, which ends as it is dropped. Dropping it blocks.
pub trait FileWatcher: Send + 'static {
    /// Waits for changes and answers them in their order; an error ends the watch. A wait that is
    /// given up loses none: the next one answers them.
    fn next(&mut self) -> Pin<Box<dyn Future<Output = io::Result<Vec<FileChange>>> + Send + '_>>;
}

/// A guest system under the core.
pub trait GuestPlatform: Send + Sync + 'static {
    /// The agent's build, for `HelloAck`.
    fn build(&self) -> String;

    /// The evidence `Ready` reports.
    fn ready_evidence(&self) -> ReadyEvidence;

    /// Microseconds since the guest booted.
    fn uptime_us(&self) -> u64;

    /// Takes a restore seed: system calls that wait on no device, made by the reader itself. A
    /// guest whose node binds it by another way refuses every seed.
    fn take_seed(&self, plan: &SeedPlan) -> Result<(), AgentError>;

    /// The restore the guest is bound to where the node bound it by another way than a seed: a
    /// service is bound on the management port. `Ready` names it.
    fn bound_restore_id(&self) -> Option<String> {
        None
    }

    /// Has the resting guest give back what its CPUs' free lists hold every `secs` seconds; 0 is
    /// never. The node says it to every guest and no sandbox asks for it, so a guest that keeps no
    /// such lists has nothing to do and starts as well. The reader calls it, so it waits for nothing.
    fn trim_free_lists_every(&self, _secs: u32) {}

    /// Says when the resting guest gives back what its kernel caches; `after_secs` 0 is never.
    /// The reader calls it, so it waits for nothing.
    fn reclaim_idle_caches(&self, when: IdleReclaim) -> Result<(), AgentError> {
        if when.after_secs == 0 {
            return Ok(());
        }
        Err(unsupported("this guest gives back no caches"))
    }

    /// Starts a process.
    fn spawn(&self, spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>>;

    /// Opens an upload's file. Blocks.
    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError>;

    /// Opens a download's file: the source and the file's size. Blocks.
    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError>;

    /// A path's metadata. Blocks.
    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError>;

    /// Watches a file or a directory. Blocks; called on the runtime.
    fn watch_files(&self, _request: &FileWatchRequest) -> Result<Box<dyn FileWatcher>, AgentError> {
        Err(unsupported("this guest watches no files"))
    }

    /// Runs an ordinary operation the core does not run itself.
    fn operate(
        &self,
        operation: PlatformOperation,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        let name = operation.name();
        Box::pin(async move { Err(unsupported(format!("this guest does not run `{name}`"))) })
    }

    /// Runs an ordinary operation that puts bytes before its answer: into `data`, in their order.
    fn operate_streaming(
        &self,
        operation: PlatformOperation,
        data: AnswerData,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        drop(data);
        self.operate(operation)
    }

    /// Runs a lifecycle or recovery operation, on a thread of its own. Blocks.
    fn operate_blocking(&self, operation: PlatformOperation) -> Result<AgentResponse, AgentError> {
        Err(unsupported(format!(
            "this guest does not run `{}`",
            operation.name()
        )))
    }

    /// The sandbox environment that every process takes under its request's own, and a hook's
    /// under the hooks'.
    fn sandbox_environment(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// What the guest's own state holds of every supervised liveness check: its filesystems are
    /// frozen, or its workload is stopped. It waits for nothing.
    fn check_holds(&self) -> crate::CheckHolds {
        crate::CheckHolds::default()
    }

    /// The group that holds the SDK daemon, where the guest can stop one. Asked once.
    fn daemon_group(&self) -> Option<Box<dyn crate::rest::DaemonGroup>> {
        None
    }

    /// A line for the agent's log.
    fn note(&self, _line: &str) {}
}

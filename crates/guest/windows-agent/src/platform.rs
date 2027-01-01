//! The platform interface: what the system gives the service's server. The server runs the
//! protocol, the state and every stream; a platform starts processes, opens files, sets the
//! clock and the network, reads the VM generation counter and holds the readiness evidence.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::sync::Arc;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    BootMarks, FileStatRequest, FileStatResponse, RootfsState, TransferCommit,
};

use crate::binding::Generation;
use crate::network::NetworkPlan;

/// What `Ready` reports beside the handshake's own marks: a writable NTFS system volume and its
/// identity, and whether the VM generation device is present.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readiness {
    /// The system volume.
    pub rootfs: RootfsState,
    /// Whether the VM generation counter's device opens.
    pub vm_generation_device: bool,
}

/// One execution to start, built from a request before anything starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchSpec {
    /// The absolute executable and its arguments.
    pub argv: Vec<String>,
    /// The request's environment, over the service's own.
    pub env: Option<BTreeMap<String, String>>,
    /// The working directory.
    pub cwd: Option<String>,
}

/// The handle of a started execution.
pub trait ProcessControl: Send + Sync + 'static {
    /// Ends the execution and everything it started.
    fn kill(&self) -> io::Result<()>;

    /// Blocks until the execution's own process exits: its exit code. Called once.
    fn wait(&self) -> io::Result<u32>;

    /// The execution's own process exited: ends what it left behind.
    fn end_descendants(&self);
}

/// A started execution: its process ID, its pipes and its handle.
pub struct Spawned {
    /// The process ID.
    pub pid: u32,
    /// Its standard input.
    pub stdin: Box<dyn Write + Send>,
    /// Its standard output.
    pub stdout: Box<dyn Read + Send>,
    /// Its standard error.
    pub stderr: Box<dyn Read + Send>,
    /// Its handle.
    pub control: Arc<dyn ProcessControl>,
}

impl std::fmt::Debug for Spawned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spawned").field("pid", &self.pid).finish()
    }
}

/// Why a start failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnError {
    /// The refusal.
    pub error: AgentError,
    /// Whether a process may exist: the start's outcome cannot be known.
    pub indeterminate: bool,
}

impl SpawnError {
    /// A start that failed before any process existed.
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
    /// In place, or atomic: written beside the target and moved over it.
    pub commit: TransferCommit,
    /// Whether a missing file is created.
    pub create: bool,
    /// Whether an in-place upload first cuts the file.
    pub truncate: bool,
}

/// An upload's file. Its calls block; one writer calls them at a time.
pub trait UploadSink: Send + 'static {
    /// Writes `data` at `offset`.
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()>;

    /// The last byte was written: an atomic upload moves its file over the target.
    fn commit(self: Box<Self>) -> io::Result<()>;

    /// The upload failed or was forgotten: an atomic upload removes its file.
    fn abort(self: Box<Self>);
}

/// A download's file. Its calls block.
pub trait DownloadSource: Send + 'static {
    /// Reads at `offset` into `buf`; 0 at the end of the file.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize>;
}

/// A guest system under the server.
pub trait Platform: Send + Sync + 'static {
    /// The agent's build, for `HelloAck`.
    fn build(&self) -> String;

    /// Microseconds since the guest booted.
    fn uptime_us(&self) -> u64;

    /// The readiness evidence, checked: a refusal answers in place of `Ready`.
    fn readiness(&self) -> Result<Readiness, AgentError>;

    /// Checks a path a request names: an executable, a directory or a file.
    fn check_path(&self, path: &str) -> Result<(), AgentError>;

    /// Starts an execution. Blocks.
    fn spawn(&self, spec: &LaunchSpec) -> Result<Spawned, SpawnError>;

    /// Opens an upload's file. Blocks.
    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError>;

    /// Opens a download's file: the source and the file's size. Blocks.
    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError>;

    /// A path's metadata. Blocks.
    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError>;

    /// The guest's wall clock, in nanoseconds since the Unix epoch.
    fn now_unix_nanos(&self) -> u64;

    /// Sets the guest's clock (UTC).
    fn set_clock(&self, unix_nanos: u64) -> Result<(), AgentError>;

    /// Applies a native network to the guest's one NIC.
    fn apply_network(&self, plan: &NetworkPlan) -> Result<(), AgentError>;

    /// Reads the VM generation counter, which is never zero: a zero says that nothing wrote it.
    fn generation_counter(&self) -> Result<Generation, AgentError>;

    /// Whether the guest holds a desktop's ownership record.
    fn has_desktop(&self) -> bool;

    /// Revokes the desktop access a clone inherited, through the desktop helper.
    fn revoke_desktop(&self, sandbox_id: &str) -> Result<(), AgentError>;

    /// A line for the service's log.
    fn note(&self, _line: &str) {}

    /// Starts a thread that serves an execution. A system short of memory refuses one.
    fn start_thread(
        &self,
        name: &str,
        stack: usize,
        work: Box<dyn FnOnce() + Send>,
    ) -> io::Result<()> {
        std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(stack)
            .spawn(work)
            .map(drop)
    }
}

/// The boot marks of a service that started at `started_us` and bound its listeners at
/// `ready_us` of the guest's uptime.
pub fn boot_marks(started_us: u64, ready_us: u64) -> BootMarks {
    BootMarks {
        agent_start_uptime_us: started_us,
        ready_uptime_us: ready_us,
    }
}

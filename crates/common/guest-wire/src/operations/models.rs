// Generated from specs/json/agent-operations.schema.json by `npm run codegen`. Never edit by hand.

//! The guest wire's control frames and operation payloads: one type per definition of the operation schema, and one
//! per inline member of a tagged union. Every object but the greeting refuses an unknown field and every optional field refuses
//! `null`; the validation module checks the patterns, lengths, bounds and counts the types do not carry.

#![forbid(unsafe_code)]
// A union holds its members unboxed: a frame is decoded once and moved, never copied by size.
#![allow(clippy::large_enum_variant)]

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentError {
    pub code: AgentErrorCode,
    pub message: String,
    pub retryable: bool,
}

/// resource_exhausted: refused before anything started, because a cap on connections, operations, processes, watches, waiters or unknown outcomes was reached; nothing changed and retryable is true. indeterminate: the operation may have taken effect and whether it did cannot be known, for example a process was started and then could not be driven; retryable is false, and an operation remembered under an idempotency key keeps answering indeterminate for that key. conflict: the request contradicts current state, or reuses an idempotency key with a different request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AgentErrorCode {
    #[serde(rename = "invalid_request")]
    InvalidRequest,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "conflict")]
    Conflict,
    #[serde(rename = "permission_denied")]
    PermissionDenied,
    #[serde(rename = "resource_exhausted")]
    ResourceExhausted,
    #[serde(rename = "unsupported")]
    Unsupported,
    #[serde(rename = "indeterminate")]
    Indeterminate,
    #[serde(rename = "internal")]
    Internal,
}

impl AgentErrorCode {
    /// Every value, in the schema's order.
    pub const ALL: [AgentErrorCode; 8] = [
        AgentErrorCode::InvalidRequest,
        AgentErrorCode::NotFound,
        AgentErrorCode::Conflict,
        AgentErrorCode::PermissionDenied,
        AgentErrorCode::ResourceExhausted,
        AgentErrorCode::Unsupported,
        AgentErrorCode::Indeterminate,
        AgentErrorCode::Internal,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            AgentErrorCode::InvalidRequest => "invalid_request",
            AgentErrorCode::NotFound => "not_found",
            AgentErrorCode::Conflict => "conflict",
            AgentErrorCode::PermissionDenied => "permission_denied",
            AgentErrorCode::ResourceExhausted => "resource_exhausted",
            AgentErrorCode::Unsupported => "unsupported",
            AgentErrorCode::Indeterminate => "indeterminate",
            AgentErrorCode::Internal => "internal",
        }
    }
}

impl std::fmt::Display for AgentErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", content = "payload", deny_unknown_fields)]
pub enum AgentRequest {
    #[serde(rename = "probe")]
    Probe,
    #[serde(rename = "service_bootstrap")]
    ServiceBootstrap(ServiceBootstrap),
    #[serde(rename = "service_resume")]
    ServiceResume(ServiceResume),
    #[serde(rename = "get_metrics")]
    GetMetrics,
    #[serde(rename = "get_diagnostics")]
    GetDiagnostics(GetDiagnosticsRequest),
    #[serde(rename = "get_sentry_dumps")]
    GetSentryDumps(GetSentryDumpsRequest),
    #[serde(rename = "set_memory_guard")]
    SetMemoryGuard(SetMemoryGuardRequest),
    #[serde(rename = "mount_filesystems")]
    MountFilesystems(MountFilesystemsRequest),
    #[serde(rename = "unmount_filesystems")]
    UnmountFilesystems(UnmountFilesystemsRequest),
    #[serde(rename = "mount_block")]
    MountBlock(MountBlockRequest),
    #[serde(rename = "unmount_block")]
    UnmountBlock(UnmountBlockRequest),
    #[serde(rename = "write_back_block")]
    WriteBackBlock(WriteBackBlockRequest),
    #[serde(rename = "mount_nfs")]
    MountNfs(MountNfsRequest),
    #[serde(rename = "unmount_nfs")]
    UnmountNfs(UnmountNfsRequest),
    #[serde(rename = "place_nfs_placeholders")]
    PlaceNfsPlaceholders(PlaceNfsPlaceholdersRequest),
    #[serde(rename = "mount_toolkits")]
    MountToolkits(MountToolkitsRequest),
    #[serde(rename = "mount_export")]
    MountExport(MountExportRequest),
    #[serde(rename = "wait_filesystem_devices")]
    WaitFilesystemDevices(WaitFilesystemDevicesRequest),
    #[serde(rename = "reclaim_guest")]
    ReclaimGuest(ReclaimGuestRequest),
    #[serde(rename = "quiesce_guest")]
    QuiesceGuest(QuiesceGuestRequest),
    #[serde(rename = "thaw_guest")]
    ThawGuest(ThawGuestRequest),
    #[serde(rename = "hold_workload")]
    HoldWorkload(HoldWorkloadRequest),
    #[serde(rename = "release_workload")]
    ReleaseWorkload(ReleaseWorkloadRequest),
    #[serde(rename = "set_online_vcpus")]
    SetOnlineVcpus(SetOnlineVcpusRequest),
    #[serde(rename = "set_online_memory")]
    SetOnlineMemory(SetOnlineMemoryRequest),
    #[serde(rename = "set_environment")]
    SetEnvironment(SetEnvironmentRequest),
    #[serde(rename = "set_hooks")]
    SetHooks(SetHooksRequest),
    #[serde(rename = "run_hook")]
    RunHook(RunHookRequest),
    #[serde(rename = "start_application")]
    StartApplication(StartApplicationRequest),
    #[serde(rename = "get_application")]
    GetApplication,
    #[serde(rename = "restart_application")]
    RestartApplication(RestartApplicationRequest),
    #[serde(rename = "serve_metadata")]
    ServeMetadata(ServeMetadataPayload),
    #[serde(rename = "execute")]
    Execute(ExecRequest),
    #[serde(rename = "create_session")]
    CreateSession(CreateSessionRequest),
    #[serde(rename = "resize_pty")]
    ResizePty(ResizePtyPayload),
    #[serde(rename = "close_session")]
    CloseSession(CloseSessionPayload),
    #[serde(rename = "attach")]
    Attach(AttachRequest),
    #[serde(rename = "open_transfer")]
    OpenTransfer(OpenTransferRequest),
    #[serde(rename = "stat_file")]
    StatFile(FileStatRequest),
    #[serde(rename = "watch_files")]
    WatchFiles(FileWatchRequest),
    #[serde(rename = "create_workspace")]
    CreateWorkspace(WorkspaceCreateRequest),
    #[serde(rename = "diff_workspace")]
    DiffWorkspace(WorkspaceRequest),
    #[serde(rename = "commit_workspace")]
    CommitWorkspace(WorkspaceRequest),
    #[serde(rename = "delete_workspace")]
    DeleteWorkspace(WorkspaceRequest),
}

impl AgentRequest {
    /// Every value of `operation`, in the schema's order.
    pub const OPERATIONS: [&'static str; 44] = [
        "probe",
        "service_bootstrap",
        "service_resume",
        "get_metrics",
        "get_diagnostics",
        "get_sentry_dumps",
        "set_memory_guard",
        "mount_filesystems",
        "unmount_filesystems",
        "mount_block",
        "unmount_block",
        "write_back_block",
        "mount_nfs",
        "unmount_nfs",
        "place_nfs_placeholders",
        "mount_toolkits",
        "mount_export",
        "wait_filesystem_devices",
        "reclaim_guest",
        "quiesce_guest",
        "thaw_guest",
        "hold_workload",
        "release_workload",
        "set_online_vcpus",
        "set_online_memory",
        "set_environment",
        "set_hooks",
        "run_hook",
        "start_application",
        "get_application",
        "restart_application",
        "serve_metadata",
        "execute",
        "create_session",
        "resize_pty",
        "close_session",
        "attach",
        "open_transfer",
        "stat_file",
        "watch_files",
        "create_workspace",
        "diff_workspace",
        "commit_workspace",
        "delete_workspace",
    ];

    /// The value of `operation` this AgentRequest carries.
    pub const fn operation(&self) -> &'static str {
        match self {
            AgentRequest::Probe => "probe",
            AgentRequest::ServiceBootstrap(_) => "service_bootstrap",
            AgentRequest::ServiceResume(_) => "service_resume",
            AgentRequest::GetMetrics => "get_metrics",
            AgentRequest::GetDiagnostics(_) => "get_diagnostics",
            AgentRequest::GetSentryDumps(_) => "get_sentry_dumps",
            AgentRequest::SetMemoryGuard(_) => "set_memory_guard",
            AgentRequest::MountFilesystems(_) => "mount_filesystems",
            AgentRequest::UnmountFilesystems(_) => "unmount_filesystems",
            AgentRequest::MountBlock(_) => "mount_block",
            AgentRequest::UnmountBlock(_) => "unmount_block",
            AgentRequest::WriteBackBlock(_) => "write_back_block",
            AgentRequest::MountNfs(_) => "mount_nfs",
            AgentRequest::UnmountNfs(_) => "unmount_nfs",
            AgentRequest::PlaceNfsPlaceholders(_) => "place_nfs_placeholders",
            AgentRequest::MountToolkits(_) => "mount_toolkits",
            AgentRequest::MountExport(_) => "mount_export",
            AgentRequest::WaitFilesystemDevices(_) => "wait_filesystem_devices",
            AgentRequest::ReclaimGuest(_) => "reclaim_guest",
            AgentRequest::QuiesceGuest(_) => "quiesce_guest",
            AgentRequest::ThawGuest(_) => "thaw_guest",
            AgentRequest::HoldWorkload(_) => "hold_workload",
            AgentRequest::ReleaseWorkload(_) => "release_workload",
            AgentRequest::SetOnlineVcpus(_) => "set_online_vcpus",
            AgentRequest::SetOnlineMemory(_) => "set_online_memory",
            AgentRequest::SetEnvironment(_) => "set_environment",
            AgentRequest::SetHooks(_) => "set_hooks",
            AgentRequest::RunHook(_) => "run_hook",
            AgentRequest::StartApplication(_) => "start_application",
            AgentRequest::GetApplication => "get_application",
            AgentRequest::RestartApplication(_) => "restart_application",
            AgentRequest::ServeMetadata(_) => "serve_metadata",
            AgentRequest::Execute(_) => "execute",
            AgentRequest::CreateSession(_) => "create_session",
            AgentRequest::ResizePty(_) => "resize_pty",
            AgentRequest::CloseSession(_) => "close_session",
            AgentRequest::Attach(_) => "attach",
            AgentRequest::OpenTransfer(_) => "open_transfer",
            AgentRequest::StatFile(_) => "stat_file",
            AgentRequest::WatchFiles(_) => "watch_files",
            AgentRequest::CreateWorkspace(_) => "create_workspace",
            AgentRequest::DiffWorkspace(_) => "diff_workspace",
            AgentRequest::CommitWorkspace(_) => "commit_workspace",
            AgentRequest::DeleteWorkspace(_) => "delete_workspace",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", content = "payload", deny_unknown_fields)]
pub enum AgentResponse {
    #[serde(rename = "alive")]
    Alive,
    #[serde(rename = "service_bootstrapped")]
    ServiceBootstrapped(ServiceBootstrapped),
    #[serde(rename = "service_resumed")]
    ServiceResumed(ServiceResumed),
    #[serde(rename = "metrics")]
    Metrics(MetricsResponse),
    #[serde(rename = "diagnostics")]
    Diagnostics(GetDiagnosticsResponse),
    #[serde(rename = "sentry_dumps")]
    SentryDumps(GetSentryDumpsResponse),
    #[serde(rename = "memory_guard_set")]
    MemoryGuardSet,
    #[serde(rename = "filesystems_mounted")]
    FilesystemsMounted(MountFilesystemsResponse),
    #[serde(rename = "filesystems_unmounted")]
    FilesystemsUnmounted(UnmountFilesystemsResponse),
    #[serde(rename = "block_mounted")]
    BlockMounted(MountBlockResponse),
    #[serde(rename = "block_unmounted")]
    BlockUnmounted(UnmountBlockResponse),
    #[serde(rename = "block_written_back")]
    BlockWrittenBack(WriteBackBlockResponse),
    #[serde(rename = "nfs_mounted")]
    NfsMounted(MountNfsResponse),
    #[serde(rename = "nfs_unmounted")]
    NfsUnmounted(UnmountNfsResponse),
    #[serde(rename = "nfs_placeholders_placed")]
    NfsPlaceholdersPlaced(PlaceNfsPlaceholdersResponse),
    #[serde(rename = "toolkits_mounted")]
    ToolkitsMounted(MountToolkitsResponse),
    #[serde(rename = "export_mounted")]
    ExportMounted(MountExportResponse),
    #[serde(rename = "guest_reclaimed")]
    GuestReclaimed(ReclaimGuestResponse),
    #[serde(rename = "guest_quiesced")]
    GuestQuiesced(QuiesceGuestResponse),
    #[serde(rename = "guest_thawed")]
    GuestThawed(ThawGuestResponse),
    #[serde(rename = "workload_held")]
    WorkloadHeld(HoldWorkloadResponse),
    #[serde(rename = "workload_released")]
    WorkloadReleased(ReleaseWorkloadResponse),
    #[serde(rename = "online_vcpus_set")]
    OnlineVcpusSet(SetOnlineVcpusResponse),
    #[serde(rename = "online_memory_set")]
    OnlineMemorySet(SetOnlineMemoryResponse),
    #[serde(rename = "filesystem_devices_ready")]
    FilesystemDevicesReady(WaitFilesystemDevicesResponse),
    #[serde(rename = "environment_set")]
    EnvironmentSet(EnvironmentSnapshot),
    #[serde(rename = "hooks_set")]
    HooksSet,
    #[serde(rename = "metadata_served")]
    MetadataServed,
    #[serde(rename = "hook_ran")]
    HookRan(RunHookResponse),
    #[serde(rename = "application")]
    Application(ApplicationStatus),
    #[serde(rename = "exec_accepted")]
    ExecAccepted(ExecAccepted),
    #[serde(rename = "session_created")]
    SessionCreated(CreateSessionResponse),
    #[serde(rename = "session_input_accepted")]
    SessionInputAccepted,
    #[serde(rename = "pty_resized")]
    PtyResized,
    #[serde(rename = "session_closed")]
    SessionClosed(CloseSessionResponse),
    #[serde(rename = "attached")]
    Attached(AttachResponse),
    #[serde(rename = "upload_opened")]
    UploadOpened(UploadOpened),
    #[serde(rename = "download_opened")]
    DownloadOpened(DownloadOpened),
    #[serde(rename = "upload_completed")]
    UploadCompleted(TransferResult),
    #[serde(rename = "file_stat")]
    FileStat(FileStatResponse),
    #[serde(rename = "file_watch_started")]
    FileWatchStarted(FileWatchResponse),
    #[serde(rename = "workspace_created")]
    WorkspaceCreated(WorkspaceCreateResponse),
    #[serde(rename = "workspace_diff")]
    WorkspaceDiff(WorkspaceDiffResponse),
    #[serde(rename = "workspace_committed")]
    WorkspaceCommitted(WorkspaceCommitResponse),
    #[serde(rename = "workspace_deleted")]
    WorkspaceDeleted(WorkspaceDeleteResponse),
}

impl AgentResponse {
    /// Every value of `operation`, in the schema's order.
    pub const OPERATIONS: [&'static str; 45] = [
        "alive",
        "service_bootstrapped",
        "service_resumed",
        "metrics",
        "diagnostics",
        "sentry_dumps",
        "memory_guard_set",
        "filesystems_mounted",
        "filesystems_unmounted",
        "block_mounted",
        "block_unmounted",
        "block_written_back",
        "nfs_mounted",
        "nfs_unmounted",
        "nfs_placeholders_placed",
        "toolkits_mounted",
        "export_mounted",
        "guest_reclaimed",
        "guest_quiesced",
        "guest_thawed",
        "workload_held",
        "workload_released",
        "online_vcpus_set",
        "online_memory_set",
        "filesystem_devices_ready",
        "environment_set",
        "hooks_set",
        "metadata_served",
        "hook_ran",
        "application",
        "exec_accepted",
        "session_created",
        "session_input_accepted",
        "pty_resized",
        "session_closed",
        "attached",
        "upload_opened",
        "download_opened",
        "upload_completed",
        "file_stat",
        "file_watch_started",
        "workspace_created",
        "workspace_diff",
        "workspace_committed",
        "workspace_deleted",
    ];

    /// The value of `operation` this AgentResponse carries.
    pub const fn operation(&self) -> &'static str {
        match self {
            AgentResponse::Alive => "alive",
            AgentResponse::ServiceBootstrapped(_) => "service_bootstrapped",
            AgentResponse::ServiceResumed(_) => "service_resumed",
            AgentResponse::Metrics(_) => "metrics",
            AgentResponse::Diagnostics(_) => "diagnostics",
            AgentResponse::SentryDumps(_) => "sentry_dumps",
            AgentResponse::MemoryGuardSet => "memory_guard_set",
            AgentResponse::FilesystemsMounted(_) => "filesystems_mounted",
            AgentResponse::FilesystemsUnmounted(_) => "filesystems_unmounted",
            AgentResponse::BlockMounted(_) => "block_mounted",
            AgentResponse::BlockUnmounted(_) => "block_unmounted",
            AgentResponse::BlockWrittenBack(_) => "block_written_back",
            AgentResponse::NfsMounted(_) => "nfs_mounted",
            AgentResponse::NfsUnmounted(_) => "nfs_unmounted",
            AgentResponse::NfsPlaceholdersPlaced(_) => "nfs_placeholders_placed",
            AgentResponse::ToolkitsMounted(_) => "toolkits_mounted",
            AgentResponse::ExportMounted(_) => "export_mounted",
            AgentResponse::GuestReclaimed(_) => "guest_reclaimed",
            AgentResponse::GuestQuiesced(_) => "guest_quiesced",
            AgentResponse::GuestThawed(_) => "guest_thawed",
            AgentResponse::WorkloadHeld(_) => "workload_held",
            AgentResponse::WorkloadReleased(_) => "workload_released",
            AgentResponse::OnlineVcpusSet(_) => "online_vcpus_set",
            AgentResponse::OnlineMemorySet(_) => "online_memory_set",
            AgentResponse::FilesystemDevicesReady(_) => "filesystem_devices_ready",
            AgentResponse::EnvironmentSet(_) => "environment_set",
            AgentResponse::HooksSet => "hooks_set",
            AgentResponse::MetadataServed => "metadata_served",
            AgentResponse::HookRan(_) => "hook_ran",
            AgentResponse::Application(_) => "application",
            AgentResponse::ExecAccepted(_) => "exec_accepted",
            AgentResponse::SessionCreated(_) => "session_created",
            AgentResponse::SessionInputAccepted => "session_input_accepted",
            AgentResponse::PtyResized => "pty_resized",
            AgentResponse::SessionClosed(_) => "session_closed",
            AgentResponse::Attached(_) => "attached",
            AgentResponse::UploadOpened(_) => "upload_opened",
            AgentResponse::DownloadOpened(_) => "download_opened",
            AgentResponse::UploadCompleted(_) => "upload_completed",
            AgentResponse::FileStat(_) => "file_stat",
            AgentResponse::FileWatchStarted(_) => "file_watch_started",
            AgentResponse::WorkspaceCreated(_) => "workspace_created",
            AgentResponse::WorkspaceDiff(_) => "workspace_diff",
            AgentResponse::WorkspaceCommitted(_) => "workspace_committed",
            AgentResponse::WorkspaceDeleted(_) => "workspace_deleted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ApplicationPhase {
    #[serde(rename = "absent")]
    Absent,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "stopping")]
    Stopping,
    #[serde(rename = "starting")]
    Starting,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "failed")]
    Failed,
}

impl ApplicationPhase {
    /// Every value, in the schema's order.
    pub const ALL: [ApplicationPhase; 6] = [
        ApplicationPhase::Absent,
        ApplicationPhase::Running,
        ApplicationPhase::Stopping,
        ApplicationPhase::Starting,
        ApplicationPhase::Ready,
        ApplicationPhase::Failed,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            ApplicationPhase::Absent => "absent",
            ApplicationPhase::Running => "running",
            ApplicationPhase::Stopping => "stopping",
            ApplicationPhase::Starting => "starting",
            ApplicationPhase::Ready => "ready",
            ApplicationPhase::Failed => "failed",
        }
    }
}

impl std::fmt::Display for ApplicationPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ApplicationProbe {
    /// Passes when this command exits 0.
    #[serde(rename = "exec")]
    Exec(ExecHookAction),
    /// Passes when a connection to port of the guest's loopback (127.0.0.1, then ::1) is accepted within the timeout.
    #[serde(rename = "tcp")]
    Tcp(TcpLivenessProbe),
    /// Passes when a GET of path from port of the guest's loopback (127.0.0.1, then ::1) answers a 2xx status within the timeout.
    #[serde(rename = "http")]
    Http(HttpLivenessProbe),
}

impl ApplicationProbe {
    /// Every value of `kind`, in the schema's order.
    pub const KINDS: [&'static str; 3] = ["exec", "tcp", "http"];

    /// The value of `kind` this ApplicationProbe carries.
    pub const fn kind(&self) -> &'static str {
        match self {
            ApplicationProbe::Exec(_) => "exec",
            ApplicationProbe::Tcp(_) => "tcp",
            ApplicationProbe::Http(_) => "http",
        }
    }
}

/// The fixed application readiness check; HTTP uses GET on loopback.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationReadiness {
    pub probe: ApplicationProbe,
    pub period_ms: u32,
    pub timeout_ms: u32,
}

/// Application generation and the environment selected for its launch, without configuration values. Running is an initial launch whose readiness the node owns. Ready acknowledges an explicit restart readiness check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationStatus {
    pub generation: u64,
    pub phase: ApplicationPhase,
    pub environment_epoch: String,
    pub environment_revision: u64,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub execution_id: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub failure: Option<String>,
    /// The code the application's process ended with, where its end is why the phase is failed.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub exit_code: Option<i64>,
    /// The last of what that process wrote to its standard error, for who asked for the start. It is the workload's own text: the host logs none of it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_output: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub operation_id: Option<String>,
}

/// Optional stop command, run as the application user in its directory with current defaults. A nonzero exit or timeout aborts restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationStop {
    pub argv: Vec<String>,
    pub timeout_ms: u32,
}

/// Take over a process's output and input on this connection. A process belongs to the sandbox, not to the connection that started it, so it survives that connection and any client can attach to it by id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachRequest {
    pub kind: ProcessKind,
    pub id: u64,
    /// Where the caller's copy of each stream ends. A stream it does not name is replayed from its first retained byte.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub output: Option<Vec<StreamOffset>>,
    /// The most bytes of each output stream that the agent sends past what the client granted: the first credit of a stream is the offset it starts at and this. The client raises it with `output_credit` frames as it takes the bytes. Absent sends what there is, as fast as the connection takes it. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub output_window: Option<u64>,
    /// Sends the exit frame alone: no output, whose bytes the agent keeps as for a process without a client. It takes the place of no other connection. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub exit_only: Option<bool>,
}

/// What follows on this connection: each stream's replay as output frames, then its live output, then the exit frame once the process ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachResponse {
    pub kind: ProcessKind,
    pub id: u64,
    pub output: Vec<StreamReplay>,
    /// Input bytes the process has accepted. A client resends its input from here.
    pub input_offset: u64,
    /// Set when the process has already exited; its exit frame still follows the replay.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub exit_code: Option<i64>,
    /// The input offset the client may send up to; `execution_credit` and `session_credit` frames raise it as the process reads. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub input_credit: Option<u64>,
}

/// The filesystem a scratch disk was formatted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BlockFilesystem {
    #[serde(rename = "ext4")]
    Ext4,
    #[serde(rename = "xfs")]
    Xfs,
}

impl BlockFilesystem {
    /// Every value, in the schema's order.
    pub const ALL: [BlockFilesystem; 2] = [BlockFilesystem::Ext4, BlockFilesystem::Xfs];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            BlockFilesystem::Ext4 => "ext4",
            BlockFilesystem::Xfs => "xfs",
        }
    }
}

impl std::fmt::Display for BlockFilesystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The owner and the mode a scratch disk's root directory is given once it is mounted. The host sends it only for a disk cloned fresh for this start, never for a mount after a capture the guest ran on from, whose root keeps what the guest made of it; a mount that finds the disk mounted already changes nothing. The owner is resolved before the mount, and one the image does not list refuses it; a root that cannot be given its owner or mode is unmounted again and the mount refused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockRoot {
    /// A user name the guest's /etc/passwd lists, or a decimal uid it lists: the root directory takes its uid and its primary group.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub owner: Option<String>,
    /// The root directory's permission bits, 0 to 0o7777.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub mode: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootMarks {
    pub agent_start_uptime_us: u64,
    pub ready_uptime_us: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseSessionPayload {
    pub session_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseSessionResponse {
    pub closed: bool,
}

/// How the process is confined beyond the VM. Absent is none: the VM is the boundary to the host, and inside the guest the user a process runs as is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Confinement {
    #[serde(rename = "none")]
    None(NoConfinement),
    /// No new privileges, an empty capability bounding set and no ambient capabilities, and a system-call filter that refuses vsock sockets, netlink sockets other than routing, io_uring, the mount system calls, terminal injection and clone3. A set-user-ID program gains nothing.
    #[serde(rename = "hardened")]
    Hardened(HardenedConfinement),
    /// bubblewrap from the agent's drive, started as the process's user, which must not be root: its own user, process, IPC, host-name and cgroup namespaces, no nested user namespace, no capability, the image read-only with /run and /tmp private, and the filter of a hardened process. A sandbox whose bubblewrap cannot start is an error of the request, never an exit of the command.
    #[serde(rename = "sandbox")]
    Sandbox(SandboxConfinement),
    /// The process runs inside the guest's sentry, a user-space kernel: each of its system calls returns to the sentry, which carries it out with the guest kernel's own objects. Only a guest built with the sentry offers it, and such a guest refuses every other confinement.
    #[serde(rename = "kernel")]
    Kernel(KernelConfinement),
}

impl Confinement {
    /// Every value of `kind`, in the schema's order.
    pub const KINDS: [&'static str; 4] = ["none", "hardened", "sandbox", "kernel"];

    /// The value of `kind` this Confinement carries.
    pub const fn kind(&self) -> &'static str {
        match self {
            Confinement::None(_) => "none",
            Confinement::Hardened(_) => "hardened",
            Confinement::Sandbox(_) => "sandbox",
            Confinement::Kernel(_) => "kernel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateSessionRequest {
    pub argv: Vec<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub columns: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cwd: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub env: Option<BTreeMap<String, String>>,
    pub kind: SessionKind,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub rows: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub run_as: Option<RunAs>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub confinement: Option<Confinement>,
    /// The most bytes of each output stream that the agent sends past what the client granted: the first credit of a stream is the offset it starts at and this. The client raises it with `output_credit` frames as it takes the bytes. Absent sends what there is, as fast as the connection takes it. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub output_window: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateSessionResponse {
    pub kind: SessionKind,
    pub session_id: u64,
    /// The input offset the client may send up to; `execution_credit` and `session_credit` frames raise it as the process reads. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub input_credit: Option<u64>,
}

/// Another connection attached to the process, whose output and exit no longer come here. Added in 1.8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetachedFrame {
    pub kind: ProcessKind,
    pub id: u64,
}

/// What the guest's CPUs did since the previous sample, in thousandths of all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticCpu {
    pub busy_permille: u32,
    pub iowait_permille: u32,
    pub steal_permille: u32,
}

/// What the agent's memory guard did since the guest booted, and whether the workload's limit is raised for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticGuard {
    pub early_kills: u64,
    /// How many times the guard raised the workload's limit because nothing was left to kill.
    pub rescues: u64,
    /// The workload's limit is raised into the guest's reserve for now.
    pub rescued: bool,
    /// Whether the guard ends a process before the kernel would. When false it only raises the limit where nothing is left to end.
    pub early_kill: bool,
}

/// The guest's memory, as /proc/meminfo reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticMemory {
    pub anon_bytes: u64,
    pub available_bytes: u64,
    pub buffers_bytes: u64,
    pub cached_bytes: u64,
    pub dirty_bytes: u64,
    pub free_bytes: u64,
    pub mapped_bytes: u64,
    pub page_tables_bytes: u64,
    pub shmem_bytes: u64,
    pub slab_bytes: u64,
    pub slab_reclaimable_bytes: u64,
    pub total_bytes: u64,
    pub writeback_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticProcess {
    pub pid: u64,
    pub ppid: u64,
    /// The state /proc/<pid>/stat gives.
    pub state: String,
    pub comm: String,
    pub rss_bytes: u64,
    /// CPU time it used since the previous sample.
    pub cpu_ms: u64,
    pub threads: u64,
    pub oom_score_adj: i32,
    /// The start of its command line, arguments joined by spaces, where the request asked for it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cmdline: Option<String>,
}

/// What the guest looked like at one moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticSample {
    /// Counts the samples the agent took.
    pub seq: u64,
    /// By the guest's clock.
    pub at_unix_ms: u64,
    pub uptime_ms: u64,
    pub trigger: DiagnosticTrigger,
    /// The sampling period in force.
    pub period_ms: u64,
    /// The list length in force.
    pub top_n: u64,
    /// The CPUs the guest has online when it was sampled, zero where it cannot tell.
    pub online_cpus: u64,
    pub load1_milli: u64,
    pub load5_milli: u64,
    pub load15_milli: u64,
    pub procs_running: u64,
    pub procs_blocked: u64,
    pub process_count: u64,
    pub thread_count: u64,
    /// The guest holds more processes than a sample reads, so the counts and lists cover only those it read.
    pub truncated: bool,
    pub cpu: DiagnosticCpu,
    pub memory: DiagnosticMemory,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub workload: Option<DiagnosticWorkload>,
    pub guard: DiagnosticGuard,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub root_used_bytes: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub root_total_bytes: Option<u64>,
    /// The largest and the busiest processes, largest first.
    pub top: Vec<DiagnosticProcess>,
    /// The kills since the previous sample, oldest first.
    pub kills: Vec<OomKill>,
    /// The largest rows of the process table the kernel logged at its latest OOM kill, as it logged them. Only on an event's sample.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub kernel_tasks: Option<Vec<String>>,
}

/// timer: the sampling period came round. event: the guest's OOM handling acted, or the workload reached its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DiagnosticTrigger {
    #[serde(rename = "timer")]
    Timer,
    #[serde(rename = "event")]
    Event,
}

impl DiagnosticTrigger {
    /// Every value, in the schema's order.
    pub const ALL: [DiagnosticTrigger; 2] = [DiagnosticTrigger::Timer, DiagnosticTrigger::Event];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            DiagnosticTrigger::Timer => "timer",
            DiagnosticTrigger::Event => "event",
        }
    }
}

impl std::fmt::Display for DiagnosticTrigger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The workload's cgroup. The counters are the kernel's, since the guest booted. kernel_bytes is the kernel memory reclaim cannot free: reclaimable slab is not in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticWorkload {
    pub anon_bytes: u64,
    pub current_bytes: u64,
    pub file_bytes: u64,
    pub file_refaults: u64,
    pub kernel_bytes: u64,
    pub limit_bytes: u64,
    pub major_faults: u64,
    pub max_events: u64,
    pub oom_events: u64,
    pub oom_kills: u64,
    pub shmem_bytes: u64,
}

/// The download is open on this connection; FileOutput frames follow from offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadOpened {
    pub transfer_id: u64,
    pub offset: u64,
    /// The file's size when it was opened.
    pub size: u64,
}

/// Bytes from the file to the host. A download belongs to its connection and ends with it; a client resumes by opening another from the offset it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadTransfer {
    /// The file offset of the first byte. Default 0.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub offset: Option<u64>,
    /// The most bytes the download carries. Default: to the end of the file.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub length: Option<u64>,
    /// The bytes the agent may send before the host's first FileCredit frame: the host's first credit reaches offset plus window.
    pub window: u64,
}

/// Gives an open transfer of this connection up: an atomic upload leaves its target as it was, a download sends no more. One that ended already stays as it is. It has no answer. Added in 1.8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndTransferFrame {
    pub transfer_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EnvironmentApplyMode {
    #[serde(rename = "inherit")]
    Inherit,
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "replace")]
    Replace,
}

impl EnvironmentApplyMode {
    /// Every value, in the schema's order.
    pub const ALL: [EnvironmentApplyMode; 3] = [
        EnvironmentApplyMode::Inherit,
        EnvironmentApplyMode::Merge,
        EnvironmentApplyMode::Replace,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            EnvironmentApplyMode::Inherit => "inherit",
            EnvironmentApplyMode::Merge => "merge",
            EnvironmentApplyMode::Replace => "replace",
        }
    }
}

impl std::fmt::Display for EnvironmentApplyMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Names and values total at most 131072 UTF-8 bytes; NUL and reserved platform names are refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentSnapshot {
    pub epoch: String,
    pub revision: u64,
    /// Names match ^[A-Za-z_][A-Za-z0-9_]*$ and are at most 256 bytes; the agent refuses any other.
    pub env: BTreeMap<String, String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub reader_gid: Option<u32>,
}

/// The `error` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorFrame {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub request_id: Option<u64>,
    pub error: AgentError,
}

/// The agent's own clock over the handshake: uptime at accept; microseconds to its read of Hello and to its offer of Ready.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExchangeMarks {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub accepted_uptime_us: Option<u64>,
    pub hello_us: u64,
    pub ready_us: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecAccepted {
    /// Whether this execute started the execution, whose output and exit follow: false when it named a command already running, which it answers instead. That one's client keeps it: attach to it by its ID to take it over.
    pub started: bool,
    pub execution_id: u64,
    /// The input offset the client may send up to; `execution_credit` and `session_credit` frames raise it as the process reads. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub input_credit: Option<u64>,
}

/// Passes when this command exits 0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecHookAction {
    pub argv: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecRequest {
    pub argv: Vec<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cwd: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub env: Option<BTreeMap<String, String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub run_as: Option<RunAs>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub confinement: Option<Confinement>,
    /// Makes the execution the sandbox's one running command of this name. While one runs, an execute naming it starts nothing and is answered with that execution, started false; once it has ended the name is free. The agent holds names in memory a snapshot carries, never evicted while their command runs, so a restored guest's named command is found by its name.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub supervision: Option<Supervision>,
    /// True holds the execution together with everything it starts: a kill ends all of it, also a program that began a session of its own, and the exit states the CPU time it used. A guest that cannot hold it together refuses the start. Absent or false, a kill reaches the execution's process group.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub whole_tree: Option<bool>,
    /// The process's OOM score adjustment, written as it starts. Absent leaves what it inherits, which is 0. The node gives a negative value to a daemon of its own in the guest; a process's children inherit it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub oom_score_adj: Option<i32>,
    /// The most bytes of each output stream that the agent sends past what the client granted: the first credit of a stream is the offset it starts at and this. The client raises it with `output_credit` frames as it takes the bytes. Absent sends what there is, as fast as the connection takes it. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub output_window: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecResult {
    pub execution_id: u64,
    /// Native exit status: Windows uses an unsigned 32-bit value; -1 means the command did not run.
    pub exit_code: i64,
    /// Set when the command never ran: its sandbox could not be set up, or its bubblewrap ended before it reported that the command ran or ended. exit_code is then -1, and the process's stderr holds bubblewrap's message.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub setup_error: Option<String>,
    /// True when the guest kernel's OOM killer ended the execution's own process. A descendant it ended, or the command a sandbox's bubblewrap runs, is not counted here: the guest's metrics list every kill.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub oom_killed: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sentry_end: Option<SentryEnd>,
    /// The CPU time in microseconds that the execution and everything it started used until this end, in processes that ended as well. Stated where a Linux guest holds them together (`whole_tree`, and a supervised execution).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cpu_time_us: Option<u64>,
}

/// The `exit` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExitFrame {
    pub result: ExecResult,
}

/// What follows when a before_checkpoint hook aborts the pause that a sandbox's expiry takes: kill ends the sandbox; filesystem_only takes a pause of its disk alone that runs no hook. Absent is kill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ExpiryHookAbort {
    #[serde(rename = "kill")]
    Kill,
    #[serde(rename = "filesystem_only")]
    FilesystemOnly,
}

impl ExpiryHookAbort {
    /// Every value, in the schema's order.
    pub const ALL: [ExpiryHookAbort; 2] = [ExpiryHookAbort::Kill, ExpiryHookAbort::FilesystemOnly];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            ExpiryHookAbort::Kill => "kill",
            ExpiryHookAbort::FilesystemOnly => "filesystem_only",
        }
    }
}

impl std::fmt::Display for ExpiryHookAbort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FileKind {
    #[serde(rename = "regular")]
    Regular,
    #[serde(rename = "directory")]
    Directory,
    #[serde(rename = "symlink")]
    Symlink,
    #[serde(rename = "other")]
    Other,
}

impl FileKind {
    /// Every value, in the schema's order.
    pub const ALL: [FileKind; 4] = [
        FileKind::Regular,
        FileKind::Directory,
        FileKind::Symlink,
        FileKind::Other,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            FileKind::Regular => "regular",
            FileKind::Directory => "directory",
            FileKind::Symlink => "symlink",
            FileKind::Other => "other",
        }
    }
}

impl std::fmt::Display for FileKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileStatRequest {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub follow_symlinks: Option<bool>,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileStatResponse {
    pub kind: FileKind,
    #[serde(deserialize_with = "nullable")]
    pub mode: Option<u64>,
    pub modified_unix_nanos: u64,
    pub path: String,
    pub size: u64,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub windows_attributes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileWatchEvent {
    pub kind: WatchEventKind,
    pub path: String,
    pub watch_id: u64,
}

/// The `file_watch_event` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileWatchEventFrame {
    pub event: FileWatchEvent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileWatchRequest {
    pub path: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub recursive: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileWatchResponse {
    pub watch_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FilesystemDeviceState {
    #[serde(rename = "present")]
    Present,
    #[serde(rename = "absent")]
    Absent,
}

impl FilesystemDeviceState {
    /// Every value, in the schema's order.
    pub const ALL: [FilesystemDeviceState; 2] = [
        FilesystemDeviceState::Present,
        FilesystemDeviceState::Absent,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            FilesystemDeviceState::Present => "present",
            FilesystemDeviceState::Absent => "absent",
        }
    }
}

impl std::fmt::Display for FilesystemDeviceState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FilesystemMountMode {
    #[serde(rename = "coldplug")]
    Coldplug,
    #[serde(rename = "restore_reconcile")]
    RestoreReconcile,
}

impl FilesystemMountMode {
    /// Every value, in the schema's order.
    pub const ALL: [FilesystemMountMode; 2] = [
        FilesystemMountMode::Coldplug,
        FilesystemMountMode::RestoreReconcile,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            FilesystemMountMode::Coldplug => "coldplug",
            FilesystemMountMode::RestoreReconcile => "restore_reconcile",
        }
    }
}

impl std::fmt::Display for FilesystemMountMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Take what the guest recorded since the last request, and keep recording. A request is also the lease of the recording: the agent samples for lease_ms after the last request and then stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetDiagnosticsRequest {
    /// How long the agent records after this request.
    pub lease_ms: u32,
    /// How often the agent samples.
    pub period_ms: u32,
    /// How many processes each list of a sample holds: the largest by resident memory, and the busiest by CPU.
    pub top_n: u32,
    /// Whether a sample's processes carry their command lines, which may hold secrets.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub include_cmdline: Option<bool>,
    /// A guest whose workload holds less than this share of its limit in memory the kernel cannot reclaim, and whose CPUs were busy for less than this share of the time, takes no sample, unless a kill is new or its OOM handling acted.
    pub watermark_percent: u32,
    /// The offer of the last answer the node kept: its samples are not offered again. Samples of an answer no request confirms are offered again.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub ack_offer: Option<u64>,
    /// Whether the answer carries each sentry of the guest: the one the agent started and each that agentrun-sentry-oci started, with the lines of its log that no confirmed answer carried, its metrics and the watchdog's check. Each request of a lease also paces the watchdog of the agent's sentry: the agent asks it for its check at each sample.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sentry: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetDiagnosticsResponse {
    /// The samples no request has confirmed, oldest first.
    pub samples: Vec<DiagnosticSample>,
    /// Samples that were to go to the node and that the agent overwrote before a request confirmed them, since the agent started.
    pub overwritten: u64,
    /// Names this answer's samples, for the next request to confirm.
    pub offer: u64,
    /// Each sentry of the guest, where the request asked: the agent's first, then those of agentrun-sentry-oci by container. The answer's offer names their lines of the log too, which the next request confirms.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sentries: Option<Vec<SentryDiagnostics>>,
}

/// Reads the stacks of every sentry of the guest from outside it. It leaves the recording of diagnostics, its lease and its offers as they are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetSentryDumpsRequest {
    /// Only the sentries of these OCI containers, and not the agent's. Absent: every sentry of the guest.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub containers: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetSentryDumpsResponse {
    /// Each sentry of the guest with its dump, the newest lines of its log, its metrics and the watchdog's check.
    pub sentries: Vec<SentryDiagnostics>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestAddress {
    pub address: String,
    pub prefix_len: u32,
    pub gateway: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum GuestFrame {
    #[serde(rename = "hello_ack")]
    HelloAck(HelloAck),
    #[serde(rename = "ready")]
    Ready(Ready),
    #[serde(rename = "response")]
    Response(Response),
    #[serde(rename = "exit")]
    Exit(ExitFrame),
    #[serde(rename = "session_exit")]
    SessionExit(SessionExitFrame),
    #[serde(rename = "file_watch_event")]
    FileWatchEvent(FileWatchEventFrame),
    #[serde(rename = "error")]
    Error(ErrorFrame),
    #[serde(rename = "input_refused")]
    InputRefused(InputRefusedFrame),
    /// Another connection attached to the process, whose output and exit no longer come here. Added in 1.8.
    #[serde(rename = "detached")]
    Detached(DetachedFrame),
    #[serde(rename = "transfer_ended")]
    TransferEnded(TransferEndedFrame),
    #[serde(rename = "transfer_failed")]
    TransferFailed(TransferFailedFrame),
    #[serde(rename = "keepalive")]
    Keepalive(Keepalive),
}

impl GuestFrame {
    /// Every value of `op`, in the schema's order.
    pub const OPS: [&'static str; 12] = [
        "hello_ack",
        "ready",
        "response",
        "exit",
        "session_exit",
        "file_watch_event",
        "error",
        "input_refused",
        "detached",
        "transfer_ended",
        "transfer_failed",
        "keepalive",
    ];

    /// The value of `op` this GuestFrame carries.
    pub const fn op(&self) -> &'static str {
        match self {
            GuestFrame::HelloAck(_) => "hello_ack",
            GuestFrame::Ready(_) => "ready",
            GuestFrame::Response(_) => "response",
            GuestFrame::Exit(_) => "exit",
            GuestFrame::SessionExit(_) => "session_exit",
            GuestFrame::FileWatchEvent(_) => "file_watch_event",
            GuestFrame::Error(_) => "error",
            GuestFrame::InputRefused(_) => "input_refused",
            GuestFrame::Detached(_) => "detached",
            GuestFrame::TransferEnded(_) => "transfer_ended",
            GuestFrame::TransferFailed(_) => "transfer_failed",
            GuestFrame::Keepalive(_) => "keepalive",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestNativeNetwork {
    pub mtu: u32,
    pub gateway_mac: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub ipv4: Option<GuestAddress>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub ipv6: Option<GuestAddress>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub dns: Option<String>,
}

/// No new privileges, an empty capability bounding set and no ambient capabilities, and a system-call filter that refuses vsock sockets, netlink sockets other than routing, io_uring, the mount system calls, terminal injection and clone3. A set-user-ID program gains nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HardenedConfinement {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub wire: crate::GuestWireVersion,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub restore: Option<RestoreSeed>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub reclaim_min_age_ms: Option<u64>,
    /// How often the guest looks at its CPUs' free lists, in seconds, and gives back what a resting guest holds on them; 0 is never. Absent leaves the guest as it is. Added in 1.7.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub trim_free_lists_secs: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub idle_reclaim: Option<IdleReclaim>,
}

/// The `hello_ack` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloAck {
    pub wire: crate::GuestWireVersion,
    /// The agent's build.
    pub agent: String,
}

/// Stop the workload and write back what it stored in the mounts at `sync_paths`, before a capture that keeps those mounts: a page stored through a shared mapping is on its way to its server until the guest's kernel writes it, and after the restore another server answers. No process of the workload runs from the answer on, so none of it changes a page again. The hold ends with release_workload or with the next restore's seed.
///
/// An error leaves the workload running. It starts with its reason. Retryable: births_busy (a process start did not end), not_frozen (a process did not stop), sync_overran (a write-back did not end within the budget). Not retryable: sync_failed (a server refused data), cgroup (the guest cannot stop its workload). A request while a hold stands writes back again and keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldWorkloadRequest {
    pub generation: u64,
    /// The mount points to write back.
    pub sync_paths: Vec<String>,
    /// How long the whole request may take.
    pub budget_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldWorkloadResponse {
    /// The mount points written back: every one of the request.
    pub synced: Vec<String>,
    pub elapsed_ms: u64,
}

/// Code of the application that the agent runs at one point of the guest's life: what runs, whether the caller waits for it, what its failure does, and how long it may run. A hook runs as the template's start runs: as its user, in its directory, with its environment over the sandbox's. An async hook only ignores a failure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hook {
    pub action: HookAction,
    pub mode: HookMode,
    pub on_failure: HookFailure,
    /// The longest the hook runs. One that runs longer has failed: the agent ends an exec hook's group, SIGTERM and then SIGKILL, and gives up an HTTP hook's request.
    pub timeout_ms: u32,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub on_expiry_abort: Option<ExpiryHookAbort>,
}

/// What a hook runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum HookAction {
    /// Passes when this command exits 0.
    #[serde(rename = "exec")]
    Exec(ExecHookAction),
    /// Passes when a POST of path, with no body, to port of the guest's loopback (127.0.0.1, then ::1) answers a 2xx status.
    #[serde(rename = "http")]
    Http(HttpHookAction),
}

impl HookAction {
    /// Every value of `kind`, in the schema's order.
    pub const KINDS: [&'static str; 2] = ["exec", "http"];

    /// The value of `kind` this HookAction carries.
    pub const fn kind(&self) -> &'static str {
        match self {
            HookAction::Exec(_) => "exec",
            HookAction::Http(_) => "http",
        }
    }
}

/// What a failed hook does to the operation that ran it: ignore records it, abort fails the operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HookFailure {
    #[serde(rename = "ignore")]
    Ignore,
    #[serde(rename = "abort")]
    Abort,
}

impl HookFailure {
    /// Every value, in the schema's order.
    pub const ALL: [HookFailure; 2] = [HookFailure::Ignore, HookFailure::Abort];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            HookFailure::Ignore => "ignore",
            HookFailure::Abort => "abort",
        }
    }
}

impl std::fmt::Display for HookFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// sync: the agent answers once the hook ends. async: the agent answers that it started the hook and does not wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HookMode {
    #[serde(rename = "sync")]
    Sync,
    #[serde(rename = "async")]
    Async,
}

impl HookMode {
    /// Every value, in the schema's order.
    pub const ALL: [HookMode; 2] = [HookMode::Sync, HookMode::Async];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            HookMode::Sync => "sync",
            HookMode::Async => "async",
        }
    }
}

impl std::fmt::Display for HookMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// none: the guest holds no hook for the point. passed: the hook ended well. failed: it ended otherwise, or did not start. timed_out: it ran past its time and the agent ended it. started: an async hook the agent started and does not wait for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HookOutcome {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "passed")]
    Passed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "timed_out")]
    TimedOut,
    #[serde(rename = "started")]
    Started,
}

impl HookOutcome {
    /// Every value, in the schema's order.
    pub const ALL: [HookOutcome; 5] = [
        HookOutcome::None,
        HookOutcome::Passed,
        HookOutcome::Failed,
        HookOutcome::TimedOut,
        HookOutcome::Started,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            HookOutcome::None => "none",
            HookOutcome::Passed => "passed",
            HookOutcome::Failed => "failed",
            HookOutcome::TimedOut => "timed_out",
            HookOutcome::Started => "started",
        }
    }
}

impl std::fmt::Display for HookOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// before_checkpoint: before a capture of the running guest. after_restore: after the guest resumed from a snapshot, or after a capture that it runs on from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HookPoint {
    #[serde(rename = "before_checkpoint")]
    BeforeCheckpoint,
    #[serde(rename = "after_restore")]
    AfterRestore,
}

impl HookPoint {
    /// Every value, in the schema's order.
    pub const ALL: [HookPoint; 2] = [HookPoint::BeforeCheckpoint, HookPoint::AfterRestore];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            HookPoint::BeforeCheckpoint => "before_checkpoint",
            HookPoint::AfterRestore => "after_restore",
        }
    }
}

impl std::fmt::Display for HookPoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The hook points the agent holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookPoints {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub before_checkpoint: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub after_restore: Option<bool>,
}

/// Why a hook runs, which the hook reads as AGENTRUN_HOOK_REASON. checkpoint: a capture follows. restored: the guest resumed from a snapshot. source_resumed: the guest that a capture took runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HookReason {
    #[serde(rename = "checkpoint")]
    Checkpoint,
    #[serde(rename = "restored")]
    Restored,
    #[serde(rename = "source_resumed")]
    SourceResumed,
}

impl HookReason {
    /// Every value, in the schema's order.
    pub const ALL: [HookReason; 3] = [
        HookReason::Checkpoint,
        HookReason::Restored,
        HookReason::SourceResumed,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            HookReason::Checkpoint => "checkpoint",
            HookReason::Restored => "restored",
            HookReason::SourceResumed => "source_resumed",
        }
    }
}

impl std::fmt::Display for HookReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The latest run of the hook of one point, at at_unix_ms by the guest's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookRun {
    pub point: HookPoint,
    pub reason: HookReason,
    pub outcome: HookOutcome,
    pub at_unix_ms: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum HostFrame {
    #[serde(rename = "hello")]
    Hello(Hello),
    #[serde(rename = "request")]
    Request(RequestFrame),
    #[serde(rename = "kill_execution")]
    KillExecution(KillExecutionFrame),
    /// Gives an open transfer of this connection up: an atomic upload leaves its target as it was, a download sends no more. One that ended already stays as it is. It has no answer. Added in 1.8.
    #[serde(rename = "end_transfer")]
    EndTransfer(EndTransferFrame),
    #[serde(rename = "keepalive")]
    Keepalive(Keepalive),
}

impl HostFrame {
    /// Every value of `op`, in the schema's order.
    pub const OPS: [&'static str; 5] = [
        "hello",
        "request",
        "kill_execution",
        "end_transfer",
        "keepalive",
    ];

    /// The value of `op` this HostFrame carries.
    pub const fn op(&self) -> &'static str {
        match self {
            HostFrame::Hello(_) => "hello",
            HostFrame::Request(_) => "request",
            HostFrame::KillExecution(_) => "kill_execution",
            HostFrame::EndTransfer(_) => "end_transfer",
            HostFrame::Keepalive(_) => "keepalive",
        }
    }
}

/// Passes when a POST of path, with no body, to port of the guest's loopback (127.0.0.1, then ::1) answers a 2xx status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpHookAction {
    pub port: u32,
    pub path: String,
}

/// Passes when a GET of path from port of the guest's loopback (127.0.0.1, then ::1) answers a 2xx status within the timeout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpLivenessProbe {
    pub port: u32,
    pub path: String,
}

/// When a resting guest gives back what its kernel caches: the names and inodes of the files it walked, and the pages of the files it read. A reclaim comes after the workload used at most `max_cpu_millicores` of CPU for `after_secs`, where the caches grew by at least `min_growth_mib` since the guest was told or last reclaimed. `after_secs` 0 is never. Absent in a hello leaves the guest as it is. Added in 1.7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdleReclaim {
    pub after_secs: u32,
    pub min_growth_mib: u32,
    pub max_cpu_millicores: u32,
}

/// The `input_refused` member of [`GuestFrame`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputRefusedFrame {
    pub execution_id: u64,
    pub accepted: u64,
    /// Set where nothing reads this input any more: it ended, or the execution did. It is said once on a connection for each execution. Added in 1.8.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub ended: Option<bool>,
}

/// The `keepalive` member of [`GuestFrame`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keepalive {}

/// The process runs inside the guest's sentry, a user-space kernel: each of its system calls returns to the sentry, which carries it out with the guest kernel's own objects. Only a guest built with the sentry offers it, and such a guest refuses every other confinement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KernelConfinement {}

/// The `kill_execution` member of [`HostFrame`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KillExecutionFrame {
    pub execution_id: u64,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub grace_ms: Option<u64>,
}

/// A check the agent makes from inside the guest every period_ms, from initial_delay_ms after each start. failure_threshold checks in a row that fail end the execution: a SIGTERM to its group, and a SIGKILL after a grace. timeout_ms is at most period_ms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Liveness {
    pub probe: LivenessProbe,
    pub period_ms: u32,
    pub timeout_ms: u32,
    pub failure_threshold: u32,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub initial_delay_ms: Option<u32>,
}

/// What a liveness check asks, on the guest's loopback address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum LivenessProbe {
    /// Passes when a connection to port of the guest's loopback (127.0.0.1, then ::1) is accepted within the timeout.
    #[serde(rename = "tcp")]
    Tcp(TcpLivenessProbe),
    /// Passes when a GET of path from port of the guest's loopback (127.0.0.1, then ::1) answers a 2xx status within the timeout.
    #[serde(rename = "http")]
    Http(HttpLivenessProbe),
}

impl LivenessProbe {
    /// Every value of `kind`, in the schema's order.
    pub const KINDS: [&'static str; 2] = ["tcp", "http"];

    /// The value of `kind` this LivenessProbe carries.
    pub const fn kind(&self) -> &'static str {
        match self {
            LivenessProbe::Tcp(_) => "tcp",
            LivenessProbe::Http(_) => "http",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MemoryMetricScope {
    #[serde(rename = "guest_visible_not_host_resident")]
    GuestVisibleNotHostResident,
}

impl MemoryMetricScope {
    /// Every value, in the schema's order.
    pub const ALL: [MemoryMetricScope; 1] = [MemoryMetricScope::GuestVisibleNotHostResident];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            MemoryMetricScope::GuestVisibleNotHostResident => "guest_visible_not_host_resident",
        }
    }
}

impl std::fmt::Display for MemoryMetricScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricsResponse {
    pub load1_milli: u64,
    pub mem_available_bytes: u64,
    pub mem_total_bytes: u64,
    pub memory_scope: MemoryMetricScope,
    pub process_count: u64,
    pub uptime_us: u64,
    /// Processes the guest kernel's OOM killer ended since the guest booted, as the kernel logged them.
    pub oom_kills: u64,
    /// The latest of those kills, oldest first.
    pub recent_oom_kills: Vec<OomKill>,
    /// Every name the agent supervises an execution under, by name.
    pub supervised: Vec<SupervisedCommand>,
    /// The latest run of each hook point the guest ran.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub hooks: Option<Vec<HookRun>>,
}

/// Mount a scratch disk the host attached as a block device. Repeating the exact request is idempotent; a request that names another device or path for a mounted name is refused. A name parked by an unmount is mounted again: the empty read-only tmpfs over its path is taken away first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountBlockRequest {
    pub generation: u64,
    pub name: String,
    pub device: String,
    pub guest_path: String,
    pub fs: BlockFilesystem,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub root: Option<BlockRoot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountBlockResponse {
    pub name: String,
    pub guest_path: String,
}

/// Mount the export server's tree of exports read-only over NFSv3 at the export path, over its read-only placeholder, where it is not mounted there, and look `name` up through it, so the guest sees the export when the request answers. A tree the agent finds mounted is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountExportRequest {
    pub server: String,
    pub port: u32,
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountExportResponse {
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountFilesystemsRequest {
    pub generation: u64,
    pub mode: FilesystemMountMode,
    pub mounts: Vec<VirtioFsMount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountFilesystemsResponse {
    pub mounts: Vec<MountedFilesystem>,
}

/// Mount each live NFS mount of the sandbox. A mount the agent made at this generation is kept, so the same request again answers the same. A mount it made at an earlier generation is from before a restore, and its server is gone: it is detached with MNT_FORCE and MNT_DETACH and mounted again, so a file opened before the restore fails after it. A mount strictly unmounted earlier is mounted again over its placeholder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountNfsRequest {
    pub generation: u64,
    /// Whether other servers than those of an earlier request at this generation answer behind the mounts: the node went away between that request and the end of the resume, and took the volumes up again. A mount the agent made at this generation is then detached and mounted again, as one of an earlier generation is. Absent is false. Added in 1.4.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub servers_replaced: Option<bool>,
    pub mounts: Vec<NfsMount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountNfsResponse {
    pub names: Vec<String>,
    /// The microseconds the mounts themselves took, without what the agent did beside them.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub mount_us: Option<u64>,
}

/// Mount the sandbox's toolkit mounts: the export server's tree of toolkit mounts once, read-only over NFSv3, at /run/agentrun-storage/toolkits, then each mount at its path. A mount the agent finds in place is kept, and one it finds missing is made, so the same request again answers the same. Nothing is detached: a restored guest keeps its mounts, whose handles the server answers on any node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountToolkitsRequest {
    /// The address the guest reaches the export server at, an IPv4 or IPv6 literal: its gateway.
    pub server: String,
    /// The port of both the NFS and the MOUNT protocol.
    pub port: u32,
    pub mounts: Vec<ToolkitGuestMount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountToolkitsResponse {
    pub paths: Vec<String>,
    /// The microseconds the mounts themselves took, without what the agent did beside them.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub mount_us: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountedFilesystem {
    pub mount_point: String,
    pub read_only: bool,
    pub tag: String,
}

/// Which lookups a cached mount keeps: every one, a failed one too (all), or only those of a name that exists (positive). Absent is all. Refused on an uncached mount. Added in 1.4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NfsCacheLookups {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "positive")]
    Positive,
}

impl NfsCacheLookups {
    /// Every value, in the schema's order.
    pub const ALL: [NfsCacheLookups; 2] = [NfsCacheLookups::All, NfsCacheLookups::Positive];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            NfsCacheLookups::All => "all",
            NfsCacheLookups::Positive => "positive",
        }
    }
}

impl std::fmt::Display for NfsCacheLookups {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One live mount the host serves over NFSv3 through the guest's own network. The agent mounts an empty read-only tmpfs at the path first and the export over it, so a write at the path while the export is not mounted fails with EROFS rather than landing in the root's directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NfsMount {
    pub name: String,
    pub guest_path: String,
    /// The address the guest reaches the export at, an IPv4 or IPv6 literal: its gateway.
    pub server: String,
    /// The port of both the NFS and the MOUNT protocol, so the guest asks no portmapper.
    pub port: u32,
    pub read_only: bool,
    /// Whether the guest caches the export's attributes and lookups, with no close-to-open check, for the attribute bounds NFS gives as defaults. The node asks it only of a mount with one writer at most: a read_only mount, or an exclusive one. Otherwise every lookup and attribute is asked of the server. A write reaches the server before it is answered on every mount, cached or not.
    pub cache: bool,
    /// A cached mount's longest attribute time, of a file and of a directory alike; its first time is the defaults' lower bound or this, the less. Absent keeps the defaults' bounds. Refused on an uncached mount. Added in 1.4.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_secs: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_lookups: Option<NfsCacheLookups>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoConfinement {}

/// A process the guest's OOM handling ended: the kernel's OOM killer, or the agent's memory guard before the kernel would act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OomKill {
    pub pid: u64,
    /// The process's command name, as the kernel logged it.
    pub process: String,
    /// When the agent read the kill from the kernel's log or made the kill, by the guest's clock.
    pub at_unix_ms: u64,
    pub scope: OomScope,
    /// The process's resident memory when it was killed, where it is known.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub rss_bytes: Option<u64>,
}

/// cgroup: a cgroup of the guest reached its memory limit; the workload's cgroup is held to the guest's memory less a reserve. guest: the guest as a whole ran out of memory. early: the agent's memory guard ended the process before the kernel would, at the workload's limit or while its file pages churned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OomScope {
    #[serde(rename = "cgroup")]
    Cgroup,
    #[serde(rename = "guest")]
    Guest,
    #[serde(rename = "early")]
    Early,
}

impl OomScope {
    /// Every value, in the schema's order.
    pub const ALL: [OomScope; 3] = [OomScope::Cgroup, OomScope::Guest, OomScope::Early];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            OomScope::Cgroup => "cgroup",
            OomScope::Guest => "guest",
            OomScope::Early => "early",
        }
    }
}

impl std::fmt::Display for OomScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Open a stream of one file's bytes in agent frames, with no base64 and no JSON. An upload's bytes follow as FileInput frames, within the credit the agent grants in FileCredit frames; a download's follow as FileOutput frames, within the credit the host grants in its own. A TransferEnded or a TransferFailed frame ends the transfer. The file is a regular file or a device; a FIFO or a socket is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenTransferRequest {
    pub path: String,
    pub direction: TransferDirection,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub digest: Option<TransferDigest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OutputStream {
    #[serde(rename = "stdout")]
    Stdout,
    #[serde(rename = "stderr")]
    Stderr,
    #[serde(rename = "pty")]
    Pty,
}

impl OutputStream {
    /// Every value, in the schema's order.
    pub const ALL: [OutputStream; 3] = [
        OutputStream::Stdout,
        OutputStream::Stderr,
        OutputStream::Pty,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            OutputStream::Stdout => "stdout",
            OutputStream::Stderr => "stderr",
            OutputStream::Pty => "pty",
        }
    }
}

impl std::fmt::Display for OutputStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OutputStreamName {
    #[serde(rename = "stdout")]
    Stdout,
    #[serde(rename = "stderr")]
    Stderr,
    #[serde(rename = "pty")]
    Pty,
}

impl OutputStreamName {
    /// Every value, in the schema's order.
    pub const ALL: [OutputStreamName; 3] = [
        OutputStreamName::Stdout,
        OutputStreamName::Stderr,
        OutputStreamName::Pty,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            OutputStreamName::Stdout => "stdout",
            OutputStreamName::Stderr => "stderr",
            OutputStreamName::Pty => "pty",
        }
    }
}

impl std::fmt::Display for OutputStreamName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Paths where live mounts will be mounted: the agent places the empty read-only tmpfs a mount covers at each, creating the directory first, and leaves a path that holds one, or an export over one, as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceNfsPlaceholdersRequest {
    pub guest_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceNfsPlaceholdersResponse {
    pub guest_paths: Vec<String>,
}

/// Which id space a process id belongs to: ExecAccepted.execution_id or CreateSessionResponse.session_id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ProcessKind {
    #[serde(rename = "execution")]
    Execution,
    #[serde(rename = "session")]
    Session,
}

impl ProcessKind {
    /// Every value, in the schema's order.
    pub const ALL: [ProcessKind; 2] = [ProcessKind::Execution, ProcessKind::Session];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            ProcessKind::Execution => "execution",
            ProcessKind::Session => "session",
        }
    }
}

impl std::fmt::Display for ProcessKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Freeze the guest's writable filesystems with FIFREEZE, so a disk captured while the freeze holds is a clean mount on its own rather than one needing crash recovery.
///
/// Only a capture that records no guest memory needs this: a memory snapshot carries the page cache with it, so its disk need only be crash-consistent and freezing would add a flush to the pause for nothing. A caller that gets a response has a frozen filesystem, or it gets an error -- there is no partial answer, because the capture's consistency claim rests on it. Every freeze is paired with a thaw by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuiesceGuestRequest {
    pub generation: u64,
}

/// Proof that the guest's filesystems are frozen. The host turns `frozen` into the consistency claim it records on the capture; an empty `frozen` is not a proof and must not be recorded as one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuiesceGuestResponse {
    /// Mount points actually frozen, in the order the freeze took them. Thaw walks this list in reverse.
    pub frozen: Vec<String>,
    /// Guest wall clock when the freeze completed, in seconds.
    pub taken_at: i64,
    /// Whether this agent thaws what it froze when it next takes a restore's seed, which is what lets a guest restored from a memory capture taken frozen run. Absent, as an older agent sends, is false: the host refuses to capture such a guest's memory.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub thaws_at_reseed: Option<bool>,
}

/// The `ready` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ready {
    pub boot: BootMarks,
    pub rootfs: RootfsState,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub exchange: Option<ExchangeMarks>,
    /// The machine ID of the restore seed it took.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub restored: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub vm_generation_device: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub hooks: Option<HookPoints>,
}

/// Shrink what a capture has to take, before it is taken: run the given steps in order. Every step is best-effort and individually bounded, and nothing is frozen -- a memory snapshot carries the page cache, so its disk only has to be crash-consistent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReclaimGuestRequest {
    pub generation: u64,
    /// Steps to run, in order.
    pub steps: Vec<ReclaimStep>,
    /// Per-step ceiling. A step that overruns is reported as timed_out and the chain continues. fstrim checks it between ranges and stops there, so it overruns by one range at most.
    pub step_budget_ms: u32,
    /// Makes fstrim one step of the named round: one sweep over every free extent of every filesystem the trim covers, whatever its size, from the first range to the last. A request naming the round in progress goes on where the last one stopped; any other name starts a new round. fstrim answers ran once the round has swept every range, and a request naming a round already swept answers that at once. Without it, fstrim discards only the larger free extents and goes on round them from where the last trim stopped.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub trim_round: Option<String>,
}

/// What each requested reclaim step did, in request order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReclaimGuestResponse {
    pub steps: Vec<ReclaimStepOutcome>,
}

/// What happened to one reclaim step. `unsupported` and `failed` are kept apart because a kernel built without a knob is a fact about the template, while a knob that errored is a fact about this run. An fstrim that stopped at its budget, or found another fstrim running, is `timed_out`: what it left is discarded by a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ReclaimResult {
    #[serde(rename = "ran")]
    Ran,
    #[serde(rename = "timed_out")]
    TimedOut,
    #[serde(rename = "unsupported")]
    Unsupported,
    #[serde(rename = "failed")]
    Failed,
}

impl ReclaimResult {
    /// Every value, in the schema's order.
    pub const ALL: [ReclaimResult; 4] = [
        ReclaimResult::Ran,
        ReclaimResult::TimedOut,
        ReclaimResult::Unsupported,
        ReclaimResult::Failed,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            ReclaimResult::Ran => "ran",
            ReclaimResult::TimedOut => "timed_out",
            ReclaimResult::Unsupported => "unsupported",
            ReclaimResult::Failed => "failed",
        }
    }
}

impl std::fmt::Display for ReclaimResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One guest-side step that shrinks what a capture has to take. The host sends an ordered list, because the order is the semantics: drop_caches before sync would leave the dirty pages it was meant to remove. fstrim discards the free blocks of every writable block filesystem but the scratch disks, which no published capture carries, one range at a time: it stops at its budget, and the next fstrim resumes each filesystem where this one stopped. stop_reclaim stops the guest's DAMON reclaim (the kernel's module or the agent's context) and answers ran once the reclaim's thread has ended; a thread that runs on answers failed. The agent holds the reclaim stopped until the guest takes a restore seed, and then starts it only when the guest's file pages grow. It answers unsupported where the guest runs no reclaim. Added in 1.3; only a startup build sends it, last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ReclaimStep {
    #[serde(rename = "sync")]
    Sync,
    #[serde(rename = "drop_caches")]
    DropCaches,
    #[serde(rename = "compact_memory")]
    CompactMemory,
    #[serde(rename = "fstrim")]
    Fstrim,
    #[serde(rename = "stop_reclaim")]
    StopReclaim,
}

impl ReclaimStep {
    /// Every value, in the schema's order.
    pub const ALL: [ReclaimStep; 5] = [
        ReclaimStep::Sync,
        ReclaimStep::DropCaches,
        ReclaimStep::CompactMemory,
        ReclaimStep::Fstrim,
        ReclaimStep::StopReclaim,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            ReclaimStep::Sync => "sync",
            ReclaimStep::DropCaches => "drop_caches",
            ReclaimStep::CompactMemory => "compact_memory",
            ReclaimStep::Fstrim => "fstrim",
            ReclaimStep::StopReclaim => "stop_reclaim",
        }
    }
}

impl std::fmt::Display for ReclaimStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What one step actually did. Reported for every requested step, because a step that silently did nothing and a step that ran are the same snapshot size from the outside and a very different thing to debug.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReclaimStepOutcome {
    pub step: ReclaimStep,
    pub outcome: ReclaimResult,
    pub elapsed_ms: u64,
    /// The bytes the step gave back, for a step that counts them: what fstrim discarded. Absent for every other step.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub bytes: Option<u64>,
}

/// End the hold of the workload: it runs on. Idempotent, so that a host that lost the answer of a hold can always send it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseWorkloadRequest {
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseWorkloadResponse {
    /// Whether a hold stood.
    pub released: bool,
}

/// The `request` member of [`HostFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestFrame {
    pub request_id: u64,
    pub idempotency_key: crate::IdempotencyKey,
    pub request: AgentRequest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResizePtyPayload {
    pub session_id: u64,
    pub request: ResizePtyRequest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResizePtyRequest {
    pub columns: u32,
    pub rows: u32,
}

/// The `response` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub request_id: u64,
    pub response: AgentResponse,
}

/// Stop the declared application and start it again without overriding its command. The current defaults must match the requested version. A generation precondition fences live retries. The admitted result is retained under its operation key; an identical retry does not stop again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartApplicationRequest {
    pub expected_epoch: String,
    pub expected_revision: u64,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_generation: Option<u64>,
    pub wait_ms: u32,
}

/// never: an execution that ends stays ended. on_failure: one that ends with a code other than 0, or that its liveness ended, is started again. always: every end is started again. Absent is never. A kill a client asks for, or a sandbox's deadline, ends the execution for good under any policy. A start waits after an end for a pause that doubles after each start that ran shorter than ten minutes, up to a cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RestartPolicy {
    #[serde(rename = "never")]
    Never,
    #[serde(rename = "on_failure")]
    OnFailure,
    #[serde(rename = "always")]
    Always,
}

impl RestartPolicy {
    /// Every value, in the schema's order.
    pub const ALL: [RestartPolicy; 3] = [
        RestartPolicy::Never,
        RestartPolicy::OnFailure,
        RestartPolicy::Always,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            RestartPolicy::Never => "never",
            RestartPolicy::OnFailure => "on_failure",
            RestartPolicy::Always => "always",
        }
    }
}

impl std::fmt::Display for RestartPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A restore's seed: a fresh machine ID, which also names the restore, and the host's wall clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreSeed {
    pub machine_id: String,
    pub wall_clock_unix_nanos: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootfsLowerState {
    pub device: String,
    /// The extra devices the mounted EROFS image reads its layers from, in order, each named only once the kernel holds it; empty for a root of one layer.
    pub devices: Vec<String>,
    pub filesystem: String,
    pub read_only: bool,
    pub dax: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootfsState {
    pub transport: RootfsTransport,
    pub device: String,
    pub source: String,
    pub filesystem: String,
    pub read_only: bool,
    pub dax: bool,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub lower: Option<RootfsLowerState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RootfsTransport {
    #[serde(rename = "block")]
    Block,
    #[serde(rename = "unknown")]
    Unknown,
    #[serde(rename = "whole_disk")]
    WholeDisk,
}

impl RootfsTransport {
    /// Every value, in the schema's order.
    pub const ALL: [RootfsTransport; 3] = [
        RootfsTransport::Block,
        RootfsTransport::Unknown,
        RootfsTransport::WholeDisk,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            RootfsTransport::Block => "block",
            RootfsTransport::Unknown => "unknown",
            RootfsTransport::WholeDisk => "whole_disk",
        }
    }
}

impl std::fmt::Display for RootfsTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Who the process runs as. Absent runs it as root. A user is one the guest's /etc/passwd lists, by name or by number, with its primary group, the groups /etc/group gives it and its home; one the image does not list is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum RunAs {
    #[serde(rename = "root")]
    Root(RunAsRoot),
    #[serde(rename = "user")]
    User(RunAsUser),
}

impl RunAs {
    /// Every value of `kind`, in the schema's order.
    pub const KINDS: [&'static str; 2] = ["root", "user"];

    /// The value of `kind` this RunAs carries.
    pub const fn kind(&self) -> &'static str {
        match self {
            RunAs::Root(_) => "root",
            RunAs::User(_) => "user",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunAsRoot {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunAsUser {
    /// A user name /etc/passwd lists, or a decimal uid it lists.
    pub name: String,
}

/// Run the hook the guest holds for point, if any. A before_checkpoint hook stops the checks of every supervised liveness until an after_restore request, a restore's seed or a bound ends that; an after_restore request ends it whether or not the guest holds a hook for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunHookRequest {
    pub point: HookPoint,
    pub reason: HookReason,
    /// The longest the caller waits: the hook runs for the smaller of this and its own timeout.
    pub wait_ms: u32,
}

/// What the hook did, with what its declaration says to do about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunHookResponse {
    pub point: HookPoint,
    pub outcome: HookOutcome,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub mode: Option<HookMode>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub on_failure: Option<HookFailure>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub on_expiry_abort: Option<ExpiryHookAbort>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub exit_code: Option<i32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub http_status: Option<u32>,
    /// The end of what an exec hook wrote to its standard error, or why the hook did not run or had no answer.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub stderr_tail: Option<String>,
    pub duration_ms: u64,
}

/// bubblewrap from the agent's drive, started as the process's user, which must not be root: its own user, process, IPC, host-name and cgroup namespaces, no nested user namespace, no capability, the image read-only with /run and /tmp private, and the filter of a hardened process. A sandbox whose bubblewrap cannot start is an error of the request, never an exit of the command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxConfinement {
    pub network: SandboxNetwork,
    /// How long the process may run. The agent then kills it, as a kill of the execution does: it exits 137.
    pub timeout_ms: u32,
    /// A workspace bound read-write at /workspace, and the working directory unless cwd names one. The process holds the workspace while it runs: any other operation on it is refused as busy.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
}

/// private: a network namespace of the process's own, with loopback only, so no guest service, abstract socket, metadata service or vsock peer is reachable. shared: the guest's network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SandboxNetwork {
    #[serde(rename = "private")]
    Private,
    #[serde(rename = "shared")]
    Shared,
}

impl SandboxNetwork {
    /// Every value, in the schema's order.
    pub const ALL: [SandboxNetwork; 2] = [SandboxNetwork::Private, SandboxNetwork::Shared];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            SandboxNetwork::Private => "private",
            SandboxNetwork::Shared => "shared",
        }
    }
}

impl std::fmt::Display for SandboxNetwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One sentry of the guest at the request: who started it, the lines of its log that no confirmed answer carried, its metrics and the watchdog's check, and its dump where the request was for dumps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentryDiagnostics {
    pub launcher: SentryLauncher,
    /// The OCI container whose sentry this is, for a sentry that agentrun-sentry-oci started.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub container: Option<String>,
    /// The lines of the sentry's log that no confirmed answer carried, one JSON record each, oldest first; for a dump, the newest lines. At most this many bytes: past them, the newest whole lines.
    pub log: String,
    /// The bytes of the log that went to no answer: past the bound of an answer, or out of the agent's ring, since the sentry started.
    pub log_dropped_bytes: u64,
    pub metrics: Vec<SentryMetric>,
    pub health: SentryHealth,
    /// The stack of each thread of the sentry, read from outside it, in an answer of getSentryDumps.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub dump: Option<String>,
    /// Why a part is missing or empty: the sentry did not answer, or ended.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub error: Option<String>,
}

/// How the sentry ended that an execution ran in, where its end took the execution with it: exit_code is 137 then, whatever the program did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentryEnd {
    pub kind: SentryEndKind,
    /// For a panic, the file and the line of the sentry's code, as file:line. The panic's text stays in the sentry's log.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub panicked_at: Option<String>,
}

/// panic: the sentry's code panicked. refused_call: it made a system call that its own filter refuses. fault: it met a memory or an instruction fault. killed: the guest kernel or a program outside the sentry killed it, for memory above all. stopped: the agent ended it, whose control connection had ended. exit: any other end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SentryEndKind {
    #[serde(rename = "panic")]
    Panic,
    #[serde(rename = "refused_call")]
    RefusedCall,
    #[serde(rename = "fault")]
    Fault,
    #[serde(rename = "killed")]
    Killed,
    #[serde(rename = "stopped")]
    Stopped,
    #[serde(rename = "exit")]
    Exit,
}

impl SentryEndKind {
    /// Every value, in the schema's order.
    pub const ALL: [SentryEndKind; 6] = [
        SentryEndKind::Panic,
        SentryEndKind::RefusedCall,
        SentryEndKind::Fault,
        SentryEndKind::Killed,
        SentryEndKind::Stopped,
        SentryEndKind::Exit,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            SentryEndKind::Panic => "panic",
            SentryEndKind::RefusedCall => "refused_call",
            SentryEndKind::Fault => "fault",
            SentryEndKind::Killed => "killed",
            SentryEndKind::Stopped => "stopped",
            SentryEndKind::Exit => "exit",
        }
    }
}

impl std::fmt::Display for SentryEndKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The watchdog's check at the request: the tenant threads and the control requests stuck in the sentry, and a dispatch of async events that does not end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentryHealth {
    /// The time past which a thread or a request is stuck.
    pub timeout_ms: u64,
    /// The check could not take the sentry's thread table in time: a thread of the sentry holds it.
    pub table_busy: bool,
    pub stuck: Vec<SentryStuck>,
    /// A dispatch of async events that has not ended for the timeout, since the check first saw it; 0 where none.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub async_stuck_ms: Option<u64>,
}

/// agent: the sentry that agentrun-agent started for its executions. oci: a sentry that agentrun-sentry-oci started for an OCI container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SentryLauncher {
    #[serde(rename = "agent")]
    Agent,
    #[serde(rename = "oci")]
    Oci,
}

impl SentryLauncher {
    /// Every value, in the schema's order.
    pub const ALL: [SentryLauncher; 2] = [SentryLauncher::Agent, SentryLauncher::Oci];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            SentryLauncher::Agent => "agent",
            SentryLauncher::Oci => "oci",
        }
    }
}

impl std::fmt::Display for SentryLauncher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One metric of the sentry, by its Prometheus name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentryMetric {
    pub name: String,
    pub kind: SentryMetricKind,
    pub labels: BTreeMap<String, String>,
    pub value: u64,
}

/// counter: a count that only grows while the sentry runs. gauge: a value now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SentryMetricKind {
    #[serde(rename = "counter")]
    Counter,
    #[serde(rename = "gauge")]
    Gauge,
}

impl SentryMetricKind {
    /// Every value, in the schema's order.
    pub const ALL: [SentryMetricKind; 2] = [SentryMetricKind::Counter, SentryMetricKind::Gauge];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            SentryMetricKind::Counter => "counter",
            SentryMetricKind::Gauge => "gauge",
        }
    }
}

impl std::fmt::Display for SentryMetricKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A tenant thread, or a control request, that has not moved in the sentry for the timeout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentryStuck {
    pub stuck_ms: u64,
    /// The tenant thread's process, by the sentry's id.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub pid: Option<i64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub tid: Option<i64>,
    /// The sentry's thread that serves it, by its id in the sentry's PID namespace, which the log names and the dump prints as sentry-tid.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub host_tid: Option<i64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub comm: Option<String>,
    /// The call that the sentry serves for it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub call: Option<u64>,
    /// The kind of a stuck control request.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub request: Option<String>,
}

/// The metadata document the agent serves at 169.254.169.254.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServeMetadataPayload {
    pub document: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceBootstrap {
    pub instance_id: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub network: Option<GuestNativeNetwork>,
    pub adopt: bool,
    pub sandbox_id: String,
    /// The node's wall clock when it sent the bootstrap, in nanoseconds since the Unix epoch. The agent sets the guest's clock to it when the bootstrap binds the service: a guest's clock at boot can be wrong, as Windows' is an hour off after its time zone's daylight saving time changed, and with no outbound network no time service corrects it.
    pub wall_clock_unix_nanos: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceBootstrapped {
    pub instance_id: String,
    pub sandbox_id: String,
}

/// Bind a restored agent service to its new run; `entropy` is mixed into the guest kernel's generator.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceResume {
    pub instance_id: String,
    pub sandbox_id: String,
    pub tenancy: u64,
    pub generation: u64,
    pub restore_id: String,
    pub wall_clock_unix_nanos: u64,
    #[serde(deserialize_with = "nullable")]
    pub network: Option<GuestNativeNetwork>,
    pub entropy: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceResumed {
    pub instance_id: String,
    pub sandbox_id: String,
    pub tenancy: u64,
    pub generation: u64,
    pub restore_id: String,
}

/// The `session_exit` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionExitFrame {
    pub session_id: u64,
    pub exit_code: i64,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub setup_error: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub oom_killed: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SessionKind {
    #[serde(rename = "shell")]
    Shell,
    #[serde(rename = "pty")]
    Pty,
}

impl SessionKind {
    /// Every value, in the schema's order.
    pub const ALL: [SessionKind; 2] = [SessionKind::Shell, SessionKind::Pty];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            SessionKind::Shell => "shell",
            SessionKind::Pty => "pty",
        }
    }
}

impl std::fmt::Display for SessionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Node-owned delivery of guest defaults and their atomic file. Inherit reads the current state; merge overlays values; replace supplies the complete map. Persistent sandbox changes use the control-plane environment API. Running processes retain their environments. Names and values total at most 131072 UTF-8 bytes; NUL and reserved platform names are refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetEnvironmentRequest {
    /// Names match ^[A-Za-z_][A-Za-z0-9_]*$ and are at most 256 bytes; the agent refuses any other.
    pub env: BTreeMap<String, String>,
    pub mode: EnvironmentApplyMode,
    /// When present, refuse a different guest run.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub epoch: Option<String>,
    /// Explicit revision for replacement or recovery. Equal revisions require equal values; lower revisions are refused.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub revision: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub reader_gid: Option<u32>,
}

/// The hooks of the template's start, replacing the ones the agent held, with the user, directory and environment they run under. The agent holds them in memory, so every snapshot of the guest carries them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetHooksRequest {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub run_as: Option<RunAs>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub before_checkpoint: Option<Hook>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub after_restore: Option<Hook>,
}

/// Whether the memory guard ends a process before the kernel would. It goes on raising the limit where nothing is left to end, either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetMemoryGuardRequest {
    pub early_kill: bool,
}

/// Wait until the guest has `plugged_mib` of plugged memory online, then move the guest's reclaim, where its agent runs one, over every range of its memory. Idempotent by its target: a guest that has it already only moves its reclaim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetOnlineMemoryRequest {
    pub plugged_mib: u64,
}

/// The guest's memory once the request ends: how much plugged memory it has online, in MiB, and how many ranges of memory its reclaim watches (0 where its agent runs none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetOnlineMemoryResponse {
    pub plugged_mib: u64,
    pub reclaim_ranges: u32,
}

/// Bring the guest's online CPUs to `count`: online the lowest offline CPUs, or offline the highest online ones, one at a time, never CPU 0. Idempotent by its target: a guest already at `count` changes nothing. Refused when `count` is more than the CPUs the guest has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetOnlineVcpusRequest {
    pub count: u32,
}

/// The guest's CPUs once the request ends: how many are online, and how many it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetOnlineVcpusResponse {
    pub online: u32,
    pub possible: u32,
}

/// Declare and start the one application. The declaration is immutable for this guest and is carried by memory snapshots. Command env, name and confinement must be absent; defaults are resolved at each launch. This returns the execution before readiness, which the node checks on initial boot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartApplicationRequest {
    pub command: ExecRequest,
    pub readiness: ApplicationReadiness,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub stop: Option<ApplicationStop>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamOffset {
    pub stream: OutputStreamName,
    /// How many bytes of this stream the caller already holds.
    pub offset: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamReplay {
    pub stream: OutputStreamName,
    /// First byte replayed. Greater than the offset asked for when the bytes between were no longer retained.
    pub from: u64,
    /// Where the replay ends and live output continues.
    pub to: u64,
}

/// What the agent did with a supervised name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupervisedCommand {
    pub name: String,
    /// Whether an execution runs under the name: false while the agent waits to start one again, and after an end it does not start one again for.
    pub running: bool,
    /// The execution that runs, or ran last, under the name.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub execution_id: Option<u64>,
    /// Executions the agent started again after an end.
    pub restarts: u64,
    /// Executions the agent ended because their liveness failed.
    pub liveness_kills: u64,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_end: Option<SupervisedEnd>,
}

/// How the last execution under a supervised name ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupervisedEnd {
    pub exit_code: i32,
    /// Whether the guest kernel's OOM killer ended its process, as ExecResult.oom_killed says.
    pub oom_killed: bool,
    /// Whether the agent ended it because its liveness failed.
    pub liveness: bool,
    /// When the agent saw the end, by the guest's clock.
    pub at_unix_ms: u64,
}

/// What the agent does with a named execution for as long as the guest runs: it checks the execution's liveness, and starts it again when it ends, as the restart policy says. Each start takes the name again and the same request. A supervision needs a name, and a liveness check needs a process that shares the guest's network. While the guest's filesystems are frozen no check runs, and a restored guest checks again only after the initial delay.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supervision {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub liveness: Option<Liveness>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart: Option<RestartPolicy>,
}

/// Passes when a connection to port of the guest's loopback (127.0.0.1, then ::1) is accepted within the timeout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TcpLivenessProbe {
    pub port: u32,
}

/// Release a freeze taken by quiesce. Idempotent: a filesystem that is not frozen is reported in `thawed` all the same, because the caller's postcondition is 'nothing is left frozen', and a thaw that has to know whether it is the first one cannot be used on a recovery path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThawGuestRequest {
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThawGuestResponse {
    pub thawed: Vec<String>,
}

/// One toolkit mount the guest mounts: the entry of the server's tree of toolkit mounts at its index, at its path, read-only (ro) as a bind mount, or writable (rw) as an overlay whose upper is on the root's disk under the toolkit's ID, its root given the attributes of the toolkit's root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitGuestMount {
    pub index: u32,
    pub path: String,
    pub mode: ToolkitGuestMountMode,
    /// The toolkit's artifact ID, which names the upper of a writable mount: an upper is valid over its own toolkit's image alone.
    pub toolkit: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ToolkitGuestMountMode {
    #[serde(rename = "ro")]
    Ro,
    #[serde(rename = "rw")]
    Rw,
}

impl ToolkitGuestMountMode {
    /// Every value, in the schema's order.
    pub const ALL: [ToolkitGuestMountMode; 2] =
        [ToolkitGuestMountMode::Ro, ToolkitGuestMountMode::Rw];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            ToolkitGuestMountMode::Ro => "ro",
            ToolkitGuestMountMode::Rw => "rw",
        }
    }
}

impl std::fmt::Display for ToolkitGuestMountMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How an upload reaches its file. in_place writes into the file as bytes arrive. atomic writes a temporary file beside it and renames that over the file once the last byte is written, so a failed upload leaves the file as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TransferCommit {
    #[serde(rename = "in_place")]
    InPlace,
    #[serde(rename = "atomic")]
    Atomic,
}

impl TransferCommit {
    /// Every value, in the schema's order.
    pub const ALL: [TransferCommit; 2] = [TransferCommit::InPlace, TransferCommit::Atomic];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            TransferCommit::InPlace => "in_place",
            TransferCommit::Atomic => "atomic",
        }
    }
}

impl std::fmt::Display for TransferCommit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A digest the agent computes of the bytes as they pass, and returns in TransferEnded. Default none: vsock and TCP already deliver the bytes whole and in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TransferDigest {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "sha256")]
    Sha256,
}

impl TransferDigest {
    /// Every value, in the schema's order.
    pub const ALL: [TransferDigest; 2] = [TransferDigest::None, TransferDigest::Sha256];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            TransferDigest::None => "none",
            TransferDigest::Sha256 => "sha256",
        }
    }
}

impl std::fmt::Display for TransferDigest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which way the bytes move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TransferDirection {
    /// Bytes from the host into the file, from its first byte. An upload belongs to the sandbox under the request's idempotency key, not to the connection: an open with the key of an upload that has not ended takes it over on this connection, from the offset the agent holds, and an open with the key of one that ended answers its result.
    #[serde(rename = "upload")]
    Upload(UploadTransfer),
    /// Bytes from the file to the host. A download belongs to its connection and ends with it; a client resumes by opening another from the offset it holds.
    #[serde(rename = "download")]
    Download(DownloadTransfer),
}

impl TransferDirection {
    /// Every value of `kind`, in the schema's order.
    pub const KINDS: [&'static str; 2] = ["upload", "download"];

    /// The value of `kind` this TransferDirection carries.
    pub const fn kind(&self) -> &'static str {
        match self {
            TransferDirection::Upload(_) => "upload",
            TransferDirection::Download(_) => "download",
        }
    }
}

/// The `transfer_ended` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferEndedFrame {
    pub transfer_id: u64,
    pub result: TransferResult,
}

/// The `transfer_failed` member of [`GuestFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferFailedFrame {
    pub transfer_id: u64,
    pub error: AgentError,
}

/// How a transfer ended: the bytes it moved, and their digest if the open asked for one. It also answers an open whose key names an upload that ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferResult {
    pub bytes: u64,
    /// The SHA-256 of the bytes, in lowercase hex.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sha256: Option<String>,
}

/// Unmount a scratch disk before a capture whose restore may get a fresh disk. The unmount is strict, with no lazy detach: a busy filesystem refuses with conflict and names up to eight processes that hold a file, a working directory or a mapping under its path. Once unmounted, the device's buffers are flushed and an empty read-only tmpfs is mounted at its path, so a write there fails with EROFS until the disk is mounted again. Unmounting a parked or unknown name answers it unmounted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmountBlockRequest {
    pub generation: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmountBlockResponse {
    pub name: String,
    /// The device the disk was mounted from, which a mount after a capture the guest runs on from names again. Absent for a name this agent never mounted.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub device: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmountFilesystemsRequest {
    pub generation: u64,
    pub mounts: Vec<VirtioFsMount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmountFilesystemsResponse {
    pub tags: Vec<String>,
}

/// Unmount the named live NFS mounts before a capture that leaves them out. Every name is unmounted or none: the unmount is strict, with no lazy detach, and a busy mount mounts again what this request unmounted and refuses with conflict, naming up to eight processes that hold a file, a working directory or a mapping under its path. Each unmount uncovers the mount's read-only placeholder. A name not mounted answers it unmounted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmountNfsRequest {
    pub generation: u64,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmountNfsResponse {
    pub names: Vec<String>,
}

/// The upload is open on this connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadOpened {
    pub transfer_id: u64,
    /// The offset of the next byte the agent takes: 0 for a new upload, and the bytes it holds for one taken over. The host sends from here.
    pub offset: u64,
    /// The offset the host may send up to. A FileInput frame past it ends the upload as a protocol error.
    pub credit: u64,
}

/// Bytes from the host into the file, from its first byte. An upload belongs to the sandbox under the request's idempotency key, not to the connection: an open with the key of an upload that has not ended takes it over on this connection, from the offset the agent holds, and an open with the key of one that ended answers its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadTransfer {
    pub commit: TransferCommit,
    /// Whether a file that does not exist is created. Default true.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub create: Option<bool>,
    /// Whether an in_place upload first cuts the file to nothing. Default true. An atomic upload always replaces the whole file and refuses false.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub truncate: Option<bool>,
    /// The permission bits of a file the upload creates. An atomic upload over an existing file keeps that file's mode and owner unless this names a mode.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub mode: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VirtioFsMount {
    /// Absolute in-guest mount point, chosen by the host from the mount declaration. The guest no longer derives a path from the transport tag, so a product can express /workspace or /models/llama directly.
    pub mount_point: String,
    pub read_only: bool,
    pub tag: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaitFilesystemDevicesRequest {
    pub tags: Vec<String>,
    pub state: FilesystemDeviceState,
    pub timeout_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaitFilesystemDevicesResponse {
    pub tags: Vec<String>,
    pub state: FilesystemDeviceState,
}

/// renamed names a path something was moved away from; where it was moved to, if still inside the watch, follows as created. After the agent loses kernel events it compares the tree with its last record, and an event already reported may be reported again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WatchEventKind {
    #[serde(rename = "created")]
    Created,
    #[serde(rename = "modified")]
    Modified,
    #[serde(rename = "removed")]
    Removed,
    #[serde(rename = "renamed")]
    Renamed,
}

impl WatchEventKind {
    /// Every value, in the schema's order.
    pub const ALL: [WatchEventKind; 4] = [
        WatchEventKind::Created,
        WatchEventKind::Modified,
        WatchEventKind::Removed,
        WatchEventKind::Renamed,
    ];

    /// The value's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            WatchEventKind::Created => "created",
            WatchEventKind::Modified => "modified",
            WatchEventKind::Removed => "removed",
            WatchEventKind::Renamed => "renamed",
        }
    }
}

impl std::fmt::Display for WatchEventKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceCommitResponse {
    pub bytes_written: u64,
    pub files_changed: u64,
    pub workspace_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceCreateRequest {
    pub base_path: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceCreateResponse {
    pub workspace_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceDeleteResponse {
    pub deleted: bool,
}

/// The end of a diff. Before it, ResponseData frames of the same request carry the diff, an OCI image layer: an uncompressed tar of what the workspace's commands wrote, .wh.<name> for each entry they removed, .wh..wh..opq in each directory they replaced whole, and PAX records for long or non-UTF-8 names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceDiffResponse {
    /// The bytes of the layer those frames carried.
    pub bytes: u64,
    pub workspace_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceRequest {
    pub workspace_id: String,
}

/// Write the filesystem of one scratch disk back to its device, with syncfs, while every program runs on: nothing is frozen and no other filesystem is written back. The answer comes when everything that was dirty at the request is on the device, so a cut of the disk after it holds each write that had returned in the guest before the request. A request that finds a write-back of its disk under way waits for it and then takes part in one that begins after its arrival, never in the running one; each request has a key of its own and no answer is remembered. A disk that is not mounted answers not_found, and one whose path has another filesystem mounted over it conflict. An unmount of the disk waits for its write-backs. Without a name the disk is the root's: the filesystem under the root's overlay is written back, which holds the overlay's upper files whether or not the overlay keeps its syncs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteBackBlockRequest {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteBackBlockResponse {
    /// The disk that was written back, which the caller compares with the one it asked for; absent for the root's.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<String>,
}

/// A required field whose value may be `null`: absent is refused.
fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// An optional field that, when present, holds a value: `null` is refused like any other value of the wrong type.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

// Generated from specs/json/agent-operations.schema.json by `npm run codegen`. Never edit by hand.

//! Boundary validation: a JSON value is checked against its model's schema in the document before it is
//! decoded, so every pattern, length, bound, count and closed value the schema states holds for a decoded
//! model. The models alone enforce field names, types and enumerations only.

#![forbid(unsafe_code)]

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::models;

/// Where a JSON value breaks its schema, and the rule it breaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The JSON path of the value: `$` for the whole value, `$.a[0]` below it.
    pub at: String,
    /// The rule the value breaks.
    pub rule: &'static str,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.at, self.rule)
    }
}

/// A model whose JSON form a schema of the document constrains.
pub trait Validated {
    /// The model's name in the document.
    const NAME: &'static str;

    /// Checks a JSON value against the model's schema.
    fn validate(value: &Value) -> Result<(), Violation>;
}

/// Checks a JSON value against the schema the document names `name`; `None` when it names none.
pub fn validate(name: &str, value: &Value) -> Option<Result<(), Violation>> {
    let check: fn(&Value, &At<'_>) -> R = match name {
        "AgentError" => check_agent_error,
        "AgentErrorCode" => check_agent_error_code,
        "AgentRequest" => check_agent_request,
        "AgentResponse" => check_agent_response,
        "AgentWire" => check_agent_wire,
        "ApplicationPhase" => check_application_phase,
        "ApplicationProbe" => check_application_probe,
        "ApplicationReadiness" => check_application_readiness,
        "ApplicationStatus" => check_application_status,
        "ApplicationStop" => check_application_stop,
        "AttachRequest" => check_attach_request,
        "AttachResponse" => check_attach_response,
        "BlockFilesystem" => check_block_filesystem,
        "BlockRoot" => check_block_root,
        "BootMarks" => check_boot_marks,
        "CloseSessionPayload" => check_close_session_payload,
        "CloseSessionResponse" => check_close_session_response,
        "Confinement" => check_confinement,
        "CreateSessionRequest" => check_create_session_request,
        "CreateSessionResponse" => check_create_session_response,
        "DiagnosticCpu" => check_diagnostic_cpu,
        "DiagnosticGuard" => check_diagnostic_guard,
        "DiagnosticMemory" => check_diagnostic_memory,
        "DiagnosticProcess" => check_diagnostic_process,
        "DiagnosticSample" => check_diagnostic_sample,
        "DiagnosticTrigger" => check_diagnostic_trigger,
        "DiagnosticWorkload" => check_diagnostic_workload,
        "DownloadOpened" => check_download_opened,
        "DownloadTransfer" => check_download_transfer,
        "EnvironmentApplyMode" => check_environment_apply_mode,
        "EnvironmentSnapshot" => check_environment_snapshot,
        "ExchangeMarks" => check_exchange_marks,
        "ExecAccepted" => check_exec_accepted,
        "ExecHookAction" => check_exec_hook_action,
        "ExecRequest" => check_exec_request,
        "ExecResult" => check_exec_result,
        "ExpiryHookAbort" => check_expiry_hook_abort,
        "FileKind" => check_file_kind,
        "FileStatRequest" => check_file_stat_request,
        "FileStatResponse" => check_file_stat_response,
        "FileWatchEvent" => check_file_watch_event,
        "FileWatchRequest" => check_file_watch_request,
        "FileWatchResponse" => check_file_watch_response,
        "FilesystemDeviceState" => check_filesystem_device_state,
        "FilesystemMountMode" => check_filesystem_mount_mode,
        "GetDiagnosticsRequest" => check_get_diagnostics_request,
        "GetDiagnosticsResponse" => check_get_diagnostics_response,
        "GetSentryDumpsRequest" => check_get_sentry_dumps_request,
        "GetSentryDumpsResponse" => check_get_sentry_dumps_response,
        "GuestAddress" => check_guest_address,
        "GuestFrame" => check_guest_frame,
        "GuestNativeNetwork" => check_guest_native_network,
        "HardenedConfinement" => check_hardened_confinement,
        "Hello" => check_hello,
        "HoldWorkloadRequest" => check_hold_workload_request,
        "HoldWorkloadResponse" => check_hold_workload_response,
        "Hook" => check_hook,
        "HookAction" => check_hook_action,
        "HookFailure" => check_hook_failure,
        "HookMode" => check_hook_mode,
        "HookOutcome" => check_hook_outcome,
        "HookPoint" => check_hook_point,
        "HookPoints" => check_hook_points,
        "HookReason" => check_hook_reason,
        "HookRun" => check_hook_run,
        "HostFrame" => check_host_frame,
        "HttpHookAction" => check_http_hook_action,
        "HttpLivenessProbe" => check_http_liveness_probe,
        "IdleReclaim" => check_idle_reclaim,
        "KernelConfinement" => check_kernel_confinement,
        "Liveness" => check_liveness,
        "LivenessProbe" => check_liveness_probe,
        "MemoryMetricScope" => check_memory_metric_scope,
        "MetricsResponse" => check_metrics_response,
        "MountBlockRequest" => check_mount_block_request,
        "MountBlockResponse" => check_mount_block_response,
        "MountExportRequest" => check_mount_export_request,
        "MountExportResponse" => check_mount_export_response,
        "MountFilesystemsRequest" => check_mount_filesystems_request,
        "MountFilesystemsResponse" => check_mount_filesystems_response,
        "MountNfsRequest" => check_mount_nfs_request,
        "MountNfsResponse" => check_mount_nfs_response,
        "MountToolkitsRequest" => check_mount_toolkits_request,
        "MountToolkitsResponse" => check_mount_toolkits_response,
        "MountedFilesystem" => check_mounted_filesystem,
        "NfsCacheLookups" => check_nfs_cache_lookups,
        "NfsMount" => check_nfs_mount,
        "NoConfinement" => check_no_confinement,
        "OomKill" => check_oom_kill,
        "OomScope" => check_oom_scope,
        "OpenTransferRequest" => check_open_transfer_request,
        "OutputStream" => check_output_stream,
        "OutputStreamName" => check_output_stream_name,
        "PlaceNfsPlaceholdersRequest" => check_place_nfs_placeholders_request,
        "PlaceNfsPlaceholdersResponse" => check_place_nfs_placeholders_response,
        "ProcessKind" => check_process_kind,
        "QuiesceGuestRequest" => check_quiesce_guest_request,
        "QuiesceGuestResponse" => check_quiesce_guest_response,
        "ReclaimGuestRequest" => check_reclaim_guest_request,
        "ReclaimGuestResponse" => check_reclaim_guest_response,
        "ReclaimResult" => check_reclaim_result,
        "ReclaimStep" => check_reclaim_step,
        "ReclaimStepOutcome" => check_reclaim_step_outcome,
        "ReleaseWorkloadRequest" => check_release_workload_request,
        "ReleaseWorkloadResponse" => check_release_workload_response,
        "ResizePtyPayload" => check_resize_pty_payload,
        "ResizePtyRequest" => check_resize_pty_request,
        "RestartApplicationRequest" => check_restart_application_request,
        "RestartPolicy" => check_restart_policy,
        "RestoreSeed" => check_restore_seed,
        "RootfsLowerState" => check_rootfs_lower_state,
        "RootfsState" => check_rootfs_state,
        "RootfsTransport" => check_rootfs_transport,
        "RunAs" => check_run_as,
        "RunAsRoot" => check_run_as_root,
        "RunAsUser" => check_run_as_user,
        "RunHookRequest" => check_run_hook_request,
        "RunHookResponse" => check_run_hook_response,
        "SandboxConfinement" => check_sandbox_confinement,
        "SandboxNetwork" => check_sandbox_network,
        "SentryDiagnostics" => check_sentry_diagnostics,
        "SentryEnd" => check_sentry_end,
        "SentryEndKind" => check_sentry_end_kind,
        "SentryHealth" => check_sentry_health,
        "SentryLauncher" => check_sentry_launcher,
        "SentryMetric" => check_sentry_metric,
        "SentryMetricKind" => check_sentry_metric_kind,
        "SentryStuck" => check_sentry_stuck,
        "ServeMetadataPayload" => check_serve_metadata_payload,
        "ServiceBootstrap" => check_service_bootstrap,
        "ServiceBootstrapped" => check_service_bootstrapped,
        "ServiceResume" => check_service_resume,
        "ServiceResumed" => check_service_resumed,
        "SessionKind" => check_session_kind,
        "SetEnvironmentRequest" => check_set_environment_request,
        "SetHooksRequest" => check_set_hooks_request,
        "SetMemoryGuardRequest" => check_set_memory_guard_request,
        "SetOnlineMemoryRequest" => check_set_online_memory_request,
        "SetOnlineMemoryResponse" => check_set_online_memory_response,
        "SetOnlineVcpusRequest" => check_set_online_vcpus_request,
        "SetOnlineVcpusResponse" => check_set_online_vcpus_response,
        "StartApplicationRequest" => check_start_application_request,
        "StreamOffset" => check_stream_offset,
        "StreamReplay" => check_stream_replay,
        "SupervisedCommand" => check_supervised_command,
        "SupervisedEnd" => check_supervised_end,
        "Supervision" => check_supervision,
        "TcpLivenessProbe" => check_tcp_liveness_probe,
        "ThawGuestRequest" => check_thaw_guest_request,
        "ThawGuestResponse" => check_thaw_guest_response,
        "ToolkitGuestMount" => check_toolkit_guest_mount,
        "ToolkitGuestMountMode" => check_toolkit_guest_mount_mode,
        "TransferCommit" => check_transfer_commit,
        "TransferDigest" => check_transfer_digest,
        "TransferDirection" => check_transfer_direction,
        "TransferResult" => check_transfer_result,
        "UnmountBlockRequest" => check_unmount_block_request,
        "UnmountBlockResponse" => check_unmount_block_response,
        "UnmountFilesystemsRequest" => check_unmount_filesystems_request,
        "UnmountFilesystemsResponse" => check_unmount_filesystems_response,
        "UnmountNfsRequest" => check_unmount_nfs_request,
        "UnmountNfsResponse" => check_unmount_nfs_response,
        "UploadOpened" => check_upload_opened,
        "UploadTransfer" => check_upload_transfer,
        "VirtioFsMount" => check_virtio_fs_mount,
        "WaitFilesystemDevicesRequest" => check_wait_filesystem_devices_request,
        "WaitFilesystemDevicesResponse" => check_wait_filesystem_devices_response,
        "WatchEventKind" => check_watch_event_kind,
        "WorkspaceCommitResponse" => check_workspace_commit_response,
        "WorkspaceCreateRequest" => check_workspace_create_request,
        "WorkspaceCreateResponse" => check_workspace_create_response,
        "WorkspaceDeleteResponse" => check_workspace_delete_response,
        "WorkspaceDiffResponse" => check_workspace_diff_response,
        "WorkspaceRequest" => check_workspace_request,
        "WriteBackBlockRequest" => check_write_back_block_request,
        "WriteBackBlockResponse" => check_write_back_block_response,
        _ => return None,
    };
    Some(check(value, &At::Root))
}

/// Every schema name of the document, sorted.
pub const NAMES: &[&str] = &[
    "AgentError",
    "AgentErrorCode",
    "AgentRequest",
    "AgentResponse",
    "AgentWire",
    "ApplicationPhase",
    "ApplicationProbe",
    "ApplicationReadiness",
    "ApplicationStatus",
    "ApplicationStop",
    "AttachRequest",
    "AttachResponse",
    "BlockFilesystem",
    "BlockRoot",
    "BootMarks",
    "CloseSessionPayload",
    "CloseSessionResponse",
    "Confinement",
    "CreateSessionRequest",
    "CreateSessionResponse",
    "DiagnosticCpu",
    "DiagnosticGuard",
    "DiagnosticMemory",
    "DiagnosticProcess",
    "DiagnosticSample",
    "DiagnosticTrigger",
    "DiagnosticWorkload",
    "DownloadOpened",
    "DownloadTransfer",
    "EnvironmentApplyMode",
    "EnvironmentSnapshot",
    "ExchangeMarks",
    "ExecAccepted",
    "ExecHookAction",
    "ExecRequest",
    "ExecResult",
    "ExpiryHookAbort",
    "FileKind",
    "FileStatRequest",
    "FileStatResponse",
    "FileWatchEvent",
    "FileWatchRequest",
    "FileWatchResponse",
    "FilesystemDeviceState",
    "FilesystemMountMode",
    "GetDiagnosticsRequest",
    "GetDiagnosticsResponse",
    "GetSentryDumpsRequest",
    "GetSentryDumpsResponse",
    "GuestAddress",
    "GuestFrame",
    "GuestNativeNetwork",
    "HardenedConfinement",
    "Hello",
    "HoldWorkloadRequest",
    "HoldWorkloadResponse",
    "Hook",
    "HookAction",
    "HookFailure",
    "HookMode",
    "HookOutcome",
    "HookPoint",
    "HookPoints",
    "HookReason",
    "HookRun",
    "HostFrame",
    "HttpHookAction",
    "HttpLivenessProbe",
    "IdleReclaim",
    "KernelConfinement",
    "Liveness",
    "LivenessProbe",
    "MemoryMetricScope",
    "MetricsResponse",
    "MountBlockRequest",
    "MountBlockResponse",
    "MountExportRequest",
    "MountExportResponse",
    "MountFilesystemsRequest",
    "MountFilesystemsResponse",
    "MountNfsRequest",
    "MountNfsResponse",
    "MountToolkitsRequest",
    "MountToolkitsResponse",
    "MountedFilesystem",
    "NfsCacheLookups",
    "NfsMount",
    "NoConfinement",
    "OomKill",
    "OomScope",
    "OpenTransferRequest",
    "OutputStream",
    "OutputStreamName",
    "PlaceNfsPlaceholdersRequest",
    "PlaceNfsPlaceholdersResponse",
    "ProcessKind",
    "QuiesceGuestRequest",
    "QuiesceGuestResponse",
    "ReclaimGuestRequest",
    "ReclaimGuestResponse",
    "ReclaimResult",
    "ReclaimStep",
    "ReclaimStepOutcome",
    "ReleaseWorkloadRequest",
    "ReleaseWorkloadResponse",
    "ResizePtyPayload",
    "ResizePtyRequest",
    "RestartApplicationRequest",
    "RestartPolicy",
    "RestoreSeed",
    "RootfsLowerState",
    "RootfsState",
    "RootfsTransport",
    "RunAs",
    "RunAsRoot",
    "RunAsUser",
    "RunHookRequest",
    "RunHookResponse",
    "SandboxConfinement",
    "SandboxNetwork",
    "SentryDiagnostics",
    "SentryEnd",
    "SentryEndKind",
    "SentryHealth",
    "SentryLauncher",
    "SentryMetric",
    "SentryMetricKind",
    "SentryStuck",
    "ServeMetadataPayload",
    "ServiceBootstrap",
    "ServiceBootstrapped",
    "ServiceResume",
    "ServiceResumed",
    "SessionKind",
    "SetEnvironmentRequest",
    "SetHooksRequest",
    "SetMemoryGuardRequest",
    "SetOnlineMemoryRequest",
    "SetOnlineMemoryResponse",
    "SetOnlineVcpusRequest",
    "SetOnlineVcpusResponse",
    "StartApplicationRequest",
    "StreamOffset",
    "StreamReplay",
    "SupervisedCommand",
    "SupervisedEnd",
    "Supervision",
    "TcpLivenessProbe",
    "ThawGuestRequest",
    "ThawGuestResponse",
    "ToolkitGuestMount",
    "ToolkitGuestMountMode",
    "TransferCommit",
    "TransferDigest",
    "TransferDirection",
    "TransferResult",
    "UnmountBlockRequest",
    "UnmountBlockResponse",
    "UnmountFilesystemsRequest",
    "UnmountFilesystemsResponse",
    "UnmountNfsRequest",
    "UnmountNfsResponse",
    "UploadOpened",
    "UploadTransfer",
    "VirtioFsMount",
    "WaitFilesystemDevicesRequest",
    "WaitFilesystemDevicesResponse",
    "WatchEventKind",
    "WorkspaceCommitResponse",
    "WorkspaceCreateRequest",
    "WorkspaceCreateResponse",
    "WorkspaceDeleteResponse",
    "WorkspaceDiffResponse",
    "WorkspaceRequest",
    "WriteBackBlockRequest",
    "WriteBackBlockResponse",
];

/// The values of the document's string enumerations, by schema name, sorted by name.
pub const ENUMERATIONS: &[(&str, &[&str])] = &[
    (
        "AgentErrorCode",
        &[
            "invalid_request",
            "not_found",
            "conflict",
            "permission_denied",
            "resource_exhausted",
            "unsupported",
            "indeterminate",
            "internal",
        ],
    ),
    (
        "ApplicationPhase",
        &[
            "absent", "running", "stopping", "starting", "ready", "failed",
        ],
    ),
    ("BlockFilesystem", &["ext4", "xfs"]),
    ("DiagnosticTrigger", &["timer", "event"]),
    ("EnvironmentApplyMode", &["inherit", "merge", "replace"]),
    ("ExpiryHookAbort", &["kill", "filesystem_only"]),
    ("FileKind", &["regular", "directory", "symlink", "other"]),
    ("FilesystemDeviceState", &["present", "absent"]),
    ("FilesystemMountMode", &["coldplug", "restore_reconcile"]),
    ("HookFailure", &["ignore", "abort"]),
    ("HookMode", &["sync", "async"]),
    (
        "HookOutcome",
        &["none", "passed", "failed", "timed_out", "started"],
    ),
    ("HookPoint", &["before_checkpoint", "after_restore"]),
    ("HookReason", &["checkpoint", "restored", "source_resumed"]),
    ("MemoryMetricScope", &["guest_visible_not_host_resident"]),
    ("NfsCacheLookups", &["all", "positive"]),
    ("OomScope", &["cgroup", "guest", "early"]),
    ("OutputStream", &["stdout", "stderr", "pty"]),
    ("OutputStreamName", &["stdout", "stderr", "pty"]),
    ("ProcessKind", &["execution", "session"]),
    (
        "ReclaimResult",
        &["ran", "timed_out", "unsupported", "failed"],
    ),
    (
        "ReclaimStep",
        &[
            "sync",
            "drop_caches",
            "compact_memory",
            "fstrim",
            "stop_reclaim",
        ],
    ),
    ("RestartPolicy", &["never", "on_failure", "always"]),
    ("RootfsTransport", &["block", "unknown", "whole_disk"]),
    ("SandboxNetwork", &["private", "shared"]),
    (
        "SentryEndKind",
        &[
            "panic",
            "refused_call",
            "fault",
            "killed",
            "stopped",
            "exit",
        ],
    ),
    ("SentryLauncher", &["agent", "oci"]),
    ("SentryMetricKind", &["counter", "gauge"]),
    ("SessionKind", &["shell", "pty"]),
    ("ToolkitGuestMountMode", &["ro", "rw"]),
    ("TransferCommit", &["in_place", "atomic"]),
    ("TransferDigest", &["none", "sha256"]),
    (
        "WatchEventKind",
        &["created", "modified", "removed", "renamed"],
    ),
];

/// The values of the string enumeration the document names `name`.
pub fn enumeration(name: &str) -> Option<&'static [&'static str]> {
    ENUMERATIONS
        .binary_search_by(|(n, _)| (*n).cmp(name))
        .ok()
        .map(|i| ENUMERATIONS[i].1)
}

/// Whether every pattern of the document compiles.
pub fn patterns_compile() -> bool {
    [
        &RE_0, &RE_1, &RE_2, &RE_3, &RE_4, &RE_5, &RE_6, &RE_7, &RE_8, &RE_9,
    ]
    .iter()
    .all(|r| r.is_some())
}

impl Validated for models::AgentError {
    const NAME: &'static str = "AgentError";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_agent_error(value, &At::Root)
    }
}

impl Validated for models::AgentErrorCode {
    const NAME: &'static str = "AgentErrorCode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_agent_error_code(value, &At::Root)
    }
}

impl Validated for models::AgentRequest {
    const NAME: &'static str = "AgentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_agent_request(value, &At::Root)
    }
}

impl Validated for models::AgentResponse {
    const NAME: &'static str = "AgentResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_agent_response(value, &At::Root)
    }
}

impl Validated for models::ApplicationPhase {
    const NAME: &'static str = "ApplicationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_phase(value, &At::Root)
    }
}

impl Validated for models::ApplicationProbe {
    const NAME: &'static str = "ApplicationProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_probe(value, &At::Root)
    }
}

impl Validated for models::ApplicationReadiness {
    const NAME: &'static str = "ApplicationReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_readiness(value, &At::Root)
    }
}

impl Validated for models::ApplicationStatus {
    const NAME: &'static str = "ApplicationStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_status(value, &At::Root)
    }
}

impl Validated for models::ApplicationStop {
    const NAME: &'static str = "ApplicationStop";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_stop(value, &At::Root)
    }
}

impl Validated for models::AttachRequest {
    const NAME: &'static str = "AttachRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_attach_request(value, &At::Root)
    }
}

impl Validated for models::AttachResponse {
    const NAME: &'static str = "AttachResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_attach_response(value, &At::Root)
    }
}

impl Validated for models::BlockFilesystem {
    const NAME: &'static str = "BlockFilesystem";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_block_filesystem(value, &At::Root)
    }
}

impl Validated for models::BlockRoot {
    const NAME: &'static str = "BlockRoot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_block_root(value, &At::Root)
    }
}

impl Validated for models::BootMarks {
    const NAME: &'static str = "BootMarks";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_boot_marks(value, &At::Root)
    }
}

impl Validated for models::CloseSessionPayload {
    const NAME: &'static str = "CloseSessionPayload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_close_session_payload(value, &At::Root)
    }
}

impl Validated for models::CloseSessionResponse {
    const NAME: &'static str = "CloseSessionResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_close_session_response(value, &At::Root)
    }
}

impl Validated for models::Confinement {
    const NAME: &'static str = "Confinement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_confinement(value, &At::Root)
    }
}

impl Validated for models::CreateSessionRequest {
    const NAME: &'static str = "CreateSessionRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_create_session_request(value, &At::Root)
    }
}

impl Validated for models::CreateSessionResponse {
    const NAME: &'static str = "CreateSessionResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_create_session_response(value, &At::Root)
    }
}

impl Validated for models::DiagnosticCpu {
    const NAME: &'static str = "DiagnosticCpu";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_diagnostic_cpu(value, &At::Root)
    }
}

impl Validated for models::DiagnosticGuard {
    const NAME: &'static str = "DiagnosticGuard";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_diagnostic_guard(value, &At::Root)
    }
}

impl Validated for models::DiagnosticMemory {
    const NAME: &'static str = "DiagnosticMemory";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_diagnostic_memory(value, &At::Root)
    }
}

impl Validated for models::DiagnosticProcess {
    const NAME: &'static str = "DiagnosticProcess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_diagnostic_process(value, &At::Root)
    }
}

impl Validated for models::DiagnosticSample {
    const NAME: &'static str = "DiagnosticSample";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_diagnostic_sample(value, &At::Root)
    }
}

impl Validated for models::DiagnosticTrigger {
    const NAME: &'static str = "DiagnosticTrigger";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_diagnostic_trigger(value, &At::Root)
    }
}

impl Validated for models::DiagnosticWorkload {
    const NAME: &'static str = "DiagnosticWorkload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_diagnostic_workload(value, &At::Root)
    }
}

impl Validated for models::DownloadOpened {
    const NAME: &'static str = "DownloadOpened";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_download_opened(value, &At::Root)
    }
}

impl Validated for models::DownloadTransfer {
    const NAME: &'static str = "DownloadTransfer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_download_transfer(value, &At::Root)
    }
}

impl Validated for models::EnvironmentApplyMode {
    const NAME: &'static str = "EnvironmentApplyMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_environment_apply_mode(value, &At::Root)
    }
}

impl Validated for models::EnvironmentSnapshot {
    const NAME: &'static str = "EnvironmentSnapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_environment_snapshot(value, &At::Root)
    }
}

impl Validated for models::ExchangeMarks {
    const NAME: &'static str = "ExchangeMarks";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exchange_marks(value, &At::Root)
    }
}

impl Validated for models::ExecAccepted {
    const NAME: &'static str = "ExecAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exec_accepted(value, &At::Root)
    }
}

impl Validated for models::ExecHookAction {
    const NAME: &'static str = "ExecHookAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exec_hook_action(value, &At::Root)
    }
}

impl Validated for models::ExecRequest {
    const NAME: &'static str = "ExecRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exec_request(value, &At::Root)
    }
}

impl Validated for models::ExecResult {
    const NAME: &'static str = "ExecResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exec_result(value, &At::Root)
    }
}

impl Validated for models::ExpiryHookAbort {
    const NAME: &'static str = "ExpiryHookAbort";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_expiry_hook_abort(value, &At::Root)
    }
}

impl Validated for models::FileKind {
    const NAME: &'static str = "FileKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_file_kind(value, &At::Root)
    }
}

impl Validated for models::FileStatRequest {
    const NAME: &'static str = "FileStatRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_file_stat_request(value, &At::Root)
    }
}

impl Validated for models::FileStatResponse {
    const NAME: &'static str = "FileStatResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_file_stat_response(value, &At::Root)
    }
}

impl Validated for models::FileWatchEvent {
    const NAME: &'static str = "FileWatchEvent";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_file_watch_event(value, &At::Root)
    }
}

impl Validated for models::FileWatchRequest {
    const NAME: &'static str = "FileWatchRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_file_watch_request(value, &At::Root)
    }
}

impl Validated for models::FileWatchResponse {
    const NAME: &'static str = "FileWatchResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_file_watch_response(value, &At::Root)
    }
}

impl Validated for models::FilesystemDeviceState {
    const NAME: &'static str = "FilesystemDeviceState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_filesystem_device_state(value, &At::Root)
    }
}

impl Validated for models::FilesystemMountMode {
    const NAME: &'static str = "FilesystemMountMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_filesystem_mount_mode(value, &At::Root)
    }
}

impl Validated for models::GetDiagnosticsRequest {
    const NAME: &'static str = "GetDiagnosticsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_get_diagnostics_request(value, &At::Root)
    }
}

impl Validated for models::GetDiagnosticsResponse {
    const NAME: &'static str = "GetDiagnosticsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_get_diagnostics_response(value, &At::Root)
    }
}

impl Validated for models::GetSentryDumpsRequest {
    const NAME: &'static str = "GetSentryDumpsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_get_sentry_dumps_request(value, &At::Root)
    }
}

impl Validated for models::GetSentryDumpsResponse {
    const NAME: &'static str = "GetSentryDumpsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_get_sentry_dumps_response(value, &At::Root)
    }
}

impl Validated for models::GuestAddress {
    const NAME: &'static str = "GuestAddress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_address(value, &At::Root)
    }
}

impl Validated for models::GuestFrame {
    const NAME: &'static str = "GuestFrame";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_frame(value, &At::Root)
    }
}

impl Validated for models::GuestNativeNetwork {
    const NAME: &'static str = "GuestNativeNetwork";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_native_network(value, &At::Root)
    }
}

impl Validated for models::HardenedConfinement {
    const NAME: &'static str = "HardenedConfinement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hardened_confinement(value, &At::Root)
    }
}

impl Validated for models::Hello {
    const NAME: &'static str = "Hello";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hello(value, &At::Root)
    }
}

impl Validated for models::HoldWorkloadRequest {
    const NAME: &'static str = "HoldWorkloadRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hold_workload_request(value, &At::Root)
    }
}

impl Validated for models::HoldWorkloadResponse {
    const NAME: &'static str = "HoldWorkloadResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hold_workload_response(value, &At::Root)
    }
}

impl Validated for models::Hook {
    const NAME: &'static str = "Hook";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook(value, &At::Root)
    }
}

impl Validated for models::HookAction {
    const NAME: &'static str = "HookAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_action(value, &At::Root)
    }
}

impl Validated for models::HookFailure {
    const NAME: &'static str = "HookFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_failure(value, &At::Root)
    }
}

impl Validated for models::HookMode {
    const NAME: &'static str = "HookMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_mode(value, &At::Root)
    }
}

impl Validated for models::HookOutcome {
    const NAME: &'static str = "HookOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_outcome(value, &At::Root)
    }
}

impl Validated for models::HookPoint {
    const NAME: &'static str = "HookPoint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_point(value, &At::Root)
    }
}

impl Validated for models::HookPoints {
    const NAME: &'static str = "HookPoints";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_points(value, &At::Root)
    }
}

impl Validated for models::HookReason {
    const NAME: &'static str = "HookReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_reason(value, &At::Root)
    }
}

impl Validated for models::HookRun {
    const NAME: &'static str = "HookRun";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_hook_run(value, &At::Root)
    }
}

impl Validated for models::HostFrame {
    const NAME: &'static str = "HostFrame";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_host_frame(value, &At::Root)
    }
}

impl Validated for models::HttpHookAction {
    const NAME: &'static str = "HttpHookAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_http_hook_action(value, &At::Root)
    }
}

impl Validated for models::HttpLivenessProbe {
    const NAME: &'static str = "HttpLivenessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_http_liveness_probe(value, &At::Root)
    }
}

impl Validated for models::IdleReclaim {
    const NAME: &'static str = "IdleReclaim";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_idle_reclaim(value, &At::Root)
    }
}

impl Validated for models::KernelConfinement {
    const NAME: &'static str = "KernelConfinement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_kernel_confinement(value, &At::Root)
    }
}

impl Validated for models::Liveness {
    const NAME: &'static str = "Liveness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_liveness(value, &At::Root)
    }
}

impl Validated for models::LivenessProbe {
    const NAME: &'static str = "LivenessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_liveness_probe(value, &At::Root)
    }
}

impl Validated for models::MemoryMetricScope {
    const NAME: &'static str = "MemoryMetricScope";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_memory_metric_scope(value, &At::Root)
    }
}

impl Validated for models::MetricsResponse {
    const NAME: &'static str = "MetricsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_metrics_response(value, &At::Root)
    }
}

impl Validated for models::MountBlockRequest {
    const NAME: &'static str = "MountBlockRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_block_request(value, &At::Root)
    }
}

impl Validated for models::MountBlockResponse {
    const NAME: &'static str = "MountBlockResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_block_response(value, &At::Root)
    }
}

impl Validated for models::MountExportRequest {
    const NAME: &'static str = "MountExportRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_export_request(value, &At::Root)
    }
}

impl Validated for models::MountExportResponse {
    const NAME: &'static str = "MountExportResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_export_response(value, &At::Root)
    }
}

impl Validated for models::MountFilesystemsRequest {
    const NAME: &'static str = "MountFilesystemsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_filesystems_request(value, &At::Root)
    }
}

impl Validated for models::MountFilesystemsResponse {
    const NAME: &'static str = "MountFilesystemsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_filesystems_response(value, &At::Root)
    }
}

impl Validated for models::MountNfsRequest {
    const NAME: &'static str = "MountNfsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_nfs_request(value, &At::Root)
    }
}

impl Validated for models::MountNfsResponse {
    const NAME: &'static str = "MountNfsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_nfs_response(value, &At::Root)
    }
}

impl Validated for models::MountToolkitsRequest {
    const NAME: &'static str = "MountToolkitsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_toolkits_request(value, &At::Root)
    }
}

impl Validated for models::MountToolkitsResponse {
    const NAME: &'static str = "MountToolkitsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_toolkits_response(value, &At::Root)
    }
}

impl Validated for models::MountedFilesystem {
    const NAME: &'static str = "MountedFilesystem";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mounted_filesystem(value, &At::Root)
    }
}

impl Validated for models::NfsCacheLookups {
    const NAME: &'static str = "NfsCacheLookups";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_nfs_cache_lookups(value, &At::Root)
    }
}

impl Validated for models::NfsMount {
    const NAME: &'static str = "NfsMount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_nfs_mount(value, &At::Root)
    }
}

impl Validated for models::NoConfinement {
    const NAME: &'static str = "NoConfinement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_no_confinement(value, &At::Root)
    }
}

impl Validated for models::OomKill {
    const NAME: &'static str = "OomKill";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_oom_kill(value, &At::Root)
    }
}

impl Validated for models::OomScope {
    const NAME: &'static str = "OomScope";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_oom_scope(value, &At::Root)
    }
}

impl Validated for models::OpenTransferRequest {
    const NAME: &'static str = "OpenTransferRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_open_transfer_request(value, &At::Root)
    }
}

impl Validated for models::OutputStream {
    const NAME: &'static str = "OutputStream";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_output_stream(value, &At::Root)
    }
}

impl Validated for models::OutputStreamName {
    const NAME: &'static str = "OutputStreamName";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_output_stream_name(value, &At::Root)
    }
}

impl Validated for models::PlaceNfsPlaceholdersRequest {
    const NAME: &'static str = "PlaceNfsPlaceholdersRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_place_nfs_placeholders_request(value, &At::Root)
    }
}

impl Validated for models::PlaceNfsPlaceholdersResponse {
    const NAME: &'static str = "PlaceNfsPlaceholdersResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_place_nfs_placeholders_response(value, &At::Root)
    }
}

impl Validated for models::ProcessKind {
    const NAME: &'static str = "ProcessKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_process_kind(value, &At::Root)
    }
}

impl Validated for models::QuiesceGuestRequest {
    const NAME: &'static str = "QuiesceGuestRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_quiesce_guest_request(value, &At::Root)
    }
}

impl Validated for models::QuiesceGuestResponse {
    const NAME: &'static str = "QuiesceGuestResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_quiesce_guest_response(value, &At::Root)
    }
}

impl Validated for models::ReclaimGuestRequest {
    const NAME: &'static str = "ReclaimGuestRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reclaim_guest_request(value, &At::Root)
    }
}

impl Validated for models::ReclaimGuestResponse {
    const NAME: &'static str = "ReclaimGuestResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reclaim_guest_response(value, &At::Root)
    }
}

impl Validated for models::ReclaimResult {
    const NAME: &'static str = "ReclaimResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reclaim_result(value, &At::Root)
    }
}

impl Validated for models::ReclaimStep {
    const NAME: &'static str = "ReclaimStep";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reclaim_step(value, &At::Root)
    }
}

impl Validated for models::ReclaimStepOutcome {
    const NAME: &'static str = "ReclaimStepOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reclaim_step_outcome(value, &At::Root)
    }
}

impl Validated for models::ReleaseWorkloadRequest {
    const NAME: &'static str = "ReleaseWorkloadRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_release_workload_request(value, &At::Root)
    }
}

impl Validated for models::ReleaseWorkloadResponse {
    const NAME: &'static str = "ReleaseWorkloadResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_release_workload_response(value, &At::Root)
    }
}

impl Validated for models::ResizePtyPayload {
    const NAME: &'static str = "ResizePtyPayload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resize_pty_payload(value, &At::Root)
    }
}

impl Validated for models::ResizePtyRequest {
    const NAME: &'static str = "ResizePtyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resize_pty_request(value, &At::Root)
    }
}

impl Validated for models::RestartApplicationRequest {
    const NAME: &'static str = "RestartApplicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restart_application_request(value, &At::Root)
    }
}

impl Validated for models::RestartPolicy {
    const NAME: &'static str = "RestartPolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restart_policy(value, &At::Root)
    }
}

impl Validated for models::RestoreSeed {
    const NAME: &'static str = "RestoreSeed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_seed(value, &At::Root)
    }
}

impl Validated for models::RootfsLowerState {
    const NAME: &'static str = "RootfsLowerState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_lower_state(value, &At::Root)
    }
}

impl Validated for models::RootfsState {
    const NAME: &'static str = "RootfsState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_state(value, &At::Root)
    }
}

impl Validated for models::RootfsTransport {
    const NAME: &'static str = "RootfsTransport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_transport(value, &At::Root)
    }
}

impl Validated for models::RunAs {
    const NAME: &'static str = "RunAs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_run_as(value, &At::Root)
    }
}

impl Validated for models::RunAsRoot {
    const NAME: &'static str = "RunAsRoot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_run_as_root(value, &At::Root)
    }
}

impl Validated for models::RunAsUser {
    const NAME: &'static str = "RunAsUser";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_run_as_user(value, &At::Root)
    }
}

impl Validated for models::RunHookRequest {
    const NAME: &'static str = "RunHookRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_run_hook_request(value, &At::Root)
    }
}

impl Validated for models::RunHookResponse {
    const NAME: &'static str = "RunHookResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_run_hook_response(value, &At::Root)
    }
}

impl Validated for models::SandboxConfinement {
    const NAME: &'static str = "SandboxConfinement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_confinement(value, &At::Root)
    }
}

impl Validated for models::SandboxNetwork {
    const NAME: &'static str = "SandboxNetwork";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_network(value, &At::Root)
    }
}

impl Validated for models::SentryDiagnostics {
    const NAME: &'static str = "SentryDiagnostics";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_diagnostics(value, &At::Root)
    }
}

impl Validated for models::SentryEnd {
    const NAME: &'static str = "SentryEnd";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_end(value, &At::Root)
    }
}

impl Validated for models::SentryEndKind {
    const NAME: &'static str = "SentryEndKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_end_kind(value, &At::Root)
    }
}

impl Validated for models::SentryHealth {
    const NAME: &'static str = "SentryHealth";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_health(value, &At::Root)
    }
}

impl Validated for models::SentryLauncher {
    const NAME: &'static str = "SentryLauncher";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_launcher(value, &At::Root)
    }
}

impl Validated for models::SentryMetric {
    const NAME: &'static str = "SentryMetric";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_metric(value, &At::Root)
    }
}

impl Validated for models::SentryMetricKind {
    const NAME: &'static str = "SentryMetricKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_metric_kind(value, &At::Root)
    }
}

impl Validated for models::SentryStuck {
    const NAME: &'static str = "SentryStuck";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sentry_stuck(value, &At::Root)
    }
}

impl Validated for models::ServeMetadataPayload {
    const NAME: &'static str = "ServeMetadataPayload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_serve_metadata_payload(value, &At::Root)
    }
}

impl Validated for models::ServiceBootstrap {
    const NAME: &'static str = "ServiceBootstrap";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_service_bootstrap(value, &At::Root)
    }
}

impl Validated for models::ServiceBootstrapped {
    const NAME: &'static str = "ServiceBootstrapped";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_service_bootstrapped(value, &At::Root)
    }
}

impl Validated for models::ServiceResume {
    const NAME: &'static str = "ServiceResume";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_service_resume(value, &At::Root)
    }
}

impl Validated for models::ServiceResumed {
    const NAME: &'static str = "ServiceResumed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_service_resumed(value, &At::Root)
    }
}

impl Validated for models::SessionKind {
    const NAME: &'static str = "SessionKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_session_kind(value, &At::Root)
    }
}

impl Validated for models::SetEnvironmentRequest {
    const NAME: &'static str = "SetEnvironmentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_set_environment_request(value, &At::Root)
    }
}

impl Validated for models::SetHooksRequest {
    const NAME: &'static str = "SetHooksRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_set_hooks_request(value, &At::Root)
    }
}

impl Validated for models::SetMemoryGuardRequest {
    const NAME: &'static str = "SetMemoryGuardRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_set_memory_guard_request(value, &At::Root)
    }
}

impl Validated for models::SetOnlineMemoryRequest {
    const NAME: &'static str = "SetOnlineMemoryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_set_online_memory_request(value, &At::Root)
    }
}

impl Validated for models::SetOnlineMemoryResponse {
    const NAME: &'static str = "SetOnlineMemoryResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_set_online_memory_response(value, &At::Root)
    }
}

impl Validated for models::SetOnlineVcpusRequest {
    const NAME: &'static str = "SetOnlineVcpusRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_set_online_vcpus_request(value, &At::Root)
    }
}

impl Validated for models::SetOnlineVcpusResponse {
    const NAME: &'static str = "SetOnlineVcpusResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_set_online_vcpus_response(value, &At::Root)
    }
}

impl Validated for models::StartApplicationRequest {
    const NAME: &'static str = "StartApplicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_start_application_request(value, &At::Root)
    }
}

impl Validated for models::StreamOffset {
    const NAME: &'static str = "StreamOffset";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_stream_offset(value, &At::Root)
    }
}

impl Validated for models::StreamReplay {
    const NAME: &'static str = "StreamReplay";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_stream_replay(value, &At::Root)
    }
}

impl Validated for models::SupervisedCommand {
    const NAME: &'static str = "SupervisedCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_supervised_command(value, &At::Root)
    }
}

impl Validated for models::SupervisedEnd {
    const NAME: &'static str = "SupervisedEnd";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_supervised_end(value, &At::Root)
    }
}

impl Validated for models::Supervision {
    const NAME: &'static str = "Supervision";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_supervision(value, &At::Root)
    }
}

impl Validated for models::TcpLivenessProbe {
    const NAME: &'static str = "TcpLivenessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tcp_liveness_probe(value, &At::Root)
    }
}

impl Validated for models::ThawGuestRequest {
    const NAME: &'static str = "ThawGuestRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_thaw_guest_request(value, &At::Root)
    }
}

impl Validated for models::ThawGuestResponse {
    const NAME: &'static str = "ThawGuestResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_thaw_guest_response(value, &At::Root)
    }
}

impl Validated for models::ToolkitGuestMount {
    const NAME: &'static str = "ToolkitGuestMount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_guest_mount(value, &At::Root)
    }
}

impl Validated for models::ToolkitGuestMountMode {
    const NAME: &'static str = "ToolkitGuestMountMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_guest_mount_mode(value, &At::Root)
    }
}

impl Validated for models::TransferCommit {
    const NAME: &'static str = "TransferCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_transfer_commit(value, &At::Root)
    }
}

impl Validated for models::TransferDigest {
    const NAME: &'static str = "TransferDigest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_transfer_digest(value, &At::Root)
    }
}

impl Validated for models::TransferDirection {
    const NAME: &'static str = "TransferDirection";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_transfer_direction(value, &At::Root)
    }
}

impl Validated for models::TransferResult {
    const NAME: &'static str = "TransferResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_transfer_result(value, &At::Root)
    }
}

impl Validated for models::UnmountBlockRequest {
    const NAME: &'static str = "UnmountBlockRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_unmount_block_request(value, &At::Root)
    }
}

impl Validated for models::UnmountBlockResponse {
    const NAME: &'static str = "UnmountBlockResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_unmount_block_response(value, &At::Root)
    }
}

impl Validated for models::UnmountFilesystemsRequest {
    const NAME: &'static str = "UnmountFilesystemsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_unmount_filesystems_request(value, &At::Root)
    }
}

impl Validated for models::UnmountFilesystemsResponse {
    const NAME: &'static str = "UnmountFilesystemsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_unmount_filesystems_response(value, &At::Root)
    }
}

impl Validated for models::UnmountNfsRequest {
    const NAME: &'static str = "UnmountNfsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_unmount_nfs_request(value, &At::Root)
    }
}

impl Validated for models::UnmountNfsResponse {
    const NAME: &'static str = "UnmountNfsResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_unmount_nfs_response(value, &At::Root)
    }
}

impl Validated for models::UploadOpened {
    const NAME: &'static str = "UploadOpened";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_upload_opened(value, &At::Root)
    }
}

impl Validated for models::UploadTransfer {
    const NAME: &'static str = "UploadTransfer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_upload_transfer(value, &At::Root)
    }
}

impl Validated for models::VirtioFsMount {
    const NAME: &'static str = "VirtioFsMount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_virtio_fs_mount(value, &At::Root)
    }
}

impl Validated for models::WaitFilesystemDevicesRequest {
    const NAME: &'static str = "WaitFilesystemDevicesRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_wait_filesystem_devices_request(value, &At::Root)
    }
}

impl Validated for models::WaitFilesystemDevicesResponse {
    const NAME: &'static str = "WaitFilesystemDevicesResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_wait_filesystem_devices_response(value, &At::Root)
    }
}

impl Validated for models::WatchEventKind {
    const NAME: &'static str = "WatchEventKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_watch_event_kind(value, &At::Root)
    }
}

impl Validated for models::WorkspaceCommitResponse {
    const NAME: &'static str = "WorkspaceCommitResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_workspace_commit_response(value, &At::Root)
    }
}

impl Validated for models::WorkspaceCreateRequest {
    const NAME: &'static str = "WorkspaceCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_workspace_create_request(value, &At::Root)
    }
}

impl Validated for models::WorkspaceCreateResponse {
    const NAME: &'static str = "WorkspaceCreateResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_workspace_create_response(value, &At::Root)
    }
}

impl Validated for models::WorkspaceDeleteResponse {
    const NAME: &'static str = "WorkspaceDeleteResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_workspace_delete_response(value, &At::Root)
    }
}

impl Validated for models::WorkspaceDiffResponse {
    const NAME: &'static str = "WorkspaceDiffResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_workspace_diff_response(value, &At::Root)
    }
}

impl Validated for models::WorkspaceRequest {
    const NAME: &'static str = "WorkspaceRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_workspace_request(value, &At::Root)
    }
}

impl Validated for models::WriteBackBlockRequest {
    const NAME: &'static str = "WriteBackBlockRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_write_back_block_request(value, &At::Root)
    }
}

impl Validated for models::WriteBackBlockResponse {
    const NAME: &'static str = "WriteBackBlockResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_write_back_block_response(value, &At::Root)
    }
}

type R = Result<(), Violation>;

#[derive(Clone, Copy)]
enum At<'a> {
    Root,
    Key(&'a At<'a>, &'a str),
    Index(&'a At<'a>, usize),
}

impl At<'_> {
    fn render(&self, out: &mut String) {
        match self {
            At::Root => out.push('$'),
            At::Key(parent, key) => {
                parent.render(out);
                out.push('.');
                out.push_str(key);
            }
            At::Index(parent, i) => {
                parent.render(out);
                out.push_str(&format!("[{i}]"));
            }
        }
    }

    #[cold]
    fn fail(&self, rule: &'static str) -> R {
        let mut at = String::new();
        self.render(&mut at);
        Err(Violation { at, rule })
    }
}

static RE_0: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$").ok());
static RE_1: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").ok());
static RE_2: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/[\x21-\x7e]*$").ok());
static RE_3: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,32}$").ok());
static RE_4: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/dev/vd[a-z]{1,2}$").ok());
static RE_5: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,64}$").ok());
static RE_6: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$").ok());
static RE_7: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").ok());
static RE_8: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^art1-[a-z0-9-]{1,120}$").ok());
static RE_9: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,36}$").ok());

#[inline]
fn refuse(bad: bool, at: &At<'_>, rule: &'static str) -> R {
    if bad { at.fail(rule) } else { Ok(()) }
}

fn is_integer(v: &Value) -> bool {
    v.is_i64() || v.is_u64()
}

fn missing(v: &Value, field: &str) -> bool {
    v.as_object().is_some_and(|o| !o.contains_key(field))
}

fn fields_above(v: &Value, n: usize) -> bool {
    v.as_object().is_some_and(|o| o.len() > n)
}

fn items_above(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() > n)
}

fn items_below(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() < n)
}

fn unique(v: &Value) -> bool {
    let Some(items) = v.as_array() else {
        return true;
    };
    if items.iter().all(Value::is_string) {
        let mut seen = std::collections::HashSet::with_capacity(items.len());
        return items.iter().all(|i| seen.insert(i.as_str()));
    }
    items
        .iter()
        .enumerate()
        .all(|(n, a)| items[..n].iter().all(|b| a != b))
}

fn chars_above(v: &Value, n: usize) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() > n && s.chars().count() > n)
}

fn chars_below(v: &Value, n: usize) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() < n || s.chars().count() < n)
}

fn fits(re: &LazyLock<Option<Regex>>, v: &Value) -> bool {
    match v.as_str() {
        Some(s) => re.as_ref().is_some_and(|r| r.is_match(s)),
        None => true,
    }
}

fn compare(v: &Value, bound: i128) -> Option<std::cmp::Ordering> {
    let n = v.as_number()?;
    if let Some(i) = n.as_i64() {
        return Some(i128::from(i).cmp(&bound));
    }
    if let Some(u) = n.as_u64() {
        return Some(i128::from(u).cmp(&bound));
    }
    n.as_f64().and_then(|f| f.partial_cmp(&(bound as f64)))
}

fn below(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Less)
}

fn above(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Greater)
}

fn check_agent_error(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "retryable"), at, "missing field retryable")?;
    for (k1, x2) in v.as_object().into_iter().flatten() {
        let at3 = &At::Key(at, k1);
        match k1.as_str() {
            "code" => {
                check_agent_error_code(x2, at3)?;
            }
            "message" => {
                refuse(!(x2.is_string()), at3, "not string")?;
            }
            "retryable" => {
                refuse(!(x2.is_boolean()), at3, "not boolean")?;
            }
            _ => {
                return at3.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_error_code(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "invalid_request"
                    | "not_found"
                    | "conflict"
                    | "permission_denied"
                    | "resource_exhausted"
                    | "unsupported"
                    | "indeterminate"
                    | "internal"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_agent_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k4, x5) in v.as_object().into_iter().flatten() {
        let at6 = &At::Key(at, k4);
        match k4.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x5.as_str(), Some("probe"))),
                    at6,
                    "not \"probe\"",
                )?;
            }
            _ => {
                return at6.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k7, x8) in v.as_object().into_iter().flatten() {
        let at9 = &At::Key(at, k7);
        match k7.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x8.as_str(), Some("service_bootstrap"))),
                    at9,
                    "not \"service_bootstrap\"",
                )?;
            }
            "payload" => {
                check_service_bootstrap(x8, at9)?;
            }
            _ => {
                return at9.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k10, x11) in v.as_object().into_iter().flatten() {
        let at12 = &At::Key(at, k10);
        match k10.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x11.as_str(), Some("service_resume"))),
                    at12,
                    "not \"service_resume\"",
                )?;
            }
            "payload" => {
                check_service_resume(x11, at12)?;
            }
            _ => {
                return at12.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k13, x14) in v.as_object().into_iter().flatten() {
        let at15 = &At::Key(at, k13);
        match k13.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x14.as_str(), Some("get_metrics"))),
                    at15,
                    "not \"get_metrics\"",
                )?;
            }
            _ => {
                return at15.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k16, x17) in v.as_object().into_iter().flatten() {
        let at18 = &At::Key(at, k16);
        match k16.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x17.as_str(), Some("get_diagnostics"))),
                    at18,
                    "not \"get_diagnostics\"",
                )?;
            }
            "payload" => {
                check_get_diagnostics_request(x17, at18)?;
            }
            _ => {
                return at18.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m6(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k19, x20) in v.as_object().into_iter().flatten() {
        let at21 = &At::Key(at, k19);
        match k19.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x20.as_str(), Some("get_sentry_dumps"))),
                    at21,
                    "not \"get_sentry_dumps\"",
                )?;
            }
            "payload" => {
                check_get_sentry_dumps_request(x20, at21)?;
            }
            _ => {
                return at21.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m7(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k22, x23) in v.as_object().into_iter().flatten() {
        let at24 = &At::Key(at, k22);
        match k22.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x23.as_str(), Some("set_memory_guard"))),
                    at24,
                    "not \"set_memory_guard\"",
                )?;
            }
            "payload" => {
                check_set_memory_guard_request(x23, at24)?;
            }
            _ => {
                return at24.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m8(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k25, x26) in v.as_object().into_iter().flatten() {
        let at27 = &At::Key(at, k25);
        match k25.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x26.as_str(), Some("mount_filesystems"))),
                    at27,
                    "not \"mount_filesystems\"",
                )?;
            }
            "payload" => {
                check_mount_filesystems_request(x26, at27)?;
            }
            _ => {
                return at27.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m9(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k28, x29) in v.as_object().into_iter().flatten() {
        let at30 = &At::Key(at, k28);
        match k28.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x29.as_str(), Some("unmount_filesystems"))),
                    at30,
                    "not \"unmount_filesystems\"",
                )?;
            }
            "payload" => {
                check_unmount_filesystems_request(x29, at30)?;
            }
            _ => {
                return at30.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m10(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k31, x32) in v.as_object().into_iter().flatten() {
        let at33 = &At::Key(at, k31);
        match k31.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x32.as_str(), Some("mount_block"))),
                    at33,
                    "not \"mount_block\"",
                )?;
            }
            "payload" => {
                check_mount_block_request(x32, at33)?;
            }
            _ => {
                return at33.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m11(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k34, x35) in v.as_object().into_iter().flatten() {
        let at36 = &At::Key(at, k34);
        match k34.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x35.as_str(), Some("unmount_block"))),
                    at36,
                    "not \"unmount_block\"",
                )?;
            }
            "payload" => {
                check_unmount_block_request(x35, at36)?;
            }
            _ => {
                return at36.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m12(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k37, x38) in v.as_object().into_iter().flatten() {
        let at39 = &At::Key(at, k37);
        match k37.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x38.as_str(), Some("write_back_block"))),
                    at39,
                    "not \"write_back_block\"",
                )?;
            }
            "payload" => {
                check_write_back_block_request(x38, at39)?;
            }
            _ => {
                return at39.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m13(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k40, x41) in v.as_object().into_iter().flatten() {
        let at42 = &At::Key(at, k40);
        match k40.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x41.as_str(), Some("mount_nfs"))),
                    at42,
                    "not \"mount_nfs\"",
                )?;
            }
            "payload" => {
                check_mount_nfs_request(x41, at42)?;
            }
            _ => {
                return at42.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m14(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k43, x44) in v.as_object().into_iter().flatten() {
        let at45 = &At::Key(at, k43);
        match k43.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x44.as_str(), Some("unmount_nfs"))),
                    at45,
                    "not \"unmount_nfs\"",
                )?;
            }
            "payload" => {
                check_unmount_nfs_request(x44, at45)?;
            }
            _ => {
                return at45.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m15(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k46, x47) in v.as_object().into_iter().flatten() {
        let at48 = &At::Key(at, k46);
        match k46.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x47.as_str(), Some("place_nfs_placeholders"))),
                    at48,
                    "not \"place_nfs_placeholders\"",
                )?;
            }
            "payload" => {
                check_place_nfs_placeholders_request(x47, at48)?;
            }
            _ => {
                return at48.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m16(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k49, x50) in v.as_object().into_iter().flatten() {
        let at51 = &At::Key(at, k49);
        match k49.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x50.as_str(), Some("mount_toolkits"))),
                    at51,
                    "not \"mount_toolkits\"",
                )?;
            }
            "payload" => {
                check_mount_toolkits_request(x50, at51)?;
            }
            _ => {
                return at51.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m17(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k52, x53) in v.as_object().into_iter().flatten() {
        let at54 = &At::Key(at, k52);
        match k52.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x53.as_str(), Some("mount_export"))),
                    at54,
                    "not \"mount_export\"",
                )?;
            }
            "payload" => {
                check_mount_export_request(x53, at54)?;
            }
            _ => {
                return at54.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m18(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k55, x56) in v.as_object().into_iter().flatten() {
        let at57 = &At::Key(at, k55);
        match k55.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x56.as_str(), Some("wait_filesystem_devices"))),
                    at57,
                    "not \"wait_filesystem_devices\"",
                )?;
            }
            "payload" => {
                check_wait_filesystem_devices_request(x56, at57)?;
            }
            _ => {
                return at57.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m19(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k58, x59) in v.as_object().into_iter().flatten() {
        let at60 = &At::Key(at, k58);
        match k58.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x59.as_str(), Some("reclaim_guest"))),
                    at60,
                    "not \"reclaim_guest\"",
                )?;
            }
            "payload" => {
                check_reclaim_guest_request(x59, at60)?;
            }
            _ => {
                return at60.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m20(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k61, x62) in v.as_object().into_iter().flatten() {
        let at63 = &At::Key(at, k61);
        match k61.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x62.as_str(), Some("quiesce_guest"))),
                    at63,
                    "not \"quiesce_guest\"",
                )?;
            }
            "payload" => {
                check_quiesce_guest_request(x62, at63)?;
            }
            _ => {
                return at63.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m21(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k64, x65) in v.as_object().into_iter().flatten() {
        let at66 = &At::Key(at, k64);
        match k64.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x65.as_str(), Some("thaw_guest"))),
                    at66,
                    "not \"thaw_guest\"",
                )?;
            }
            "payload" => {
                check_thaw_guest_request(x65, at66)?;
            }
            _ => {
                return at66.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m22(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k67, x68) in v.as_object().into_iter().flatten() {
        let at69 = &At::Key(at, k67);
        match k67.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x68.as_str(), Some("hold_workload"))),
                    at69,
                    "not \"hold_workload\"",
                )?;
            }
            "payload" => {
                check_hold_workload_request(x68, at69)?;
            }
            _ => {
                return at69.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m23(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k70, x71) in v.as_object().into_iter().flatten() {
        let at72 = &At::Key(at, k70);
        match k70.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x71.as_str(), Some("release_workload"))),
                    at72,
                    "not \"release_workload\"",
                )?;
            }
            "payload" => {
                check_release_workload_request(x71, at72)?;
            }
            _ => {
                return at72.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m24(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k73, x74) in v.as_object().into_iter().flatten() {
        let at75 = &At::Key(at, k73);
        match k73.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x74.as_str(), Some("set_online_vcpus"))),
                    at75,
                    "not \"set_online_vcpus\"",
                )?;
            }
            "payload" => {
                check_set_online_vcpus_request(x74, at75)?;
            }
            _ => {
                return at75.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m25(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k76, x77) in v.as_object().into_iter().flatten() {
        let at78 = &At::Key(at, k76);
        match k76.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x77.as_str(), Some("set_online_memory"))),
                    at78,
                    "not \"set_online_memory\"",
                )?;
            }
            "payload" => {
                check_set_online_memory_request(x77, at78)?;
            }
            _ => {
                return at78.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m26(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k79, x80) in v.as_object().into_iter().flatten() {
        let at81 = &At::Key(at, k79);
        match k79.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x80.as_str(), Some("set_environment"))),
                    at81,
                    "not \"set_environment\"",
                )?;
            }
            "payload" => {
                check_set_environment_request(x80, at81)?;
            }
            _ => {
                return at81.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m27(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k82, x83) in v.as_object().into_iter().flatten() {
        let at84 = &At::Key(at, k82);
        match k82.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x83.as_str(), Some("set_hooks"))),
                    at84,
                    "not \"set_hooks\"",
                )?;
            }
            "payload" => {
                check_set_hooks_request(x83, at84)?;
            }
            _ => {
                return at84.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m28(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k85, x86) in v.as_object().into_iter().flatten() {
        let at87 = &At::Key(at, k85);
        match k85.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x86.as_str(), Some("run_hook"))),
                    at87,
                    "not \"run_hook\"",
                )?;
            }
            "payload" => {
                check_run_hook_request(x86, at87)?;
            }
            _ => {
                return at87.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m29(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k88, x89) in v.as_object().into_iter().flatten() {
        let at90 = &At::Key(at, k88);
        match k88.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x89.as_str(), Some("start_application"))),
                    at90,
                    "not \"start_application\"",
                )?;
            }
            "payload" => {
                check_start_application_request(x89, at90)?;
            }
            _ => {
                return at90.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m30(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k91, x92) in v.as_object().into_iter().flatten() {
        let at93 = &At::Key(at, k91);
        match k91.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x92.as_str(), Some("get_application"))),
                    at93,
                    "not \"get_application\"",
                )?;
            }
            _ => {
                return at93.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m31(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k94, x95) in v.as_object().into_iter().flatten() {
        let at96 = &At::Key(at, k94);
        match k94.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x95.as_str(), Some("restart_application"))),
                    at96,
                    "not \"restart_application\"",
                )?;
            }
            "payload" => {
                check_restart_application_request(x95, at96)?;
            }
            _ => {
                return at96.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m32(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k97, x98) in v.as_object().into_iter().flatten() {
        let at99 = &At::Key(at, k97);
        match k97.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x98.as_str(), Some("serve_metadata"))),
                    at99,
                    "not \"serve_metadata\"",
                )?;
            }
            "payload" => {
                check_serve_metadata_payload(x98, at99)?;
            }
            _ => {
                return at99.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m33(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k100, x101) in v.as_object().into_iter().flatten() {
        let at102 = &At::Key(at, k100);
        match k100.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x101.as_str(), Some("execute"))),
                    at102,
                    "not \"execute\"",
                )?;
            }
            "payload" => {
                check_exec_request(x101, at102)?;
            }
            _ => {
                return at102.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m34(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k103, x104) in v.as_object().into_iter().flatten() {
        let at105 = &At::Key(at, k103);
        match k103.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x104.as_str(), Some("create_session"))),
                    at105,
                    "not \"create_session\"",
                )?;
            }
            "payload" => {
                check_create_session_request(x104, at105)?;
            }
            _ => {
                return at105.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m35(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k106, x107) in v.as_object().into_iter().flatten() {
        let at108 = &At::Key(at, k106);
        match k106.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x107.as_str(), Some("resize_pty"))),
                    at108,
                    "not \"resize_pty\"",
                )?;
            }
            "payload" => {
                check_resize_pty_payload(x107, at108)?;
            }
            _ => {
                return at108.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m36(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k109, x110) in v.as_object().into_iter().flatten() {
        let at111 = &At::Key(at, k109);
        match k109.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x110.as_str(), Some("close_session"))),
                    at111,
                    "not \"close_session\"",
                )?;
            }
            "payload" => {
                check_close_session_payload(x110, at111)?;
            }
            _ => {
                return at111.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m37(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k112, x113) in v.as_object().into_iter().flatten() {
        let at114 = &At::Key(at, k112);
        match k112.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x113.as_str(), Some("attach"))),
                    at114,
                    "not \"attach\"",
                )?;
            }
            "payload" => {
                check_attach_request(x113, at114)?;
            }
            _ => {
                return at114.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m38(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k115, x116) in v.as_object().into_iter().flatten() {
        let at117 = &At::Key(at, k115);
        match k115.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x116.as_str(), Some("open_transfer"))),
                    at117,
                    "not \"open_transfer\"",
                )?;
            }
            "payload" => {
                check_open_transfer_request(x116, at117)?;
            }
            _ => {
                return at117.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m39(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k118, x119) in v.as_object().into_iter().flatten() {
        let at120 = &At::Key(at, k118);
        match k118.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x119.as_str(), Some("stat_file"))),
                    at120,
                    "not \"stat_file\"",
                )?;
            }
            "payload" => {
                check_file_stat_request(x119, at120)?;
            }
            _ => {
                return at120.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m40(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k121, x122) in v.as_object().into_iter().flatten() {
        let at123 = &At::Key(at, k121);
        match k121.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x122.as_str(), Some("watch_files"))),
                    at123,
                    "not \"watch_files\"",
                )?;
            }
            "payload" => {
                check_file_watch_request(x122, at123)?;
            }
            _ => {
                return at123.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m41(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k124, x125) in v.as_object().into_iter().flatten() {
        let at126 = &At::Key(at, k124);
        match k124.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x125.as_str(), Some("create_workspace"))),
                    at126,
                    "not \"create_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_create_request(x125, at126)?;
            }
            _ => {
                return at126.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m42(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k127, x128) in v.as_object().into_iter().flatten() {
        let at129 = &At::Key(at, k127);
        match k127.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x128.as_str(), Some("diff_workspace"))),
                    at129,
                    "not \"diff_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_request(x128, at129)?;
            }
            _ => {
                return at129.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m43(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k130, x131) in v.as_object().into_iter().flatten() {
        let at132 = &At::Key(at, k130);
        match k130.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x131.as_str(), Some("commit_workspace"))),
                    at132,
                    "not \"commit_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_request(x131, at132)?;
            }
            _ => {
                return at132.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request_m44(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k133, x134) in v.as_object().into_iter().flatten() {
        let at135 = &At::Key(at, k133);
        match k133.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x134.as_str(), Some("delete_workspace"))),
                    at135,
                    "not \"delete_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_request(x134, at135)?;
            }
            _ => {
                return at135.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_request(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_agent_request_m1(v, at).is_ok())
        + usize::from(check_agent_request_m2(v, at).is_ok())
        + usize::from(check_agent_request_m3(v, at).is_ok())
        + usize::from(check_agent_request_m4(v, at).is_ok())
        + usize::from(check_agent_request_m5(v, at).is_ok())
        + usize::from(check_agent_request_m6(v, at).is_ok())
        + usize::from(check_agent_request_m7(v, at).is_ok())
        + usize::from(check_agent_request_m8(v, at).is_ok())
        + usize::from(check_agent_request_m9(v, at).is_ok())
        + usize::from(check_agent_request_m10(v, at).is_ok())
        + usize::from(check_agent_request_m11(v, at).is_ok())
        + usize::from(check_agent_request_m12(v, at).is_ok())
        + usize::from(check_agent_request_m13(v, at).is_ok())
        + usize::from(check_agent_request_m14(v, at).is_ok())
        + usize::from(check_agent_request_m15(v, at).is_ok())
        + usize::from(check_agent_request_m16(v, at).is_ok())
        + usize::from(check_agent_request_m17(v, at).is_ok())
        + usize::from(check_agent_request_m18(v, at).is_ok())
        + usize::from(check_agent_request_m19(v, at).is_ok())
        + usize::from(check_agent_request_m20(v, at).is_ok())
        + usize::from(check_agent_request_m21(v, at).is_ok())
        + usize::from(check_agent_request_m22(v, at).is_ok())
        + usize::from(check_agent_request_m23(v, at).is_ok())
        + usize::from(check_agent_request_m24(v, at).is_ok())
        + usize::from(check_agent_request_m25(v, at).is_ok())
        + usize::from(check_agent_request_m26(v, at).is_ok())
        + usize::from(check_agent_request_m27(v, at).is_ok())
        + usize::from(check_agent_request_m28(v, at).is_ok())
        + usize::from(check_agent_request_m29(v, at).is_ok())
        + usize::from(check_agent_request_m30(v, at).is_ok())
        + usize::from(check_agent_request_m31(v, at).is_ok())
        + usize::from(check_agent_request_m32(v, at).is_ok())
        + usize::from(check_agent_request_m33(v, at).is_ok())
        + usize::from(check_agent_request_m34(v, at).is_ok())
        + usize::from(check_agent_request_m35(v, at).is_ok())
        + usize::from(check_agent_request_m36(v, at).is_ok())
        + usize::from(check_agent_request_m37(v, at).is_ok())
        + usize::from(check_agent_request_m38(v, at).is_ok())
        + usize::from(check_agent_request_m39(v, at).is_ok())
        + usize::from(check_agent_request_m40(v, at).is_ok())
        + usize::from(check_agent_request_m41(v, at).is_ok())
        + usize::from(check_agent_request_m42(v, at).is_ok())
        + usize::from(check_agent_request_m43(v, at).is_ok())
        + usize::from(check_agent_request_m44(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_agent_response_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k136, x137) in v.as_object().into_iter().flatten() {
        let at138 = &At::Key(at, k136);
        match k136.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x137.as_str(), Some("alive"))),
                    at138,
                    "not \"alive\"",
                )?;
            }
            _ => {
                return at138.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k139, x140) in v.as_object().into_iter().flatten() {
        let at141 = &At::Key(at, k139);
        match k139.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x140.as_str(), Some("service_bootstrapped"))),
                    at141,
                    "not \"service_bootstrapped\"",
                )?;
            }
            "payload" => {
                check_service_bootstrapped(x140, at141)?;
            }
            _ => {
                return at141.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k142, x143) in v.as_object().into_iter().flatten() {
        let at144 = &At::Key(at, k142);
        match k142.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x143.as_str(), Some("service_resumed"))),
                    at144,
                    "not \"service_resumed\"",
                )?;
            }
            "payload" => {
                check_service_resumed(x143, at144)?;
            }
            _ => {
                return at144.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k145, x146) in v.as_object().into_iter().flatten() {
        let at147 = &At::Key(at, k145);
        match k145.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x146.as_str(), Some("metrics"))),
                    at147,
                    "not \"metrics\"",
                )?;
            }
            "payload" => {
                check_metrics_response(x146, at147)?;
            }
            _ => {
                return at147.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k148, x149) in v.as_object().into_iter().flatten() {
        let at150 = &At::Key(at, k148);
        match k148.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x149.as_str(), Some("diagnostics"))),
                    at150,
                    "not \"diagnostics\"",
                )?;
            }
            "payload" => {
                check_get_diagnostics_response(x149, at150)?;
            }
            _ => {
                return at150.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m6(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k151, x152) in v.as_object().into_iter().flatten() {
        let at153 = &At::Key(at, k151);
        match k151.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x152.as_str(), Some("sentry_dumps"))),
                    at153,
                    "not \"sentry_dumps\"",
                )?;
            }
            "payload" => {
                check_get_sentry_dumps_response(x152, at153)?;
            }
            _ => {
                return at153.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m7(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k154, x155) in v.as_object().into_iter().flatten() {
        let at156 = &At::Key(at, k154);
        match k154.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x155.as_str(), Some("memory_guard_set"))),
                    at156,
                    "not \"memory_guard_set\"",
                )?;
            }
            _ => {
                return at156.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m8(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k157, x158) in v.as_object().into_iter().flatten() {
        let at159 = &At::Key(at, k157);
        match k157.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x158.as_str(), Some("filesystems_mounted"))),
                    at159,
                    "not \"filesystems_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_filesystems_response(x158, at159)?;
            }
            _ => {
                return at159.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m9(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k160, x161) in v.as_object().into_iter().flatten() {
        let at162 = &At::Key(at, k160);
        match k160.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x161.as_str(), Some("filesystems_unmounted"))),
                    at162,
                    "not \"filesystems_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_filesystems_response(x161, at162)?;
            }
            _ => {
                return at162.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m10(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k163, x164) in v.as_object().into_iter().flatten() {
        let at165 = &At::Key(at, k163);
        match k163.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x164.as_str(), Some("block_mounted"))),
                    at165,
                    "not \"block_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_block_response(x164, at165)?;
            }
            _ => {
                return at165.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m11(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k166, x167) in v.as_object().into_iter().flatten() {
        let at168 = &At::Key(at, k166);
        match k166.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x167.as_str(), Some("block_unmounted"))),
                    at168,
                    "not \"block_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_block_response(x167, at168)?;
            }
            _ => {
                return at168.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m12(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k169, x170) in v.as_object().into_iter().flatten() {
        let at171 = &At::Key(at, k169);
        match k169.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x170.as_str(), Some("block_written_back"))),
                    at171,
                    "not \"block_written_back\"",
                )?;
            }
            "payload" => {
                check_write_back_block_response(x170, at171)?;
            }
            _ => {
                return at171.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m13(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k172, x173) in v.as_object().into_iter().flatten() {
        let at174 = &At::Key(at, k172);
        match k172.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x173.as_str(), Some("nfs_mounted"))),
                    at174,
                    "not \"nfs_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_nfs_response(x173, at174)?;
            }
            _ => {
                return at174.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m14(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k175, x176) in v.as_object().into_iter().flatten() {
        let at177 = &At::Key(at, k175);
        match k175.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x176.as_str(), Some("nfs_unmounted"))),
                    at177,
                    "not \"nfs_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_nfs_response(x176, at177)?;
            }
            _ => {
                return at177.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m15(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k178, x179) in v.as_object().into_iter().flatten() {
        let at180 = &At::Key(at, k178);
        match k178.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x179.as_str(), Some("nfs_placeholders_placed"))),
                    at180,
                    "not \"nfs_placeholders_placed\"",
                )?;
            }
            "payload" => {
                check_place_nfs_placeholders_response(x179, at180)?;
            }
            _ => {
                return at180.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m16(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k181, x182) in v.as_object().into_iter().flatten() {
        let at183 = &At::Key(at, k181);
        match k181.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x182.as_str(), Some("toolkits_mounted"))),
                    at183,
                    "not \"toolkits_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_toolkits_response(x182, at183)?;
            }
            _ => {
                return at183.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m17(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k184, x185) in v.as_object().into_iter().flatten() {
        let at186 = &At::Key(at, k184);
        match k184.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x185.as_str(), Some("export_mounted"))),
                    at186,
                    "not \"export_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_export_response(x185, at186)?;
            }
            _ => {
                return at186.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m18(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x188.as_str(), Some("guest_reclaimed"))),
                    at189,
                    "not \"guest_reclaimed\"",
                )?;
            }
            "payload" => {
                check_reclaim_guest_response(x188, at189)?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m19(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x191.as_str(), Some("guest_quiesced"))),
                    at192,
                    "not \"guest_quiesced\"",
                )?;
            }
            "payload" => {
                check_quiesce_guest_response(x191, at192)?;
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m20(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x194.as_str(), Some("guest_thawed"))),
                    at195,
                    "not \"guest_thawed\"",
                )?;
            }
            "payload" => {
                check_thaw_guest_response(x194, at195)?;
            }
            _ => {
                return at195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m21(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k196, x197) in v.as_object().into_iter().flatten() {
        let at198 = &At::Key(at, k196);
        match k196.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x197.as_str(), Some("workload_held"))),
                    at198,
                    "not \"workload_held\"",
                )?;
            }
            "payload" => {
                check_hold_workload_response(x197, at198)?;
            }
            _ => {
                return at198.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m22(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k199, x200) in v.as_object().into_iter().flatten() {
        let at201 = &At::Key(at, k199);
        match k199.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x200.as_str(), Some("workload_released"))),
                    at201,
                    "not \"workload_released\"",
                )?;
            }
            "payload" => {
                check_release_workload_response(x200, at201)?;
            }
            _ => {
                return at201.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m23(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k202, x203) in v.as_object().into_iter().flatten() {
        let at204 = &At::Key(at, k202);
        match k202.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x203.as_str(), Some("online_vcpus_set"))),
                    at204,
                    "not \"online_vcpus_set\"",
                )?;
            }
            "payload" => {
                check_set_online_vcpus_response(x203, at204)?;
            }
            _ => {
                return at204.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m24(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k205, x206) in v.as_object().into_iter().flatten() {
        let at207 = &At::Key(at, k205);
        match k205.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x206.as_str(), Some("online_memory_set"))),
                    at207,
                    "not \"online_memory_set\"",
                )?;
            }
            "payload" => {
                check_set_online_memory_response(x206, at207)?;
            }
            _ => {
                return at207.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m25(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k208, x209) in v.as_object().into_iter().flatten() {
        let at210 = &At::Key(at, k208);
        match k208.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x209.as_str(), Some("filesystem_devices_ready"))),
                    at210,
                    "not \"filesystem_devices_ready\"",
                )?;
            }
            "payload" => {
                check_wait_filesystem_devices_response(x209, at210)?;
            }
            _ => {
                return at210.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m26(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k211, x212) in v.as_object().into_iter().flatten() {
        let at213 = &At::Key(at, k211);
        match k211.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x212.as_str(), Some("environment_set"))),
                    at213,
                    "not \"environment_set\"",
                )?;
            }
            "payload" => {
                check_environment_snapshot(x212, at213)?;
            }
            _ => {
                return at213.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m27(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k214, x215) in v.as_object().into_iter().flatten() {
        let at216 = &At::Key(at, k214);
        match k214.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x215.as_str(), Some("hooks_set"))),
                    at216,
                    "not \"hooks_set\"",
                )?;
            }
            _ => {
                return at216.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m28(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x218.as_str(), Some("metadata_served"))),
                    at219,
                    "not \"metadata_served\"",
                )?;
            }
            _ => {
                return at219.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m29(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k220, x221) in v.as_object().into_iter().flatten() {
        let at222 = &At::Key(at, k220);
        match k220.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x221.as_str(), Some("hook_ran"))),
                    at222,
                    "not \"hook_ran\"",
                )?;
            }
            "payload" => {
                check_run_hook_response(x221, at222)?;
            }
            _ => {
                return at222.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m30(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x224.as_str(), Some("application"))),
                    at225,
                    "not \"application\"",
                )?;
            }
            "payload" => {
                check_application_status(x224, at225)?;
            }
            _ => {
                return at225.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m31(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x227.as_str(), Some("exec_accepted"))),
                    at228,
                    "not \"exec_accepted\"",
                )?;
            }
            "payload" => {
                check_exec_accepted(x227, at228)?;
            }
            _ => {
                return at228.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m32(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x230.as_str(), Some("session_created"))),
                    at231,
                    "not \"session_created\"",
                )?;
            }
            "payload" => {
                check_create_session_response(x230, at231)?;
            }
            _ => {
                return at231.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m33(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x233.as_str(), Some("session_input_accepted"))),
                    at234,
                    "not \"session_input_accepted\"",
                )?;
            }
            _ => {
                return at234.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m34(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x236.as_str(), Some("pty_resized"))),
                    at237,
                    "not \"pty_resized\"",
                )?;
            }
            _ => {
                return at237.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m35(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x239.as_str(), Some("session_closed"))),
                    at240,
                    "not \"session_closed\"",
                )?;
            }
            "payload" => {
                check_close_session_response(x239, at240)?;
            }
            _ => {
                return at240.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m36(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x242.as_str(), Some("attached"))),
                    at243,
                    "not \"attached\"",
                )?;
            }
            "payload" => {
                check_attach_response(x242, at243)?;
            }
            _ => {
                return at243.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m37(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x245.as_str(), Some("upload_opened"))),
                    at246,
                    "not \"upload_opened\"",
                )?;
            }
            "payload" => {
                check_upload_opened(x245, at246)?;
            }
            _ => {
                return at246.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m38(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x248.as_str(), Some("download_opened"))),
                    at249,
                    "not \"download_opened\"",
                )?;
            }
            "payload" => {
                check_download_opened(x248, at249)?;
            }
            _ => {
                return at249.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m39(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k250, x251) in v.as_object().into_iter().flatten() {
        let at252 = &At::Key(at, k250);
        match k250.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x251.as_str(), Some("upload_completed"))),
                    at252,
                    "not \"upload_completed\"",
                )?;
            }
            "payload" => {
                check_transfer_result(x251, at252)?;
            }
            _ => {
                return at252.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m40(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x254.as_str(), Some("file_stat"))),
                    at255,
                    "not \"file_stat\"",
                )?;
            }
            "payload" => {
                check_file_stat_response(x254, at255)?;
            }
            _ => {
                return at255.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m41(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x257.as_str(), Some("file_watch_started"))),
                    at258,
                    "not \"file_watch_started\"",
                )?;
            }
            "payload" => {
                check_file_watch_response(x257, at258)?;
            }
            _ => {
                return at258.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m42(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x260.as_str(), Some("workspace_created"))),
                    at261,
                    "not \"workspace_created\"",
                )?;
            }
            "payload" => {
                check_workspace_create_response(x260, at261)?;
            }
            _ => {
                return at261.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m43(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x263.as_str(), Some("workspace_diff"))),
                    at264,
                    "not \"workspace_diff\"",
                )?;
            }
            "payload" => {
                check_workspace_diff_response(x263, at264)?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m44(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x266.as_str(), Some("workspace_committed"))),
                    at267,
                    "not \"workspace_committed\"",
                )?;
            }
            "payload" => {
                check_workspace_commit_response(x266, at267)?;
            }
            _ => {
                return at267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m45(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x269.as_str(), Some("workspace_deleted"))),
                    at270,
                    "not \"workspace_deleted\"",
                )?;
            }
            "payload" => {
                check_workspace_delete_response(x269, at270)?;
            }
            _ => {
                return at270.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_agent_response_m1(v, at).is_ok())
        + usize::from(check_agent_response_m2(v, at).is_ok())
        + usize::from(check_agent_response_m3(v, at).is_ok())
        + usize::from(check_agent_response_m4(v, at).is_ok())
        + usize::from(check_agent_response_m5(v, at).is_ok())
        + usize::from(check_agent_response_m6(v, at).is_ok())
        + usize::from(check_agent_response_m7(v, at).is_ok())
        + usize::from(check_agent_response_m8(v, at).is_ok())
        + usize::from(check_agent_response_m9(v, at).is_ok())
        + usize::from(check_agent_response_m10(v, at).is_ok())
        + usize::from(check_agent_response_m11(v, at).is_ok())
        + usize::from(check_agent_response_m12(v, at).is_ok())
        + usize::from(check_agent_response_m13(v, at).is_ok())
        + usize::from(check_agent_response_m14(v, at).is_ok())
        + usize::from(check_agent_response_m15(v, at).is_ok())
        + usize::from(check_agent_response_m16(v, at).is_ok())
        + usize::from(check_agent_response_m17(v, at).is_ok())
        + usize::from(check_agent_response_m18(v, at).is_ok())
        + usize::from(check_agent_response_m19(v, at).is_ok())
        + usize::from(check_agent_response_m20(v, at).is_ok())
        + usize::from(check_agent_response_m21(v, at).is_ok())
        + usize::from(check_agent_response_m22(v, at).is_ok())
        + usize::from(check_agent_response_m23(v, at).is_ok())
        + usize::from(check_agent_response_m24(v, at).is_ok())
        + usize::from(check_agent_response_m25(v, at).is_ok())
        + usize::from(check_agent_response_m26(v, at).is_ok())
        + usize::from(check_agent_response_m27(v, at).is_ok())
        + usize::from(check_agent_response_m28(v, at).is_ok())
        + usize::from(check_agent_response_m29(v, at).is_ok())
        + usize::from(check_agent_response_m30(v, at).is_ok())
        + usize::from(check_agent_response_m31(v, at).is_ok())
        + usize::from(check_agent_response_m32(v, at).is_ok())
        + usize::from(check_agent_response_m33(v, at).is_ok())
        + usize::from(check_agent_response_m34(v, at).is_ok())
        + usize::from(check_agent_response_m35(v, at).is_ok())
        + usize::from(check_agent_response_m36(v, at).is_ok())
        + usize::from(check_agent_response_m37(v, at).is_ok())
        + usize::from(check_agent_response_m38(v, at).is_ok())
        + usize::from(check_agent_response_m39(v, at).is_ok())
        + usize::from(check_agent_response_m40(v, at).is_ok())
        + usize::from(check_agent_response_m41(v, at).is_ok())
        + usize::from(check_agent_response_m42(v, at).is_ok())
        + usize::from(check_agent_response_m43(v, at).is_ok())
        + usize::from(check_agent_response_m44(v, at).is_ok())
        + usize::from(check_agent_response_m45(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_agent_wire(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_0, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
    )?;
    Ok(())
}

fn check_application_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("absent" | "running" | "stopping" | "starting" | "ready" | "failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_application_probe(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_exec_hook_action(v, at).is_ok())
        + usize::from(check_tcp_liveness_probe(v, at).is_ok())
        + usize::from(check_http_liveness_probe(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_application_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "probe" => {
                check_application_probe(x272, at273)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, 100), at273, "below 100")?;
                refuse(above(x272, 60000), at273, "above 60000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, 1000), at273, "below 1000")?;
                refuse(above(x272, 1800000), at273, "above 1800000")?;
            }
            _ => {
                return at273.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(
        missing(v, "environment_epoch"),
        at,
        "missing field environment_epoch",
    )?;
    refuse(
        missing(v, "environment_revision"),
        at,
        "missing field environment_revision",
    )?;
    for (k274, x275) in v.as_object().into_iter().flatten() {
        let at276 = &At::Key(at, k274);
        match k274.as_str() {
            "generation" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
                refuse(below(x275, 0), at276, "below 0")?;
            }
            "phase" => {
                check_application_phase(x275, at276)?;
            }
            "environment_epoch" => {
                refuse(!(x275.is_string()), at276, "not string")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
                refuse(below(x275, 0), at276, "below 0")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
                refuse(below(x275, 0), at276, "below 0")?;
            }
            "failure" => {
                refuse(!(x275.is_string()), at276, "not string")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
            }
            "last_output" => {
                refuse(!(x275.is_string()), at276, "not string")?;
                refuse(
                    chars_above(x275, 1024),
                    at276,
                    "longer than 1024 characters",
                )?;
            }
            "operation_id" => {
                refuse(!(x275.is_string()), at276, "not string")?;
            }
            _ => {
                return at276.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "argv" => {
                refuse(!(x278.is_array()), at279, "not array")?;
                refuse(items_below(x278, 1), at279, "fewer than 1 items")?;
                refuse(items_above(x278, 256), at279, "more than 256 items")?;
                for (i, x280) in x278.as_array().into_iter().flatten().enumerate() {
                    let at281 = &At::Index(at279, i);
                    refuse(!(x280.is_string()), at281, "not string")?;
                    refuse(chars_below(x280, 1), at281, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x280, 4096),
                        at281,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 100), at279, "below 100")?;
                refuse(above(x278, 60000), at279, "above 60000")?;
            }
            _ => {
                return at279.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_attach_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    for (k282, x283) in v.as_object().into_iter().flatten() {
        let at284 = &At::Key(at, k282);
        match k282.as_str() {
            "kind" => {
                check_process_kind(x283, at284)?;
            }
            "id" => {
                refuse(!(is_integer(x283)), at284, "not integer")?;
                refuse(below(x283, 1), at284, "below 1")?;
            }
            "output" => {
                refuse(!(x283.is_array()), at284, "not array")?;
                refuse(items_above(x283, 3), at284, "more than 3 items")?;
                for (i, x285) in x283.as_array().into_iter().flatten().enumerate() {
                    let at286 = &At::Index(at284, i);
                    check_stream_offset(x285, at286)?;
                }
            }
            "output_window" => {
                refuse(!(is_integer(x283)), at284, "not integer")?;
                refuse(below(x283, 1), at284, "below 1")?;
            }
            "exit_only" => {
                refuse(!(x283.is_boolean()), at284, "not boolean")?;
            }
            _ => {
                return at284.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_attach_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "output"), at, "missing field output")?;
    refuse(missing(v, "input_offset"), at, "missing field input_offset")?;
    for (k287, x288) in v.as_object().into_iter().flatten() {
        let at289 = &At::Key(at, k287);
        match k287.as_str() {
            "kind" => {
                check_process_kind(x288, at289)?;
            }
            "id" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 1), at289, "below 1")?;
            }
            "output" => {
                refuse(!(x288.is_array()), at289, "not array")?;
                refuse(items_above(x288, 3), at289, "more than 3 items")?;
                for (i, x290) in x288.as_array().into_iter().flatten().enumerate() {
                    let at291 = &At::Index(at289, i);
                    check_stream_replay(x290, at291)?;
                }
            }
            "input_offset" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, -1), at289, "below -1")?;
                refuse(above(x288, 4294967295), at289, "above 4294967295")?;
            }
            "input_credit" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            _ => {
                return at289.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_block_filesystem(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ext4" | "xfs"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_block_root(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k292, x293) in v.as_object().into_iter().flatten() {
        let at294 = &At::Key(at, k292);
        match k292.as_str() {
            "owner" => {
                refuse(!(x293.is_string()), at294, "not string")?;
                refuse(chars_below(x293, 1), at294, "shorter than 1 characters")?;
                refuse(chars_above(x293, 32), at294, "longer than 32 characters")?;
            }
            "mode" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 0), at294, "below 0")?;
                refuse(above(x293, 4095), at294, "above 4095")?;
            }
            _ => {
                return at294.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_boot_marks(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "agent_start_uptime_us"),
        at,
        "missing field agent_start_uptime_us",
    )?;
    refuse(
        missing(v, "ready_uptime_us"),
        at,
        "missing field ready_uptime_us",
    )?;
    for (k295, x296) in v.as_object().into_iter().flatten() {
        let at297 = &At::Key(at, k295);
        match k295.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            _ => {
                return at297.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_close_session_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    for (k298, x299) in v.as_object().into_iter().flatten() {
        let at300 = &At::Key(at, k298);
        match k298.as_str() {
            "session_id" => {
                refuse(!(is_integer(x299)), at300, "not integer")?;
                refuse(below(x299, 0), at300, "below 0")?;
            }
            _ => {
                return at300.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_close_session_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "closed"), at, "missing field closed")?;
    for (k301, x302) in v.as_object().into_iter().flatten() {
        let at303 = &At::Key(at, k301);
        match k301.as_str() {
            "closed" => {
                refuse(!(x302.is_boolean()), at303, "not boolean")?;
            }
            _ => {
                return at303.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_confinement(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_no_confinement(v, at).is_ok())
        + usize::from(check_hardened_confinement(v, at).is_ok())
        + usize::from(check_sandbox_confinement(v, at).is_ok())
        + usize::from(check_kernel_confinement(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_create_session_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k304, x305) in v.as_object().into_iter().flatten() {
        let at306 = &At::Key(at, k304);
        match k304.as_str() {
            "argv" => {
                refuse(!(x305.is_array()), at306, "not array")?;
                refuse(items_below(x305, 1), at306, "fewer than 1 items")?;
                for (i, x307) in x305.as_array().into_iter().flatten().enumerate() {
                    let at308 = &At::Index(at306, i);
                    refuse(!(x307.is_string()), at308, "not string")?;
                }
            }
            "columns" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 1), at306, "below 1")?;
                refuse(above(x305, 65535), at306, "above 65535")?;
            }
            "cwd" => {
                refuse(!(x305.is_string()), at306, "not string")?;
                refuse(chars_below(x305, 1), at306, "shorter than 1 characters")?;
            }
            "env" => {
                refuse(!(x305.is_object()), at306, "not object")?;
                for (k309, x310) in x305.as_object().into_iter().flatten() {
                    let at311 = &At::Key(at306, k309);
                    refuse(!(x310.is_string()), at311, "not string")?;
                }
            }
            "kind" => {
                check_session_kind(x305, at306)?;
            }
            "rows" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 1), at306, "below 1")?;
                refuse(above(x305, 65535), at306, "above 65535")?;
            }
            "run_as" => {
                check_run_as(x305, at306)?;
            }
            "confinement" => {
                check_confinement(x305, at306)?;
            }
            "output_window" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 1), at306, "below 1")?;
            }
            _ => {
                return at306.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_create_session_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k312, x313) in v.as_object().into_iter().flatten() {
        let at314 = &At::Key(at, k312);
        match k312.as_str() {
            "kind" => {
                check_session_kind(x313, at314)?;
            }
            "session_id" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 1), at314, "below 1")?;
            }
            "input_credit" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            _ => {
                return at314.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_diagnostic_cpu(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "busy_permille"),
        at,
        "missing field busy_permille",
    )?;
    refuse(
        missing(v, "iowait_permille"),
        at,
        "missing field iowait_permille",
    )?;
    refuse(
        missing(v, "steal_permille"),
        at,
        "missing field steal_permille",
    )?;
    for (k315, x316) in v.as_object().into_iter().flatten() {
        let at317 = &At::Key(at, k315);
        match k315.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
                refuse(above(x316, 1000), at317, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
                refuse(above(x316, 1000), at317, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
                refuse(above(x316, 1000), at317, "above 1000")?;
            }
            _ => {
                return at317.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_diagnostic_guard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kills"), at, "missing field early_kills")?;
    refuse(missing(v, "rescues"), at, "missing field rescues")?;
    refuse(missing(v, "rescued"), at, "missing field rescued")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k318, x319) in v.as_object().into_iter().flatten() {
        let at320 = &At::Key(at, k318);
        match k318.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "rescued" => {
                refuse(!(x319.is_boolean()), at320, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x319.is_boolean()), at320, "not boolean")?;
            }
            _ => {
                return at320.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_diagnostic_memory(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "total_bytes"), at, "missing field total_bytes")?;
    refuse(missing(v, "free_bytes"), at, "missing field free_bytes")?;
    refuse(
        missing(v, "available_bytes"),
        at,
        "missing field available_bytes",
    )?;
    refuse(
        missing(v, "buffers_bytes"),
        at,
        "missing field buffers_bytes",
    )?;
    refuse(missing(v, "cached_bytes"), at, "missing field cached_bytes")?;
    refuse(missing(v, "shmem_bytes"), at, "missing field shmem_bytes")?;
    refuse(missing(v, "dirty_bytes"), at, "missing field dirty_bytes")?;
    refuse(
        missing(v, "writeback_bytes"),
        at,
        "missing field writeback_bytes",
    )?;
    refuse(missing(v, "anon_bytes"), at, "missing field anon_bytes")?;
    refuse(missing(v, "mapped_bytes"), at, "missing field mapped_bytes")?;
    refuse(missing(v, "slab_bytes"), at, "missing field slab_bytes")?;
    refuse(
        missing(v, "slab_reclaimable_bytes"),
        at,
        "missing field slab_reclaimable_bytes",
    )?;
    refuse(
        missing(v, "page_tables_bytes"),
        at,
        "missing field page_tables_bytes",
    )?;
    for (k321, x322) in v.as_object().into_iter().flatten() {
        let at323 = &At::Key(at, k321);
        match k321.as_str() {
            "anon_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "total_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            _ => {
                return at323.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_diagnostic_process(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pid"), at, "missing field pid")?;
    refuse(missing(v, "ppid"), at, "missing field ppid")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "comm"), at, "missing field comm")?;
    refuse(missing(v, "rss_bytes"), at, "missing field rss_bytes")?;
    refuse(missing(v, "cpu_ms"), at, "missing field cpu_ms")?;
    refuse(missing(v, "threads"), at, "missing field threads")?;
    refuse(
        missing(v, "oom_score_adj"),
        at,
        "missing field oom_score_adj",
    )?;
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "pid" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "state" => {
                refuse(!(x325.is_string()), at326, "not string")?;
                refuse(chars_above(x325, 1), at326, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x325.is_string()), at326, "not string")?;
                refuse(chars_above(x325, 64), at326, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, -1000), at326, "below -1000")?;
                refuse(above(x325, 1000), at326, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x325.is_string()), at326, "not string")?;
                refuse(chars_above(x325, 256), at326, "longer than 256 characters")?;
            }
            _ => {
                return at326.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_diagnostic_sample(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "seq"), at, "missing field seq")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "uptime_ms"), at, "missing field uptime_ms")?;
    refuse(missing(v, "trigger"), at, "missing field trigger")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "top_n"), at, "missing field top_n")?;
    refuse(missing(v, "online_cpus"), at, "missing field online_cpus")?;
    refuse(missing(v, "load1_milli"), at, "missing field load1_milli")?;
    refuse(missing(v, "load5_milli"), at, "missing field load5_milli")?;
    refuse(missing(v, "load15_milli"), at, "missing field load15_milli")?;
    refuse(
        missing(v, "procs_running"),
        at,
        "missing field procs_running",
    )?;
    refuse(
        missing(v, "procs_blocked"),
        at,
        "missing field procs_blocked",
    )?;
    refuse(
        missing(v, "process_count"),
        at,
        "missing field process_count",
    )?;
    refuse(missing(v, "thread_count"), at, "missing field thread_count")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    refuse(missing(v, "cpu"), at, "missing field cpu")?;
    refuse(missing(v, "memory"), at, "missing field memory")?;
    refuse(missing(v, "guard"), at, "missing field guard")?;
    refuse(missing(v, "top"), at, "missing field top")?;
    refuse(missing(v, "kills"), at, "missing field kills")?;
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "seq" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "trigger" => {
                check_diagnostic_trigger(x328, at329)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "truncated" => {
                refuse(!(x328.is_boolean()), at329, "not boolean")?;
            }
            "cpu" => {
                check_diagnostic_cpu(x328, at329)?;
            }
            "memory" => {
                check_diagnostic_memory(x328, at329)?;
            }
            "workload" => {
                check_diagnostic_workload(x328, at329)?;
            }
            "guard" => {
                check_diagnostic_guard(x328, at329)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "top" => {
                refuse(!(x328.is_array()), at329, "not array")?;
                refuse(items_above(x328, 64), at329, "more than 64 items")?;
                for (i, x330) in x328.as_array().into_iter().flatten().enumerate() {
                    let at331 = &At::Index(at329, i);
                    check_diagnostic_process(x330, at331)?;
                }
            }
            "kills" => {
                refuse(!(x328.is_array()), at329, "not array")?;
                refuse(items_above(x328, 32), at329, "more than 32 items")?;
                for (i, x332) in x328.as_array().into_iter().flatten().enumerate() {
                    let at333 = &At::Index(at329, i);
                    check_oom_kill(x332, at333)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x328.is_array()), at329, "not array")?;
                refuse(items_above(x328, 32), at329, "more than 32 items")?;
                for (i, x334) in x328.as_array().into_iter().flatten().enumerate() {
                    let at335 = &At::Index(at329, i);
                    refuse(!(x334.is_string()), at335, "not string")?;
                    refuse(chars_above(x334, 256), at335, "longer than 256 characters")?;
                }
            }
            _ => {
                return at329.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_diagnostic_trigger(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("timer" | "event"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_diagnostic_workload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "current_bytes"),
        at,
        "missing field current_bytes",
    )?;
    refuse(missing(v, "limit_bytes"), at, "missing field limit_bytes")?;
    refuse(missing(v, "anon_bytes"), at, "missing field anon_bytes")?;
    refuse(missing(v, "file_bytes"), at, "missing field file_bytes")?;
    refuse(missing(v, "shmem_bytes"), at, "missing field shmem_bytes")?;
    refuse(missing(v, "kernel_bytes"), at, "missing field kernel_bytes")?;
    refuse(
        missing(v, "file_refaults"),
        at,
        "missing field file_refaults",
    )?;
    refuse(missing(v, "major_faults"), at, "missing field major_faults")?;
    refuse(missing(v, "max_events"), at, "missing field max_events")?;
    refuse(missing(v, "oom_events"), at, "missing field oom_events")?;
    refuse(missing(v, "oom_kills"), at, "missing field oom_kills")?;
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "anon_bytes" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "current_bytes" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            _ => {
                return at338.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_download_opened(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    refuse(missing(v, "size"), at, "missing field size")?;
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "transfer_id" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 1), at341, "below 1")?;
            }
            "offset" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "size" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            _ => {
                return at341.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_download_transfer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "window"), at, "missing field window")?;
    for (k342, x343) in v.as_object().into_iter().flatten() {
        let at344 = &At::Key(at, k342);
        match k342.as_str() {
            "kind" => {
                refuse(!(x343.is_string()), at344, "not string")?;
                refuse(
                    !(matches!(x343.as_str(), Some("download"))),
                    at344,
                    "not a value of the enumeration",
                )?;
            }
            "offset" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
                refuse(below(x343, 0), at344, "below 0")?;
            }
            "length" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
                refuse(below(x343, 1), at344, "below 1")?;
            }
            "window" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
                refuse(below(x343, 1), at344, "below 1")?;
            }
            _ => {
                return at344.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_environment_apply_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("inherit" | "merge" | "replace"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_environment_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    for (k345, x346) in v.as_object().into_iter().flatten() {
        let at347 = &At::Key(at, k345);
        match k345.as_str() {
            "epoch" => {
                refuse(!(x346.is_string()), at347, "not string")?;
                refuse(!fits(&RE_1, x346), at347, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x346)), at347, "not integer")?;
                refuse(below(x346, 0), at347, "below 0")?;
            }
            "env" => {
                refuse(!(x346.is_object()), at347, "not object")?;
                refuse(fields_above(x346, 128), at347, "more than 128 fields")?;
                for (k348, x349) in x346.as_object().into_iter().flatten() {
                    let at350 = &At::Key(at347, k348);
                    refuse(!(x349.is_string()), at350, "not string")?;
                    refuse(
                        chars_above(x349, 32768),
                        at350,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x346)), at347, "not integer")?;
                refuse(below(x346, 0), at347, "below 0")?;
                refuse(above(x346, 4294967294), at347, "above 4294967294")?;
            }
            _ => {
                return at347.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exchange_marks(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hello_us"), at, "missing field hello_us")?;
    refuse(missing(v, "ready_us"), at, "missing field ready_us")?;
    for (k351, x352) in v.as_object().into_iter().flatten() {
        let at353 = &At::Key(at, k351);
        match k351.as_str() {
            "accepted_uptime_us" => {
                refuse(!(is_integer(x352)), at353, "not integer")?;
                refuse(below(x352, 0), at353, "below 0")?;
            }
            "hello_us" => {
                refuse(!(is_integer(x352)), at353, "not integer")?;
                refuse(below(x352, 0), at353, "below 0")?;
            }
            "ready_us" => {
                refuse(!(is_integer(x352)), at353, "not integer")?;
                refuse(below(x352, 0), at353, "below 0")?;
            }
            _ => {
                return at353.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "started"), at, "missing field started")?;
    for (k354, x355) in v.as_object().into_iter().flatten() {
        let at356 = &At::Key(at, k354);
        match k354.as_str() {
            "started" => {
                refuse(!(x355.is_boolean()), at356, "not boolean")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 1), at356, "below 1")?;
            }
            "input_credit" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            _ => {
                return at356.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_hook_action(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k357, x358) in v.as_object().into_iter().flatten() {
        let at359 = &At::Key(at, k357);
        match k357.as_str() {
            "kind" => {
                refuse(!(x358.is_string()), at359, "not string")?;
                refuse(
                    !(matches!(x358.as_str(), Some("exec"))),
                    at359,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x358.is_array()), at359, "not array")?;
                refuse(items_below(x358, 1), at359, "fewer than 1 items")?;
                refuse(items_above(x358, 256), at359, "more than 256 items")?;
                for (i, x360) in x358.as_array().into_iter().flatten().enumerate() {
                    let at361 = &At::Index(at359, i);
                    refuse(!(x360.is_string()), at361, "not string")?;
                    refuse(chars_below(x360, 1), at361, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x360, 4096),
                        at361,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at359.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k362, x363) in v.as_object().into_iter().flatten() {
        let at364 = &At::Key(at, k362);
        match k362.as_str() {
            "argv" => {
                refuse(!(x363.is_array()), at364, "not array")?;
                refuse(items_below(x363, 1), at364, "fewer than 1 items")?;
                for (i, x365) in x363.as_array().into_iter().flatten().enumerate() {
                    let at366 = &At::Index(at364, i);
                    refuse(!(x365.is_string()), at366, "not string")?;
                }
            }
            "cwd" => {
                refuse(!(x363.is_string()), at364, "not string")?;
                refuse(chars_below(x363, 1), at364, "shorter than 1 characters")?;
            }
            "env" => {
                refuse(!(x363.is_object()), at364, "not object")?;
                for (k367, x368) in x363.as_object().into_iter().flatten() {
                    let at369 = &At::Key(at364, k367);
                    refuse(!(x368.is_string()), at369, "not string")?;
                }
            }
            "run_as" => {
                check_run_as(x363, at364)?;
            }
            "confinement" => {
                check_confinement(x363, at364)?;
            }
            "name" => {
                refuse(!(x363.is_string()), at364, "not string")?;
                refuse(chars_below(x363, 1), at364, "shorter than 1 characters")?;
                refuse(chars_above(x363, 128), at364, "longer than 128 characters")?;
            }
            "supervision" => {
                check_supervision(x363, at364)?;
            }
            "whole_tree" => {
                refuse(!(x363.is_boolean()), at364, "not boolean")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
                refuse(below(x363, -1000), at364, "below -1000")?;
                refuse(above(x363, 1000), at364, "above 1000")?;
            }
            "output_window" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
                refuse(below(x363, 1), at364, "below 1")?;
            }
            _ => {
                return at364.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "execution_id" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, -1), at372, "below -1")?;
                refuse(above(x371, 4294967295), at372, "above 4294967295")?;
            }
            "setup_error" => {
                refuse(!(x371.is_string()), at372, "not string")?;
            }
            "oom_killed" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            "sentry_end" => {
                check_sentry_end(x371, at372)?;
            }
            "cpu_time_us" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            _ => {
                return at372.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_expiry_hook_abort(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("kill" | "filesystem_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_file_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("regular" | "directory" | "symlink" | "other")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_file_stat_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "follow_symlinks" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            "path" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(chars_below(x374, 1), at375, "shorter than 1 characters")?;
            }
            _ => {
                return at375.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_stat_response_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_file_stat_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "size"), at, "missing field size")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(
        missing(v, "modified_unix_nanos"),
        at,
        "missing field modified_unix_nanos",
    )?;
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "kind" => {
                check_file_kind(x377, at378)?;
            }
            "mode" => {
                let matched = usize::from(check_file_stat_response_m1(x377, at378).is_ok())
                    + usize::from(x377.is_null());
                refuse(
                    matched != 1,
                    at378,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "modified_unix_nanos" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 0), at378, "below 0")?;
            }
            "path" => {
                refuse(!(x377.is_string()), at378, "not string")?;
            }
            "size" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 0), at378, "below 0")?;
            }
            "windows_attributes" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 0), at378, "below 0")?;
            }
            _ => {
                return at378.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "watch_id"), at, "missing field watch_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "kind" => {
                check_watch_event_kind(x380, at381)?;
            }
            "path" => {
                refuse(!(x380.is_string()), at381, "not string")?;
            }
            "watch_id" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            _ => {
                return at381.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_watch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k382, x383) in v.as_object().into_iter().flatten() {
        let at384 = &At::Key(at, k382);
        match k382.as_str() {
            "path" => {
                refuse(!(x383.is_string()), at384, "not string")?;
                refuse(chars_below(x383, 1), at384, "shorter than 1 characters")?;
            }
            "recursive" => {
                refuse(!(x383.is_boolean()), at384, "not boolean")?;
            }
            _ => {
                return at384.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_watch_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "watch_id"), at, "missing field watch_id")?;
    for (k385, x386) in v.as_object().into_iter().flatten() {
        let at387 = &At::Key(at, k385);
        match k385.as_str() {
            "watch_id" => {
                refuse(!(is_integer(x386)), at387, "not integer")?;
                refuse(below(x386, 1), at387, "below 1")?;
            }
            _ => {
                return at387.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_filesystem_device_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("present" | "absent"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_filesystem_mount_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("coldplug" | "restore_reconcile"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_get_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "lease_ms"), at, "missing field lease_ms")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "top_n"), at, "missing field top_n")?;
    refuse(
        missing(v, "watermark_percent"),
        at,
        "missing field watermark_percent",
    )?;
    for (k388, x389) in v.as_object().into_iter().flatten() {
        let at390 = &At::Key(at, k388);
        match k388.as_str() {
            "lease_ms" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 1000), at390, "below 1000")?;
                refuse(above(x389, 3600000), at390, "above 3600000")?;
            }
            "period_ms" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 1000), at390, "below 1000")?;
                refuse(above(x389, 60000), at390, "above 60000")?;
            }
            "top_n" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 1), at390, "below 1")?;
                refuse(above(x389, 32), at390, "above 32")?;
            }
            "include_cmdline" => {
                refuse(!(x389.is_boolean()), at390, "not boolean")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 0), at390, "below 0")?;
                refuse(above(x389, 100), at390, "above 100")?;
            }
            "ack_offer" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 0), at390, "below 0")?;
            }
            "sentry" => {
                refuse(!(x389.is_boolean()), at390, "not boolean")?;
            }
            _ => {
                return at390.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_get_diagnostics_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "samples"), at, "missing field samples")?;
    refuse(missing(v, "overwritten"), at, "missing field overwritten")?;
    refuse(missing(v, "offer"), at, "missing field offer")?;
    for (k391, x392) in v.as_object().into_iter().flatten() {
        let at393 = &At::Key(at, k391);
        match k391.as_str() {
            "samples" => {
                refuse(!(x392.is_array()), at393, "not array")?;
                refuse(items_above(x392, 64), at393, "more than 64 items")?;
                for (i, x394) in x392.as_array().into_iter().flatten().enumerate() {
                    let at395 = &At::Index(at393, i);
                    check_diagnostic_sample(x394, at395)?;
                }
            }
            "overwritten" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 0), at393, "below 0")?;
            }
            "offer" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 0), at393, "below 0")?;
            }
            "sentries" => {
                refuse(!(x392.is_array()), at393, "not array")?;
                refuse(items_above(x392, 64), at393, "more than 64 items")?;
                for (i, x396) in x392.as_array().into_iter().flatten().enumerate() {
                    let at397 = &At::Index(at393, i);
                    check_sentry_diagnostics(x396, at397)?;
                }
            }
            _ => {
                return at393.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_get_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k398, x399) in v.as_object().into_iter().flatten() {
        let at400 = &At::Key(at, k398);
        match k398.as_str() {
            "containers" => {
                refuse(!(x399.is_array()), at400, "not array")?;
                refuse(items_above(x399, 64), at400, "more than 64 items")?;
                for (i, x401) in x399.as_array().into_iter().flatten().enumerate() {
                    let at402 = &At::Index(at400, i);
                    refuse(!(x401.is_string()), at402, "not string")?;
                    refuse(
                        chars_above(x401, 1024),
                        at402,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at400.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_get_sentry_dumps_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k403, x404) in v.as_object().into_iter().flatten() {
        let at405 = &At::Key(at, k403);
        match k403.as_str() {
            "sentries" => {
                refuse(!(x404.is_array()), at405, "not array")?;
                refuse(items_above(x404, 64), at405, "more than 64 items")?;
                for (i, x406) in x404.as_array().into_iter().flatten().enumerate() {
                    let at407 = &At::Index(at405, i);
                    check_sentry_diagnostics(x406, at407)?;
                }
            }
            _ => {
                return at405.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_address(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    refuse(missing(v, "prefix_len"), at, "missing field prefix_len")?;
    refuse(missing(v, "gateway"), at, "missing field gateway")?;
    for (k408, x409) in v.as_object().into_iter().flatten() {
        let at410 = &At::Key(at, k408);
        match k408.as_str() {
            "address" => {
                refuse(!(x409.is_string()), at410, "not string")?;
            }
            "prefix_len" => {
                refuse(!(is_integer(x409)), at410, "not integer")?;
                refuse(below(x409, 0), at410, "below 0")?;
                refuse(above(x409, 128), at410, "above 128")?;
            }
            "gateway" => {
                refuse(!(x409.is_string()), at410, "not string")?;
            }
            _ => {
                return at410.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "wire"), at, "missing field wire")?;
    refuse(missing(v, "agent"), at, "missing field agent")?;
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "op" => {
                refuse(
                    !(matches!(x412.as_str(), Some("hello_ack"))),
                    at413,
                    "not \"hello_ack\"",
                )?;
            }
            "wire" => {
                check_agent_wire(x412, at413)?;
            }
            "agent" => {
                refuse(!(x412.is_string()), at413, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_guest_frame_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "boot"), at, "missing field boot")?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "op" => {
                refuse(
                    !(matches!(x415.as_str(), Some("ready"))),
                    at416,
                    "not \"ready\"",
                )?;
            }
            "boot" => {
                check_boot_marks(x415, at416)?;
            }
            "rootfs" => {
                check_rootfs_state(x415, at416)?;
            }
            "exchange" => {
                check_exchange_marks(x415, at416)?;
            }
            "restored" => {
                refuse(!(x415.is_string()), at416, "not string")?;
            }
            "vm_generation_device" => {
                refuse(!(x415.is_boolean()), at416, "not boolean")?;
            }
            "hooks" => {
                check_hook_points(x415, at416)?;
            }
            _ => {
                return at416.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "response"), at, "missing field response")?;
    for (k417, x418) in v.as_object().into_iter().flatten() {
        let at419 = &At::Key(at, k417);
        match k417.as_str() {
            "op" => {
                refuse(
                    !(matches!(x418.as_str(), Some("response"))),
                    at419,
                    "not \"response\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x418)), at419, "not integer")?;
                refuse(below(x418, 0), at419, "below 0")?;
            }
            "response" => {
                check_agent_response(x418, at419)?;
            }
            _ => {
                return at419.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    for (k420, x421) in v.as_object().into_iter().flatten() {
        let at422 = &At::Key(at, k420);
        match k420.as_str() {
            "op" => {
                refuse(
                    !(matches!(x421.as_str(), Some("exit"))),
                    at422,
                    "not \"exit\"",
                )?;
            }
            "result" => {
                check_exec_result(x421, at422)?;
            }
            _ => {
                return at422.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    for (k423, x424) in v.as_object().into_iter().flatten() {
        let at425 = &At::Key(at, k423);
        match k423.as_str() {
            "op" => {
                refuse(
                    !(matches!(x424.as_str(), Some("session_exit"))),
                    at425,
                    "not \"session_exit\"",
                )?;
            }
            "session_id" => {
                refuse(!(is_integer(x424)), at425, "not integer")?;
                refuse(below(x424, 0), at425, "below 0")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x424)), at425, "not integer")?;
            }
            "setup_error" => {
                refuse(!(x424.is_string()), at425, "not string")?;
            }
            "oom_killed" => {
                refuse(!(x424.is_boolean()), at425, "not boolean")?;
            }
            _ => {
                return at425.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m6(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "event"), at, "missing field event")?;
    for (k426, x427) in v.as_object().into_iter().flatten() {
        let at428 = &At::Key(at, k426);
        match k426.as_str() {
            "op" => {
                refuse(
                    !(matches!(x427.as_str(), Some("file_watch_event"))),
                    at428,
                    "not \"file_watch_event\"",
                )?;
            }
            "event" => {
                check_file_watch_event(x427, at428)?;
            }
            _ => {
                return at428.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m7(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k429, x430) in v.as_object().into_iter().flatten() {
        let at431 = &At::Key(at, k429);
        match k429.as_str() {
            "op" => {
                refuse(
                    !(matches!(x430.as_str(), Some("error"))),
                    at431,
                    "not \"error\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 0), at431, "below 0")?;
            }
            "error" => {
                check_agent_error(x430, at431)?;
            }
            _ => {
                return at431.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m8(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "accepted"), at, "missing field accepted")?;
    for (k432, x433) in v.as_object().into_iter().flatten() {
        let at434 = &At::Key(at, k432);
        match k432.as_str() {
            "op" => {
                refuse(
                    !(matches!(x433.as_str(), Some("input_refused"))),
                    at434,
                    "not \"input_refused\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x433)), at434, "not integer")?;
                refuse(below(x433, 0), at434, "below 0")?;
            }
            "accepted" => {
                refuse(!(is_integer(x433)), at434, "not integer")?;
                refuse(below(x433, 0), at434, "below 0")?;
            }
            "ended" => {
                refuse(!(x433.is_boolean()), at434, "not boolean")?;
            }
            _ => {
                return at434.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m9(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    for (k435, x436) in v.as_object().into_iter().flatten() {
        let at437 = &At::Key(at, k435);
        match k435.as_str() {
            "op" => {
                refuse(
                    !(matches!(x436.as_str(), Some("detached"))),
                    at437,
                    "not \"detached\"",
                )?;
            }
            "kind" => {
                check_process_kind(x436, at437)?;
            }
            "id" => {
                refuse(!(is_integer(x436)), at437, "not integer")?;
                refuse(below(x436, 1), at437, "below 1")?;
            }
            _ => {
                return at437.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m10(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    for (k438, x439) in v.as_object().into_iter().flatten() {
        let at440 = &At::Key(at, k438);
        match k438.as_str() {
            "op" => {
                refuse(
                    !(matches!(x439.as_str(), Some("transfer_ended"))),
                    at440,
                    "not \"transfer_ended\"",
                )?;
            }
            "transfer_id" => {
                refuse(!(is_integer(x439)), at440, "not integer")?;
                refuse(below(x439, 0), at440, "below 0")?;
            }
            "result" => {
                check_transfer_result(x439, at440)?;
            }
            _ => {
                return at440.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m11(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "op" => {
                refuse(
                    !(matches!(x442.as_str(), Some("transfer_failed"))),
                    at443,
                    "not \"transfer_failed\"",
                )?;
            }
            "transfer_id" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 0), at443, "below 0")?;
            }
            "error" => {
                check_agent_error(x442, at443)?;
            }
            _ => {
                return at443.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m12(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "op" => {
                refuse(
                    !(matches!(x445.as_str(), Some("keepalive"))),
                    at446,
                    "not \"keepalive\"",
                )?;
            }
            _ => {
                return at446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_guest_frame_m1(v, at).is_ok())
        + usize::from(check_guest_frame_m2(v, at).is_ok())
        + usize::from(check_guest_frame_m3(v, at).is_ok())
        + usize::from(check_guest_frame_m4(v, at).is_ok())
        + usize::from(check_guest_frame_m5(v, at).is_ok())
        + usize::from(check_guest_frame_m6(v, at).is_ok())
        + usize::from(check_guest_frame_m7(v, at).is_ok())
        + usize::from(check_guest_frame_m8(v, at).is_ok())
        + usize::from(check_guest_frame_m9(v, at).is_ok())
        + usize::from(check_guest_frame_m10(v, at).is_ok())
        + usize::from(check_guest_frame_m11(v, at).is_ok())
        + usize::from(check_guest_frame_m12(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_guest_native_network(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mtu"), at, "missing field mtu")?;
    refuse(missing(v, "gateway_mac"), at, "missing field gateway_mac")?;
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "mtu" => {
                refuse(!(is_integer(x448)), at449, "not integer")?;
                refuse(below(x448, 1280), at449, "below 1280")?;
                refuse(above(x448, 65535), at449, "above 65535")?;
            }
            "gateway_mac" => {
                refuse(!(x448.is_string()), at449, "not string")?;
            }
            "ipv4" => {
                check_guest_address(x448, at449)?;
            }
            "ipv6" => {
                check_guest_address(x448, at449)?;
            }
            "dns" => {
                refuse(!(x448.is_string()), at449, "not string")?;
            }
            _ => {
                return at449.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hardened_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "kind" => {
                refuse(!(x451.is_string()), at452, "not string")?;
                refuse(
                    !(matches!(x451.as_str(), Some("hardened"))),
                    at452,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at452.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hello(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "wire"), at, "missing field wire")?;
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "wire" => {
                check_agent_wire(x454, at455)?;
            }
            "restore" => {
                check_restore_seed(x454, at455)?;
            }
            "reclaim_min_age_ms" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 0), at455, "below 0")?;
            }
            "trim_free_lists_secs" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 0), at455, "below 0")?;
                refuse(above(x454, 3600), at455, "above 3600")?;
            }
            "idle_reclaim" => {
                check_idle_reclaim(x454, at455)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_hold_workload_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "sync_paths"), at, "missing field sync_paths")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    for (k456, x457) in v.as_object().into_iter().flatten() {
        let at458 = &At::Key(at, k456);
        match k456.as_str() {
            "generation" => {
                refuse(!(is_integer(x457)), at458, "not integer")?;
                refuse(below(x457, 1), at458, "below 1")?;
            }
            "sync_paths" => {
                refuse(!(x457.is_array()), at458, "not array")?;
                refuse(items_above(x457, 64), at458, "more than 64 items")?;
                for (i, x459) in x457.as_array().into_iter().flatten().enumerate() {
                    let at460 = &At::Index(at458, i);
                    refuse(!(x459.is_string()), at460, "not string")?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x457)), at458, "not integer")?;
                refuse(below(x457, 1), at458, "below 1")?;
                refuse(above(x457, 600000), at458, "above 600000")?;
            }
            _ => {
                return at458.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hold_workload_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "synced"), at, "missing field synced")?;
    refuse(missing(v, "elapsed_ms"), at, "missing field elapsed_ms")?;
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "synced" => {
                refuse(!(x462.is_array()), at463, "not array")?;
                refuse(items_above(x462, 64), at463, "more than 64 items")?;
                for (i, x464) in x462.as_array().into_iter().flatten().enumerate() {
                    let at465 = &At::Index(at463, i);
                    refuse(!(x464.is_string()), at465, "not string")?;
                }
            }
            "elapsed_ms" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 0), at463, "below 0")?;
            }
            _ => {
                return at463.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hook(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "action"), at, "missing field action")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "on_failure"), at, "missing field on_failure")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k466, x467) in v.as_object().into_iter().flatten() {
        let at468 = &At::Key(at, k466);
        match k466.as_str() {
            "action" => {
                check_hook_action(x467, at468)?;
            }
            "mode" => {
                check_hook_mode(x467, at468)?;
            }
            "on_failure" => {
                check_hook_failure(x467, at468)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x467)), at468, "not integer")?;
                refuse(below(x467, 100), at468, "below 100")?;
                refuse(above(x467, 600000), at468, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_expiry_hook_abort(x467, at468)?;
            }
            _ => {
                return at468.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hook_action(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_exec_hook_action(v, at).is_ok())
        + usize::from(check_http_hook_action(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_hook_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ignore" | "abort"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_hook_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("sync" | "async"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_hook_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("none" | "passed" | "failed" | "timed_out" | "started")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_hook_point(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("before_checkpoint" | "after_restore"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_hook_points(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k469, x470) in v.as_object().into_iter().flatten() {
        let at471 = &At::Key(at, k469);
        match k469.as_str() {
            "before_checkpoint" => {
                refuse(!(x470.is_boolean()), at471, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x470.is_boolean()), at471, "not boolean")?;
            }
            _ => {
                return at471.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hook_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("checkpoint" | "restored" | "source_resumed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_hook_run(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k472, x473) in v.as_object().into_iter().flatten() {
        let at474 = &At::Key(at, k472);
        match k472.as_str() {
            "point" => {
                check_hook_point(x473, at474)?;
            }
            "reason" => {
                check_hook_reason(x473, at474)?;
            }
            "outcome" => {
                check_hook_outcome(x473, at474)?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
                refuse(below(x473, 0), at474, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
                refuse(below(x473, 0), at474, "below 0")?;
            }
            _ => {
                return at474.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "wire"), at, "missing field wire")?;
    for (k475, x476) in v.as_object().into_iter().flatten() {
        let at477 = &At::Key(at, k475);
        match k475.as_str() {
            "op" => {
                refuse(
                    !(matches!(x476.as_str(), Some("hello"))),
                    at477,
                    "not \"hello\"",
                )?;
            }
            "wire" => {
                check_agent_wire(x476, at477)?;
            }
            "restore" => {
                check_restore_seed(x476, at477)?;
            }
            "reclaim_min_age_ms" => {
                refuse(!(is_integer(x476)), at477, "not integer")?;
                refuse(below(x476, 0), at477, "below 0")?;
            }
            "trim_free_lists_secs" => {
                refuse(!(is_integer(x476)), at477, "not integer")?;
                refuse(below(x476, 0), at477, "below 0")?;
                refuse(above(x476, 3600), at477, "above 3600")?;
            }
            "idle_reclaim" => {
                check_idle_reclaim(x476, at477)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_host_frame_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(
        missing(v, "idempotency_key"),
        at,
        "missing field idempotency_key",
    )?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "op" => {
                refuse(
                    !(matches!(x479.as_str(), Some("request"))),
                    at480,
                    "not \"request\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 0), at480, "below 0")?;
            }
            "idempotency_key" => {
                refuse(!(x479.is_string()), at480, "not string")?;
                refuse(chars_below(x479, 1), at480, "shorter than 1 characters")?;
                refuse(chars_above(x479, 128), at480, "longer than 128 characters")?;
            }
            "request" => {
                check_agent_request(x479, at480)?;
            }
            _ => {
                return at480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "op" => {
                refuse(
                    !(matches!(x482.as_str(), Some("kill_execution"))),
                    at483,
                    "not \"kill_execution\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x482)), at483, "not integer")?;
                refuse(below(x482, 0), at483, "below 0")?;
            }
            "grace_ms" => {
                refuse(!(is_integer(x482)), at483, "not integer")?;
                refuse(below(x482, 0), at483, "below 0")?;
            }
            _ => {
                return at483.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    for (k484, x485) in v.as_object().into_iter().flatten() {
        let at486 = &At::Key(at, k484);
        match k484.as_str() {
            "op" => {
                refuse(
                    !(matches!(x485.as_str(), Some("end_transfer"))),
                    at486,
                    "not \"end_transfer\"",
                )?;
            }
            "transfer_id" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            _ => {
                return at486.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    for (k487, x488) in v.as_object().into_iter().flatten() {
        let at489 = &At::Key(at, k487);
        match k487.as_str() {
            "op" => {
                refuse(
                    !(matches!(x488.as_str(), Some("keepalive"))),
                    at489,
                    "not \"keepalive\"",
                )?;
            }
            _ => {
                return at489.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_host_frame_m1(v, at).is_ok())
        + usize::from(check_host_frame_m2(v, at).is_ok())
        + usize::from(check_host_frame_m3(v, at).is_ok())
        + usize::from(check_host_frame_m4(v, at).is_ok())
        + usize::from(check_host_frame_m5(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_http_hook_action(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k490, x491) in v.as_object().into_iter().flatten() {
        let at492 = &At::Key(at, k490);
        match k490.as_str() {
            "kind" => {
                refuse(!(x491.is_string()), at492, "not string")?;
                refuse(
                    !(matches!(x491.as_str(), Some("http"))),
                    at492,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x491)), at492, "not integer")?;
                refuse(below(x491, 1), at492, "below 1")?;
                refuse(above(x491, 65535), at492, "above 65535")?;
            }
            "path" => {
                refuse(!(x491.is_string()), at492, "not string")?;
                refuse(
                    chars_above(x491, 2048),
                    at492,
                    "longer than 2048 characters",
                )?;
                refuse(
                    !fits(&RE_2, x491),
                    at492,
                    "does not match ^/[\\x21-\\x7e]*$",
                )?;
            }
            _ => {
                return at492.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_http_liveness_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k493, x494) in v.as_object().into_iter().flatten() {
        let at495 = &At::Key(at, k493);
        match k493.as_str() {
            "kind" => {
                refuse(!(x494.is_string()), at495, "not string")?;
                refuse(
                    !(matches!(x494.as_str(), Some("http"))),
                    at495,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x494)), at495, "not integer")?;
                refuse(below(x494, 1), at495, "below 1")?;
                refuse(above(x494, 65535), at495, "above 65535")?;
            }
            "path" => {
                refuse(!(x494.is_string()), at495, "not string")?;
                refuse(
                    chars_above(x494, 2048),
                    at495,
                    "longer than 2048 characters",
                )?;
                refuse(
                    !fits(&RE_2, x494),
                    at495,
                    "does not match ^/[\\x21-\\x7e]*$",
                )?;
            }
            _ => {
                return at495.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_idle_reclaim(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "after_secs"), at, "missing field after_secs")?;
    refuse(
        missing(v, "min_growth_mib"),
        at,
        "missing field min_growth_mib",
    )?;
    refuse(
        missing(v, "max_cpu_millicores"),
        at,
        "missing field max_cpu_millicores",
    )?;
    for (k496, x497) in v.as_object().into_iter().flatten() {
        let at498 = &At::Key(at, k496);
        match k496.as_str() {
            "after_secs" => {
                refuse(!(is_integer(x497)), at498, "not integer")?;
                refuse(below(x497, 0), at498, "below 0")?;
                refuse(above(x497, 86400), at498, "above 86400")?;
            }
            "min_growth_mib" => {
                refuse(!(is_integer(x497)), at498, "not integer")?;
                refuse(below(x497, 1), at498, "below 1")?;
                refuse(above(x497, 1048576), at498, "above 1048576")?;
            }
            "max_cpu_millicores" => {
                refuse(!(is_integer(x497)), at498, "not integer")?;
                refuse(below(x497, 1), at498, "below 1")?;
                refuse(above(x497, 1000000), at498, "above 1000000")?;
            }
            _ => {
                return at498.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kernel_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k499, x500) in v.as_object().into_iter().flatten() {
        let at501 = &At::Key(at, k499);
        match k499.as_str() {
            "kind" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(
                    !(matches!(x500.as_str(), Some("kernel"))),
                    at501,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at501.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_liveness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    refuse(
        missing(v, "failure_threshold"),
        at,
        "missing field failure_threshold",
    )?;
    for (k502, x503) in v.as_object().into_iter().flatten() {
        let at504 = &At::Key(at, k502);
        match k502.as_str() {
            "probe" => {
                check_liveness_probe(x503, at504)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 1000), at504, "below 1000")?;
                refuse(above(x503, 600000), at504, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 100), at504, "below 100")?;
                refuse(above(x503, 60000), at504, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 1), at504, "below 1")?;
                refuse(above(x503, 100), at504, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 0), at504, "below 0")?;
                refuse(above(x503, 3600000), at504, "above 3600000")?;
            }
            _ => {
                return at504.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_liveness_probe(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_tcp_liveness_probe(v, at).is_ok())
        + usize::from(check_http_liveness_probe(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_memory_metric_scope(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("guest_visible_not_host_resident"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_metrics_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uptime_us"), at, "missing field uptime_us")?;
    refuse(
        missing(v, "process_count"),
        at,
        "missing field process_count",
    )?;
    refuse(missing(v, "load1_milli"), at, "missing field load1_milli")?;
    refuse(
        missing(v, "mem_total_bytes"),
        at,
        "missing field mem_total_bytes",
    )?;
    refuse(
        missing(v, "mem_available_bytes"),
        at,
        "missing field mem_available_bytes",
    )?;
    refuse(missing(v, "memory_scope"), at, "missing field memory_scope")?;
    refuse(missing(v, "oom_kills"), at, "missing field oom_kills")?;
    refuse(
        missing(v, "recent_oom_kills"),
        at,
        "missing field recent_oom_kills",
    )?;
    refuse(missing(v, "supervised"), at, "missing field supervised")?;
    for (k505, x506) in v.as_object().into_iter().flatten() {
        let at507 = &At::Key(at, k505);
        match k505.as_str() {
            "load1_milli" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 0), at507, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 0), at507, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 0), at507, "below 0")?;
            }
            "memory_scope" => {
                check_memory_metric_scope(x506, at507)?;
            }
            "process_count" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 0), at507, "below 0")?;
            }
            "uptime_us" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 0), at507, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 0), at507, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x506.is_array()), at507, "not array")?;
                refuse(items_above(x506, 32), at507, "more than 32 items")?;
                for (i, x508) in x506.as_array().into_iter().flatten().enumerate() {
                    let at509 = &At::Index(at507, i);
                    check_oom_kill(x508, at509)?;
                }
            }
            "supervised" => {
                refuse(!(x506.is_array()), at507, "not array")?;
                refuse(items_above(x506, 32), at507, "more than 32 items")?;
                for (i, x510) in x506.as_array().into_iter().flatten().enumerate() {
                    let at511 = &At::Index(at507, i);
                    check_supervised_command(x510, at511)?;
                }
            }
            "hooks" => {
                refuse(!(x506.is_array()), at507, "not array")?;
                refuse(items_above(x506, 2), at507, "more than 2 items")?;
                for (i, x512) in x506.as_array().into_iter().flatten().enumerate() {
                    let at513 = &At::Index(at507, i);
                    check_hook_run(x512, at513)?;
                }
            }
            _ => {
                return at507.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_block_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "device"), at, "missing field device")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    refuse(missing(v, "fs"), at, "missing field fs")?;
    for (k514, x515) in v.as_object().into_iter().flatten() {
        let at516 = &At::Key(at, k514);
        match k514.as_str() {
            "generation" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 1), at516, "below 1")?;
            }
            "name" => {
                refuse(!(x515.is_string()), at516, "not string")?;
                refuse(
                    !fits(&RE_3, x515),
                    at516,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            "device" => {
                refuse(!(x515.is_string()), at516, "not string")?;
                refuse(
                    !fits(&RE_4, x515),
                    at516,
                    "does not match ^/dev/vd[a-z]{1,2}$",
                )?;
            }
            "guest_path" => {
                refuse(!(x515.is_string()), at516, "not string")?;
                refuse(chars_below(x515, 2), at516, "shorter than 2 characters")?;
                refuse(
                    chars_above(x515, 4096),
                    at516,
                    "longer than 4096 characters",
                )?;
            }
            "fs" => {
                check_block_filesystem(x515, at516)?;
            }
            "root" => {
                check_block_root(x515, at516)?;
            }
            _ => {
                return at516.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    for (k517, x518) in v.as_object().into_iter().flatten() {
        let at519 = &At::Key(at, k517);
        match k517.as_str() {
            "name" => {
                refuse(!(x518.is_string()), at519, "not string")?;
            }
            "guest_path" => {
                refuse(!(x518.is_string()), at519, "not string")?;
            }
            _ => {
                return at519.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_export_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "server"), at, "missing field server")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k520, x521) in v.as_object().into_iter().flatten() {
        let at522 = &At::Key(at, k520);
        match k520.as_str() {
            "server" => {
                refuse(!(x521.is_string()), at522, "not string")?;
                refuse(chars_below(x521, 2), at522, "shorter than 2 characters")?;
                refuse(chars_above(x521, 45), at522, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x521)), at522, "not integer")?;
                refuse(below(x521, 1), at522, "below 1")?;
                refuse(above(x521, 65535), at522, "above 65535")?;
            }
            "path" => {
                refuse(!(x521.is_string()), at522, "not string")?;
                refuse(chars_below(x521, 2), at522, "shorter than 2 characters")?;
                refuse(
                    chars_above(x521, 4096),
                    at522,
                    "longer than 4096 characters",
                )?;
            }
            "name" => {
                refuse(!(x521.is_string()), at522, "not string")?;
                refuse(
                    !fits(&RE_5, x521),
                    at522,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            _ => {
                return at522.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_export_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "path" => {
                refuse(!(x524.is_string()), at525, "not string")?;
            }
            _ => {
                return at525.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_filesystems_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k526, x527) in v.as_object().into_iter().flatten() {
        let at528 = &At::Key(at, k526);
        match k526.as_str() {
            "generation" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 1), at528, "below 1")?;
            }
            "mode" => {
                check_filesystem_mount_mode(x527, at528)?;
            }
            "mounts" => {
                refuse(!(x527.is_array()), at528, "not array")?;
                refuse(items_below(x527, 1), at528, "fewer than 1 items")?;
                refuse(items_above(x527, 64), at528, "more than 64 items")?;
                for (i, x529) in x527.as_array().into_iter().flatten().enumerate() {
                    let at530 = &At::Index(at528, i);
                    check_virtio_fs_mount(x529, at530)?;
                }
            }
            _ => {
                return at528.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_filesystems_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k531, x532) in v.as_object().into_iter().flatten() {
        let at533 = &At::Key(at, k531);
        match k531.as_str() {
            "mounts" => {
                refuse(!(x532.is_array()), at533, "not array")?;
                for (i, x534) in x532.as_array().into_iter().flatten().enumerate() {
                    let at535 = &At::Index(at533, i);
                    check_mounted_filesystem(x534, at535)?;
                }
            }
            _ => {
                return at533.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_nfs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k536, x537) in v.as_object().into_iter().flatten() {
        let at538 = &At::Key(at, k536);
        match k536.as_str() {
            "generation" => {
                refuse(!(is_integer(x537)), at538, "not integer")?;
                refuse(below(x537, 1), at538, "below 1")?;
            }
            "servers_replaced" => {
                refuse(!(x537.is_boolean()), at538, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x537.is_array()), at538, "not array")?;
                refuse(items_below(x537, 1), at538, "fewer than 1 items")?;
                refuse(items_above(x537, 16), at538, "more than 16 items")?;
                for (i, x539) in x537.as_array().into_iter().flatten().enumerate() {
                    let at540 = &At::Index(at538, i);
                    check_nfs_mount(x539, at540)?;
                }
            }
            _ => {
                return at538.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_nfs_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k541, x542) in v.as_object().into_iter().flatten() {
        let at543 = &At::Key(at, k541);
        match k541.as_str() {
            "names" => {
                refuse(!(x542.is_array()), at543, "not array")?;
                for (i, x544) in x542.as_array().into_iter().flatten().enumerate() {
                    let at545 = &At::Index(at543, i);
                    refuse(!(x544.is_string()), at545, "not string")?;
                }
            }
            "mount_us" => {
                refuse(!(is_integer(x542)), at543, "not integer")?;
                refuse(below(x542, 0), at543, "below 0")?;
            }
            _ => {
                return at543.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_toolkits_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "server"), at, "missing field server")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k546, x547) in v.as_object().into_iter().flatten() {
        let at548 = &At::Key(at, k546);
        match k546.as_str() {
            "server" => {
                refuse(!(x547.is_string()), at548, "not string")?;
                refuse(chars_below(x547, 2), at548, "shorter than 2 characters")?;
                refuse(chars_above(x547, 45), at548, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 1), at548, "below 1")?;
                refuse(above(x547, 65535), at548, "above 65535")?;
            }
            "mounts" => {
                refuse(!(x547.is_array()), at548, "not array")?;
                refuse(items_below(x547, 1), at548, "fewer than 1 items")?;
                refuse(items_above(x547, 8), at548, "more than 8 items")?;
                for (i, x549) in x547.as_array().into_iter().flatten().enumerate() {
                    let at550 = &At::Index(at548, i);
                    check_toolkit_guest_mount(x549, at550)?;
                }
            }
            _ => {
                return at548.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_toolkits_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "paths"), at, "missing field paths")?;
    for (k551, x552) in v.as_object().into_iter().flatten() {
        let at553 = &At::Key(at, k551);
        match k551.as_str() {
            "paths" => {
                refuse(!(x552.is_array()), at553, "not array")?;
                for (i, x554) in x552.as_array().into_iter().flatten().enumerate() {
                    let at555 = &At::Index(at553, i);
                    refuse(!(x554.is_string()), at555, "not string")?;
                }
            }
            "mount_us" => {
                refuse(!(is_integer(x552)), at553, "not integer")?;
                refuse(below(x552, 0), at553, "below 0")?;
            }
            _ => {
                return at553.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mounted_filesystem(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tag"), at, "missing field tag")?;
    refuse(missing(v, "mount_point"), at, "missing field mount_point")?;
    refuse(missing(v, "read_only"), at, "missing field read_only")?;
    for (k556, x557) in v.as_object().into_iter().flatten() {
        let at558 = &At::Key(at, k556);
        match k556.as_str() {
            "mount_point" => {
                refuse(!(x557.is_string()), at558, "not string")?;
            }
            "read_only" => {
                refuse(!(x557.is_boolean()), at558, "not boolean")?;
            }
            "tag" => {
                refuse(!(x557.is_string()), at558, "not string")?;
            }
            _ => {
                return at558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nfs_cache_lookups(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("all" | "positive"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_nfs_mount(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    refuse(missing(v, "server"), at, "missing field server")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "read_only"), at, "missing field read_only")?;
    refuse(missing(v, "cache"), at, "missing field cache")?;
    for (k559, x560) in v.as_object().into_iter().flatten() {
        let at561 = &At::Key(at, k559);
        match k559.as_str() {
            "name" => {
                refuse(!(x560.is_string()), at561, "not string")?;
                refuse(
                    !fits(&RE_3, x560),
                    at561,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            "guest_path" => {
                refuse(!(x560.is_string()), at561, "not string")?;
                refuse(chars_below(x560, 2), at561, "shorter than 2 characters")?;
                refuse(
                    chars_above(x560, 4096),
                    at561,
                    "longer than 4096 characters",
                )?;
            }
            "server" => {
                refuse(!(x560.is_string()), at561, "not string")?;
                refuse(chars_below(x560, 2), at561, "shorter than 2 characters")?;
                refuse(chars_above(x560, 45), at561, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 1), at561, "below 1")?;
                refuse(above(x560, 65535), at561, "above 65535")?;
            }
            "read_only" => {
                refuse(!(x560.is_boolean()), at561, "not boolean")?;
            }
            "cache" => {
                refuse(!(x560.is_boolean()), at561, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 1), at561, "below 1")?;
                refuse(above(x560, 3600), at561, "above 3600")?;
            }
            "cache_lookups" => {
                check_nfs_cache_lookups(x560, at561)?;
            }
            _ => {
                return at561.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_no_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "kind" => {
                refuse(!(x563.is_string()), at564, "not string")?;
                refuse(
                    !(matches!(x563.as_str(), Some("none"))),
                    at564,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at564.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_oom_kill(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pid"), at, "missing field pid")?;
    refuse(missing(v, "process"), at, "missing field process")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "scope"), at, "missing field scope")?;
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "pid" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 1), at567, "below 1")?;
            }
            "process" => {
                refuse(!(x566.is_string()), at567, "not string")?;
                refuse(chars_above(x566, 64), at567, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "scope" => {
                check_oom_scope(x566, at567)?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            _ => {
                return at567.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_oom_scope(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("cgroup" | "guest" | "early"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_open_transfer_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    refuse(missing(v, "direction"), at, "missing field direction")?;
    for (k568, x569) in v.as_object().into_iter().flatten() {
        let at570 = &At::Key(at, k568);
        match k568.as_str() {
            "path" => {
                refuse(!(x569.is_string()), at570, "not string")?;
                refuse(chars_below(x569, 1), at570, "shorter than 1 characters")?;
            }
            "direction" => {
                check_transfer_direction(x569, at570)?;
            }
            "digest" => {
                check_transfer_digest(x569, at570)?;
            }
            _ => {
                return at570.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_output_stream(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("stdout" | "stderr" | "pty"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_output_stream_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("stdout" | "stderr" | "pty"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_place_nfs_placeholders_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "guest_paths"), at, "missing field guest_paths")?;
    for (k571, x572) in v.as_object().into_iter().flatten() {
        let at573 = &At::Key(at, k571);
        match k571.as_str() {
            "guest_paths" => {
                refuse(!(x572.is_array()), at573, "not array")?;
                refuse(items_above(x572, 16), at573, "more than 16 items")?;
                for (i, x574) in x572.as_array().into_iter().flatten().enumerate() {
                    let at575 = &At::Index(at573, i);
                    refuse(!(x574.is_string()), at575, "not string")?;
                    refuse(chars_below(x574, 2), at575, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x574, 4096),
                        at575,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at573.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_place_nfs_placeholders_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "guest_paths"), at, "missing field guest_paths")?;
    for (k576, x577) in v.as_object().into_iter().flatten() {
        let at578 = &At::Key(at, k576);
        match k576.as_str() {
            "guest_paths" => {
                refuse(!(x577.is_array()), at578, "not array")?;
                for (i, x579) in x577.as_array().into_iter().flatten().enumerate() {
                    let at580 = &At::Index(at578, i);
                    refuse(!(x579.is_string()), at580, "not string")?;
                }
            }
            _ => {
                return at578.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_process_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("execution" | "session"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_quiesce_guest_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    for (k581, x582) in v.as_object().into_iter().flatten() {
        let at583 = &At::Key(at, k581);
        match k581.as_str() {
            "generation" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 1), at583, "below 1")?;
            }
            _ => {
                return at583.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_quiesce_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "frozen"), at, "missing field frozen")?;
    refuse(missing(v, "taken_at"), at, "missing field taken_at")?;
    for (k584, x585) in v.as_object().into_iter().flatten() {
        let at586 = &At::Key(at, k584);
        match k584.as_str() {
            "frozen" => {
                refuse(!(x585.is_array()), at586, "not array")?;
                refuse(items_above(x585, 64), at586, "more than 64 items")?;
                for (i, x587) in x585.as_array().into_iter().flatten().enumerate() {
                    let at588 = &At::Index(at586, i);
                    refuse(!(x587.is_string()), at588, "not string")?;
                }
            }
            "taken_at" => {
                refuse(!(is_integer(x585)), at586, "not integer")?;
            }
            "thaws_at_reseed" => {
                refuse(!(x585.is_boolean()), at586, "not boolean")?;
            }
            _ => {
                return at586.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reclaim_guest_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "steps"), at, "missing field steps")?;
    refuse(
        missing(v, "step_budget_ms"),
        at,
        "missing field step_budget_ms",
    )?;
    for (k589, x590) in v.as_object().into_iter().flatten() {
        let at591 = &At::Key(at, k589);
        match k589.as_str() {
            "generation" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 1), at591, "below 1")?;
            }
            "steps" => {
                refuse(!(x590.is_array()), at591, "not array")?;
                refuse(items_below(x590, 1), at591, "fewer than 1 items")?;
                refuse(items_above(x590, 8), at591, "more than 8 items")?;
                for (i, x592) in x590.as_array().into_iter().flatten().enumerate() {
                    let at593 = &At::Index(at591, i);
                    check_reclaim_step(x592, at593)?;
                }
            }
            "step_budget_ms" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 1), at591, "below 1")?;
                refuse(above(x590, 60000), at591, "above 60000")?;
            }
            "trim_round" => {
                refuse(!(x590.is_string()), at591, "not string")?;
                refuse(chars_below(x590, 1), at591, "shorter than 1 characters")?;
                refuse(chars_above(x590, 128), at591, "longer than 128 characters")?;
            }
            _ => {
                return at591.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reclaim_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "steps"), at, "missing field steps")?;
    for (k594, x595) in v.as_object().into_iter().flatten() {
        let at596 = &At::Key(at, k594);
        match k594.as_str() {
            "steps" => {
                refuse(!(x595.is_array()), at596, "not array")?;
                refuse(items_above(x595, 8), at596, "more than 8 items")?;
                for (i, x597) in x595.as_array().into_iter().flatten().enumerate() {
                    let at598 = &At::Index(at596, i);
                    check_reclaim_step_outcome(x597, at598)?;
                }
            }
            _ => {
                return at596.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reclaim_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("ran" | "timed_out" | "unsupported" | "failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_reclaim_step(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("sync" | "drop_caches" | "compact_memory" | "fstrim" | "stop_reclaim")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_reclaim_step_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "step"), at, "missing field step")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "elapsed_ms"), at, "missing field elapsed_ms")?;
    for (k599, x600) in v.as_object().into_iter().flatten() {
        let at601 = &At::Key(at, k599);
        match k599.as_str() {
            "step" => {
                check_reclaim_step(x600, at601)?;
            }
            "outcome" => {
                check_reclaim_result(x600, at601)?;
            }
            "elapsed_ms" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            _ => {
                return at601.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_release_workload_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    for (k602, x603) in v.as_object().into_iter().flatten() {
        let at604 = &At::Key(at, k602);
        match k602.as_str() {
            "generation" => {
                refuse(!(is_integer(x603)), at604, "not integer")?;
                refuse(below(x603, 1), at604, "below 1")?;
            }
            _ => {
                return at604.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_release_workload_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k605, x606) in v.as_object().into_iter().flatten() {
        let at607 = &At::Key(at, k605);
        match k605.as_str() {
            "released" => {
                refuse(!(x606.is_boolean()), at607, "not boolean")?;
            }
            _ => {
                return at607.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_pty_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "session_id" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 0), at610, "below 0")?;
            }
            "request" => {
                check_resize_pty_request(x609, at610)?;
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_pty_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "columns"), at, "missing field columns")?;
    refuse(missing(v, "rows"), at, "missing field rows")?;
    for (k611, x612) in v.as_object().into_iter().flatten() {
        let at613 = &At::Key(at, k611);
        match k611.as_str() {
            "columns" => {
                refuse(!(is_integer(x612)), at613, "not integer")?;
                refuse(below(x612, 1), at613, "below 1")?;
                refuse(above(x612, 65535), at613, "above 65535")?;
            }
            "rows" => {
                refuse(!(is_integer(x612)), at613, "not integer")?;
                refuse(below(x612, 1), at613, "below 1")?;
                refuse(above(x612, 65535), at613, "above 65535")?;
            }
            _ => {
                return at613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restart_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "expected_epoch"),
        at,
        "missing field expected_epoch",
    )?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(missing(v, "wait_ms"), at, "missing field wait_ms")?;
    for (k614, x615) in v.as_object().into_iter().flatten() {
        let at616 = &At::Key(at, k614);
        match k614.as_str() {
            "expected_epoch" => {
                refuse(!(x615.is_string()), at616, "not string")?;
                refuse(!fits(&RE_1, x615), at616, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x615)), at616, "not integer")?;
                refuse(below(x615, 0), at616, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x615)), at616, "not integer")?;
                refuse(below(x615, 0), at616, "below 0")?;
            }
            "wait_ms" => {
                refuse(!(is_integer(x615)), at616, "not integer")?;
                refuse(below(x615, 100), at616, "below 100")?;
                refuse(above(x615, 1860000), at616, "above 1860000")?;
            }
            _ => {
                return at616.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restart_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("never" | "on_failure" | "always"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_restore_seed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "machine_id"), at, "missing field machine_id")?;
    refuse(
        missing(v, "wall_clock_unix_nanos"),
        at,
        "missing field wall_clock_unix_nanos",
    )?;
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "machine_id" => {
                refuse(!(x618.is_string()), at619, "not string")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
                refuse(below(x618, 0), at619, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_rootfs_lower_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "device"), at, "missing field device")?;
    refuse(missing(v, "devices"), at, "missing field devices")?;
    refuse(missing(v, "filesystem"), at, "missing field filesystem")?;
    refuse(missing(v, "read_only"), at, "missing field read_only")?;
    refuse(missing(v, "dax"), at, "missing field dax")?;
    for (k620, x621) in v.as_object().into_iter().flatten() {
        let at622 = &At::Key(at, k620);
        match k620.as_str() {
            "device" => {
                refuse(!(x621.is_string()), at622, "not string")?;
            }
            "devices" => {
                refuse(!(x621.is_array()), at622, "not array")?;
                refuse(items_above(x621, 4), at622, "more than 4 items")?;
                for (i, x623) in x621.as_array().into_iter().flatten().enumerate() {
                    let at624 = &At::Index(at622, i);
                    refuse(!(x623.is_string()), at624, "not string")?;
                }
            }
            "filesystem" => {
                refuse(!(x621.is_string()), at622, "not string")?;
            }
            "read_only" => {
                refuse(!(x621.is_boolean()), at622, "not boolean")?;
            }
            "dax" => {
                refuse(!(x621.is_boolean()), at622, "not boolean")?;
            }
            _ => {
                return at622.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    refuse(missing(v, "device"), at, "missing field device")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "filesystem"), at, "missing field filesystem")?;
    refuse(missing(v, "read_only"), at, "missing field read_only")?;
    refuse(missing(v, "dax"), at, "missing field dax")?;
    for (k625, x626) in v.as_object().into_iter().flatten() {
        let at627 = &At::Key(at, k625);
        match k625.as_str() {
            "transport" => {
                check_rootfs_transport(x626, at627)?;
            }
            "device" => {
                refuse(!(x626.is_string()), at627, "not string")?;
            }
            "source" => {
                refuse(!(x626.is_string()), at627, "not string")?;
            }
            "filesystem" => {
                refuse(!(x626.is_string()), at627, "not string")?;
            }
            "read_only" => {
                refuse(!(x626.is_boolean()), at627, "not boolean")?;
            }
            "dax" => {
                refuse(!(x626.is_boolean()), at627, "not boolean")?;
            }
            "lower" => {
                check_rootfs_lower_state(x626, at627)?;
            }
            _ => {
                return at627.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_transport(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("block" | "unknown" | "whole_disk"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_run_as(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_run_as_root(v, at).is_ok())
        + usize::from(check_run_as_user(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_run_as_root(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k628, x629) in v.as_object().into_iter().flatten() {
        let at630 = &At::Key(at, k628);
        match k628.as_str() {
            "kind" => {
                refuse(!(x629.is_string()), at630, "not string")?;
                refuse(
                    !(matches!(x629.as_str(), Some("root"))),
                    at630,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at630.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_run_as_user(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k631, x632) in v.as_object().into_iter().flatten() {
        let at633 = &At::Key(at, k631);
        match k631.as_str() {
            "kind" => {
                refuse(!(x632.is_string()), at633, "not string")?;
                refuse(
                    !(matches!(x632.as_str(), Some("user"))),
                    at633,
                    "not a value of the enumeration",
                )?;
            }
            "name" => {
                refuse(!(x632.is_string()), at633, "not string")?;
                refuse(chars_below(x632, 1), at633, "shorter than 1 characters")?;
                refuse(chars_above(x632, 256), at633, "longer than 256 characters")?;
            }
            _ => {
                return at633.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_run_hook_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "wait_ms"), at, "missing field wait_ms")?;
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "point" => {
                check_hook_point(x635, at636)?;
            }
            "reason" => {
                check_hook_reason(x635, at636)?;
            }
            "wait_ms" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 1), at636, "below 1")?;
                refuse(above(x635, 600000), at636, "above 600000")?;
            }
            _ => {
                return at636.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_run_hook_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k637, x638) in v.as_object().into_iter().flatten() {
        let at639 = &At::Key(at, k637);
        match k637.as_str() {
            "point" => {
                check_hook_point(x638, at639)?;
            }
            "outcome" => {
                check_hook_outcome(x638, at639)?;
            }
            "mode" => {
                check_hook_mode(x638, at639)?;
            }
            "on_failure" => {
                check_hook_failure(x638, at639)?;
            }
            "on_expiry_abort" => {
                check_expiry_hook_abort(x638, at639)?;
            }
            "exit_code" => {
                refuse(!(is_integer(x638)), at639, "not integer")?;
                refuse(below(x638, -1), at639, "below -1")?;
                refuse(above(x638, 255), at639, "above 255")?;
            }
            "http_status" => {
                refuse(!(is_integer(x638)), at639, "not integer")?;
                refuse(below(x638, 100), at639, "below 100")?;
                refuse(above(x638, 599), at639, "above 599")?;
            }
            "stderr_tail" => {
                refuse(!(x638.is_string()), at639, "not string")?;
                refuse(
                    chars_above(x638, 2048),
                    at639,
                    "longer than 2048 characters",
                )?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x638)), at639, "not integer")?;
                refuse(below(x638, 0), at639, "below 0")?;
            }
            _ => {
                return at639.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "kind" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(
                    !(matches!(x641.as_str(), Some("sandbox"))),
                    at642,
                    "not a value of the enumeration",
                )?;
            }
            "network" => {
                check_sandbox_network(x641, at642)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x641)), at642, "not integer")?;
                refuse(below(x641, 1), at642, "below 1")?;
                refuse(above(x641, 3600000), at642, "above 3600000")?;
            }
            "workspace_id" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(
                    !fits(&RE_6, x641),
                    at642,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at642.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_network(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("private" | "shared"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sentry_diagnostics(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "launcher"), at, "missing field launcher")?;
    refuse(missing(v, "log"), at, "missing field log")?;
    refuse(
        missing(v, "log_dropped_bytes"),
        at,
        "missing field log_dropped_bytes",
    )?;
    refuse(missing(v, "metrics"), at, "missing field metrics")?;
    refuse(missing(v, "health"), at, "missing field health")?;
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "launcher" => {
                check_sentry_launcher(x644, at645)?;
            }
            "container" => {
                refuse(!(x644.is_string()), at645, "not string")?;
                refuse(
                    chars_above(x644, 1024),
                    at645,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x644.is_string()), at645, "not string")?;
                refuse(
                    chars_above(x644, 65536),
                    at645,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 0), at645, "below 0")?;
            }
            "metrics" => {
                refuse(!(x644.is_array()), at645, "not array")?;
                refuse(items_above(x644, 4096), at645, "more than 4096 items")?;
                for (i, x646) in x644.as_array().into_iter().flatten().enumerate() {
                    let at647 = &At::Index(at645, i);
                    check_sentry_metric(x646, at647)?;
                }
            }
            "health" => {
                check_sentry_health(x644, at645)?;
            }
            "dump" => {
                refuse(!(x644.is_string()), at645, "not string")?;
                refuse(
                    chars_above(x644, 1048576),
                    at645,
                    "longer than 1048576 characters",
                )?;
            }
            "error" => {
                refuse(!(x644.is_string()), at645, "not string")?;
                refuse(
                    chars_above(x644, 1024),
                    at645,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at645.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sentry_end(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k648, x649) in v.as_object().into_iter().flatten() {
        let at650 = &At::Key(at, k648);
        match k648.as_str() {
            "kind" => {
                check_sentry_end_kind(x649, at650)?;
            }
            "panicked_at" => {
                refuse(!(x649.is_string()), at650, "not string")?;
                refuse(chars_below(x649, 1), at650, "shorter than 1 characters")?;
                refuse(chars_above(x649, 256), at650, "longer than 256 characters")?;
            }
            _ => {
                return at650.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sentry_end_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("panic" | "refused_call" | "fault" | "killed" | "stopped" | "exit")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sentry_health(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    refuse(missing(v, "table_busy"), at, "missing field table_busy")?;
    refuse(missing(v, "stuck"), at, "missing field stuck")?;
    for (k651, x652) in v.as_object().into_iter().flatten() {
        let at653 = &At::Key(at, k651);
        match k651.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x652)), at653, "not integer")?;
                refuse(below(x652, 0), at653, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x652.is_boolean()), at653, "not boolean")?;
            }
            "stuck" => {
                refuse(!(x652.is_array()), at653, "not array")?;
                refuse(items_above(x652, 1024), at653, "more than 1024 items")?;
                for (i, x654) in x652.as_array().into_iter().flatten().enumerate() {
                    let at655 = &At::Index(at653, i);
                    check_sentry_stuck(x654, at655)?;
                }
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x652)), at653, "not integer")?;
                refuse(below(x652, 0), at653, "below 0")?;
            }
            _ => {
                return at653.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sentry_launcher(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("agent" | "oci"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sentry_metric(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(missing(v, "value"), at, "missing field value")?;
    for (k656, x657) in v.as_object().into_iter().flatten() {
        let at658 = &At::Key(at, k656);
        match k656.as_str() {
            "name" => {
                refuse(!(x657.is_string()), at658, "not string")?;
                refuse(chars_above(x657, 128), at658, "longer than 128 characters")?;
            }
            "kind" => {
                check_sentry_metric_kind(x657, at658)?;
            }
            "labels" => {
                refuse(!(x657.is_object()), at658, "not object")?;
                for (k659, x660) in x657.as_object().into_iter().flatten() {
                    let at661 = &At::Key(at658, k659);
                    refuse(!(x660.is_string()), at661, "not string")?;
                    refuse(chars_above(x660, 256), at661, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x657)), at658, "not integer")?;
                refuse(below(x657, 0), at658, "below 0")?;
            }
            _ => {
                return at658.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sentry_metric_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("counter" | "gauge"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k662, x663) in v.as_object().into_iter().flatten() {
        let at664 = &At::Key(at, k662);
        match k662.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
                refuse(below(x663, 0), at664, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
            }
            "comm" => {
                refuse(!(x663.is_string()), at664, "not string")?;
                refuse(chars_above(x663, 64), at664, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
                refuse(below(x663, 0), at664, "below 0")?;
            }
            "request" => {
                refuse(!(x663.is_string()), at664, "not string")?;
                refuse(chars_above(x663, 64), at664, "longer than 64 characters")?;
            }
            _ => {
                return at664.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_serve_metadata_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k665, x666) in v.as_object().into_iter().flatten() {
        let at667 = &At::Key(at, k665);
        match k665.as_str() {
            "document" => {
                refuse(!(x666.is_string()), at667, "not string")?;
            }
            _ => {
                return at667.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_service_bootstrap(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_id"), at, "missing field instance_id")?;
    refuse(missing(v, "adopt"), at, "missing field adopt")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "wall_clock_unix_nanos"),
        at,
        "missing field wall_clock_unix_nanos",
    )?;
    for (k668, x669) in v.as_object().into_iter().flatten() {
        let at670 = &At::Key(at, k668);
        match k668.as_str() {
            "instance_id" => {
                refuse(!(x669.is_string()), at670, "not string")?;
                refuse(
                    !fits(&RE_6, x669),
                    at670,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            "network" => {
                check_guest_native_network(x669, at670)?;
            }
            "adopt" => {
                refuse(!(x669.is_boolean()), at670, "not boolean")?;
            }
            "sandbox_id" => {
                refuse(!(x669.is_string()), at670, "not string")?;
                refuse(
                    !fits(&RE_6, x669),
                    at670,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
                refuse(below(x669, 1), at670, "below 1")?;
            }
            _ => {
                return at670.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_service_bootstrapped(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_id"), at, "missing field instance_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k671, x672) in v.as_object().into_iter().flatten() {
        let at673 = &At::Key(at, k671);
        match k671.as_str() {
            "instance_id" => {
                refuse(!(x672.is_string()), at673, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x672.is_string()), at673, "not string")?;
                refuse(chars_below(x672, 1), at673, "shorter than 1 characters")?;
                refuse(chars_above(x672, 128), at673, "longer than 128 characters")?;
            }
            _ => {
                return at673.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_service_resume(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_id"), at, "missing field instance_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "restore_id"), at, "missing field restore_id")?;
    refuse(
        missing(v, "wall_clock_unix_nanos"),
        at,
        "missing field wall_clock_unix_nanos",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "entropy"), at, "missing field entropy")?;
    for (k674, x675) in v.as_object().into_iter().flatten() {
        let at676 = &At::Key(at, k674);
        match k674.as_str() {
            "instance_id" => {
                refuse(!(x675.is_string()), at676, "not string")?;
                refuse(
                    !fits(&RE_6, x675),
                    at676,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            "sandbox_id" => {
                refuse(!(x675.is_string()), at676, "not string")?;
                refuse(
                    !fits(&RE_6, x675),
                    at676,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            "tenancy" => {
                refuse(!(is_integer(x675)), at676, "not integer")?;
                refuse(below(x675, 0), at676, "below 0")?;
            }
            "generation" => {
                refuse(!(is_integer(x675)), at676, "not integer")?;
                refuse(below(x675, 1), at676, "below 1")?;
            }
            "restore_id" => {
                refuse(!(x675.is_string()), at676, "not string")?;
                refuse(!fits(&RE_1, x675), at676, "does not match ^[0-9a-f]{32}$")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x675)), at676, "not integer")?;
                refuse(below(x675, 1), at676, "below 1")?;
            }
            "network" => {
                let matched = usize::from(check_guest_native_network(x675, at676).is_ok())
                    + usize::from(x675.is_null());
                refuse(
                    matched != 1,
                    at676,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "entropy" => {
                refuse(!(x675.is_string()), at676, "not string")?;
                refuse(!fits(&RE_7, x675), at676, "does not match ^[0-9a-f]{64}$")?;
            }
            _ => {
                return at676.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_service_resumed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_id"), at, "missing field instance_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "restore_id"), at, "missing field restore_id")?;
    for (k677, x678) in v.as_object().into_iter().flatten() {
        let at679 = &At::Key(at, k677);
        match k677.as_str() {
            "instance_id" => {
                refuse(!(x678.is_string()), at679, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x678.is_string()), at679, "not string")?;
            }
            "tenancy" => {
                refuse(!(is_integer(x678)), at679, "not integer")?;
                refuse(below(x678, 0), at679, "below 0")?;
            }
            "generation" => {
                refuse(!(is_integer(x678)), at679, "not integer")?;
                refuse(below(x678, 0), at679, "below 0")?;
            }
            "restore_id" => {
                refuse(!(x678.is_string()), at679, "not string")?;
            }
            _ => {
                return at679.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_session_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("shell" | "pty"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_set_environment_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    for (k680, x681) in v.as_object().into_iter().flatten() {
        let at682 = &At::Key(at, k680);
        match k680.as_str() {
            "env" => {
                refuse(!(x681.is_object()), at682, "not object")?;
                refuse(fields_above(x681, 128), at682, "more than 128 fields")?;
                for (k683, x684) in x681.as_object().into_iter().flatten() {
                    let at685 = &At::Key(at682, k683);
                    refuse(!(x684.is_string()), at685, "not string")?;
                    refuse(
                        chars_above(x684, 32768),
                        at685,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "mode" => {
                check_environment_apply_mode(x681, at682)?;
            }
            "epoch" => {
                refuse(!(x681.is_string()), at682, "not string")?;
                refuse(!fits(&RE_1, x681), at682, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x681)), at682, "not integer")?;
                refuse(below(x681, 0), at682, "below 0")?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x681)), at682, "not integer")?;
                refuse(below(x681, 0), at682, "below 0")?;
                refuse(above(x681, 4294967294), at682, "above 4294967294")?;
            }
            _ => {
                return at682.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_hooks_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    for (k686, x687) in v.as_object().into_iter().flatten() {
        let at688 = &At::Key(at, k686);
        match k686.as_str() {
            "run_as" => {
                check_run_as(x687, at688)?;
            }
            "cwd" => {
                refuse(!(x687.is_string()), at688, "not string")?;
                refuse(chars_below(x687, 1), at688, "shorter than 1 characters")?;
                refuse(
                    chars_above(x687, 4096),
                    at688,
                    "longer than 4096 characters",
                )?;
            }
            "env" => {
                refuse(!(x687.is_object()), at688, "not object")?;
                refuse(fields_above(x687, 256), at688, "more than 256 fields")?;
                for (k689, x690) in x687.as_object().into_iter().flatten() {
                    let at691 = &At::Key(at688, k689);
                    refuse(!(x690.is_string()), at691, "not string")?;
                    refuse(
                        chars_above(x690, 32768),
                        at691,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "before_checkpoint" => {
                check_hook(x687, at688)?;
            }
            "after_restore" => {
                check_hook(x687, at688)?;
            }
            _ => {
                return at688.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k692, x693) in v.as_object().into_iter().flatten() {
        let at694 = &At::Key(at, k692);
        match k692.as_str() {
            "early_kill" => {
                refuse(!(x693.is_boolean()), at694, "not boolean")?;
            }
            _ => {
                return at694.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_memory_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "plugged_mib"), at, "missing field plugged_mib")?;
    for (k695, x696) in v.as_object().into_iter().flatten() {
        let at697 = &At::Key(at, k695);
        match k695.as_str() {
            "plugged_mib" => {
                refuse(!(is_integer(x696)), at697, "not integer")?;
                refuse(below(x696, 0), at697, "below 0")?;
            }
            _ => {
                return at697.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_memory_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "plugged_mib"), at, "missing field plugged_mib")?;
    refuse(
        missing(v, "reclaim_ranges"),
        at,
        "missing field reclaim_ranges",
    )?;
    for (k698, x699) in v.as_object().into_iter().flatten() {
        let at700 = &At::Key(at, k698);
        match k698.as_str() {
            "plugged_mib" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
                refuse(below(x699, 0), at700, "below 0")?;
            }
            "reclaim_ranges" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
                refuse(below(x699, 0), at700, "below 0")?;
            }
            _ => {
                return at700.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_vcpus_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    for (k701, x702) in v.as_object().into_iter().flatten() {
        let at703 = &At::Key(at, k701);
        match k701.as_str() {
            "count" => {
                refuse(!(is_integer(x702)), at703, "not integer")?;
                refuse(below(x702, 1), at703, "below 1")?;
                refuse(above(x702, 32), at703, "above 32")?;
            }
            _ => {
                return at703.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_vcpus_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "online"), at, "missing field online")?;
    refuse(missing(v, "possible"), at, "missing field possible")?;
    for (k704, x705) in v.as_object().into_iter().flatten() {
        let at706 = &At::Key(at, k704);
        match k704.as_str() {
            "online" => {
                refuse(!(is_integer(x705)), at706, "not integer")?;
                refuse(below(x705, 1), at706, "below 1")?;
            }
            "possible" => {
                refuse(!(is_integer(x705)), at706, "not integer")?;
                refuse(below(x705, 1), at706, "below 1")?;
            }
            _ => {
                return at706.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_start_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "readiness"), at, "missing field readiness")?;
    for (k707, x708) in v.as_object().into_iter().flatten() {
        let at709 = &At::Key(at, k707);
        match k707.as_str() {
            "command" => {
                check_exec_request(x708, at709)?;
            }
            "readiness" => {
                check_application_readiness(x708, at709)?;
            }
            "stop" => {
                check_application_stop(x708, at709)?;
            }
            _ => {
                return at709.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_stream_offset(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stream"), at, "missing field stream")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    for (k710, x711) in v.as_object().into_iter().flatten() {
        let at712 = &At::Key(at, k710);
        match k710.as_str() {
            "stream" => {
                check_output_stream_name(x711, at712)?;
            }
            "offset" => {
                refuse(!(is_integer(x711)), at712, "not integer")?;
                refuse(below(x711, 0), at712, "below 0")?;
            }
            _ => {
                return at712.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_stream_replay(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stream"), at, "missing field stream")?;
    refuse(missing(v, "from"), at, "missing field from")?;
    refuse(missing(v, "to"), at, "missing field to")?;
    for (k713, x714) in v.as_object().into_iter().flatten() {
        let at715 = &At::Key(at, k713);
        match k713.as_str() {
            "stream" => {
                check_output_stream_name(x714, at715)?;
            }
            "from" => {
                refuse(!(is_integer(x714)), at715, "not integer")?;
                refuse(below(x714, 0), at715, "below 0")?;
            }
            "to" => {
                refuse(!(is_integer(x714)), at715, "not integer")?;
                refuse(below(x714, 0), at715, "below 0")?;
            }
            _ => {
                return at715.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_supervised_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "running"), at, "missing field running")?;
    refuse(missing(v, "restarts"), at, "missing field restarts")?;
    refuse(
        missing(v, "liveness_kills"),
        at,
        "missing field liveness_kills",
    )?;
    for (k716, x717) in v.as_object().into_iter().flatten() {
        let at718 = &At::Key(at, k716);
        match k716.as_str() {
            "name" => {
                refuse(!(x717.is_string()), at718, "not string")?;
                refuse(chars_below(x717, 1), at718, "shorter than 1 characters")?;
                refuse(chars_above(x717, 128), at718, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x717.is_boolean()), at718, "not boolean")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x717)), at718, "not integer")?;
                refuse(below(x717, 1), at718, "below 1")?;
            }
            "restarts" => {
                refuse(!(is_integer(x717)), at718, "not integer")?;
                refuse(below(x717, 0), at718, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x717)), at718, "not integer")?;
                refuse(below(x717, 0), at718, "below 0")?;
            }
            "last_end" => {
                check_supervised_end(x717, at718)?;
            }
            _ => {
                return at718.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_supervised_end(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    refuse(missing(v, "oom_killed"), at, "missing field oom_killed")?;
    refuse(missing(v, "liveness"), at, "missing field liveness")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    for (k719, x720) in v.as_object().into_iter().flatten() {
        let at721 = &At::Key(at, k719);
        match k719.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x720)), at721, "not integer")?;
                refuse(below(x720, -1), at721, "below -1")?;
                refuse(above(x720, 255), at721, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x720.is_boolean()), at721, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x720.is_boolean()), at721, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x720)), at721, "not integer")?;
                refuse(below(x720, 0), at721, "below 0")?;
            }
            _ => {
                return at721.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_supervision(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k722, x723) in v.as_object().into_iter().flatten() {
        let at724 = &At::Key(at, k722);
        match k722.as_str() {
            "liveness" => {
                check_liveness(x723, at724)?;
            }
            "restart" => {
                check_restart_policy(x723, at724)?;
            }
            _ => {
                return at724.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_liveness_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k725, x726) in v.as_object().into_iter().flatten() {
        let at727 = &At::Key(at, k725);
        match k725.as_str() {
            "kind" => {
                refuse(!(x726.is_string()), at727, "not string")?;
                refuse(
                    !(matches!(x726.as_str(), Some("tcp"))),
                    at727,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
                refuse(below(x726, 1), at727, "below 1")?;
                refuse(above(x726, 65535), at727, "above 65535")?;
            }
            _ => {
                return at727.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_thaw_guest_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    for (k728, x729) in v.as_object().into_iter().flatten() {
        let at730 = &At::Key(at, k728);
        match k728.as_str() {
            "generation" => {
                refuse(!(is_integer(x729)), at730, "not integer")?;
                refuse(below(x729, 1), at730, "below 1")?;
            }
            _ => {
                return at730.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_thaw_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "thawed"), at, "missing field thawed")?;
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "thawed" => {
                refuse(!(x732.is_array()), at733, "not array")?;
                refuse(items_above(x732, 64), at733, "more than 64 items")?;
                for (i, x734) in x732.as_array().into_iter().flatten().enumerate() {
                    let at735 = &At::Index(at733, i);
                    refuse(!(x734.is_string()), at735, "not string")?;
                }
            }
            _ => {
                return at733.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_guest_mount(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    for (k736, x737) in v.as_object().into_iter().flatten() {
        let at738 = &At::Key(at, k736);
        match k736.as_str() {
            "index" => {
                refuse(!(is_integer(x737)), at738, "not integer")?;
                refuse(below(x737, 0), at738, "below 0")?;
                refuse(above(x737, 23), at738, "above 23")?;
            }
            "path" => {
                refuse(!(x737.is_string()), at738, "not string")?;
                refuse(chars_below(x737, 2), at738, "shorter than 2 characters")?;
                refuse(
                    chars_above(x737, 4096),
                    at738,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_guest_mount_mode(x737, at738)?;
            }
            "toolkit" => {
                refuse(!(x737.is_string()), at738, "not string")?;
                refuse(
                    !fits(&RE_8, x737),
                    at738,
                    "does not match ^art1-[a-z0-9-]{1,120}$",
                )?;
            }
            _ => {
                return at738.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_guest_mount_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ro" | "rw"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_transfer_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("in_place" | "atomic"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_transfer_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("none" | "sha256"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_transfer_direction(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_upload_transfer(v, at).is_ok())
        + usize::from(check_download_transfer(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_transfer_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k739, x740) in v.as_object().into_iter().flatten() {
        let at741 = &At::Key(at, k739);
        match k739.as_str() {
            "bytes" => {
                refuse(!(is_integer(x740)), at741, "not integer")?;
                refuse(below(x740, 0), at741, "below 0")?;
            }
            "sha256" => {
                refuse(!(x740.is_string()), at741, "not string")?;
                refuse(!fits(&RE_7, x740), at741, "does not match ^[0-9a-f]{64}$")?;
            }
            _ => {
                return at741.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_block_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k742, x743) in v.as_object().into_iter().flatten() {
        let at744 = &At::Key(at, k742);
        match k742.as_str() {
            "generation" => {
                refuse(!(is_integer(x743)), at744, "not integer")?;
                refuse(below(x743, 1), at744, "below 1")?;
            }
            "name" => {
                refuse(!(x743.is_string()), at744, "not string")?;
                refuse(
                    !fits(&RE_3, x743),
                    at744,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            _ => {
                return at744.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k745, x746) in v.as_object().into_iter().flatten() {
        let at747 = &At::Key(at, k745);
        match k745.as_str() {
            "name" => {
                refuse(!(x746.is_string()), at747, "not string")?;
            }
            "device" => {
                refuse(!(x746.is_string()), at747, "not string")?;
            }
            _ => {
                return at747.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_filesystems_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k748, x749) in v.as_object().into_iter().flatten() {
        let at750 = &At::Key(at, k748);
        match k748.as_str() {
            "generation" => {
                refuse(!(is_integer(x749)), at750, "not integer")?;
                refuse(below(x749, 1), at750, "below 1")?;
            }
            "mounts" => {
                refuse(!(x749.is_array()), at750, "not array")?;
                refuse(items_below(x749, 1), at750, "fewer than 1 items")?;
                refuse(items_above(x749, 64), at750, "more than 64 items")?;
                refuse(!unique(x749), at750, "items repeat")?;
                for (i, x751) in x749.as_array().into_iter().flatten().enumerate() {
                    let at752 = &At::Index(at750, i);
                    check_virtio_fs_mount(x751, at752)?;
                }
            }
            _ => {
                return at750.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_filesystems_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tags"), at, "missing field tags")?;
    for (k753, x754) in v.as_object().into_iter().flatten() {
        let at755 = &At::Key(at, k753);
        match k753.as_str() {
            "tags" => {
                refuse(!(x754.is_array()), at755, "not array")?;
                refuse(items_above(x754, 64), at755, "more than 64 items")?;
                refuse(!unique(x754), at755, "items repeat")?;
                for (i, x756) in x754.as_array().into_iter().flatten().enumerate() {
                    let at757 = &At::Index(at755, i);
                    refuse(!(x756.is_string()), at757, "not string")?;
                }
            }
            _ => {
                return at755.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_nfs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k758, x759) in v.as_object().into_iter().flatten() {
        let at760 = &At::Key(at, k758);
        match k758.as_str() {
            "generation" => {
                refuse(!(is_integer(x759)), at760, "not integer")?;
                refuse(below(x759, 1), at760, "below 1")?;
            }
            "names" => {
                refuse(!(x759.is_array()), at760, "not array")?;
                refuse(items_below(x759, 1), at760, "fewer than 1 items")?;
                refuse(items_above(x759, 16), at760, "more than 16 items")?;
                for (i, x761) in x759.as_array().into_iter().flatten().enumerate() {
                    let at762 = &At::Index(at760, i);
                    refuse(!(x761.is_string()), at762, "not string")?;
                    refuse(
                        !fits(&RE_3, x761),
                        at762,
                        "does not match ^[A-Za-z0-9._-]{1,32}$",
                    )?;
                }
            }
            _ => {
                return at760.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_nfs_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k763, x764) in v.as_object().into_iter().flatten() {
        let at765 = &At::Key(at, k763);
        match k763.as_str() {
            "names" => {
                refuse(!(x764.is_array()), at765, "not array")?;
                for (i, x766) in x764.as_array().into_iter().flatten().enumerate() {
                    let at767 = &At::Index(at765, i);
                    refuse(!(x766.is_string()), at767, "not string")?;
                }
            }
            _ => {
                return at765.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_upload_opened(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    refuse(missing(v, "credit"), at, "missing field credit")?;
    for (k768, x769) in v.as_object().into_iter().flatten() {
        let at770 = &At::Key(at, k768);
        match k768.as_str() {
            "transfer_id" => {
                refuse(!(is_integer(x769)), at770, "not integer")?;
                refuse(below(x769, 1), at770, "below 1")?;
            }
            "offset" => {
                refuse(!(is_integer(x769)), at770, "not integer")?;
                refuse(below(x769, 0), at770, "below 0")?;
            }
            "credit" => {
                refuse(!(is_integer(x769)), at770, "not integer")?;
                refuse(below(x769, 0), at770, "below 0")?;
            }
            _ => {
                return at770.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_upload_transfer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k771, x772) in v.as_object().into_iter().flatten() {
        let at773 = &At::Key(at, k771);
        match k771.as_str() {
            "kind" => {
                refuse(!(x772.is_string()), at773, "not string")?;
                refuse(
                    !(matches!(x772.as_str(), Some("upload"))),
                    at773,
                    "not a value of the enumeration",
                )?;
            }
            "commit" => {
                check_transfer_commit(x772, at773)?;
            }
            "create" => {
                refuse(!(x772.is_boolean()), at773, "not boolean")?;
            }
            "truncate" => {
                refuse(!(x772.is_boolean()), at773, "not boolean")?;
            }
            "mode" => {
                refuse(!(is_integer(x772)), at773, "not integer")?;
                refuse(below(x772, 0), at773, "below 0")?;
                refuse(above(x772, 4095), at773, "above 4095")?;
            }
            _ => {
                return at773.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_virtio_fs_mount_m1(v: &Value, at: &At<'_>) -> R {
    refuse(
        !(matches!(v.as_str(), Some("." | ".."))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_virtio_fs_mount(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tag"), at, "missing field tag")?;
    refuse(missing(v, "mount_point"), at, "missing field mount_point")?;
    refuse(missing(v, "read_only"), at, "missing field read_only")?;
    for (k774, x775) in v.as_object().into_iter().flatten() {
        let at776 = &At::Key(at, k774);
        match k774.as_str() {
            "mount_point" => {
                refuse(!(x775.is_string()), at776, "not string")?;
                refuse(chars_below(x775, 2), at776, "shorter than 2 characters")?;
                refuse(
                    chars_above(x775, 4096),
                    at776,
                    "longer than 4096 characters",
                )?;
            }
            "read_only" => {
                refuse(!(x775.is_boolean()), at776, "not boolean")?;
            }
            "tag" => {
                refuse(!(x775.is_string()), at776, "not string")?;
                refuse(
                    check_virtio_fs_mount_m1(x775, at776).is_ok(),
                    at776,
                    "matches a schema it must not",
                )?;
                refuse(
                    !fits(&RE_9, x775),
                    at776,
                    "does not match ^[A-Za-z0-9._-]{1,36}$",
                )?;
            }
            _ => {
                return at776.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_wait_filesystem_devices_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(
        !(matches!(v.as_str(), Some("." | ".."))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_wait_filesystem_devices_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tags"), at, "missing field tags")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k777, x778) in v.as_object().into_iter().flatten() {
        let at779 = &At::Key(at, k777);
        match k777.as_str() {
            "tags" => {
                refuse(!(x778.is_array()), at779, "not array")?;
                refuse(items_below(x778, 1), at779, "fewer than 1 items")?;
                refuse(items_above(x778, 64), at779, "more than 64 items")?;
                refuse(!unique(x778), at779, "items repeat")?;
                for (i, x780) in x778.as_array().into_iter().flatten().enumerate() {
                    let at781 = &At::Index(at779, i);
                    refuse(!(x780.is_string()), at781, "not string")?;
                    refuse(
                        check_wait_filesystem_devices_request_m1(x780, at781).is_ok(),
                        at781,
                        "matches a schema it must not",
                    )?;
                    refuse(
                        !fits(&RE_9, x780),
                        at781,
                        "does not match ^[A-Za-z0-9._-]{1,36}$",
                    )?;
                }
            }
            "state" => {
                check_filesystem_device_state(x778, at779)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x778)), at779, "not integer")?;
                refuse(below(x778, 1), at779, "below 1")?;
                refuse(above(x778, 10000), at779, "above 10000")?;
            }
            _ => {
                return at779.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_wait_filesystem_devices_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tags"), at, "missing field tags")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k782, x783) in v.as_object().into_iter().flatten() {
        let at784 = &At::Key(at, k782);
        match k782.as_str() {
            "tags" => {
                refuse(!(x783.is_array()), at784, "not array")?;
                refuse(items_above(x783, 64), at784, "more than 64 items")?;
                refuse(!unique(x783), at784, "items repeat")?;
                for (i, x785) in x783.as_array().into_iter().flatten().enumerate() {
                    let at786 = &At::Index(at784, i);
                    refuse(!(x785.is_string()), at786, "not string")?;
                }
            }
            "state" => {
                check_filesystem_device_state(x783, at784)?;
            }
            _ => {
                return at784.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_watch_event_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("created" | "modified" | "removed" | "renamed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_workspace_commit_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    refuse(
        missing(v, "files_changed"),
        at,
        "missing field files_changed",
    )?;
    refuse(
        missing(v, "bytes_written"),
        at,
        "missing field bytes_written",
    )?;
    for (k787, x788) in v.as_object().into_iter().flatten() {
        let at789 = &At::Key(at, k787);
        match k787.as_str() {
            "bytes_written" => {
                refuse(!(is_integer(x788)), at789, "not integer")?;
                refuse(below(x788, 0), at789, "below 0")?;
            }
            "files_changed" => {
                refuse(!(is_integer(x788)), at789, "not integer")?;
                refuse(below(x788, 0), at789, "below 0")?;
            }
            "workspace_id" => {
                refuse(!(x788.is_string()), at789, "not string")?;
            }
            _ => {
                return at789.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "base_path"), at, "missing field base_path")?;
    for (k790, x791) in v.as_object().into_iter().flatten() {
        let at792 = &At::Key(at, k790);
        match k790.as_str() {
            "base_path" => {
                refuse(!(x791.is_string()), at792, "not string")?;
                refuse(chars_below(x791, 1), at792, "shorter than 1 characters")?;
            }
            "workspace_id" => {
                refuse(!(x791.is_string()), at792, "not string")?;
                refuse(
                    !fits(&RE_6, x791),
                    at792,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at792.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_create_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    for (k793, x794) in v.as_object().into_iter().flatten() {
        let at795 = &At::Key(at, k793);
        match k793.as_str() {
            "workspace_id" => {
                refuse(!(x794.is_string()), at795, "not string")?;
            }
            _ => {
                return at795.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_delete_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    for (k796, x797) in v.as_object().into_iter().flatten() {
        let at798 = &At::Key(at, k796);
        match k796.as_str() {
            "deleted" => {
                refuse(!(x797.is_boolean()), at798, "not boolean")?;
            }
            _ => {
                return at798.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_diff_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k799, x800) in v.as_object().into_iter().flatten() {
        let at801 = &At::Key(at, k799);
        match k799.as_str() {
            "bytes" => {
                refuse(!(is_integer(x800)), at801, "not integer")?;
                refuse(below(x800, 0), at801, "below 0")?;
            }
            "workspace_id" => {
                refuse(!(x800.is_string()), at801, "not string")?;
            }
            _ => {
                return at801.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    for (k802, x803) in v.as_object().into_iter().flatten() {
        let at804 = &At::Key(at, k802);
        match k802.as_str() {
            "workspace_id" => {
                refuse(!(x803.is_string()), at804, "not string")?;
                refuse(
                    !fits(&RE_6, x803),
                    at804,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at804.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_write_back_block_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k805, x806) in v.as_object().into_iter().flatten() {
        let at807 = &At::Key(at, k805);
        match k805.as_str() {
            "name" => {
                refuse(!(x806.is_string()), at807, "not string")?;
                refuse(
                    !fits(&RE_3, x806),
                    at807,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            _ => {
                return at807.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_write_back_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k808, x809) in v.as_object().into_iter().flatten() {
        let at810 = &At::Key(at, k808);
        match k808.as_str() {
            "name" => {
                refuse(!(x809.is_string()), at810, "not string")?;
            }
            _ => {
                return at810.fail("unknown field");
            }
        }
    }
    Ok(())
}

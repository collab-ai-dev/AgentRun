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
        "SessionInputPayload" => check_session_input_payload,
        "SessionInputRequest" => check_session_input_request,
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
    "SessionInputPayload",
    "SessionInputRequest",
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

impl Validated for models::SessionInputPayload {
    const NAME: &'static str = "SessionInputPayload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_session_input_payload(value, &At::Root)
    }
}

impl Validated for models::SessionInputRequest {
    const NAME: &'static str = "SessionInputRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_session_input_request(value, &At::Root)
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
static RE_7: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^art1-[a-z0-9-]{1,120}$").ok());
static RE_8: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").ok());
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
                    !(matches!(x107.as_str(), Some("session_input"))),
                    at108,
                    "not \"session_input\"",
                )?;
            }
            "payload" => {
                check_session_input_payload(x107, at108)?;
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
                    !(matches!(x110.as_str(), Some("resize_pty"))),
                    at111,
                    "not \"resize_pty\"",
                )?;
            }
            "payload" => {
                check_resize_pty_payload(x110, at111)?;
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
                    !(matches!(x113.as_str(), Some("close_session"))),
                    at114,
                    "not \"close_session\"",
                )?;
            }
            "payload" => {
                check_close_session_payload(x113, at114)?;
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
                    !(matches!(x116.as_str(), Some("attach"))),
                    at117,
                    "not \"attach\"",
                )?;
            }
            "payload" => {
                check_attach_request(x116, at117)?;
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
                    !(matches!(x119.as_str(), Some("open_transfer"))),
                    at120,
                    "not \"open_transfer\"",
                )?;
            }
            "payload" => {
                check_open_transfer_request(x119, at120)?;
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
                    !(matches!(x122.as_str(), Some("stat_file"))),
                    at123,
                    "not \"stat_file\"",
                )?;
            }
            "payload" => {
                check_file_stat_request(x122, at123)?;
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
                    !(matches!(x125.as_str(), Some("watch_files"))),
                    at126,
                    "not \"watch_files\"",
                )?;
            }
            "payload" => {
                check_file_watch_request(x125, at126)?;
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
                    !(matches!(x128.as_str(), Some("create_workspace"))),
                    at129,
                    "not \"create_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_create_request(x128, at129)?;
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
                    !(matches!(x131.as_str(), Some("diff_workspace"))),
                    at132,
                    "not \"diff_workspace\"",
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
                    !(matches!(x134.as_str(), Some("commit_workspace"))),
                    at135,
                    "not \"commit_workspace\"",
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

fn check_agent_request_m45(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k136, x137) in v.as_object().into_iter().flatten() {
        let at138 = &At::Key(at, k136);
        match k136.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x137.as_str(), Some("delete_workspace"))),
                    at138,
                    "not \"delete_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_request(x137, at138)?;
            }
            _ => {
                return at138.fail("unknown field");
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
        + usize::from(check_agent_request_m44(v, at).is_ok())
        + usize::from(check_agent_request_m45(v, at).is_ok());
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
    for (k139, x140) in v.as_object().into_iter().flatten() {
        let at141 = &At::Key(at, k139);
        match k139.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x140.as_str(), Some("alive"))),
                    at141,
                    "not \"alive\"",
                )?;
            }
            _ => {
                return at141.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k142, x143) in v.as_object().into_iter().flatten() {
        let at144 = &At::Key(at, k142);
        match k142.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x143.as_str(), Some("service_bootstrapped"))),
                    at144,
                    "not \"service_bootstrapped\"",
                )?;
            }
            "payload" => {
                check_service_bootstrapped(x143, at144)?;
            }
            _ => {
                return at144.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k145, x146) in v.as_object().into_iter().flatten() {
        let at147 = &At::Key(at, k145);
        match k145.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x146.as_str(), Some("service_resumed"))),
                    at147,
                    "not \"service_resumed\"",
                )?;
            }
            "payload" => {
                check_service_resumed(x146, at147)?;
            }
            _ => {
                return at147.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k148, x149) in v.as_object().into_iter().flatten() {
        let at150 = &At::Key(at, k148);
        match k148.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x149.as_str(), Some("metrics"))),
                    at150,
                    "not \"metrics\"",
                )?;
            }
            "payload" => {
                check_metrics_response(x149, at150)?;
            }
            _ => {
                return at150.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k151, x152) in v.as_object().into_iter().flatten() {
        let at153 = &At::Key(at, k151);
        match k151.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x152.as_str(), Some("diagnostics"))),
                    at153,
                    "not \"diagnostics\"",
                )?;
            }
            "payload" => {
                check_get_diagnostics_response(x152, at153)?;
            }
            _ => {
                return at153.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m6(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k154, x155) in v.as_object().into_iter().flatten() {
        let at156 = &At::Key(at, k154);
        match k154.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x155.as_str(), Some("sentry_dumps"))),
                    at156,
                    "not \"sentry_dumps\"",
                )?;
            }
            "payload" => {
                check_get_sentry_dumps_response(x155, at156)?;
            }
            _ => {
                return at156.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m7(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k157, x158) in v.as_object().into_iter().flatten() {
        let at159 = &At::Key(at, k157);
        match k157.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x158.as_str(), Some("memory_guard_set"))),
                    at159,
                    "not \"memory_guard_set\"",
                )?;
            }
            _ => {
                return at159.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m8(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k160, x161) in v.as_object().into_iter().flatten() {
        let at162 = &At::Key(at, k160);
        match k160.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x161.as_str(), Some("filesystems_mounted"))),
                    at162,
                    "not \"filesystems_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_filesystems_response(x161, at162)?;
            }
            _ => {
                return at162.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m9(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k163, x164) in v.as_object().into_iter().flatten() {
        let at165 = &At::Key(at, k163);
        match k163.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x164.as_str(), Some("filesystems_unmounted"))),
                    at165,
                    "not \"filesystems_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_filesystems_response(x164, at165)?;
            }
            _ => {
                return at165.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m10(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k166, x167) in v.as_object().into_iter().flatten() {
        let at168 = &At::Key(at, k166);
        match k166.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x167.as_str(), Some("block_mounted"))),
                    at168,
                    "not \"block_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_block_response(x167, at168)?;
            }
            _ => {
                return at168.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m11(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k169, x170) in v.as_object().into_iter().flatten() {
        let at171 = &At::Key(at, k169);
        match k169.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x170.as_str(), Some("block_unmounted"))),
                    at171,
                    "not \"block_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_block_response(x170, at171)?;
            }
            _ => {
                return at171.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m12(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k172, x173) in v.as_object().into_iter().flatten() {
        let at174 = &At::Key(at, k172);
        match k172.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x173.as_str(), Some("block_written_back"))),
                    at174,
                    "not \"block_written_back\"",
                )?;
            }
            "payload" => {
                check_write_back_block_response(x173, at174)?;
            }
            _ => {
                return at174.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m13(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k175, x176) in v.as_object().into_iter().flatten() {
        let at177 = &At::Key(at, k175);
        match k175.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x176.as_str(), Some("nfs_mounted"))),
                    at177,
                    "not \"nfs_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_nfs_response(x176, at177)?;
            }
            _ => {
                return at177.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m14(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k178, x179) in v.as_object().into_iter().flatten() {
        let at180 = &At::Key(at, k178);
        match k178.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x179.as_str(), Some("nfs_unmounted"))),
                    at180,
                    "not \"nfs_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_nfs_response(x179, at180)?;
            }
            _ => {
                return at180.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m15(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k181, x182) in v.as_object().into_iter().flatten() {
        let at183 = &At::Key(at, k181);
        match k181.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x182.as_str(), Some("nfs_placeholders_placed"))),
                    at183,
                    "not \"nfs_placeholders_placed\"",
                )?;
            }
            "payload" => {
                check_place_nfs_placeholders_response(x182, at183)?;
            }
            _ => {
                return at183.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m16(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k184, x185) in v.as_object().into_iter().flatten() {
        let at186 = &At::Key(at, k184);
        match k184.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x185.as_str(), Some("toolkits_mounted"))),
                    at186,
                    "not \"toolkits_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_toolkits_response(x185, at186)?;
            }
            _ => {
                return at186.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m17(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x188.as_str(), Some("export_mounted"))),
                    at189,
                    "not \"export_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_export_response(x188, at189)?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m18(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x191.as_str(), Some("guest_reclaimed"))),
                    at192,
                    "not \"guest_reclaimed\"",
                )?;
            }
            "payload" => {
                check_reclaim_guest_response(x191, at192)?;
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m19(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x194.as_str(), Some("guest_quiesced"))),
                    at195,
                    "not \"guest_quiesced\"",
                )?;
            }
            "payload" => {
                check_quiesce_guest_response(x194, at195)?;
            }
            _ => {
                return at195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m20(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k196, x197) in v.as_object().into_iter().flatten() {
        let at198 = &At::Key(at, k196);
        match k196.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x197.as_str(), Some("guest_thawed"))),
                    at198,
                    "not \"guest_thawed\"",
                )?;
            }
            "payload" => {
                check_thaw_guest_response(x197, at198)?;
            }
            _ => {
                return at198.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m21(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k199, x200) in v.as_object().into_iter().flatten() {
        let at201 = &At::Key(at, k199);
        match k199.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x200.as_str(), Some("workload_held"))),
                    at201,
                    "not \"workload_held\"",
                )?;
            }
            "payload" => {
                check_hold_workload_response(x200, at201)?;
            }
            _ => {
                return at201.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m22(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k202, x203) in v.as_object().into_iter().flatten() {
        let at204 = &At::Key(at, k202);
        match k202.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x203.as_str(), Some("workload_released"))),
                    at204,
                    "not \"workload_released\"",
                )?;
            }
            "payload" => {
                check_release_workload_response(x203, at204)?;
            }
            _ => {
                return at204.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m23(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k205, x206) in v.as_object().into_iter().flatten() {
        let at207 = &At::Key(at, k205);
        match k205.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x206.as_str(), Some("online_vcpus_set"))),
                    at207,
                    "not \"online_vcpus_set\"",
                )?;
            }
            "payload" => {
                check_set_online_vcpus_response(x206, at207)?;
            }
            _ => {
                return at207.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m24(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k208, x209) in v.as_object().into_iter().flatten() {
        let at210 = &At::Key(at, k208);
        match k208.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x209.as_str(), Some("online_memory_set"))),
                    at210,
                    "not \"online_memory_set\"",
                )?;
            }
            "payload" => {
                check_set_online_memory_response(x209, at210)?;
            }
            _ => {
                return at210.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m25(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k211, x212) in v.as_object().into_iter().flatten() {
        let at213 = &At::Key(at, k211);
        match k211.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x212.as_str(), Some("filesystem_devices_ready"))),
                    at213,
                    "not \"filesystem_devices_ready\"",
                )?;
            }
            "payload" => {
                check_wait_filesystem_devices_response(x212, at213)?;
            }
            _ => {
                return at213.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m26(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k214, x215) in v.as_object().into_iter().flatten() {
        let at216 = &At::Key(at, k214);
        match k214.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x215.as_str(), Some("environment_set"))),
                    at216,
                    "not \"environment_set\"",
                )?;
            }
            "payload" => {
                check_environment_snapshot(x215, at216)?;
            }
            _ => {
                return at216.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m27(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x218.as_str(), Some("hooks_set"))),
                    at219,
                    "not \"hooks_set\"",
                )?;
            }
            _ => {
                return at219.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m28(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k220, x221) in v.as_object().into_iter().flatten() {
        let at222 = &At::Key(at, k220);
        match k220.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x221.as_str(), Some("metadata_served"))),
                    at222,
                    "not \"metadata_served\"",
                )?;
            }
            _ => {
                return at222.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m29(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x224.as_str(), Some("hook_ran"))),
                    at225,
                    "not \"hook_ran\"",
                )?;
            }
            "payload" => {
                check_run_hook_response(x224, at225)?;
            }
            _ => {
                return at225.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m30(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x227.as_str(), Some("application"))),
                    at228,
                    "not \"application\"",
                )?;
            }
            "payload" => {
                check_application_status(x227, at228)?;
            }
            _ => {
                return at228.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m31(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x230.as_str(), Some("exec_accepted"))),
                    at231,
                    "not \"exec_accepted\"",
                )?;
            }
            "payload" => {
                check_exec_accepted(x230, at231)?;
            }
            _ => {
                return at231.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m32(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x233.as_str(), Some("session_created"))),
                    at234,
                    "not \"session_created\"",
                )?;
            }
            "payload" => {
                check_create_session_response(x233, at234)?;
            }
            _ => {
                return at234.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m33(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x236.as_str(), Some("session_input_accepted"))),
                    at237,
                    "not \"session_input_accepted\"",
                )?;
            }
            _ => {
                return at237.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m34(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x239.as_str(), Some("pty_resized"))),
                    at240,
                    "not \"pty_resized\"",
                )?;
            }
            _ => {
                return at240.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m35(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x242.as_str(), Some("session_closed"))),
                    at243,
                    "not \"session_closed\"",
                )?;
            }
            "payload" => {
                check_close_session_response(x242, at243)?;
            }
            _ => {
                return at243.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m36(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x245.as_str(), Some("attached"))),
                    at246,
                    "not \"attached\"",
                )?;
            }
            "payload" => {
                check_attach_response(x245, at246)?;
            }
            _ => {
                return at246.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m37(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x248.as_str(), Some("upload_opened"))),
                    at249,
                    "not \"upload_opened\"",
                )?;
            }
            "payload" => {
                check_upload_opened(x248, at249)?;
            }
            _ => {
                return at249.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m38(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k250, x251) in v.as_object().into_iter().flatten() {
        let at252 = &At::Key(at, k250);
        match k250.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x251.as_str(), Some("download_opened"))),
                    at252,
                    "not \"download_opened\"",
                )?;
            }
            "payload" => {
                check_download_opened(x251, at252)?;
            }
            _ => {
                return at252.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m39(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x254.as_str(), Some("upload_completed"))),
                    at255,
                    "not \"upload_completed\"",
                )?;
            }
            "payload" => {
                check_transfer_result(x254, at255)?;
            }
            _ => {
                return at255.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m40(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x257.as_str(), Some("file_stat"))),
                    at258,
                    "not \"file_stat\"",
                )?;
            }
            "payload" => {
                check_file_stat_response(x257, at258)?;
            }
            _ => {
                return at258.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m41(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x260.as_str(), Some("file_watch_started"))),
                    at261,
                    "not \"file_watch_started\"",
                )?;
            }
            "payload" => {
                check_file_watch_response(x260, at261)?;
            }
            _ => {
                return at261.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m42(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x263.as_str(), Some("workspace_created"))),
                    at264,
                    "not \"workspace_created\"",
                )?;
            }
            "payload" => {
                check_workspace_create_response(x263, at264)?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m43(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x266.as_str(), Some("workspace_diff"))),
                    at267,
                    "not \"workspace_diff\"",
                )?;
            }
            "payload" => {
                check_workspace_diff_response(x266, at267)?;
            }
            _ => {
                return at267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m44(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x269.as_str(), Some("workspace_committed"))),
                    at270,
                    "not \"workspace_committed\"",
                )?;
            }
            "payload" => {
                check_workspace_commit_response(x269, at270)?;
            }
            _ => {
                return at270.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m45(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x272.as_str(), Some("workspace_deleted"))),
                    at273,
                    "not \"workspace_deleted\"",
                )?;
            }
            "payload" => {
                check_workspace_delete_response(x272, at273)?;
            }
            _ => {
                return at273.fail("unknown field");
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
    for (k274, x275) in v.as_object().into_iter().flatten() {
        let at276 = &At::Key(at, k274);
        match k274.as_str() {
            "probe" => {
                check_application_probe(x275, at276)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
                refuse(below(x275, 100), at276, "below 100")?;
                refuse(above(x275, 60000), at276, "above 60000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
                refuse(below(x275, 1000), at276, "below 1000")?;
                refuse(above(x275, 1800000), at276, "above 1800000")?;
            }
            _ => {
                return at276.fail("unknown field");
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
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "generation" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            "phase" => {
                check_application_phase(x278, at279)?;
            }
            "environment_epoch" => {
                refuse(!(x278.is_string()), at279, "not string")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            "failure" => {
                refuse(!(x278.is_string()), at279, "not string")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
            }
            "last_output" => {
                refuse(!(x278.is_string()), at279, "not string")?;
                refuse(
                    chars_above(x278, 1024),
                    at279,
                    "longer than 1024 characters",
                )?;
            }
            "operation_id" => {
                refuse(!(x278.is_string()), at279, "not string")?;
            }
            _ => {
                return at279.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "argv" => {
                refuse(!(x281.is_array()), at282, "not array")?;
                refuse(items_below(x281, 1), at282, "fewer than 1 items")?;
                refuse(items_above(x281, 256), at282, "more than 256 items")?;
                for (i, x283) in x281.as_array().into_iter().flatten().enumerate() {
                    let at284 = &At::Index(at282, i);
                    refuse(!(x283.is_string()), at284, "not string")?;
                    refuse(chars_below(x283, 1), at284, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x283, 4096),
                        at284,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 100), at282, "below 100")?;
                refuse(above(x281, 60000), at282, "above 60000")?;
            }
            _ => {
                return at282.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_attach_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    for (k285, x286) in v.as_object().into_iter().flatten() {
        let at287 = &At::Key(at, k285);
        match k285.as_str() {
            "kind" => {
                check_process_kind(x286, at287)?;
            }
            "id" => {
                refuse(!(is_integer(x286)), at287, "not integer")?;
                refuse(below(x286, 1), at287, "below 1")?;
            }
            "output" => {
                refuse(!(x286.is_array()), at287, "not array")?;
                refuse(items_above(x286, 3), at287, "more than 3 items")?;
                for (i, x288) in x286.as_array().into_iter().flatten().enumerate() {
                    let at289 = &At::Index(at287, i);
                    check_stream_offset(x288, at289)?;
                }
            }
            _ => {
                return at287.fail("unknown field");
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
    for (k290, x291) in v.as_object().into_iter().flatten() {
        let at292 = &At::Key(at, k290);
        match k290.as_str() {
            "kind" => {
                check_process_kind(x291, at292)?;
            }
            "id" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 1), at292, "below 1")?;
            }
            "output" => {
                refuse(!(x291.is_array()), at292, "not array")?;
                refuse(items_above(x291, 3), at292, "more than 3 items")?;
                for (i, x293) in x291.as_array().into_iter().flatten().enumerate() {
                    let at294 = &At::Index(at292, i);
                    check_stream_replay(x293, at294)?;
                }
            }
            "input_offset" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 0), at292, "below 0")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, -1), at292, "below -1")?;
                refuse(above(x291, 4294967295), at292, "above 4294967295")?;
            }
            _ => {
                return at292.fail("unknown field");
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
    for (k295, x296) in v.as_object().into_iter().flatten() {
        let at297 = &At::Key(at, k295);
        match k295.as_str() {
            "owner" => {
                refuse(!(x296.is_string()), at297, "not string")?;
                refuse(chars_below(x296, 1), at297, "shorter than 1 characters")?;
                refuse(chars_above(x296, 32), at297, "longer than 32 characters")?;
            }
            "mode" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
                refuse(above(x296, 4095), at297, "above 4095")?;
            }
            _ => {
                return at297.fail("unknown field");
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
    for (k298, x299) in v.as_object().into_iter().flatten() {
        let at300 = &At::Key(at, k298);
        match k298.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x299)), at300, "not integer")?;
                refuse(below(x299, 0), at300, "below 0")?;
            }
            "ready_uptime_us" => {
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

fn check_close_session_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    for (k301, x302) in v.as_object().into_iter().flatten() {
        let at303 = &At::Key(at, k301);
        match k301.as_str() {
            "session_id" => {
                refuse(!(is_integer(x302)), at303, "not integer")?;
                refuse(below(x302, 0), at303, "below 0")?;
            }
            _ => {
                return at303.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_close_session_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "closed"), at, "missing field closed")?;
    for (k304, x305) in v.as_object().into_iter().flatten() {
        let at306 = &At::Key(at, k304);
        match k304.as_str() {
            "closed" => {
                refuse(!(x305.is_boolean()), at306, "not boolean")?;
            }
            _ => {
                return at306.fail("unknown field");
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
    for (k307, x308) in v.as_object().into_iter().flatten() {
        let at309 = &At::Key(at, k307);
        match k307.as_str() {
            "argv" => {
                refuse(!(x308.is_array()), at309, "not array")?;
                refuse(items_below(x308, 1), at309, "fewer than 1 items")?;
                for (i, x310) in x308.as_array().into_iter().flatten().enumerate() {
                    let at311 = &At::Index(at309, i);
                    refuse(!(x310.is_string()), at311, "not string")?;
                }
            }
            "columns" => {
                refuse(!(is_integer(x308)), at309, "not integer")?;
                refuse(below(x308, 1), at309, "below 1")?;
                refuse(above(x308, 65535), at309, "above 65535")?;
            }
            "cwd" => {
                refuse(!(x308.is_string()), at309, "not string")?;
                refuse(chars_below(x308, 1), at309, "shorter than 1 characters")?;
            }
            "env" => {
                refuse(!(x308.is_object()), at309, "not object")?;
                for (k312, x313) in x308.as_object().into_iter().flatten() {
                    let at314 = &At::Key(at309, k312);
                    refuse(!(x313.is_string()), at314, "not string")?;
                }
            }
            "kind" => {
                check_session_kind(x308, at309)?;
            }
            "rows" => {
                refuse(!(is_integer(x308)), at309, "not integer")?;
                refuse(below(x308, 1), at309, "below 1")?;
                refuse(above(x308, 65535), at309, "above 65535")?;
            }
            "run_as" => {
                check_run_as(x308, at309)?;
            }
            "confinement" => {
                check_confinement(x308, at309)?;
            }
            _ => {
                return at309.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_create_session_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k315, x316) in v.as_object().into_iter().flatten() {
        let at317 = &At::Key(at, k315);
        match k315.as_str() {
            "kind" => {
                check_session_kind(x316, at317)?;
            }
            "session_id" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 1), at317, "below 1")?;
            }
            _ => {
                return at317.fail("unknown field");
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
    for (k318, x319) in v.as_object().into_iter().flatten() {
        let at320 = &At::Key(at, k318);
        match k318.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
                refuse(above(x319, 1000), at320, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
                refuse(above(x319, 1000), at320, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
                refuse(above(x319, 1000), at320, "above 1000")?;
            }
            _ => {
                return at320.fail("unknown field");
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
    for (k321, x322) in v.as_object().into_iter().flatten() {
        let at323 = &At::Key(at, k321);
        match k321.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "rescued" => {
                refuse(!(x322.is_boolean()), at323, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x322.is_boolean()), at323, "not boolean")?;
            }
            _ => {
                return at323.fail("unknown field");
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
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "anon_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "total_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            _ => {
                return at326.fail("unknown field");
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
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "pid" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "state" => {
                refuse(!(x328.is_string()), at329, "not string")?;
                refuse(chars_above(x328, 1), at329, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x328.is_string()), at329, "not string")?;
                refuse(chars_above(x328, 64), at329, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, -1000), at329, "below -1000")?;
                refuse(above(x328, 1000), at329, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x328.is_string()), at329, "not string")?;
                refuse(chars_above(x328, 256), at329, "longer than 256 characters")?;
            }
            _ => {
                return at329.fail("unknown field");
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
    for (k330, x331) in v.as_object().into_iter().flatten() {
        let at332 = &At::Key(at, k330);
        match k330.as_str() {
            "seq" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "trigger" => {
                check_diagnostic_trigger(x331, at332)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "truncated" => {
                refuse(!(x331.is_boolean()), at332, "not boolean")?;
            }
            "cpu" => {
                check_diagnostic_cpu(x331, at332)?;
            }
            "memory" => {
                check_diagnostic_memory(x331, at332)?;
            }
            "workload" => {
                check_diagnostic_workload(x331, at332)?;
            }
            "guard" => {
                check_diagnostic_guard(x331, at332)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "top" => {
                refuse(!(x331.is_array()), at332, "not array")?;
                refuse(items_above(x331, 64), at332, "more than 64 items")?;
                for (i, x333) in x331.as_array().into_iter().flatten().enumerate() {
                    let at334 = &At::Index(at332, i);
                    check_diagnostic_process(x333, at334)?;
                }
            }
            "kills" => {
                refuse(!(x331.is_array()), at332, "not array")?;
                refuse(items_above(x331, 32), at332, "more than 32 items")?;
                for (i, x335) in x331.as_array().into_iter().flatten().enumerate() {
                    let at336 = &At::Index(at332, i);
                    check_oom_kill(x335, at336)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x331.is_array()), at332, "not array")?;
                refuse(items_above(x331, 32), at332, "more than 32 items")?;
                for (i, x337) in x331.as_array().into_iter().flatten().enumerate() {
                    let at338 = &At::Index(at332, i);
                    refuse(!(x337.is_string()), at338, "not string")?;
                    refuse(chars_above(x337, 256), at338, "longer than 256 characters")?;
                }
            }
            _ => {
                return at332.fail("unknown field");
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
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "anon_bytes" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "current_bytes" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "shmem_bytes" => {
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

fn check_download_opened(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    refuse(missing(v, "size"), at, "missing field size")?;
    for (k342, x343) in v.as_object().into_iter().flatten() {
        let at344 = &At::Key(at, k342);
        match k342.as_str() {
            "transfer_id" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
                refuse(below(x343, 1), at344, "below 1")?;
            }
            "offset" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
                refuse(below(x343, 0), at344, "below 0")?;
            }
            "size" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
                refuse(below(x343, 0), at344, "below 0")?;
            }
            _ => {
                return at344.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_download_transfer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "window"), at, "missing field window")?;
    for (k345, x346) in v.as_object().into_iter().flatten() {
        let at347 = &At::Key(at, k345);
        match k345.as_str() {
            "kind" => {
                refuse(!(x346.is_string()), at347, "not string")?;
                refuse(
                    !(matches!(x346.as_str(), Some("download"))),
                    at347,
                    "not a value of the enumeration",
                )?;
            }
            "offset" => {
                refuse(!(is_integer(x346)), at347, "not integer")?;
                refuse(below(x346, 0), at347, "below 0")?;
            }
            "length" => {
                refuse(!(is_integer(x346)), at347, "not integer")?;
                refuse(below(x346, 1), at347, "below 1")?;
            }
            "window" => {
                refuse(!(is_integer(x346)), at347, "not integer")?;
                refuse(below(x346, 1), at347, "below 1")?;
            }
            _ => {
                return at347.fail("unknown field");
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
    for (k348, x349) in v.as_object().into_iter().flatten() {
        let at350 = &At::Key(at, k348);
        match k348.as_str() {
            "epoch" => {
                refuse(!(x349.is_string()), at350, "not string")?;
                refuse(!fits(&RE_1, x349), at350, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x349)), at350, "not integer")?;
                refuse(below(x349, 0), at350, "below 0")?;
            }
            "env" => {
                refuse(!(x349.is_object()), at350, "not object")?;
                refuse(fields_above(x349, 128), at350, "more than 128 fields")?;
                for (k351, x352) in x349.as_object().into_iter().flatten() {
                    let at353 = &At::Key(at350, k351);
                    refuse(!(x352.is_string()), at353, "not string")?;
                    refuse(
                        chars_above(x352, 32768),
                        at353,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x349)), at350, "not integer")?;
                refuse(below(x349, 0), at350, "below 0")?;
                refuse(above(x349, 4294967294), at350, "above 4294967294")?;
            }
            _ => {
                return at350.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exchange_marks(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hello_us"), at, "missing field hello_us")?;
    refuse(missing(v, "ready_us"), at, "missing field ready_us")?;
    for (k354, x355) in v.as_object().into_iter().flatten() {
        let at356 = &At::Key(at, k354);
        match k354.as_str() {
            "accepted_uptime_us" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "hello_us" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "ready_us" => {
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

fn check_exec_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "started"), at, "missing field started")?;
    for (k357, x358) in v.as_object().into_iter().flatten() {
        let at359 = &At::Key(at, k357);
        match k357.as_str() {
            "started" => {
                refuse(!(x358.is_boolean()), at359, "not boolean")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x358)), at359, "not integer")?;
                refuse(below(x358, 1), at359, "below 1")?;
            }
            _ => {
                return at359.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_hook_action(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k360, x361) in v.as_object().into_iter().flatten() {
        let at362 = &At::Key(at, k360);
        match k360.as_str() {
            "kind" => {
                refuse(!(x361.is_string()), at362, "not string")?;
                refuse(
                    !(matches!(x361.as_str(), Some("exec"))),
                    at362,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x361.is_array()), at362, "not array")?;
                refuse(items_below(x361, 1), at362, "fewer than 1 items")?;
                refuse(items_above(x361, 256), at362, "more than 256 items")?;
                for (i, x363) in x361.as_array().into_iter().flatten().enumerate() {
                    let at364 = &At::Index(at362, i);
                    refuse(!(x363.is_string()), at364, "not string")?;
                    refuse(chars_below(x363, 1), at364, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x363, 4096),
                        at364,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at362.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k365, x366) in v.as_object().into_iter().flatten() {
        let at367 = &At::Key(at, k365);
        match k365.as_str() {
            "argv" => {
                refuse(!(x366.is_array()), at367, "not array")?;
                refuse(items_below(x366, 1), at367, "fewer than 1 items")?;
                for (i, x368) in x366.as_array().into_iter().flatten().enumerate() {
                    let at369 = &At::Index(at367, i);
                    refuse(!(x368.is_string()), at369, "not string")?;
                }
            }
            "cwd" => {
                refuse(!(x366.is_string()), at367, "not string")?;
                refuse(chars_below(x366, 1), at367, "shorter than 1 characters")?;
            }
            "env" => {
                refuse(!(x366.is_object()), at367, "not object")?;
                for (k370, x371) in x366.as_object().into_iter().flatten() {
                    let at372 = &At::Key(at367, k370);
                    refuse(!(x371.is_string()), at372, "not string")?;
                }
            }
            "run_as" => {
                check_run_as(x366, at367)?;
            }
            "confinement" => {
                check_confinement(x366, at367)?;
            }
            "name" => {
                refuse(!(x366.is_string()), at367, "not string")?;
                refuse(chars_below(x366, 1), at367, "shorter than 1 characters")?;
                refuse(chars_above(x366, 128), at367, "longer than 128 characters")?;
            }
            "supervision" => {
                check_supervision(x366, at367)?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x366)), at367, "not integer")?;
                refuse(below(x366, -1000), at367, "below -1000")?;
                refuse(above(x366, 1000), at367, "above 1000")?;
            }
            _ => {
                return at367.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "execution_id" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, -1), at375, "below -1")?;
                refuse(above(x374, 4294967295), at375, "above 4294967295")?;
            }
            "setup_error" => {
                refuse(!(x374.is_string()), at375, "not string")?;
            }
            "oom_killed" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            _ => {
                return at375.fail("unknown field");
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
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "follow_symlinks" => {
                refuse(!(x377.is_boolean()), at378, "not boolean")?;
            }
            "path" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(chars_below(x377, 1), at378, "shorter than 1 characters")?;
            }
            _ => {
                return at378.fail("unknown field");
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
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "kind" => {
                check_file_kind(x380, at381)?;
            }
            "mode" => {
                let matched = usize::from(check_file_stat_response_m1(x380, at381).is_ok())
                    + usize::from(x380.is_null());
                refuse(
                    matched != 1,
                    at381,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "modified_unix_nanos" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 0), at381, "below 0")?;
            }
            "path" => {
                refuse(!(x380.is_string()), at381, "not string")?;
            }
            "size" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 0), at381, "below 0")?;
            }
            "windows_attributes" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 0), at381, "below 0")?;
            }
            _ => {
                return at381.fail("unknown field");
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
    for (k382, x383) in v.as_object().into_iter().flatten() {
        let at384 = &At::Key(at, k382);
        match k382.as_str() {
            "kind" => {
                check_watch_event_kind(x383, at384)?;
            }
            "path" => {
                refuse(!(x383.is_string()), at384, "not string")?;
            }
            "watch_id" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
                refuse(below(x383, 1), at384, "below 1")?;
            }
            _ => {
                return at384.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_watch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k385, x386) in v.as_object().into_iter().flatten() {
        let at387 = &At::Key(at, k385);
        match k385.as_str() {
            "path" => {
                refuse(!(x386.is_string()), at387, "not string")?;
                refuse(chars_below(x386, 1), at387, "shorter than 1 characters")?;
            }
            "recursive" => {
                refuse(!(x386.is_boolean()), at387, "not boolean")?;
            }
            _ => {
                return at387.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_watch_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "watch_id"), at, "missing field watch_id")?;
    for (k388, x389) in v.as_object().into_iter().flatten() {
        let at390 = &At::Key(at, k388);
        match k388.as_str() {
            "watch_id" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 1), at390, "below 1")?;
            }
            _ => {
                return at390.fail("unknown field");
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
    for (k391, x392) in v.as_object().into_iter().flatten() {
        let at393 = &At::Key(at, k391);
        match k391.as_str() {
            "lease_ms" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 1000), at393, "below 1000")?;
                refuse(above(x392, 3600000), at393, "above 3600000")?;
            }
            "period_ms" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 1000), at393, "below 1000")?;
                refuse(above(x392, 60000), at393, "above 60000")?;
            }
            "top_n" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 1), at393, "below 1")?;
                refuse(above(x392, 32), at393, "above 32")?;
            }
            "include_cmdline" => {
                refuse(!(x392.is_boolean()), at393, "not boolean")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 0), at393, "below 0")?;
                refuse(above(x392, 100), at393, "above 100")?;
            }
            "ack_offer" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 0), at393, "below 0")?;
            }
            "sentry" => {
                refuse(!(x392.is_boolean()), at393, "not boolean")?;
            }
            _ => {
                return at393.fail("unknown field");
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
    for (k394, x395) in v.as_object().into_iter().flatten() {
        let at396 = &At::Key(at, k394);
        match k394.as_str() {
            "samples" => {
                refuse(!(x395.is_array()), at396, "not array")?;
                refuse(items_above(x395, 64), at396, "more than 64 items")?;
                for (i, x397) in x395.as_array().into_iter().flatten().enumerate() {
                    let at398 = &At::Index(at396, i);
                    check_diagnostic_sample(x397, at398)?;
                }
            }
            "overwritten" => {
                refuse(!(is_integer(x395)), at396, "not integer")?;
                refuse(below(x395, 0), at396, "below 0")?;
            }
            "offer" => {
                refuse(!(is_integer(x395)), at396, "not integer")?;
                refuse(below(x395, 0), at396, "below 0")?;
            }
            "sentries" => {
                refuse(!(x395.is_array()), at396, "not array")?;
                refuse(items_above(x395, 64), at396, "more than 64 items")?;
                for (i, x399) in x395.as_array().into_iter().flatten().enumerate() {
                    let at400 = &At::Index(at396, i);
                    check_sentry_diagnostics(x399, at400)?;
                }
            }
            _ => {
                return at396.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_get_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k401, x402) in v.as_object().into_iter().flatten() {
        let at403 = &At::Key(at, k401);
        match k401.as_str() {
            "containers" => {
                refuse(!(x402.is_array()), at403, "not array")?;
                refuse(items_above(x402, 64), at403, "more than 64 items")?;
                for (i, x404) in x402.as_array().into_iter().flatten().enumerate() {
                    let at405 = &At::Index(at403, i);
                    refuse(!(x404.is_string()), at405, "not string")?;
                    refuse(
                        chars_above(x404, 1024),
                        at405,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_get_sentry_dumps_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k406, x407) in v.as_object().into_iter().flatten() {
        let at408 = &At::Key(at, k406);
        match k406.as_str() {
            "sentries" => {
                refuse(!(x407.is_array()), at408, "not array")?;
                refuse(items_above(x407, 64), at408, "more than 64 items")?;
                for (i, x409) in x407.as_array().into_iter().flatten().enumerate() {
                    let at410 = &At::Index(at408, i);
                    check_sentry_diagnostics(x409, at410)?;
                }
            }
            _ => {
                return at408.fail("unknown field");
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
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "address" => {
                refuse(!(x412.is_string()), at413, "not string")?;
            }
            "prefix_len" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 0), at413, "below 0")?;
                refuse(above(x412, 128), at413, "above 128")?;
            }
            "gateway" => {
                refuse(!(x412.is_string()), at413, "not string")?;
            }
            _ => {
                return at413.fail("unknown field");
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
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "op" => {
                refuse(
                    !(matches!(x415.as_str(), Some("hello_ack"))),
                    at416,
                    "not \"hello_ack\"",
                )?;
            }
            "wire" => {
                check_agent_wire(x415, at416)?;
            }
            "agent" => {
                refuse(!(x415.is_string()), at416, "not string")?;
            }
            _ => {
                return at416.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "boot"), at, "missing field boot")?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k417, x418) in v.as_object().into_iter().flatten() {
        let at419 = &At::Key(at, k417);
        match k417.as_str() {
            "op" => {
                refuse(
                    !(matches!(x418.as_str(), Some("ready"))),
                    at419,
                    "not \"ready\"",
                )?;
            }
            "boot" => {
                check_boot_marks(x418, at419)?;
            }
            "rootfs" => {
                check_rootfs_state(x418, at419)?;
            }
            "exchange" => {
                check_exchange_marks(x418, at419)?;
            }
            "restored" => {
                refuse(!(x418.is_string()), at419, "not string")?;
            }
            "vm_generation_device" => {
                refuse(!(x418.is_boolean()), at419, "not boolean")?;
            }
            "hooks" => {
                check_hook_points(x418, at419)?;
            }
            _ => {
                return at419.fail("unknown field");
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
    for (k420, x421) in v.as_object().into_iter().flatten() {
        let at422 = &At::Key(at, k420);
        match k420.as_str() {
            "op" => {
                refuse(
                    !(matches!(x421.as_str(), Some("response"))),
                    at422,
                    "not \"response\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x421)), at422, "not integer")?;
                refuse(below(x421, 0), at422, "below 0")?;
            }
            "response" => {
                check_agent_response(x421, at422)?;
            }
            _ => {
                return at422.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    for (k423, x424) in v.as_object().into_iter().flatten() {
        let at425 = &At::Key(at, k423);
        match k423.as_str() {
            "op" => {
                refuse(
                    !(matches!(x424.as_str(), Some("response_data"))),
                    at425,
                    "not \"response_data\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x424)), at425, "not integer")?;
                refuse(below(x424, 0), at425, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x424)), at425, "not integer")?;
                refuse(below(x424, 0), at425, "below 0")?;
            }
            "data" => {
                refuse(!(x424.is_string()), at425, "not string")?;
            }
            _ => {
                return at425.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k426, x427) in v.as_object().into_iter().flatten() {
        let at428 = &At::Key(at, k426);
        match k426.as_str() {
            "op" => {
                refuse(
                    !(matches!(x427.as_str(), Some("stdout"))),
                    at428,
                    "not \"stdout\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x427)), at428, "not integer")?;
                refuse(below(x427, 0), at428, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x427)), at428, "not integer")?;
                refuse(below(x427, 0), at428, "below 0")?;
            }
            "data" => {
                refuse(!(x427.is_string()), at428, "not string")?;
            }
            _ => {
                return at428.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m6(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k429, x430) in v.as_object().into_iter().flatten() {
        let at431 = &At::Key(at, k429);
        match k429.as_str() {
            "op" => {
                refuse(
                    !(matches!(x430.as_str(), Some("stderr"))),
                    at431,
                    "not \"stderr\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 0), at431, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 0), at431, "below 0")?;
            }
            "data" => {
                refuse(!(x430.is_string()), at431, "not string")?;
            }
            _ => {
                return at431.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m7(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    for (k432, x433) in v.as_object().into_iter().flatten() {
        let at434 = &At::Key(at, k432);
        match k432.as_str() {
            "op" => {
                refuse(
                    !(matches!(x433.as_str(), Some("exit"))),
                    at434,
                    "not \"exit\"",
                )?;
            }
            "result" => {
                check_exec_result(x433, at434)?;
            }
            _ => {
                return at434.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m8(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "stream"), at, "missing field stream")?;
    for (k435, x436) in v.as_object().into_iter().flatten() {
        let at437 = &At::Key(at, k435);
        match k435.as_str() {
            "op" => {
                refuse(
                    !(matches!(x436.as_str(), Some("session_output"))),
                    at437,
                    "not \"session_output\"",
                )?;
            }
            "session_id" => {
                refuse(!(is_integer(x436)), at437, "not integer")?;
                refuse(below(x436, 0), at437, "below 0")?;
            }
            "stream" => {
                check_output_stream(x436, at437)?;
            }
            "offset" => {
                refuse(!(is_integer(x436)), at437, "not integer")?;
                refuse(below(x436, 0), at437, "below 0")?;
            }
            "data" => {
                refuse(!(x436.is_string()), at437, "not string")?;
            }
            _ => {
                return at437.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m9(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    for (k438, x439) in v.as_object().into_iter().flatten() {
        let at440 = &At::Key(at, k438);
        match k438.as_str() {
            "op" => {
                refuse(
                    !(matches!(x439.as_str(), Some("session_exit"))),
                    at440,
                    "not \"session_exit\"",
                )?;
            }
            "session_id" => {
                refuse(!(is_integer(x439)), at440, "not integer")?;
                refuse(below(x439, 0), at440, "below 0")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x439)), at440, "not integer")?;
            }
            "setup_error" => {
                refuse(!(x439.is_string()), at440, "not string")?;
            }
            "oom_killed" => {
                refuse(!(x439.is_boolean()), at440, "not boolean")?;
            }
            _ => {
                return at440.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m10(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "event"), at, "missing field event")?;
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "op" => {
                refuse(
                    !(matches!(x442.as_str(), Some("file_watch_event"))),
                    at443,
                    "not \"file_watch_event\"",
                )?;
            }
            "event" => {
                check_file_watch_event(x442, at443)?;
            }
            _ => {
                return at443.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m11(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "op" => {
                refuse(
                    !(matches!(x445.as_str(), Some("error"))),
                    at446,
                    "not \"error\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x445)), at446, "not integer")?;
                refuse(below(x445, 0), at446, "below 0")?;
            }
            "error" => {
                check_agent_error(x445, at446)?;
            }
            _ => {
                return at446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m12(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "accepted"), at, "missing field accepted")?;
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "op" => {
                refuse(
                    !(matches!(x448.as_str(), Some("input_refused"))),
                    at449,
                    "not \"input_refused\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x448)), at449, "not integer")?;
                refuse(below(x448, 0), at449, "below 0")?;
            }
            "accepted" => {
                refuse(!(is_integer(x448)), at449, "not integer")?;
                refuse(below(x448, 0), at449, "below 0")?;
            }
            _ => {
                return at449.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m13(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "op" => {
                refuse(
                    !(matches!(x451.as_str(), Some("transfer_ended"))),
                    at452,
                    "not \"transfer_ended\"",
                )?;
            }
            "transfer_id" => {
                refuse(!(is_integer(x451)), at452, "not integer")?;
                refuse(below(x451, 0), at452, "below 0")?;
            }
            "result" => {
                check_transfer_result(x451, at452)?;
            }
            _ => {
                return at452.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m14(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "op" => {
                refuse(
                    !(matches!(x454.as_str(), Some("transfer_failed"))),
                    at455,
                    "not \"transfer_failed\"",
                )?;
            }
            "transfer_id" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 0), at455, "below 0")?;
            }
            "error" => {
                check_agent_error(x454, at455)?;
            }
            _ => {
                return at455.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m15(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    for (k456, x457) in v.as_object().into_iter().flatten() {
        let at458 = &At::Key(at, k456);
        match k456.as_str() {
            "op" => {
                refuse(
                    !(matches!(x457.as_str(), Some("keepalive"))),
                    at458,
                    "not \"keepalive\"",
                )?;
            }
            _ => {
                return at458.fail("unknown field");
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
        + usize::from(check_guest_frame_m12(v, at).is_ok())
        + usize::from(check_guest_frame_m13(v, at).is_ok())
        + usize::from(check_guest_frame_m14(v, at).is_ok())
        + usize::from(check_guest_frame_m15(v, at).is_ok());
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
    for (k459, x460) in v.as_object().into_iter().flatten() {
        let at461 = &At::Key(at, k459);
        match k459.as_str() {
            "mtu" => {
                refuse(!(is_integer(x460)), at461, "not integer")?;
                refuse(below(x460, 1280), at461, "below 1280")?;
                refuse(above(x460, 65535), at461, "above 65535")?;
            }
            "gateway_mac" => {
                refuse(!(x460.is_string()), at461, "not string")?;
            }
            "ipv4" => {
                check_guest_address(x460, at461)?;
            }
            "ipv6" => {
                check_guest_address(x460, at461)?;
            }
            "dns" => {
                refuse(!(x460.is_string()), at461, "not string")?;
            }
            _ => {
                return at461.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hardened_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k462, x463) in v.as_object().into_iter().flatten() {
        let at464 = &At::Key(at, k462);
        match k462.as_str() {
            "kind" => {
                refuse(!(x463.is_string()), at464, "not string")?;
                refuse(
                    !(matches!(x463.as_str(), Some("hardened"))),
                    at464,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at464.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hello(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "wire"), at, "missing field wire")?;
    for (k465, x466) in v.as_object().into_iter().flatten() {
        let at467 = &At::Key(at, k465);
        match k465.as_str() {
            "wire" => {
                check_agent_wire(x466, at467)?;
            }
            "restore" => {
                check_restore_seed(x466, at467)?;
            }
            "reclaim_min_age_ms" => {
                refuse(!(is_integer(x466)), at467, "not integer")?;
                refuse(below(x466, 0), at467, "below 0")?;
            }
            _ => {
                return at467.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hold_workload_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "sync_paths"), at, "missing field sync_paths")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    for (k468, x469) in v.as_object().into_iter().flatten() {
        let at470 = &At::Key(at, k468);
        match k468.as_str() {
            "generation" => {
                refuse(!(is_integer(x469)), at470, "not integer")?;
                refuse(below(x469, 1), at470, "below 1")?;
            }
            "sync_paths" => {
                refuse(!(x469.is_array()), at470, "not array")?;
                refuse(items_above(x469, 64), at470, "more than 64 items")?;
                for (i, x471) in x469.as_array().into_iter().flatten().enumerate() {
                    let at472 = &At::Index(at470, i);
                    refuse(!(x471.is_string()), at472, "not string")?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x469)), at470, "not integer")?;
                refuse(below(x469, 1), at470, "below 1")?;
                refuse(above(x469, 600000), at470, "above 600000")?;
            }
            _ => {
                return at470.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hold_workload_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "synced"), at, "missing field synced")?;
    refuse(missing(v, "elapsed_ms"), at, "missing field elapsed_ms")?;
    for (k473, x474) in v.as_object().into_iter().flatten() {
        let at475 = &At::Key(at, k473);
        match k473.as_str() {
            "synced" => {
                refuse(!(x474.is_array()), at475, "not array")?;
                refuse(items_above(x474, 64), at475, "more than 64 items")?;
                for (i, x476) in x474.as_array().into_iter().flatten().enumerate() {
                    let at477 = &At::Index(at475, i);
                    refuse(!(x476.is_string()), at477, "not string")?;
                }
            }
            "elapsed_ms" => {
                refuse(!(is_integer(x474)), at475, "not integer")?;
                refuse(below(x474, 0), at475, "below 0")?;
            }
            _ => {
                return at475.fail("unknown field");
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
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "action" => {
                check_hook_action(x479, at480)?;
            }
            "mode" => {
                check_hook_mode(x479, at480)?;
            }
            "on_failure" => {
                check_hook_failure(x479, at480)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 100), at480, "below 100")?;
                refuse(above(x479, 600000), at480, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_expiry_hook_abort(x479, at480)?;
            }
            _ => {
                return at480.fail("unknown field");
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
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "before_checkpoint" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            _ => {
                return at483.fail("unknown field");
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
    for (k484, x485) in v.as_object().into_iter().flatten() {
        let at486 = &At::Key(at, k484);
        match k484.as_str() {
            "point" => {
                check_hook_point(x485, at486)?;
            }
            "reason" => {
                check_hook_reason(x485, at486)?;
            }
            "outcome" => {
                check_hook_outcome(x485, at486)?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            "duration_ms" => {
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

fn check_host_frame_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "wire"), at, "missing field wire")?;
    for (k487, x488) in v.as_object().into_iter().flatten() {
        let at489 = &At::Key(at, k487);
        match k487.as_str() {
            "op" => {
                refuse(
                    !(matches!(x488.as_str(), Some("hello"))),
                    at489,
                    "not \"hello\"",
                )?;
            }
            "wire" => {
                check_agent_wire(x488, at489)?;
            }
            "restore" => {
                check_restore_seed(x488, at489)?;
            }
            "reclaim_min_age_ms" => {
                refuse(!(is_integer(x488)), at489, "not integer")?;
                refuse(below(x488, 0), at489, "below 0")?;
            }
            _ => {
                return at489.fail("unknown field");
            }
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
    for (k490, x491) in v.as_object().into_iter().flatten() {
        let at492 = &At::Key(at, k490);
        match k490.as_str() {
            "op" => {
                refuse(
                    !(matches!(x491.as_str(), Some("request"))),
                    at492,
                    "not \"request\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x491)), at492, "not integer")?;
                refuse(below(x491, 0), at492, "below 0")?;
            }
            "idempotency_key" => {
                refuse(!(x491.is_string()), at492, "not string")?;
                refuse(chars_below(x491, 1), at492, "shorter than 1 characters")?;
                refuse(chars_above(x491, 128), at492, "longer than 128 characters")?;
            }
            "request" => {
                check_agent_request(x491, at492)?;
            }
            _ => {
                return at492.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k493, x494) in v.as_object().into_iter().flatten() {
        let at495 = &At::Key(at, k493);
        match k493.as_str() {
            "op" => {
                refuse(
                    !(matches!(x494.as_str(), Some("execution_input"))),
                    at495,
                    "not \"execution_input\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x494)), at495, "not integer")?;
                refuse(below(x494, 0), at495, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x494)), at495, "not integer")?;
                refuse(below(x494, 0), at495, "below 0")?;
            }
            "data" => {
                refuse(!(x494.is_string()), at495, "not string")?;
            }
            "eof" => {
                refuse(!(x494.is_boolean()), at495, "not boolean")?;
            }
            _ => {
                return at495.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k496, x497) in v.as_object().into_iter().flatten() {
        let at498 = &At::Key(at, k496);
        match k496.as_str() {
            "op" => {
                refuse(
                    !(matches!(x497.as_str(), Some("kill_execution"))),
                    at498,
                    "not \"kill_execution\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x497)), at498, "not integer")?;
                refuse(below(x497, 0), at498, "below 0")?;
            }
            "grace_ms" => {
                refuse(!(is_integer(x497)), at498, "not integer")?;
                refuse(below(x497, 0), at498, "below 0")?;
            }
            _ => {
                return at498.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    for (k499, x500) in v.as_object().into_iter().flatten() {
        let at501 = &At::Key(at, k499);
        match k499.as_str() {
            "op" => {
                refuse(
                    !(matches!(x500.as_str(), Some("keepalive"))),
                    at501,
                    "not \"keepalive\"",
                )?;
            }
            _ => {
                return at501.fail("unknown field");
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
    for (k502, x503) in v.as_object().into_iter().flatten() {
        let at504 = &At::Key(at, k502);
        match k502.as_str() {
            "kind" => {
                refuse(!(x503.is_string()), at504, "not string")?;
                refuse(
                    !(matches!(x503.as_str(), Some("http"))),
                    at504,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 1), at504, "below 1")?;
                refuse(above(x503, 65535), at504, "above 65535")?;
            }
            "path" => {
                refuse(!(x503.is_string()), at504, "not string")?;
                refuse(
                    chars_above(x503, 2048),
                    at504,
                    "longer than 2048 characters",
                )?;
                refuse(
                    !fits(&RE_2, x503),
                    at504,
                    "does not match ^/[\\x21-\\x7e]*$",
                )?;
            }
            _ => {
                return at504.fail("unknown field");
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
    for (k505, x506) in v.as_object().into_iter().flatten() {
        let at507 = &At::Key(at, k505);
        match k505.as_str() {
            "kind" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(
                    !(matches!(x506.as_str(), Some("http"))),
                    at507,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 1), at507, "below 1")?;
                refuse(above(x506, 65535), at507, "above 65535")?;
            }
            "path" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(
                    chars_above(x506, 2048),
                    at507,
                    "longer than 2048 characters",
                )?;
                refuse(
                    !fits(&RE_2, x506),
                    at507,
                    "does not match ^/[\\x21-\\x7e]*$",
                )?;
            }
            _ => {
                return at507.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kernel_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k508, x509) in v.as_object().into_iter().flatten() {
        let at510 = &At::Key(at, k508);
        match k508.as_str() {
            "kind" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(
                    !(matches!(x509.as_str(), Some("kernel"))),
                    at510,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at510.fail("unknown field");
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
    for (k511, x512) in v.as_object().into_iter().flatten() {
        let at513 = &At::Key(at, k511);
        match k511.as_str() {
            "probe" => {
                check_liveness_probe(x512, at513)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x512)), at513, "not integer")?;
                refuse(below(x512, 1000), at513, "below 1000")?;
                refuse(above(x512, 600000), at513, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x512)), at513, "not integer")?;
                refuse(below(x512, 100), at513, "below 100")?;
                refuse(above(x512, 60000), at513, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x512)), at513, "not integer")?;
                refuse(below(x512, 1), at513, "below 1")?;
                refuse(above(x512, 100), at513, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x512)), at513, "not integer")?;
                refuse(below(x512, 0), at513, "below 0")?;
                refuse(above(x512, 3600000), at513, "above 3600000")?;
            }
            _ => {
                return at513.fail("unknown field");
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
    for (k514, x515) in v.as_object().into_iter().flatten() {
        let at516 = &At::Key(at, k514);
        match k514.as_str() {
            "load1_milli" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "memory_scope" => {
                check_memory_metric_scope(x515, at516)?;
            }
            "process_count" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "uptime_us" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x515.is_array()), at516, "not array")?;
                refuse(items_above(x515, 32), at516, "more than 32 items")?;
                for (i, x517) in x515.as_array().into_iter().flatten().enumerate() {
                    let at518 = &At::Index(at516, i);
                    check_oom_kill(x517, at518)?;
                }
            }
            "supervised" => {
                refuse(!(x515.is_array()), at516, "not array")?;
                refuse(items_above(x515, 32), at516, "more than 32 items")?;
                for (i, x519) in x515.as_array().into_iter().flatten().enumerate() {
                    let at520 = &At::Index(at516, i);
                    check_supervised_command(x519, at520)?;
                }
            }
            "hooks" => {
                refuse(!(x515.is_array()), at516, "not array")?;
                refuse(items_above(x515, 2), at516, "more than 2 items")?;
                for (i, x521) in x515.as_array().into_iter().flatten().enumerate() {
                    let at522 = &At::Index(at516, i);
                    check_hook_run(x521, at522)?;
                }
            }
            _ => {
                return at516.fail("unknown field");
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
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "generation" => {
                refuse(!(is_integer(x524)), at525, "not integer")?;
                refuse(below(x524, 1), at525, "below 1")?;
            }
            "name" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(
                    !fits(&RE_3, x524),
                    at525,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            "device" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(
                    !fits(&RE_4, x524),
                    at525,
                    "does not match ^/dev/vd[a-z]{1,2}$",
                )?;
            }
            "guest_path" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(chars_below(x524, 2), at525, "shorter than 2 characters")?;
                refuse(
                    chars_above(x524, 4096),
                    at525,
                    "longer than 4096 characters",
                )?;
            }
            "fs" => {
                check_block_filesystem(x524, at525)?;
            }
            "root" => {
                check_block_root(x524, at525)?;
            }
            _ => {
                return at525.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    for (k526, x527) in v.as_object().into_iter().flatten() {
        let at528 = &At::Key(at, k526);
        match k526.as_str() {
            "name" => {
                refuse(!(x527.is_string()), at528, "not string")?;
            }
            "guest_path" => {
                refuse(!(x527.is_string()), at528, "not string")?;
            }
            _ => {
                return at528.fail("unknown field");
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
    for (k529, x530) in v.as_object().into_iter().flatten() {
        let at531 = &At::Key(at, k529);
        match k529.as_str() {
            "server" => {
                refuse(!(x530.is_string()), at531, "not string")?;
                refuse(chars_below(x530, 2), at531, "shorter than 2 characters")?;
                refuse(chars_above(x530, 45), at531, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x530)), at531, "not integer")?;
                refuse(below(x530, 1), at531, "below 1")?;
                refuse(above(x530, 65535), at531, "above 65535")?;
            }
            "path" => {
                refuse(!(x530.is_string()), at531, "not string")?;
                refuse(chars_below(x530, 2), at531, "shorter than 2 characters")?;
                refuse(
                    chars_above(x530, 4096),
                    at531,
                    "longer than 4096 characters",
                )?;
            }
            "name" => {
                refuse(!(x530.is_string()), at531, "not string")?;
                refuse(
                    !fits(&RE_5, x530),
                    at531,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            _ => {
                return at531.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_export_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k532, x533) in v.as_object().into_iter().flatten() {
        let at534 = &At::Key(at, k532);
        match k532.as_str() {
            "path" => {
                refuse(!(x533.is_string()), at534, "not string")?;
            }
            _ => {
                return at534.fail("unknown field");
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
    for (k535, x536) in v.as_object().into_iter().flatten() {
        let at537 = &At::Key(at, k535);
        match k535.as_str() {
            "generation" => {
                refuse(!(is_integer(x536)), at537, "not integer")?;
                refuse(below(x536, 1), at537, "below 1")?;
            }
            "mode" => {
                check_filesystem_mount_mode(x536, at537)?;
            }
            "mounts" => {
                refuse(!(x536.is_array()), at537, "not array")?;
                refuse(items_below(x536, 1), at537, "fewer than 1 items")?;
                refuse(items_above(x536, 64), at537, "more than 64 items")?;
                for (i, x538) in x536.as_array().into_iter().flatten().enumerate() {
                    let at539 = &At::Index(at537, i);
                    check_virtio_fs_mount(x538, at539)?;
                }
            }
            _ => {
                return at537.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_filesystems_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k540, x541) in v.as_object().into_iter().flatten() {
        let at542 = &At::Key(at, k540);
        match k540.as_str() {
            "mounts" => {
                refuse(!(x541.is_array()), at542, "not array")?;
                for (i, x543) in x541.as_array().into_iter().flatten().enumerate() {
                    let at544 = &At::Index(at542, i);
                    check_mounted_filesystem(x543, at544)?;
                }
            }
            _ => {
                return at542.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_nfs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k545, x546) in v.as_object().into_iter().flatten() {
        let at547 = &At::Key(at, k545);
        match k545.as_str() {
            "generation" => {
                refuse(!(is_integer(x546)), at547, "not integer")?;
                refuse(below(x546, 1), at547, "below 1")?;
            }
            "servers_replaced" => {
                refuse(!(x546.is_boolean()), at547, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x546.is_array()), at547, "not array")?;
                refuse(items_below(x546, 1), at547, "fewer than 1 items")?;
                refuse(items_above(x546, 16), at547, "more than 16 items")?;
                for (i, x548) in x546.as_array().into_iter().flatten().enumerate() {
                    let at549 = &At::Index(at547, i);
                    check_nfs_mount(x548, at549)?;
                }
            }
            _ => {
                return at547.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_nfs_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k550, x551) in v.as_object().into_iter().flatten() {
        let at552 = &At::Key(at, k550);
        match k550.as_str() {
            "names" => {
                refuse(!(x551.is_array()), at552, "not array")?;
                for (i, x553) in x551.as_array().into_iter().flatten().enumerate() {
                    let at554 = &At::Index(at552, i);
                    refuse(!(x553.is_string()), at554, "not string")?;
                }
            }
            "mount_us" => {
                refuse(!(is_integer(x551)), at552, "not integer")?;
                refuse(below(x551, 0), at552, "below 0")?;
            }
            _ => {
                return at552.fail("unknown field");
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
    for (k555, x556) in v.as_object().into_iter().flatten() {
        let at557 = &At::Key(at, k555);
        match k555.as_str() {
            "server" => {
                refuse(!(x556.is_string()), at557, "not string")?;
                refuse(chars_below(x556, 2), at557, "shorter than 2 characters")?;
                refuse(chars_above(x556, 45), at557, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 1), at557, "below 1")?;
                refuse(above(x556, 65535), at557, "above 65535")?;
            }
            "mounts" => {
                refuse(!(x556.is_array()), at557, "not array")?;
                refuse(items_below(x556, 1), at557, "fewer than 1 items")?;
                refuse(items_above(x556, 8), at557, "more than 8 items")?;
                for (i, x558) in x556.as_array().into_iter().flatten().enumerate() {
                    let at559 = &At::Index(at557, i);
                    check_toolkit_guest_mount(x558, at559)?;
                }
            }
            _ => {
                return at557.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_toolkits_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "paths"), at, "missing field paths")?;
    for (k560, x561) in v.as_object().into_iter().flatten() {
        let at562 = &At::Key(at, k560);
        match k560.as_str() {
            "paths" => {
                refuse(!(x561.is_array()), at562, "not array")?;
                for (i, x563) in x561.as_array().into_iter().flatten().enumerate() {
                    let at564 = &At::Index(at562, i);
                    refuse(!(x563.is_string()), at564, "not string")?;
                }
            }
            "mount_us" => {
                refuse(!(is_integer(x561)), at562, "not integer")?;
                refuse(below(x561, 0), at562, "below 0")?;
            }
            _ => {
                return at562.fail("unknown field");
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
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "mount_point" => {
                refuse(!(x566.is_string()), at567, "not string")?;
            }
            "read_only" => {
                refuse(!(x566.is_boolean()), at567, "not boolean")?;
            }
            "tag" => {
                refuse(!(x566.is_string()), at567, "not string")?;
            }
            _ => {
                return at567.fail("unknown field");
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
    for (k568, x569) in v.as_object().into_iter().flatten() {
        let at570 = &At::Key(at, k568);
        match k568.as_str() {
            "name" => {
                refuse(!(x569.is_string()), at570, "not string")?;
                refuse(
                    !fits(&RE_3, x569),
                    at570,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            "guest_path" => {
                refuse(!(x569.is_string()), at570, "not string")?;
                refuse(chars_below(x569, 2), at570, "shorter than 2 characters")?;
                refuse(
                    chars_above(x569, 4096),
                    at570,
                    "longer than 4096 characters",
                )?;
            }
            "server" => {
                refuse(!(x569.is_string()), at570, "not string")?;
                refuse(chars_below(x569, 2), at570, "shorter than 2 characters")?;
                refuse(chars_above(x569, 45), at570, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x569)), at570, "not integer")?;
                refuse(below(x569, 1), at570, "below 1")?;
                refuse(above(x569, 65535), at570, "above 65535")?;
            }
            "read_only" => {
                refuse(!(x569.is_boolean()), at570, "not boolean")?;
            }
            "cache" => {
                refuse(!(x569.is_boolean()), at570, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x569)), at570, "not integer")?;
                refuse(below(x569, 1), at570, "below 1")?;
                refuse(above(x569, 3600), at570, "above 3600")?;
            }
            "cache_lookups" => {
                check_nfs_cache_lookups(x569, at570)?;
            }
            _ => {
                return at570.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_no_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k571, x572) in v.as_object().into_iter().flatten() {
        let at573 = &At::Key(at, k571);
        match k571.as_str() {
            "kind" => {
                refuse(!(x572.is_string()), at573, "not string")?;
                refuse(
                    !(matches!(x572.as_str(), Some("none"))),
                    at573,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at573.fail("unknown field");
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
    for (k574, x575) in v.as_object().into_iter().flatten() {
        let at576 = &At::Key(at, k574);
        match k574.as_str() {
            "pid" => {
                refuse(!(is_integer(x575)), at576, "not integer")?;
                refuse(below(x575, 1), at576, "below 1")?;
            }
            "process" => {
                refuse(!(x575.is_string()), at576, "not string")?;
                refuse(chars_above(x575, 64), at576, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x575)), at576, "not integer")?;
                refuse(below(x575, 0), at576, "below 0")?;
            }
            "scope" => {
                check_oom_scope(x575, at576)?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x575)), at576, "not integer")?;
                refuse(below(x575, 0), at576, "below 0")?;
            }
            _ => {
                return at576.fail("unknown field");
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
    for (k577, x578) in v.as_object().into_iter().flatten() {
        let at579 = &At::Key(at, k577);
        match k577.as_str() {
            "path" => {
                refuse(!(x578.is_string()), at579, "not string")?;
                refuse(chars_below(x578, 1), at579, "shorter than 1 characters")?;
            }
            "direction" => {
                check_transfer_direction(x578, at579)?;
            }
            "digest" => {
                check_transfer_digest(x578, at579)?;
            }
            _ => {
                return at579.fail("unknown field");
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
    for (k580, x581) in v.as_object().into_iter().flatten() {
        let at582 = &At::Key(at, k580);
        match k580.as_str() {
            "guest_paths" => {
                refuse(!(x581.is_array()), at582, "not array")?;
                refuse(items_above(x581, 16), at582, "more than 16 items")?;
                for (i, x583) in x581.as_array().into_iter().flatten().enumerate() {
                    let at584 = &At::Index(at582, i);
                    refuse(!(x583.is_string()), at584, "not string")?;
                    refuse(chars_below(x583, 2), at584, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x583, 4096),
                        at584,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at582.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_place_nfs_placeholders_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "guest_paths"), at, "missing field guest_paths")?;
    for (k585, x586) in v.as_object().into_iter().flatten() {
        let at587 = &At::Key(at, k585);
        match k585.as_str() {
            "guest_paths" => {
                refuse(!(x586.is_array()), at587, "not array")?;
                for (i, x588) in x586.as_array().into_iter().flatten().enumerate() {
                    let at589 = &At::Index(at587, i);
                    refuse(!(x588.is_string()), at589, "not string")?;
                }
            }
            _ => {
                return at587.fail("unknown field");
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
    for (k590, x591) in v.as_object().into_iter().flatten() {
        let at592 = &At::Key(at, k590);
        match k590.as_str() {
            "generation" => {
                refuse(!(is_integer(x591)), at592, "not integer")?;
                refuse(below(x591, 1), at592, "below 1")?;
            }
            _ => {
                return at592.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_quiesce_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "frozen"), at, "missing field frozen")?;
    refuse(missing(v, "taken_at"), at, "missing field taken_at")?;
    for (k593, x594) in v.as_object().into_iter().flatten() {
        let at595 = &At::Key(at, k593);
        match k593.as_str() {
            "frozen" => {
                refuse(!(x594.is_array()), at595, "not array")?;
                refuse(items_above(x594, 64), at595, "more than 64 items")?;
                for (i, x596) in x594.as_array().into_iter().flatten().enumerate() {
                    let at597 = &At::Index(at595, i);
                    refuse(!(x596.is_string()), at597, "not string")?;
                }
            }
            "taken_at" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
            }
            "thaws_at_reseed" => {
                refuse(!(x594.is_boolean()), at595, "not boolean")?;
            }
            _ => {
                return at595.fail("unknown field");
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
    for (k598, x599) in v.as_object().into_iter().flatten() {
        let at600 = &At::Key(at, k598);
        match k598.as_str() {
            "generation" => {
                refuse(!(is_integer(x599)), at600, "not integer")?;
                refuse(below(x599, 1), at600, "below 1")?;
            }
            "steps" => {
                refuse(!(x599.is_array()), at600, "not array")?;
                refuse(items_below(x599, 1), at600, "fewer than 1 items")?;
                refuse(items_above(x599, 8), at600, "more than 8 items")?;
                for (i, x601) in x599.as_array().into_iter().flatten().enumerate() {
                    let at602 = &At::Index(at600, i);
                    check_reclaim_step(x601, at602)?;
                }
            }
            "step_budget_ms" => {
                refuse(!(is_integer(x599)), at600, "not integer")?;
                refuse(below(x599, 1), at600, "below 1")?;
                refuse(above(x599, 60000), at600, "above 60000")?;
            }
            "trim_round" => {
                refuse(!(x599.is_string()), at600, "not string")?;
                refuse(chars_below(x599, 1), at600, "shorter than 1 characters")?;
                refuse(chars_above(x599, 128), at600, "longer than 128 characters")?;
            }
            _ => {
                return at600.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reclaim_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "steps"), at, "missing field steps")?;
    for (k603, x604) in v.as_object().into_iter().flatten() {
        let at605 = &At::Key(at, k603);
        match k603.as_str() {
            "steps" => {
                refuse(!(x604.is_array()), at605, "not array")?;
                refuse(items_above(x604, 8), at605, "more than 8 items")?;
                for (i, x606) in x604.as_array().into_iter().flatten().enumerate() {
                    let at607 = &At::Index(at605, i);
                    check_reclaim_step_outcome(x606, at607)?;
                }
            }
            _ => {
                return at605.fail("unknown field");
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
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "step" => {
                check_reclaim_step(x609, at610)?;
            }
            "outcome" => {
                check_reclaim_result(x609, at610)?;
            }
            "elapsed_ms" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 0), at610, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 0), at610, "below 0")?;
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_release_workload_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    for (k611, x612) in v.as_object().into_iter().flatten() {
        let at613 = &At::Key(at, k611);
        match k611.as_str() {
            "generation" => {
                refuse(!(is_integer(x612)), at613, "not integer")?;
                refuse(below(x612, 1), at613, "below 1")?;
            }
            _ => {
                return at613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_release_workload_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k614, x615) in v.as_object().into_iter().flatten() {
        let at616 = &At::Key(at, k614);
        match k614.as_str() {
            "released" => {
                refuse(!(x615.is_boolean()), at616, "not boolean")?;
            }
            _ => {
                return at616.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_pty_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "session_id" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
                refuse(below(x618, 0), at619, "below 0")?;
            }
            "request" => {
                check_resize_pty_request(x618, at619)?;
            }
            _ => {
                return at619.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_pty_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "columns"), at, "missing field columns")?;
    refuse(missing(v, "rows"), at, "missing field rows")?;
    for (k620, x621) in v.as_object().into_iter().flatten() {
        let at622 = &At::Key(at, k620);
        match k620.as_str() {
            "columns" => {
                refuse(!(is_integer(x621)), at622, "not integer")?;
                refuse(below(x621, 1), at622, "below 1")?;
                refuse(above(x621, 65535), at622, "above 65535")?;
            }
            "rows" => {
                refuse(!(is_integer(x621)), at622, "not integer")?;
                refuse(below(x621, 1), at622, "below 1")?;
                refuse(above(x621, 65535), at622, "above 65535")?;
            }
            _ => {
                return at622.fail("unknown field");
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
    for (k623, x624) in v.as_object().into_iter().flatten() {
        let at625 = &At::Key(at, k623);
        match k623.as_str() {
            "expected_epoch" => {
                refuse(!(x624.is_string()), at625, "not string")?;
                refuse(!fits(&RE_1, x624), at625, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 0), at625, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 0), at625, "below 0")?;
            }
            "wait_ms" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 100), at625, "below 100")?;
                refuse(above(x624, 1860000), at625, "above 1860000")?;
            }
            _ => {
                return at625.fail("unknown field");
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
    for (k626, x627) in v.as_object().into_iter().flatten() {
        let at628 = &At::Key(at, k626);
        match k626.as_str() {
            "machine_id" => {
                refuse(!(x627.is_string()), at628, "not string")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x627)), at628, "not integer")?;
                refuse(below(x627, 0), at628, "below 0")?;
            }
            _ => {
                return at628.fail("unknown field");
            }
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
    for (k629, x630) in v.as_object().into_iter().flatten() {
        let at631 = &At::Key(at, k629);
        match k629.as_str() {
            "device" => {
                refuse(!(x630.is_string()), at631, "not string")?;
            }
            "devices" => {
                refuse(!(x630.is_array()), at631, "not array")?;
                refuse(items_above(x630, 4), at631, "more than 4 items")?;
                for (i, x632) in x630.as_array().into_iter().flatten().enumerate() {
                    let at633 = &At::Index(at631, i);
                    refuse(!(x632.is_string()), at633, "not string")?;
                }
            }
            "filesystem" => {
                refuse(!(x630.is_string()), at631, "not string")?;
            }
            "read_only" => {
                refuse(!(x630.is_boolean()), at631, "not boolean")?;
            }
            "dax" => {
                refuse(!(x630.is_boolean()), at631, "not boolean")?;
            }
            _ => {
                return at631.fail("unknown field");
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
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "transport" => {
                check_rootfs_transport(x635, at636)?;
            }
            "device" => {
                refuse(!(x635.is_string()), at636, "not string")?;
            }
            "source" => {
                refuse(!(x635.is_string()), at636, "not string")?;
            }
            "filesystem" => {
                refuse(!(x635.is_string()), at636, "not string")?;
            }
            "read_only" => {
                refuse(!(x635.is_boolean()), at636, "not boolean")?;
            }
            "dax" => {
                refuse(!(x635.is_boolean()), at636, "not boolean")?;
            }
            "lower" => {
                check_rootfs_lower_state(x635, at636)?;
            }
            _ => {
                return at636.fail("unknown field");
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
    for (k637, x638) in v.as_object().into_iter().flatten() {
        let at639 = &At::Key(at, k637);
        match k637.as_str() {
            "kind" => {
                refuse(!(x638.is_string()), at639, "not string")?;
                refuse(
                    !(matches!(x638.as_str(), Some("root"))),
                    at639,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at639.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_run_as_user(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "kind" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(
                    !(matches!(x641.as_str(), Some("user"))),
                    at642,
                    "not a value of the enumeration",
                )?;
            }
            "name" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(chars_below(x641, 1), at642, "shorter than 1 characters")?;
                refuse(chars_above(x641, 256), at642, "longer than 256 characters")?;
            }
            _ => {
                return at642.fail("unknown field");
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
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "point" => {
                check_hook_point(x644, at645)?;
            }
            "reason" => {
                check_hook_reason(x644, at645)?;
            }
            "wait_ms" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 1), at645, "below 1")?;
                refuse(above(x644, 600000), at645, "above 600000")?;
            }
            _ => {
                return at645.fail("unknown field");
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
    for (k646, x647) in v.as_object().into_iter().flatten() {
        let at648 = &At::Key(at, k646);
        match k646.as_str() {
            "point" => {
                check_hook_point(x647, at648)?;
            }
            "outcome" => {
                check_hook_outcome(x647, at648)?;
            }
            "mode" => {
                check_hook_mode(x647, at648)?;
            }
            "on_failure" => {
                check_hook_failure(x647, at648)?;
            }
            "on_expiry_abort" => {
                check_expiry_hook_abort(x647, at648)?;
            }
            "exit_code" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, -1), at648, "below -1")?;
                refuse(above(x647, 255), at648, "above 255")?;
            }
            "http_status" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 100), at648, "below 100")?;
                refuse(above(x647, 599), at648, "above 599")?;
            }
            "stderr_tail" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(
                    chars_above(x647, 2048),
                    at648,
                    "longer than 2048 characters",
                )?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 0), at648, "below 0")?;
            }
            _ => {
                return at648.fail("unknown field");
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
    for (k649, x650) in v.as_object().into_iter().flatten() {
        let at651 = &At::Key(at, k649);
        match k649.as_str() {
            "kind" => {
                refuse(!(x650.is_string()), at651, "not string")?;
                refuse(
                    !(matches!(x650.as_str(), Some("sandbox"))),
                    at651,
                    "not a value of the enumeration",
                )?;
            }
            "network" => {
                check_sandbox_network(x650, at651)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x650)), at651, "not integer")?;
                refuse(below(x650, 1), at651, "below 1")?;
                refuse(above(x650, 3600000), at651, "above 3600000")?;
            }
            "workspace_id" => {
                refuse(!(x650.is_string()), at651, "not string")?;
                refuse(
                    !fits(&RE_6, x650),
                    at651,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at651.fail("unknown field");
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
    for (k652, x653) in v.as_object().into_iter().flatten() {
        let at654 = &At::Key(at, k652);
        match k652.as_str() {
            "launcher" => {
                check_sentry_launcher(x653, at654)?;
            }
            "container" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(
                    chars_above(x653, 1024),
                    at654,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(
                    chars_above(x653, 65536),
                    at654,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x653)), at654, "not integer")?;
                refuse(below(x653, 0), at654, "below 0")?;
            }
            "metrics" => {
                refuse(!(x653.is_array()), at654, "not array")?;
                refuse(items_above(x653, 4096), at654, "more than 4096 items")?;
                for (i, x655) in x653.as_array().into_iter().flatten().enumerate() {
                    let at656 = &At::Index(at654, i);
                    check_sentry_metric(x655, at656)?;
                }
            }
            "health" => {
                check_sentry_health(x653, at654)?;
            }
            "dump" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(
                    chars_above(x653, 1048576),
                    at654,
                    "longer than 1048576 characters",
                )?;
            }
            "error" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(
                    chars_above(x653, 1024),
                    at654,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at654.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sentry_health(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    refuse(missing(v, "table_busy"), at, "missing field table_busy")?;
    refuse(missing(v, "stuck"), at, "missing field stuck")?;
    for (k657, x658) in v.as_object().into_iter().flatten() {
        let at659 = &At::Key(at, k657);
        match k657.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x658)), at659, "not integer")?;
                refuse(below(x658, 0), at659, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x658.is_boolean()), at659, "not boolean")?;
            }
            "stuck" => {
                refuse(!(x658.is_array()), at659, "not array")?;
                refuse(items_above(x658, 1024), at659, "more than 1024 items")?;
                for (i, x660) in x658.as_array().into_iter().flatten().enumerate() {
                    let at661 = &At::Index(at659, i);
                    check_sentry_stuck(x660, at661)?;
                }
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x658)), at659, "not integer")?;
                refuse(below(x658, 0), at659, "below 0")?;
            }
            _ => {
                return at659.fail("unknown field");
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
    for (k662, x663) in v.as_object().into_iter().flatten() {
        let at664 = &At::Key(at, k662);
        match k662.as_str() {
            "name" => {
                refuse(!(x663.is_string()), at664, "not string")?;
                refuse(chars_above(x663, 128), at664, "longer than 128 characters")?;
            }
            "kind" => {
                check_sentry_metric_kind(x663, at664)?;
            }
            "labels" => {
                refuse(!(x663.is_object()), at664, "not object")?;
                for (k665, x666) in x663.as_object().into_iter().flatten() {
                    let at667 = &At::Key(at664, k665);
                    refuse(!(x666.is_string()), at667, "not string")?;
                    refuse(chars_above(x666, 256), at667, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
                refuse(below(x663, 0), at664, "below 0")?;
            }
            _ => {
                return at664.fail("unknown field");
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
    for (k668, x669) in v.as_object().into_iter().flatten() {
        let at670 = &At::Key(at, k668);
        match k668.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
                refuse(below(x669, 0), at670, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
            }
            "comm" => {
                refuse(!(x669.is_string()), at670, "not string")?;
                refuse(chars_above(x669, 64), at670, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
                refuse(below(x669, 0), at670, "below 0")?;
            }
            "request" => {
                refuse(!(x669.is_string()), at670, "not string")?;
                refuse(chars_above(x669, 64), at670, "longer than 64 characters")?;
            }
            _ => {
                return at670.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_serve_metadata_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k671, x672) in v.as_object().into_iter().flatten() {
        let at673 = &At::Key(at, k671);
        match k671.as_str() {
            "document" => {
                refuse(!(x672.is_string()), at673, "not string")?;
            }
            _ => {
                return at673.fail("unknown field");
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
    for (k674, x675) in v.as_object().into_iter().flatten() {
        let at676 = &At::Key(at, k674);
        match k674.as_str() {
            "instance_id" => {
                refuse(!(x675.is_string()), at676, "not string")?;
                refuse(chars_below(x675, 1), at676, "shorter than 1 characters")?;
                refuse(chars_above(x675, 128), at676, "longer than 128 characters")?;
            }
            "network" => {
                check_guest_native_network(x675, at676)?;
            }
            "adopt" => {
                refuse(!(x675.is_boolean()), at676, "not boolean")?;
            }
            "sandbox_id" => {
                refuse(!(x675.is_string()), at676, "not string")?;
                refuse(chars_below(x675, 1), at676, "shorter than 1 characters")?;
                refuse(chars_above(x675, 128), at676, "longer than 128 characters")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x675)), at676, "not integer")?;
                refuse(below(x675, 1), at676, "below 1")?;
            }
            _ => {
                return at676.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_service_bootstrapped(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_id"), at, "missing field instance_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k677, x678) in v.as_object().into_iter().flatten() {
        let at679 = &At::Key(at, k677);
        match k677.as_str() {
            "instance_id" => {
                refuse(!(x678.is_string()), at679, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x678.is_string()), at679, "not string")?;
                refuse(chars_below(x678, 1), at679, "shorter than 1 characters")?;
                refuse(chars_above(x678, 128), at679, "longer than 128 characters")?;
            }
            _ => {
                return at679.fail("unknown field");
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
    for (k680, x681) in v.as_object().into_iter().flatten() {
        let at682 = &At::Key(at, k680);
        match k680.as_str() {
            "instance_id" => {
                refuse(!(x681.is_string()), at682, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x681.is_string()), at682, "not string")?;
            }
            "tenancy" => {
                refuse(!(is_integer(x681)), at682, "not integer")?;
                refuse(below(x681, 0), at682, "below 0")?;
            }
            "generation" => {
                refuse(!(is_integer(x681)), at682, "not integer")?;
                refuse(below(x681, 0), at682, "below 0")?;
            }
            "restore_id" => {
                refuse(!(x681.is_string()), at682, "not string")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x681)), at682, "not integer")?;
                refuse(below(x681, 0), at682, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_guest_native_network(x681, at682).is_ok())
                    + usize::from(x681.is_null());
                refuse(
                    matched != 1,
                    at682,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "entropy" => {
                refuse(!(x681.is_string()), at682, "not string")?;
            }
            _ => {
                return at682.fail("unknown field");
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
    for (k683, x684) in v.as_object().into_iter().flatten() {
        let at685 = &At::Key(at, k683);
        match k683.as_str() {
            "instance_id" => {
                refuse(!(x684.is_string()), at685, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x684.is_string()), at685, "not string")?;
            }
            "tenancy" => {
                refuse(!(is_integer(x684)), at685, "not integer")?;
                refuse(below(x684, 0), at685, "below 0")?;
            }
            "generation" => {
                refuse(!(is_integer(x684)), at685, "not integer")?;
                refuse(below(x684, 0), at685, "below 0")?;
            }
            "restore_id" => {
                refuse(!(x684.is_string()), at685, "not string")?;
            }
            _ => {
                return at685.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_session_input_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    for (k686, x687) in v.as_object().into_iter().flatten() {
        let at688 = &At::Key(at, k686);
        match k686.as_str() {
            "session_id" => {
                refuse(!(is_integer(x687)), at688, "not integer")?;
                refuse(below(x687, 0), at688, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x687)), at688, "not integer")?;
                refuse(below(x687, 0), at688, "below 0")?;
            }
            "data" => {
                refuse(!(x687.is_string()), at688, "not string")?;
            }
            "eof" => {
                refuse(!(x687.is_boolean()), at688, "not boolean")?;
            }
            _ => {
                return at688.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_session_input_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "data"), at, "missing field data")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    for (k689, x690) in v.as_object().into_iter().flatten() {
        let at691 = &At::Key(at, k689);
        match k689.as_str() {
            "data" => {
                refuse(!(x690.is_string()), at691, "not string")?;
            }
            "eof" => {
                refuse(!(x690.is_boolean()), at691, "not boolean")?;
            }
            "offset" => {
                refuse(!(is_integer(x690)), at691, "not integer")?;
                refuse(below(x690, 0), at691, "below 0")?;
            }
            _ => {
                return at691.fail("unknown field");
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
    for (k692, x693) in v.as_object().into_iter().flatten() {
        let at694 = &At::Key(at, k692);
        match k692.as_str() {
            "env" => {
                refuse(!(x693.is_object()), at694, "not object")?;
                refuse(fields_above(x693, 128), at694, "more than 128 fields")?;
                for (k695, x696) in x693.as_object().into_iter().flatten() {
                    let at697 = &At::Key(at694, k695);
                    refuse(!(x696.is_string()), at697, "not string")?;
                    refuse(
                        chars_above(x696, 32768),
                        at697,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "mode" => {
                check_environment_apply_mode(x693, at694)?;
            }
            "epoch" => {
                refuse(!(x693.is_string()), at694, "not string")?;
                refuse(!fits(&RE_1, x693), at694, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x693)), at694, "not integer")?;
                refuse(below(x693, 0), at694, "below 0")?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x693)), at694, "not integer")?;
                refuse(below(x693, 0), at694, "below 0")?;
                refuse(above(x693, 4294967294), at694, "above 4294967294")?;
            }
            _ => {
                return at694.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_hooks_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    for (k698, x699) in v.as_object().into_iter().flatten() {
        let at700 = &At::Key(at, k698);
        match k698.as_str() {
            "run_as" => {
                check_run_as(x699, at700)?;
            }
            "cwd" => {
                refuse(!(x699.is_string()), at700, "not string")?;
                refuse(chars_below(x699, 1), at700, "shorter than 1 characters")?;
                refuse(
                    chars_above(x699, 4096),
                    at700,
                    "longer than 4096 characters",
                )?;
            }
            "env" => {
                refuse(!(x699.is_object()), at700, "not object")?;
                refuse(fields_above(x699, 256), at700, "more than 256 fields")?;
                for (k701, x702) in x699.as_object().into_iter().flatten() {
                    let at703 = &At::Key(at700, k701);
                    refuse(!(x702.is_string()), at703, "not string")?;
                    refuse(
                        chars_above(x702, 32768),
                        at703,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "before_checkpoint" => {
                check_hook(x699, at700)?;
            }
            "after_restore" => {
                check_hook(x699, at700)?;
            }
            _ => {
                return at700.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k704, x705) in v.as_object().into_iter().flatten() {
        let at706 = &At::Key(at, k704);
        match k704.as_str() {
            "early_kill" => {
                refuse(!(x705.is_boolean()), at706, "not boolean")?;
            }
            _ => {
                return at706.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_memory_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "plugged_mib"), at, "missing field plugged_mib")?;
    for (k707, x708) in v.as_object().into_iter().flatten() {
        let at709 = &At::Key(at, k707);
        match k707.as_str() {
            "plugged_mib" => {
                refuse(!(is_integer(x708)), at709, "not integer")?;
                refuse(below(x708, 0), at709, "below 0")?;
            }
            _ => {
                return at709.fail("unknown field");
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
    for (k710, x711) in v.as_object().into_iter().flatten() {
        let at712 = &At::Key(at, k710);
        match k710.as_str() {
            "plugged_mib" => {
                refuse(!(is_integer(x711)), at712, "not integer")?;
                refuse(below(x711, 0), at712, "below 0")?;
            }
            "reclaim_ranges" => {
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

fn check_set_online_vcpus_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    for (k713, x714) in v.as_object().into_iter().flatten() {
        let at715 = &At::Key(at, k713);
        match k713.as_str() {
            "count" => {
                refuse(!(is_integer(x714)), at715, "not integer")?;
                refuse(below(x714, 1), at715, "below 1")?;
                refuse(above(x714, 32), at715, "above 32")?;
            }
            _ => {
                return at715.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_vcpus_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "online"), at, "missing field online")?;
    refuse(missing(v, "possible"), at, "missing field possible")?;
    for (k716, x717) in v.as_object().into_iter().flatten() {
        let at718 = &At::Key(at, k716);
        match k716.as_str() {
            "online" => {
                refuse(!(is_integer(x717)), at718, "not integer")?;
                refuse(below(x717, 1), at718, "below 1")?;
            }
            "possible" => {
                refuse(!(is_integer(x717)), at718, "not integer")?;
                refuse(below(x717, 1), at718, "below 1")?;
            }
            _ => {
                return at718.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_start_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "readiness"), at, "missing field readiness")?;
    for (k719, x720) in v.as_object().into_iter().flatten() {
        let at721 = &At::Key(at, k719);
        match k719.as_str() {
            "command" => {
                check_exec_request(x720, at721)?;
            }
            "readiness" => {
                check_application_readiness(x720, at721)?;
            }
            "stop" => {
                check_application_stop(x720, at721)?;
            }
            _ => {
                return at721.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_stream_offset(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stream"), at, "missing field stream")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    for (k722, x723) in v.as_object().into_iter().flatten() {
        let at724 = &At::Key(at, k722);
        match k722.as_str() {
            "stream" => {
                check_output_stream_name(x723, at724)?;
            }
            "offset" => {
                refuse(!(is_integer(x723)), at724, "not integer")?;
                refuse(below(x723, 0), at724, "below 0")?;
            }
            _ => {
                return at724.fail("unknown field");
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
    for (k725, x726) in v.as_object().into_iter().flatten() {
        let at727 = &At::Key(at, k725);
        match k725.as_str() {
            "stream" => {
                check_output_stream_name(x726, at727)?;
            }
            "from" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
                refuse(below(x726, 0), at727, "below 0")?;
            }
            "to" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
                refuse(below(x726, 0), at727, "below 0")?;
            }
            _ => {
                return at727.fail("unknown field");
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
    for (k728, x729) in v.as_object().into_iter().flatten() {
        let at730 = &At::Key(at, k728);
        match k728.as_str() {
            "name" => {
                refuse(!(x729.is_string()), at730, "not string")?;
                refuse(chars_below(x729, 1), at730, "shorter than 1 characters")?;
                refuse(chars_above(x729, 128), at730, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x729.is_boolean()), at730, "not boolean")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x729)), at730, "not integer")?;
                refuse(below(x729, 1), at730, "below 1")?;
            }
            "restarts" => {
                refuse(!(is_integer(x729)), at730, "not integer")?;
                refuse(below(x729, 0), at730, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x729)), at730, "not integer")?;
                refuse(below(x729, 0), at730, "below 0")?;
            }
            "last_end" => {
                check_supervised_end(x729, at730)?;
            }
            _ => {
                return at730.fail("unknown field");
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
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
                refuse(below(x732, -1), at733, "below -1")?;
                refuse(above(x732, 255), at733, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x732.is_boolean()), at733, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x732.is_boolean()), at733, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
                refuse(below(x732, 0), at733, "below 0")?;
            }
            _ => {
                return at733.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_supervision(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k734, x735) in v.as_object().into_iter().flatten() {
        let at736 = &At::Key(at, k734);
        match k734.as_str() {
            "liveness" => {
                check_liveness(x735, at736)?;
            }
            "restart" => {
                check_restart_policy(x735, at736)?;
            }
            _ => {
                return at736.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_liveness_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k737, x738) in v.as_object().into_iter().flatten() {
        let at739 = &At::Key(at, k737);
        match k737.as_str() {
            "kind" => {
                refuse(!(x738.is_string()), at739, "not string")?;
                refuse(
                    !(matches!(x738.as_str(), Some("tcp"))),
                    at739,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x738)), at739, "not integer")?;
                refuse(below(x738, 1), at739, "below 1")?;
                refuse(above(x738, 65535), at739, "above 65535")?;
            }
            _ => {
                return at739.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_thaw_guest_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    for (k740, x741) in v.as_object().into_iter().flatten() {
        let at742 = &At::Key(at, k740);
        match k740.as_str() {
            "generation" => {
                refuse(!(is_integer(x741)), at742, "not integer")?;
                refuse(below(x741, 1), at742, "below 1")?;
            }
            _ => {
                return at742.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_thaw_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "thawed"), at, "missing field thawed")?;
    for (k743, x744) in v.as_object().into_iter().flatten() {
        let at745 = &At::Key(at, k743);
        match k743.as_str() {
            "thawed" => {
                refuse(!(x744.is_array()), at745, "not array")?;
                refuse(items_above(x744, 64), at745, "more than 64 items")?;
                for (i, x746) in x744.as_array().into_iter().flatten().enumerate() {
                    let at747 = &At::Index(at745, i);
                    refuse(!(x746.is_string()), at747, "not string")?;
                }
            }
            _ => {
                return at745.fail("unknown field");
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
    for (k748, x749) in v.as_object().into_iter().flatten() {
        let at750 = &At::Key(at, k748);
        match k748.as_str() {
            "index" => {
                refuse(!(is_integer(x749)), at750, "not integer")?;
                refuse(below(x749, 0), at750, "below 0")?;
                refuse(above(x749, 23), at750, "above 23")?;
            }
            "path" => {
                refuse(!(x749.is_string()), at750, "not string")?;
                refuse(chars_below(x749, 2), at750, "shorter than 2 characters")?;
                refuse(
                    chars_above(x749, 4096),
                    at750,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_guest_mount_mode(x749, at750)?;
            }
            "toolkit" => {
                refuse(!(x749.is_string()), at750, "not string")?;
                refuse(
                    !fits(&RE_7, x749),
                    at750,
                    "does not match ^art1-[a-z0-9-]{1,120}$",
                )?;
            }
            _ => {
                return at750.fail("unknown field");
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
    for (k751, x752) in v.as_object().into_iter().flatten() {
        let at753 = &At::Key(at, k751);
        match k751.as_str() {
            "bytes" => {
                refuse(!(is_integer(x752)), at753, "not integer")?;
                refuse(below(x752, 0), at753, "below 0")?;
            }
            "sha256" => {
                refuse(!(x752.is_string()), at753, "not string")?;
                refuse(!fits(&RE_8, x752), at753, "does not match ^[0-9a-f]{64}$")?;
            }
            _ => {
                return at753.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_block_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k754, x755) in v.as_object().into_iter().flatten() {
        let at756 = &At::Key(at, k754);
        match k754.as_str() {
            "generation" => {
                refuse(!(is_integer(x755)), at756, "not integer")?;
                refuse(below(x755, 1), at756, "below 1")?;
            }
            "name" => {
                refuse(!(x755.is_string()), at756, "not string")?;
                refuse(
                    !fits(&RE_3, x755),
                    at756,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            _ => {
                return at756.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k757, x758) in v.as_object().into_iter().flatten() {
        let at759 = &At::Key(at, k757);
        match k757.as_str() {
            "name" => {
                refuse(!(x758.is_string()), at759, "not string")?;
            }
            "device" => {
                refuse(!(x758.is_string()), at759, "not string")?;
            }
            _ => {
                return at759.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_filesystems_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k760, x761) in v.as_object().into_iter().flatten() {
        let at762 = &At::Key(at, k760);
        match k760.as_str() {
            "generation" => {
                refuse(!(is_integer(x761)), at762, "not integer")?;
                refuse(below(x761, 1), at762, "below 1")?;
            }
            "mounts" => {
                refuse(!(x761.is_array()), at762, "not array")?;
                refuse(items_below(x761, 1), at762, "fewer than 1 items")?;
                refuse(items_above(x761, 64), at762, "more than 64 items")?;
                refuse(!unique(x761), at762, "items repeat")?;
                for (i, x763) in x761.as_array().into_iter().flatten().enumerate() {
                    let at764 = &At::Index(at762, i);
                    check_virtio_fs_mount(x763, at764)?;
                }
            }
            _ => {
                return at762.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_filesystems_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tags"), at, "missing field tags")?;
    for (k765, x766) in v.as_object().into_iter().flatten() {
        let at767 = &At::Key(at, k765);
        match k765.as_str() {
            "tags" => {
                refuse(!(x766.is_array()), at767, "not array")?;
                refuse(items_above(x766, 64), at767, "more than 64 items")?;
                refuse(!unique(x766), at767, "items repeat")?;
                for (i, x768) in x766.as_array().into_iter().flatten().enumerate() {
                    let at769 = &At::Index(at767, i);
                    refuse(!(x768.is_string()), at769, "not string")?;
                }
            }
            _ => {
                return at767.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_nfs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k770, x771) in v.as_object().into_iter().flatten() {
        let at772 = &At::Key(at, k770);
        match k770.as_str() {
            "generation" => {
                refuse(!(is_integer(x771)), at772, "not integer")?;
                refuse(below(x771, 1), at772, "below 1")?;
            }
            "names" => {
                refuse(!(x771.is_array()), at772, "not array")?;
                refuse(items_below(x771, 1), at772, "fewer than 1 items")?;
                refuse(items_above(x771, 16), at772, "more than 16 items")?;
                for (i, x773) in x771.as_array().into_iter().flatten().enumerate() {
                    let at774 = &At::Index(at772, i);
                    refuse(!(x773.is_string()), at774, "not string")?;
                    refuse(
                        !fits(&RE_3, x773),
                        at774,
                        "does not match ^[A-Za-z0-9._-]{1,32}$",
                    )?;
                }
            }
            _ => {
                return at772.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_nfs_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k775, x776) in v.as_object().into_iter().flatten() {
        let at777 = &At::Key(at, k775);
        match k775.as_str() {
            "names" => {
                refuse(!(x776.is_array()), at777, "not array")?;
                for (i, x778) in x776.as_array().into_iter().flatten().enumerate() {
                    let at779 = &At::Index(at777, i);
                    refuse(!(x778.is_string()), at779, "not string")?;
                }
            }
            _ => {
                return at777.fail("unknown field");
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
    for (k780, x781) in v.as_object().into_iter().flatten() {
        let at782 = &At::Key(at, k780);
        match k780.as_str() {
            "transfer_id" => {
                refuse(!(is_integer(x781)), at782, "not integer")?;
                refuse(below(x781, 1), at782, "below 1")?;
            }
            "offset" => {
                refuse(!(is_integer(x781)), at782, "not integer")?;
                refuse(below(x781, 0), at782, "below 0")?;
            }
            "credit" => {
                refuse(!(is_integer(x781)), at782, "not integer")?;
                refuse(below(x781, 0), at782, "below 0")?;
            }
            _ => {
                return at782.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_upload_transfer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k783, x784) in v.as_object().into_iter().flatten() {
        let at785 = &At::Key(at, k783);
        match k783.as_str() {
            "kind" => {
                refuse(!(x784.is_string()), at785, "not string")?;
                refuse(
                    !(matches!(x784.as_str(), Some("upload"))),
                    at785,
                    "not a value of the enumeration",
                )?;
            }
            "commit" => {
                check_transfer_commit(x784, at785)?;
            }
            "create" => {
                refuse(!(x784.is_boolean()), at785, "not boolean")?;
            }
            "truncate" => {
                refuse(!(x784.is_boolean()), at785, "not boolean")?;
            }
            "mode" => {
                refuse(!(is_integer(x784)), at785, "not integer")?;
                refuse(below(x784, 0), at785, "below 0")?;
                refuse(above(x784, 4095), at785, "above 4095")?;
            }
            _ => {
                return at785.fail("unknown field");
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
    for (k786, x787) in v.as_object().into_iter().flatten() {
        let at788 = &At::Key(at, k786);
        match k786.as_str() {
            "mount_point" => {
                refuse(!(x787.is_string()), at788, "not string")?;
                refuse(chars_below(x787, 2), at788, "shorter than 2 characters")?;
                refuse(
                    chars_above(x787, 4096),
                    at788,
                    "longer than 4096 characters",
                )?;
            }
            "read_only" => {
                refuse(!(x787.is_boolean()), at788, "not boolean")?;
            }
            "tag" => {
                refuse(!(x787.is_string()), at788, "not string")?;
                refuse(
                    check_virtio_fs_mount_m1(x787, at788).is_ok(),
                    at788,
                    "matches a schema it must not",
                )?;
                refuse(
                    !fits(&RE_9, x787),
                    at788,
                    "does not match ^[A-Za-z0-9._-]{1,36}$",
                )?;
            }
            _ => {
                return at788.fail("unknown field");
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
    for (k789, x790) in v.as_object().into_iter().flatten() {
        let at791 = &At::Key(at, k789);
        match k789.as_str() {
            "tags" => {
                refuse(!(x790.is_array()), at791, "not array")?;
                refuse(items_below(x790, 1), at791, "fewer than 1 items")?;
                refuse(items_above(x790, 64), at791, "more than 64 items")?;
                refuse(!unique(x790), at791, "items repeat")?;
                for (i, x792) in x790.as_array().into_iter().flatten().enumerate() {
                    let at793 = &At::Index(at791, i);
                    refuse(!(x792.is_string()), at793, "not string")?;
                    refuse(
                        check_wait_filesystem_devices_request_m1(x792, at793).is_ok(),
                        at793,
                        "matches a schema it must not",
                    )?;
                    refuse(
                        !fits(&RE_9, x792),
                        at793,
                        "does not match ^[A-Za-z0-9._-]{1,36}$",
                    )?;
                }
            }
            "state" => {
                check_filesystem_device_state(x790, at791)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
                refuse(below(x790, 1), at791, "below 1")?;
                refuse(above(x790, 10000), at791, "above 10000")?;
            }
            _ => {
                return at791.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_wait_filesystem_devices_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tags"), at, "missing field tags")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k794, x795) in v.as_object().into_iter().flatten() {
        let at796 = &At::Key(at, k794);
        match k794.as_str() {
            "tags" => {
                refuse(!(x795.is_array()), at796, "not array")?;
                refuse(items_above(x795, 64), at796, "more than 64 items")?;
                refuse(!unique(x795), at796, "items repeat")?;
                for (i, x797) in x795.as_array().into_iter().flatten().enumerate() {
                    let at798 = &At::Index(at796, i);
                    refuse(!(x797.is_string()), at798, "not string")?;
                }
            }
            "state" => {
                check_filesystem_device_state(x795, at796)?;
            }
            _ => {
                return at796.fail("unknown field");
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
    for (k799, x800) in v.as_object().into_iter().flatten() {
        let at801 = &At::Key(at, k799);
        match k799.as_str() {
            "bytes_written" => {
                refuse(!(is_integer(x800)), at801, "not integer")?;
                refuse(below(x800, 0), at801, "below 0")?;
            }
            "files_changed" => {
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

fn check_workspace_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "base_path"), at, "missing field base_path")?;
    for (k802, x803) in v.as_object().into_iter().flatten() {
        let at804 = &At::Key(at, k802);
        match k802.as_str() {
            "base_path" => {
                refuse(!(x803.is_string()), at804, "not string")?;
                refuse(chars_below(x803, 1), at804, "shorter than 1 characters")?;
            }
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

fn check_workspace_create_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    for (k805, x806) in v.as_object().into_iter().flatten() {
        let at807 = &At::Key(at, k805);
        match k805.as_str() {
            "workspace_id" => {
                refuse(!(x806.is_string()), at807, "not string")?;
            }
            _ => {
                return at807.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_delete_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    for (k808, x809) in v.as_object().into_iter().flatten() {
        let at810 = &At::Key(at, k808);
        match k808.as_str() {
            "deleted" => {
                refuse(!(x809.is_boolean()), at810, "not boolean")?;
            }
            _ => {
                return at810.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_diff_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k811, x812) in v.as_object().into_iter().flatten() {
        let at813 = &At::Key(at, k811);
        match k811.as_str() {
            "bytes" => {
                refuse(!(is_integer(x812)), at813, "not integer")?;
                refuse(below(x812, 0), at813, "below 0")?;
            }
            "workspace_id" => {
                refuse(!(x812.is_string()), at813, "not string")?;
            }
            _ => {
                return at813.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    for (k814, x815) in v.as_object().into_iter().flatten() {
        let at816 = &At::Key(at, k814);
        match k814.as_str() {
            "workspace_id" => {
                refuse(!(x815.is_string()), at816, "not string")?;
                refuse(
                    !fits(&RE_6, x815),
                    at816,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at816.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_write_back_block_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k817, x818) in v.as_object().into_iter().flatten() {
        let at819 = &At::Key(at, k817);
        match k817.as_str() {
            "name" => {
                refuse(!(x818.is_string()), at819, "not string")?;
                refuse(
                    !fits(&RE_3, x818),
                    at819,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            _ => {
                return at819.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_write_back_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k820, x821) in v.as_object().into_iter().flatten() {
        let at822 = &At::Key(at, k820);
        match k820.as_str() {
            "name" => {
                refuse(!(x821.is_string()), at822, "not string")?;
            }
            _ => {
                return at822.fail("unknown field");
            }
        }
    }
    Ok(())
}

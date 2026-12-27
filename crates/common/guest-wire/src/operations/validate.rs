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
                    !(matches!(x38.as_str(), Some("mount_nfs"))),
                    at39,
                    "not \"mount_nfs\"",
                )?;
            }
            "payload" => {
                check_mount_nfs_request(x38, at39)?;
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
                    !(matches!(x41.as_str(), Some("unmount_nfs"))),
                    at42,
                    "not \"unmount_nfs\"",
                )?;
            }
            "payload" => {
                check_unmount_nfs_request(x41, at42)?;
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
                    !(matches!(x44.as_str(), Some("place_nfs_placeholders"))),
                    at45,
                    "not \"place_nfs_placeholders\"",
                )?;
            }
            "payload" => {
                check_place_nfs_placeholders_request(x44, at45)?;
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
                    !(matches!(x47.as_str(), Some("mount_toolkits"))),
                    at48,
                    "not \"mount_toolkits\"",
                )?;
            }
            "payload" => {
                check_mount_toolkits_request(x47, at48)?;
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
                    !(matches!(x50.as_str(), Some("mount_export"))),
                    at51,
                    "not \"mount_export\"",
                )?;
            }
            "payload" => {
                check_mount_export_request(x50, at51)?;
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
                    !(matches!(x53.as_str(), Some("wait_filesystem_devices"))),
                    at54,
                    "not \"wait_filesystem_devices\"",
                )?;
            }
            "payload" => {
                check_wait_filesystem_devices_request(x53, at54)?;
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
                    !(matches!(x56.as_str(), Some("reclaim_guest"))),
                    at57,
                    "not \"reclaim_guest\"",
                )?;
            }
            "payload" => {
                check_reclaim_guest_request(x56, at57)?;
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
                    !(matches!(x59.as_str(), Some("quiesce_guest"))),
                    at60,
                    "not \"quiesce_guest\"",
                )?;
            }
            "payload" => {
                check_quiesce_guest_request(x59, at60)?;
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
                    !(matches!(x62.as_str(), Some("thaw_guest"))),
                    at63,
                    "not \"thaw_guest\"",
                )?;
            }
            "payload" => {
                check_thaw_guest_request(x62, at63)?;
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
                    !(matches!(x65.as_str(), Some("set_online_vcpus"))),
                    at66,
                    "not \"set_online_vcpus\"",
                )?;
            }
            "payload" => {
                check_set_online_vcpus_request(x65, at66)?;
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
                    !(matches!(x68.as_str(), Some("set_online_memory"))),
                    at69,
                    "not \"set_online_memory\"",
                )?;
            }
            "payload" => {
                check_set_online_memory_request(x68, at69)?;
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
                    !(matches!(x71.as_str(), Some("set_environment"))),
                    at72,
                    "not \"set_environment\"",
                )?;
            }
            "payload" => {
                check_set_environment_request(x71, at72)?;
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
                    !(matches!(x74.as_str(), Some("set_hooks"))),
                    at75,
                    "not \"set_hooks\"",
                )?;
            }
            "payload" => {
                check_set_hooks_request(x74, at75)?;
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
                    !(matches!(x77.as_str(), Some("run_hook"))),
                    at78,
                    "not \"run_hook\"",
                )?;
            }
            "payload" => {
                check_run_hook_request(x77, at78)?;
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
                    !(matches!(x80.as_str(), Some("start_application"))),
                    at81,
                    "not \"start_application\"",
                )?;
            }
            "payload" => {
                check_start_application_request(x80, at81)?;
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
    for (k82, x83) in v.as_object().into_iter().flatten() {
        let at84 = &At::Key(at, k82);
        match k82.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x83.as_str(), Some("get_application"))),
                    at84,
                    "not \"get_application\"",
                )?;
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
                    !(matches!(x86.as_str(), Some("restart_application"))),
                    at87,
                    "not \"restart_application\"",
                )?;
            }
            "payload" => {
                check_restart_application_request(x86, at87)?;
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
                    !(matches!(x89.as_str(), Some("serve_metadata"))),
                    at90,
                    "not \"serve_metadata\"",
                )?;
            }
            "payload" => {
                check_serve_metadata_payload(x89, at90)?;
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
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k91, x92) in v.as_object().into_iter().flatten() {
        let at93 = &At::Key(at, k91);
        match k91.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x92.as_str(), Some("execute"))),
                    at93,
                    "not \"execute\"",
                )?;
            }
            "payload" => {
                check_exec_request(x92, at93)?;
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
                    !(matches!(x95.as_str(), Some("create_session"))),
                    at96,
                    "not \"create_session\"",
                )?;
            }
            "payload" => {
                check_create_session_request(x95, at96)?;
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
                    !(matches!(x98.as_str(), Some("session_input"))),
                    at99,
                    "not \"session_input\"",
                )?;
            }
            "payload" => {
                check_session_input_payload(x98, at99)?;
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
                    !(matches!(x101.as_str(), Some("resize_pty"))),
                    at102,
                    "not \"resize_pty\"",
                )?;
            }
            "payload" => {
                check_resize_pty_payload(x101, at102)?;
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
                    !(matches!(x104.as_str(), Some("close_session"))),
                    at105,
                    "not \"close_session\"",
                )?;
            }
            "payload" => {
                check_close_session_payload(x104, at105)?;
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
                    !(matches!(x107.as_str(), Some("attach"))),
                    at108,
                    "not \"attach\"",
                )?;
            }
            "payload" => {
                check_attach_request(x107, at108)?;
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
                    !(matches!(x110.as_str(), Some("open_transfer"))),
                    at111,
                    "not \"open_transfer\"",
                )?;
            }
            "payload" => {
                check_open_transfer_request(x110, at111)?;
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
                    !(matches!(x113.as_str(), Some("stat_file"))),
                    at114,
                    "not \"stat_file\"",
                )?;
            }
            "payload" => {
                check_file_stat_request(x113, at114)?;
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
                    !(matches!(x116.as_str(), Some("watch_files"))),
                    at117,
                    "not \"watch_files\"",
                )?;
            }
            "payload" => {
                check_file_watch_request(x116, at117)?;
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
                    !(matches!(x119.as_str(), Some("create_workspace"))),
                    at120,
                    "not \"create_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_create_request(x119, at120)?;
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
                    !(matches!(x122.as_str(), Some("diff_workspace"))),
                    at123,
                    "not \"diff_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_request(x122, at123)?;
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
                    !(matches!(x125.as_str(), Some("commit_workspace"))),
                    at126,
                    "not \"commit_workspace\"",
                )?;
            }
            "payload" => {
                check_workspace_request(x125, at126)?;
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
                    !(matches!(x128.as_str(), Some("delete_workspace"))),
                    at129,
                    "not \"delete_workspace\"",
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
        + usize::from(check_agent_request_m42(v, at).is_ok());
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
    for (k130, x131) in v.as_object().into_iter().flatten() {
        let at132 = &At::Key(at, k130);
        match k130.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x131.as_str(), Some("alive"))),
                    at132,
                    "not \"alive\"",
                )?;
            }
            _ => {
                return at132.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k133, x134) in v.as_object().into_iter().flatten() {
        let at135 = &At::Key(at, k133);
        match k133.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x134.as_str(), Some("service_bootstrapped"))),
                    at135,
                    "not \"service_bootstrapped\"",
                )?;
            }
            "payload" => {
                check_service_bootstrapped(x134, at135)?;
            }
            _ => {
                return at135.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k136, x137) in v.as_object().into_iter().flatten() {
        let at138 = &At::Key(at, k136);
        match k136.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x137.as_str(), Some("service_resumed"))),
                    at138,
                    "not \"service_resumed\"",
                )?;
            }
            "payload" => {
                check_service_resumed(x137, at138)?;
            }
            _ => {
                return at138.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k139, x140) in v.as_object().into_iter().flatten() {
        let at141 = &At::Key(at, k139);
        match k139.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x140.as_str(), Some("metrics"))),
                    at141,
                    "not \"metrics\"",
                )?;
            }
            "payload" => {
                check_metrics_response(x140, at141)?;
            }
            _ => {
                return at141.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k142, x143) in v.as_object().into_iter().flatten() {
        let at144 = &At::Key(at, k142);
        match k142.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x143.as_str(), Some("diagnostics"))),
                    at144,
                    "not \"diagnostics\"",
                )?;
            }
            "payload" => {
                check_get_diagnostics_response(x143, at144)?;
            }
            _ => {
                return at144.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m6(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k145, x146) in v.as_object().into_iter().flatten() {
        let at147 = &At::Key(at, k145);
        match k145.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x146.as_str(), Some("sentry_dumps"))),
                    at147,
                    "not \"sentry_dumps\"",
                )?;
            }
            "payload" => {
                check_get_sentry_dumps_response(x146, at147)?;
            }
            _ => {
                return at147.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m7(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k148, x149) in v.as_object().into_iter().flatten() {
        let at150 = &At::Key(at, k148);
        match k148.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x149.as_str(), Some("memory_guard_set"))),
                    at150,
                    "not \"memory_guard_set\"",
                )?;
            }
            _ => {
                return at150.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m8(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k151, x152) in v.as_object().into_iter().flatten() {
        let at153 = &At::Key(at, k151);
        match k151.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x152.as_str(), Some("filesystems_mounted"))),
                    at153,
                    "not \"filesystems_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_filesystems_response(x152, at153)?;
            }
            _ => {
                return at153.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m9(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k154, x155) in v.as_object().into_iter().flatten() {
        let at156 = &At::Key(at, k154);
        match k154.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x155.as_str(), Some("filesystems_unmounted"))),
                    at156,
                    "not \"filesystems_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_filesystems_response(x155, at156)?;
            }
            _ => {
                return at156.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m10(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k157, x158) in v.as_object().into_iter().flatten() {
        let at159 = &At::Key(at, k157);
        match k157.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x158.as_str(), Some("block_mounted"))),
                    at159,
                    "not \"block_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_block_response(x158, at159)?;
            }
            _ => {
                return at159.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m11(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k160, x161) in v.as_object().into_iter().flatten() {
        let at162 = &At::Key(at, k160);
        match k160.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x161.as_str(), Some("block_unmounted"))),
                    at162,
                    "not \"block_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_block_response(x161, at162)?;
            }
            _ => {
                return at162.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m12(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k163, x164) in v.as_object().into_iter().flatten() {
        let at165 = &At::Key(at, k163);
        match k163.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x164.as_str(), Some("nfs_mounted"))),
                    at165,
                    "not \"nfs_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_nfs_response(x164, at165)?;
            }
            _ => {
                return at165.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m13(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k166, x167) in v.as_object().into_iter().flatten() {
        let at168 = &At::Key(at, k166);
        match k166.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x167.as_str(), Some("nfs_unmounted"))),
                    at168,
                    "not \"nfs_unmounted\"",
                )?;
            }
            "payload" => {
                check_unmount_nfs_response(x167, at168)?;
            }
            _ => {
                return at168.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m14(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k169, x170) in v.as_object().into_iter().flatten() {
        let at171 = &At::Key(at, k169);
        match k169.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x170.as_str(), Some("nfs_placeholders_placed"))),
                    at171,
                    "not \"nfs_placeholders_placed\"",
                )?;
            }
            "payload" => {
                check_place_nfs_placeholders_response(x170, at171)?;
            }
            _ => {
                return at171.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m15(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k172, x173) in v.as_object().into_iter().flatten() {
        let at174 = &At::Key(at, k172);
        match k172.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x173.as_str(), Some("toolkits_mounted"))),
                    at174,
                    "not \"toolkits_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_toolkits_response(x173, at174)?;
            }
            _ => {
                return at174.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m16(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k175, x176) in v.as_object().into_iter().flatten() {
        let at177 = &At::Key(at, k175);
        match k175.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x176.as_str(), Some("export_mounted"))),
                    at177,
                    "not \"export_mounted\"",
                )?;
            }
            "payload" => {
                check_mount_export_response(x176, at177)?;
            }
            _ => {
                return at177.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m17(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k178, x179) in v.as_object().into_iter().flatten() {
        let at180 = &At::Key(at, k178);
        match k178.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x179.as_str(), Some("guest_reclaimed"))),
                    at180,
                    "not \"guest_reclaimed\"",
                )?;
            }
            "payload" => {
                check_reclaim_guest_response(x179, at180)?;
            }
            _ => {
                return at180.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m18(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k181, x182) in v.as_object().into_iter().flatten() {
        let at183 = &At::Key(at, k181);
        match k181.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x182.as_str(), Some("guest_quiesced"))),
                    at183,
                    "not \"guest_quiesced\"",
                )?;
            }
            "payload" => {
                check_quiesce_guest_response(x182, at183)?;
            }
            _ => {
                return at183.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m19(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k184, x185) in v.as_object().into_iter().flatten() {
        let at186 = &At::Key(at, k184);
        match k184.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x185.as_str(), Some("guest_thawed"))),
                    at186,
                    "not \"guest_thawed\"",
                )?;
            }
            "payload" => {
                check_thaw_guest_response(x185, at186)?;
            }
            _ => {
                return at186.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m20(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x188.as_str(), Some("online_vcpus_set"))),
                    at189,
                    "not \"online_vcpus_set\"",
                )?;
            }
            "payload" => {
                check_set_online_vcpus_response(x188, at189)?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m21(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x191.as_str(), Some("online_memory_set"))),
                    at192,
                    "not \"online_memory_set\"",
                )?;
            }
            "payload" => {
                check_set_online_memory_response(x191, at192)?;
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m22(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x194.as_str(), Some("filesystem_devices_ready"))),
                    at195,
                    "not \"filesystem_devices_ready\"",
                )?;
            }
            "payload" => {
                check_wait_filesystem_devices_response(x194, at195)?;
            }
            _ => {
                return at195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m23(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k196, x197) in v.as_object().into_iter().flatten() {
        let at198 = &At::Key(at, k196);
        match k196.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x197.as_str(), Some("environment_set"))),
                    at198,
                    "not \"environment_set\"",
                )?;
            }
            "payload" => {
                check_environment_snapshot(x197, at198)?;
            }
            _ => {
                return at198.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m24(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k199, x200) in v.as_object().into_iter().flatten() {
        let at201 = &At::Key(at, k199);
        match k199.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x200.as_str(), Some("hooks_set"))),
                    at201,
                    "not \"hooks_set\"",
                )?;
            }
            _ => {
                return at201.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m25(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k202, x203) in v.as_object().into_iter().flatten() {
        let at204 = &At::Key(at, k202);
        match k202.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x203.as_str(), Some("metadata_served"))),
                    at204,
                    "not \"metadata_served\"",
                )?;
            }
            _ => {
                return at204.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m26(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k205, x206) in v.as_object().into_iter().flatten() {
        let at207 = &At::Key(at, k205);
        match k205.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x206.as_str(), Some("hook_ran"))),
                    at207,
                    "not \"hook_ran\"",
                )?;
            }
            "payload" => {
                check_run_hook_response(x206, at207)?;
            }
            _ => {
                return at207.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m27(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k208, x209) in v.as_object().into_iter().flatten() {
        let at210 = &At::Key(at, k208);
        match k208.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x209.as_str(), Some("application"))),
                    at210,
                    "not \"application\"",
                )?;
            }
            "payload" => {
                check_application_status(x209, at210)?;
            }
            _ => {
                return at210.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m28(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k211, x212) in v.as_object().into_iter().flatten() {
        let at213 = &At::Key(at, k211);
        match k211.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x212.as_str(), Some("exec_accepted"))),
                    at213,
                    "not \"exec_accepted\"",
                )?;
            }
            "payload" => {
                check_exec_accepted(x212, at213)?;
            }
            _ => {
                return at213.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m29(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k214, x215) in v.as_object().into_iter().flatten() {
        let at216 = &At::Key(at, k214);
        match k214.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x215.as_str(), Some("session_created"))),
                    at216,
                    "not \"session_created\"",
                )?;
            }
            "payload" => {
                check_create_session_response(x215, at216)?;
            }
            _ => {
                return at216.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m30(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x218.as_str(), Some("session_input_accepted"))),
                    at219,
                    "not \"session_input_accepted\"",
                )?;
            }
            _ => {
                return at219.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m31(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k220, x221) in v.as_object().into_iter().flatten() {
        let at222 = &At::Key(at, k220);
        match k220.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x221.as_str(), Some("pty_resized"))),
                    at222,
                    "not \"pty_resized\"",
                )?;
            }
            _ => {
                return at222.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m32(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x224.as_str(), Some("session_closed"))),
                    at225,
                    "not \"session_closed\"",
                )?;
            }
            "payload" => {
                check_close_session_response(x224, at225)?;
            }
            _ => {
                return at225.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m33(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x227.as_str(), Some("attached"))),
                    at228,
                    "not \"attached\"",
                )?;
            }
            "payload" => {
                check_attach_response(x227, at228)?;
            }
            _ => {
                return at228.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m34(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x230.as_str(), Some("upload_opened"))),
                    at231,
                    "not \"upload_opened\"",
                )?;
            }
            "payload" => {
                check_upload_opened(x230, at231)?;
            }
            _ => {
                return at231.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m35(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x233.as_str(), Some("download_opened"))),
                    at234,
                    "not \"download_opened\"",
                )?;
            }
            "payload" => {
                check_download_opened(x233, at234)?;
            }
            _ => {
                return at234.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m36(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x236.as_str(), Some("upload_completed"))),
                    at237,
                    "not \"upload_completed\"",
                )?;
            }
            "payload" => {
                check_transfer_result(x236, at237)?;
            }
            _ => {
                return at237.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m37(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x239.as_str(), Some("file_stat"))),
                    at240,
                    "not \"file_stat\"",
                )?;
            }
            "payload" => {
                check_file_stat_response(x239, at240)?;
            }
            _ => {
                return at240.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m38(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x242.as_str(), Some("file_watch_started"))),
                    at243,
                    "not \"file_watch_started\"",
                )?;
            }
            "payload" => {
                check_file_watch_response(x242, at243)?;
            }
            _ => {
                return at243.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m39(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x245.as_str(), Some("workspace_created"))),
                    at246,
                    "not \"workspace_created\"",
                )?;
            }
            "payload" => {
                check_workspace_create_response(x245, at246)?;
            }
            _ => {
                return at246.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m40(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x248.as_str(), Some("workspace_diff"))),
                    at249,
                    "not \"workspace_diff\"",
                )?;
            }
            "payload" => {
                check_workspace_diff_response(x248, at249)?;
            }
            _ => {
                return at249.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m41(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k250, x251) in v.as_object().into_iter().flatten() {
        let at252 = &At::Key(at, k250);
        match k250.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x251.as_str(), Some("workspace_committed"))),
                    at252,
                    "not \"workspace_committed\"",
                )?;
            }
            "payload" => {
                check_workspace_commit_response(x251, at252)?;
            }
            _ => {
                return at252.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_response_m42(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    refuse(missing(v, "payload"), at, "missing field payload")?;
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "operation" => {
                refuse(
                    !(matches!(x254.as_str(), Some("workspace_deleted"))),
                    at255,
                    "not \"workspace_deleted\"",
                )?;
            }
            "payload" => {
                check_workspace_delete_response(x254, at255)?;
            }
            _ => {
                return at255.fail("unknown field");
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
        + usize::from(check_agent_response_m42(v, at).is_ok());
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
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "probe" => {
                check_application_probe(x257, at258)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 100), at258, "below 100")?;
                refuse(above(x257, 60000), at258, "above 60000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 1000), at258, "below 1000")?;
                refuse(above(x257, 1800000), at258, "above 1800000")?;
            }
            _ => {
                return at258.fail("unknown field");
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
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "generation" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            "phase" => {
                check_application_phase(x260, at261)?;
            }
            "environment_epoch" => {
                refuse(!(x260.is_string()), at261, "not string")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            "failure" => {
                refuse(!(x260.is_string()), at261, "not string")?;
            }
            "operation_id" => {
                refuse(!(x260.is_string()), at261, "not string")?;
            }
            _ => {
                return at261.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "argv" => {
                refuse(!(x263.is_array()), at264, "not array")?;
                refuse(items_below(x263, 1), at264, "fewer than 1 items")?;
                refuse(items_above(x263, 256), at264, "more than 256 items")?;
                for (i, x265) in x263.as_array().into_iter().flatten().enumerate() {
                    let at266 = &At::Index(at264, i);
                    refuse(!(x265.is_string()), at266, "not string")?;
                    refuse(chars_below(x265, 1), at266, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x265, 4096),
                        at266,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 100), at264, "below 100")?;
                refuse(above(x263, 60000), at264, "above 60000")?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_attach_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    for (k267, x268) in v.as_object().into_iter().flatten() {
        let at269 = &At::Key(at, k267);
        match k267.as_str() {
            "kind" => {
                check_process_kind(x268, at269)?;
            }
            "id" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 1), at269, "below 1")?;
            }
            "output" => {
                refuse(!(x268.is_array()), at269, "not array")?;
                refuse(items_above(x268, 3), at269, "more than 3 items")?;
                for (i, x270) in x268.as_array().into_iter().flatten().enumerate() {
                    let at271 = &At::Index(at269, i);
                    check_stream_offset(x270, at271)?;
                }
            }
            _ => {
                return at269.fail("unknown field");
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
    for (k272, x273) in v.as_object().into_iter().flatten() {
        let at274 = &At::Key(at, k272);
        match k272.as_str() {
            "kind" => {
                check_process_kind(x273, at274)?;
            }
            "id" => {
                refuse(!(is_integer(x273)), at274, "not integer")?;
                refuse(below(x273, 1), at274, "below 1")?;
            }
            "output" => {
                refuse(!(x273.is_array()), at274, "not array")?;
                refuse(items_above(x273, 3), at274, "more than 3 items")?;
                for (i, x275) in x273.as_array().into_iter().flatten().enumerate() {
                    let at276 = &At::Index(at274, i);
                    check_stream_replay(x275, at276)?;
                }
            }
            "input_offset" => {
                refuse(!(is_integer(x273)), at274, "not integer")?;
                refuse(below(x273, 0), at274, "below 0")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x273)), at274, "not integer")?;
                refuse(below(x273, -1), at274, "below -1")?;
                refuse(above(x273, 4294967295), at274, "above 4294967295")?;
            }
            _ => {
                return at274.fail("unknown field");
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
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "owner" => {
                refuse(!(x278.is_string()), at279, "not string")?;
                refuse(chars_below(x278, 1), at279, "shorter than 1 characters")?;
                refuse(chars_above(x278, 32), at279, "longer than 32 characters")?;
            }
            "mode" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
                refuse(above(x278, 4095), at279, "above 4095")?;
            }
            _ => {
                return at279.fail("unknown field");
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
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 0), at282, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 0), at282, "below 0")?;
            }
            _ => {
                return at282.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_close_session_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "session_id" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            _ => {
                return at285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_close_session_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "closed"), at, "missing field closed")?;
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "closed" => {
                refuse(!(x287.is_boolean()), at288, "not boolean")?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "argv" => {
                refuse(!(x290.is_array()), at291, "not array")?;
                refuse(items_below(x290, 1), at291, "fewer than 1 items")?;
                for (i, x292) in x290.as_array().into_iter().flatten().enumerate() {
                    let at293 = &At::Index(at291, i);
                    refuse(!(x292.is_string()), at293, "not string")?;
                }
            }
            "columns" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 1), at291, "below 1")?;
                refuse(above(x290, 65535), at291, "above 65535")?;
            }
            "cwd" => {
                refuse(!(x290.is_string()), at291, "not string")?;
                refuse(chars_below(x290, 1), at291, "shorter than 1 characters")?;
            }
            "env" => {
                refuse(!(x290.is_object()), at291, "not object")?;
                for (k294, x295) in x290.as_object().into_iter().flatten() {
                    let at296 = &At::Key(at291, k294);
                    refuse(!(x295.is_string()), at296, "not string")?;
                }
            }
            "kind" => {
                check_session_kind(x290, at291)?;
            }
            "rows" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 1), at291, "below 1")?;
                refuse(above(x290, 65535), at291, "above 65535")?;
            }
            "run_as" => {
                check_run_as(x290, at291)?;
            }
            "confinement" => {
                check_confinement(x290, at291)?;
            }
            _ => {
                return at291.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_create_session_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k297, x298) in v.as_object().into_iter().flatten() {
        let at299 = &At::Key(at, k297);
        match k297.as_str() {
            "kind" => {
                check_session_kind(x298, at299)?;
            }
            "session_id" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 1), at299, "below 1")?;
            }
            _ => {
                return at299.fail("unknown field");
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
    for (k300, x301) in v.as_object().into_iter().flatten() {
        let at302 = &At::Key(at, k300);
        match k300.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
                refuse(above(x301, 1000), at302, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
                refuse(above(x301, 1000), at302, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
                refuse(above(x301, 1000), at302, "above 1000")?;
            }
            _ => {
                return at302.fail("unknown field");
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
    for (k303, x304) in v.as_object().into_iter().flatten() {
        let at305 = &At::Key(at, k303);
        match k303.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, 0), at305, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, 0), at305, "below 0")?;
            }
            "rescued" => {
                refuse(!(x304.is_boolean()), at305, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x304.is_boolean()), at305, "not boolean")?;
            }
            _ => {
                return at305.fail("unknown field");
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
    for (k306, x307) in v.as_object().into_iter().flatten() {
        let at308 = &At::Key(at, k306);
        match k306.as_str() {
            "anon_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "total_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            _ => {
                return at308.fail("unknown field");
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
    for (k309, x310) in v.as_object().into_iter().flatten() {
        let at311 = &At::Key(at, k309);
        match k309.as_str() {
            "pid" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 1), at311, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 0), at311, "below 0")?;
            }
            "state" => {
                refuse(!(x310.is_string()), at311, "not string")?;
                refuse(chars_above(x310, 1), at311, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x310.is_string()), at311, "not string")?;
                refuse(chars_above(x310, 64), at311, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 0), at311, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 0), at311, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 0), at311, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, -1000), at311, "below -1000")?;
                refuse(above(x310, 1000), at311, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x310.is_string()), at311, "not string")?;
                refuse(chars_above(x310, 256), at311, "longer than 256 characters")?;
            }
            _ => {
                return at311.fail("unknown field");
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
    for (k312, x313) in v.as_object().into_iter().flatten() {
        let at314 = &At::Key(at, k312);
        match k312.as_str() {
            "seq" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "trigger" => {
                check_diagnostic_trigger(x313, at314)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "truncated" => {
                refuse(!(x313.is_boolean()), at314, "not boolean")?;
            }
            "cpu" => {
                check_diagnostic_cpu(x313, at314)?;
            }
            "memory" => {
                check_diagnostic_memory(x313, at314)?;
            }
            "workload" => {
                check_diagnostic_workload(x313, at314)?;
            }
            "guard" => {
                check_diagnostic_guard(x313, at314)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "top" => {
                refuse(!(x313.is_array()), at314, "not array")?;
                refuse(items_above(x313, 64), at314, "more than 64 items")?;
                for (i, x315) in x313.as_array().into_iter().flatten().enumerate() {
                    let at316 = &At::Index(at314, i);
                    check_diagnostic_process(x315, at316)?;
                }
            }
            "kills" => {
                refuse(!(x313.is_array()), at314, "not array")?;
                refuse(items_above(x313, 32), at314, "more than 32 items")?;
                for (i, x317) in x313.as_array().into_iter().flatten().enumerate() {
                    let at318 = &At::Index(at314, i);
                    check_oom_kill(x317, at318)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x313.is_array()), at314, "not array")?;
                refuse(items_above(x313, 32), at314, "more than 32 items")?;
                for (i, x319) in x313.as_array().into_iter().flatten().enumerate() {
                    let at320 = &At::Index(at314, i);
                    refuse(!(x319.is_string()), at320, "not string")?;
                    refuse(chars_above(x319, 256), at320, "longer than 256 characters")?;
                }
            }
            _ => {
                return at314.fail("unknown field");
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
    for (k321, x322) in v.as_object().into_iter().flatten() {
        let at323 = &At::Key(at, k321);
        match k321.as_str() {
            "anon_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "current_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 0), at323, "below 0")?;
            }
            "shmem_bytes" => {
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

fn check_download_opened(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transfer_id"), at, "missing field transfer_id")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    refuse(missing(v, "size"), at, "missing field size")?;
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "transfer_id" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "offset" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "size" => {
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

fn check_download_transfer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "window"), at, "missing field window")?;
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "kind" => {
                refuse(!(x328.is_string()), at329, "not string")?;
                refuse(
                    !(matches!(x328.as_str(), Some("download"))),
                    at329,
                    "not a value of the enumeration",
                )?;
            }
            "offset" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "length" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            "window" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            _ => {
                return at329.fail("unknown field");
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
    for (k330, x331) in v.as_object().into_iter().flatten() {
        let at332 = &At::Key(at, k330);
        match k330.as_str() {
            "epoch" => {
                refuse(!(x331.is_string()), at332, "not string")?;
                refuse(!fits(&RE_1, x331), at332, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "env" => {
                refuse(!(x331.is_object()), at332, "not object")?;
                refuse(fields_above(x331, 128), at332, "more than 128 fields")?;
                for (k333, x334) in x331.as_object().into_iter().flatten() {
                    let at335 = &At::Key(at332, k333);
                    refuse(!(x334.is_string()), at335, "not string")?;
                    refuse(
                        chars_above(x334, 32768),
                        at335,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
                refuse(above(x331, 4294967294), at332, "above 4294967294")?;
            }
            _ => {
                return at332.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exchange_marks(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hello_us"), at, "missing field hello_us")?;
    refuse(missing(v, "ready_us"), at, "missing field ready_us")?;
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "accepted_uptime_us" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "hello_us" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "ready_us" => {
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

fn check_exec_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "started"), at, "missing field started")?;
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "started" => {
                refuse(!(x340.is_boolean()), at341, "not boolean")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 1), at341, "below 1")?;
            }
            _ => {
                return at341.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_hook_action(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k342, x343) in v.as_object().into_iter().flatten() {
        let at344 = &At::Key(at, k342);
        match k342.as_str() {
            "kind" => {
                refuse(!(x343.is_string()), at344, "not string")?;
                refuse(
                    !(matches!(x343.as_str(), Some("exec"))),
                    at344,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x343.is_array()), at344, "not array")?;
                refuse(items_below(x343, 1), at344, "fewer than 1 items")?;
                refuse(items_above(x343, 256), at344, "more than 256 items")?;
                for (i, x345) in x343.as_array().into_iter().flatten().enumerate() {
                    let at346 = &At::Index(at344, i);
                    refuse(!(x345.is_string()), at346, "not string")?;
                    refuse(chars_below(x345, 1), at346, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x345, 4096),
                        at346,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at344.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k347, x348) in v.as_object().into_iter().flatten() {
        let at349 = &At::Key(at, k347);
        match k347.as_str() {
            "argv" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(items_below(x348, 1), at349, "fewer than 1 items")?;
                for (i, x350) in x348.as_array().into_iter().flatten().enumerate() {
                    let at351 = &At::Index(at349, i);
                    refuse(!(x350.is_string()), at351, "not string")?;
                }
            }
            "cwd" => {
                refuse(!(x348.is_string()), at349, "not string")?;
                refuse(chars_below(x348, 1), at349, "shorter than 1 characters")?;
            }
            "env" => {
                refuse(!(x348.is_object()), at349, "not object")?;
                for (k352, x353) in x348.as_object().into_iter().flatten() {
                    let at354 = &At::Key(at349, k352);
                    refuse(!(x353.is_string()), at354, "not string")?;
                }
            }
            "run_as" => {
                check_run_as(x348, at349)?;
            }
            "confinement" => {
                check_confinement(x348, at349)?;
            }
            "name" => {
                refuse(!(x348.is_string()), at349, "not string")?;
                refuse(chars_below(x348, 1), at349, "shorter than 1 characters")?;
                refuse(chars_above(x348, 128), at349, "longer than 128 characters")?;
            }
            "supervision" => {
                check_supervision(x348, at349)?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, -1000), at349, "below -1000")?;
                refuse(above(x348, 1000), at349, "above 1000")?;
            }
            _ => {
                return at349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_exec_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "execution_id" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 1), at357, "below 1")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, -1), at357, "below -1")?;
                refuse(above(x356, 4294967295), at357, "above 4294967295")?;
            }
            "setup_error" => {
                refuse(!(x356.is_string()), at357, "not string")?;
            }
            "oom_killed" => {
                refuse(!(x356.is_boolean()), at357, "not boolean")?;
            }
            _ => {
                return at357.fail("unknown field");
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
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "follow_symlinks" => {
                refuse(!(x359.is_boolean()), at360, "not boolean")?;
            }
            "path" => {
                refuse(!(x359.is_string()), at360, "not string")?;
                refuse(chars_below(x359, 1), at360, "shorter than 1 characters")?;
            }
            _ => {
                return at360.fail("unknown field");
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
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "kind" => {
                check_file_kind(x362, at363)?;
            }
            "mode" => {
                let matched = usize::from(check_file_stat_response_m1(x362, at363).is_ok())
                    + usize::from(x362.is_null());
                refuse(
                    matched != 1,
                    at363,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "modified_unix_nanos" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "path" => {
                refuse(!(x362.is_string()), at363, "not string")?;
            }
            "size" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "windows_attributes" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            _ => {
                return at363.fail("unknown field");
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
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "kind" => {
                check_watch_event_kind(x365, at366)?;
            }
            "path" => {
                refuse(!(x365.is_string()), at366, "not string")?;
            }
            "watch_id" => {
                refuse(!(is_integer(x365)), at366, "not integer")?;
                refuse(below(x365, 1), at366, "below 1")?;
            }
            _ => {
                return at366.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_watch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "path" => {
                refuse(!(x368.is_string()), at369, "not string")?;
                refuse(chars_below(x368, 1), at369, "shorter than 1 characters")?;
            }
            "recursive" => {
                refuse(!(x368.is_boolean()), at369, "not boolean")?;
            }
            _ => {
                return at369.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_file_watch_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "watch_id"), at, "missing field watch_id")?;
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "watch_id" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            _ => {
                return at372.fail("unknown field");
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
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "lease_ms" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1000), at375, "below 1000")?;
                refuse(above(x374, 3600000), at375, "above 3600000")?;
            }
            "period_ms" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1000), at375, "below 1000")?;
                refuse(above(x374, 60000), at375, "above 60000")?;
            }
            "top_n" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
                refuse(above(x374, 32), at375, "above 32")?;
            }
            "include_cmdline" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
                refuse(above(x374, 100), at375, "above 100")?;
            }
            "ack_offer" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            "sentry" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            _ => {
                return at375.fail("unknown field");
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
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "samples" => {
                refuse(!(x377.is_array()), at378, "not array")?;
                refuse(items_above(x377, 64), at378, "more than 64 items")?;
                for (i, x379) in x377.as_array().into_iter().flatten().enumerate() {
                    let at380 = &At::Index(at378, i);
                    check_diagnostic_sample(x379, at380)?;
                }
            }
            "overwritten" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 0), at378, "below 0")?;
            }
            "offer" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 0), at378, "below 0")?;
            }
            "sentries" => {
                refuse(!(x377.is_array()), at378, "not array")?;
                refuse(items_above(x377, 64), at378, "more than 64 items")?;
                for (i, x381) in x377.as_array().into_iter().flatten().enumerate() {
                    let at382 = &At::Index(at378, i);
                    check_sentry_diagnostics(x381, at382)?;
                }
            }
            _ => {
                return at378.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_get_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k383, x384) in v.as_object().into_iter().flatten() {
        let at385 = &At::Key(at, k383);
        match k383.as_str() {
            "containers" => {
                refuse(!(x384.is_array()), at385, "not array")?;
                refuse(items_above(x384, 64), at385, "more than 64 items")?;
                for (i, x386) in x384.as_array().into_iter().flatten().enumerate() {
                    let at387 = &At::Index(at385, i);
                    refuse(!(x386.is_string()), at387, "not string")?;
                    refuse(
                        chars_above(x386, 1024),
                        at387,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at385.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_get_sentry_dumps_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k388, x389) in v.as_object().into_iter().flatten() {
        let at390 = &At::Key(at, k388);
        match k388.as_str() {
            "sentries" => {
                refuse(!(x389.is_array()), at390, "not array")?;
                refuse(items_above(x389, 64), at390, "more than 64 items")?;
                for (i, x391) in x389.as_array().into_iter().flatten().enumerate() {
                    let at392 = &At::Index(at390, i);
                    check_sentry_diagnostics(x391, at392)?;
                }
            }
            _ => {
                return at390.fail("unknown field");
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
    for (k393, x394) in v.as_object().into_iter().flatten() {
        let at395 = &At::Key(at, k393);
        match k393.as_str() {
            "address" => {
                refuse(!(x394.is_string()), at395, "not string")?;
            }
            "prefix_len" => {
                refuse(!(is_integer(x394)), at395, "not integer")?;
                refuse(below(x394, 0), at395, "below 0")?;
                refuse(above(x394, 128), at395, "above 128")?;
            }
            "gateway" => {
                refuse(!(x394.is_string()), at395, "not string")?;
            }
            _ => {
                return at395.fail("unknown field");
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
    for (k396, x397) in v.as_object().into_iter().flatten() {
        let at398 = &At::Key(at, k396);
        match k396.as_str() {
            "op" => {
                refuse(
                    !(matches!(x397.as_str(), Some("hello_ack"))),
                    at398,
                    "not \"hello_ack\"",
                )?;
            }
            "wire" => {
                check_agent_wire(x397, at398)?;
            }
            "agent" => {
                refuse(!(x397.is_string()), at398, "not string")?;
            }
            _ => {
                return at398.fail("unknown field");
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
    for (k399, x400) in v.as_object().into_iter().flatten() {
        let at401 = &At::Key(at, k399);
        match k399.as_str() {
            "op" => {
                refuse(
                    !(matches!(x400.as_str(), Some("ready"))),
                    at401,
                    "not \"ready\"",
                )?;
            }
            "boot" => {
                check_boot_marks(x400, at401)?;
            }
            "rootfs" => {
                check_rootfs_state(x400, at401)?;
            }
            "exchange" => {
                check_exchange_marks(x400, at401)?;
            }
            "restored" => {
                refuse(!(x400.is_string()), at401, "not string")?;
            }
            "vm_generation_device" => {
                refuse(!(x400.is_boolean()), at401, "not boolean")?;
            }
            "hooks" => {
                check_hook_points(x400, at401)?;
            }
            _ => {
                return at401.fail("unknown field");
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
    for (k402, x403) in v.as_object().into_iter().flatten() {
        let at404 = &At::Key(at, k402);
        match k402.as_str() {
            "op" => {
                refuse(
                    !(matches!(x403.as_str(), Some("response"))),
                    at404,
                    "not \"response\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x403)), at404, "not integer")?;
                refuse(below(x403, 0), at404, "below 0")?;
            }
            "response" => {
                check_agent_response(x403, at404)?;
            }
            _ => {
                return at404.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    for (k405, x406) in v.as_object().into_iter().flatten() {
        let at407 = &At::Key(at, k405);
        match k405.as_str() {
            "op" => {
                refuse(
                    !(matches!(x406.as_str(), Some("response_data"))),
                    at407,
                    "not \"response_data\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
                refuse(below(x406, 0), at407, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
                refuse(below(x406, 0), at407, "below 0")?;
            }
            "data" => {
                refuse(!(x406.is_string()), at407, "not string")?;
            }
            _ => {
                return at407.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k408, x409) in v.as_object().into_iter().flatten() {
        let at410 = &At::Key(at, k408);
        match k408.as_str() {
            "op" => {
                refuse(
                    !(matches!(x409.as_str(), Some("stdout"))),
                    at410,
                    "not \"stdout\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x409)), at410, "not integer")?;
                refuse(below(x409, 0), at410, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x409)), at410, "not integer")?;
                refuse(below(x409, 0), at410, "below 0")?;
            }
            "data" => {
                refuse(!(x409.is_string()), at410, "not string")?;
            }
            _ => {
                return at410.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m6(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "op" => {
                refuse(
                    !(matches!(x412.as_str(), Some("stderr"))),
                    at413,
                    "not \"stderr\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 0), at413, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 0), at413, "below 0")?;
            }
            "data" => {
                refuse(!(x412.is_string()), at413, "not string")?;
            }
            _ => {
                return at413.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m7(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "op" => {
                refuse(
                    !(matches!(x415.as_str(), Some("exit"))),
                    at416,
                    "not \"exit\"",
                )?;
            }
            "result" => {
                check_exec_result(x415, at416)?;
            }
            _ => {
                return at416.fail("unknown field");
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
    for (k417, x418) in v.as_object().into_iter().flatten() {
        let at419 = &At::Key(at, k417);
        match k417.as_str() {
            "op" => {
                refuse(
                    !(matches!(x418.as_str(), Some("session_output"))),
                    at419,
                    "not \"session_output\"",
                )?;
            }
            "session_id" => {
                refuse(!(is_integer(x418)), at419, "not integer")?;
                refuse(below(x418, 0), at419, "below 0")?;
            }
            "stream" => {
                check_output_stream(x418, at419)?;
            }
            "offset" => {
                refuse(!(is_integer(x418)), at419, "not integer")?;
                refuse(below(x418, 0), at419, "below 0")?;
            }
            "data" => {
                refuse(!(x418.is_string()), at419, "not string")?;
            }
            _ => {
                return at419.fail("unknown field");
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
    for (k420, x421) in v.as_object().into_iter().flatten() {
        let at422 = &At::Key(at, k420);
        match k420.as_str() {
            "op" => {
                refuse(
                    !(matches!(x421.as_str(), Some("session_exit"))),
                    at422,
                    "not \"session_exit\"",
                )?;
            }
            "session_id" => {
                refuse(!(is_integer(x421)), at422, "not integer")?;
                refuse(below(x421, 0), at422, "below 0")?;
            }
            "exit_code" => {
                refuse(!(is_integer(x421)), at422, "not integer")?;
            }
            "setup_error" => {
                refuse(!(x421.is_string()), at422, "not string")?;
            }
            "oom_killed" => {
                refuse(!(x421.is_boolean()), at422, "not boolean")?;
            }
            _ => {
                return at422.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m10(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "event"), at, "missing field event")?;
    for (k423, x424) in v.as_object().into_iter().flatten() {
        let at425 = &At::Key(at, k423);
        match k423.as_str() {
            "op" => {
                refuse(
                    !(matches!(x424.as_str(), Some("file_watch_event"))),
                    at425,
                    "not \"file_watch_event\"",
                )?;
            }
            "event" => {
                check_file_watch_event(x424, at425)?;
            }
            _ => {
                return at425.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m11(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k426, x427) in v.as_object().into_iter().flatten() {
        let at428 = &At::Key(at, k426);
        match k426.as_str() {
            "op" => {
                refuse(
                    !(matches!(x427.as_str(), Some("error"))),
                    at428,
                    "not \"error\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x427)), at428, "not integer")?;
                refuse(below(x427, 0), at428, "below 0")?;
            }
            "error" => {
                check_agent_error(x427, at428)?;
            }
            _ => {
                return at428.fail("unknown field");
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
    for (k429, x430) in v.as_object().into_iter().flatten() {
        let at431 = &At::Key(at, k429);
        match k429.as_str() {
            "op" => {
                refuse(
                    !(matches!(x430.as_str(), Some("input_refused"))),
                    at431,
                    "not \"input_refused\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 0), at431, "below 0")?;
            }
            "accepted" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 0), at431, "below 0")?;
            }
            _ => {
                return at431.fail("unknown field");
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
    for (k432, x433) in v.as_object().into_iter().flatten() {
        let at434 = &At::Key(at, k432);
        match k432.as_str() {
            "op" => {
                refuse(
                    !(matches!(x433.as_str(), Some("transfer_ended"))),
                    at434,
                    "not \"transfer_ended\"",
                )?;
            }
            "transfer_id" => {
                refuse(!(is_integer(x433)), at434, "not integer")?;
                refuse(below(x433, 0), at434, "below 0")?;
            }
            "result" => {
                check_transfer_result(x433, at434)?;
            }
            _ => {
                return at434.fail("unknown field");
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
    for (k435, x436) in v.as_object().into_iter().flatten() {
        let at437 = &At::Key(at, k435);
        match k435.as_str() {
            "op" => {
                refuse(
                    !(matches!(x436.as_str(), Some("transfer_failed"))),
                    at437,
                    "not \"transfer_failed\"",
                )?;
            }
            "transfer_id" => {
                refuse(!(is_integer(x436)), at437, "not integer")?;
                refuse(below(x436, 0), at437, "below 0")?;
            }
            "error" => {
                check_agent_error(x436, at437)?;
            }
            _ => {
                return at437.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_frame_m15(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    for (k438, x439) in v.as_object().into_iter().flatten() {
        let at440 = &At::Key(at, k438);
        match k438.as_str() {
            "op" => {
                refuse(
                    !(matches!(x439.as_str(), Some("keepalive"))),
                    at440,
                    "not \"keepalive\"",
                )?;
            }
            _ => {
                return at440.fail("unknown field");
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
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "mtu" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 1280), at443, "below 1280")?;
                refuse(above(x442, 65535), at443, "above 65535")?;
            }
            "gateway_mac" => {
                refuse(!(x442.is_string()), at443, "not string")?;
            }
            "ipv4" => {
                check_guest_address(x442, at443)?;
            }
            "ipv6" => {
                check_guest_address(x442, at443)?;
            }
            "dns" => {
                refuse(!(x442.is_string()), at443, "not string")?;
            }
            _ => {
                return at443.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hardened_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "kind" => {
                refuse(!(x445.is_string()), at446, "not string")?;
                refuse(
                    !(matches!(x445.as_str(), Some("hardened"))),
                    at446,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_hello(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "wire"), at, "missing field wire")?;
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "wire" => {
                check_agent_wire(x448, at449)?;
            }
            "restore" => {
                check_restore_seed(x448, at449)?;
            }
            "reclaim_min_age_ms" => {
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

fn check_hook(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "action"), at, "missing field action")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "on_failure"), at, "missing field on_failure")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "action" => {
                check_hook_action(x451, at452)?;
            }
            "mode" => {
                check_hook_mode(x451, at452)?;
            }
            "on_failure" => {
                check_hook_failure(x451, at452)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x451)), at452, "not integer")?;
                refuse(below(x451, 100), at452, "below 100")?;
                refuse(above(x451, 600000), at452, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_expiry_hook_abort(x451, at452)?;
            }
            _ => {
                return at452.fail("unknown field");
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
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "before_checkpoint" => {
                refuse(!(x454.is_boolean()), at455, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x454.is_boolean()), at455, "not boolean")?;
            }
            _ => {
                return at455.fail("unknown field");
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
    for (k456, x457) in v.as_object().into_iter().flatten() {
        let at458 = &At::Key(at, k456);
        match k456.as_str() {
            "point" => {
                check_hook_point(x457, at458)?;
            }
            "reason" => {
                check_hook_reason(x457, at458)?;
            }
            "outcome" => {
                check_hook_outcome(x457, at458)?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x457)), at458, "not integer")?;
                refuse(below(x457, 0), at458, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x457)), at458, "not integer")?;
                refuse(below(x457, 0), at458, "below 0")?;
            }
            _ => {
                return at458.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "wire"), at, "missing field wire")?;
    for (k459, x460) in v.as_object().into_iter().flatten() {
        let at461 = &At::Key(at, k459);
        match k459.as_str() {
            "op" => {
                refuse(
                    !(matches!(x460.as_str(), Some("hello"))),
                    at461,
                    "not \"hello\"",
                )?;
            }
            "wire" => {
                check_agent_wire(x460, at461)?;
            }
            "restore" => {
                check_restore_seed(x460, at461)?;
            }
            "reclaim_min_age_ms" => {
                refuse(!(is_integer(x460)), at461, "not integer")?;
                refuse(below(x460, 0), at461, "below 0")?;
            }
            _ => {
                return at461.fail("unknown field");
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
    for (k462, x463) in v.as_object().into_iter().flatten() {
        let at464 = &At::Key(at, k462);
        match k462.as_str() {
            "op" => {
                refuse(
                    !(matches!(x463.as_str(), Some("request"))),
                    at464,
                    "not \"request\"",
                )?;
            }
            "request_id" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 0), at464, "below 0")?;
            }
            "idempotency_key" => {
                refuse(!(x463.is_string()), at464, "not string")?;
                refuse(chars_below(x463, 1), at464, "shorter than 1 characters")?;
                refuse(chars_above(x463, 128), at464, "longer than 128 characters")?;
            }
            "request" => {
                check_agent_request(x463, at464)?;
            }
            _ => {
                return at464.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k465, x466) in v.as_object().into_iter().flatten() {
        let at467 = &At::Key(at, k465);
        match k465.as_str() {
            "op" => {
                refuse(
                    !(matches!(x466.as_str(), Some("execution_input"))),
                    at467,
                    "not \"execution_input\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x466)), at467, "not integer")?;
                refuse(below(x466, 0), at467, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x466)), at467, "not integer")?;
                refuse(below(x466, 0), at467, "below 0")?;
            }
            "data" => {
                refuse(!(x466.is_string()), at467, "not string")?;
            }
            "eof" => {
                refuse(!(x466.is_boolean()), at467, "not boolean")?;
            }
            _ => {
                return at467.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m4(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k468, x469) in v.as_object().into_iter().flatten() {
        let at470 = &At::Key(at, k468);
        match k468.as_str() {
            "op" => {
                refuse(
                    !(matches!(x469.as_str(), Some("kill_execution"))),
                    at470,
                    "not \"kill_execution\"",
                )?;
            }
            "execution_id" => {
                refuse(!(is_integer(x469)), at470, "not integer")?;
                refuse(below(x469, 0), at470, "below 0")?;
            }
            "grace_ms" => {
                refuse(!(is_integer(x469)), at470, "not integer")?;
                refuse(below(x469, 0), at470, "below 0")?;
            }
            _ => {
                return at470.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_host_frame_m5(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "op"), at, "missing field op")?;
    for (k471, x472) in v.as_object().into_iter().flatten() {
        let at473 = &At::Key(at, k471);
        match k471.as_str() {
            "op" => {
                refuse(
                    !(matches!(x472.as_str(), Some("keepalive"))),
                    at473,
                    "not \"keepalive\"",
                )?;
            }
            _ => {
                return at473.fail("unknown field");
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
    for (k474, x475) in v.as_object().into_iter().flatten() {
        let at476 = &At::Key(at, k474);
        match k474.as_str() {
            "kind" => {
                refuse(!(x475.is_string()), at476, "not string")?;
                refuse(
                    !(matches!(x475.as_str(), Some("http"))),
                    at476,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x475)), at476, "not integer")?;
                refuse(below(x475, 1), at476, "below 1")?;
                refuse(above(x475, 65535), at476, "above 65535")?;
            }
            "path" => {
                refuse(!(x475.is_string()), at476, "not string")?;
                refuse(
                    chars_above(x475, 2048),
                    at476,
                    "longer than 2048 characters",
                )?;
                refuse(
                    !fits(&RE_2, x475),
                    at476,
                    "does not match ^/[\\x21-\\x7e]*$",
                )?;
            }
            _ => {
                return at476.fail("unknown field");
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
    for (k477, x478) in v.as_object().into_iter().flatten() {
        let at479 = &At::Key(at, k477);
        match k477.as_str() {
            "kind" => {
                refuse(!(x478.is_string()), at479, "not string")?;
                refuse(
                    !(matches!(x478.as_str(), Some("http"))),
                    at479,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x478)), at479, "not integer")?;
                refuse(below(x478, 1), at479, "below 1")?;
                refuse(above(x478, 65535), at479, "above 65535")?;
            }
            "path" => {
                refuse(!(x478.is_string()), at479, "not string")?;
                refuse(
                    chars_above(x478, 2048),
                    at479,
                    "longer than 2048 characters",
                )?;
                refuse(
                    !fits(&RE_2, x478),
                    at479,
                    "does not match ^/[\\x21-\\x7e]*$",
                )?;
            }
            _ => {
                return at479.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kernel_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k480, x481) in v.as_object().into_iter().flatten() {
        let at482 = &At::Key(at, k480);
        match k480.as_str() {
            "kind" => {
                refuse(!(x481.is_string()), at482, "not string")?;
                refuse(
                    !(matches!(x481.as_str(), Some("kernel"))),
                    at482,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at482.fail("unknown field");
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
    for (k483, x484) in v.as_object().into_iter().flatten() {
        let at485 = &At::Key(at, k483);
        match k483.as_str() {
            "probe" => {
                check_liveness_probe(x484, at485)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 1000), at485, "below 1000")?;
                refuse(above(x484, 600000), at485, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 100), at485, "below 100")?;
                refuse(above(x484, 60000), at485, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 1), at485, "below 1")?;
                refuse(above(x484, 100), at485, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 0), at485, "below 0")?;
                refuse(above(x484, 3600000), at485, "above 3600000")?;
            }
            _ => {
                return at485.fail("unknown field");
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
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "load1_milli" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "memory_scope" => {
                check_memory_metric_scope(x487, at488)?;
            }
            "process_count" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "uptime_us" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 32), at488, "more than 32 items")?;
                for (i, x489) in x487.as_array().into_iter().flatten().enumerate() {
                    let at490 = &At::Index(at488, i);
                    check_oom_kill(x489, at490)?;
                }
            }
            "supervised" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 32), at488, "more than 32 items")?;
                for (i, x491) in x487.as_array().into_iter().flatten().enumerate() {
                    let at492 = &At::Index(at488, i);
                    check_supervised_command(x491, at492)?;
                }
            }
            "hooks" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 2), at488, "more than 2 items")?;
                for (i, x493) in x487.as_array().into_iter().flatten().enumerate() {
                    let at494 = &At::Index(at488, i);
                    check_hook_run(x493, at494)?;
                }
            }
            _ => {
                return at488.fail("unknown field");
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
    for (k495, x496) in v.as_object().into_iter().flatten() {
        let at497 = &At::Key(at, k495);
        match k495.as_str() {
            "generation" => {
                refuse(!(is_integer(x496)), at497, "not integer")?;
                refuse(below(x496, 1), at497, "below 1")?;
            }
            "name" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(
                    !fits(&RE_3, x496),
                    at497,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            "device" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(
                    !fits(&RE_4, x496),
                    at497,
                    "does not match ^/dev/vd[a-z]{1,2}$",
                )?;
            }
            "guest_path" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(chars_below(x496, 2), at497, "shorter than 2 characters")?;
                refuse(
                    chars_above(x496, 4096),
                    at497,
                    "longer than 4096 characters",
                )?;
            }
            "fs" => {
                check_block_filesystem(x496, at497)?;
            }
            "root" => {
                check_block_root(x496, at497)?;
            }
            _ => {
                return at497.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    for (k498, x499) in v.as_object().into_iter().flatten() {
        let at500 = &At::Key(at, k498);
        match k498.as_str() {
            "name" => {
                refuse(!(x499.is_string()), at500, "not string")?;
            }
            "guest_path" => {
                refuse(!(x499.is_string()), at500, "not string")?;
            }
            _ => {
                return at500.fail("unknown field");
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
    for (k501, x502) in v.as_object().into_iter().flatten() {
        let at503 = &At::Key(at, k501);
        match k501.as_str() {
            "server" => {
                refuse(!(x502.is_string()), at503, "not string")?;
                refuse(chars_below(x502, 2), at503, "shorter than 2 characters")?;
                refuse(chars_above(x502, 45), at503, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x502)), at503, "not integer")?;
                refuse(below(x502, 1), at503, "below 1")?;
                refuse(above(x502, 65535), at503, "above 65535")?;
            }
            "path" => {
                refuse(!(x502.is_string()), at503, "not string")?;
                refuse(chars_below(x502, 2), at503, "shorter than 2 characters")?;
                refuse(
                    chars_above(x502, 4096),
                    at503,
                    "longer than 4096 characters",
                )?;
            }
            "name" => {
                refuse(!(x502.is_string()), at503, "not string")?;
                refuse(
                    !fits(&RE_5, x502),
                    at503,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            _ => {
                return at503.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_export_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k504, x505) in v.as_object().into_iter().flatten() {
        let at506 = &At::Key(at, k504);
        match k504.as_str() {
            "path" => {
                refuse(!(x505.is_string()), at506, "not string")?;
            }
            _ => {
                return at506.fail("unknown field");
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
    for (k507, x508) in v.as_object().into_iter().flatten() {
        let at509 = &At::Key(at, k507);
        match k507.as_str() {
            "generation" => {
                refuse(!(is_integer(x508)), at509, "not integer")?;
                refuse(below(x508, 1), at509, "below 1")?;
            }
            "mode" => {
                check_filesystem_mount_mode(x508, at509)?;
            }
            "mounts" => {
                refuse(!(x508.is_array()), at509, "not array")?;
                refuse(items_below(x508, 1), at509, "fewer than 1 items")?;
                refuse(items_above(x508, 64), at509, "more than 64 items")?;
                for (i, x510) in x508.as_array().into_iter().flatten().enumerate() {
                    let at511 = &At::Index(at509, i);
                    check_virtio_fs_mount(x510, at511)?;
                }
            }
            _ => {
                return at509.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_filesystems_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k512, x513) in v.as_object().into_iter().flatten() {
        let at514 = &At::Key(at, k512);
        match k512.as_str() {
            "mounts" => {
                refuse(!(x513.is_array()), at514, "not array")?;
                for (i, x515) in x513.as_array().into_iter().flatten().enumerate() {
                    let at516 = &At::Index(at514, i);
                    check_mounted_filesystem(x515, at516)?;
                }
            }
            _ => {
                return at514.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_nfs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k517, x518) in v.as_object().into_iter().flatten() {
        let at519 = &At::Key(at, k517);
        match k517.as_str() {
            "generation" => {
                refuse(!(is_integer(x518)), at519, "not integer")?;
                refuse(below(x518, 1), at519, "below 1")?;
            }
            "servers_replaced" => {
                refuse(!(x518.is_boolean()), at519, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x518.is_array()), at519, "not array")?;
                refuse(items_below(x518, 1), at519, "fewer than 1 items")?;
                refuse(items_above(x518, 16), at519, "more than 16 items")?;
                for (i, x520) in x518.as_array().into_iter().flatten().enumerate() {
                    let at521 = &At::Index(at519, i);
                    check_nfs_mount(x520, at521)?;
                }
            }
            _ => {
                return at519.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_nfs_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k522, x523) in v.as_object().into_iter().flatten() {
        let at524 = &At::Key(at, k522);
        match k522.as_str() {
            "names" => {
                refuse(!(x523.is_array()), at524, "not array")?;
                for (i, x525) in x523.as_array().into_iter().flatten().enumerate() {
                    let at526 = &At::Index(at524, i);
                    refuse(!(x525.is_string()), at526, "not string")?;
                }
            }
            _ => {
                return at524.fail("unknown field");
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
    for (k527, x528) in v.as_object().into_iter().flatten() {
        let at529 = &At::Key(at, k527);
        match k527.as_str() {
            "server" => {
                refuse(!(x528.is_string()), at529, "not string")?;
                refuse(chars_below(x528, 2), at529, "shorter than 2 characters")?;
                refuse(chars_above(x528, 45), at529, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x528)), at529, "not integer")?;
                refuse(below(x528, 1), at529, "below 1")?;
                refuse(above(x528, 65535), at529, "above 65535")?;
            }
            "mounts" => {
                refuse(!(x528.is_array()), at529, "not array")?;
                refuse(items_below(x528, 1), at529, "fewer than 1 items")?;
                refuse(items_above(x528, 8), at529, "more than 8 items")?;
                for (i, x530) in x528.as_array().into_iter().flatten().enumerate() {
                    let at531 = &At::Index(at529, i);
                    check_toolkit_guest_mount(x530, at531)?;
                }
            }
            _ => {
                return at529.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_toolkits_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "paths"), at, "missing field paths")?;
    for (k532, x533) in v.as_object().into_iter().flatten() {
        let at534 = &At::Key(at, k532);
        match k532.as_str() {
            "paths" => {
                refuse(!(x533.is_array()), at534, "not array")?;
                for (i, x535) in x533.as_array().into_iter().flatten().enumerate() {
                    let at536 = &At::Index(at534, i);
                    refuse(!(x535.is_string()), at536, "not string")?;
                }
            }
            _ => {
                return at534.fail("unknown field");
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
    for (k537, x538) in v.as_object().into_iter().flatten() {
        let at539 = &At::Key(at, k537);
        match k537.as_str() {
            "mount_point" => {
                refuse(!(x538.is_string()), at539, "not string")?;
            }
            "read_only" => {
                refuse(!(x538.is_boolean()), at539, "not boolean")?;
            }
            "tag" => {
                refuse(!(x538.is_string()), at539, "not string")?;
            }
            _ => {
                return at539.fail("unknown field");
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
    for (k540, x541) in v.as_object().into_iter().flatten() {
        let at542 = &At::Key(at, k540);
        match k540.as_str() {
            "name" => {
                refuse(!(x541.is_string()), at542, "not string")?;
                refuse(
                    !fits(&RE_3, x541),
                    at542,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            "guest_path" => {
                refuse(!(x541.is_string()), at542, "not string")?;
                refuse(chars_below(x541, 2), at542, "shorter than 2 characters")?;
                refuse(
                    chars_above(x541, 4096),
                    at542,
                    "longer than 4096 characters",
                )?;
            }
            "server" => {
                refuse(!(x541.is_string()), at542, "not string")?;
                refuse(chars_below(x541, 2), at542, "shorter than 2 characters")?;
                refuse(chars_above(x541, 45), at542, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x541)), at542, "not integer")?;
                refuse(below(x541, 1), at542, "below 1")?;
                refuse(above(x541, 65535), at542, "above 65535")?;
            }
            "read_only" => {
                refuse(!(x541.is_boolean()), at542, "not boolean")?;
            }
            "cache" => {
                refuse(!(x541.is_boolean()), at542, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x541)), at542, "not integer")?;
                refuse(below(x541, 1), at542, "below 1")?;
                refuse(above(x541, 3600), at542, "above 3600")?;
            }
            "cache_lookups" => {
                check_nfs_cache_lookups(x541, at542)?;
            }
            _ => {
                return at542.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_no_confinement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k543, x544) in v.as_object().into_iter().flatten() {
        let at545 = &At::Key(at, k543);
        match k543.as_str() {
            "kind" => {
                refuse(!(x544.is_string()), at545, "not string")?;
                refuse(
                    !(matches!(x544.as_str(), Some("none"))),
                    at545,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at545.fail("unknown field");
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
    for (k546, x547) in v.as_object().into_iter().flatten() {
        let at548 = &At::Key(at, k546);
        match k546.as_str() {
            "pid" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 1), at548, "below 1")?;
            }
            "process" => {
                refuse(!(x547.is_string()), at548, "not string")?;
                refuse(chars_above(x547, 64), at548, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 0), at548, "below 0")?;
            }
            "scope" => {
                check_oom_scope(x547, at548)?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 0), at548, "below 0")?;
            }
            _ => {
                return at548.fail("unknown field");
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
    for (k549, x550) in v.as_object().into_iter().flatten() {
        let at551 = &At::Key(at, k549);
        match k549.as_str() {
            "path" => {
                refuse(!(x550.is_string()), at551, "not string")?;
                refuse(chars_below(x550, 1), at551, "shorter than 1 characters")?;
            }
            "direction" => {
                check_transfer_direction(x550, at551)?;
            }
            "digest" => {
                check_transfer_digest(x550, at551)?;
            }
            _ => {
                return at551.fail("unknown field");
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
    for (k552, x553) in v.as_object().into_iter().flatten() {
        let at554 = &At::Key(at, k552);
        match k552.as_str() {
            "guest_paths" => {
                refuse(!(x553.is_array()), at554, "not array")?;
                refuse(items_above(x553, 16), at554, "more than 16 items")?;
                for (i, x555) in x553.as_array().into_iter().flatten().enumerate() {
                    let at556 = &At::Index(at554, i);
                    refuse(!(x555.is_string()), at556, "not string")?;
                    refuse(chars_below(x555, 2), at556, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x555, 4096),
                        at556,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at554.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_place_nfs_placeholders_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "guest_paths"), at, "missing field guest_paths")?;
    for (k557, x558) in v.as_object().into_iter().flatten() {
        let at559 = &At::Key(at, k557);
        match k557.as_str() {
            "guest_paths" => {
                refuse(!(x558.is_array()), at559, "not array")?;
                for (i, x560) in x558.as_array().into_iter().flatten().enumerate() {
                    let at561 = &At::Index(at559, i);
                    refuse(!(x560.is_string()), at561, "not string")?;
                }
            }
            _ => {
                return at559.fail("unknown field");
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
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "generation" => {
                refuse(!(is_integer(x563)), at564, "not integer")?;
                refuse(below(x563, 1), at564, "below 1")?;
            }
            _ => {
                return at564.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_quiesce_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "frozen"), at, "missing field frozen")?;
    refuse(missing(v, "taken_at"), at, "missing field taken_at")?;
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "frozen" => {
                refuse(!(x566.is_array()), at567, "not array")?;
                refuse(items_above(x566, 64), at567, "more than 64 items")?;
                for (i, x568) in x566.as_array().into_iter().flatten().enumerate() {
                    let at569 = &At::Index(at567, i);
                    refuse(!(x568.is_string()), at569, "not string")?;
                }
            }
            "taken_at" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
            }
            "thaws_at_reseed" => {
                refuse(!(x566.is_boolean()), at567, "not boolean")?;
            }
            _ => {
                return at567.fail("unknown field");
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
    for (k570, x571) in v.as_object().into_iter().flatten() {
        let at572 = &At::Key(at, k570);
        match k570.as_str() {
            "generation" => {
                refuse(!(is_integer(x571)), at572, "not integer")?;
                refuse(below(x571, 1), at572, "below 1")?;
            }
            "steps" => {
                refuse(!(x571.is_array()), at572, "not array")?;
                refuse(items_below(x571, 1), at572, "fewer than 1 items")?;
                refuse(items_above(x571, 8), at572, "more than 8 items")?;
                for (i, x573) in x571.as_array().into_iter().flatten().enumerate() {
                    let at574 = &At::Index(at572, i);
                    check_reclaim_step(x573, at574)?;
                }
            }
            "step_budget_ms" => {
                refuse(!(is_integer(x571)), at572, "not integer")?;
                refuse(below(x571, 1), at572, "below 1")?;
                refuse(above(x571, 60000), at572, "above 60000")?;
            }
            "trim_round" => {
                refuse(!(x571.is_string()), at572, "not string")?;
                refuse(chars_below(x571, 1), at572, "shorter than 1 characters")?;
                refuse(chars_above(x571, 128), at572, "longer than 128 characters")?;
            }
            _ => {
                return at572.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reclaim_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "steps"), at, "missing field steps")?;
    for (k575, x576) in v.as_object().into_iter().flatten() {
        let at577 = &At::Key(at, k575);
        match k575.as_str() {
            "steps" => {
                refuse(!(x576.is_array()), at577, "not array")?;
                refuse(items_above(x576, 8), at577, "more than 8 items")?;
                for (i, x578) in x576.as_array().into_iter().flatten().enumerate() {
                    let at579 = &At::Index(at577, i);
                    check_reclaim_step_outcome(x578, at579)?;
                }
            }
            _ => {
                return at577.fail("unknown field");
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
    for (k580, x581) in v.as_object().into_iter().flatten() {
        let at582 = &At::Key(at, k580);
        match k580.as_str() {
            "step" => {
                check_reclaim_step(x581, at582)?;
            }
            "outcome" => {
                check_reclaim_result(x581, at582)?;
            }
            "elapsed_ms" => {
                refuse(!(is_integer(x581)), at582, "not integer")?;
                refuse(below(x581, 0), at582, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x581)), at582, "not integer")?;
                refuse(below(x581, 0), at582, "below 0")?;
            }
            _ => {
                return at582.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_pty_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k583, x584) in v.as_object().into_iter().flatten() {
        let at585 = &At::Key(at, k583);
        match k583.as_str() {
            "session_id" => {
                refuse(!(is_integer(x584)), at585, "not integer")?;
                refuse(below(x584, 0), at585, "below 0")?;
            }
            "request" => {
                check_resize_pty_request(x584, at585)?;
            }
            _ => {
                return at585.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_pty_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "columns"), at, "missing field columns")?;
    refuse(missing(v, "rows"), at, "missing field rows")?;
    for (k586, x587) in v.as_object().into_iter().flatten() {
        let at588 = &At::Key(at, k586);
        match k586.as_str() {
            "columns" => {
                refuse(!(is_integer(x587)), at588, "not integer")?;
                refuse(below(x587, 1), at588, "below 1")?;
                refuse(above(x587, 65535), at588, "above 65535")?;
            }
            "rows" => {
                refuse(!(is_integer(x587)), at588, "not integer")?;
                refuse(below(x587, 1), at588, "below 1")?;
                refuse(above(x587, 65535), at588, "above 65535")?;
            }
            _ => {
                return at588.fail("unknown field");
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
    for (k589, x590) in v.as_object().into_iter().flatten() {
        let at591 = &At::Key(at, k589);
        match k589.as_str() {
            "expected_epoch" => {
                refuse(!(x590.is_string()), at591, "not string")?;
                refuse(!fits(&RE_1, x590), at591, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 0), at591, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 0), at591, "below 0")?;
            }
            "wait_ms" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 100), at591, "below 100")?;
                refuse(above(x590, 1860000), at591, "above 1860000")?;
            }
            _ => {
                return at591.fail("unknown field");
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
    for (k592, x593) in v.as_object().into_iter().flatten() {
        let at594 = &At::Key(at, k592);
        match k592.as_str() {
            "machine_id" => {
                refuse(!(x593.is_string()), at594, "not string")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x593)), at594, "not integer")?;
                refuse(below(x593, 0), at594, "below 0")?;
            }
            _ => {
                return at594.fail("unknown field");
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
    for (k595, x596) in v.as_object().into_iter().flatten() {
        let at597 = &At::Key(at, k595);
        match k595.as_str() {
            "device" => {
                refuse(!(x596.is_string()), at597, "not string")?;
            }
            "devices" => {
                refuse(!(x596.is_array()), at597, "not array")?;
                refuse(items_above(x596, 4), at597, "more than 4 items")?;
                for (i, x598) in x596.as_array().into_iter().flatten().enumerate() {
                    let at599 = &At::Index(at597, i);
                    refuse(!(x598.is_string()), at599, "not string")?;
                }
            }
            "filesystem" => {
                refuse(!(x596.is_string()), at597, "not string")?;
            }
            "read_only" => {
                refuse(!(x596.is_boolean()), at597, "not boolean")?;
            }
            "dax" => {
                refuse(!(x596.is_boolean()), at597, "not boolean")?;
            }
            _ => {
                return at597.fail("unknown field");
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
    for (k600, x601) in v.as_object().into_iter().flatten() {
        let at602 = &At::Key(at, k600);
        match k600.as_str() {
            "transport" => {
                check_rootfs_transport(x601, at602)?;
            }
            "device" => {
                refuse(!(x601.is_string()), at602, "not string")?;
            }
            "source" => {
                refuse(!(x601.is_string()), at602, "not string")?;
            }
            "filesystem" => {
                refuse(!(x601.is_string()), at602, "not string")?;
            }
            "read_only" => {
                refuse(!(x601.is_boolean()), at602, "not boolean")?;
            }
            "dax" => {
                refuse(!(x601.is_boolean()), at602, "not boolean")?;
            }
            "lower" => {
                check_rootfs_lower_state(x601, at602)?;
            }
            _ => {
                return at602.fail("unknown field");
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
    for (k603, x604) in v.as_object().into_iter().flatten() {
        let at605 = &At::Key(at, k603);
        match k603.as_str() {
            "kind" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(
                    !(matches!(x604.as_str(), Some("root"))),
                    at605,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at605.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_run_as_user(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k606, x607) in v.as_object().into_iter().flatten() {
        let at608 = &At::Key(at, k606);
        match k606.as_str() {
            "kind" => {
                refuse(!(x607.is_string()), at608, "not string")?;
                refuse(
                    !(matches!(x607.as_str(), Some("user"))),
                    at608,
                    "not a value of the enumeration",
                )?;
            }
            "name" => {
                refuse(!(x607.is_string()), at608, "not string")?;
                refuse(chars_below(x607, 1), at608, "shorter than 1 characters")?;
                refuse(chars_above(x607, 256), at608, "longer than 256 characters")?;
            }
            _ => {
                return at608.fail("unknown field");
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
    for (k609, x610) in v.as_object().into_iter().flatten() {
        let at611 = &At::Key(at, k609);
        match k609.as_str() {
            "point" => {
                check_hook_point(x610, at611)?;
            }
            "reason" => {
                check_hook_reason(x610, at611)?;
            }
            "wait_ms" => {
                refuse(!(is_integer(x610)), at611, "not integer")?;
                refuse(below(x610, 1), at611, "below 1")?;
                refuse(above(x610, 600000), at611, "above 600000")?;
            }
            _ => {
                return at611.fail("unknown field");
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
    for (k612, x613) in v.as_object().into_iter().flatten() {
        let at614 = &At::Key(at, k612);
        match k612.as_str() {
            "point" => {
                check_hook_point(x613, at614)?;
            }
            "outcome" => {
                check_hook_outcome(x613, at614)?;
            }
            "mode" => {
                check_hook_mode(x613, at614)?;
            }
            "on_failure" => {
                check_hook_failure(x613, at614)?;
            }
            "on_expiry_abort" => {
                check_expiry_hook_abort(x613, at614)?;
            }
            "exit_code" => {
                refuse(!(is_integer(x613)), at614, "not integer")?;
                refuse(below(x613, -1), at614, "below -1")?;
                refuse(above(x613, 255), at614, "above 255")?;
            }
            "http_status" => {
                refuse(!(is_integer(x613)), at614, "not integer")?;
                refuse(below(x613, 100), at614, "below 100")?;
                refuse(above(x613, 599), at614, "above 599")?;
            }
            "stderr_tail" => {
                refuse(!(x613.is_string()), at614, "not string")?;
                refuse(
                    chars_above(x613, 2048),
                    at614,
                    "longer than 2048 characters",
                )?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x613)), at614, "not integer")?;
                refuse(below(x613, 0), at614, "below 0")?;
            }
            _ => {
                return at614.fail("unknown field");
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
    for (k615, x616) in v.as_object().into_iter().flatten() {
        let at617 = &At::Key(at, k615);
        match k615.as_str() {
            "kind" => {
                refuse(!(x616.is_string()), at617, "not string")?;
                refuse(
                    !(matches!(x616.as_str(), Some("sandbox"))),
                    at617,
                    "not a value of the enumeration",
                )?;
            }
            "network" => {
                check_sandbox_network(x616, at617)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x616)), at617, "not integer")?;
                refuse(below(x616, 1), at617, "below 1")?;
                refuse(above(x616, 3600000), at617, "above 3600000")?;
            }
            "workspace_id" => {
                refuse(!(x616.is_string()), at617, "not string")?;
                refuse(
                    !fits(&RE_6, x616),
                    at617,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at617.fail("unknown field");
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
    for (k618, x619) in v.as_object().into_iter().flatten() {
        let at620 = &At::Key(at, k618);
        match k618.as_str() {
            "launcher" => {
                check_sentry_launcher(x619, at620)?;
            }
            "container" => {
                refuse(!(x619.is_string()), at620, "not string")?;
                refuse(
                    chars_above(x619, 1024),
                    at620,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x619.is_string()), at620, "not string")?;
                refuse(
                    chars_above(x619, 65536),
                    at620,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x619)), at620, "not integer")?;
                refuse(below(x619, 0), at620, "below 0")?;
            }
            "metrics" => {
                refuse(!(x619.is_array()), at620, "not array")?;
                refuse(items_above(x619, 4096), at620, "more than 4096 items")?;
                for (i, x621) in x619.as_array().into_iter().flatten().enumerate() {
                    let at622 = &At::Index(at620, i);
                    check_sentry_metric(x621, at622)?;
                }
            }
            "health" => {
                check_sentry_health(x619, at620)?;
            }
            "dump" => {
                refuse(!(x619.is_string()), at620, "not string")?;
                refuse(
                    chars_above(x619, 1048576),
                    at620,
                    "longer than 1048576 characters",
                )?;
            }
            "error" => {
                refuse(!(x619.is_string()), at620, "not string")?;
                refuse(
                    chars_above(x619, 1024),
                    at620,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at620.fail("unknown field");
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
    for (k623, x624) in v.as_object().into_iter().flatten() {
        let at625 = &At::Key(at, k623);
        match k623.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 0), at625, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x624.is_boolean()), at625, "not boolean")?;
            }
            "stuck" => {
                refuse(!(x624.is_array()), at625, "not array")?;
                refuse(items_above(x624, 1024), at625, "more than 1024 items")?;
                for (i, x626) in x624.as_array().into_iter().flatten().enumerate() {
                    let at627 = &At::Index(at625, i);
                    check_sentry_stuck(x626, at627)?;
                }
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 0), at625, "below 0")?;
            }
            _ => {
                return at625.fail("unknown field");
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
    for (k628, x629) in v.as_object().into_iter().flatten() {
        let at630 = &At::Key(at, k628);
        match k628.as_str() {
            "name" => {
                refuse(!(x629.is_string()), at630, "not string")?;
                refuse(chars_above(x629, 128), at630, "longer than 128 characters")?;
            }
            "kind" => {
                check_sentry_metric_kind(x629, at630)?;
            }
            "labels" => {
                refuse(!(x629.is_object()), at630, "not object")?;
                for (k631, x632) in x629.as_object().into_iter().flatten() {
                    let at633 = &At::Key(at630, k631);
                    refuse(!(x632.is_string()), at633, "not string")?;
                    refuse(chars_above(x632, 256), at633, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x629)), at630, "not integer")?;
                refuse(below(x629, 0), at630, "below 0")?;
            }
            _ => {
                return at630.fail("unknown field");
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
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 0), at636, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
            }
            "comm" => {
                refuse(!(x635.is_string()), at636, "not string")?;
                refuse(chars_above(x635, 64), at636, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 0), at636, "below 0")?;
            }
            "request" => {
                refuse(!(x635.is_string()), at636, "not string")?;
                refuse(chars_above(x635, 64), at636, "longer than 64 characters")?;
            }
            _ => {
                return at636.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_serve_metadata_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k637, x638) in v.as_object().into_iter().flatten() {
        let at639 = &At::Key(at, k637);
        match k637.as_str() {
            "document" => {
                refuse(!(x638.is_string()), at639, "not string")?;
            }
            _ => {
                return at639.fail("unknown field");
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
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "instance_id" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(chars_below(x641, 1), at642, "shorter than 1 characters")?;
                refuse(chars_above(x641, 128), at642, "longer than 128 characters")?;
            }
            "network" => {
                check_guest_native_network(x641, at642)?;
            }
            "adopt" => {
                refuse(!(x641.is_boolean()), at642, "not boolean")?;
            }
            "sandbox_id" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(chars_below(x641, 1), at642, "shorter than 1 characters")?;
                refuse(chars_above(x641, 128), at642, "longer than 128 characters")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x641)), at642, "not integer")?;
                refuse(below(x641, 1), at642, "below 1")?;
            }
            _ => {
                return at642.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_service_bootstrapped(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_id"), at, "missing field instance_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "instance_id" => {
                refuse(!(x644.is_string()), at645, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x644.is_string()), at645, "not string")?;
                refuse(chars_below(x644, 1), at645, "shorter than 1 characters")?;
                refuse(chars_above(x644, 128), at645, "longer than 128 characters")?;
            }
            _ => {
                return at645.fail("unknown field");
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
    for (k646, x647) in v.as_object().into_iter().flatten() {
        let at648 = &At::Key(at, k646);
        match k646.as_str() {
            "instance_id" => {
                refuse(!(x647.is_string()), at648, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x647.is_string()), at648, "not string")?;
            }
            "tenancy" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 0), at648, "below 0")?;
            }
            "generation" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 0), at648, "below 0")?;
            }
            "restore_id" => {
                refuse(!(x647.is_string()), at648, "not string")?;
            }
            "wall_clock_unix_nanos" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 0), at648, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_guest_native_network(x647, at648).is_ok())
                    + usize::from(x647.is_null());
                refuse(
                    matched != 1,
                    at648,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "entropy" => {
                refuse(!(x647.is_string()), at648, "not string")?;
            }
            _ => {
                return at648.fail("unknown field");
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
    for (k649, x650) in v.as_object().into_iter().flatten() {
        let at651 = &At::Key(at, k649);
        match k649.as_str() {
            "instance_id" => {
                refuse(!(x650.is_string()), at651, "not string")?;
            }
            "sandbox_id" => {
                refuse(!(x650.is_string()), at651, "not string")?;
            }
            "tenancy" => {
                refuse(!(is_integer(x650)), at651, "not integer")?;
                refuse(below(x650, 0), at651, "below 0")?;
            }
            "generation" => {
                refuse(!(is_integer(x650)), at651, "not integer")?;
                refuse(below(x650, 0), at651, "below 0")?;
            }
            "restore_id" => {
                refuse(!(x650.is_string()), at651, "not string")?;
            }
            _ => {
                return at651.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_session_input_payload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "session_id"), at, "missing field session_id")?;
    for (k652, x653) in v.as_object().into_iter().flatten() {
        let at654 = &At::Key(at, k652);
        match k652.as_str() {
            "session_id" => {
                refuse(!(is_integer(x653)), at654, "not integer")?;
                refuse(below(x653, 0), at654, "below 0")?;
            }
            "offset" => {
                refuse(!(is_integer(x653)), at654, "not integer")?;
                refuse(below(x653, 0), at654, "below 0")?;
            }
            "data" => {
                refuse(!(x653.is_string()), at654, "not string")?;
            }
            "eof" => {
                refuse(!(x653.is_boolean()), at654, "not boolean")?;
            }
            _ => {
                return at654.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_session_input_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "data"), at, "missing field data")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    for (k655, x656) in v.as_object().into_iter().flatten() {
        let at657 = &At::Key(at, k655);
        match k655.as_str() {
            "data" => {
                refuse(!(x656.is_string()), at657, "not string")?;
            }
            "eof" => {
                refuse(!(x656.is_boolean()), at657, "not boolean")?;
            }
            "offset" => {
                refuse(!(is_integer(x656)), at657, "not integer")?;
                refuse(below(x656, 0), at657, "below 0")?;
            }
            _ => {
                return at657.fail("unknown field");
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
    for (k658, x659) in v.as_object().into_iter().flatten() {
        let at660 = &At::Key(at, k658);
        match k658.as_str() {
            "env" => {
                refuse(!(x659.is_object()), at660, "not object")?;
                refuse(fields_above(x659, 128), at660, "more than 128 fields")?;
                for (k661, x662) in x659.as_object().into_iter().flatten() {
                    let at663 = &At::Key(at660, k661);
                    refuse(!(x662.is_string()), at663, "not string")?;
                    refuse(
                        chars_above(x662, 32768),
                        at663,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "mode" => {
                check_environment_apply_mode(x659, at660)?;
            }
            "epoch" => {
                refuse(!(x659.is_string()), at660, "not string")?;
                refuse(!fits(&RE_1, x659), at660, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x659)), at660, "not integer")?;
                refuse(below(x659, 0), at660, "below 0")?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x659)), at660, "not integer")?;
                refuse(below(x659, 0), at660, "below 0")?;
                refuse(above(x659, 4294967294), at660, "above 4294967294")?;
            }
            _ => {
                return at660.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_hooks_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    for (k664, x665) in v.as_object().into_iter().flatten() {
        let at666 = &At::Key(at, k664);
        match k664.as_str() {
            "run_as" => {
                check_run_as(x665, at666)?;
            }
            "cwd" => {
                refuse(!(x665.is_string()), at666, "not string")?;
                refuse(chars_below(x665, 1), at666, "shorter than 1 characters")?;
                refuse(
                    chars_above(x665, 4096),
                    at666,
                    "longer than 4096 characters",
                )?;
            }
            "env" => {
                refuse(!(x665.is_object()), at666, "not object")?;
                refuse(fields_above(x665, 256), at666, "more than 256 fields")?;
                for (k667, x668) in x665.as_object().into_iter().flatten() {
                    let at669 = &At::Key(at666, k667);
                    refuse(!(x668.is_string()), at669, "not string")?;
                    refuse(
                        chars_above(x668, 32768),
                        at669,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "before_checkpoint" => {
                check_hook(x665, at666)?;
            }
            "after_restore" => {
                check_hook(x665, at666)?;
            }
            _ => {
                return at666.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k670, x671) in v.as_object().into_iter().flatten() {
        let at672 = &At::Key(at, k670);
        match k670.as_str() {
            "early_kill" => {
                refuse(!(x671.is_boolean()), at672, "not boolean")?;
            }
            _ => {
                return at672.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_memory_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "plugged_mib"), at, "missing field plugged_mib")?;
    for (k673, x674) in v.as_object().into_iter().flatten() {
        let at675 = &At::Key(at, k673);
        match k673.as_str() {
            "plugged_mib" => {
                refuse(!(is_integer(x674)), at675, "not integer")?;
                refuse(below(x674, 0), at675, "below 0")?;
            }
            _ => {
                return at675.fail("unknown field");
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
    for (k676, x677) in v.as_object().into_iter().flatten() {
        let at678 = &At::Key(at, k676);
        match k676.as_str() {
            "plugged_mib" => {
                refuse(!(is_integer(x677)), at678, "not integer")?;
                refuse(below(x677, 0), at678, "below 0")?;
            }
            "reclaim_ranges" => {
                refuse(!(is_integer(x677)), at678, "not integer")?;
                refuse(below(x677, 0), at678, "below 0")?;
            }
            _ => {
                return at678.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_vcpus_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    for (k679, x680) in v.as_object().into_iter().flatten() {
        let at681 = &At::Key(at, k679);
        match k679.as_str() {
            "count" => {
                refuse(!(is_integer(x680)), at681, "not integer")?;
                refuse(below(x680, 1), at681, "below 1")?;
                refuse(above(x680, 32), at681, "above 32")?;
            }
            _ => {
                return at681.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_set_online_vcpus_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "online"), at, "missing field online")?;
    refuse(missing(v, "possible"), at, "missing field possible")?;
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "online" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            "possible" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            _ => {
                return at684.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_start_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "readiness"), at, "missing field readiness")?;
    for (k685, x686) in v.as_object().into_iter().flatten() {
        let at687 = &At::Key(at, k685);
        match k685.as_str() {
            "command" => {
                check_exec_request(x686, at687)?;
            }
            "readiness" => {
                check_application_readiness(x686, at687)?;
            }
            "stop" => {
                check_application_stop(x686, at687)?;
            }
            _ => {
                return at687.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_stream_offset(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stream"), at, "missing field stream")?;
    refuse(missing(v, "offset"), at, "missing field offset")?;
    for (k688, x689) in v.as_object().into_iter().flatten() {
        let at690 = &At::Key(at, k688);
        match k688.as_str() {
            "stream" => {
                check_output_stream_name(x689, at690)?;
            }
            "offset" => {
                refuse(!(is_integer(x689)), at690, "not integer")?;
                refuse(below(x689, 0), at690, "below 0")?;
            }
            _ => {
                return at690.fail("unknown field");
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
    for (k691, x692) in v.as_object().into_iter().flatten() {
        let at693 = &At::Key(at, k691);
        match k691.as_str() {
            "stream" => {
                check_output_stream_name(x692, at693)?;
            }
            "from" => {
                refuse(!(is_integer(x692)), at693, "not integer")?;
                refuse(below(x692, 0), at693, "below 0")?;
            }
            "to" => {
                refuse(!(is_integer(x692)), at693, "not integer")?;
                refuse(below(x692, 0), at693, "below 0")?;
            }
            _ => {
                return at693.fail("unknown field");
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
    for (k694, x695) in v.as_object().into_iter().flatten() {
        let at696 = &At::Key(at, k694);
        match k694.as_str() {
            "name" => {
                refuse(!(x695.is_string()), at696, "not string")?;
                refuse(chars_below(x695, 1), at696, "shorter than 1 characters")?;
                refuse(chars_above(x695, 128), at696, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x695.is_boolean()), at696, "not boolean")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x695)), at696, "not integer")?;
                refuse(below(x695, 1), at696, "below 1")?;
            }
            "restarts" => {
                refuse(!(is_integer(x695)), at696, "not integer")?;
                refuse(below(x695, 0), at696, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x695)), at696, "not integer")?;
                refuse(below(x695, 0), at696, "below 0")?;
            }
            "last_end" => {
                check_supervised_end(x695, at696)?;
            }
            _ => {
                return at696.fail("unknown field");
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
    for (k697, x698) in v.as_object().into_iter().flatten() {
        let at699 = &At::Key(at, k697);
        match k697.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x698)), at699, "not integer")?;
                refuse(below(x698, -1), at699, "below -1")?;
                refuse(above(x698, 255), at699, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x698.is_boolean()), at699, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x698.is_boolean()), at699, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x698)), at699, "not integer")?;
                refuse(below(x698, 0), at699, "below 0")?;
            }
            _ => {
                return at699.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_supervision(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k700, x701) in v.as_object().into_iter().flatten() {
        let at702 = &At::Key(at, k700);
        match k700.as_str() {
            "liveness" => {
                check_liveness(x701, at702)?;
            }
            "restart" => {
                check_restart_policy(x701, at702)?;
            }
            _ => {
                return at702.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_liveness_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k703, x704) in v.as_object().into_iter().flatten() {
        let at705 = &At::Key(at, k703);
        match k703.as_str() {
            "kind" => {
                refuse(!(x704.is_string()), at705, "not string")?;
                refuse(
                    !(matches!(x704.as_str(), Some("tcp"))),
                    at705,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x704)), at705, "not integer")?;
                refuse(below(x704, 1), at705, "below 1")?;
                refuse(above(x704, 65535), at705, "above 65535")?;
            }
            _ => {
                return at705.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_thaw_guest_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    for (k706, x707) in v.as_object().into_iter().flatten() {
        let at708 = &At::Key(at, k706);
        match k706.as_str() {
            "generation" => {
                refuse(!(is_integer(x707)), at708, "not integer")?;
                refuse(below(x707, 1), at708, "below 1")?;
            }
            _ => {
                return at708.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_thaw_guest_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "thawed"), at, "missing field thawed")?;
    for (k709, x710) in v.as_object().into_iter().flatten() {
        let at711 = &At::Key(at, k709);
        match k709.as_str() {
            "thawed" => {
                refuse(!(x710.is_array()), at711, "not array")?;
                refuse(items_above(x710, 64), at711, "more than 64 items")?;
                for (i, x712) in x710.as_array().into_iter().flatten().enumerate() {
                    let at713 = &At::Index(at711, i);
                    refuse(!(x712.is_string()), at713, "not string")?;
                }
            }
            _ => {
                return at711.fail("unknown field");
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
    for (k714, x715) in v.as_object().into_iter().flatten() {
        let at716 = &At::Key(at, k714);
        match k714.as_str() {
            "index" => {
                refuse(!(is_integer(x715)), at716, "not integer")?;
                refuse(below(x715, 0), at716, "below 0")?;
                refuse(above(x715, 23), at716, "above 23")?;
            }
            "path" => {
                refuse(!(x715.is_string()), at716, "not string")?;
                refuse(chars_below(x715, 2), at716, "shorter than 2 characters")?;
                refuse(
                    chars_above(x715, 4096),
                    at716,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_guest_mount_mode(x715, at716)?;
            }
            "toolkit" => {
                refuse(!(x715.is_string()), at716, "not string")?;
                refuse(
                    !fits(&RE_7, x715),
                    at716,
                    "does not match ^art1-[a-z0-9-]{1,120}$",
                )?;
            }
            _ => {
                return at716.fail("unknown field");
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
    for (k717, x718) in v.as_object().into_iter().flatten() {
        let at719 = &At::Key(at, k717);
        match k717.as_str() {
            "bytes" => {
                refuse(!(is_integer(x718)), at719, "not integer")?;
                refuse(below(x718, 0), at719, "below 0")?;
            }
            "sha256" => {
                refuse(!(x718.is_string()), at719, "not string")?;
                refuse(!fits(&RE_8, x718), at719, "does not match ^[0-9a-f]{64}$")?;
            }
            _ => {
                return at719.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_block_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k720, x721) in v.as_object().into_iter().flatten() {
        let at722 = &At::Key(at, k720);
        match k720.as_str() {
            "generation" => {
                refuse(!(is_integer(x721)), at722, "not integer")?;
                refuse(below(x721, 1), at722, "below 1")?;
            }
            "name" => {
                refuse(!(x721.is_string()), at722, "not string")?;
                refuse(
                    !fits(&RE_3, x721),
                    at722,
                    "does not match ^[A-Za-z0-9._-]{1,32}$",
                )?;
            }
            _ => {
                return at722.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_block_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k723, x724) in v.as_object().into_iter().flatten() {
        let at725 = &At::Key(at, k723);
        match k723.as_str() {
            "name" => {
                refuse(!(x724.is_string()), at725, "not string")?;
            }
            "device" => {
                refuse(!(x724.is_string()), at725, "not string")?;
            }
            _ => {
                return at725.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_filesystems_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "mounts"), at, "missing field mounts")?;
    for (k726, x727) in v.as_object().into_iter().flatten() {
        let at728 = &At::Key(at, k726);
        match k726.as_str() {
            "generation" => {
                refuse(!(is_integer(x727)), at728, "not integer")?;
                refuse(below(x727, 1), at728, "below 1")?;
            }
            "mounts" => {
                refuse(!(x727.is_array()), at728, "not array")?;
                refuse(items_below(x727, 1), at728, "fewer than 1 items")?;
                refuse(items_above(x727, 64), at728, "more than 64 items")?;
                refuse(!unique(x727), at728, "items repeat")?;
                for (i, x729) in x727.as_array().into_iter().flatten().enumerate() {
                    let at730 = &At::Index(at728, i);
                    check_virtio_fs_mount(x729, at730)?;
                }
            }
            _ => {
                return at728.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_filesystems_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tags"), at, "missing field tags")?;
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "tags" => {
                refuse(!(x732.is_array()), at733, "not array")?;
                refuse(items_above(x732, 64), at733, "more than 64 items")?;
                refuse(!unique(x732), at733, "items repeat")?;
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

fn check_unmount_nfs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k736, x737) in v.as_object().into_iter().flatten() {
        let at738 = &At::Key(at, k736);
        match k736.as_str() {
            "generation" => {
                refuse(!(is_integer(x737)), at738, "not integer")?;
                refuse(below(x737, 1), at738, "below 1")?;
            }
            "names" => {
                refuse(!(x737.is_array()), at738, "not array")?;
                refuse(items_below(x737, 1), at738, "fewer than 1 items")?;
                refuse(items_above(x737, 16), at738, "more than 16 items")?;
                for (i, x739) in x737.as_array().into_iter().flatten().enumerate() {
                    let at740 = &At::Index(at738, i);
                    refuse(!(x739.is_string()), at740, "not string")?;
                    refuse(
                        !fits(&RE_3, x739),
                        at740,
                        "does not match ^[A-Za-z0-9._-]{1,32}$",
                    )?;
                }
            }
            _ => {
                return at738.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_unmount_nfs_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k741, x742) in v.as_object().into_iter().flatten() {
        let at743 = &At::Key(at, k741);
        match k741.as_str() {
            "names" => {
                refuse(!(x742.is_array()), at743, "not array")?;
                for (i, x744) in x742.as_array().into_iter().flatten().enumerate() {
                    let at745 = &At::Index(at743, i);
                    refuse(!(x744.is_string()), at745, "not string")?;
                }
            }
            _ => {
                return at743.fail("unknown field");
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
    for (k746, x747) in v.as_object().into_iter().flatten() {
        let at748 = &At::Key(at, k746);
        match k746.as_str() {
            "transfer_id" => {
                refuse(!(is_integer(x747)), at748, "not integer")?;
                refuse(below(x747, 1), at748, "below 1")?;
            }
            "offset" => {
                refuse(!(is_integer(x747)), at748, "not integer")?;
                refuse(below(x747, 0), at748, "below 0")?;
            }
            "credit" => {
                refuse(!(is_integer(x747)), at748, "not integer")?;
                refuse(below(x747, 0), at748, "below 0")?;
            }
            _ => {
                return at748.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_upload_transfer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k749, x750) in v.as_object().into_iter().flatten() {
        let at751 = &At::Key(at, k749);
        match k749.as_str() {
            "kind" => {
                refuse(!(x750.is_string()), at751, "not string")?;
                refuse(
                    !(matches!(x750.as_str(), Some("upload"))),
                    at751,
                    "not a value of the enumeration",
                )?;
            }
            "commit" => {
                check_transfer_commit(x750, at751)?;
            }
            "create" => {
                refuse(!(x750.is_boolean()), at751, "not boolean")?;
            }
            "truncate" => {
                refuse(!(x750.is_boolean()), at751, "not boolean")?;
            }
            "mode" => {
                refuse(!(is_integer(x750)), at751, "not integer")?;
                refuse(below(x750, 0), at751, "below 0")?;
                refuse(above(x750, 4095), at751, "above 4095")?;
            }
            _ => {
                return at751.fail("unknown field");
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
    for (k752, x753) in v.as_object().into_iter().flatten() {
        let at754 = &At::Key(at, k752);
        match k752.as_str() {
            "mount_point" => {
                refuse(!(x753.is_string()), at754, "not string")?;
                refuse(chars_below(x753, 2), at754, "shorter than 2 characters")?;
                refuse(
                    chars_above(x753, 4096),
                    at754,
                    "longer than 4096 characters",
                )?;
            }
            "read_only" => {
                refuse(!(x753.is_boolean()), at754, "not boolean")?;
            }
            "tag" => {
                refuse(!(x753.is_string()), at754, "not string")?;
                refuse(
                    check_virtio_fs_mount_m1(x753, at754).is_ok(),
                    at754,
                    "matches a schema it must not",
                )?;
                refuse(
                    !fits(&RE_9, x753),
                    at754,
                    "does not match ^[A-Za-z0-9._-]{1,36}$",
                )?;
            }
            _ => {
                return at754.fail("unknown field");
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
    for (k755, x756) in v.as_object().into_iter().flatten() {
        let at757 = &At::Key(at, k755);
        match k755.as_str() {
            "tags" => {
                refuse(!(x756.is_array()), at757, "not array")?;
                refuse(items_below(x756, 1), at757, "fewer than 1 items")?;
                refuse(items_above(x756, 64), at757, "more than 64 items")?;
                refuse(!unique(x756), at757, "items repeat")?;
                for (i, x758) in x756.as_array().into_iter().flatten().enumerate() {
                    let at759 = &At::Index(at757, i);
                    refuse(!(x758.is_string()), at759, "not string")?;
                    refuse(
                        check_wait_filesystem_devices_request_m1(x758, at759).is_ok(),
                        at759,
                        "matches a schema it must not",
                    )?;
                    refuse(
                        !fits(&RE_9, x758),
                        at759,
                        "does not match ^[A-Za-z0-9._-]{1,36}$",
                    )?;
                }
            }
            "state" => {
                check_filesystem_device_state(x756, at757)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x756)), at757, "not integer")?;
                refuse(below(x756, 1), at757, "below 1")?;
                refuse(above(x756, 10000), at757, "above 10000")?;
            }
            _ => {
                return at757.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_wait_filesystem_devices_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tags"), at, "missing field tags")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k760, x761) in v.as_object().into_iter().flatten() {
        let at762 = &At::Key(at, k760);
        match k760.as_str() {
            "tags" => {
                refuse(!(x761.is_array()), at762, "not array")?;
                refuse(items_above(x761, 64), at762, "more than 64 items")?;
                refuse(!unique(x761), at762, "items repeat")?;
                for (i, x763) in x761.as_array().into_iter().flatten().enumerate() {
                    let at764 = &At::Index(at762, i);
                    refuse(!(x763.is_string()), at764, "not string")?;
                }
            }
            "state" => {
                check_filesystem_device_state(x761, at762)?;
            }
            _ => {
                return at762.fail("unknown field");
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
    for (k765, x766) in v.as_object().into_iter().flatten() {
        let at767 = &At::Key(at, k765);
        match k765.as_str() {
            "bytes_written" => {
                refuse(!(is_integer(x766)), at767, "not integer")?;
                refuse(below(x766, 0), at767, "below 0")?;
            }
            "files_changed" => {
                refuse(!(is_integer(x766)), at767, "not integer")?;
                refuse(below(x766, 0), at767, "below 0")?;
            }
            "workspace_id" => {
                refuse(!(x766.is_string()), at767, "not string")?;
            }
            _ => {
                return at767.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "base_path"), at, "missing field base_path")?;
    for (k768, x769) in v.as_object().into_iter().flatten() {
        let at770 = &At::Key(at, k768);
        match k768.as_str() {
            "base_path" => {
                refuse(!(x769.is_string()), at770, "not string")?;
                refuse(chars_below(x769, 1), at770, "shorter than 1 characters")?;
            }
            "workspace_id" => {
                refuse(!(x769.is_string()), at770, "not string")?;
                refuse(
                    !fits(&RE_6, x769),
                    at770,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at770.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_create_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    for (k771, x772) in v.as_object().into_iter().flatten() {
        let at773 = &At::Key(at, k771);
        match k771.as_str() {
            "workspace_id" => {
                refuse(!(x772.is_string()), at773, "not string")?;
            }
            _ => {
                return at773.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_delete_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    for (k774, x775) in v.as_object().into_iter().flatten() {
        let at776 = &At::Key(at, k774);
        match k774.as_str() {
            "deleted" => {
                refuse(!(x775.is_boolean()), at776, "not boolean")?;
            }
            _ => {
                return at776.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_diff_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k777, x778) in v.as_object().into_iter().flatten() {
        let at779 = &At::Key(at, k777);
        match k777.as_str() {
            "bytes" => {
                refuse(!(is_integer(x778)), at779, "not integer")?;
                refuse(below(x778, 0), at779, "below 0")?;
            }
            "workspace_id" => {
                refuse(!(x778.is_string()), at779, "not string")?;
            }
            _ => {
                return at779.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_workspace_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "workspace_id"), at, "missing field workspace_id")?;
    for (k780, x781) in v.as_object().into_iter().flatten() {
        let at782 = &At::Key(at, k780);
        match k780.as_str() {
            "workspace_id" => {
                refuse(!(x781.is_string()), at782, "not string")?;
                refuse(
                    !fits(&RE_6, x781),
                    at782,
                    "does not match ^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$",
                )?;
            }
            _ => {
                return at782.fail("unknown field");
            }
        }
    }
    Ok(())
}

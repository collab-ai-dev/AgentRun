// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

//! Boundary validation: a JSON value is checked against its model's schema in the document before it is
//! decoded, so every pattern, length, bound, count and closed value the schema states holds for a decoded
//! model. The models alone enforce field names, types and enumerations only.

#![forbid(unsafe_code)]

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::models;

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
        "ApplicationPhase" => check_application_phase,
        "ApplicationStart" => check_application_start,
        "ApplicationStatus" => check_application_status,
        "ApplicationStop" => check_application_stop,
        "ArtifactId" => check_artifact_id,
        "ArtifactState" => check_artifact_state,
        "Backend" => check_backend,
        "BootSource" => check_boot_source,
        "BootStart" => check_boot_start,
        "ConnectTicket" => check_connect_ticket,
        "CreateSandboxRequest" => check_create_sandbox_request,
        "CreateSource" => check_create_source,
        "DataPlane" => check_data_plane,
        "Delivery" => check_delivery,
        "Digest" => check_digest,
        "DiskAtime" => check_disk_atime,
        "DistributionHolders" => check_distribution_holders,
        "DistributionLevel" => check_distribution_level,
        "EffectiveNetwork" => check_effective_network,
        "EgressMode" => check_egress_mode,
        "Env" => check_env,
        "EnvironmentStatus" => check_environment_status,
        "EnvironmentUpdateMode" => check_environment_update_mode,
        "ErrorBody" => check_error_body,
        "ErrorCode" => check_error_code,
        "ExecReadiness" => check_exec_readiness,
        "ExecutionId" => check_execution_id,
        "ExpiryAction" => check_expiry_action,
        "Export" => check_export,
        "ExportRequest" => check_export_request,
        "ForkRequest" => check_fork_request,
        "ForkResult" => check_fork_result,
        "ForkSpread" => check_fork_spread,
        "GuestDiagnosticCpu" => check_guest_diagnostic_cpu,
        "GuestDiagnosticGuard" => check_guest_diagnostic_guard,
        "GuestDiagnosticMemory" => check_guest_diagnostic_memory,
        "GuestDiagnosticProcess" => check_guest_diagnostic_process,
        "GuestDiagnosticSample" => check_guest_diagnostic_sample,
        "GuestDiagnosticWorkload" => check_guest_diagnostic_workload,
        "GuestHookRun" => check_guest_hook_run,
        "GuestOomKill" => check_guest_oom_kill,
        "GuestSupervisedCommand" => check_guest_supervised_command,
        "GuestSupervisedEnd" => check_guest_supervised_end,
        "HttpReadiness" => check_http_readiness,
        "ImageDigest" => check_image_digest,
        "IngressTicket" => check_ingress_ticket,
        "IngressTicketRequest" => check_ingress_ticket_request,
        "Labels" => check_labels,
        "LifecyclePolicy" => check_lifecycle_policy,
        "LifecycleRequest" => check_lifecycle_request,
        "LimitsRequest" => check_limits_request,
        "LiveFs" => check_live_fs,
        "LiveFsCapture" => check_live_fs_capture,
        "LiveFsDelivery" => check_live_fs_delivery,
        "LocalOnlySourcePolicy" => check_local_only_source_policy,
        "ManifestDigest" => check_manifest_digest,
        "MemResize" => check_mem_resize,
        "MemResizeMode" => check_mem_resize_mode,
        "MemoryCompression" => check_memory_compression,
        "MountAccess" => check_mount_access,
        "MountCacheLookups" => check_mount_cache_lookups,
        "MountCachePreset" => check_mount_cache_preset,
        "MountDax" => check_mount_dax,
        "MountDaxMode" => check_mount_dax_mode,
        "MountDeclaration" => check_mount_declaration,
        "MountDeviceProfile" => check_mount_device_profile,
        "MountEphemeralFs" => check_mount_ephemeral_fs,
        "MountSnapshotPolicy" => check_mount_snapshot_policy,
        "MountSource" => check_mount_source,
        "MountSourceKind" => check_mount_source_kind,
        "NetworkBindingPhase" => check_network_binding_phase,
        "NetworkBindingStatus" => check_network_binding_status,
        "NetworkDns" => check_network_dns,
        "NetworkDnsServer" => check_network_dns_server,
        "NetworkInput" => check_network_input,
        "NetworkInspectionProfile" => check_network_inspection_profile,
        "NetworkPolicyAllow" => check_network_policy_allow,
        "NetworkPolicyAllowMode" => check_network_policy_allow_mode,
        "NetworkPolicyAudit" => check_network_policy_audit,
        "NetworkPolicyDocument" => check_network_policy_document,
        "NetworkPolicyId" => check_network_policy_id,
        "NetworkPolicyPortRange" => check_network_policy_port_range,
        "NetworkPolicyReference" => check_network_policy_reference,
        "NetworkPolicyRule" => check_network_policy_rule,
        "NetworkPolicySelection" => check_network_policy_selection,
        "NetworkPolicyTransport" => check_network_policy_transport,
        "NetworkPolicyVersion" => check_network_policy_version,
        "NetworkPolicyVersionList" => check_network_policy_version_list,
        "NetworkPolicyVersionName" => check_network_policy_version_name,
        "NetworkPolicyVersionState" => check_network_policy_version_state,
        "NextCursor" => check_next_cursor,
        "ObjectCompression" => check_object_compression,
        "ObjectCopy" => check_object_copy,
        "Operation" => check_operation,
        "OperationId" => check_operation_id,
        "OperationKind" => check_operation_kind,
        "OperationResource" => check_operation_resource,
        "OperationState" => check_operation_state,
        "OriginId" => check_origin_id,
        "PatchSandboxRequest" => check_patch_sandbox_request,
        "PauseKind" => check_pause_kind,
        "PauseRequest" => check_pause_request,
        "PauseRetention" => check_pause_retention,
        "PublishTemplateRequest" => check_publish_template_request,
        "RateRequest" => check_rate_request,
        "ReadinessProbe" => check_readiness_probe,
        "RemoteMemoryBackend" => check_remote_memory_backend,
        "RemoteMemoryBackends" => check_remote_memory_backends,
        "RemoteSourcePolicy" => check_remote_source_policy,
        "ResizeRequest" => check_resize_request,
        "RestartApplicationRequest" => check_restart_application_request,
        "RestoreFrom" => check_restore_from,
        "RestoreSource" => check_restore_source,
        "ResumeMode" => check_resume_mode,
        "ResumePlacement" => check_resume_placement,
        "ResumeRequest" => check_resume_request,
        "RollbackRequest" => check_rollback_request,
        "RootfsRealization" => check_rootfs_realization,
        "RootfsRealizations" => check_rootfs_realizations,
        "Sandbox" => check_sandbox,
        "SandboxClass" => check_sandbox_class,
        "SandboxDiagnostics" => check_sandbox_diagnostics,
        "SandboxDiagnosticsInstance" => check_sandbox_diagnostics_instance,
        "SandboxDiagnosticsRequest" => check_sandbox_diagnostics_request,
        "SandboxDiagnosticsSample" => check_sandbox_diagnostics_sample,
        "SandboxEnvdUsage" => check_sandbox_envd_usage,
        "SandboxExports" => check_sandbox_exports,
        "SandboxGuestUsage" => check_sandbox_guest_usage,
        "SandboxHostUsage" => check_sandbox_host_usage,
        "SandboxId" => check_sandbox_id,
        "SandboxLimits" => check_sandbox_limits,
        "SandboxList" => check_sandbox_list,
        "SandboxMemoryGuardRequest" => check_sandbox_memory_guard_request,
        "SandboxMountAccess" => check_sandbox_mount_access,
        "SandboxNetworkUsage" => check_sandbox_network_usage,
        "SandboxSentryDump" => check_sandbox_sentry_dump,
        "SandboxSentryDumps" => check_sandbox_sentry_dumps,
        "SandboxSentryDumpsRequest" => check_sandbox_sentry_dumps_request,
        "SandboxSentryHealth" => check_sandbox_sentry_health,
        "SandboxSentryLauncher" => check_sandbox_sentry_launcher,
        "SandboxSentryMetric" => check_sandbox_sentry_metric,
        "SandboxSentryReport" => check_sandbox_sentry_report,
        "SandboxSentryStuck" => check_sandbox_sentry_stuck,
        "SandboxState" => check_sandbox_state,
        "SandboxUsage" => check_sandbox_usage,
        "ServedFrom" => check_served_from,
        "Snapshot" => check_snapshot,
        "SnapshotList" => check_snapshot_list,
        "SnapshotRequest" => check_snapshot_request,
        "SnapshotRestore" => check_snapshot_restore,
        "SourceClass" => check_source_class,
        "SourcePolicy" => check_source_policy,
        "StartupCheckpoint" => check_startup_checkpoint,
        "StartupRestore" => check_startup_restore,
        "TcpReadiness" => check_tcp_readiness,
        "Template" => check_template,
        "TemplateDistribution" => check_template_distribution,
        "TemplateDistributionRequest" => check_template_distribution_request,
        "TemplateExpiryHookAbort" => check_template_expiry_hook_abort,
        "TemplateHook" => check_template_hook,
        "TemplateHookAction" => check_template_hook_action,
        "TemplateHookFailure" => check_template_hook_failure,
        "TemplateHookMode" => check_template_hook_mode,
        "TemplateHooks" => check_template_hooks,
        "TemplateList" => check_template_list,
        "TemplateLiveness" => check_template_liveness,
        "TemplateLivenessProbe" => check_template_liveness_probe,
        "TemplateMountSlot" => check_template_mount_slot,
        "TemplateName" => check_template_name,
        "TemplateReadiness" => check_template_readiness,
        "TemplateRef" => check_template_ref,
        "TemplateRegistration" => check_template_registration,
        "TemplateRestart" => check_template_restart,
        "TemplateSentryOptions" => check_template_sentry_options,
        "TemplateStart" => check_template_start,
        "TemplateStartupRequest" => check_template_startup_request,
        "TemplateVersion" => check_template_version,
        "TemplateVersionList" => check_template_version_list,
        "TenantId" => check_tenant_id,
        "TokenRate" => check_token_rate,
        "Toolkit" => check_toolkit,
        "ToolkitAccepted" => check_toolkit_accepted,
        "ToolkitDistributionRequest" => check_toolkit_distribution_request,
        "ToolkitFormat" => check_toolkit_format,
        "ToolkitList" => check_toolkit_list,
        "ToolkitMountMode" => check_toolkit_mount_mode,
        "ToolkitMountRequest" => check_toolkit_mount_request,
        "ToolkitOwner" => check_toolkit_owner,
        "ToolkitRequest" => check_toolkit_request,
        "ToolkitSource" => check_toolkit_source,
        "ToolkitState" => check_toolkit_state,
        "ToolsReleaseName" => check_tools_release_name,
        "UpdateEnvironmentRequest" => check_update_environment_request,
        "UpdateNetworkPolicyRequest" => check_update_network_policy_request,
        "VcpusResize" => check_vcpus_resize,
        "WarmFailure" => check_warm_failure,
        "WarmProfile" => check_warm_profile,
        "WarmProfileId" => check_warm_profile_id,
        "WarmProfileList" => check_warm_profile_list,
        "WarmProfileRequest" => check_warm_profile_request,
        "WarmRestoreStart" => check_warm_restore_start,
        "WarmSource" => check_warm_source,
        _ => return None,
    };
    Some(check(value, &At::Root))
}

/// Every schema name of the document, sorted.
pub const NAMES: &[&str] = &[
    "ApplicationPhase",
    "ApplicationStart",
    "ApplicationStatus",
    "ApplicationStop",
    "ArtifactId",
    "ArtifactState",
    "Backend",
    "BootSource",
    "BootStart",
    "ConnectTicket",
    "CreateSandboxRequest",
    "CreateSource",
    "DataPlane",
    "Delivery",
    "Digest",
    "DiskAtime",
    "DistributionHolders",
    "DistributionLevel",
    "EffectiveNetwork",
    "EgressMode",
    "Env",
    "EnvironmentStatus",
    "EnvironmentUpdateMode",
    "ErrorBody",
    "ErrorCode",
    "ExecReadiness",
    "ExecutionId",
    "ExpiryAction",
    "Export",
    "ExportRequest",
    "ForkRequest",
    "ForkResult",
    "ForkSpread",
    "GuestDiagnosticCpu",
    "GuestDiagnosticGuard",
    "GuestDiagnosticMemory",
    "GuestDiagnosticProcess",
    "GuestDiagnosticSample",
    "GuestDiagnosticWorkload",
    "GuestHookRun",
    "GuestOomKill",
    "GuestSupervisedCommand",
    "GuestSupervisedEnd",
    "HttpReadiness",
    "ImageDigest",
    "IngressTicket",
    "IngressTicketRequest",
    "Labels",
    "LifecyclePolicy",
    "LifecycleRequest",
    "LimitsRequest",
    "LiveFs",
    "LiveFsCapture",
    "LiveFsDelivery",
    "LocalOnlySourcePolicy",
    "ManifestDigest",
    "MemResize",
    "MemResizeMode",
    "MemoryCompression",
    "MountAccess",
    "MountCacheLookups",
    "MountCachePreset",
    "MountDax",
    "MountDaxMode",
    "MountDeclaration",
    "MountDeviceProfile",
    "MountEphemeralFs",
    "MountSnapshotPolicy",
    "MountSource",
    "MountSourceKind",
    "NetworkBindingPhase",
    "NetworkBindingStatus",
    "NetworkDns",
    "NetworkDnsServer",
    "NetworkInput",
    "NetworkInspectionProfile",
    "NetworkPolicyAllow",
    "NetworkPolicyAllowMode",
    "NetworkPolicyAudit",
    "NetworkPolicyDocument",
    "NetworkPolicyId",
    "NetworkPolicyPortRange",
    "NetworkPolicyReference",
    "NetworkPolicyRule",
    "NetworkPolicySelection",
    "NetworkPolicyTransport",
    "NetworkPolicyVersion",
    "NetworkPolicyVersionList",
    "NetworkPolicyVersionName",
    "NetworkPolicyVersionState",
    "NextCursor",
    "ObjectCompression",
    "ObjectCopy",
    "Operation",
    "OperationId",
    "OperationKind",
    "OperationResource",
    "OperationState",
    "OriginId",
    "PatchSandboxRequest",
    "PauseKind",
    "PauseRequest",
    "PauseRetention",
    "PublishTemplateRequest",
    "RateRequest",
    "ReadinessProbe",
    "RemoteMemoryBackend",
    "RemoteMemoryBackends",
    "RemoteSourcePolicy",
    "ResizeRequest",
    "RestartApplicationRequest",
    "RestoreFrom",
    "RestoreSource",
    "ResumeMode",
    "ResumePlacement",
    "ResumeRequest",
    "RollbackRequest",
    "RootfsRealization",
    "RootfsRealizations",
    "Sandbox",
    "SandboxClass",
    "SandboxDiagnostics",
    "SandboxDiagnosticsInstance",
    "SandboxDiagnosticsRequest",
    "SandboxDiagnosticsSample",
    "SandboxEnvdUsage",
    "SandboxExports",
    "SandboxGuestUsage",
    "SandboxHostUsage",
    "SandboxId",
    "SandboxLimits",
    "SandboxList",
    "SandboxMemoryGuardRequest",
    "SandboxMountAccess",
    "SandboxNetworkUsage",
    "SandboxSentryDump",
    "SandboxSentryDumps",
    "SandboxSentryDumpsRequest",
    "SandboxSentryHealth",
    "SandboxSentryLauncher",
    "SandboxSentryMetric",
    "SandboxSentryReport",
    "SandboxSentryStuck",
    "SandboxState",
    "SandboxUsage",
    "ServedFrom",
    "Snapshot",
    "SnapshotList",
    "SnapshotRequest",
    "SnapshotRestore",
    "SourceClass",
    "SourcePolicy",
    "StartupCheckpoint",
    "StartupRestore",
    "TcpReadiness",
    "Template",
    "TemplateDistribution",
    "TemplateDistributionRequest",
    "TemplateExpiryHookAbort",
    "TemplateHook",
    "TemplateHookAction",
    "TemplateHookFailure",
    "TemplateHookMode",
    "TemplateHooks",
    "TemplateList",
    "TemplateLiveness",
    "TemplateLivenessProbe",
    "TemplateMountSlot",
    "TemplateName",
    "TemplateReadiness",
    "TemplateRef",
    "TemplateRegistration",
    "TemplateRestart",
    "TemplateSentryOptions",
    "TemplateStart",
    "TemplateStartupRequest",
    "TemplateVersion",
    "TemplateVersionList",
    "TenantId",
    "TokenRate",
    "Toolkit",
    "ToolkitAccepted",
    "ToolkitDistributionRequest",
    "ToolkitFormat",
    "ToolkitList",
    "ToolkitMountMode",
    "ToolkitMountRequest",
    "ToolkitOwner",
    "ToolkitRequest",
    "ToolkitSource",
    "ToolkitState",
    "ToolsReleaseName",
    "UpdateEnvironmentRequest",
    "UpdateNetworkPolicyRequest",
    "VcpusResize",
    "WarmFailure",
    "WarmProfile",
    "WarmProfileId",
    "WarmProfileList",
    "WarmProfileRequest",
    "WarmRestoreStart",
    "WarmSource",
];

/// The values of the document's string enumerations, by schema name, sorted by name.
pub const ENUMERATIONS: &[(&str, &[&str])] = &[
    (
        "ApplicationPhase",
        &[
            "absent", "running", "stopping", "starting", "ready", "failed",
        ],
    ),
    ("ApplicationStart", &["restored", "started", "none"]),
    (
        "ArtifactState",
        &[
            "staging", "sealed", "ready", "deleting", "purging", "purged",
        ],
    ),
    ("Backend", &["firecracker", "cloud-hv", "simulated"]),
    ("DiskAtime", &["noatime", "relatime"]),
    ("DistributionLevel", &["head", "hot", "disk", "full"]),
    ("EgressMode", &["native"]),
    ("EnvironmentUpdateMode", &["replace", "patch"]),
    (
        "ErrorCode",
        &[
            "invalid_request",
            "unsupported_combination",
            "unauthenticated",
            "forbidden",
            "not_found",
            "lifecycle_conflict",
            "idempotency_conflict",
            "operation_superseded",
            "explicit_resume_required",
            "revision_gap",
            "snapshot_not_ready",
            "not_capturable",
            "gone",
            "sandbox_not_ready",
            "quota_exceeded",
            "rate_limited",
            "capacity_unavailable",
            "owner_unavailable",
            "restoring",
            "artifact_unavailable",
            "snapshot_not_restorable",
            "publication_failed",
            "create_outcome_ambiguous",
            "operation_outcome_ambiguous",
            "internal",
        ],
    ),
    ("ExpiryAction", &["kill", "pause"]),
    (
        "LiveFsCapture",
        &["no_capture", "detach_on_pause", "remount_on_resume"],
    ),
    ("LiveFsDelivery", &["nfs"]),
    ("MemResizeMode", &["grow", "grow_and_shrink"]),
    (
        "MemoryCompression",
        &[
            "none", "lz4", "zstd:1", "zstd:2", "zstd:3", "zstd:4", "zstd:5", "zstd:6", "zstd:7",
            "zstd:8", "zstd:9", "zstd:10", "zstd:11", "zstd:12", "zstd:13", "zstd:14", "zstd:15",
            "zstd:16", "zstd:17", "zstd:18", "zstd:19", "zstd:20", "zstd:21", "zstd:22",
        ],
    ),
    ("MountAccess", &["read_only", "exclusive", "shared_write"]),
    ("MountCacheLookups", &["all", "positive"]),
    (
        "MountCachePreset",
        &[
            "immutable_long_ttl",
            "exclusive_writeback",
            "shared_conservative",
        ],
    ),
    ("MountDaxMode", &["disabled", "window"]),
    ("MountEphemeralFs", &["ext4", "xfs"]),
    ("MountSnapshotPolicy", &["excluded", "read_only"]),
    (
        "MountSourceKind",
        &[
            "host_directory",
            "external_socket",
            "ephemeral",
            "in_band",
            "provider",
        ],
    ),
    (
        "NetworkBindingPhase",
        &["preparing", "transferring", "applied", "closing", "closed"],
    ),
    ("NetworkInspectionProfile", &["packet", "http_tls_sni"]),
    ("NetworkPolicyAllowMode", &["unrestricted", "none", "rules"]),
    ("NetworkPolicyAudit", &["none", "metadata", "full"]),
    (
        "NetworkPolicyTransport",
        &["any", "tcp", "udp", "icmp", "icmpv6"],
    ),
    (
        "NetworkPolicyVersionState",
        &["active", "retired", "revoked"],
    ),
    (
        "ObjectCompression",
        &[
            "none", "lz4", "zstd:1", "zstd:2", "zstd:3", "zstd:4", "zstd:5", "zstd:6", "zstd:7",
            "zstd:8", "zstd:9", "zstd:10", "zstd:11", "zstd:12", "zstd:13", "zstd:14", "zstd:15",
            "zstd:16", "zstd:17", "zstd:18", "zstd:19", "zstd:20", "zstd:21", "zstd:22",
        ],
    ),
    (
        "OperationKind",
        &[
            "pause",
            "fork",
            "template_prepare",
            "template_publish",
            "migrate",
            "toolkit_build",
        ],
    ),
    (
        "OperationState",
        &["accepted", "running", "succeeded", "failed", "cancelled"],
    ),
    ("PauseKind", &["memory", "filesystem_only"]),
    ("PauseRetention", &["node_local", "archived"]),
    ("RemoteMemoryBackend", &["device"]),
    ("ResumeMode", &["memory_restore", "cold_boot"]),
    ("ResumePlacement", &["local", "any"]),
    ("RootfsRealization", &["served", "assembled"]),
    ("SandboxClass", &["latency_sensitive", "best_effort"]),
    (
        "SandboxMountAccess",
        &["read_only", "exclusive", "shared_write"],
    ),
    ("SandboxSentryLauncher", &["agent", "oci"]),
    (
        "SandboxState",
        &[
            "creating",
            "restoring",
            "running",
            "snapshotting",
            "forking",
            "pausing",
            "paused",
            "archiving",
            "resuming",
            "rolling_back",
            "killing",
            "quarantined",
        ],
    ),
    ("ServedFrom", &["warm", "snapshot", "template"]),
    (
        "SourceClass",
        &[
            "local_complete",
            "local_sparse",
            "peer",
            "oci_registry",
            "object_store",
        ],
    ),
    ("TemplateExpiryHookAbort", &["kill", "filesystem_only"]),
    ("TemplateHookFailure", &["ignore", "abort"]),
    ("TemplateHookMode", &["sync", "async"]),
    ("TemplateRestart", &["never", "on_failure", "always"]),
    (
        "ToolkitFormat",
        &["directory", "file", "tar", "tar.gz", "zip"],
    ),
    ("ToolkitMountMode", &["ro", "rw"]),
    ("ToolkitState", &["building", "ready", "failed"]),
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
        &RE_0, &RE_1, &RE_2, &RE_3, &RE_4, &RE_5, &RE_6, &RE_7, &RE_8, &RE_9, &RE_10, &RE_11,
        &RE_12, &RE_13, &RE_14, &RE_15,
    ]
    .iter()
    .all(|r| r.is_some())
}

impl Validated for models::ApplicationPhase {
    const NAME: &'static str = "ApplicationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_phase(value, &At::Root)
    }
}

impl Validated for models::ApplicationStart {
    const NAME: &'static str = "ApplicationStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_start(value, &At::Root)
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

impl Validated for models::ArtifactState {
    const NAME: &'static str = "ArtifactState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_state(value, &At::Root)
    }
}

impl Validated for models::Backend {
    const NAME: &'static str = "Backend";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_backend(value, &At::Root)
    }
}

impl Validated for models::BootSource {
    const NAME: &'static str = "BootSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_boot_source(value, &At::Root)
    }
}

impl Validated for models::BootStart {
    const NAME: &'static str = "BootStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_boot_start(value, &At::Root)
    }
}

impl Validated for models::ConnectTicket {
    const NAME: &'static str = "ConnectTicket";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_connect_ticket(value, &At::Root)
    }
}

impl Validated for models::CreateSandboxRequest {
    const NAME: &'static str = "CreateSandboxRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_create_sandbox_request(value, &At::Root)
    }
}

impl Validated for models::CreateSource {
    const NAME: &'static str = "CreateSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_create_source(value, &At::Root)
    }
}

impl Validated for models::DataPlane {
    const NAME: &'static str = "DataPlane";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane(value, &At::Root)
    }
}

impl Validated for models::Delivery {
    const NAME: &'static str = "Delivery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_delivery(value, &At::Root)
    }
}

impl Validated for models::DiskAtime {
    const NAME: &'static str = "DiskAtime";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_atime(value, &At::Root)
    }
}

impl Validated for models::DistributionHolders {
    const NAME: &'static str = "DistributionHolders";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_distribution_holders(value, &At::Root)
    }
}

impl Validated for models::DistributionLevel {
    const NAME: &'static str = "DistributionLevel";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_distribution_level(value, &At::Root)
    }
}

impl Validated for models::EffectiveNetwork {
    const NAME: &'static str = "EffectiveNetwork";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_effective_network(value, &At::Root)
    }
}

impl Validated for models::EgressMode {
    const NAME: &'static str = "EgressMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_egress_mode(value, &At::Root)
    }
}

impl Validated for models::EnvironmentStatus {
    const NAME: &'static str = "EnvironmentStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_environment_status(value, &At::Root)
    }
}

impl Validated for models::EnvironmentUpdateMode {
    const NAME: &'static str = "EnvironmentUpdateMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_environment_update_mode(value, &At::Root)
    }
}

impl Validated for models::ErrorBody {
    const NAME: &'static str = "ErrorBody";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_error_body(value, &At::Root)
    }
}

impl Validated for models::ErrorCode {
    const NAME: &'static str = "ErrorCode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_error_code(value, &At::Root)
    }
}

impl Validated for models::ExecReadiness {
    const NAME: &'static str = "ExecReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exec_readiness(value, &At::Root)
    }
}

impl Validated for models::ExpiryAction {
    const NAME: &'static str = "ExpiryAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_expiry_action(value, &At::Root)
    }
}

impl Validated for models::Export {
    const NAME: &'static str = "Export";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_export(value, &At::Root)
    }
}

impl Validated for models::ExportRequest {
    const NAME: &'static str = "ExportRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_export_request(value, &At::Root)
    }
}

impl Validated for models::ForkRequest {
    const NAME: &'static str = "ForkRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_fork_request(value, &At::Root)
    }
}

impl Validated for models::ForkResult {
    const NAME: &'static str = "ForkResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_fork_result(value, &At::Root)
    }
}

impl Validated for models::ForkSpread {
    const NAME: &'static str = "ForkSpread";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_fork_spread(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticCpu {
    const NAME: &'static str = "GuestDiagnosticCpu";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_cpu(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticGuard {
    const NAME: &'static str = "GuestDiagnosticGuard";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_guard(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticMemory {
    const NAME: &'static str = "GuestDiagnosticMemory";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_memory(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticProcess {
    const NAME: &'static str = "GuestDiagnosticProcess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_process(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticSample {
    const NAME: &'static str = "GuestDiagnosticSample";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_sample(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticWorkload {
    const NAME: &'static str = "GuestDiagnosticWorkload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_workload(value, &At::Root)
    }
}

impl Validated for models::GuestHookRun {
    const NAME: &'static str = "GuestHookRun";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_hook_run(value, &At::Root)
    }
}

impl Validated for models::GuestOomKill {
    const NAME: &'static str = "GuestOomKill";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_oom_kill(value, &At::Root)
    }
}

impl Validated for models::GuestSupervisedCommand {
    const NAME: &'static str = "GuestSupervisedCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_supervised_command(value, &At::Root)
    }
}

impl Validated for models::GuestSupervisedEnd {
    const NAME: &'static str = "GuestSupervisedEnd";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_supervised_end(value, &At::Root)
    }
}

impl Validated for models::HttpReadiness {
    const NAME: &'static str = "HttpReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_http_readiness(value, &At::Root)
    }
}

impl Validated for models::IngressTicket {
    const NAME: &'static str = "IngressTicket";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ingress_ticket(value, &At::Root)
    }
}

impl Validated for models::IngressTicketRequest {
    const NAME: &'static str = "IngressTicketRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ingress_ticket_request(value, &At::Root)
    }
}

impl Validated for models::LifecyclePolicy {
    const NAME: &'static str = "LifecyclePolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lifecycle_policy(value, &At::Root)
    }
}

impl Validated for models::LifecycleRequest {
    const NAME: &'static str = "LifecycleRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lifecycle_request(value, &At::Root)
    }
}

impl Validated for models::LimitsRequest {
    const NAME: &'static str = "LimitsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_limits_request(value, &At::Root)
    }
}

impl Validated for models::LiveFs {
    const NAME: &'static str = "LiveFs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_live_fs(value, &At::Root)
    }
}

impl Validated for models::LiveFsCapture {
    const NAME: &'static str = "LiveFsCapture";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_live_fs_capture(value, &At::Root)
    }
}

impl Validated for models::LiveFsDelivery {
    const NAME: &'static str = "LiveFsDelivery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_live_fs_delivery(value, &At::Root)
    }
}

impl Validated for models::LocalOnlySourcePolicy {
    const NAME: &'static str = "LocalOnlySourcePolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_local_only_source_policy(value, &At::Root)
    }
}

impl Validated for models::MemResize {
    const NAME: &'static str = "MemResize";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mem_resize(value, &At::Root)
    }
}

impl Validated for models::MemResizeMode {
    const NAME: &'static str = "MemResizeMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mem_resize_mode(value, &At::Root)
    }
}

impl Validated for models::MemoryCompression {
    const NAME: &'static str = "MemoryCompression";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_memory_compression(value, &At::Root)
    }
}

impl Validated for models::MountAccess {
    const NAME: &'static str = "MountAccess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_access(value, &At::Root)
    }
}

impl Validated for models::MountCacheLookups {
    const NAME: &'static str = "MountCacheLookups";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_cache_lookups(value, &At::Root)
    }
}

impl Validated for models::MountCachePreset {
    const NAME: &'static str = "MountCachePreset";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_cache_preset(value, &At::Root)
    }
}

impl Validated for models::MountDax {
    const NAME: &'static str = "MountDax";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_dax(value, &At::Root)
    }
}

impl Validated for models::MountDaxMode {
    const NAME: &'static str = "MountDaxMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_dax_mode(value, &At::Root)
    }
}

impl Validated for models::MountDeclaration {
    const NAME: &'static str = "MountDeclaration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_declaration(value, &At::Root)
    }
}

impl Validated for models::MountDeviceProfile {
    const NAME: &'static str = "MountDeviceProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_device_profile(value, &At::Root)
    }
}

impl Validated for models::MountEphemeralFs {
    const NAME: &'static str = "MountEphemeralFs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_ephemeral_fs(value, &At::Root)
    }
}

impl Validated for models::MountSnapshotPolicy {
    const NAME: &'static str = "MountSnapshotPolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_snapshot_policy(value, &At::Root)
    }
}

impl Validated for models::MountSource {
    const NAME: &'static str = "MountSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_source(value, &At::Root)
    }
}

impl Validated for models::MountSourceKind {
    const NAME: &'static str = "MountSourceKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mount_source_kind(value, &At::Root)
    }
}

impl Validated for models::NetworkBindingPhase {
    const NAME: &'static str = "NetworkBindingPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_binding_phase(value, &At::Root)
    }
}

impl Validated for models::NetworkBindingStatus {
    const NAME: &'static str = "NetworkBindingStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_binding_status(value, &At::Root)
    }
}

impl Validated for models::NetworkDns {
    const NAME: &'static str = "NetworkDns";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_dns(value, &At::Root)
    }
}

impl Validated for models::NetworkDnsServer {
    const NAME: &'static str = "NetworkDnsServer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_dns_server(value, &At::Root)
    }
}

impl Validated for models::NetworkInput {
    const NAME: &'static str = "NetworkInput";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_input(value, &At::Root)
    }
}

impl Validated for models::NetworkInspectionProfile {
    const NAME: &'static str = "NetworkInspectionProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_inspection_profile(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyAllow {
    const NAME: &'static str = "NetworkPolicyAllow";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_allow(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyAllowMode {
    const NAME: &'static str = "NetworkPolicyAllowMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_allow_mode(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyAudit {
    const NAME: &'static str = "NetworkPolicyAudit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_audit(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyDocument {
    const NAME: &'static str = "NetworkPolicyDocument";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_document(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyPortRange {
    const NAME: &'static str = "NetworkPolicyPortRange";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_port_range(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyReference {
    const NAME: &'static str = "NetworkPolicyReference";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_reference(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyRule {
    const NAME: &'static str = "NetworkPolicyRule";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_rule(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicySelection {
    const NAME: &'static str = "NetworkPolicySelection";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_selection(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyTransport {
    const NAME: &'static str = "NetworkPolicyTransport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_transport(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyVersion {
    const NAME: &'static str = "NetworkPolicyVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_version(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyVersionList {
    const NAME: &'static str = "NetworkPolicyVersionList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_version_list(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyVersionState {
    const NAME: &'static str = "NetworkPolicyVersionState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_version_state(value, &At::Root)
    }
}

impl Validated for models::ObjectCompression {
    const NAME: &'static str = "ObjectCompression";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_compression(value, &At::Root)
    }
}

impl Validated for models::ObjectCopy {
    const NAME: &'static str = "ObjectCopy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_copy(value, &At::Root)
    }
}

impl Validated for models::Operation {
    const NAME: &'static str = "Operation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation(value, &At::Root)
    }
}

impl Validated for models::OperationKind {
    const NAME: &'static str = "OperationKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_kind(value, &At::Root)
    }
}

impl Validated for models::OperationResource {
    const NAME: &'static str = "OperationResource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_resource(value, &At::Root)
    }
}

impl Validated for models::OperationState {
    const NAME: &'static str = "OperationState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_state(value, &At::Root)
    }
}

impl Validated for models::PatchSandboxRequest {
    const NAME: &'static str = "PatchSandboxRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_patch_sandbox_request(value, &At::Root)
    }
}

impl Validated for models::PauseKind {
    const NAME: &'static str = "PauseKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_kind(value, &At::Root)
    }
}

impl Validated for models::PauseRequest {
    const NAME: &'static str = "PauseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_request(value, &At::Root)
    }
}

impl Validated for models::PauseRetention {
    const NAME: &'static str = "PauseRetention";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_retention(value, &At::Root)
    }
}

impl Validated for models::PublishTemplateRequest {
    const NAME: &'static str = "PublishTemplateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_publish_template_request(value, &At::Root)
    }
}

impl Validated for models::RateRequest {
    const NAME: &'static str = "RateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rate_request(value, &At::Root)
    }
}

impl Validated for models::ReadinessProbe {
    const NAME: &'static str = "ReadinessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_readiness_probe(value, &At::Root)
    }
}

impl Validated for models::RemoteMemoryBackend {
    const NAME: &'static str = "RemoteMemoryBackend";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_remote_memory_backend(value, &At::Root)
    }
}

impl Validated for models::RemoteSourcePolicy {
    const NAME: &'static str = "RemoteSourcePolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_remote_source_policy(value, &At::Root)
    }
}

impl Validated for models::ResizeRequest {
    const NAME: &'static str = "ResizeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resize_request(value, &At::Root)
    }
}

impl Validated for models::RestartApplicationRequest {
    const NAME: &'static str = "RestartApplicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restart_application_request(value, &At::Root)
    }
}

impl Validated for models::RestoreFrom {
    const NAME: &'static str = "RestoreFrom";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_from(value, &At::Root)
    }
}

impl Validated for models::RestoreSource {
    const NAME: &'static str = "RestoreSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_source(value, &At::Root)
    }
}

impl Validated for models::ResumeMode {
    const NAME: &'static str = "ResumeMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resume_mode(value, &At::Root)
    }
}

impl Validated for models::ResumePlacement {
    const NAME: &'static str = "ResumePlacement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resume_placement(value, &At::Root)
    }
}

impl Validated for models::ResumeRequest {
    const NAME: &'static str = "ResumeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resume_request(value, &At::Root)
    }
}

impl Validated for models::RollbackRequest {
    const NAME: &'static str = "RollbackRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rollback_request(value, &At::Root)
    }
}

impl Validated for models::RootfsRealization {
    const NAME: &'static str = "RootfsRealization";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_realization(value, &At::Root)
    }
}

impl Validated for models::Sandbox {
    const NAME: &'static str = "Sandbox";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox(value, &At::Root)
    }
}

impl Validated for models::SandboxClass {
    const NAME: &'static str = "SandboxClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_class(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnostics {
    const NAME: &'static str = "SandboxDiagnostics";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnosticsInstance {
    const NAME: &'static str = "SandboxDiagnosticsInstance";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics_instance(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnosticsRequest {
    const NAME: &'static str = "SandboxDiagnosticsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics_request(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnosticsSample {
    const NAME: &'static str = "SandboxDiagnosticsSample";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics_sample(value, &At::Root)
    }
}

impl Validated for models::SandboxEnvdUsage {
    const NAME: &'static str = "SandboxEnvdUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_envd_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxExports {
    const NAME: &'static str = "SandboxExports";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_exports(value, &At::Root)
    }
}

impl Validated for models::SandboxGuestUsage {
    const NAME: &'static str = "SandboxGuestUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_guest_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxHostUsage {
    const NAME: &'static str = "SandboxHostUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_host_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxLimits {
    const NAME: &'static str = "SandboxLimits";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_limits(value, &At::Root)
    }
}

impl Validated for models::SandboxList {
    const NAME: &'static str = "SandboxList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_list(value, &At::Root)
    }
}

impl Validated for models::SandboxMemoryGuardRequest {
    const NAME: &'static str = "SandboxMemoryGuardRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_memory_guard_request(value, &At::Root)
    }
}

impl Validated for models::SandboxMountAccess {
    const NAME: &'static str = "SandboxMountAccess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_mount_access(value, &At::Root)
    }
}

impl Validated for models::SandboxNetworkUsage {
    const NAME: &'static str = "SandboxNetworkUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_network_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryDump {
    const NAME: &'static str = "SandboxSentryDump";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_dump(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryDumps {
    const NAME: &'static str = "SandboxSentryDumps";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_dumps(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryDumpsRequest {
    const NAME: &'static str = "SandboxSentryDumpsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_dumps_request(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryHealth {
    const NAME: &'static str = "SandboxSentryHealth";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_health(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryLauncher {
    const NAME: &'static str = "SandboxSentryLauncher";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_launcher(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryMetric {
    const NAME: &'static str = "SandboxSentryMetric";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_metric(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryReport {
    const NAME: &'static str = "SandboxSentryReport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_report(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryStuck {
    const NAME: &'static str = "SandboxSentryStuck";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_stuck(value, &At::Root)
    }
}

impl Validated for models::SandboxState {
    const NAME: &'static str = "SandboxState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_state(value, &At::Root)
    }
}

impl Validated for models::SandboxUsage {
    const NAME: &'static str = "SandboxUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_usage(value, &At::Root)
    }
}

impl Validated for models::ServedFrom {
    const NAME: &'static str = "ServedFrom";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_served_from(value, &At::Root)
    }
}

impl Validated for models::Snapshot {
    const NAME: &'static str = "Snapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_snapshot(value, &At::Root)
    }
}

impl Validated for models::SnapshotList {
    const NAME: &'static str = "SnapshotList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_snapshot_list(value, &At::Root)
    }
}

impl Validated for models::SnapshotRequest {
    const NAME: &'static str = "SnapshotRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_snapshot_request(value, &At::Root)
    }
}

impl Validated for models::SnapshotRestore {
    const NAME: &'static str = "SnapshotRestore";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_snapshot_restore(value, &At::Root)
    }
}

impl Validated for models::SourceClass {
    const NAME: &'static str = "SourceClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_source_class(value, &At::Root)
    }
}

impl Validated for models::SourcePolicy {
    const NAME: &'static str = "SourcePolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_source_policy(value, &At::Root)
    }
}

impl Validated for models::StartupCheckpoint {
    const NAME: &'static str = "StartupCheckpoint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_startup_checkpoint(value, &At::Root)
    }
}

impl Validated for models::StartupRestore {
    const NAME: &'static str = "StartupRestore";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_startup_restore(value, &At::Root)
    }
}

impl Validated for models::TcpReadiness {
    const NAME: &'static str = "TcpReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tcp_readiness(value, &At::Root)
    }
}

impl Validated for models::Template {
    const NAME: &'static str = "Template";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template(value, &At::Root)
    }
}

impl Validated for models::TemplateDistribution {
    const NAME: &'static str = "TemplateDistribution";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_distribution(value, &At::Root)
    }
}

impl Validated for models::TemplateDistributionRequest {
    const NAME: &'static str = "TemplateDistributionRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_distribution_request(value, &At::Root)
    }
}

impl Validated for models::TemplateExpiryHookAbort {
    const NAME: &'static str = "TemplateExpiryHookAbort";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_expiry_hook_abort(value, &At::Root)
    }
}

impl Validated for models::TemplateHook {
    const NAME: &'static str = "TemplateHook";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook(value, &At::Root)
    }
}

impl Validated for models::TemplateHookAction {
    const NAME: &'static str = "TemplateHookAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook_action(value, &At::Root)
    }
}

impl Validated for models::TemplateHookFailure {
    const NAME: &'static str = "TemplateHookFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook_failure(value, &At::Root)
    }
}

impl Validated for models::TemplateHookMode {
    const NAME: &'static str = "TemplateHookMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook_mode(value, &At::Root)
    }
}

impl Validated for models::TemplateHooks {
    const NAME: &'static str = "TemplateHooks";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hooks(value, &At::Root)
    }
}

impl Validated for models::TemplateList {
    const NAME: &'static str = "TemplateList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_list(value, &At::Root)
    }
}

impl Validated for models::TemplateLiveness {
    const NAME: &'static str = "TemplateLiveness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_liveness(value, &At::Root)
    }
}

impl Validated for models::TemplateLivenessProbe {
    const NAME: &'static str = "TemplateLivenessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_liveness_probe(value, &At::Root)
    }
}

impl Validated for models::TemplateMountSlot {
    const NAME: &'static str = "TemplateMountSlot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_mount_slot(value, &At::Root)
    }
}

impl Validated for models::TemplateReadiness {
    const NAME: &'static str = "TemplateReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_readiness(value, &At::Root)
    }
}

impl Validated for models::TemplateRegistration {
    const NAME: &'static str = "TemplateRegistration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_registration(value, &At::Root)
    }
}

impl Validated for models::TemplateRestart {
    const NAME: &'static str = "TemplateRestart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_restart(value, &At::Root)
    }
}

impl Validated for models::TemplateSentryOptions {
    const NAME: &'static str = "TemplateSentryOptions";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_sentry_options(value, &At::Root)
    }
}

impl Validated for models::TemplateStart {
    const NAME: &'static str = "TemplateStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_start(value, &At::Root)
    }
}

impl Validated for models::TemplateStartupRequest {
    const NAME: &'static str = "TemplateStartupRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_startup_request(value, &At::Root)
    }
}

impl Validated for models::TemplateVersion {
    const NAME: &'static str = "TemplateVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_version(value, &At::Root)
    }
}

impl Validated for models::TemplateVersionList {
    const NAME: &'static str = "TemplateVersionList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_version_list(value, &At::Root)
    }
}

impl Validated for models::TokenRate {
    const NAME: &'static str = "TokenRate";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_token_rate(value, &At::Root)
    }
}

impl Validated for models::Toolkit {
    const NAME: &'static str = "Toolkit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit(value, &At::Root)
    }
}

impl Validated for models::ToolkitAccepted {
    const NAME: &'static str = "ToolkitAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_accepted(value, &At::Root)
    }
}

impl Validated for models::ToolkitDistributionRequest {
    const NAME: &'static str = "ToolkitDistributionRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_distribution_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitFormat {
    const NAME: &'static str = "ToolkitFormat";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_format(value, &At::Root)
    }
}

impl Validated for models::ToolkitList {
    const NAME: &'static str = "ToolkitList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_list(value, &At::Root)
    }
}

impl Validated for models::ToolkitMountMode {
    const NAME: &'static str = "ToolkitMountMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_mount_mode(value, &At::Root)
    }
}

impl Validated for models::ToolkitMountRequest {
    const NAME: &'static str = "ToolkitMountRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_mount_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitOwner {
    const NAME: &'static str = "ToolkitOwner";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_owner(value, &At::Root)
    }
}

impl Validated for models::ToolkitRequest {
    const NAME: &'static str = "ToolkitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitSource {
    const NAME: &'static str = "ToolkitSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_source(value, &At::Root)
    }
}

impl Validated for models::ToolkitState {
    const NAME: &'static str = "ToolkitState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_state(value, &At::Root)
    }
}

impl Validated for models::UpdateEnvironmentRequest {
    const NAME: &'static str = "UpdateEnvironmentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_update_environment_request(value, &At::Root)
    }
}

impl Validated for models::UpdateNetworkPolicyRequest {
    const NAME: &'static str = "UpdateNetworkPolicyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_update_network_policy_request(value, &At::Root)
    }
}

impl Validated for models::VcpusResize {
    const NAME: &'static str = "VcpusResize";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_vcpus_resize(value, &At::Root)
    }
}

impl Validated for models::WarmFailure {
    const NAME: &'static str = "WarmFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_failure(value, &At::Root)
    }
}

impl Validated for models::WarmProfile {
    const NAME: &'static str = "WarmProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_profile(value, &At::Root)
    }
}

impl Validated for models::WarmProfileList {
    const NAME: &'static str = "WarmProfileList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_profile_list(value, &At::Root)
    }
}

impl Validated for models::WarmProfileRequest {
    const NAME: &'static str = "WarmProfileRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_profile_request(value, &At::Root)
    }
}

impl Validated for models::WarmRestoreStart {
    const NAME: &'static str = "WarmRestoreStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_restore_start(value, &At::Root)
    }
}

impl Validated for models::WarmSource {
    const NAME: &'static str = "WarmSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_source(value, &At::Root)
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
    LazyLock::new(|| Regex::new(r"^art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{32}$").ok());
static RE_1: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^sha256:[0-9a-f]{64}$").ok());
static RE_2: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").ok());
static RE_3: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,64}$").ok());
static RE_4: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/").ok());
static RE_5: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$").ok());
static RE_6: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9.-]*$").ok());
static RE_7: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$").ok());
static RE_8: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").ok());
static RE_9: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_-]{0,63}$").ok());
static RE_10: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").ok());
static RE_11: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
static RE_12: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_13: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{8}$").ok());
static RE_14: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_15: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,62}$").ok());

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

fn check_application_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("restored" | "started" | "none"))),
        at,
        "not a value of the enumeration",
    )?;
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
    for (k1, x2) in v.as_object().into_iter().flatten() {
        let at3 = &At::Key(at, k1);
        match k1.as_str() {
            "generation" => {
                refuse(!(is_integer(x2)), at3, "not integer")?;
                refuse(below(x2, 0), at3, "below 0")?;
            }
            "phase" => {
                check_application_phase(x2, at3)?;
            }
            "environment_epoch" => {
                refuse(!(x2.is_string()), at3, "not string")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x2)), at3, "not integer")?;
                refuse(below(x2, 0), at3, "below 0")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x2)), at3, "not integer")?;
                refuse(below(x2, 0), at3, "below 0")?;
            }
            "failure" => {
                refuse(!(x2.is_string()), at3, "not string")?;
            }
            "operation_id" => {
                refuse(!(x2.is_string()), at3, "not string")?;
            }
            _ => {
                return at3.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k4, x5) in v.as_object().into_iter().flatten() {
        let at6 = &At::Key(at, k4);
        match k4.as_str() {
            "argv" => {
                refuse(!(x5.is_array()), at6, "not array")?;
                refuse(items_below(x5, 1), at6, "fewer than 1 items")?;
                refuse(items_above(x5, 256), at6, "more than 256 items")?;
                for (i, x7) in x5.as_array().into_iter().flatten().enumerate() {
                    let at8 = &At::Index(at6, i);
                    refuse(!(x7.is_string()), at8, "not string")?;
                    refuse(chars_below(x7, 1), at8, "shorter than 1 characters")?;
                    refuse(chars_above(x7, 4096), at8, "longer than 4096 characters")?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
                refuse(below(x5, 100), at6, "below 100")?;
                refuse(above(x5, 60000), at6, "above 60000")?;
            }
            _ => {
                return at6.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_0, v),
        at,
        "does not match ^art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{32}$",
    )?;
    Ok(())
}

fn check_artifact_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("staging" | "sealed" | "ready" | "deleting" | "purging" | "purged")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_backend(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("firecracker" | "cloud-hv" | "simulated"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_boot_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k9, x10) in v.as_object().into_iter().flatten() {
        let at11 = &At::Key(at, k9);
        match k9.as_str() {
            "kind" => {
                refuse(!(x10.is_string()), at11, "not string")?;
                refuse(
                    !(matches!(x10.as_str(), Some("boot"))),
                    at11,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                check_template_ref(x10, at11)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x10)), at11, "not integer")?;
                refuse(below(x10, 1), at11, "below 1")?;
                refuse(above(x10, 32), at11, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x10)), at11, "not integer")?;
                refuse(below(x10, 1), at11, "below 1")?;
            }
            "vcpus_resize" => {
                check_vcpus_resize(x10, at11)?;
            }
            "mem_resize" => {
                check_mem_resize(x10, at11)?;
            }
            _ => {
                return at11.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_boot_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k12, x13) in v.as_object().into_iter().flatten() {
        let at14 = &At::Key(at, k12);
        match k12.as_str() {
            "kind" => {
                refuse(!(x13.is_string()), at14, "not string")?;
                refuse(
                    !(matches!(x13.as_str(), Some("boot"))),
                    at14,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x13.is_string()), at14, "not string")?;
                refuse(chars_below(x13, 1), at14, "shorter than 1 characters")?;
                refuse(chars_above(x13, 256), at14, "longer than 256 characters")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x13)), at14, "not integer")?;
                refuse(below(x13, 1), at14, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x13)), at14, "not integer")?;
                refuse(below(x13, 1), at14, "below 1")?;
            }
            "vcpus_resize" => {
                check_vcpus_resize(x13, at14)?;
            }
            "mem_resize" => {
                check_mem_resize(x13, at14)?;
            }
            _ => {
                return at14.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_connect_ticket(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "ticket"), at, "missing field ticket")?;
    refuse(
        missing(v, "expires_at_ms"),
        at,
        "missing field expires_at_ms",
    )?;
    for (k15, x16) in v.as_object().into_iter().flatten() {
        let at17 = &At::Key(at, k15);
        match k15.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x16, at17)?;
            }
            "ticket" => {
                refuse(!(x16.is_string()), at17, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x16)), at17, "not integer")?;
                refuse(below(x16, 0), at17, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_create_sandbox_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k18, x19) in v.as_object().into_iter().flatten() {
        let at20 = &At::Key(at, k18);
        match k18.as_str() {
            "source" => {
                check_create_source(x19, at20)?;
            }
            "delivery" => {
                check_delivery(x19, at20)?;
            }
            "restart_application" => {
                refuse(!(x19.is_boolean()), at20, "not boolean")?;
            }
            "lifecycle" => {
                check_lifecycle_request(x19, at20)?;
            }
            "network" => {
                check_network_input(x19, at20)?;
            }
            "labels" => {
                check_labels(x19, at20)?;
            }
            "class" => {
                check_sandbox_class(x19, at20)?;
            }
            "limits" => {
                check_limits_request(x19, at20)?;
            }
            "env" => {
                check_env(x19, at20)?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x19)), at20, "not integer")?;
                refuse(below(x19, 1), at20, "below 1")?;
            }
            "mounts" => {
                refuse(!(x19.is_array()), at20, "not array")?;
                refuse(items_above(x19, 16), at20, "more than 16 items")?;
                for (i, x21) in x19.as_array().into_iter().flatten().enumerate() {
                    let at22 = &At::Index(at20, i);
                    check_mount_declaration(x21, at22)?;
                }
            }
            "live_fs" => {
                check_live_fs(x19, at20)?;
            }
            "toolkits" => {
                refuse(!(x19.is_array()), at20, "not array")?;
                refuse(items_above(x19, 8), at20, "more than 8 items")?;
                for (i, x23) in x19.as_array().into_iter().flatten().enumerate() {
                    let at24 = &At::Index(at20, i);
                    check_toolkit_mount_request(x23, at24)?;
                }
            }
            "exports" => {
                refuse(!(x19.is_string()), at20, "not string")?;
                refuse(chars_below(x19, 2), at20, "shorter than 2 characters")?;
                refuse(chars_above(x19, 4096), at20, "longer than 4096 characters")?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x19, at20)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x19, at20)?;
            }
            "source_policy" => {
                check_source_policy(x19, at20)?;
            }
            _ => {
                return at20.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_create_source(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_boot_source(v, at).is_ok())
        + usize::from(check_restore_source(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_data_plane(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "endpoint"), at, "missing field endpoint")?;
    refuse(missing(v, "protocol"), at, "missing field protocol")?;
    for (k25, x26) in v.as_object().into_iter().flatten() {
        let at27 = &At::Key(at, k25);
        match k25.as_str() {
            "mode" => {
                refuse(!(x26.is_string()), at27, "not string")?;
                refuse(
                    !(matches!(x26.as_str(), Some("redirect"))),
                    at27,
                    "not a value of the enumeration",
                )?;
            }
            "endpoint" => {
                refuse(!(x26.is_string()), at27, "not string")?;
            }
            "protocol" => {
                refuse(!(x26.is_string()), at27, "not string")?;
                refuse(
                    !(matches!(x26.as_str(), Some("sandbox-vsock-http-upgrade-v1"))),
                    at27,
                    "not a value of the enumeration",
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_delivery(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k28, x29) in v.as_object().into_iter().flatten() {
        let at30 = &At::Key(at, k28);
        match k28.as_str() {
            "warm" => {
                refuse(!(x29.is_string()), at30, "not string")?;
                refuse(
                    !(matches!(x29.as_str(), Some("prefer" | "never"))),
                    at30,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at30.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_1, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_disk_atime(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("noatime" | "relatime"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_distribution_holders(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k31, x32) in v.as_object().into_iter().flatten() {
        let at33 = &At::Key(at, k31);
        match k31.as_str() {
            "level" => {
                check_distribution_level(x32, at33)?;
            }
            "nodes" => {
                refuse(!(x32.is_array()), at33, "not array")?;
                for (i, x34) in x32.as_array().into_iter().flatten().enumerate() {
                    let at35 = &At::Index(at33, i);
                    refuse(!(x34.is_string()), at35, "not string")?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_distribution_level(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("head" | "hot" | "disk" | "full"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_effective_network(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    refuse(missing(v, "inspection"), at, "missing field inspection")?;
    refuse(
        missing(v, "policy_digest"),
        at,
        "missing field policy_digest",
    )?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    refuse(
        missing(v, "binding_revision"),
        at,
        "missing field binding_revision",
    )?;
    for (k36, x37) in v.as_object().into_iter().flatten() {
        let at38 = &At::Key(at, k36);
        match k36.as_str() {
            "egress_mode" => {
                check_egress_mode(x37, at38)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x37)), at38, "not integer")?;
                refuse(below(x37, 1), at38, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x37, at38)?;
            }
            "policy_digest" => {
                check_digest(x37, at38)?;
            }
            "policy" => {
                check_network_policy_selection(x37, at38)?;
            }
            "dns" => {
                check_network_dns(x37, at38)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x37)), at38, "not integer")?;
                refuse(below(x37, 1), at38, "below 1")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_egress_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("native"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_env(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k39, x40) in v.as_object().into_iter().flatten() {
        let at41 = &At::Key(at, k39);
        refuse(!(x40.is_string()), at41, "not string")?;
        refuse(
            chars_above(x40, 32768),
            at41,
            "longer than 32768 characters",
        )?;
    }
    Ok(())
}

fn check_environment_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    refuse(
        missing(v, "agent_applied"),
        at,
        "missing field agent_applied",
    )?;
    refuse(missing(v, "file_applied"), at, "missing field file_applied")?;
    for (k42, x43) in v.as_object().into_iter().flatten() {
        let at44 = &At::Key(at, k42);
        match k42.as_str() {
            "epoch" => {
                refuse(!(x43.is_string()), at44, "not string")?;
                refuse(!fits(&RE_2, x43), at44, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x43)), at44, "not integer")?;
                refuse(below(x43, 0), at44, "below 0")?;
            }
            "names" => {
                refuse(!(x43.is_array()), at44, "not array")?;
                refuse(items_above(x43, 128), at44, "more than 128 items")?;
                for (i, x45) in x43.as_array().into_iter().flatten().enumerate() {
                    let at46 = &At::Index(at44, i);
                    refuse(!(x45.is_string()), at46, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x43.is_boolean()), at44, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x43.is_boolean()), at44, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x43.is_boolean()), at44, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x43.is_string()), at44, "not string")?;
                refuse(!fits(&RE_2, x43), at44, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x43.is_string()), at44, "not string")?;
                refuse(chars_above(x43, 4096), at44, "longer than 4096 characters")?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x43)), at44, "not integer")?;
                refuse(below(x43, 0), at44, "below 0")?;
                refuse(above(x43, 4294967294), at44, "above 4294967294")?;
            }
            _ => {
                return at44.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_environment_update_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("replace" | "patch"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_error_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "retryable"), at, "missing field retryable")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    for (k47, x48) in v.as_object().into_iter().flatten() {
        let at49 = &At::Key(at, k47);
        match k47.as_str() {
            "code" => {
                check_error_code(x48, at49)?;
            }
            "message" => {
                refuse(!(x48.is_string()), at49, "not string")?;
            }
            "retryable" => {
                refuse(!(x48.is_boolean()), at49, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x48.is_string()), at49, "not string")?;
                refuse(!fits(&RE_2, x48), at49, "does not match ^[0-9a-f]{32}$")?;
            }
            "sandbox_ids" => {
                refuse(!(x48.is_array()), at49, "not array")?;
                for (i, x50) in x48.as_array().into_iter().flatten().enumerate() {
                    let at51 = &At::Index(at49, i);
                    check_sandbox_id(x50, at51)?;
                }
            }
            "retry_after_ms" => {
                refuse(!(is_integer(x48)), at49, "not integer")?;
                refuse(below(x48, 0), at49, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_error_code(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "invalid_request"
                    | "unsupported_combination"
                    | "unauthenticated"
                    | "forbidden"
                    | "not_found"
                    | "lifecycle_conflict"
                    | "idempotency_conflict"
                    | "operation_superseded"
                    | "explicit_resume_required"
                    | "revision_gap"
                    | "snapshot_not_ready"
                    | "not_capturable"
                    | "gone"
                    | "sandbox_not_ready"
                    | "quota_exceeded"
                    | "rate_limited"
                    | "capacity_unavailable"
                    | "owner_unavailable"
                    | "restoring"
                    | "artifact_unavailable"
                    | "snapshot_not_restorable"
                    | "publication_failed"
                    | "create_outcome_ambiguous"
                    | "operation_outcome_ambiguous"
                    | "internal"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_exec_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k52, x53) in v.as_object().into_iter().flatten() {
        let at54 = &At::Key(at, k52);
        match k52.as_str() {
            "kind" => {
                refuse(!(x53.is_string()), at54, "not string")?;
                refuse(
                    !(matches!(x53.as_str(), Some("exec"))),
                    at54,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x53.is_array()), at54, "not array")?;
                refuse(items_below(x53, 1), at54, "fewer than 1 items")?;
                refuse(items_above(x53, 256), at54, "more than 256 items")?;
                for (i, x55) in x53.as_array().into_iter().flatten().enumerate() {
                    let at56 = &At::Index(at54, i);
                    refuse(!(x55.is_string()), at56, "not string")?;
                    refuse(chars_below(x55, 1), at56, "shorter than 1 characters")?;
                    refuse(chars_above(x55, 4096), at56, "longer than 4096 characters")?;
                }
            }
            _ => {
                return at54.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_execution_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_2, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_expiry_action(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("kill" | "pause"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_export(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k57, x58) in v.as_object().into_iter().flatten() {
        let at59 = &At::Key(at, k57);
        match k57.as_str() {
            "toolkit" => {
                check_artifact_id(x58, at59)?;
            }
            "name" => {
                refuse(!(x58.is_string()), at59, "not string")?;
                refuse(
                    !fits(&RE_3, x58),
                    at59,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_image_digest(x58, at59)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x58)), at59, "not integer")?;
                refuse(below(x58, 1), at59, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x58)), at59, "not integer")?;
                refuse(below(x58, 0), at59, "below 0")?;
                refuse(above(x58, 23), at59, "above 23")?;
            }
            _ => {
                return at59.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_export_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "as"), at, "missing field as")?;
    for (k60, x61) in v.as_object().into_iter().flatten() {
        let at62 = &At::Key(at, k60);
        match k60.as_str() {
            "toolkit" => {
                check_artifact_id(x61, at62)?;
            }
            "as" => {
                refuse(!(x61.is_string()), at62, "not string")?;
                refuse(
                    !fits(&RE_3, x61),
                    at62,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            _ => {
                return at62.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_fork_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    for (k63, x64) in v.as_object().into_iter().flatten() {
        let at65 = &At::Key(at, k63);
        match k63.as_str() {
            "count" => {
                refuse(!(is_integer(x64)), at65, "not integer")?;
                refuse(below(x64, 1), at65, "below 1")?;
            }
            "labels" => {
                check_labels(x64, at65)?;
            }
            "publish" => {
                refuse(!(x64.is_boolean()), at65, "not boolean")?;
            }
            "spread" => {
                check_fork_spread(x64, at65)?;
            }
            "memory_compression" => {
                check_memory_compression(x64, at65)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x64, at65)?;
            }
            "root" => {
                check_rootfs_realizations(x64, at65)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x64)), at65, "not integer")?;
                refuse(below(x64, 1), at65, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x64.is_boolean()), at65, "not boolean")?;
            }
            _ => {
                return at65.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_fork_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    for (k66, x67) in v.as_object().into_iter().flatten() {
        let at68 = &At::Key(at, k66);
        match k66.as_str() {
            "operation_id" => {
                check_operation_id(x67, at68)?;
            }
            "sandboxes" => {
                refuse(!(x67.is_array()), at68, "not array")?;
                for (i, x69) in x67.as_array().into_iter().flatten().enumerate() {
                    let at70 = &At::Index(at68, i);
                    check_sandbox(x69, at70)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_fork_spread(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_per_node"), at, "missing field max_per_node")?;
    refuse(
        missing(v, "when_unsatisfiable"),
        at,
        "missing field when_unsatisfiable",
    )?;
    for (k71, x72) in v.as_object().into_iter().flatten() {
        let at73 = &At::Key(at, k71);
        match k71.as_str() {
            "max_per_node" => {
                refuse(!(is_integer(x72)), at73, "not integer")?;
                refuse(below(x72, 1), at73, "below 1")?;
            }
            "when_unsatisfiable" => {
                refuse(!(x72.is_string()), at73, "not string")?;
                refuse(
                    !(matches!(x72.as_str(), Some("reject" | "relax"))),
                    at73,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at73.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_cpu(v: &Value, at: &At<'_>) -> R {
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
    for (k74, x75) in v.as_object().into_iter().flatten() {
        let at76 = &At::Key(at, k74);
        match k74.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x75)), at76, "not integer")?;
                refuse(below(x75, 0), at76, "below 0")?;
                refuse(above(x75, 1000), at76, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x75)), at76, "not integer")?;
                refuse(below(x75, 0), at76, "below 0")?;
                refuse(above(x75, 1000), at76, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x75)), at76, "not integer")?;
                refuse(below(x75, 0), at76, "below 0")?;
                refuse(above(x75, 1000), at76, "above 1000")?;
            }
            _ => {
                return at76.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_guard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kills"), at, "missing field early_kills")?;
    refuse(missing(v, "rescues"), at, "missing field rescues")?;
    refuse(missing(v, "rescued"), at, "missing field rescued")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k77, x78) in v.as_object().into_iter().flatten() {
        let at79 = &At::Key(at, k77);
        match k77.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x78)), at79, "not integer")?;
                refuse(below(x78, 0), at79, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x78)), at79, "not integer")?;
                refuse(below(x78, 0), at79, "below 0")?;
            }
            "rescued" => {
                refuse(!(x78.is_boolean()), at79, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x78.is_boolean()), at79, "not boolean")?;
            }
            _ => {
                return at79.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_memory(v: &Value, at: &At<'_>) -> R {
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
    for (k80, x81) in v.as_object().into_iter().flatten() {
        let at82 = &At::Key(at, k80);
        match k80.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
            }
            _ => {
                return at82.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_process(v: &Value, at: &At<'_>) -> R {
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
    for (k83, x84) in v.as_object().into_iter().flatten() {
        let at85 = &At::Key(at, k83);
        match k83.as_str() {
            "pid" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 1), at85, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
            }
            "state" => {
                refuse(!(x84.is_string()), at85, "not string")?;
                refuse(chars_above(x84, 1), at85, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x84.is_string()), at85, "not string")?;
                refuse(chars_above(x84, 64), at85, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, -1000), at85, "below -1000")?;
                refuse(above(x84, 1000), at85, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x84.is_string()), at85, "not string")?;
                refuse(chars_above(x84, 256), at85, "longer than 256 characters")?;
            }
            _ => {
                return at85.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_sample(v: &Value, at: &At<'_>) -> R {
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
    for (k86, x87) in v.as_object().into_iter().flatten() {
        let at88 = &At::Key(at, k86);
        match k86.as_str() {
            "seq" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "trigger" => {
                refuse(!(x87.is_string()), at88, "not string")?;
                refuse(
                    !(matches!(x87.as_str(), Some("timer" | "event"))),
                    at88,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "truncated" => {
                refuse(!(x87.is_boolean()), at88, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x87, at88)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x87, at88)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x87, at88)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x87, at88)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "top" => {
                refuse(!(x87.is_array()), at88, "not array")?;
                refuse(items_above(x87, 64), at88, "more than 64 items")?;
                for (i, x89) in x87.as_array().into_iter().flatten().enumerate() {
                    let at90 = &At::Index(at88, i);
                    check_guest_diagnostic_process(x89, at90)?;
                }
            }
            "kills" => {
                refuse(!(x87.is_array()), at88, "not array")?;
                refuse(items_above(x87, 32), at88, "more than 32 items")?;
                for (i, x91) in x87.as_array().into_iter().flatten().enumerate() {
                    let at92 = &At::Index(at88, i);
                    check_guest_oom_kill(x91, at92)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x87.is_array()), at88, "not array")?;
                refuse(items_above(x87, 32), at88, "more than 32 items")?;
                for (i, x93) in x87.as_array().into_iter().flatten().enumerate() {
                    let at94 = &At::Index(at88, i);
                    refuse(!(x93.is_string()), at94, "not string")?;
                    refuse(chars_above(x93, 256), at94, "longer than 256 characters")?;
                }
            }
            _ => {
                return at88.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_workload(v: &Value, at: &At<'_>) -> R {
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
    for (k95, x96) in v.as_object().into_iter().flatten() {
        let at97 = &At::Key(at, k95);
        match k95.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            _ => {
                return at97.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_hook_run(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k98, x99) in v.as_object().into_iter().flatten() {
        let at100 = &At::Key(at, k98);
        match k98.as_str() {
            "point" => {
                refuse(!(x99.is_string()), at100, "not string")?;
                refuse(
                    !(matches!(x99.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at100,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x99.is_string()), at100, "not string")?;
                refuse(
                    !(matches!(
                        x99.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at100,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x99.is_string()), at100, "not string")?;
                refuse(
                    !(matches!(
                        x99.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at100,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x99)), at100, "not integer")?;
                refuse(below(x99, 0), at100, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x99)), at100, "not integer")?;
                refuse(below(x99, 0), at100, "below 0")?;
            }
            _ => {
                return at100.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_oom_kill(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pid"), at, "missing field pid")?;
    refuse(missing(v, "process"), at, "missing field process")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "scope"), at, "missing field scope")?;
    for (k101, x102) in v.as_object().into_iter().flatten() {
        let at103 = &At::Key(at, k101);
        match k101.as_str() {
            "pid" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            "process" => {
                refuse(!(x102.is_string()), at103, "not string")?;
                refuse(chars_above(x102, 64), at103, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "scope" => {
                refuse(!(x102.is_string()), at103, "not string")?;
                refuse(
                    !(matches!(x102.as_str(), Some("cgroup" | "guest" | "early"))),
                    at103,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            _ => {
                return at103.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_supervised_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "running"), at, "missing field running")?;
    refuse(missing(v, "restarts"), at, "missing field restarts")?;
    refuse(
        missing(v, "liveness_kills"),
        at,
        "missing field liveness_kills",
    )?;
    for (k104, x105) in v.as_object().into_iter().flatten() {
        let at106 = &At::Key(at, k104);
        match k104.as_str() {
            "name" => {
                refuse(!(x105.is_string()), at106, "not string")?;
                refuse(chars_below(x105, 1), at106, "shorter than 1 characters")?;
                refuse(chars_above(x105, 128), at106, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x105.is_boolean()), at106, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x105, at106)?;
            }
            _ => {
                return at106.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_supervised_end(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    refuse(missing(v, "oom_killed"), at, "missing field oom_killed")?;
    refuse(missing(v, "liveness"), at, "missing field liveness")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    for (k107, x108) in v.as_object().into_iter().flatten() {
        let at109 = &At::Key(at, k107);
        match k107.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x108)), at109, "not integer")?;
                refuse(below(x108, -1), at109, "below -1")?;
                refuse(above(x108, 255), at109, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x108.is_boolean()), at109, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x108.is_boolean()), at109, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x108)), at109, "not integer")?;
                refuse(below(x108, 0), at109, "below 0")?;
            }
            _ => {
                return at109.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_http_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k110, x111) in v.as_object().into_iter().flatten() {
        let at112 = &At::Key(at, k110);
        match k110.as_str() {
            "kind" => {
                refuse(!(x111.is_string()), at112, "not string")?;
                refuse(
                    !(matches!(x111.as_str(), Some("http"))),
                    at112,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x111)), at112, "not integer")?;
                refuse(below(x111, 1), at112, "below 1")?;
                refuse(above(x111, 65535), at112, "above 65535")?;
            }
            "path" => {
                refuse(!(x111.is_string()), at112, "not string")?;
                refuse(
                    chars_above(x111, 2048),
                    at112,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_4, x111), at112, "does not match ^/")?;
            }
            _ => {
                return at112.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_image_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_1, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_ingress_ticket(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "ticket"), at, "missing field ticket")?;
    refuse(
        missing(v, "expires_at_ms"),
        at,
        "missing field expires_at_ms",
    )?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k113, x114) in v.as_object().into_iter().flatten() {
        let at115 = &At::Key(at, k113);
        match k113.as_str() {
            "ticket" => {
                refuse(!(x114.is_string()), at115, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x114)), at115, "not integer")?;
                refuse(below(x114, 0), at115, "below 0")?;
            }
            "url" => {
                refuse(!(x114.is_string()), at115, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_ingress_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k116, x117) in v.as_object().into_iter().flatten() {
        let at118 = &At::Key(at, k116);
        match k116.as_str() {
            "port" => {
                refuse(!(is_integer(x117)), at118, "not integer")?;
                refuse(below(x117, 1), at118, "below 1")?;
                refuse(above(x117, 65535), at118, "above 65535")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x117)), at118, "not integer")?;
                refuse(below(x117, 1), at118, "below 1")?;
                refuse(above(x117, 86400), at118, "above 86400")?;
            }
            _ => {
                return at118.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k119, x120) in v.as_object().into_iter().flatten() {
        let at121 = &At::Key(at, k119);
        refuse(!(x120.is_string()), at121, "not string")?;
        refuse(
            chars_above(x120, 4096),
            at121,
            "longer than 4096 characters",
        )?;
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k122, x123) in v.as_object().into_iter().flatten() {
        let at124 = &At::Key(at, k122);
        match k122.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x123) || x123.is_null()),
                    at124,
                    "not integer or null",
                )?;
                refuse(below(x123, 1), at124, "below 1")?;
                refuse(above(x123, 604800), at124, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x123, at124)?;
            }
            "auto_resume" => {
                refuse(!(x123.is_boolean()), at124, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x123, at124)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 0), at124, "below 0")?;
                refuse(above(x123, 604800), at124, "above 604800")?;
            }
            _ => {
                return at124.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k125, x126) in v.as_object().into_iter().flatten() {
        let at127 = &At::Key(at, k125);
        match k125.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 1), at127, "below 1")?;
                refuse(above(x126, 604800), at127, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x126, at127)?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x126, at127)?;
            }
            "auto_resume" => {
                refuse(!(x126.is_boolean()), at127, "not boolean")?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 0), at127, "below 0")?;
                refuse(above(x126, 604800), at127, "above 604800")?;
            }
            _ => {
                return at127.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_limits_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k128, x129) in v.as_object().into_iter().flatten() {
        let at130 = &At::Key(at, k128);
        match k128.as_str() {
            "disk" => {
                check_rate_request(x129, at130)?;
            }
            "egress" => {
                check_rate_request(x129, at130)?;
            }
            _ => {
                return at130.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k131, x132) in v.as_object().into_iter().flatten() {
        let at133 = &At::Key(at, k131);
        match k131.as_str() {
            "delivery" => {
                check_live_fs_delivery(x132, at133)?;
            }
            "capture" => {
                check_live_fs_capture(x132, at133)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 1), at133, "below 1")?;
                refuse(above(x132, 600000), at133, "above 600000")?;
            }
            _ => {
                return at133.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_live_fs_capture(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("no_capture" | "detach_on_pause" | "remount_on_resume")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_live_fs_delivery(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("nfs"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_local_only_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k134, x135) in v.as_object().into_iter().flatten() {
        let at136 = &At::Key(at, k134);
        match k134.as_str() {
            "kind" => {
                refuse(!(x135.is_string()), at136, "not string")?;
                refuse(
                    !(matches!(x135.as_str(), Some("local_only"))),
                    at136,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at136.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_manifest_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_1, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_mem_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "max_mib"), at, "missing field max_mib")?;
    for (k137, x138) in v.as_object().into_iter().flatten() {
        let at139 = &At::Key(at, k137);
        match k137.as_str() {
            "mode" => {
                check_mem_resize_mode(x138, at139)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x138)), at139, "not integer")?;
                refuse(below(x138, 1), at139, "below 1")?;
            }
            _ => {
                return at139.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mem_resize_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("grow" | "grow_and_shrink"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_memory_compression(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "none"
                    | "lz4"
                    | "zstd:1"
                    | "zstd:2"
                    | "zstd:3"
                    | "zstd:4"
                    | "zstd:5"
                    | "zstd:6"
                    | "zstd:7"
                    | "zstd:8"
                    | "zstd:9"
                    | "zstd:10"
                    | "zstd:11"
                    | "zstd:12"
                    | "zstd:13"
                    | "zstd:14"
                    | "zstd:15"
                    | "zstd:16"
                    | "zstd:17"
                    | "zstd:18"
                    | "zstd:19"
                    | "zstd:20"
                    | "zstd:21"
                    | "zstd:22"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_mount_access(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("read_only" | "exclusive" | "shared_write"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_mount_cache_lookups(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("all" | "positive"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_mount_cache_preset(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("immutable_long_ttl" | "exclusive_writeback" | "shared_conservative")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_mount_dax(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    for (k140, x141) in v.as_object().into_iter().flatten() {
        let at142 = &At::Key(at, k140);
        match k140.as_str() {
            "mode" => {
                check_mount_dax_mode(x141, at142)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x141)), at142, "not integer")?;
                refuse(below(x141, 2), at142, "below 2")?;
                refuse(above(x141, 1048576), at142, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x141.is_boolean()), at142, "not boolean")?;
            }
            _ => {
                return at142.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_dax_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("disabled" | "window"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_mount_declaration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "snapshot_policy"),
        at,
        "missing field snapshot_policy",
    )?;
    for (k143, x144) in v.as_object().into_iter().flatten() {
        let at145 = &At::Key(at, k143);
        match k143.as_str() {
            "name" => {
                refuse(!(x144.is_string()), at145, "not string")?;
                refuse(chars_above(x144, 32), at145, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x144),
                    at145,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x144.is_string()), at145, "not string")?;
                refuse(chars_below(x144, 2), at145, "shorter than 2 characters")?;
                refuse(
                    chars_above(x144, 4096),
                    at145,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_mount_source(x144, at145)?;
            }
            "snapshot_policy" => {
                check_mount_snapshot_policy(x144, at145)?;
            }
            "device_profile" => {
                check_mount_device_profile(x144, at145)?;
            }
            "cache" => {
                refuse(!(x144.is_boolean()), at145, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 1), at145, "below 1")?;
                refuse(above(x144, 3600), at145, "above 3600")?;
            }
            "cache_lookups" => {
                check_mount_cache_lookups(x144, at145)?;
            }
            _ => {
                return at145.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_device_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "dax"), at, "missing field dax")?;
    refuse(missing(v, "cache"), at, "missing field cache")?;
    refuse(
        missing(v, "request_queues"),
        at,
        "missing field request_queues",
    )?;
    refuse(missing(v, "queue_size"), at, "missing field queue_size")?;
    for (k146, x147) in v.as_object().into_iter().flatten() {
        let at148 = &At::Key(at, k146);
        match k146.as_str() {
            "dax" => {
                check_mount_dax(x147, at148)?;
            }
            "cache" => {
                check_mount_cache_preset(x147, at148)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x147)), at148, "not integer")?;
                refuse(below(x147, 1), at148, "below 1")?;
                refuse(above(x147, 64), at148, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x147)), at148, "not integer")?;
                refuse(below(x147, 1), at148, "below 1")?;
                refuse(above(x147, 32768), at148, "above 32768")?;
            }
            _ => {
                return at148.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_ephemeral_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ext4" | "xfs"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_mount_snapshot_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("excluded" | "read_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_mount_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k149, x150) in v.as_object().into_iter().flatten() {
        let at151 = &At::Key(at, k149);
        match k149.as_str() {
            "kind" => {
                check_mount_source_kind(x150, at151)?;
            }
            "path" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_below(x150, 1), at151, "shorter than 1 characters")?;
                refuse(
                    chars_above(x150, 4096),
                    at151,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_below(x150, 1), at151, "shorter than 1 characters")?;
                refuse(chars_above(x150, 107), at151, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_below(x150, 1), at151, "shorter than 1 characters")?;
                refuse(chars_above(x150, 512), at151, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_above(x150, 64), at151, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x150),
                    at151,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_below(x150, 1), at151, "shorter than 1 characters")?;
                refuse(chars_above(x150, 256), at151, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x150.is_object()), at151, "not object")?;
                for (k152, x153) in x150.as_object().into_iter().flatten() {
                    let at154 = &At::Key(at151, k152);
                    refuse(!(x153.is_string()), at154, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 1), at151, "below 1")?;
            }
            "fs" => {
                check_mount_ephemeral_fs(x150, at151)?;
            }
            "owner" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(
                    !fits(&RE_7, x150),
                    at151,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 0), at151, "below 0")?;
                refuse(above(x150, 4095), at151, "above 4095")?;
            }
            "access" => {
                check_mount_access(x150, at151)?;
            }
            "subpath" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_below(x150, 1), at151, "shorter than 1 characters")?;
                refuse(chars_above(x150, 512), at151, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(
                    !fits(&RE_8, x150),
                    at151,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at151.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mount_source_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("host_directory" | "external_socket" | "ephemeral" | "in_band" | "provider")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_binding_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("preparing" | "transferring" | "applied" | "closing" | "closed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_binding_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "run_id"), at, "missing field run_id")?;
    refuse(
        missing(v, "desired_revision"),
        at,
        "missing field desired_revision",
    )?;
    refuse(
        missing(v, "last_applied_revision"),
        at,
        "missing field last_applied_revision",
    )?;
    refuse(
        missing(v, "recorded_revision"),
        at,
        "missing field recorded_revision",
    )?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(
        missing(v, "observed_at_ms"),
        at,
        "missing field observed_at_ms",
    )?;
    for (k155, x156) in v.as_object().into_iter().flatten() {
        let at157 = &At::Key(at, k155);
        match k155.as_str() {
            "run_id" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(!fits(&RE_2, x156), at157, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(!fits(&RE_2, x156), at157, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x156, at157)?;
            }
            "active_digest" => {
                check_manifest_digest(x156, at157)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
            }
            "failure" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(
                    chars_above(x156, 4096),
                    at157,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at157.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k158, x159) in v.as_object().into_iter().flatten() {
        let at160 = &At::Key(at, k158);
        match k158.as_str() {
            "servers" => {
                refuse(!(x159.is_array()), at160, "not array")?;
                refuse(items_below(x159, 1), at160, "fewer than 1 items")?;
                refuse(items_above(x159, 3), at160, "more than 3 items")?;
                refuse(!unique(x159), at160, "items repeat")?;
                for (i, x161) in x159.as_array().into_iter().flatten().enumerate() {
                    let at162 = &At::Index(at160, i);
                    check_network_dns_server(x161, at162)?;
                }
            }
            _ => {
                return at160.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k163, x164) in v.as_object().into_iter().flatten() {
        let at165 = &At::Key(at, k163);
        match k163.as_str() {
            "address" => {
                refuse(!(x164.is_string()), at165, "not string")?;
                refuse(chars_below(x164, 2), at165, "shorter than 2 characters")?;
                refuse(chars_above(x164, 45), at165, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
                refuse(below(x164, 1), at165, "below 1")?;
                refuse(above(x164, 65535), at165, "above 65535")?;
            }
            _ => {
                return at165.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_input(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    refuse(missing(v, "inspection"), at, "missing field inspection")?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    for (k166, x167) in v.as_object().into_iter().flatten() {
        let at168 = &At::Key(at, k166);
        match k166.as_str() {
            "egress_mode" => {
                check_egress_mode(x167, at168)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x167)), at168, "not integer")?;
                refuse(below(x167, 1), at168, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x167, at168)?;
            }
            "policy" => {
                check_network_policy_selection(x167, at168)?;
            }
            "dns" => {
                check_network_dns(x167, at168)?;
            }
            _ => {
                return at168.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_inspection_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("packet" | "http_tls_sni"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_allow(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    for (k169, x170) in v.as_object().into_iter().flatten() {
        let at171 = &At::Key(at, k169);
        match k169.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x170, at171)?;
            }
            "rules" => {
                refuse(!(x170.is_array()), at171, "not array")?;
                refuse(items_below(x170, 1), at171, "fewer than 1 items")?;
                refuse(items_above(x170, 1024), at171, "more than 1024 items")?;
                for (i, x172) in x170.as_array().into_iter().flatten().enumerate() {
                    let at173 = &At::Index(at171, i);
                    check_network_policy_rule(x172, at173)?;
                }
            }
            _ => {
                return at171.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_allow_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("unrestricted" | "none" | "rules"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_audit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("none" | "metadata" | "full"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k174, x175) in v.as_object().into_iter().flatten() {
        let at176 = &At::Key(at, k174);
        match k174.as_str() {
            "allow" => {
                check_network_policy_allow(x175, at176)?;
            }
            "deny" => {
                refuse(!(x175.is_array()), at176, "not array")?;
                refuse(items_above(x175, 1024), at176, "more than 1024 items")?;
                for (i, x177) in x175.as_array().into_iter().flatten().enumerate() {
                    let at178 = &At::Index(at176, i);
                    check_network_policy_rule(x177, at178)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x175, at176)?;
            }
            _ => {
                return at176.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_9, v),
        at,
        "does not match ^[a-z][a-z0-9_-]{0,63}$",
    )?;
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k179, x180) in v.as_object().into_iter().flatten() {
        let at181 = &At::Key(at, k179);
        match k179.as_str() {
            "first" => {
                refuse(!(is_integer(x180)), at181, "not integer")?;
                refuse(below(x180, 1), at181, "below 1")?;
                refuse(above(x180, 65535), at181, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x180)), at181, "not integer")?;
                refuse(below(x180, 1), at181, "below 1")?;
                refuse(above(x180, 65535), at181, "above 65535")?;
            }
            _ => {
                return at181.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k182, x183) in v.as_object().into_iter().flatten() {
        let at184 = &At::Key(at, k182);
        match k182.as_str() {
            "policy_id" => {
                check_network_policy_id(x183, at184)?;
            }
            "version" => {
                check_network_policy_version_name(x183, at184)?;
            }
            _ => {
                return at184.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k185, x186) in v.as_object().into_iter().flatten() {
        let at187 = &At::Key(at, k185);
        match k185.as_str() {
            "domains" => {
                refuse(!(x186.is_array()), at187, "not array")?;
                refuse(items_below(x186, 1), at187, "fewer than 1 items")?;
                refuse(items_above(x186, 16384), at187, "more than 16384 items")?;
                for (i, x188) in x186.as_array().into_iter().flatten().enumerate() {
                    let at189 = &At::Index(at187, i);
                    refuse(!(x188.is_string()), at189, "not string")?;
                    refuse(chars_below(x188, 1), at189, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x188, 1024),
                        at189,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x186.is_array()), at187, "not array")?;
                refuse(items_below(x186, 1), at187, "fewer than 1 items")?;
                refuse(items_above(x186, 16384), at187, "more than 16384 items")?;
                for (i, x190) in x186.as_array().into_iter().flatten().enumerate() {
                    let at191 = &At::Index(at187, i);
                    refuse(!(x190.is_string()), at191, "not string")?;
                    refuse(chars_below(x190, 1), at191, "shorter than 1 characters")?;
                    refuse(chars_above(x190, 64), at191, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x186, at187)?;
            }
            "ports" => {
                refuse(!(x186.is_array()), at187, "not array")?;
                refuse(items_below(x186, 1), at187, "fewer than 1 items")?;
                refuse(items_above(x186, 1024), at187, "more than 1024 items")?;
                for (i, x192) in x186.as_array().into_iter().flatten().enumerate() {
                    let at193 = &At::Index(at187, i);
                    check_network_policy_port_range(x192, at193)?;
                }
            }
            _ => {
                return at187.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k194, x195) in v.as_object().into_iter().flatten() {
        let at196 = &At::Key(at, k194);
        match k194.as_str() {
            "restrictions" => {
                refuse(!(x195.is_array()), at196, "not array")?;
                refuse(items_above(x195, 16), at196, "more than 16 items")?;
                refuse(!unique(x195), at196, "items repeat")?;
                for (i, x197) in x195.as_array().into_iter().flatten().enumerate() {
                    let at198 = &At::Index(at196, i);
                    check_network_policy_reference(x197, at198)?;
                }
            }
            "grants" => {
                refuse(!(x195.is_array()), at196, "not array")?;
                refuse(items_above(x195, 16), at196, "more than 16 items")?;
                refuse(!unique(x195), at196, "items repeat")?;
                for (i, x199) in x195.as_array().into_iter().flatten().enumerate() {
                    let at200 = &At::Index(at196, i);
                    check_network_policy_reference(x199, at200)?;
                }
            }
            "inline" => {
                check_network_policy_document(x195, at196)?;
            }
            _ => {
                return at196.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_transport(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("any" | "tcp" | "udp" | "icmp" | "icmpv6"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    refuse(
        missing(v, "revoked_at_ms"),
        at,
        "missing field revoked_at_ms",
    )?;
    for (k201, x202) in v.as_object().into_iter().flatten() {
        let at203 = &At::Key(at, k201);
        match k201.as_str() {
            "policy_id" => {
                check_network_policy_id(x202, at203)?;
            }
            "version" => {
                check_network_policy_version_name(x202, at203)?;
            }
            "digest" => {
                check_digest(x202, at203)?;
            }
            "state" => {
                check_network_policy_version_state(x202, at203)?;
            }
            "document" => {
                check_network_policy_document(x202, at203)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x202)), at203, "not integer")?;
                refuse(below(x202, 0), at203, "below 0")?;
            }
            "revoked_at_ms" => {
                refuse(
                    !(is_integer(x202) || x202.is_null()),
                    at203,
                    "not integer or null",
                )?;
                refuse(below(x202, 0), at203, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_network_policy_version_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k204, x205) in v.as_object().into_iter().flatten() {
        let at206 = &At::Key(at, k204);
        match k204.as_str() {
            "versions" => {
                refuse(!(x205.is_array()), at206, "not array")?;
                for (i, x207) in x205.as_array().into_iter().flatten().enumerate() {
                    let at208 = &At::Index(at206, i);
                    check_network_policy_version(x207, at208)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x205, at206)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_network_policy_version_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_8, v),
        at,
        "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_network_policy_version_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("active" | "retired" | "revoked"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_next_cursor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string() || v.is_null()), at, "not string or null")?;
    Ok(())
}

fn check_object_compression(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "none"
                    | "lz4"
                    | "zstd:1"
                    | "zstd:2"
                    | "zstd:3"
                    | "zstd:4"
                    | "zstd:5"
                    | "zstd:6"
                    | "zstd:7"
                    | "zstd:8"
                    | "zstd:9"
                    | "zstd:10"
                    | "zstd:11"
                    | "zstd:12"
                    | "zstd:13"
                    | "zstd:14"
                    | "zstd:15"
                    | "zstd:16"
                    | "zstd:17"
                    | "zstd:18"
                    | "zstd:19"
                    | "zstd:20"
                    | "zstd:21"
                    | "zstd:22"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_object_copy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k209, x210) in v.as_object().into_iter().flatten() {
        let at211 = &At::Key(at, k209);
        match k209.as_str() {
            "name" => {
                refuse(!(x210.is_string()), at211, "not string")?;
                refuse(chars_below(x210, 1), at211, "shorter than 1 characters")?;
                refuse(chars_above(x210, 512), at211, "longer than 512 characters")?;
            }
            "copy" => {
                refuse(!(x210.is_string()), at211, "not string")?;
                refuse(chars_below(x210, 1), at211, "shorter than 1 characters")?;
                refuse(chars_above(x210, 512), at211, "longer than 512 characters")?;
            }
            _ => {
                return at211.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "resource"), at, "missing field resource")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    refuse(
        missing(v, "updated_at_ms"),
        at,
        "missing field updated_at_ms",
    )?;
    for (k212, x213) in v.as_object().into_iter().flatten() {
        let at214 = &At::Key(at, k212);
        match k212.as_str() {
            "operation_id" => {
                check_operation_id(x213, at214)?;
            }
            "kind" => {
                check_operation_kind(x213, at214)?;
            }
            "state" => {
                check_operation_state(x213, at214)?;
            }
            "revision" => {
                refuse(!(is_integer(x213)), at214, "not integer")?;
                refuse(below(x213, 1), at214, "below 1")?;
            }
            "resource" => {
                check_operation_resource(x213, at214)?;
            }
            "result" => {
                refuse(
                    !(x213.is_object() || x213.is_null()),
                    at214,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_error_body(x213, at214).is_ok())
                    + usize::from(x213.is_null());
                refuse(
                    matched != 1,
                    at214,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x213)), at214, "not integer")?;
                refuse(below(x213, 0), at214, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x213)), at214, "not integer")?;
                refuse(below(x213, 0), at214, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_operation_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_2, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_operation_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "pause"
                    | "fork"
                    | "template_prepare"
                    | "template_publish"
                    | "migrate"
                    | "toolkit_build"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_resource(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    for (k215, x216) in v.as_object().into_iter().flatten() {
        let at217 = &At::Key(at, k215);
        match k215.as_str() {
            "kind" => {
                refuse(!(x216.is_string()), at217, "not string")?;
                refuse(
                    !(matches!(x216.as_str(), Some("sandbox" | "template" | "toolkit"))),
                    at217,
                    "not a value of the enumeration",
                )?;
            }
            "id" => {
                refuse(!(x216.is_string()), at217, "not string")?;
                refuse(chars_below(x216, 1), at217, "shorter than 1 characters")?;
                refuse(chars_above(x216, 512), at217, "longer than 512 characters")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_operation_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("accepted" | "running" | "succeeded" | "failed" | "cancelled")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_origin_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_10, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_patch_sandbox_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k218, x219) in v.as_object().into_iter().flatten() {
        let at220 = &At::Key(at, k218);
        match k218.as_str() {
            "labels" => {
                check_labels(x219, at220)?;
            }
            "lifecycle" => {
                check_lifecycle_request(x219, at220)?;
            }
            _ => {
                return at220.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pause_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("memory" | "filesystem_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_pause_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k221, x222) in v.as_object().into_iter().flatten() {
        let at223 = &At::Key(at, k221);
        match k221.as_str() {
            "kind" => {
                check_pause_kind(x222, at223)?;
            }
            "retention" => {
                check_pause_retention(x222, at223)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x222)), at223, "not integer")?;
                refuse(below(x222, 1), at223, "below 1")?;
            }
            "memory_compression" => {
                check_memory_compression(x222, at223)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x222)), at223, "not integer")?;
                refuse(below(x222, 1), at223, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x222.is_boolean()), at223, "not boolean")?;
            }
            _ => {
                return at223.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pause_retention(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("node_local" | "archived"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_publish_template_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k224, x225) in v.as_object().into_iter().flatten() {
        let at226 = &At::Key(at, k224);
        match k224.as_str() {
            "name" => {
                check_template_name(x225, at226)?;
            }
            "origin" => {
                check_origin_id(x225, at226)?;
            }
            "start" => {
                check_template_start(x225, at226)?;
            }
            "object_compression" => {
                check_object_compression(x225, at226)?;
            }
            "published" => {
                refuse(!(x225.is_boolean()), at226, "not boolean")?;
            }
            "grants" => {
                refuse(!(x225.is_array()), at226, "not array")?;
                refuse(items_above(x225, 1024), at226, "more than 1024 items")?;
                refuse(!unique(x225), at226, "items repeat")?;
                for (i, x227) in x225.as_array().into_iter().flatten().enumerate() {
                    let at228 = &At::Index(at226, i);
                    check_tenant_id(x227, at228)?;
                }
            }
            "memory" => {
                refuse(!(x225.is_string()), at226, "not string")?;
                refuse(
                    !(matches!(x225.as_str(), Some("none" | "source"))),
                    at226,
                    "not a value of the enumeration",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x225, at226)?;
            }
            "tools_release" => {
                check_tools_release_name(x225, at226)?;
            }
            "drop_page_cache" => {
                refuse(!(x225.is_boolean()), at226, "not boolean")?;
            }
            _ => {
                return at226.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rate_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "bytes_per_sec" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 1), at231, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 1), at231, "below 1")?;
            }
            _ => {
                return at231.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_readiness_probe(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_exec_readiness(v, at).is_ok())
        + usize::from(check_tcp_readiness(v, at).is_ok())
        + usize::from(check_http_readiness(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_remote_memory_backend(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("device"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_below(v, 1), at, "fewer than 1 items")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x232) in v.as_array().into_iter().flatten().enumerate() {
        let at233 = &At::Index(at, i);
        check_remote_memory_backend(x232, at233)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k234, x235) in v.as_object().into_iter().flatten() {
        let at236 = &At::Key(at, k234);
        match k234.as_str() {
            "kind" => {
                refuse(!(x235.is_string()), at236, "not string")?;
                refuse(
                    !(matches!(x235.as_str(), Some("remote"))),
                    at236,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x235.is_array()), at236, "not array")?;
                refuse(items_below(x235, 1), at236, "fewer than 1 items")?;
                refuse(items_above(x235, 5), at236, "more than 5 items")?;
                for (i, x237) in x235.as_array().into_iter().flatten().enumerate() {
                    let at238 = &At::Index(at236, i);
                    check_source_class(x237, at238)?;
                }
            }
            _ => {
                return at236.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k239, x240) in v.as_object().into_iter().flatten() {
        let at241 = &At::Key(at, k239);
        match k239.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x240)), at241, "not integer")?;
                refuse(below(x240, 1), at241, "below 1")?;
                refuse(above(x240, 32), at241, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x240)), at241, "not integer")?;
                refuse(below(x240, 1), at241, "below 1")?;
            }
            _ => {
                return at241.fail("unknown field");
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
    refuse(
        missing(v, "expected_generation"),
        at,
        "missing field expected_generation",
    )?;
    for (k242, x243) in v.as_object().into_iter().flatten() {
        let at244 = &At::Key(at, k242);
        match k242.as_str() {
            "expected_epoch" => {
                refuse(!(x243.is_string()), at244, "not string")?;
                refuse(!fits(&RE_2, x243), at244, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x243)), at244, "not integer")?;
                refuse(below(x243, 0), at244, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x243)), at244, "not integer")?;
                refuse(below(x243, 0), at244, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x243)), at244, "not integer")?;
                refuse(below(x243, 100), at244, "below 100")?;
                refuse(above(x243, 1860000), at244, "above 1860000")?;
            }
            _ => {
                return at244.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_from(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_startup_restore(v, at).is_ok())
        + usize::from(check_snapshot_restore(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_restore_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "from"), at, "missing field from")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k245, x246) in v.as_object().into_iter().flatten() {
        let at247 = &At::Key(at, k245);
        match k245.as_str() {
            "kind" => {
                refuse(!(x246.is_string()), at247, "not string")?;
                refuse(
                    !(matches!(x246.as_str(), Some("restore"))),
                    at247,
                    "not a value of the enumeration",
                )?;
            }
            "from" => {
                check_restore_from(x246, at247)?;
            }
            "template" => {
                check_template_ref(x246, at247)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x246, at247)?;
            }
            "root" => {
                check_rootfs_realizations(x246, at247)?;
            }
            _ => {
                return at247.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resume_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("memory_restore" | "cold_boot"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_resume_placement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("local" | "any"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_resume_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k248, x249) in v.as_object().into_iter().flatten() {
        let at250 = &At::Key(at, k248);
        match k248.as_str() {
            "restart_application" => {
                refuse(!(x249.is_boolean()), at250, "not boolean")?;
            }
            "placement" => {
                check_resume_placement(x249, at250)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x249, at250)?;
            }
            "root" => {
                check_rootfs_realizations(x249, at250)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x249)), at250, "not integer")?;
                refuse(below(x249, 1), at250, "below 1")?;
                refuse(above(x249, 32), at250, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x249)), at250, "not integer")?;
                refuse(below(x249, 1), at250, "below 1")?;
            }
            _ => {
                return at250.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot_id"), at, "missing field snapshot_id")?;
    for (k251, x252) in v.as_object().into_iter().flatten() {
        let at253 = &At::Key(at, k251);
        match k251.as_str() {
            "snapshot_id" => {
                check_artifact_id(x252, at253)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x252, at253)?;
            }
            "root" => {
                check_rootfs_realizations(x252, at253)?;
            }
            _ => {
                return at253.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_realization(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("served" | "assembled"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_below(v, 1), at, "fewer than 1 items")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x254) in v.as_array().into_iter().flatten().enumerate() {
        let at255 = &At::Index(at, i);
        check_rootfs_realization(x254, at255)?;
    }
    Ok(())
}

fn check_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(missing(v, "vcpus_resize"), at, "missing field vcpus_resize")?;
    refuse(missing(v, "mem_resize"), at, "missing field mem_resize")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(
        missing(v, "effective_network"),
        at,
        "missing field effective_network",
    )?;
    refuse(missing(v, "pause_kind"), at, "missing field pause_kind")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(
        missing(v, "checkpoint_artifact_id"),
        at,
        "missing field checkpoint_artifact_id",
    )?;
    refuse(
        missing(v, "survives_node_failure"),
        at,
        "missing field survives_node_failure",
    )?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    refuse(
        missing(v, "updated_at_ms"),
        at,
        "missing field updated_at_ms",
    )?;
    refuse(
        missing(v, "expires_at_ms"),
        at,
        "missing field expires_at_ms",
    )?;
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x257, at258)?;
            }
            "tenant_id" => {
                check_tenant_id(x257, at258)?;
            }
            "template" => {
                check_template_ref(x257, at258)?;
            }
            "tools_image" => {
                check_digest(x257, at258)?;
            }
            "state" => {
                check_sandbox_state(x257, at258)?;
            }
            "archived" => {
                refuse(!(x257.is_boolean()), at258, "not boolean")?;
            }
            "execution_id" => {
                refuse(
                    !(x257.is_string() || x257.is_null()),
                    at258,
                    "not string or null",
                )?;
                refuse(!fits(&RE_2, x257), at258, "does not match ^[0-9a-f]{32}$")?;
            }
            "backend" => {
                check_backend(x257, at258)?;
            }
            "cpu_template" => {
                refuse(
                    !(x257.is_string() || x257.is_null()),
                    at258,
                    "not string or null",
                )?;
            }
            "vcpus" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 1), at258, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 1), at258, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 1), at258, "below 1")?;
            }
            "vcpus_resize" => {
                let matched = usize::from(check_vcpus_resize(x257, at258).is_ok())
                    + usize::from(x257.is_null());
                refuse(
                    matched != 1,
                    at258,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mem_resize" => {
                let matched = usize::from(check_mem_resize(x257, at258).is_ok())
                    + usize::from(x257.is_null());
                refuse(
                    matched != 1,
                    at258,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "class" => {
                check_sandbox_class(x257, at258)?;
            }
            "limits" => {
                check_sandbox_limits(x257, at258)?;
            }
            "labels" => {
                check_labels(x257, at258)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x257, at258)?;
            }
            "effective_network" => {
                check_effective_network(x257, at258)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x257, at258).is_ok())
                    + usize::from(x257.is_null());
                refuse(
                    matched != 1,
                    at258,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x257, at258).is_ok())
                    + usize::from(x257.is_null());
                refuse(
                    matched != 1,
                    at258,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x257, at258).is_ok())
                    + usize::from(x257.is_null());
                refuse(
                    matched != 1,
                    at258,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "survives_node_failure" => {
                refuse(!(x257.is_boolean()), at258, "not boolean")?;
            }
            "served_from" => {
                check_served_from(x257, at258)?;
            }
            "connect_ticket" => {
                refuse(!(x257.is_string()), at258, "not string")?;
            }
            "ticket_expires_at" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "application_start" => {
                check_application_start(x257, at258)?;
            }
            "data_plane" => {
                check_data_plane(x257, at258)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x257) || x257.is_null()),
                    at258,
                    "not integer or null",
                )?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_class(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("latency_sensitive" | "best_effort"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_diagnostics(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "samples"), at, "missing field samples")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x260, at261)?;
            }
            "samples" => {
                refuse(!(x260.is_array()), at261, "not array")?;
                for (i, x262) in x260.as_array().into_iter().flatten().enumerate() {
                    let at263 = &At::Index(at261, i);
                    check_sandbox_diagnostics_sample(x262, at263)?;
                }
            }
            "truncated" => {
                refuse(!(x260.is_boolean()), at261, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x260.is_array()), at261, "not array")?;
                for (i, x264) in x260.as_array().into_iter().flatten().enumerate() {
                    let at265 = &At::Index(at261, i);
                    check_sandbox_sentry_report(x264, at265)?;
                }
            }
            _ => {
                return at261.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_instance(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k266, x267) in v.as_object().into_iter().flatten() {
        let at268 = &At::Key(at, k266);
        match k266.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x267)), at268, "not integer")?;
                refuse(below(x267, 1), at268, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x267)), at268, "not integer")?;
                refuse(below(x267, 1), at268, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x267)), at268, "not integer")?;
                refuse(below(x267, 1), at268, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x267, at268)?;
            }
            "template_ref" => {
                refuse(!(x267.is_string()), at268, "not string")?;
            }
            _ => {
                return at268.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k269, x270) in v.as_object().into_iter().flatten() {
        let at271 = &At::Key(at, k269);
        match k269.as_str() {
            "enabled" => {
                refuse(!(x270.is_boolean()), at271, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x270)), at271, "not integer")?;
                refuse(below(x270, 1), at271, "below 1")?;
                refuse(above(x270, 60), at271, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x270)), at271, "not integer")?;
                refuse(below(x270, 1), at271, "below 1")?;
                refuse(above(x270, 32), at271, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x270)), at271, "not integer")?;
                refuse(below(x270, 0), at271, "below 0")?;
                refuse(above(x270, 100), at271, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x270.is_boolean()), at271, "not boolean")?;
            }
            _ => {
                return at271.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_sample(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "stored_at_ms"), at, "missing field stored_at_ms")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "sample"), at, "missing field sample")?;
    for (k272, x273) in v.as_object().into_iter().flatten() {
        let at274 = &At::Key(at, k272);
        match k272.as_str() {
            "execution_id" => {
                refuse(!(x273.is_string()), at274, "not string")?;
                refuse(!fits(&RE_2, x273), at274, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x273)), at274, "not integer")?;
                refuse(below(x273, 0), at274, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x273, at274)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x273, at274)?;
            }
            _ => {
                return at274.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_envd_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_count"), at, "missing field cpu_count")?;
    refuse(missing(v, "cpu_used_pct"), at, "missing field cpu_used_pct")?;
    refuse(missing(v, "mem_total"), at, "missing field mem_total")?;
    refuse(missing(v, "mem_used"), at, "missing field mem_used")?;
    for (k275, x276) in v.as_object().into_iter().flatten() {
        let at277 = &At::Key(at, k275);
        match k275.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x276.is_number()), at277, "not number")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            _ => {
                return at277.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k278, x279) in v.as_object().into_iter().flatten() {
        let at280 = &At::Key(at, k278);
        match k278.as_str() {
            "export_path" => {
                refuse(!(x279.is_string()), at280, "not string")?;
                refuse(chars_below(x279, 2), at280, "shorter than 2 characters")?;
                refuse(
                    chars_above(x279, 4096),
                    at280,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x279.is_array()), at280, "not array")?;
                refuse(items_above(x279, 16), at280, "more than 16 items")?;
                for (i, x281) in x279.as_array().into_iter().flatten().enumerate() {
                    let at282 = &At::Index(at280, i);
                    check_export(x281, at282)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_guest_usage(v: &Value, at: &At<'_>) -> R {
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
    refuse(missing(v, "oom_kills"), at, "missing field oom_kills")?;
    refuse(
        missing(v, "recent_oom_kills"),
        at,
        "missing field recent_oom_kills",
    )?;
    refuse(missing(v, "supervised"), at, "missing field supervised")?;
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x284.is_array()), at285, "not array")?;
                refuse(items_above(x284, 32), at285, "more than 32 items")?;
                for (i, x286) in x284.as_array().into_iter().flatten().enumerate() {
                    let at287 = &At::Index(at285, i);
                    check_guest_oom_kill(x286, at287)?;
                }
            }
            "supervised" => {
                refuse(!(x284.is_array()), at285, "not array")?;
                refuse(items_above(x284, 32), at285, "more than 32 items")?;
                for (i, x288) in x284.as_array().into_iter().flatten().enumerate() {
                    let at289 = &At::Index(at285, i);
                    check_guest_supervised_command(x288, at289)?;
                }
            }
            "hooks" => {
                refuse(!(x284.is_array()), at285, "not array")?;
                refuse(items_above(x284, 2), at285, "more than 2 items")?;
                for (i, x290) in x284.as_array().into_iter().flatten().enumerate() {
                    let at291 = &At::Index(at285, i);
                    check_guest_hook_run(x290, at291)?;
                }
            }
            _ => {
                return at285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k292, x293) in v.as_object().into_iter().flatten() {
        let at294 = &At::Key(at, k292);
        match k292.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 0), at294, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 0), at294, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 0), at294, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 0), at294, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 0), at294, "below 0")?;
            }
            _ => {
                return at294.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_11, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k295, x296) in v.as_object().into_iter().flatten() {
        let at297 = &At::Key(at, k295);
        match k295.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x296, at297).is_ok())
                    + usize::from(x296.is_null());
                refuse(
                    matched != 1,
                    at297,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x296, at297).is_ok())
                    + usize::from(x296.is_null());
                refuse(
                    matched != 1,
                    at297,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at297.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    refuse(
        missing(v, "unreached_nodes"),
        at,
        "missing field unreached_nodes",
    )?;
    refuse(
        missing(v, "anchors_unread"),
        at,
        "missing field anchors_unread",
    )?;
    for (k298, x299) in v.as_object().into_iter().flatten() {
        let at300 = &At::Key(at, k298);
        match k298.as_str() {
            "sandboxes" => {
                refuse(!(x299.is_array()), at300, "not array")?;
                for (i, x301) in x299.as_array().into_iter().flatten().enumerate() {
                    let at302 = &At::Index(at300, i);
                    check_sandbox(x301, at302)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x299, at300)?;
            }
            "unreached_nodes" => {
                refuse(!(x299.is_array()), at300, "not array")?;
                for (i, x303) in x299.as_array().into_iter().flatten().enumerate() {
                    let at304 = &At::Index(at300, i);
                    refuse(!(x303.is_string()), at304, "not string")?;
                }
            }
            "anchors_unread" => {
                refuse(!(x299.is_boolean()), at300, "not boolean")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k305, x306) in v.as_object().into_iter().flatten() {
        let at307 = &At::Key(at, k305);
        match k305.as_str() {
            "early_kill" => {
                refuse(!(x306.is_boolean()), at307, "not boolean")?;
            }
            _ => {
                return at307.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_mount_access(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("read_only" | "exclusive" | "shared_write"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_network_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "to_guest_bytes"),
        at,
        "missing field to_guest_bytes",
    )?;
    refuse(
        missing(v, "to_guest_packets"),
        at,
        "missing field to_guest_packets",
    )?;
    refuse(
        missing(v, "from_guest_bytes"),
        at,
        "missing field from_guest_bytes",
    )?;
    refuse(
        missing(v, "from_guest_packets"),
        at,
        "missing field from_guest_packets",
    )?;
    refuse(missing(v, "since_ms"), at, "missing field since_ms")?;
    for (k308, x309) in v.as_object().into_iter().flatten() {
        let at310 = &At::Key(at, k308);
        match k308.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 0), at310, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 0), at310, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 0), at310, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 0), at310, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 0), at310, "below 0")?;
            }
            _ => {
                return at310.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dump(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "launcher"), at, "missing field launcher")?;
    refuse(missing(v, "log"), at, "missing field log")?;
    refuse(missing(v, "health"), at, "missing field health")?;
    for (k311, x312) in v.as_object().into_iter().flatten() {
        let at313 = &At::Key(at, k311);
        match k311.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x312, at313)?;
            }
            "container" => {
                refuse(!(x312.is_string()), at313, "not string")?;
                refuse(
                    chars_above(x312, 1024),
                    at313,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x312.is_string()), at313, "not string")?;
                refuse(
                    chars_above(x312, 1048576),
                    at313,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x312.is_string()), at313, "not string")?;
                refuse(
                    chars_above(x312, 65536),
                    at313,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x312, at313)?;
            }
            "error" => {
                refuse(!(x312.is_string()), at313, "not string")?;
                refuse(
                    chars_above(x312, 1024),
                    at313,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at313.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k314, x315) in v.as_object().into_iter().flatten() {
        let at316 = &At::Key(at, k314);
        match k314.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x315, at316)?;
            }
            "sentries" => {
                refuse(!(x315.is_array()), at316, "not array")?;
                refuse(items_above(x315, 64), at316, "more than 64 items")?;
                for (i, x317) in x315.as_array().into_iter().flatten().enumerate() {
                    let at318 = &At::Index(at316, i);
                    check_sandbox_sentry_dump(x317, at318)?;
                }
            }
            _ => {
                return at316.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k319, x320) in v.as_object().into_iter().flatten() {
        let at321 = &At::Key(at, k319);
        match k319.as_str() {
            "containers" => {
                refuse(!(x320.is_array()), at321, "not array")?;
                refuse(items_above(x320, 64), at321, "more than 64 items")?;
                for (i, x322) in x320.as_array().into_iter().flatten().enumerate() {
                    let at323 = &At::Index(at321, i);
                    refuse(!(x322.is_string()), at323, "not string")?;
                    refuse(
                        chars_above(x322, 1024),
                        at323,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at321.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_health(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    refuse(missing(v, "table_busy"), at, "missing field table_busy")?;
    refuse(
        missing(v, "async_stuck_ms"),
        at,
        "missing field async_stuck_ms",
    )?;
    refuse(missing(v, "stuck"), at, "missing field stuck")?;
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x325.is_boolean()), at326, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "stuck" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(items_above(x325, 1024), at326, "more than 1024 items")?;
                for (i, x327) in x325.as_array().into_iter().flatten().enumerate() {
                    let at328 = &At::Index(at326, i);
                    check_sandbox_sentry_stuck(x327, at328)?;
                }
            }
            _ => {
                return at326.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_launcher(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("agent" | "oci"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_sentry_metric(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(missing(v, "value"), at, "missing field value")?;
    for (k329, x330) in v.as_object().into_iter().flatten() {
        let at331 = &At::Key(at, k329);
        match k329.as_str() {
            "name" => {
                refuse(!(x330.is_string()), at331, "not string")?;
                refuse(chars_above(x330, 128), at331, "longer than 128 characters")?;
            }
            "kind" => {
                refuse(!(x330.is_string()), at331, "not string")?;
                refuse(
                    !(matches!(x330.as_str(), Some("counter" | "gauge"))),
                    at331,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x330.is_object()), at331, "not object")?;
                for (k332, x333) in x330.as_object().into_iter().flatten() {
                    let at334 = &At::Key(at331, k332);
                    refuse(!(x333.is_string()), at334, "not string")?;
                    refuse(chars_above(x333, 256), at334, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x330)), at331, "not integer")?;
                refuse(below(x330, 0), at331, "below 0")?;
            }
            _ => {
                return at331.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_report(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "stored_at_ms"), at, "missing field stored_at_ms")?;
    refuse(missing(v, "launcher"), at, "missing field launcher")?;
    refuse(missing(v, "log"), at, "missing field log")?;
    refuse(
        missing(v, "log_dropped_bytes"),
        at,
        "missing field log_dropped_bytes",
    )?;
    refuse(missing(v, "metrics"), at, "missing field metrics")?;
    refuse(missing(v, "health"), at, "missing field health")?;
    for (k335, x336) in v.as_object().into_iter().flatten() {
        let at337 = &At::Key(at, k335);
        match k335.as_str() {
            "execution_id" => {
                refuse(!(x336.is_string()), at337, "not string")?;
                refuse(!fits(&RE_2, x336), at337, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x336)), at337, "not integer")?;
                refuse(below(x336, 0), at337, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x336, at337)?;
            }
            "container" => {
                refuse(!(x336.is_string()), at337, "not string")?;
                refuse(
                    chars_above(x336, 1024),
                    at337,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x336.is_string()), at337, "not string")?;
                refuse(
                    chars_above(x336, 65536),
                    at337,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x336)), at337, "not integer")?;
                refuse(below(x336, 0), at337, "below 0")?;
            }
            "metrics" => {
                refuse(!(x336.is_array()), at337, "not array")?;
                refuse(items_above(x336, 4096), at337, "more than 4096 items")?;
                for (i, x338) in x336.as_array().into_iter().flatten().enumerate() {
                    let at339 = &At::Index(at337, i);
                    check_sandbox_sentry_metric(x338, at339)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x336, at337)?;
            }
            "error" => {
                refuse(!(x336.is_string()), at337, "not string")?;
                refuse(
                    chars_above(x336, 1024),
                    at337,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at337.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k340, x341) in v.as_object().into_iter().flatten() {
        let at342 = &At::Key(at, k340);
        match k340.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
                refuse(below(x341, 0), at342, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
            }
            "comm" => {
                refuse(!(x341.is_string()), at342, "not string")?;
                refuse(chars_above(x341, 64), at342, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
                refuse(below(x341, 0), at342, "below 0")?;
            }
            "request" => {
                refuse(!(x341.is_string()), at342, "not string")?;
                refuse(chars_above(x341, 64), at342, "longer than 64 characters")?;
            }
            _ => {
                return at342.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "creating"
                    | "restoring"
                    | "running"
                    | "snapshotting"
                    | "forking"
                    | "pausing"
                    | "paused"
                    | "archiving"
                    | "resuming"
                    | "rolling_back"
                    | "killing"
                    | "quarantined"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(
        missing(v, "sampled_at_ms"),
        at,
        "missing field sampled_at_ms",
    )?;
    refuse(missing(v, "host"), at, "missing field host")?;
    for (k343, x344) in v.as_object().into_iter().flatten() {
        let at345 = &At::Key(at, k343);
        match k343.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x344, at345)?;
            }
            "execution_id" => {
                check_execution_id(x344, at345)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x344)), at345, "not integer")?;
                refuse(below(x344, 0), at345, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x344, at345)?;
            }
            "network" => {
                check_sandbox_network_usage(x344, at345)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x344, at345)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x344, at345)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x344)), at345, "not integer")?;
                refuse(below(x344, 0), at345, "below 0")?;
            }
            _ => {
                return at345.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_served_from(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("warm" | "snapshot" | "template"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    refuse(
        missing(v, "updated_at_ms"),
        at,
        "missing field updated_at_ms",
    )?;
    for (k346, x347) in v.as_object().into_iter().flatten() {
        let at348 = &At::Key(at, k346);
        match k346.as_str() {
            "artifact_id" => {
                check_artifact_id(x347, at348)?;
            }
            "tenant_id" => {
                check_tenant_id(x347, at348)?;
            }
            "state" => {
                check_artifact_state(x347, at348)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x347, at348).is_ok())
                    + usize::from(x347.is_null());
                refuse(
                    matched != 1,
                    at348,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x347) || x347.is_null()),
                    at348,
                    "not integer or null",
                )?;
                refuse(below(x347, 1), at348, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x347) || x347.is_null()),
                    at348,
                    "not integer or null",
                )?;
                refuse(below(x347, 1), at348, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x347) || x347.is_null()),
                    at348,
                    "not integer or null",
                )?;
                refuse(below(x347, 1), at348, "below 1")?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x347)), at348, "not integer")?;
                refuse(below(x347, 0), at348, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x347)), at348, "not integer")?;
                refuse(below(x347, 0), at348, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_snapshot_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshots"), at, "missing field snapshots")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k349, x350) in v.as_object().into_iter().flatten() {
        let at351 = &At::Key(at, k349);
        match k349.as_str() {
            "snapshots" => {
                refuse(!(x350.is_array()), at351, "not array")?;
                for (i, x352) in x350.as_array().into_iter().flatten().enumerate() {
                    let at353 = &At::Index(at351, i);
                    check_snapshot(x352, at353)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x350, at351)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_snapshot_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k354, x355) in v.as_object().into_iter().flatten() {
        let at356 = &At::Key(at, k354);
        match k354.as_str() {
            "publish" => {
                refuse(!(x355.is_boolean()), at356, "not boolean")?;
            }
            "memory_compression" => {
                check_memory_compression(x355, at356)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 1), at356, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x355.is_boolean()), at356, "not boolean")?;
            }
            _ => {
                return at356.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_snapshot_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    for (k357, x358) in v.as_object().into_iter().flatten() {
        let at359 = &At::Key(at, k357);
        match k357.as_str() {
            "kind" => {
                refuse(!(x358.is_string()), at359, "not string")?;
                refuse(
                    !(matches!(x358.as_str(), Some("snapshot"))),
                    at359,
                    "not a value of the enumeration",
                )?;
            }
            "snapshot" => {
                check_artifact_id(x358, at359)?;
            }
            _ => {
                return at359.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_source_class(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("local_complete" | "local_sparse" | "peer" | "oci_registry" | "object_store")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_source_policy(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_local_only_source_policy(v, at).is_ok())
        + usize::from(check_remote_source_policy(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_startup_checkpoint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "built_at_ms"), at, "missing field built_at_ms")?;
    for (k360, x361) in v.as_object().into_iter().flatten() {
        let at362 = &At::Key(at, k360);
        match k360.as_str() {
            "artifact_id" => {
                check_artifact_id(x361, at362)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x361)), at362, "not integer")?;
                refuse(below(x361, 1), at362, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x361)), at362, "not integer")?;
                refuse(below(x361, 1), at362, "below 1")?;
            }
            "built_at_ms" => {
                refuse(!(is_integer(x361)), at362, "not integer")?;
                refuse(below(x361, 0), at362, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_startup_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k363, x364) in v.as_object().into_iter().flatten() {
        let at365 = &At::Key(at, k363);
        match k363.as_str() {
            "kind" => {
                refuse(!(x364.is_string()), at365, "not string")?;
                refuse(
                    !(matches!(x364.as_str(), Some("startup"))),
                    at365,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at365.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k366, x367) in v.as_object().into_iter().flatten() {
        let at368 = &At::Key(at, k366);
        match k366.as_str() {
            "kind" => {
                refuse(!(x367.is_string()), at368, "not string")?;
                refuse(
                    !(matches!(x367.as_str(), Some("tcp"))),
                    at368,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x367)), at368, "not integer")?;
                refuse(below(x367, 1), at368, "below 1")?;
                refuse(above(x367, 65535), at368, "above 65535")?;
            }
            _ => {
                return at368.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "latest"), at, "missing field latest")?;
    for (k369, x370) in v.as_object().into_iter().flatten() {
        let at371 = &At::Key(at, k369);
        match k369.as_str() {
            "owner" => {
                check_tenant_id(x370, at371)?;
            }
            "name" => {
                check_template_name(x370, at371)?;
            }
            "latest" => {
                check_template_version(x370, at371)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_distribution(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    refuse(
        missing(v, "flat_disk_nodes"),
        at,
        "missing field flat_disk_nodes",
    )?;
    refuse(
        missing(v, "flat_memory_nodes"),
        at,
        "missing field flat_memory_nodes",
    )?;
    for (k372, x373) in v.as_object().into_iter().flatten() {
        let at374 = &At::Key(at, k372);
        match k372.as_str() {
            "level" => {
                let matched = usize::from(check_distribution_level(x373, at374).is_ok())
                    + usize::from(x373.is_null());
                refuse(
                    matched != 1,
                    at374,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x373.is_boolean()), at374, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x373.is_boolean()), at374, "not boolean")?;
            }
            "holders" => {
                refuse(!(x373.is_array()), at374, "not array")?;
                for (i, x375) in x373.as_array().into_iter().flatten().enumerate() {
                    let at376 = &At::Index(at374, i);
                    check_distribution_holders(x375, at376)?;
                }
            }
            "flat_disk_nodes" => {
                refuse(!(x373.is_array()), at374, "not array")?;
                for (i, x377) in x373.as_array().into_iter().flatten().enumerate() {
                    let at378 = &At::Index(at374, i);
                    refuse(!(x377.is_string()), at378, "not string")?;
                }
            }
            "flat_memory_nodes" => {
                refuse(!(x373.is_array()), at374, "not array")?;
                for (i, x379) in x373.as_array().into_iter().flatten().enumerate() {
                    let at380 = &At::Index(at374, i);
                    refuse(!(x379.is_string()), at380, "not string")?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "level" => {
                check_distribution_level(x382, at383)?;
            }
            "flat_disk" => {
                refuse(!(x382.is_boolean()), at383, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x382.is_boolean()), at383, "not boolean")?;
            }
            _ => {
                return at383.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_expiry_hook_abort(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("kill" | "filesystem_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_hook(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "action"), at, "missing field action")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "on_failure"), at, "missing field on_failure")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k384, x385) in v.as_object().into_iter().flatten() {
        let at386 = &At::Key(at, k384);
        match k384.as_str() {
            "action" => {
                check_template_hook_action(x385, at386)?;
            }
            "mode" => {
                check_template_hook_mode(x385, at386)?;
            }
            "on_failure" => {
                check_template_hook_failure(x385, at386)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x385)), at386, "not integer")?;
                refuse(below(x385, 100), at386, "below 100")?;
                refuse(above(x385, 600000), at386, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x385, at386)?;
            }
            _ => {
                return at386.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_hook_action(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_exec_readiness(v, at).is_ok())
        + usize::from(check_http_readiness(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_template_hook_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ignore" | "abort"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_hook_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("sync" | "async"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_hooks(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k387, x388) in v.as_object().into_iter().flatten() {
        let at389 = &At::Key(at, k387);
        match k387.as_str() {
            "before_checkpoint" => {
                check_template_hook(x388, at389)?;
            }
            "after_restore" => {
                check_template_hook(x388, at389)?;
            }
            _ => {
                return at389.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k390, x391) in v.as_object().into_iter().flatten() {
        let at392 = &At::Key(at, k390);
        match k390.as_str() {
            "templates" => {
                refuse(!(x391.is_array()), at392, "not array")?;
                for (i, x393) in x391.as_array().into_iter().flatten().enumerate() {
                    let at394 = &At::Index(at392, i);
                    check_template(x393, at394)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x391, at392)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_liveness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    refuse(
        missing(v, "failure_threshold"),
        at,
        "missing field failure_threshold",
    )?;
    for (k395, x396) in v.as_object().into_iter().flatten() {
        let at397 = &At::Key(at, k395);
        match k395.as_str() {
            "probe" => {
                check_template_liveness_probe(x396, at397)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x396)), at397, "not integer")?;
                refuse(below(x396, 1000), at397, "below 1000")?;
                refuse(above(x396, 600000), at397, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x396)), at397, "not integer")?;
                refuse(below(x396, 100), at397, "below 100")?;
                refuse(above(x396, 60000), at397, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x396)), at397, "not integer")?;
                refuse(below(x396, 1), at397, "below 1")?;
                refuse(above(x396, 100), at397, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x396)), at397, "not integer")?;
                refuse(below(x396, 0), at397, "below 0")?;
                refuse(above(x396, 3600000), at397, "above 3600000")?;
            }
            _ => {
                return at397.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_liveness_probe(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_tcp_readiness(v, at).is_ok())
        + usize::from(check_http_readiness(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_template_mount_slot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "provider"), at, "missing field provider")?;
    refuse(missing(v, "access"), at, "missing field access")?;
    for (k398, x399) in v.as_object().into_iter().flatten() {
        let at400 = &At::Key(at, k398);
        match k398.as_str() {
            "name" => {
                refuse(!(x399.is_string()), at400, "not string")?;
                refuse(chars_above(x399, 32), at400, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x399),
                    at400,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x399.is_string()), at400, "not string")?;
                refuse(chars_below(x399, 2), at400, "shorter than 2 characters")?;
                refuse(
                    chars_above(x399, 4096),
                    at400,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x399.is_string()), at400, "not string")?;
                refuse(chars_above(x399, 64), at400, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x399),
                    at400,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x399.is_string()), at400, "not string")?;
                refuse(chars_below(x399, 1), at400, "shorter than 1 characters")?;
                refuse(chars_above(x399, 256), at400, "longer than 256 characters")?;
            }
            "access" => {
                check_sandbox_mount_access(x399, at400)?;
            }
            "required" => {
                refuse(!(x399.is_boolean()), at400, "not boolean")?;
            }
            _ => {
                return at400.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_12, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
    )?;
    Ok(())
}

fn check_template_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "timeout_secs"), at, "missing field timeout_secs")?;
    for (k401, x402) in v.as_object().into_iter().flatten() {
        let at403 = &At::Key(at, k401);
        match k401.as_str() {
            "probe" => {
                check_readiness_probe(x402, at403)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x402)), at403, "not integer")?;
                refuse(below(x402, 100), at403, "below 100")?;
                refuse(above(x402, 60000), at403, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x402)), at403, "not integer")?;
                refuse(below(x402, 1), at403, "below 1")?;
                refuse(above(x402, 1800), at403, "above 1800")?;
            }
            _ => {
                return at403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 256), at, "longer than 256 characters")?;
    Ok(())
}

fn check_template_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k404, x405) in v.as_object().into_iter().flatten() {
        let at406 = &At::Key(at, k404);
        match k404.as_str() {
            "backend" => {
                check_backend(x405, at406)?;
            }
            "manifest_digest" => {
                check_digest(x405, at406)?;
            }
            "manifest" => {
                refuse(!(x405.is_object()), at406, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x405.is_array()), at406, "not array")?;
                refuse(items_above(x405, 64), at406, "more than 64 items")?;
                for (i, x407) in x405.as_array().into_iter().flatten().enumerate() {
                    let at408 = &At::Index(at406, i);
                    refuse(!(x407.is_object()), at408, "not object")?;
                }
            }
            "origin" => {
                check_origin_id(x405, at406)?;
            }
            "root" => {
                check_object_copy(x405, at406)?;
            }
            "copies" => {
                refuse(!(x405.is_array()), at406, "not array")?;
                refuse(items_above(x405, 4096), at406, "more than 4096 items")?;
                for (i, x409) in x405.as_array().into_iter().flatten().enumerate() {
                    let at410 = &At::Index(at406, i);
                    check_object_copy(x409, at410)?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x405)), at406, "not integer")?;
                refuse(below(x405, 0), at406, "below 0")?;
            }
            "start" => {
                check_template_start(x405, at406)?;
            }
            "mount_slots" => {
                refuse(!(x405.is_array()), at406, "not array")?;
                refuse(items_above(x405, 16), at406, "more than 16 items")?;
                for (i, x411) in x405.as_array().into_iter().flatten().enumerate() {
                    let at412 = &At::Index(at406, i);
                    check_template_mount_slot(x411, at412)?;
                }
            }
            "published" => {
                refuse(!(x405.is_boolean()), at406, "not boolean")?;
            }
            "grants" => {
                refuse(!(x405.is_array()), at406, "not array")?;
                refuse(items_above(x405, 1024), at406, "more than 1024 items")?;
                refuse(!unique(x405), at406, "items repeat")?;
                for (i, x413) in x405.as_array().into_iter().flatten().enumerate() {
                    let at414 = &At::Index(at406, i);
                    check_tenant_id(x413, at414)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x405, at406)?;
            }
            _ => {
                return at406.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_restart(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("never" | "on_failure" | "always"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k415, x416) in v.as_object().into_iter().flatten() {
        let at417 = &At::Key(at, k415);
        match k415.as_str() {
            "cpu_mitigations" => {
                refuse(!(x416.is_boolean()), at417, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x416.is_boolean()), at417, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x416.is_boolean()), at417, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x416.is_boolean()), at417, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x416.is_boolean()), at417, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x416.is_boolean()), at417, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x416.is_boolean()), at417, "not boolean")?;
            }
            _ => {
                return at417.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_start_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 4096), at, "longer than 4096 characters")?;
    Ok(())
}

fn check_template_start_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 256), at, "longer than 256 characters")?;
    Ok(())
}

fn check_template_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    refuse(missing(v, "readiness"), at, "missing field readiness")?;
    for (k418, x419) in v.as_object().into_iter().flatten() {
        let at420 = &At::Key(at, k418);
        match k418.as_str() {
            "stop" => {
                check_application_stop(x419, at420)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x419)), at420, "not integer")?;
                refuse(below(x419, 0), at420, "below 0")?;
                refuse(above(x419, 4294967294), at420, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x419.is_array()), at420, "not array")?;
                refuse(items_below(x419, 1), at420, "fewer than 1 items")?;
                refuse(items_above(x419, 256), at420, "more than 256 items")?;
                for (i, x421) in x419.as_array().into_iter().flatten().enumerate() {
                    let at422 = &At::Index(at420, i);
                    refuse(!(x421.is_string()), at422, "not string")?;
                    refuse(chars_below(x421, 1), at422, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x421, 4096),
                        at422,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x419.is_object()), at420, "not object")?;
                refuse(fields_above(x419, 128), at420, "more than 128 fields")?;
                for (k423, x424) in x419.as_object().into_iter().flatten() {
                    let at425 = &At::Key(at420, k423);
                    refuse(!(x424.is_string()), at425, "not string")?;
                    refuse(
                        chars_above(x424, 32768),
                        at425,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x419, at420).is_ok())
                    + usize::from(x419.is_null());
                refuse(
                    matched != 1,
                    at420,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x419, at420).is_ok())
                    + usize::from(x419.is_null());
                refuse(
                    matched != 1,
                    at420,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x419, at420)?;
            }
            "liveness" => {
                check_template_liveness(x419, at420)?;
            }
            "restart" => {
                check_template_restart(x419, at420)?;
            }
            "envd" => {
                refuse(!(x419.is_boolean()), at420, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x419.is_boolean()), at420, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x419, at420)?;
            }
            "disk_atime" => {
                check_disk_atime(x419, at420)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x419)), at420, "not integer")?;
                refuse(below(x419, 1), at420, "below 1")?;
                refuse(above(x419, 1048576), at420, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x419, at420)?;
            }
            _ => {
                return at420.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k426, x427) in v.as_object().into_iter().flatten() {
        let at428 = &At::Key(at, k426);
        match k426.as_str() {
            "version" => {
                refuse(!(is_integer(x427)), at428, "not integer")?;
                refuse(below(x427, 1), at428, "below 1")?;
                refuse(above(x427, 4294967295), at428, "above 4294967295")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x427)), at428, "not integer")?;
                refuse(below(x427, 1), at428, "below 1")?;
                refuse(above(x427, 32), at428, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x427)), at428, "not integer")?;
                refuse(below(x427, 1), at428, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x427, at428)?;
            }
            "memory_compression" => {
                check_memory_compression(x427, at428)?;
            }
            "hydrate" => {
                refuse(!(x427.is_boolean()), at428, "not boolean")?;
            }
            _ => {
                return at428.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "start"), at, "missing field start")?;
    refuse(missing(v, "mount_slots"), at, "missing field mount_slots")?;
    refuse(
        missing(v, "tools_release"),
        at,
        "missing field tools_release",
    )?;
    refuse(missing(v, "published"), at, "missing field published")?;
    refuse(missing(v, "startups"), at, "missing field startups")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    for (k429, x430) in v.as_object().into_iter().flatten() {
        let at431 = &At::Key(at, k429);
        match k429.as_str() {
            "owner" => {
                check_tenant_id(x430, at431)?;
            }
            "name" => {
                check_template_name(x430, at431)?;
            }
            "version" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 1), at431, "below 1")?;
                refuse(above(x430, 4294967295), at431, "above 4294967295")?;
            }
            "backend" => {
                check_backend(x430, at431)?;
            }
            "manifest_digest" => {
                check_digest(x430, at431)?;
            }
            "origin" => {
                check_origin_id(x430, at431)?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x430, at431).is_ok())
                    + usize::from(x430.is_null());
                refuse(
                    matched != 1,
                    at431,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mount_slots" => {
                refuse(!(x430.is_array()), at431, "not array")?;
                refuse(items_above(x430, 16), at431, "more than 16 items")?;
                for (i, x432) in x430.as_array().into_iter().flatten().enumerate() {
                    let at433 = &At::Index(at431, i);
                    check_template_mount_slot(x432, at433)?;
                }
            }
            "tools_release" => {
                let matched = usize::from(check_tools_release_name(x430, at431).is_ok())
                    + usize::from(x430.is_null());
                refuse(
                    matched != 1,
                    at431,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "published" => {
                refuse(!(x430.is_boolean()), at431, "not boolean")?;
            }
            "startups" => {
                refuse(!(x430.is_array()), at431, "not array")?;
                refuse(items_above(x430, 8), at431, "more than 8 items")?;
                for (i, x434) in x430.as_array().into_iter().flatten().enumerate() {
                    let at435 = &At::Index(at431, i);
                    check_startup_checkpoint(x434, at435)?;
                }
            }
            "created_at_ms" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 0), at431, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_version_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k436, x437) in v.as_object().into_iter().flatten() {
        let at438 = &At::Key(at, k436);
        match k436.as_str() {
            "versions" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                for (i, x439) in x437.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at438, i);
                    check_template_version(x439, at440)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x437, at438)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_tenant_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 8), at, "shorter than 8 characters")?;
    refuse(chars_above(v, 8), at, "longer than 8 characters")?;
    refuse(!fits(&RE_13, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_token_rate(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "burst_secs"), at, "missing field burst_secs")?;
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x442) || x442.is_null()),
                    at443,
                    "not integer or null",
                )?;
                refuse(below(x442, 1), at443, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x442) || x442.is_null()),
                    at443,
                    "not integer or null",
                )?;
                refuse(below(x442, 1), at443, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 1), at443, "below 1")?;
                refuse(above(x442, 3600), at443, "above 3600")?;
            }
            _ => {
                return at443.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit_id"), at, "missing field toolkit_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "toolkit_id" => {
                check_artifact_id(x445, at446)?;
            }
            "state" => {
                check_toolkit_state(x445, at446)?;
            }
            "digest" => {
                check_image_digest(x445, at446)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x445)), at446, "not integer")?;
                refuse(below(x445, 1), at446, "below 1")?;
            }
            "pushed" => {
                refuse(!(x445.is_boolean()), at446, "not boolean")?;
            }
            "description" => {
                refuse(!(x445.is_string()), at446, "not string")?;
                refuse(
                    chars_above(x445, 1024),
                    at446,
                    "longer than 1024 characters",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x445)), at446, "not integer")?;
                refuse(below(x445, 0), at446, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "toolkit" => {
                check_toolkit(x448, at449)?;
            }
            "operation" => {
                check_operation(x448, at449)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "pushed" => {
                refuse(!(x451.is_boolean()), at452, "not boolean")?;
            }
            _ => {
                return at452.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("directory" | "file" | "tar" | "tar.gz" | "zip")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_toolkit_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "toolkits" => {
                refuse(!(x454.is_array()), at455, "not array")?;
                for (i, x456) in x454.as_array().into_iter().flatten().enumerate() {
                    let at457 = &At::Index(at455, i);
                    check_toolkit(x456, at457)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x454, at455)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_mount_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ro" | "rw"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_toolkit_mount_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k458, x459) in v.as_object().into_iter().flatten() {
        let at460 = &At::Key(at, k458);
        match k458.as_str() {
            "toolkit" => {
                check_artifact_id(x459, at460)?;
            }
            "path" => {
                refuse(!(x459.is_string()), at460, "not string")?;
                refuse(chars_below(x459, 2), at460, "shorter than 2 characters")?;
                refuse(
                    chars_above(x459, 4096),
                    at460,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_mount_mode(x459, at460)?;
            }
            _ => {
                return at460.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "uid" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 0), at463, "below 0")?;
                refuse(above(x462, 4294967294), at463, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 0), at463, "below 0")?;
                refuse(above(x462, 4294967294), at463, "above 4294967294")?;
            }
            _ => {
                return at463.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    for (k464, x465) in v.as_object().into_iter().flatten() {
        let at466 = &At::Key(at, k464);
        match k464.as_str() {
            "source" => {
                check_toolkit_source(x465, at466)?;
            }
            "format" => {
                check_toolkit_format(x465, at466)?;
            }
            "extract" => {
                refuse(!(x465.is_boolean()), at466, "not boolean")?;
            }
            "owner" => {
                check_toolkit_owner(x465, at466)?;
            }
            "pushed" => {
                refuse(!(x465.is_boolean()), at466, "not boolean")?;
            }
            "description" => {
                refuse(!(x465.is_string()), at466, "not string")?;
                refuse(
                    chars_above(x465, 1024),
                    at466,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at466.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k467, x468) in v.as_object().into_iter().flatten() {
        let at469 = &At::Key(at, k467);
        match k467.as_str() {
            "url" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 8), at469, "shorter than 8 characters")?;
                refuse(
                    chars_above(x468, 4096),
                    at469,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 8), at469, "shorter than 8 characters")?;
                refuse(
                    chars_above(x468, 1024),
                    at469,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 1), at469, "shorter than 1 characters")?;
                refuse(chars_above(x468, 64), at469, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 1), at469, "shorter than 1 characters")?;
                refuse(chars_above(x468, 256), at469, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 1), at469, "shorter than 1 characters")?;
                refuse(
                    chars_above(x468, 1024),
                    at469,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 1), at469, "shorter than 1 characters")?;
                refuse(
                    chars_above(x468, 4096),
                    at469,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at469.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("building" | "ready" | "failed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_tools_release_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_14, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_update_environment_request(v: &Value, at: &At<'_>) -> R {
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
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    refuse(missing(v, "remove"), at, "missing field remove")?;
    for (k470, x471) in v.as_object().into_iter().flatten() {
        let at472 = &At::Key(at, k470);
        match k470.as_str() {
            "expected_epoch" => {
                refuse(!(x471.is_string()), at472, "not string")?;
                refuse(!fits(&RE_2, x471), at472, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x471)), at472, "not integer")?;
                refuse(below(x471, 0), at472, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x471, at472)?;
            }
            "env" => {
                check_env(x471, at472)?;
            }
            "remove" => {
                refuse(!(x471.is_array()), at472, "not array")?;
                refuse(items_above(x471, 128), at472, "more than 128 items")?;
                refuse(!unique(x471), at472, "items repeat")?;
                for (i, x473) in x471.as_array().into_iter().flatten().enumerate() {
                    let at474 = &At::Index(at472, i);
                    refuse(!(x473.is_string()), at474, "not string")?;
                    refuse(chars_above(x473, 256), at474, "longer than 256 characters")?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x471)), at472, "not integer")?;
                refuse(below(x471, 0), at472, "below 0")?;
                refuse(above(x471, 4294967294), at472, "above 4294967294")?;
            }
            _ => {
                return at472.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_update_network_policy_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    for (k475, x476) in v.as_object().into_iter().flatten() {
        let at477 = &At::Key(at, k475);
        match k475.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x476)), at477, "not integer")?;
                refuse(below(x476, 1), at477, "below 1")?;
            }
            "policy" => {
                check_network_policy_selection(x476, at477)?;
            }
            _ => {
                return at477.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 1), at480, "below 1")?;
                refuse(above(x479, 32), at480, "above 32")?;
            }
            _ => {
                return at480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "at"), at, "missing field at")?;
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "reason" => {
                refuse(!(x482.is_string()), at483, "not string")?;
                refuse(
                    !(matches!(
                        x482.as_str(),
                        Some(
                            "snapshot_not_ready"
                                | "snapshot_not_restorable"
                                | "quota_exhausted"
                                | "capacity_unavailable"
                                | "template_unavailable"
                                | "not_ready"
                                | "create_failed"
                        )
                    )),
                    at483,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x482.is_string()), at483, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x482)), at483, "not integer")?;
            }
            _ => {
                return at483.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "profile_id"), at, "missing field profile_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    refuse(missing(v, "frozen_count"), at, "missing field frozen_count")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    refuse(missing(v, "creating"), at, "missing field creating")?;
    refuse(missing(v, "frozen_ready"), at, "missing field frozen_ready")?;
    refuse(
        missing(v, "frozen_creating"),
        at,
        "missing field frozen_creating",
    )?;
    refuse(missing(v, "last_failure"), at, "missing field last_failure")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    refuse(
        missing(v, "updated_at_ms"),
        at,
        "missing field updated_at_ms",
    )?;
    for (k484, x485) in v.as_object().into_iter().flatten() {
        let at486 = &At::Key(at, k484);
        match k484.as_str() {
            "profile_id" => {
                check_warm_profile_id(x485, at486)?;
            }
            "source" => {
                check_warm_source(x485, at486)?;
            }
            "count" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 1), at486, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_network_input(x485, at486).is_ok())
                    + usize::from(x485.is_null());
                refuse(
                    matched != 1,
                    at486,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            "creating" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            "frozen_ready" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            "frozen_creating" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x485, at486).is_ok())
                    + usize::from(x485.is_null());
                refuse(
                    matched != 1,
                    at486,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_warm_profile_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_15, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,62}$",
    )?;
    Ok(())
}

fn check_warm_profile_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "profiles"), at, "missing field profiles")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k487, x488) in v.as_object().into_iter().flatten() {
        let at489 = &At::Key(at, k487);
        match k487.as_str() {
            "profiles" => {
                refuse(!(x488.is_array()), at489, "not array")?;
                for (i, x490) in x488.as_array().into_iter().flatten().enumerate() {
                    let at491 = &At::Index(at489, i);
                    check_warm_profile(x490, at491)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x488, at489)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_warm_profile_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    for (k492, x493) in v.as_object().into_iter().flatten() {
        let at494 = &At::Key(at, k492);
        match k492.as_str() {
            "source" => {
                check_warm_source(x493, at494)?;
            }
            "count" => {
                refuse(!(is_integer(x493)), at494, "not integer")?;
                refuse(below(x493, 1), at494, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x493)), at494, "not integer")?;
                refuse(below(x493, 0), at494, "below 0")?;
            }
            "network" => {
                check_network_input(x493, at494)?;
            }
            _ => {
                return at494.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k495, x496) in v.as_object().into_iter().flatten() {
        let at497 = &At::Key(at, k495);
        match k495.as_str() {
            "kind" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(
                    !(matches!(x496.as_str(), Some("restore"))),
                    at497,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(chars_below(x496, 1), at497, "shorter than 1 characters")?;
                refuse(chars_above(x496, 256), at497, "longer than 256 characters")?;
            }
            _ => {
                return at497.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_source(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_boot_start(v, at).is_ok())
        + usize::from(check_warm_restore_start(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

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
        "ForkFailure" => check_fork_failure,
        "ForkProgress" => check_fork_progress,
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
        "NodeClass" => check_node_class,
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
        "RestoreFormat" => check_restore_format,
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
        "TemplateCoverage" => check_template_coverage,
        "TemplateDiskSectors" => check_template_disk_sectors,
        "TemplateDistribution" => check_template_distribution,
        "TemplateDistributionRequest" => check_template_distribution_request,
        "TemplateExpiryHookAbort" => check_template_expiry_hook_abort,
        "TemplateFirmware" => check_template_firmware,
        "TemplateFirmwareBoot" => check_template_firmware_boot,
        "TemplateHook" => check_template_hook,
        "TemplateHookAction" => check_template_hook_action,
        "TemplateHookFailure" => check_template_hook_failure,
        "TemplateHookMode" => check_template_hook_mode,
        "TemplateHooks" => check_template_hooks,
        "TemplateKernelBoot" => check_template_kernel_boot,
        "TemplateList" => check_template_list,
        "TemplateLiveness" => check_template_liveness,
        "TemplateLivenessProbe" => check_template_liveness_probe,
        "TemplateMountSlot" => check_template_mount_slot,
        "TemplateName" => check_template_name,
        "TemplatePlatform" => check_template_platform,
        "TemplateReadiness" => check_template_readiness,
        "TemplateRef" => check_template_ref,
        "TemplateRegistration" => check_template_registration,
        "TemplateRestart" => check_template_restart,
        "TemplateRuntime" => check_template_runtime,
        "TemplateSentryOptions" => check_template_sentry_options,
        "TemplateStart" => check_template_start,
        "TemplateStartupRequest" => check_template_startup_request,
        "TemplateVersion" => check_template_version,
        "TemplateVersionList" => check_template_version_list,
        "TemplateVmShape" => check_template_vm_shape,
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
        "Virtualization" => check_virtualization,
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
    "ForkFailure",
    "ForkProgress",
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
    "NodeClass",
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
    "RestoreFormat",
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
    "TemplateCoverage",
    "TemplateDiskSectors",
    "TemplateDistribution",
    "TemplateDistributionRequest",
    "TemplateExpiryHookAbort",
    "TemplateFirmware",
    "TemplateFirmwareBoot",
    "TemplateHook",
    "TemplateHookAction",
    "TemplateHookFailure",
    "TemplateHookMode",
    "TemplateHooks",
    "TemplateKernelBoot",
    "TemplateList",
    "TemplateLiveness",
    "TemplateLivenessProbe",
    "TemplateMountSlot",
    "TemplateName",
    "TemplatePlatform",
    "TemplateReadiness",
    "TemplateRef",
    "TemplateRegistration",
    "TemplateRestart",
    "TemplateRuntime",
    "TemplateSentryOptions",
    "TemplateStart",
    "TemplateStartupRequest",
    "TemplateVersion",
    "TemplateVersionList",
    "TemplateVmShape",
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
    "Virtualization",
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
    ("Virtualization", &["hardware", "pvm"]),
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
        &RE_12, &RE_13, &RE_14, &RE_15, &RE_16,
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

impl Validated for models::ForkFailure {
    const NAME: &'static str = "ForkFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_fork_failure(value, &At::Root)
    }
}

impl Validated for models::ForkProgress {
    const NAME: &'static str = "ForkProgress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_fork_progress(value, &At::Root)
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

impl Validated for models::NodeClass {
    const NAME: &'static str = "NodeClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_class(value, &At::Root)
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

impl Validated for models::RestoreFormat {
    const NAME: &'static str = "RestoreFormat";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_format(value, &At::Root)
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

impl Validated for models::TemplateCoverage {
    const NAME: &'static str = "TemplateCoverage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_coverage(value, &At::Root)
    }
}

impl Validated for models::TemplateDiskSectors {
    const NAME: &'static str = "TemplateDiskSectors";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_disk_sectors(value, &At::Root)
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

impl Validated for models::TemplateFirmware {
    const NAME: &'static str = "TemplateFirmware";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_firmware(value, &At::Root)
    }
}

impl Validated for models::TemplateFirmwareBoot {
    const NAME: &'static str = "TemplateFirmwareBoot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_firmware_boot(value, &At::Root)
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

impl Validated for models::TemplateKernelBoot {
    const NAME: &'static str = "TemplateKernelBoot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_kernel_boot(value, &At::Root)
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

impl Validated for models::TemplatePlatform {
    const NAME: &'static str = "TemplatePlatform";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_platform(value, &At::Root)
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

impl Validated for models::TemplateRuntime {
    const NAME: &'static str = "TemplateRuntime";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_runtime(value, &At::Root)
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

impl Validated for models::TemplateVmShape {
    const NAME: &'static str = "TemplateVmShape";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_vm_shape(value, &At::Root)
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

impl Validated for models::Virtualization {
    const NAME: &'static str = "Virtualization";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_virtualization(value, &At::Root)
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
static RE_12: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").ok());
static RE_13: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_14: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{8}$").ok());
static RE_15: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_16: LazyLock<Option<Regex>> =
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

fn check_fork_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "retryable"), at, "missing field retryable")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    for (k63, x64) in v.as_object().into_iter().flatten() {
        let at65 = &At::Key(at, k63);
        match k63.as_str() {
            "code" => {
                check_error_code(x64, at65)?;
            }
            "retryable" => {
                refuse(!(x64.is_boolean()), at65, "not boolean")?;
            }
            "count" => {
                refuse(!(is_integer(x64)), at65, "not integer")?;
                refuse(below(x64, 1), at65, "below 1")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_fork_progress(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "requested"), at, "missing field requested")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    refuse(missing(v, "failed"), at, "missing field failed")?;
    refuse(missing(v, "pending"), at, "missing field pending")?;
    refuse(missing(v, "ready_nodes"), at, "missing field ready_nodes")?;
    refuse(
        missing(v, "max_ready_per_node"),
        at,
        "missing field max_ready_per_node",
    )?;
    refuse(missing(v, "failures"), at, "missing field failures")?;
    for (k66, x67) in v.as_object().into_iter().flatten() {
        let at68 = &At::Key(at, k66);
        match k66.as_str() {
            "requested" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
                refuse(below(x67, 1), at68, "below 1")?;
            }
            "ready" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
                refuse(below(x67, 0), at68, "below 0")?;
            }
            "failed" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
                refuse(below(x67, 0), at68, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
                refuse(below(x67, 0), at68, "below 0")?;
            }
            "ready_nodes" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
                refuse(below(x67, 0), at68, "below 0")?;
            }
            "max_ready_per_node" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
                refuse(below(x67, 0), at68, "below 0")?;
            }
            "failures" => {
                refuse(!(x67.is_array()), at68, "not array")?;
                for (i, x69) in x67.as_array().into_iter().flatten().enumerate() {
                    let at70 = &At::Index(at68, i);
                    check_fork_failure(x69, at70)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_fork_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    for (k71, x72) in v.as_object().into_iter().flatten() {
        let at73 = &At::Key(at, k71);
        match k71.as_str() {
            "count" => {
                refuse(!(is_integer(x72)), at73, "not integer")?;
                refuse(below(x72, 1), at73, "below 1")?;
            }
            "labels" => {
                check_labels(x72, at73)?;
            }
            "publish" => {
                refuse(!(x72.is_boolean()), at73, "not boolean")?;
            }
            "spread" => {
                check_fork_spread(x72, at73)?;
            }
            "memory_compression" => {
                check_memory_compression(x72, at73)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x72, at73)?;
            }
            "root" => {
                check_rootfs_realizations(x72, at73)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x72)), at73, "not integer")?;
                refuse(below(x72, 1), at73, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x72.is_boolean()), at73, "not boolean")?;
            }
            _ => {
                return at73.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_fork_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    for (k74, x75) in v.as_object().into_iter().flatten() {
        let at76 = &At::Key(at, k74);
        match k74.as_str() {
            "operation_id" => {
                check_operation_id(x75, at76)?;
            }
            "sandboxes" => {
                refuse(!(x75.is_array()), at76, "not array")?;
                for (i, x77) in x75.as_array().into_iter().flatten().enumerate() {
                    let at78 = &At::Index(at76, i);
                    check_sandbox(x77, at78)?;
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
    for (k79, x80) in v.as_object().into_iter().flatten() {
        let at81 = &At::Key(at, k79);
        match k79.as_str() {
            "max_per_node" => {
                refuse(!(is_integer(x80)), at81, "not integer")?;
                refuse(below(x80, 1), at81, "below 1")?;
            }
            "when_unsatisfiable" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(
                    !(matches!(x80.as_str(), Some("reject" | "relax"))),
                    at81,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at81.fail("unknown field");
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
    for (k82, x83) in v.as_object().into_iter().flatten() {
        let at84 = &At::Key(at, k82);
        match k82.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x83)), at84, "not integer")?;
                refuse(below(x83, 0), at84, "below 0")?;
                refuse(above(x83, 1000), at84, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x83)), at84, "not integer")?;
                refuse(below(x83, 0), at84, "below 0")?;
                refuse(above(x83, 1000), at84, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x83)), at84, "not integer")?;
                refuse(below(x83, 0), at84, "below 0")?;
                refuse(above(x83, 1000), at84, "above 1000")?;
            }
            _ => {
                return at84.fail("unknown field");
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
    for (k85, x86) in v.as_object().into_iter().flatten() {
        let at87 = &At::Key(at, k85);
        match k85.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x86)), at87, "not integer")?;
                refuse(below(x86, 0), at87, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x86)), at87, "not integer")?;
                refuse(below(x86, 0), at87, "below 0")?;
            }
            "rescued" => {
                refuse(!(x86.is_boolean()), at87, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x86.is_boolean()), at87, "not boolean")?;
            }
            _ => {
                return at87.fail("unknown field");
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
    for (k88, x89) in v.as_object().into_iter().flatten() {
        let at90 = &At::Key(at, k88);
        match k88.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x89)), at90, "not integer")?;
                refuse(below(x89, 0), at90, "below 0")?;
            }
            _ => {
                return at90.fail("unknown field");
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
    for (k91, x92) in v.as_object().into_iter().flatten() {
        let at93 = &At::Key(at, k91);
        match k91.as_str() {
            "pid" => {
                refuse(!(is_integer(x92)), at93, "not integer")?;
                refuse(below(x92, 1), at93, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x92)), at93, "not integer")?;
                refuse(below(x92, 0), at93, "below 0")?;
            }
            "state" => {
                refuse(!(x92.is_string()), at93, "not string")?;
                refuse(chars_above(x92, 1), at93, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x92.is_string()), at93, "not string")?;
                refuse(chars_above(x92, 64), at93, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x92)), at93, "not integer")?;
                refuse(below(x92, 0), at93, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x92)), at93, "not integer")?;
                refuse(below(x92, 0), at93, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x92)), at93, "not integer")?;
                refuse(below(x92, 0), at93, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x92)), at93, "not integer")?;
                refuse(below(x92, -1000), at93, "below -1000")?;
                refuse(above(x92, 1000), at93, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x92.is_string()), at93, "not string")?;
                refuse(chars_above(x92, 256), at93, "longer than 256 characters")?;
            }
            _ => {
                return at93.fail("unknown field");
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
    for (k94, x95) in v.as_object().into_iter().flatten() {
        let at96 = &At::Key(at, k94);
        match k94.as_str() {
            "seq" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "trigger" => {
                refuse(!(x95.is_string()), at96, "not string")?;
                refuse(
                    !(matches!(x95.as_str(), Some("timer" | "event"))),
                    at96,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "truncated" => {
                refuse(!(x95.is_boolean()), at96, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x95, at96)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x95, at96)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x95, at96)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x95, at96)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
            }
            "top" => {
                refuse(!(x95.is_array()), at96, "not array")?;
                refuse(items_above(x95, 64), at96, "more than 64 items")?;
                for (i, x97) in x95.as_array().into_iter().flatten().enumerate() {
                    let at98 = &At::Index(at96, i);
                    check_guest_diagnostic_process(x97, at98)?;
                }
            }
            "kills" => {
                refuse(!(x95.is_array()), at96, "not array")?;
                refuse(items_above(x95, 32), at96, "more than 32 items")?;
                for (i, x99) in x95.as_array().into_iter().flatten().enumerate() {
                    let at100 = &At::Index(at96, i);
                    check_guest_oom_kill(x99, at100)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x95.is_array()), at96, "not array")?;
                refuse(items_above(x95, 32), at96, "more than 32 items")?;
                for (i, x101) in x95.as_array().into_iter().flatten().enumerate() {
                    let at102 = &At::Index(at96, i);
                    refuse(!(x101.is_string()), at102, "not string")?;
                    refuse(chars_above(x101, 256), at102, "longer than 256 characters")?;
                }
            }
            _ => {
                return at96.fail("unknown field");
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
    for (k103, x104) in v.as_object().into_iter().flatten() {
        let at105 = &At::Key(at, k103);
        match k103.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 0), at105, "below 0")?;
            }
            _ => {
                return at105.fail("unknown field");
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
    for (k106, x107) in v.as_object().into_iter().flatten() {
        let at108 = &At::Key(at, k106);
        match k106.as_str() {
            "point" => {
                refuse(!(x107.is_string()), at108, "not string")?;
                refuse(
                    !(matches!(x107.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at108,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x107.is_string()), at108, "not string")?;
                refuse(
                    !(matches!(
                        x107.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at108,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x107.is_string()), at108, "not string")?;
                refuse(
                    !(matches!(
                        x107.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at108,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
            }
            _ => {
                return at108.fail("unknown field");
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
    for (k109, x110) in v.as_object().into_iter().flatten() {
        let at111 = &At::Key(at, k109);
        match k109.as_str() {
            "pid" => {
                refuse(!(is_integer(x110)), at111, "not integer")?;
                refuse(below(x110, 1), at111, "below 1")?;
            }
            "process" => {
                refuse(!(x110.is_string()), at111, "not string")?;
                refuse(chars_above(x110, 64), at111, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x110)), at111, "not integer")?;
                refuse(below(x110, 0), at111, "below 0")?;
            }
            "scope" => {
                refuse(!(x110.is_string()), at111, "not string")?;
                refuse(
                    !(matches!(x110.as_str(), Some("cgroup" | "guest" | "early"))),
                    at111,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x110)), at111, "not integer")?;
                refuse(below(x110, 0), at111, "below 0")?;
            }
            _ => {
                return at111.fail("unknown field");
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
    for (k112, x113) in v.as_object().into_iter().flatten() {
        let at114 = &At::Key(at, k112);
        match k112.as_str() {
            "name" => {
                refuse(!(x113.is_string()), at114, "not string")?;
                refuse(chars_below(x113, 1), at114, "shorter than 1 characters")?;
                refuse(chars_above(x113, 128), at114, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x113.is_boolean()), at114, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x113, at114)?;
            }
            _ => {
                return at114.fail("unknown field");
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
    for (k115, x116) in v.as_object().into_iter().flatten() {
        let at117 = &At::Key(at, k115);
        match k115.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, -1), at117, "below -1")?;
                refuse(above(x116, 255), at117, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x116.is_boolean()), at117, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x116.is_boolean()), at117, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, 0), at117, "below 0")?;
            }
            _ => {
                return at117.fail("unknown field");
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
    for (k118, x119) in v.as_object().into_iter().flatten() {
        let at120 = &At::Key(at, k118);
        match k118.as_str() {
            "kind" => {
                refuse(!(x119.is_string()), at120, "not string")?;
                refuse(
                    !(matches!(x119.as_str(), Some("http"))),
                    at120,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 1), at120, "below 1")?;
                refuse(above(x119, 65535), at120, "above 65535")?;
            }
            "path" => {
                refuse(!(x119.is_string()), at120, "not string")?;
                refuse(
                    chars_above(x119, 2048),
                    at120,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_4, x119), at120, "does not match ^/")?;
            }
            _ => {
                return at120.fail("unknown field");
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
    for (k121, x122) in v.as_object().into_iter().flatten() {
        let at123 = &At::Key(at, k121);
        match k121.as_str() {
            "ticket" => {
                refuse(!(x122.is_string()), at123, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x122)), at123, "not integer")?;
                refuse(below(x122, 0), at123, "below 0")?;
            }
            "url" => {
                refuse(!(x122.is_string()), at123, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_ingress_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k124, x125) in v.as_object().into_iter().flatten() {
        let at126 = &At::Key(at, k124);
        match k124.as_str() {
            "port" => {
                refuse(!(is_integer(x125)), at126, "not integer")?;
                refuse(below(x125, 1), at126, "below 1")?;
                refuse(above(x125, 65535), at126, "above 65535")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x125)), at126, "not integer")?;
                refuse(below(x125, 1), at126, "below 1")?;
                refuse(above(x125, 86400), at126, "above 86400")?;
            }
            _ => {
                return at126.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k127, x128) in v.as_object().into_iter().flatten() {
        let at129 = &At::Key(at, k127);
        refuse(!(x128.is_string()), at129, "not string")?;
        refuse(
            chars_above(x128, 4096),
            at129,
            "longer than 4096 characters",
        )?;
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k130, x131) in v.as_object().into_iter().flatten() {
        let at132 = &At::Key(at, k130);
        match k130.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x131) || x131.is_null()),
                    at132,
                    "not integer or null",
                )?;
                refuse(below(x131, 1), at132, "below 1")?;
                refuse(above(x131, 604800), at132, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x131, at132)?;
            }
            "auto_resume" => {
                refuse(!(x131.is_boolean()), at132, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x131, at132)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x131)), at132, "not integer")?;
                refuse(below(x131, 0), at132, "below 0")?;
                refuse(above(x131, 604800), at132, "above 604800")?;
            }
            _ => {
                return at132.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k133, x134) in v.as_object().into_iter().flatten() {
        let at135 = &At::Key(at, k133);
        match k133.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x134)), at135, "not integer")?;
                refuse(below(x134, 1), at135, "below 1")?;
                refuse(above(x134, 604800), at135, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x134, at135)?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x134, at135)?;
            }
            "auto_resume" => {
                refuse(!(x134.is_boolean()), at135, "not boolean")?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x134)), at135, "not integer")?;
                refuse(below(x134, 0), at135, "below 0")?;
                refuse(above(x134, 604800), at135, "above 604800")?;
            }
            _ => {
                return at135.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_limits_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k136, x137) in v.as_object().into_iter().flatten() {
        let at138 = &At::Key(at, k136);
        match k136.as_str() {
            "disk" => {
                check_rate_request(x137, at138)?;
            }
            "egress" => {
                check_rate_request(x137, at138)?;
            }
            _ => {
                return at138.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k139, x140) in v.as_object().into_iter().flatten() {
        let at141 = &At::Key(at, k139);
        match k139.as_str() {
            "delivery" => {
                check_live_fs_delivery(x140, at141)?;
            }
            "capture" => {
                check_live_fs_capture(x140, at141)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x140)), at141, "not integer")?;
                refuse(below(x140, 1), at141, "below 1")?;
                refuse(above(x140, 600000), at141, "above 600000")?;
            }
            _ => {
                return at141.fail("unknown field");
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
    for (k142, x143) in v.as_object().into_iter().flatten() {
        let at144 = &At::Key(at, k142);
        match k142.as_str() {
            "kind" => {
                refuse(!(x143.is_string()), at144, "not string")?;
                refuse(
                    !(matches!(x143.as_str(), Some("local_only"))),
                    at144,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at144.fail("unknown field");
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
    for (k145, x146) in v.as_object().into_iter().flatten() {
        let at147 = &At::Key(at, k145);
        match k145.as_str() {
            "mode" => {
                check_mem_resize_mode(x146, at147)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x146)), at147, "not integer")?;
                refuse(below(x146, 1), at147, "below 1")?;
            }
            _ => {
                return at147.fail("unknown field");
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
    for (k148, x149) in v.as_object().into_iter().flatten() {
        let at150 = &At::Key(at, k148);
        match k148.as_str() {
            "mode" => {
                check_mount_dax_mode(x149, at150)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x149)), at150, "not integer")?;
                refuse(below(x149, 2), at150, "below 2")?;
                refuse(above(x149, 1048576), at150, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x149.is_boolean()), at150, "not boolean")?;
            }
            _ => {
                return at150.fail("unknown field");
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
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "snapshot_policy"),
        at,
        "missing field snapshot_policy",
    )?;
    for (k151, x152) in v.as_object().into_iter().flatten() {
        let at153 = &At::Key(at, k151);
        match k151.as_str() {
            "name" => {
                refuse(!(x152.is_string()), at153, "not string")?;
                refuse(chars_above(x152, 32), at153, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x152),
                    at153,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x152.is_string()), at153, "not string")?;
                refuse(chars_below(x152, 2), at153, "shorter than 2 characters")?;
                refuse(
                    chars_above(x152, 4096),
                    at153,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_mount_source(x152, at153)?;
            }
            "snapshot_policy" => {
                check_mount_snapshot_policy(x152, at153)?;
            }
            "device_profile" => {
                check_mount_device_profile(x152, at153)?;
            }
            "cache" => {
                refuse(!(x152.is_boolean()), at153, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x152)), at153, "not integer")?;
                refuse(below(x152, 1), at153, "below 1")?;
                refuse(above(x152, 3600), at153, "above 3600")?;
            }
            "cache_lookups" => {
                check_mount_cache_lookups(x152, at153)?;
            }
            _ => {
                return at153.fail("unknown field");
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
    for (k154, x155) in v.as_object().into_iter().flatten() {
        let at156 = &At::Key(at, k154);
        match k154.as_str() {
            "dax" => {
                check_mount_dax(x155, at156)?;
            }
            "cache" => {
                check_mount_cache_preset(x155, at156)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x155)), at156, "not integer")?;
                refuse(below(x155, 1), at156, "below 1")?;
                refuse(above(x155, 64), at156, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x155)), at156, "not integer")?;
                refuse(below(x155, 1), at156, "below 1")?;
                refuse(above(x155, 32768), at156, "above 32768")?;
            }
            _ => {
                return at156.fail("unknown field");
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
    for (k157, x158) in v.as_object().into_iter().flatten() {
        let at159 = &At::Key(at, k157);
        match k157.as_str() {
            "kind" => {
                check_mount_source_kind(x158, at159)?;
            }
            "path" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(chars_below(x158, 1), at159, "shorter than 1 characters")?;
                refuse(
                    chars_above(x158, 4096),
                    at159,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(chars_below(x158, 1), at159, "shorter than 1 characters")?;
                refuse(chars_above(x158, 107), at159, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(chars_below(x158, 1), at159, "shorter than 1 characters")?;
                refuse(chars_above(x158, 512), at159, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(chars_above(x158, 64), at159, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x158),
                    at159,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(chars_below(x158, 1), at159, "shorter than 1 characters")?;
                refuse(chars_above(x158, 256), at159, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x158.is_object()), at159, "not object")?;
                for (k160, x161) in x158.as_object().into_iter().flatten() {
                    let at162 = &At::Key(at159, k160);
                    refuse(!(x161.is_string()), at162, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x158)), at159, "not integer")?;
                refuse(below(x158, 1), at159, "below 1")?;
            }
            "fs" => {
                check_mount_ephemeral_fs(x158, at159)?;
            }
            "owner" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(
                    !fits(&RE_7, x158),
                    at159,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x158)), at159, "not integer")?;
                refuse(below(x158, 0), at159, "below 0")?;
                refuse(above(x158, 4095), at159, "above 4095")?;
            }
            "access" => {
                check_mount_access(x158, at159)?;
            }
            "subpath" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(chars_below(x158, 1), at159, "shorter than 1 characters")?;
                refuse(chars_above(x158, 512), at159, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(
                    !fits(&RE_8, x158),
                    at159,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at159.fail("unknown field");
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
    for (k163, x164) in v.as_object().into_iter().flatten() {
        let at165 = &At::Key(at, k163);
        match k163.as_str() {
            "run_id" => {
                refuse(!(x164.is_string()), at165, "not string")?;
                refuse(!fits(&RE_2, x164), at165, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x164.is_string()), at165, "not string")?;
                refuse(!fits(&RE_2, x164), at165, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
                refuse(below(x164, 1), at165, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
                refuse(below(x164, 1), at165, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
                refuse(below(x164, 1), at165, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
                refuse(below(x164, 1), at165, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
                refuse(below(x164, 1), at165, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x164, at165)?;
            }
            "active_digest" => {
                check_manifest_digest(x164, at165)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
            }
            "failure" => {
                refuse(!(x164.is_string()), at165, "not string")?;
                refuse(
                    chars_above(x164, 4096),
                    at165,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at165.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k166, x167) in v.as_object().into_iter().flatten() {
        let at168 = &At::Key(at, k166);
        match k166.as_str() {
            "servers" => {
                refuse(!(x167.is_array()), at168, "not array")?;
                refuse(items_below(x167, 1), at168, "fewer than 1 items")?;
                refuse(items_above(x167, 3), at168, "more than 3 items")?;
                refuse(!unique(x167), at168, "items repeat")?;
                for (i, x169) in x167.as_array().into_iter().flatten().enumerate() {
                    let at170 = &At::Index(at168, i);
                    check_network_dns_server(x169, at170)?;
                }
            }
            _ => {
                return at168.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k171, x172) in v.as_object().into_iter().flatten() {
        let at173 = &At::Key(at, k171);
        match k171.as_str() {
            "address" => {
                refuse(!(x172.is_string()), at173, "not string")?;
                refuse(chars_below(x172, 2), at173, "shorter than 2 characters")?;
                refuse(chars_above(x172, 45), at173, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x172)), at173, "not integer")?;
                refuse(below(x172, 1), at173, "below 1")?;
                refuse(above(x172, 65535), at173, "above 65535")?;
            }
            _ => {
                return at173.fail("unknown field");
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
    for (k174, x175) in v.as_object().into_iter().flatten() {
        let at176 = &At::Key(at, k174);
        match k174.as_str() {
            "egress_mode" => {
                check_egress_mode(x175, at176)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x175)), at176, "not integer")?;
                refuse(below(x175, 1), at176, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x175, at176)?;
            }
            "policy" => {
                check_network_policy_selection(x175, at176)?;
            }
            "dns" => {
                check_network_dns(x175, at176)?;
            }
            _ => {
                return at176.fail("unknown field");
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
    for (k177, x178) in v.as_object().into_iter().flatten() {
        let at179 = &At::Key(at, k177);
        match k177.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x178, at179)?;
            }
            "rules" => {
                refuse(!(x178.is_array()), at179, "not array")?;
                refuse(items_below(x178, 1), at179, "fewer than 1 items")?;
                refuse(items_above(x178, 1024), at179, "more than 1024 items")?;
                for (i, x180) in x178.as_array().into_iter().flatten().enumerate() {
                    let at181 = &At::Index(at179, i);
                    check_network_policy_rule(x180, at181)?;
                }
            }
            _ => {
                return at179.fail("unknown field");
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
    for (k182, x183) in v.as_object().into_iter().flatten() {
        let at184 = &At::Key(at, k182);
        match k182.as_str() {
            "allow" => {
                check_network_policy_allow(x183, at184)?;
            }
            "deny" => {
                refuse(!(x183.is_array()), at184, "not array")?;
                refuse(items_above(x183, 1024), at184, "more than 1024 items")?;
                for (i, x185) in x183.as_array().into_iter().flatten().enumerate() {
                    let at186 = &At::Index(at184, i);
                    check_network_policy_rule(x185, at186)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x183, at184)?;
            }
            _ => {
                return at184.fail("unknown field");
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
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "first" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
                refuse(above(x188, 65535), at189, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
                refuse(above(x188, 65535), at189, "above 65535")?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "policy_id" => {
                check_network_policy_id(x191, at192)?;
            }
            "version" => {
                check_network_policy_version_name(x191, at192)?;
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "domains" => {
                refuse(!(x194.is_array()), at195, "not array")?;
                refuse(items_below(x194, 1), at195, "fewer than 1 items")?;
                refuse(items_above(x194, 16384), at195, "more than 16384 items")?;
                for (i, x196) in x194.as_array().into_iter().flatten().enumerate() {
                    let at197 = &At::Index(at195, i);
                    refuse(!(x196.is_string()), at197, "not string")?;
                    refuse(chars_below(x196, 1), at197, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x196, 1024),
                        at197,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x194.is_array()), at195, "not array")?;
                refuse(items_below(x194, 1), at195, "fewer than 1 items")?;
                refuse(items_above(x194, 16384), at195, "more than 16384 items")?;
                for (i, x198) in x194.as_array().into_iter().flatten().enumerate() {
                    let at199 = &At::Index(at195, i);
                    refuse(!(x198.is_string()), at199, "not string")?;
                    refuse(chars_below(x198, 1), at199, "shorter than 1 characters")?;
                    refuse(chars_above(x198, 64), at199, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x194, at195)?;
            }
            "ports" => {
                refuse(!(x194.is_array()), at195, "not array")?;
                refuse(items_below(x194, 1), at195, "fewer than 1 items")?;
                refuse(items_above(x194, 1024), at195, "more than 1024 items")?;
                for (i, x200) in x194.as_array().into_iter().flatten().enumerate() {
                    let at201 = &At::Index(at195, i);
                    check_network_policy_port_range(x200, at201)?;
                }
            }
            _ => {
                return at195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k202, x203) in v.as_object().into_iter().flatten() {
        let at204 = &At::Key(at, k202);
        match k202.as_str() {
            "restrictions" => {
                refuse(!(x203.is_array()), at204, "not array")?;
                refuse(items_above(x203, 16), at204, "more than 16 items")?;
                refuse(!unique(x203), at204, "items repeat")?;
                for (i, x205) in x203.as_array().into_iter().flatten().enumerate() {
                    let at206 = &At::Index(at204, i);
                    check_network_policy_reference(x205, at206)?;
                }
            }
            "grants" => {
                refuse(!(x203.is_array()), at204, "not array")?;
                refuse(items_above(x203, 16), at204, "more than 16 items")?;
                refuse(!unique(x203), at204, "items repeat")?;
                for (i, x207) in x203.as_array().into_iter().flatten().enumerate() {
                    let at208 = &At::Index(at204, i);
                    check_network_policy_reference(x207, at208)?;
                }
            }
            "inline" => {
                check_network_policy_document(x203, at204)?;
            }
            _ => {
                return at204.fail("unknown field");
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
    for (k209, x210) in v.as_object().into_iter().flatten() {
        let at211 = &At::Key(at, k209);
        match k209.as_str() {
            "policy_id" => {
                check_network_policy_id(x210, at211)?;
            }
            "version" => {
                check_network_policy_version_name(x210, at211)?;
            }
            "digest" => {
                check_digest(x210, at211)?;
            }
            "state" => {
                check_network_policy_version_state(x210, at211)?;
            }
            "document" => {
                check_network_policy_document(x210, at211)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x210)), at211, "not integer")?;
                refuse(below(x210, 0), at211, "below 0")?;
            }
            "revoked_at_ms" => {
                refuse(
                    !(is_integer(x210) || x210.is_null()),
                    at211,
                    "not integer or null",
                )?;
                refuse(below(x210, 0), at211, "below 0")?;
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
    for (k212, x213) in v.as_object().into_iter().flatten() {
        let at214 = &At::Key(at, k212);
        match k212.as_str() {
            "versions" => {
                refuse(!(x213.is_array()), at214, "not array")?;
                for (i, x215) in x213.as_array().into_iter().flatten().enumerate() {
                    let at216 = &At::Index(at214, i);
                    check_network_policy_version(x215, at216)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x213, at214)?;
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

fn check_node_class(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "restore_format" => {
                check_restore_format(x218, at219)?;
            }
            "cpu_template" => {
                refuse(!(x218.is_string()), at219, "not string")?;
                refuse(chars_below(x218, 1), at219, "shorter than 1 characters")?;
                refuse(chars_above(x218, 512), at219, "longer than 512 characters")?;
            }
            _ => {
                return at219.fail("unknown field");
            }
        }
    }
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
    for (k220, x221) in v.as_object().into_iter().flatten() {
        let at222 = &At::Key(at, k220);
        match k220.as_str() {
            "name" => {
                refuse(!(x221.is_string()), at222, "not string")?;
                refuse(chars_below(x221, 1), at222, "shorter than 1 characters")?;
                refuse(chars_above(x221, 512), at222, "longer than 512 characters")?;
            }
            "copy" => {
                refuse(!(x221.is_string()), at222, "not string")?;
                refuse(chars_below(x221, 1), at222, "shorter than 1 characters")?;
                refuse(chars_above(x221, 512), at222, "longer than 512 characters")?;
            }
            _ => {
                return at222.fail("unknown field");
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
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "operation_id" => {
                check_operation_id(x224, at225)?;
            }
            "kind" => {
                check_operation_kind(x224, at225)?;
            }
            "state" => {
                check_operation_state(x224, at225)?;
            }
            "revision" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 1), at225, "below 1")?;
            }
            "resource" => {
                check_operation_resource(x224, at225)?;
            }
            "result" => {
                refuse(
                    !(x224.is_object() || x224.is_null()),
                    at225,
                    "not object or null",
                )?;
            }
            "fork" => {
                check_fork_progress(x224, at225)?;
            }
            "error" => {
                let matched = usize::from(check_error_body(x224, at225).is_ok())
                    + usize::from(x224.is_null());
                refuse(
                    matched != 1,
                    at225,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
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
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "kind" => {
                refuse(!(x227.is_string()), at228, "not string")?;
                refuse(
                    !(matches!(x227.as_str(), Some("sandbox" | "template" | "toolkit"))),
                    at228,
                    "not a value of the enumeration",
                )?;
            }
            "id" => {
                refuse(!(x227.is_string()), at228, "not string")?;
                refuse(chars_below(x227, 1), at228, "shorter than 1 characters")?;
                refuse(chars_above(x227, 512), at228, "longer than 512 characters")?;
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
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "labels" => {
                check_labels(x230, at231)?;
            }
            "lifecycle" => {
                check_lifecycle_request(x230, at231)?;
            }
            _ => {
                return at231.fail("unknown field");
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
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "kind" => {
                check_pause_kind(x233, at234)?;
            }
            "retention" => {
                check_pause_retention(x233, at234)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 1), at234, "below 1")?;
            }
            "memory_compression" => {
                check_memory_compression(x233, at234)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 1), at234, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x233.is_boolean()), at234, "not boolean")?;
            }
            _ => {
                return at234.fail("unknown field");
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
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "name" => {
                check_template_name(x236, at237)?;
            }
            "origin" => {
                check_origin_id(x236, at237)?;
            }
            "start" => {
                check_template_start(x236, at237)?;
            }
            "object_compression" => {
                check_object_compression(x236, at237)?;
            }
            "published" => {
                refuse(!(x236.is_boolean()), at237, "not boolean")?;
            }
            "grants" => {
                refuse(!(x236.is_array()), at237, "not array")?;
                refuse(items_above(x236, 1024), at237, "more than 1024 items")?;
                refuse(!unique(x236), at237, "items repeat")?;
                for (i, x238) in x236.as_array().into_iter().flatten().enumerate() {
                    let at239 = &At::Index(at237, i);
                    check_tenant_id(x238, at239)?;
                }
            }
            "memory" => {
                refuse(!(x236.is_string()), at237, "not string")?;
                refuse(
                    !(matches!(x236.as_str(), Some("none" | "source"))),
                    at237,
                    "not a value of the enumeration",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x236, at237)?;
            }
            "tools_release" => {
                check_tools_release_name(x236, at237)?;
            }
            "drop_page_cache" => {
                refuse(!(x236.is_boolean()), at237, "not boolean")?;
            }
            _ => {
                return at237.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rate_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k240, x241) in v.as_object().into_iter().flatten() {
        let at242 = &At::Key(at, k240);
        match k240.as_str() {
            "bytes_per_sec" => {
                refuse(!(is_integer(x241)), at242, "not integer")?;
                refuse(below(x241, 1), at242, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(!(is_integer(x241)), at242, "not integer")?;
                refuse(below(x241, 1), at242, "below 1")?;
            }
            _ => {
                return at242.fail("unknown field");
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
    for (i, x243) in v.as_array().into_iter().flatten().enumerate() {
        let at244 = &At::Index(at, i);
        check_remote_memory_backend(x243, at244)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k245, x246) in v.as_object().into_iter().flatten() {
        let at247 = &At::Key(at, k245);
        match k245.as_str() {
            "kind" => {
                refuse(!(x246.is_string()), at247, "not string")?;
                refuse(
                    !(matches!(x246.as_str(), Some("remote"))),
                    at247,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x246.is_array()), at247, "not array")?;
                refuse(items_below(x246, 1), at247, "fewer than 1 items")?;
                refuse(items_above(x246, 5), at247, "more than 5 items")?;
                for (i, x248) in x246.as_array().into_iter().flatten().enumerate() {
                    let at249 = &At::Index(at247, i);
                    check_source_class(x248, at249)?;
                }
            }
            _ => {
                return at247.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k250, x251) in v.as_object().into_iter().flatten() {
        let at252 = &At::Key(at, k250);
        match k250.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x251)), at252, "not integer")?;
                refuse(below(x251, 1), at252, "below 1")?;
                refuse(above(x251, 32), at252, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x251)), at252, "not integer")?;
                refuse(below(x251, 1), at252, "below 1")?;
            }
            _ => {
                return at252.fail("unknown field");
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
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "expected_epoch" => {
                refuse(!(x254.is_string()), at255, "not string")?;
                refuse(!fits(&RE_2, x254), at255, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 100), at255, "below 100")?;
                refuse(above(x254, 1860000), at255, "above 1860000")?;
            }
            _ => {
                return at255.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "family" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(chars_below(x257, 1), at258, "shorter than 1 characters")?;
                refuse(chars_above(x257, 512), at258, "longer than 512 characters")?;
            }
            "revision" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "virt" => {
                check_virtualization(x257, at258)?;
            }
            _ => {
                return at258.fail("unknown field");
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
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "kind" => {
                refuse(!(x260.is_string()), at261, "not string")?;
                refuse(
                    !(matches!(x260.as_str(), Some("restore"))),
                    at261,
                    "not a value of the enumeration",
                )?;
            }
            "from" => {
                check_restore_from(x260, at261)?;
            }
            "template" => {
                check_template_ref(x260, at261)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x260, at261)?;
            }
            "root" => {
                check_rootfs_realizations(x260, at261)?;
            }
            _ => {
                return at261.fail("unknown field");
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
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "restart_application" => {
                refuse(!(x263.is_boolean()), at264, "not boolean")?;
            }
            "placement" => {
                check_resume_placement(x263, at264)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x263, at264)?;
            }
            "root" => {
                check_rootfs_realizations(x263, at264)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 1), at264, "below 1")?;
                refuse(above(x263, 32), at264, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 1), at264, "below 1")?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot_id"), at, "missing field snapshot_id")?;
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "snapshot_id" => {
                check_artifact_id(x266, at267)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x266, at267)?;
            }
            "root" => {
                check_rootfs_realizations(x266, at267)?;
            }
            _ => {
                return at267.fail("unknown field");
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
    for (i, x268) in v.as_array().into_iter().flatten().enumerate() {
        let at269 = &At::Index(at, i);
        check_rootfs_realization(x268, at269)?;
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
    for (k270, x271) in v.as_object().into_iter().flatten() {
        let at272 = &At::Key(at, k270);
        match k270.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x271, at272)?;
            }
            "tenant_id" => {
                check_tenant_id(x271, at272)?;
            }
            "template" => {
                check_template_ref(x271, at272)?;
            }
            "tools_image" => {
                check_digest(x271, at272)?;
            }
            "state" => {
                check_sandbox_state(x271, at272)?;
            }
            "archived" => {
                refuse(!(x271.is_boolean()), at272, "not boolean")?;
            }
            "execution_id" => {
                refuse(
                    !(x271.is_string() || x271.is_null()),
                    at272,
                    "not string or null",
                )?;
                refuse(!fits(&RE_2, x271), at272, "does not match ^[0-9a-f]{32}$")?;
            }
            "backend" => {
                check_backend(x271, at272)?;
            }
            "cpu_template" => {
                refuse(
                    !(x271.is_string() || x271.is_null()),
                    at272,
                    "not string or null",
                )?;
            }
            "vcpus" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 1), at272, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 1), at272, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 1), at272, "below 1")?;
            }
            "vcpus_resize" => {
                let matched = usize::from(check_vcpus_resize(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mem_resize" => {
                let matched = usize::from(check_mem_resize(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "class" => {
                check_sandbox_class(x271, at272)?;
            }
            "limits" => {
                check_sandbox_limits(x271, at272)?;
            }
            "labels" => {
                check_labels(x271, at272)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x271, at272)?;
            }
            "effective_network" => {
                check_effective_network(x271, at272)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "survives_node_failure" => {
                refuse(!(x271.is_boolean()), at272, "not boolean")?;
            }
            "served_from" => {
                check_served_from(x271, at272)?;
            }
            "connect_ticket" => {
                refuse(!(x271.is_string()), at272, "not string")?;
            }
            "ticket_expires_at" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 0), at272, "below 0")?;
            }
            "application_start" => {
                check_application_start(x271, at272)?;
            }
            "data_plane" => {
                check_data_plane(x271, at272)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 0), at272, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 0), at272, "below 0")?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x271) || x271.is_null()),
                    at272,
                    "not integer or null",
                )?;
                refuse(below(x271, 0), at272, "below 0")?;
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
    for (k273, x274) in v.as_object().into_iter().flatten() {
        let at275 = &At::Key(at, k273);
        match k273.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x274, at275)?;
            }
            "samples" => {
                refuse(!(x274.is_array()), at275, "not array")?;
                for (i, x276) in x274.as_array().into_iter().flatten().enumerate() {
                    let at277 = &At::Index(at275, i);
                    check_sandbox_diagnostics_sample(x276, at277)?;
                }
            }
            "truncated" => {
                refuse(!(x274.is_boolean()), at275, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x274.is_array()), at275, "not array")?;
                for (i, x278) in x274.as_array().into_iter().flatten().enumerate() {
                    let at279 = &At::Index(at275, i);
                    check_sandbox_sentry_report(x278, at279)?;
                }
            }
            _ => {
                return at275.fail("unknown field");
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
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 1), at282, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 1), at282, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 1), at282, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x281, at282)?;
            }
            "template_ref" => {
                refuse(!(x281.is_string()), at282, "not string")?;
            }
            _ => {
                return at282.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "enabled" => {
                refuse(!(x284.is_boolean()), at285, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 1), at285, "below 1")?;
                refuse(above(x284, 60), at285, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 1), at285, "below 1")?;
                refuse(above(x284, 32), at285, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
                refuse(above(x284, 100), at285, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x284.is_boolean()), at285, "not boolean")?;
            }
            _ => {
                return at285.fail("unknown field");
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
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "execution_id" => {
                refuse(!(x287.is_string()), at288, "not string")?;
                refuse(!fits(&RE_2, x287), at288, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 0), at288, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x287, at288)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x287, at288)?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 0), at291, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x290.is_number()), at291, "not number")?;
                refuse(below(x290, 0), at291, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 0), at291, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 0), at291, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 0), at291, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 0), at291, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 0), at291, "below 0")?;
            }
            _ => {
                return at291.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k292, x293) in v.as_object().into_iter().flatten() {
        let at294 = &At::Key(at, k292);
        match k292.as_str() {
            "export_path" => {
                refuse(!(x293.is_string()), at294, "not string")?;
                refuse(chars_below(x293, 2), at294, "shorter than 2 characters")?;
                refuse(
                    chars_above(x293, 4096),
                    at294,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x293.is_array()), at294, "not array")?;
                refuse(items_above(x293, 16), at294, "more than 16 items")?;
                for (i, x295) in x293.as_array().into_iter().flatten().enumerate() {
                    let at296 = &At::Index(at294, i);
                    check_export(x295, at296)?;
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
    for (k297, x298) in v.as_object().into_iter().flatten() {
        let at299 = &At::Key(at, k297);
        match k297.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x298.is_array()), at299, "not array")?;
                refuse(items_above(x298, 32), at299, "more than 32 items")?;
                for (i, x300) in x298.as_array().into_iter().flatten().enumerate() {
                    let at301 = &At::Index(at299, i);
                    check_guest_oom_kill(x300, at301)?;
                }
            }
            "supervised" => {
                refuse(!(x298.is_array()), at299, "not array")?;
                refuse(items_above(x298, 32), at299, "more than 32 items")?;
                for (i, x302) in x298.as_array().into_iter().flatten().enumerate() {
                    let at303 = &At::Index(at299, i);
                    check_guest_supervised_command(x302, at303)?;
                }
            }
            "hooks" => {
                refuse(!(x298.is_array()), at299, "not array")?;
                refuse(items_above(x298, 2), at299, "more than 2 items")?;
                for (i, x304) in x298.as_array().into_iter().flatten().enumerate() {
                    let at305 = &At::Index(at299, i);
                    check_guest_hook_run(x304, at305)?;
                }
            }
            _ => {
                return at299.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k306, x307) in v.as_object().into_iter().flatten() {
        let at308 = &At::Key(at, k306);
        match k306.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "io_write_bytes" => {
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
    for (k309, x310) in v.as_object().into_iter().flatten() {
        let at311 = &At::Key(at, k309);
        match k309.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at311.fail("unknown field");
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
    for (k312, x313) in v.as_object().into_iter().flatten() {
        let at314 = &At::Key(at, k312);
        match k312.as_str() {
            "sandboxes" => {
                refuse(!(x313.is_array()), at314, "not array")?;
                for (i, x315) in x313.as_array().into_iter().flatten().enumerate() {
                    let at316 = &At::Index(at314, i);
                    check_sandbox(x315, at316)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x313, at314)?;
            }
            "unreached_nodes" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "anchors_unread" => {
                refuse(!(x313.is_boolean()), at314, "not boolean")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k317, x318) in v.as_object().into_iter().flatten() {
        let at319 = &At::Key(at, k317);
        match k317.as_str() {
            "early_kill" => {
                refuse(!(x318.is_boolean()), at319, "not boolean")?;
            }
            _ => {
                return at319.fail("unknown field");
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
    for (k320, x321) in v.as_object().into_iter().flatten() {
        let at322 = &At::Key(at, k320);
        match k320.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x321)), at322, "not integer")?;
                refuse(below(x321, 0), at322, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x321)), at322, "not integer")?;
                refuse(below(x321, 0), at322, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x321)), at322, "not integer")?;
                refuse(below(x321, 0), at322, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x321)), at322, "not integer")?;
                refuse(below(x321, 0), at322, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x321)), at322, "not integer")?;
                refuse(below(x321, 0), at322, "below 0")?;
            }
            _ => {
                return at322.fail("unknown field");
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
    for (k323, x324) in v.as_object().into_iter().flatten() {
        let at325 = &At::Key(at, k323);
        match k323.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x324, at325)?;
            }
            "container" => {
                refuse(!(x324.is_string()), at325, "not string")?;
                refuse(
                    chars_above(x324, 1024),
                    at325,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x324.is_string()), at325, "not string")?;
                refuse(
                    chars_above(x324, 1048576),
                    at325,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x324.is_string()), at325, "not string")?;
                refuse(
                    chars_above(x324, 65536),
                    at325,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x324, at325)?;
            }
            "error" => {
                refuse(!(x324.is_string()), at325, "not string")?;
                refuse(
                    chars_above(x324, 1024),
                    at325,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at325.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k326, x327) in v.as_object().into_iter().flatten() {
        let at328 = &At::Key(at, k326);
        match k326.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x327, at328)?;
            }
            "sentries" => {
                refuse(!(x327.is_array()), at328, "not array")?;
                refuse(items_above(x327, 64), at328, "more than 64 items")?;
                for (i, x329) in x327.as_array().into_iter().flatten().enumerate() {
                    let at330 = &At::Index(at328, i);
                    check_sandbox_sentry_dump(x329, at330)?;
                }
            }
            _ => {
                return at328.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k331, x332) in v.as_object().into_iter().flatten() {
        let at333 = &At::Key(at, k331);
        match k331.as_str() {
            "containers" => {
                refuse(!(x332.is_array()), at333, "not array")?;
                refuse(items_above(x332, 64), at333, "more than 64 items")?;
                for (i, x334) in x332.as_array().into_iter().flatten().enumerate() {
                    let at335 = &At::Index(at333, i);
                    refuse(!(x334.is_string()), at335, "not string")?;
                    refuse(
                        chars_above(x334, 1024),
                        at335,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at333.fail("unknown field");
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
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x337.is_boolean()), at338, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "stuck" => {
                refuse(!(x337.is_array()), at338, "not array")?;
                refuse(items_above(x337, 1024), at338, "more than 1024 items")?;
                for (i, x339) in x337.as_array().into_iter().flatten().enumerate() {
                    let at340 = &At::Index(at338, i);
                    check_sandbox_sentry_stuck(x339, at340)?;
                }
            }
            _ => {
                return at338.fail("unknown field");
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
    for (k341, x342) in v.as_object().into_iter().flatten() {
        let at343 = &At::Key(at, k341);
        match k341.as_str() {
            "name" => {
                refuse(!(x342.is_string()), at343, "not string")?;
                refuse(chars_above(x342, 128), at343, "longer than 128 characters")?;
            }
            "kind" => {
                refuse(!(x342.is_string()), at343, "not string")?;
                refuse(
                    !(matches!(x342.as_str(), Some("counter" | "gauge"))),
                    at343,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x342.is_object()), at343, "not object")?;
                for (k344, x345) in x342.as_object().into_iter().flatten() {
                    let at346 = &At::Key(at343, k344);
                    refuse(!(x345.is_string()), at346, "not string")?;
                    refuse(chars_above(x345, 256), at346, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x342)), at343, "not integer")?;
                refuse(below(x342, 0), at343, "below 0")?;
            }
            _ => {
                return at343.fail("unknown field");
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
    for (k347, x348) in v.as_object().into_iter().flatten() {
        let at349 = &At::Key(at, k347);
        match k347.as_str() {
            "execution_id" => {
                refuse(!(x348.is_string()), at349, "not string")?;
                refuse(!fits(&RE_2, x348), at349, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x348, at349)?;
            }
            "container" => {
                refuse(!(x348.is_string()), at349, "not string")?;
                refuse(
                    chars_above(x348, 1024),
                    at349,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x348.is_string()), at349, "not string")?;
                refuse(
                    chars_above(x348, 65536),
                    at349,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "metrics" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(items_above(x348, 4096), at349, "more than 4096 items")?;
                for (i, x350) in x348.as_array().into_iter().flatten().enumerate() {
                    let at351 = &At::Index(at349, i);
                    check_sandbox_sentry_metric(x350, at351)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x348, at349)?;
            }
            "error" => {
                refuse(!(x348.is_string()), at349, "not string")?;
                refuse(
                    chars_above(x348, 1024),
                    at349,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
                refuse(below(x353, 0), at354, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
            }
            "comm" => {
                refuse(!(x353.is_string()), at354, "not string")?;
                refuse(chars_above(x353, 64), at354, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
                refuse(below(x353, 0), at354, "below 0")?;
            }
            "request" => {
                refuse(!(x353.is_string()), at354, "not string")?;
                refuse(chars_above(x353, 64), at354, "longer than 64 characters")?;
            }
            _ => {
                return at354.fail("unknown field");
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
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x356, at357)?;
            }
            "execution_id" => {
                check_execution_id(x356, at357)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x356, at357)?;
            }
            "network" => {
                check_sandbox_network_usage(x356, at357)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x356, at357)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x356, at357)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            _ => {
                return at357.fail("unknown field");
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
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "artifact_id" => {
                check_artifact_id(x359, at360)?;
            }
            "tenant_id" => {
                check_tenant_id(x359, at360)?;
            }
            "state" => {
                check_artifact_state(x359, at360)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x359, at360).is_ok())
                    + usize::from(x359.is_null());
                refuse(
                    matched != 1,
                    at360,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x359) || x359.is_null()),
                    at360,
                    "not integer or null",
                )?;
                refuse(below(x359, 1), at360, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x359) || x359.is_null()),
                    at360,
                    "not integer or null",
                )?;
                refuse(below(x359, 1), at360, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x359) || x359.is_null()),
                    at360,
                    "not integer or null",
                )?;
                refuse(below(x359, 1), at360, "below 1")?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 0), at360, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 0), at360, "below 0")?;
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
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "snapshots" => {
                refuse(!(x362.is_array()), at363, "not array")?;
                for (i, x364) in x362.as_array().into_iter().flatten().enumerate() {
                    let at365 = &At::Index(at363, i);
                    check_snapshot(x364, at365)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x362, at363)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_snapshot_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k366, x367) in v.as_object().into_iter().flatten() {
        let at368 = &At::Key(at, k366);
        match k366.as_str() {
            "publish" => {
                refuse(!(x367.is_boolean()), at368, "not boolean")?;
            }
            "memory_compression" => {
                check_memory_compression(x367, at368)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x367)), at368, "not integer")?;
                refuse(below(x367, 1), at368, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x367.is_boolean()), at368, "not boolean")?;
            }
            _ => {
                return at368.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_snapshot_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    for (k369, x370) in v.as_object().into_iter().flatten() {
        let at371 = &At::Key(at, k369);
        match k369.as_str() {
            "kind" => {
                refuse(!(x370.is_string()), at371, "not string")?;
                refuse(
                    !(matches!(x370.as_str(), Some("snapshot"))),
                    at371,
                    "not a value of the enumeration",
                )?;
            }
            "snapshot" => {
                check_artifact_id(x370, at371)?;
            }
            _ => {
                return at371.fail("unknown field");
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
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k372, x373) in v.as_object().into_iter().flatten() {
        let at374 = &At::Key(at, k372);
        match k372.as_str() {
            "artifact_id" => {
                check_artifact_id(x373, at374)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x373)), at374, "not integer")?;
                refuse(below(x373, 1), at374, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x373)), at374, "not integer")?;
                refuse(below(x373, 1), at374, "below 1")?;
            }
            "built_at_ms" => {
                refuse(!(is_integer(x373)), at374, "not integer")?;
                refuse(below(x373, 0), at374, "below 0")?;
            }
            "class" => {
                check_node_class(x373, at374)?;
            }
            "ready" => {
                refuse(!(x373.is_boolean()), at374, "not boolean")?;
            }
            "nodes" => {
                refuse(!(is_integer(x373)), at374, "not integer")?;
                refuse(below(x373, 0), at374, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_startup_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k375, x376) in v.as_object().into_iter().flatten() {
        let at377 = &At::Key(at, k375);
        match k375.as_str() {
            "kind" => {
                refuse(!(x376.is_string()), at377, "not string")?;
                refuse(
                    !(matches!(x376.as_str(), Some("startup"))),
                    at377,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at377.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k378, x379) in v.as_object().into_iter().flatten() {
        let at380 = &At::Key(at, k378);
        match k378.as_str() {
            "kind" => {
                refuse(!(x379.is_string()), at380, "not string")?;
                refuse(
                    !(matches!(x379.as_str(), Some("tcp"))),
                    at380,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x379)), at380, "not integer")?;
                refuse(below(x379, 1), at380, "below 1")?;
                refuse(above(x379, 65535), at380, "above 65535")?;
            }
            _ => {
                return at380.fail("unknown field");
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
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "owner" => {
                check_tenant_id(x382, at383)?;
            }
            "name" => {
                check_template_name(x382, at383)?;
            }
            "latest" => {
                check_template_version(x382, at383)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_coverage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    refuse(missing(v, "covered"), at, "missing field covered")?;
    for (k384, x385) in v.as_object().into_iter().flatten() {
        let at386 = &At::Key(at, k384);
        match k384.as_str() {
            "class" => {
                check_node_class(x385, at386)?;
            }
            "nodes" => {
                refuse(!(is_integer(x385)), at386, "not integer")?;
                refuse(below(x385, 1), at386, "below 1")?;
            }
            "covered" => {
                refuse(!(x385.is_boolean()), at386, "not boolean")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_disk_sectors(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "logical_sector_bytes"),
        at,
        "missing field logical_sector_bytes",
    )?;
    refuse(
        missing(v, "physical_sector_bytes"),
        at,
        "missing field physical_sector_bytes",
    )?;
    for (k387, x388) in v.as_object().into_iter().flatten() {
        let at389 = &At::Key(at, k387);
        match k387.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 1), at389, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 1), at389, "below 1")?;
            }
            _ => {
                return at389.fail("unknown field");
            }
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
    for (k390, x391) in v.as_object().into_iter().flatten() {
        let at392 = &At::Key(at, k390);
        match k390.as_str() {
            "level" => {
                let matched = usize::from(check_distribution_level(x391, at392).is_ok())
                    + usize::from(x391.is_null());
                refuse(
                    matched != 1,
                    at392,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x391.is_boolean()), at392, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x391.is_boolean()), at392, "not boolean")?;
            }
            "holders" => {
                refuse(!(x391.is_array()), at392, "not array")?;
                for (i, x393) in x391.as_array().into_iter().flatten().enumerate() {
                    let at394 = &At::Index(at392, i);
                    check_distribution_holders(x393, at394)?;
                }
            }
            "flat_disk_nodes" => {
                refuse(!(x391.is_array()), at392, "not array")?;
                for (i, x395) in x391.as_array().into_iter().flatten().enumerate() {
                    let at396 = &At::Index(at392, i);
                    refuse(!(x395.is_string()), at396, "not string")?;
                }
            }
            "flat_memory_nodes" => {
                refuse(!(x391.is_array()), at392, "not array")?;
                for (i, x397) in x391.as_array().into_iter().flatten().enumerate() {
                    let at398 = &At::Index(at392, i);
                    refuse(!(x397.is_string()), at398, "not string")?;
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
    for (k399, x400) in v.as_object().into_iter().flatten() {
        let at401 = &At::Key(at, k399);
        match k399.as_str() {
            "level" => {
                check_distribution_level(x400, at401)?;
            }
            "flat_disk" => {
                refuse(!(x400.is_boolean()), at401, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x400.is_boolean()), at401, "not boolean")?;
            }
            _ => {
                return at401.fail("unknown field");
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

fn check_template_firmware(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sha256"), at, "missing field sha256")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k402, x403) in v.as_object().into_iter().flatten() {
        let at404 = &At::Key(at, k402);
        match k402.as_str() {
            "sha256" => {
                refuse(!(x403.is_string()), at404, "not string")?;
                refuse(!fits(&RE_12, x403), at404, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x403)), at404, "not integer")?;
                refuse(below(x403, 1), at404, "below 1")?;
            }
            _ => {
                return at404.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_firmware_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "firmware"), at, "missing field firmware")?;
    refuse(
        missing(v, "firmware_state"),
        at,
        "missing field firmware_state",
    )?;
    refuse(missing(v, "disk"), at, "missing field disk")?;
    for (k405, x406) in v.as_object().into_iter().flatten() {
        let at407 = &At::Key(at, k405);
        match k405.as_str() {
            "kind" => {
                refuse(!(x406.is_string()), at407, "not string")?;
                refuse(
                    !(matches!(x406.as_str(), Some("uefi"))),
                    at407,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x406, at407)?;
            }
            "firmware_state" => {
                refuse(!(x406.is_string()), at407, "not string")?;
                refuse(
                    !(matches!(x406.as_str(), Some("volatile"))),
                    at407,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x406, at407)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x406, at407)?;
            }
            _ => {
                return at407.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_hook(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "action"), at, "missing field action")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "on_failure"), at, "missing field on_failure")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k408, x409) in v.as_object().into_iter().flatten() {
        let at410 = &At::Key(at, k408);
        match k408.as_str() {
            "action" => {
                check_template_hook_action(x409, at410)?;
            }
            "mode" => {
                check_template_hook_mode(x409, at410)?;
            }
            "on_failure" => {
                check_template_hook_failure(x409, at410)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x409)), at410, "not integer")?;
                refuse(below(x409, 100), at410, "below 100")?;
                refuse(above(x409, 600000), at410, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x409, at410)?;
            }
            _ => {
                return at410.fail("unknown field");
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
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "before_checkpoint" => {
                check_template_hook(x412, at413)?;
            }
            "after_restore" => {
                check_template_hook(x412, at413)?;
            }
            _ => {
                return at413.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "kind" => {
                refuse(!(x415.is_string()), at416, "not string")?;
                refuse(
                    !(matches!(x415.as_str(), Some("linux_kernel"))),
                    at416,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at416.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k417, x418) in v.as_object().into_iter().flatten() {
        let at419 = &At::Key(at, k417);
        match k417.as_str() {
            "templates" => {
                refuse(!(x418.is_array()), at419, "not array")?;
                for (i, x420) in x418.as_array().into_iter().flatten().enumerate() {
                    let at421 = &At::Index(at419, i);
                    check_template(x420, at421)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x418, at419)?;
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
    for (k422, x423) in v.as_object().into_iter().flatten() {
        let at424 = &At::Key(at, k422);
        match k422.as_str() {
            "probe" => {
                check_template_liveness_probe(x423, at424)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 1000), at424, "below 1000")?;
                refuse(above(x423, 600000), at424, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 100), at424, "below 100")?;
                refuse(above(x423, 60000), at424, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 1), at424, "below 1")?;
                refuse(above(x423, 100), at424, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 0), at424, "below 0")?;
                refuse(above(x423, 3600000), at424, "above 3600000")?;
            }
            _ => {
                return at424.fail("unknown field");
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
    for (k425, x426) in v.as_object().into_iter().flatten() {
        let at427 = &At::Key(at, k425);
        match k425.as_str() {
            "name" => {
                refuse(!(x426.is_string()), at427, "not string")?;
                refuse(chars_above(x426, 32), at427, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x426),
                    at427,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x426.is_string()), at427, "not string")?;
                refuse(chars_below(x426, 2), at427, "shorter than 2 characters")?;
                refuse(
                    chars_above(x426, 4096),
                    at427,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x426.is_string()), at427, "not string")?;
                refuse(chars_above(x426, 64), at427, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x426),
                    at427,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x426.is_string()), at427, "not string")?;
                refuse(chars_below(x426, 1), at427, "shorter than 1 characters")?;
                refuse(chars_above(x426, 256), at427, "longer than 256 characters")?;
            }
            "access" => {
                check_sandbox_mount_access(x426, at427)?;
            }
            "required" => {
                refuse(!(x426.is_boolean()), at427, "not boolean")?;
            }
            _ => {
                return at427.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_13, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
    )?;
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k428, x429) in v.as_object().into_iter().flatten() {
        let at430 = &At::Key(at, k428);
        match k428.as_str() {
            "os" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(
                    !(matches!(
                        x429.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at430,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(
                    !(matches!(x429.as_str(), Some("x86_64" | "aarch64"))),
                    at430,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at430.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "timeout_secs"), at, "missing field timeout_secs")?;
    for (k431, x432) in v.as_object().into_iter().flatten() {
        let at433 = &At::Key(at, k431);
        match k431.as_str() {
            "probe" => {
                check_readiness_probe(x432, at433)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x432)), at433, "not integer")?;
                refuse(below(x432, 100), at433, "below 100")?;
                refuse(above(x432, 60000), at433, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x432)), at433, "not integer")?;
                refuse(below(x432, 1), at433, "below 1")?;
                refuse(above(x432, 1800), at433, "above 1800")?;
            }
            _ => {
                return at433.fail("unknown field");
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
    refuse(missing(v, "chain"), at, "missing field chain")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k434, x435) in v.as_object().into_iter().flatten() {
        let at436 = &At::Key(at, k434);
        match k434.as_str() {
            "backend" => {
                check_backend(x435, at436)?;
            }
            "manifest_digest" => {
                check_digest(x435, at436)?;
            }
            "manifest" => {
                refuse(!(x435.is_object()), at436, "not object")?;
            }
            "chain" => {
                refuse(!(x435.is_string()), at436, "not string")?;
                refuse(chars_below(x435, 2), at436, "shorter than 2 characters")?;
                refuse(
                    chars_above(x435, 1048576),
                    at436,
                    "longer than 1048576 characters",
                )?;
            }
            "lower_manifests" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 5), at436, "more than 5 items")?;
                for (i, x437) in x435.as_array().into_iter().flatten().enumerate() {
                    let at438 = &At::Index(at436, i);
                    refuse(!(x437.is_object()), at438, "not object")?;
                }
            }
            "origin" => {
                check_origin_id(x435, at436)?;
            }
            "root" => {
                check_object_copy(x435, at436)?;
            }
            "copies" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 4096), at436, "more than 4096 items")?;
                for (i, x439) in x435.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at436, i);
                    check_object_copy(x439, at440)?;
                }
            }
            "start" => {
                check_template_start(x435, at436)?;
            }
            "mount_slots" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 16), at436, "more than 16 items")?;
                for (i, x441) in x435.as_array().into_iter().flatten().enumerate() {
                    let at442 = &At::Index(at436, i);
                    check_template_mount_slot(x441, at442)?;
                }
            }
            "published" => {
                refuse(!(x435.is_boolean()), at436, "not boolean")?;
            }
            "grants" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 1024), at436, "more than 1024 items")?;
                refuse(!unique(x435), at436, "items repeat")?;
                for (i, x443) in x435.as_array().into_iter().flatten().enumerate() {
                    let at444 = &At::Index(at436, i);
                    check_tenant_id(x443, at444)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x435, at436)?;
            }
            _ => {
                return at436.fail("unknown field");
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

fn check_template_runtime(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "platform"), at, "missing field platform")?;
    refuse(missing(v, "boot"), at, "missing field boot")?;
    for (k445, x446) in v.as_object().into_iter().flatten() {
        let at447 = &At::Key(at, k445);
        match k445.as_str() {
            "platform" => {
                check_template_platform(x446, at447)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x446, at447).is_ok())
                    + usize::from(check_template_firmware_boot(x446, at447).is_ok());
                refuse(
                    matched != 1,
                    at447,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at447.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k448, x449) in v.as_object().into_iter().flatten() {
        let at450 = &At::Key(at, k448);
        match k448.as_str() {
            "cpu_mitigations" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            _ => {
                return at450.fail("unknown field");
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
    for (k451, x452) in v.as_object().into_iter().flatten() {
        let at453 = &At::Key(at, k451);
        match k451.as_str() {
            "stop" => {
                check_application_stop(x452, at453)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x452)), at453, "not integer")?;
                refuse(below(x452, 0), at453, "below 0")?;
                refuse(above(x452, 4294967294), at453, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x452.is_array()), at453, "not array")?;
                refuse(items_below(x452, 1), at453, "fewer than 1 items")?;
                refuse(items_above(x452, 256), at453, "more than 256 items")?;
                for (i, x454) in x452.as_array().into_iter().flatten().enumerate() {
                    let at455 = &At::Index(at453, i);
                    refuse(!(x454.is_string()), at455, "not string")?;
                    refuse(chars_below(x454, 1), at455, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x454, 4096),
                        at455,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x452.is_object()), at453, "not object")?;
                refuse(fields_above(x452, 128), at453, "more than 128 fields")?;
                for (k456, x457) in x452.as_object().into_iter().flatten() {
                    let at458 = &At::Key(at453, k456);
                    refuse(!(x457.is_string()), at458, "not string")?;
                    refuse(
                        chars_above(x457, 32768),
                        at458,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x452, at453).is_ok())
                    + usize::from(x452.is_null());
                refuse(
                    matched != 1,
                    at453,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x452, at453).is_ok())
                    + usize::from(x452.is_null());
                refuse(
                    matched != 1,
                    at453,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x452, at453)?;
            }
            "liveness" => {
                check_template_liveness(x452, at453)?;
            }
            "restart" => {
                check_template_restart(x452, at453)?;
            }
            "envd" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x452, at453)?;
            }
            "disk_atime" => {
                check_disk_atime(x452, at453)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x452)), at453, "not integer")?;
                refuse(below(x452, 1), at453, "below 1")?;
                refuse(above(x452, 1048576), at453, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x452, at453)?;
            }
            _ => {
                return at453.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k459, x460) in v.as_object().into_iter().flatten() {
        let at461 = &At::Key(at, k459);
        match k459.as_str() {
            "version" => {
                refuse(!(is_integer(x460)), at461, "not integer")?;
                refuse(below(x460, 1), at461, "below 1")?;
                refuse(above(x460, 4294967295), at461, "above 4294967295")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x460)), at461, "not integer")?;
                refuse(below(x460, 1), at461, "below 1")?;
                refuse(above(x460, 32), at461, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x460)), at461, "not integer")?;
                refuse(below(x460, 1), at461, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x460, at461)?;
            }
            "node_class" => {
                check_node_class(x460, at461)?;
            }
            "memory_compression" => {
                check_memory_compression(x460, at461)?;
            }
            "hydrate" => {
                refuse(!(x460.is_boolean()), at461, "not boolean")?;
            }
            _ => {
                return at461.fail("unknown field");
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
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    for (k462, x463) in v.as_object().into_iter().flatten() {
        let at464 = &At::Key(at, k462);
        match k462.as_str() {
            "owner" => {
                check_tenant_id(x463, at464)?;
            }
            "name" => {
                check_template_name(x463, at464)?;
            }
            "version" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 1), at464, "below 1")?;
                refuse(above(x463, 4294967295), at464, "above 4294967295")?;
            }
            "backend" => {
                check_backend(x463, at464)?;
            }
            "manifest_digest" => {
                check_digest(x463, at464)?;
            }
            "origin" => {
                check_origin_id(x463, at464)?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x463, at464).is_ok())
                    + usize::from(x463.is_null());
                refuse(
                    matched != 1,
                    at464,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mount_slots" => {
                refuse(!(x463.is_array()), at464, "not array")?;
                refuse(items_above(x463, 16), at464, "more than 16 items")?;
                for (i, x465) in x463.as_array().into_iter().flatten().enumerate() {
                    let at466 = &At::Index(at464, i);
                    check_template_mount_slot(x465, at466)?;
                }
            }
            "tools_release" => {
                let matched = usize::from(check_tools_release_name(x463, at464).is_ok())
                    + usize::from(x463.is_null());
                refuse(
                    matched != 1,
                    at464,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "published" => {
                refuse(!(x463.is_boolean()), at464, "not boolean")?;
            }
            "startups" => {
                refuse(!(x463.is_array()), at464, "not array")?;
                refuse(items_above(x463, 8), at464, "more than 8 items")?;
                for (i, x467) in x463.as_array().into_iter().flatten().enumerate() {
                    let at468 = &At::Index(at464, i);
                    check_startup_checkpoint(x467, at468)?;
                }
            }
            "coverage" => {
                refuse(!(x463.is_array()), at464, "not array")?;
                for (i, x469) in x463.as_array().into_iter().flatten().enumerate() {
                    let at470 = &At::Index(at464, i);
                    check_template_coverage(x469, at470)?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 0), at464, "below 0")?;
            }
            "runtime" => {
                check_template_runtime(x463, at464)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 0), at464, "below 0")?;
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
    for (k471, x472) in v.as_object().into_iter().flatten() {
        let at473 = &At::Key(at, k471);
        match k471.as_str() {
            "versions" => {
                refuse(!(x472.is_array()), at473, "not array")?;
                for (i, x474) in x472.as_array().into_iter().flatten().enumerate() {
                    let at475 = &At::Index(at473, i);
                    check_template_version(x474, at475)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x472, at473)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k476, x477) in v.as_object().into_iter().flatten() {
        let at478 = &At::Key(at, k476);
        match k476.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x477)), at478, "not integer")?;
                refuse(below(x477, 1), at478, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x477)), at478, "not integer")?;
                refuse(below(x477, 1), at478, "below 1")?;
            }
            _ => {
                return at478.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 8), at, "shorter than 8 characters")?;
    refuse(chars_above(v, 8), at, "longer than 8 characters")?;
    refuse(!fits(&RE_14, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_token_rate(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "burst_secs"), at, "missing field burst_secs")?;
    for (k479, x480) in v.as_object().into_iter().flatten() {
        let at481 = &At::Key(at, k479);
        match k479.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x480) || x480.is_null()),
                    at481,
                    "not integer or null",
                )?;
                refuse(below(x480, 1), at481, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x480) || x480.is_null()),
                    at481,
                    "not integer or null",
                )?;
                refuse(below(x480, 1), at481, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x480)), at481, "not integer")?;
                refuse(below(x480, 1), at481, "below 1")?;
                refuse(above(x480, 3600), at481, "above 3600")?;
            }
            _ => {
                return at481.fail("unknown field");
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
    for (k482, x483) in v.as_object().into_iter().flatten() {
        let at484 = &At::Key(at, k482);
        match k482.as_str() {
            "toolkit_id" => {
                check_artifact_id(x483, at484)?;
            }
            "state" => {
                check_toolkit_state(x483, at484)?;
            }
            "digest" => {
                check_image_digest(x483, at484)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x483)), at484, "not integer")?;
                refuse(below(x483, 1), at484, "below 1")?;
            }
            "pushed" => {
                refuse(!(x483.is_boolean()), at484, "not boolean")?;
            }
            "description" => {
                refuse(!(x483.is_string()), at484, "not string")?;
                refuse(
                    chars_above(x483, 1024),
                    at484,
                    "longer than 1024 characters",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x483)), at484, "not integer")?;
                refuse(below(x483, 0), at484, "below 0")?;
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
    for (k485, x486) in v.as_object().into_iter().flatten() {
        let at487 = &At::Key(at, k485);
        match k485.as_str() {
            "toolkit" => {
                check_toolkit(x486, at487)?;
            }
            "operation" => {
                check_operation(x486, at487)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k488, x489) in v.as_object().into_iter().flatten() {
        let at490 = &At::Key(at, k488);
        match k488.as_str() {
            "pushed" => {
                refuse(!(x489.is_boolean()), at490, "not boolean")?;
            }
            _ => {
                return at490.fail("unknown field");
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
    for (k491, x492) in v.as_object().into_iter().flatten() {
        let at493 = &At::Key(at, k491);
        match k491.as_str() {
            "toolkits" => {
                refuse(!(x492.is_array()), at493, "not array")?;
                for (i, x494) in x492.as_array().into_iter().flatten().enumerate() {
                    let at495 = &At::Index(at493, i);
                    check_toolkit(x494, at495)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x492, at493)?;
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
    for (k496, x497) in v.as_object().into_iter().flatten() {
        let at498 = &At::Key(at, k496);
        match k496.as_str() {
            "toolkit" => {
                check_artifact_id(x497, at498)?;
            }
            "path" => {
                refuse(!(x497.is_string()), at498, "not string")?;
                refuse(chars_below(x497, 2), at498, "shorter than 2 characters")?;
                refuse(
                    chars_above(x497, 4096),
                    at498,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_mount_mode(x497, at498)?;
            }
            _ => {
                return at498.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k499, x500) in v.as_object().into_iter().flatten() {
        let at501 = &At::Key(at, k499);
        match k499.as_str() {
            "uid" => {
                refuse(!(is_integer(x500)), at501, "not integer")?;
                refuse(below(x500, 0), at501, "below 0")?;
                refuse(above(x500, 4294967294), at501, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x500)), at501, "not integer")?;
                refuse(below(x500, 0), at501, "below 0")?;
                refuse(above(x500, 4294967294), at501, "above 4294967294")?;
            }
            _ => {
                return at501.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    for (k502, x503) in v.as_object().into_iter().flatten() {
        let at504 = &At::Key(at, k502);
        match k502.as_str() {
            "source" => {
                check_toolkit_source(x503, at504)?;
            }
            "format" => {
                check_toolkit_format(x503, at504)?;
            }
            "extract" => {
                refuse(!(x503.is_boolean()), at504, "not boolean")?;
            }
            "owner" => {
                check_toolkit_owner(x503, at504)?;
            }
            "pushed" => {
                refuse(!(x503.is_boolean()), at504, "not boolean")?;
            }
            "description" => {
                refuse(!(x503.is_string()), at504, "not string")?;
                refuse(
                    chars_above(x503, 1024),
                    at504,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at504.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k505, x506) in v.as_object().into_iter().flatten() {
        let at507 = &At::Key(at, k505);
        match k505.as_str() {
            "url" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(chars_below(x506, 8), at507, "shorter than 8 characters")?;
                refuse(
                    chars_above(x506, 4096),
                    at507,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(chars_below(x506, 8), at507, "shorter than 8 characters")?;
                refuse(
                    chars_above(x506, 1024),
                    at507,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(chars_below(x506, 1), at507, "shorter than 1 characters")?;
                refuse(chars_above(x506, 64), at507, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(chars_below(x506, 1), at507, "shorter than 1 characters")?;
                refuse(chars_above(x506, 256), at507, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(chars_below(x506, 1), at507, "shorter than 1 characters")?;
                refuse(
                    chars_above(x506, 1024),
                    at507,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(chars_below(x506, 1), at507, "shorter than 1 characters")?;
                refuse(
                    chars_above(x506, 4096),
                    at507,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at507.fail("unknown field");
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
        !fits(&RE_15, v),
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
    for (k508, x509) in v.as_object().into_iter().flatten() {
        let at510 = &At::Key(at, k508);
        match k508.as_str() {
            "expected_epoch" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(!fits(&RE_2, x509), at510, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x509)), at510, "not integer")?;
                refuse(below(x509, 0), at510, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x509, at510)?;
            }
            "env" => {
                check_env(x509, at510)?;
            }
            "remove" => {
                refuse(!(x509.is_array()), at510, "not array")?;
                refuse(items_above(x509, 128), at510, "more than 128 items")?;
                refuse(!unique(x509), at510, "items repeat")?;
                for (i, x511) in x509.as_array().into_iter().flatten().enumerate() {
                    let at512 = &At::Index(at510, i);
                    refuse(!(x511.is_string()), at512, "not string")?;
                    refuse(chars_above(x511, 256), at512, "longer than 256 characters")?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x509)), at510, "not integer")?;
                refuse(below(x509, 0), at510, "below 0")?;
                refuse(above(x509, 4294967294), at510, "above 4294967294")?;
            }
            _ => {
                return at510.fail("unknown field");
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
    for (k513, x514) in v.as_object().into_iter().flatten() {
        let at515 = &At::Key(at, k513);
        match k513.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x514)), at515, "not integer")?;
                refuse(below(x514, 1), at515, "below 1")?;
            }
            "policy" => {
                check_network_policy_selection(x514, at515)?;
            }
            _ => {
                return at515.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k516, x517) in v.as_object().into_iter().flatten() {
        let at518 = &At::Key(at, k516);
        match k516.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 1), at518, "below 1")?;
                refuse(above(x517, 32), at518, "above 32")?;
            }
            _ => {
                return at518.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_virtualization(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("hardware" | "pvm"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "at"), at, "missing field at")?;
    for (k519, x520) in v.as_object().into_iter().flatten() {
        let at521 = &At::Key(at, k519);
        match k519.as_str() {
            "reason" => {
                refuse(!(x520.is_string()), at521, "not string")?;
                refuse(
                    !(matches!(
                        x520.as_str(),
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
                    at521,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x520.is_string()), at521, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x520)), at521, "not integer")?;
            }
            _ => {
                return at521.fail("unknown field");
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
    for (k522, x523) in v.as_object().into_iter().flatten() {
        let at524 = &At::Key(at, k522);
        match k522.as_str() {
            "profile_id" => {
                check_warm_profile_id(x523, at524)?;
            }
            "source" => {
                check_warm_source(x523, at524)?;
            }
            "count" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 1), at524, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_network_input(x523, at524).is_ok())
                    + usize::from(x523.is_null());
                refuse(
                    matched != 1,
                    at524,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "creating" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "frozen_ready" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "frozen_creating" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x523, at524).is_ok())
                    + usize::from(x523.is_null());
                refuse(
                    matched != 1,
                    at524,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_warm_profile_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_16, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,62}$",
    )?;
    Ok(())
}

fn check_warm_profile_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "profiles"), at, "missing field profiles")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k525, x526) in v.as_object().into_iter().flatten() {
        let at527 = &At::Key(at, k525);
        match k525.as_str() {
            "profiles" => {
                refuse(!(x526.is_array()), at527, "not array")?;
                for (i, x528) in x526.as_array().into_iter().flatten().enumerate() {
                    let at529 = &At::Index(at527, i);
                    check_warm_profile(x528, at529)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x526, at527)?;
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
    for (k530, x531) in v.as_object().into_iter().flatten() {
        let at532 = &At::Key(at, k530);
        match k530.as_str() {
            "source" => {
                check_warm_source(x531, at532)?;
            }
            "count" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 1), at532, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "network" => {
                check_network_input(x531, at532)?;
            }
            _ => {
                return at532.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k533, x534) in v.as_object().into_iter().flatten() {
        let at535 = &At::Key(at, k533);
        match k533.as_str() {
            "kind" => {
                refuse(!(x534.is_string()), at535, "not string")?;
                refuse(
                    !(matches!(x534.as_str(), Some("restore"))),
                    at535,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x534.is_string()), at535, "not string")?;
                refuse(chars_below(x534, 1), at535, "shorter than 1 characters")?;
                refuse(chars_above(x534, 256), at535, "longer than 256 characters")?;
            }
            _ => {
                return at535.fail("unknown field");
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

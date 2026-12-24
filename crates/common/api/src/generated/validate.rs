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
                refuse(!(is_integer(x32)), at33, "not integer")?;
                refuse(below(x32, 0), at33, "below 0")?;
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
    for (k34, x35) in v.as_object().into_iter().flatten() {
        let at36 = &At::Key(at, k34);
        match k34.as_str() {
            "egress_mode" => {
                check_egress_mode(x35, at36)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 1), at36, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x35, at36)?;
            }
            "policy_digest" => {
                check_digest(x35, at36)?;
            }
            "policy" => {
                check_network_policy_selection(x35, at36)?;
            }
            "dns" => {
                check_network_dns(x35, at36)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 1), at36, "below 1")?;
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
    for (k37, x38) in v.as_object().into_iter().flatten() {
        let at39 = &At::Key(at, k37);
        refuse(!(x38.is_string()), at39, "not string")?;
        refuse(
            chars_above(x38, 32768),
            at39,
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
    for (k40, x41) in v.as_object().into_iter().flatten() {
        let at42 = &At::Key(at, k40);
        match k40.as_str() {
            "epoch" => {
                refuse(!(x41.is_string()), at42, "not string")?;
                refuse(!fits(&RE_2, x41), at42, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x41)), at42, "not integer")?;
                refuse(below(x41, 0), at42, "below 0")?;
            }
            "names" => {
                refuse(!(x41.is_array()), at42, "not array")?;
                refuse(items_above(x41, 128), at42, "more than 128 items")?;
                for (i, x43) in x41.as_array().into_iter().flatten().enumerate() {
                    let at44 = &At::Index(at42, i);
                    refuse(!(x43.is_string()), at44, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x41.is_boolean()), at42, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x41.is_boolean()), at42, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x41.is_boolean()), at42, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x41.is_string()), at42, "not string")?;
                refuse(!fits(&RE_2, x41), at42, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x41.is_string()), at42, "not string")?;
                refuse(chars_above(x41, 4096), at42, "longer than 4096 characters")?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x41)), at42, "not integer")?;
                refuse(below(x41, 0), at42, "below 0")?;
                refuse(above(x41, 4294967294), at42, "above 4294967294")?;
            }
            _ => {
                return at42.fail("unknown field");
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
    for (k45, x46) in v.as_object().into_iter().flatten() {
        let at47 = &At::Key(at, k45);
        match k45.as_str() {
            "code" => {
                check_error_code(x46, at47)?;
            }
            "message" => {
                refuse(!(x46.is_string()), at47, "not string")?;
            }
            "retryable" => {
                refuse(!(x46.is_boolean()), at47, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x46.is_string()), at47, "not string")?;
                refuse(!fits(&RE_2, x46), at47, "does not match ^[0-9a-f]{32}$")?;
            }
            "sandbox_ids" => {
                refuse(!(x46.is_array()), at47, "not array")?;
                for (i, x48) in x46.as_array().into_iter().flatten().enumerate() {
                    let at49 = &At::Index(at47, i);
                    check_sandbox_id(x48, at49)?;
                }
            }
            "retry_after_ms" => {
                refuse(!(is_integer(x46)), at47, "not integer")?;
                refuse(below(x46, 0), at47, "below 0")?;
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
    for (k50, x51) in v.as_object().into_iter().flatten() {
        let at52 = &At::Key(at, k50);
        match k50.as_str() {
            "kind" => {
                refuse(!(x51.is_string()), at52, "not string")?;
                refuse(
                    !(matches!(x51.as_str(), Some("exec"))),
                    at52,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x51.is_array()), at52, "not array")?;
                refuse(items_below(x51, 1), at52, "fewer than 1 items")?;
                refuse(items_above(x51, 256), at52, "more than 256 items")?;
                for (i, x53) in x51.as_array().into_iter().flatten().enumerate() {
                    let at54 = &At::Index(at52, i);
                    refuse(!(x53.is_string()), at54, "not string")?;
                    refuse(chars_below(x53, 1), at54, "shorter than 1 characters")?;
                    refuse(chars_above(x53, 4096), at54, "longer than 4096 characters")?;
                }
            }
            _ => {
                return at52.fail("unknown field");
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
    for (k55, x56) in v.as_object().into_iter().flatten() {
        let at57 = &At::Key(at, k55);
        match k55.as_str() {
            "toolkit" => {
                check_artifact_id(x56, at57)?;
            }
            "name" => {
                refuse(!(x56.is_string()), at57, "not string")?;
                refuse(
                    !fits(&RE_3, x56),
                    at57,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_image_digest(x56, at57)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x56)), at57, "not integer")?;
                refuse(below(x56, 1), at57, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x56)), at57, "not integer")?;
                refuse(below(x56, 0), at57, "below 0")?;
                refuse(above(x56, 23), at57, "above 23")?;
            }
            _ => {
                return at57.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_export_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "as"), at, "missing field as")?;
    for (k58, x59) in v.as_object().into_iter().flatten() {
        let at60 = &At::Key(at, k58);
        match k58.as_str() {
            "toolkit" => {
                check_artifact_id(x59, at60)?;
            }
            "as" => {
                refuse(!(x59.is_string()), at60, "not string")?;
                refuse(
                    !fits(&RE_3, x59),
                    at60,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            _ => {
                return at60.fail("unknown field");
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
    for (k61, x62) in v.as_object().into_iter().flatten() {
        let at63 = &At::Key(at, k61);
        match k61.as_str() {
            "code" => {
                check_error_code(x62, at63)?;
            }
            "retryable" => {
                refuse(!(x62.is_boolean()), at63, "not boolean")?;
            }
            "count" => {
                refuse(!(is_integer(x62)), at63, "not integer")?;
                refuse(below(x62, 1), at63, "below 1")?;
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
    for (k64, x65) in v.as_object().into_iter().flatten() {
        let at66 = &At::Key(at, k64);
        match k64.as_str() {
            "requested" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
                refuse(below(x65, 1), at66, "below 1")?;
            }
            "ready" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
                refuse(below(x65, 0), at66, "below 0")?;
            }
            "failed" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
                refuse(below(x65, 0), at66, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
                refuse(below(x65, 0), at66, "below 0")?;
            }
            "ready_nodes" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
                refuse(below(x65, 0), at66, "below 0")?;
            }
            "max_ready_per_node" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
                refuse(below(x65, 0), at66, "below 0")?;
            }
            "failures" => {
                refuse(!(x65.is_array()), at66, "not array")?;
                for (i, x67) in x65.as_array().into_iter().flatten().enumerate() {
                    let at68 = &At::Index(at66, i);
                    check_fork_failure(x67, at68)?;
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
    for (k69, x70) in v.as_object().into_iter().flatten() {
        let at71 = &At::Key(at, k69);
        match k69.as_str() {
            "count" => {
                refuse(!(is_integer(x70)), at71, "not integer")?;
                refuse(below(x70, 1), at71, "below 1")?;
            }
            "labels" => {
                check_labels(x70, at71)?;
            }
            "publish" => {
                refuse(!(x70.is_boolean()), at71, "not boolean")?;
            }
            "spread" => {
                check_fork_spread(x70, at71)?;
            }
            "memory_compression" => {
                check_memory_compression(x70, at71)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x70, at71)?;
            }
            "root" => {
                check_rootfs_realizations(x70, at71)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x70)), at71, "not integer")?;
                refuse(below(x70, 1), at71, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x70.is_boolean()), at71, "not boolean")?;
            }
            _ => {
                return at71.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_fork_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    for (k72, x73) in v.as_object().into_iter().flatten() {
        let at74 = &At::Key(at, k72);
        match k72.as_str() {
            "operation_id" => {
                check_operation_id(x73, at74)?;
            }
            "sandboxes" => {
                refuse(!(x73.is_array()), at74, "not array")?;
                for (i, x75) in x73.as_array().into_iter().flatten().enumerate() {
                    let at76 = &At::Index(at74, i);
                    check_sandbox(x75, at76)?;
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
    for (k77, x78) in v.as_object().into_iter().flatten() {
        let at79 = &At::Key(at, k77);
        match k77.as_str() {
            "max_per_node" => {
                refuse(!(is_integer(x78)), at79, "not integer")?;
                refuse(below(x78, 1), at79, "below 1")?;
            }
            "when_unsatisfiable" => {
                refuse(!(x78.is_string()), at79, "not string")?;
                refuse(
                    !(matches!(x78.as_str(), Some("reject" | "relax"))),
                    at79,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at79.fail("unknown field");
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
    for (k80, x81) in v.as_object().into_iter().flatten() {
        let at82 = &At::Key(at, k80);
        match k80.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
                refuse(above(x81, 1000), at82, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
                refuse(above(x81, 1000), at82, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 0), at82, "below 0")?;
                refuse(above(x81, 1000), at82, "above 1000")?;
            }
            _ => {
                return at82.fail("unknown field");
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
    for (k83, x84) in v.as_object().into_iter().flatten() {
        let at85 = &At::Key(at, k83);
        match k83.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
            }
            "rescued" => {
                refuse(!(x84.is_boolean()), at85, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x84.is_boolean()), at85, "not boolean")?;
            }
            _ => {
                return at85.fail("unknown field");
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
    for (k86, x87) in v.as_object().into_iter().flatten() {
        let at88 = &At::Key(at, k86);
        match k86.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            _ => {
                return at88.fail("unknown field");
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
    for (k89, x90) in v.as_object().into_iter().flatten() {
        let at91 = &At::Key(at, k89);
        match k89.as_str() {
            "pid" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 1), at91, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "state" => {
                refuse(!(x90.is_string()), at91, "not string")?;
                refuse(chars_above(x90, 1), at91, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x90.is_string()), at91, "not string")?;
                refuse(chars_above(x90, 64), at91, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, -1000), at91, "below -1000")?;
                refuse(above(x90, 1000), at91, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x90.is_string()), at91, "not string")?;
                refuse(chars_above(x90, 256), at91, "longer than 256 characters")?;
            }
            _ => {
                return at91.fail("unknown field");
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
    for (k92, x93) in v.as_object().into_iter().flatten() {
        let at94 = &At::Key(at, k92);
        match k92.as_str() {
            "seq" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "trigger" => {
                refuse(!(x93.is_string()), at94, "not string")?;
                refuse(
                    !(matches!(x93.as_str(), Some("timer" | "event"))),
                    at94,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "truncated" => {
                refuse(!(x93.is_boolean()), at94, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x93, at94)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x93, at94)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x93, at94)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x93, at94)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "top" => {
                refuse(!(x93.is_array()), at94, "not array")?;
                refuse(items_above(x93, 64), at94, "more than 64 items")?;
                for (i, x95) in x93.as_array().into_iter().flatten().enumerate() {
                    let at96 = &At::Index(at94, i);
                    check_guest_diagnostic_process(x95, at96)?;
                }
            }
            "kills" => {
                refuse(!(x93.is_array()), at94, "not array")?;
                refuse(items_above(x93, 32), at94, "more than 32 items")?;
                for (i, x97) in x93.as_array().into_iter().flatten().enumerate() {
                    let at98 = &At::Index(at94, i);
                    check_guest_oom_kill(x97, at98)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x93.is_array()), at94, "not array")?;
                refuse(items_above(x93, 32), at94, "more than 32 items")?;
                for (i, x99) in x93.as_array().into_iter().flatten().enumerate() {
                    let at100 = &At::Index(at94, i);
                    refuse(!(x99.is_string()), at100, "not string")?;
                    refuse(chars_above(x99, 256), at100, "longer than 256 characters")?;
                }
            }
            _ => {
                return at94.fail("unknown field");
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
    for (k101, x102) in v.as_object().into_iter().flatten() {
        let at103 = &At::Key(at, k101);
        match k101.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 0), at103, "below 0")?;
            }
            "oom_kills" => {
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

fn check_guest_hook_run(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k104, x105) in v.as_object().into_iter().flatten() {
        let at106 = &At::Key(at, k104);
        match k104.as_str() {
            "point" => {
                refuse(!(x105.is_string()), at106, "not string")?;
                refuse(
                    !(matches!(x105.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at106,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x105.is_string()), at106, "not string")?;
                refuse(
                    !(matches!(
                        x105.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at106,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x105.is_string()), at106, "not string")?;
                refuse(
                    !(matches!(
                        x105.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at106,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            _ => {
                return at106.fail("unknown field");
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
    for (k107, x108) in v.as_object().into_iter().flatten() {
        let at109 = &At::Key(at, k107);
        match k107.as_str() {
            "pid" => {
                refuse(!(is_integer(x108)), at109, "not integer")?;
                refuse(below(x108, 1), at109, "below 1")?;
            }
            "process" => {
                refuse(!(x108.is_string()), at109, "not string")?;
                refuse(chars_above(x108, 64), at109, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x108)), at109, "not integer")?;
                refuse(below(x108, 0), at109, "below 0")?;
            }
            "scope" => {
                refuse(!(x108.is_string()), at109, "not string")?;
                refuse(
                    !(matches!(x108.as_str(), Some("cgroup" | "guest" | "early"))),
                    at109,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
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
    for (k110, x111) in v.as_object().into_iter().flatten() {
        let at112 = &At::Key(at, k110);
        match k110.as_str() {
            "name" => {
                refuse(!(x111.is_string()), at112, "not string")?;
                refuse(chars_below(x111, 1), at112, "shorter than 1 characters")?;
                refuse(chars_above(x111, 128), at112, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x111.is_boolean()), at112, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x111)), at112, "not integer")?;
                refuse(below(x111, 0), at112, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x111)), at112, "not integer")?;
                refuse(below(x111, 0), at112, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x111, at112)?;
            }
            _ => {
                return at112.fail("unknown field");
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
    for (k113, x114) in v.as_object().into_iter().flatten() {
        let at115 = &At::Key(at, k113);
        match k113.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x114)), at115, "not integer")?;
                refuse(below(x114, -1), at115, "below -1")?;
                refuse(above(x114, 255), at115, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x114.is_boolean()), at115, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x114.is_boolean()), at115, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x114)), at115, "not integer")?;
                refuse(below(x114, 0), at115, "below 0")?;
            }
            _ => {
                return at115.fail("unknown field");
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
    for (k116, x117) in v.as_object().into_iter().flatten() {
        let at118 = &At::Key(at, k116);
        match k116.as_str() {
            "kind" => {
                refuse(!(x117.is_string()), at118, "not string")?;
                refuse(
                    !(matches!(x117.as_str(), Some("http"))),
                    at118,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x117)), at118, "not integer")?;
                refuse(below(x117, 1), at118, "below 1")?;
                refuse(above(x117, 65535), at118, "above 65535")?;
            }
            "path" => {
                refuse(!(x117.is_string()), at118, "not string")?;
                refuse(
                    chars_above(x117, 2048),
                    at118,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_4, x117), at118, "does not match ^/")?;
            }
            _ => {
                return at118.fail("unknown field");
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
    for (k119, x120) in v.as_object().into_iter().flatten() {
        let at121 = &At::Key(at, k119);
        match k119.as_str() {
            "ticket" => {
                refuse(!(x120.is_string()), at121, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x120)), at121, "not integer")?;
                refuse(below(x120, 0), at121, "below 0")?;
            }
            "url" => {
                refuse(!(x120.is_string()), at121, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_ingress_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k122, x123) in v.as_object().into_iter().flatten() {
        let at124 = &At::Key(at, k122);
        match k122.as_str() {
            "port" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 1), at124, "below 1")?;
                refuse(above(x123, 65535), at124, "above 65535")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 1), at124, "below 1")?;
                refuse(above(x123, 86400), at124, "above 86400")?;
            }
            _ => {
                return at124.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k125, x126) in v.as_object().into_iter().flatten() {
        let at127 = &At::Key(at, k125);
        refuse(!(x126.is_string()), at127, "not string")?;
        refuse(
            chars_above(x126, 4096),
            at127,
            "longer than 4096 characters",
        )?;
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k128, x129) in v.as_object().into_iter().flatten() {
        let at130 = &At::Key(at, k128);
        match k128.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x129) || x129.is_null()),
                    at130,
                    "not integer or null",
                )?;
                refuse(below(x129, 1), at130, "below 1")?;
                refuse(above(x129, 604800), at130, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x129, at130)?;
            }
            "auto_resume" => {
                refuse(!(x129.is_boolean()), at130, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x129, at130)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
                refuse(above(x129, 604800), at130, "above 604800")?;
            }
            _ => {
                return at130.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k131, x132) in v.as_object().into_iter().flatten() {
        let at133 = &At::Key(at, k131);
        match k131.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 1), at133, "below 1")?;
                refuse(above(x132, 604800), at133, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x132, at133)?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x132, at133)?;
            }
            "auto_resume" => {
                refuse(!(x132.is_boolean()), at133, "not boolean")?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 0), at133, "below 0")?;
                refuse(above(x132, 604800), at133, "above 604800")?;
            }
            _ => {
                return at133.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_limits_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k134, x135) in v.as_object().into_iter().flatten() {
        let at136 = &At::Key(at, k134);
        match k134.as_str() {
            "disk" => {
                check_rate_request(x135, at136)?;
            }
            "egress" => {
                check_rate_request(x135, at136)?;
            }
            _ => {
                return at136.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k137, x138) in v.as_object().into_iter().flatten() {
        let at139 = &At::Key(at, k137);
        match k137.as_str() {
            "delivery" => {
                check_live_fs_delivery(x138, at139)?;
            }
            "capture" => {
                check_live_fs_capture(x138, at139)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x138)), at139, "not integer")?;
                refuse(below(x138, 1), at139, "below 1")?;
                refuse(above(x138, 600000), at139, "above 600000")?;
            }
            _ => {
                return at139.fail("unknown field");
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
    for (k140, x141) in v.as_object().into_iter().flatten() {
        let at142 = &At::Key(at, k140);
        match k140.as_str() {
            "kind" => {
                refuse(!(x141.is_string()), at142, "not string")?;
                refuse(
                    !(matches!(x141.as_str(), Some("local_only"))),
                    at142,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at142.fail("unknown field");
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
    for (k143, x144) in v.as_object().into_iter().flatten() {
        let at145 = &At::Key(at, k143);
        match k143.as_str() {
            "mode" => {
                check_mem_resize_mode(x144, at145)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 1), at145, "below 1")?;
            }
            _ => {
                return at145.fail("unknown field");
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
    for (k146, x147) in v.as_object().into_iter().flatten() {
        let at148 = &At::Key(at, k146);
        match k146.as_str() {
            "mode" => {
                check_mount_dax_mode(x147, at148)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x147)), at148, "not integer")?;
                refuse(below(x147, 2), at148, "below 2")?;
                refuse(above(x147, 1048576), at148, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x147.is_boolean()), at148, "not boolean")?;
            }
            _ => {
                return at148.fail("unknown field");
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
    for (k149, x150) in v.as_object().into_iter().flatten() {
        let at151 = &At::Key(at, k149);
        match k149.as_str() {
            "name" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_above(x150, 32), at151, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x150),
                    at151,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_below(x150, 2), at151, "shorter than 2 characters")?;
                refuse(
                    chars_above(x150, 4096),
                    at151,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_mount_source(x150, at151)?;
            }
            "snapshot_policy" => {
                check_mount_snapshot_policy(x150, at151)?;
            }
            "device_profile" => {
                check_mount_device_profile(x150, at151)?;
            }
            "cache" => {
                refuse(!(x150.is_boolean()), at151, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 1), at151, "below 1")?;
                refuse(above(x150, 3600), at151, "above 3600")?;
            }
            "cache_lookups" => {
                check_mount_cache_lookups(x150, at151)?;
            }
            _ => {
                return at151.fail("unknown field");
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
    for (k152, x153) in v.as_object().into_iter().flatten() {
        let at154 = &At::Key(at, k152);
        match k152.as_str() {
            "dax" => {
                check_mount_dax(x153, at154)?;
            }
            "cache" => {
                check_mount_cache_preset(x153, at154)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
                refuse(below(x153, 1), at154, "below 1")?;
                refuse(above(x153, 64), at154, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
                refuse(below(x153, 1), at154, "below 1")?;
                refuse(above(x153, 32768), at154, "above 32768")?;
            }
            _ => {
                return at154.fail("unknown field");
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
    for (k155, x156) in v.as_object().into_iter().flatten() {
        let at157 = &At::Key(at, k155);
        match k155.as_str() {
            "kind" => {
                check_mount_source_kind(x156, at157)?;
            }
            "path" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(chars_below(x156, 1), at157, "shorter than 1 characters")?;
                refuse(
                    chars_above(x156, 4096),
                    at157,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(chars_below(x156, 1), at157, "shorter than 1 characters")?;
                refuse(chars_above(x156, 107), at157, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(chars_below(x156, 1), at157, "shorter than 1 characters")?;
                refuse(chars_above(x156, 512), at157, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(chars_above(x156, 64), at157, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x156),
                    at157,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(chars_below(x156, 1), at157, "shorter than 1 characters")?;
                refuse(chars_above(x156, 256), at157, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x156.is_object()), at157, "not object")?;
                for (k158, x159) in x156.as_object().into_iter().flatten() {
                    let at160 = &At::Key(at157, k158);
                    refuse(!(x159.is_string()), at160, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
            }
            "fs" => {
                check_mount_ephemeral_fs(x156, at157)?;
            }
            "owner" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(
                    !fits(&RE_7, x156),
                    at157,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 0), at157, "below 0")?;
                refuse(above(x156, 4095), at157, "above 4095")?;
            }
            "access" => {
                check_mount_access(x156, at157)?;
            }
            "subpath" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(chars_below(x156, 1), at157, "shorter than 1 characters")?;
                refuse(chars_above(x156, 512), at157, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x156.is_string()), at157, "not string")?;
                refuse(
                    !fits(&RE_8, x156),
                    at157,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at157.fail("unknown field");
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
    for (k161, x162) in v.as_object().into_iter().flatten() {
        let at163 = &At::Key(at, k161);
        match k161.as_str() {
            "run_id" => {
                refuse(!(x162.is_string()), at163, "not string")?;
                refuse(!fits(&RE_2, x162), at163, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x162.is_string()), at163, "not string")?;
                refuse(!fits(&RE_2, x162), at163, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x162)), at163, "not integer")?;
                refuse(below(x162, 1), at163, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x162)), at163, "not integer")?;
                refuse(below(x162, 1), at163, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x162)), at163, "not integer")?;
                refuse(below(x162, 1), at163, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x162)), at163, "not integer")?;
                refuse(below(x162, 1), at163, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x162)), at163, "not integer")?;
                refuse(below(x162, 1), at163, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x162, at163)?;
            }
            "active_digest" => {
                check_manifest_digest(x162, at163)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x162)), at163, "not integer")?;
            }
            "failure" => {
                refuse(!(x162.is_string()), at163, "not string")?;
                refuse(
                    chars_above(x162, 4096),
                    at163,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at163.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k164, x165) in v.as_object().into_iter().flatten() {
        let at166 = &At::Key(at, k164);
        match k164.as_str() {
            "servers" => {
                refuse(!(x165.is_array()), at166, "not array")?;
                refuse(items_below(x165, 1), at166, "fewer than 1 items")?;
                refuse(items_above(x165, 3), at166, "more than 3 items")?;
                refuse(!unique(x165), at166, "items repeat")?;
                for (i, x167) in x165.as_array().into_iter().flatten().enumerate() {
                    let at168 = &At::Index(at166, i);
                    check_network_dns_server(x167, at168)?;
                }
            }
            _ => {
                return at166.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k169, x170) in v.as_object().into_iter().flatten() {
        let at171 = &At::Key(at, k169);
        match k169.as_str() {
            "address" => {
                refuse(!(x170.is_string()), at171, "not string")?;
                refuse(chars_below(x170, 2), at171, "shorter than 2 characters")?;
                refuse(chars_above(x170, 45), at171, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x170)), at171, "not integer")?;
                refuse(below(x170, 1), at171, "below 1")?;
                refuse(above(x170, 65535), at171, "above 65535")?;
            }
            _ => {
                return at171.fail("unknown field");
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
    for (k172, x173) in v.as_object().into_iter().flatten() {
        let at174 = &At::Key(at, k172);
        match k172.as_str() {
            "egress_mode" => {
                check_egress_mode(x173, at174)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x173)), at174, "not integer")?;
                refuse(below(x173, 1), at174, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x173, at174)?;
            }
            "policy" => {
                check_network_policy_selection(x173, at174)?;
            }
            "dns" => {
                check_network_dns(x173, at174)?;
            }
            _ => {
                return at174.fail("unknown field");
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
    for (k175, x176) in v.as_object().into_iter().flatten() {
        let at177 = &At::Key(at, k175);
        match k175.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x176, at177)?;
            }
            "rules" => {
                refuse(!(x176.is_array()), at177, "not array")?;
                refuse(items_below(x176, 1), at177, "fewer than 1 items")?;
                refuse(items_above(x176, 1024), at177, "more than 1024 items")?;
                for (i, x178) in x176.as_array().into_iter().flatten().enumerate() {
                    let at179 = &At::Index(at177, i);
                    check_network_policy_rule(x178, at179)?;
                }
            }
            _ => {
                return at177.fail("unknown field");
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
    for (k180, x181) in v.as_object().into_iter().flatten() {
        let at182 = &At::Key(at, k180);
        match k180.as_str() {
            "allow" => {
                check_network_policy_allow(x181, at182)?;
            }
            "deny" => {
                refuse(!(x181.is_array()), at182, "not array")?;
                refuse(items_above(x181, 1024), at182, "more than 1024 items")?;
                for (i, x183) in x181.as_array().into_iter().flatten().enumerate() {
                    let at184 = &At::Index(at182, i);
                    check_network_policy_rule(x183, at184)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x181, at182)?;
            }
            _ => {
                return at182.fail("unknown field");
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
    for (k185, x186) in v.as_object().into_iter().flatten() {
        let at187 = &At::Key(at, k185);
        match k185.as_str() {
            "first" => {
                refuse(!(is_integer(x186)), at187, "not integer")?;
                refuse(below(x186, 1), at187, "below 1")?;
                refuse(above(x186, 65535), at187, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x186)), at187, "not integer")?;
                refuse(below(x186, 1), at187, "below 1")?;
                refuse(above(x186, 65535), at187, "above 65535")?;
            }
            _ => {
                return at187.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k188, x189) in v.as_object().into_iter().flatten() {
        let at190 = &At::Key(at, k188);
        match k188.as_str() {
            "policy_id" => {
                check_network_policy_id(x189, at190)?;
            }
            "version" => {
                check_network_policy_version_name(x189, at190)?;
            }
            _ => {
                return at190.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k191, x192) in v.as_object().into_iter().flatten() {
        let at193 = &At::Key(at, k191);
        match k191.as_str() {
            "domains" => {
                refuse(!(x192.is_array()), at193, "not array")?;
                refuse(items_below(x192, 1), at193, "fewer than 1 items")?;
                refuse(items_above(x192, 16384), at193, "more than 16384 items")?;
                for (i, x194) in x192.as_array().into_iter().flatten().enumerate() {
                    let at195 = &At::Index(at193, i);
                    refuse(!(x194.is_string()), at195, "not string")?;
                    refuse(chars_below(x194, 1), at195, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x194, 1024),
                        at195,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x192.is_array()), at193, "not array")?;
                refuse(items_below(x192, 1), at193, "fewer than 1 items")?;
                refuse(items_above(x192, 16384), at193, "more than 16384 items")?;
                for (i, x196) in x192.as_array().into_iter().flatten().enumerate() {
                    let at197 = &At::Index(at193, i);
                    refuse(!(x196.is_string()), at197, "not string")?;
                    refuse(chars_below(x196, 1), at197, "shorter than 1 characters")?;
                    refuse(chars_above(x196, 64), at197, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x192, at193)?;
            }
            "ports" => {
                refuse(!(x192.is_array()), at193, "not array")?;
                refuse(items_below(x192, 1), at193, "fewer than 1 items")?;
                refuse(items_above(x192, 1024), at193, "more than 1024 items")?;
                for (i, x198) in x192.as_array().into_iter().flatten().enumerate() {
                    let at199 = &At::Index(at193, i);
                    check_network_policy_port_range(x198, at199)?;
                }
            }
            _ => {
                return at193.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k200, x201) in v.as_object().into_iter().flatten() {
        let at202 = &At::Key(at, k200);
        match k200.as_str() {
            "restrictions" => {
                refuse(!(x201.is_array()), at202, "not array")?;
                refuse(items_above(x201, 16), at202, "more than 16 items")?;
                refuse(!unique(x201), at202, "items repeat")?;
                for (i, x203) in x201.as_array().into_iter().flatten().enumerate() {
                    let at204 = &At::Index(at202, i);
                    check_network_policy_reference(x203, at204)?;
                }
            }
            "grants" => {
                refuse(!(x201.is_array()), at202, "not array")?;
                refuse(items_above(x201, 16), at202, "more than 16 items")?;
                refuse(!unique(x201), at202, "items repeat")?;
                for (i, x205) in x201.as_array().into_iter().flatten().enumerate() {
                    let at206 = &At::Index(at202, i);
                    check_network_policy_reference(x205, at206)?;
                }
            }
            "inline" => {
                check_network_policy_document(x201, at202)?;
            }
            _ => {
                return at202.fail("unknown field");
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
    for (k207, x208) in v.as_object().into_iter().flatten() {
        let at209 = &At::Key(at, k207);
        match k207.as_str() {
            "policy_id" => {
                check_network_policy_id(x208, at209)?;
            }
            "version" => {
                check_network_policy_version_name(x208, at209)?;
            }
            "digest" => {
                check_digest(x208, at209)?;
            }
            "state" => {
                check_network_policy_version_state(x208, at209)?;
            }
            "document" => {
                check_network_policy_document(x208, at209)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x208)), at209, "not integer")?;
                refuse(below(x208, 0), at209, "below 0")?;
            }
            "revoked_at_ms" => {
                refuse(
                    !(is_integer(x208) || x208.is_null()),
                    at209,
                    "not integer or null",
                )?;
                refuse(below(x208, 0), at209, "below 0")?;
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
    for (k210, x211) in v.as_object().into_iter().flatten() {
        let at212 = &At::Key(at, k210);
        match k210.as_str() {
            "versions" => {
                refuse(!(x211.is_array()), at212, "not array")?;
                for (i, x213) in x211.as_array().into_iter().flatten().enumerate() {
                    let at214 = &At::Index(at212, i);
                    check_network_policy_version(x213, at214)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x211, at212)?;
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
    for (k215, x216) in v.as_object().into_iter().flatten() {
        let at217 = &At::Key(at, k215);
        match k215.as_str() {
            "restore_format" => {
                check_restore_format(x216, at217)?;
            }
            "cpu_template" => {
                refuse(!(x216.is_string()), at217, "not string")?;
                refuse(chars_below(x216, 1), at217, "shorter than 1 characters")?;
                refuse(chars_above(x216, 512), at217, "longer than 512 characters")?;
            }
            _ => {
                return at217.fail("unknown field");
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
    for (k218, x219) in v.as_object().into_iter().flatten() {
        let at220 = &At::Key(at, k218);
        match k218.as_str() {
            "name" => {
                refuse(!(x219.is_string()), at220, "not string")?;
                refuse(chars_below(x219, 1), at220, "shorter than 1 characters")?;
                refuse(chars_above(x219, 512), at220, "longer than 512 characters")?;
            }
            "copy" => {
                refuse(!(x219.is_string()), at220, "not string")?;
                refuse(chars_below(x219, 1), at220, "shorter than 1 characters")?;
                refuse(chars_above(x219, 512), at220, "longer than 512 characters")?;
            }
            _ => {
                return at220.fail("unknown field");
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
    for (k221, x222) in v.as_object().into_iter().flatten() {
        let at223 = &At::Key(at, k221);
        match k221.as_str() {
            "operation_id" => {
                check_operation_id(x222, at223)?;
            }
            "kind" => {
                check_operation_kind(x222, at223)?;
            }
            "state" => {
                check_operation_state(x222, at223)?;
            }
            "revision" => {
                refuse(!(is_integer(x222)), at223, "not integer")?;
                refuse(below(x222, 1), at223, "below 1")?;
            }
            "resource" => {
                check_operation_resource(x222, at223)?;
            }
            "result" => {
                refuse(
                    !(x222.is_object() || x222.is_null()),
                    at223,
                    "not object or null",
                )?;
            }
            "fork" => {
                check_fork_progress(x222, at223)?;
            }
            "error" => {
                let matched = usize::from(check_error_body(x222, at223).is_ok())
                    + usize::from(x222.is_null());
                refuse(
                    matched != 1,
                    at223,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x222)), at223, "not integer")?;
                refuse(below(x222, 0), at223, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x222)), at223, "not integer")?;
                refuse(below(x222, 0), at223, "below 0")?;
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
    for (k224, x225) in v.as_object().into_iter().flatten() {
        let at226 = &At::Key(at, k224);
        match k224.as_str() {
            "kind" => {
                refuse(!(x225.is_string()), at226, "not string")?;
                refuse(
                    !(matches!(x225.as_str(), Some("sandbox" | "template" | "toolkit"))),
                    at226,
                    "not a value of the enumeration",
                )?;
            }
            "id" => {
                refuse(!(x225.is_string()), at226, "not string")?;
                refuse(chars_below(x225, 1), at226, "shorter than 1 characters")?;
                refuse(chars_above(x225, 512), at226, "longer than 512 characters")?;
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
    for (k227, x228) in v.as_object().into_iter().flatten() {
        let at229 = &At::Key(at, k227);
        match k227.as_str() {
            "labels" => {
                check_labels(x228, at229)?;
            }
            "lifecycle" => {
                check_lifecycle_request(x228, at229)?;
            }
            _ => {
                return at229.fail("unknown field");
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
    for (k230, x231) in v.as_object().into_iter().flatten() {
        let at232 = &At::Key(at, k230);
        match k230.as_str() {
            "kind" => {
                check_pause_kind(x231, at232)?;
            }
            "retention" => {
                check_pause_retention(x231, at232)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x231)), at232, "not integer")?;
                refuse(below(x231, 1), at232, "below 1")?;
            }
            "memory_compression" => {
                check_memory_compression(x231, at232)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x231)), at232, "not integer")?;
                refuse(below(x231, 1), at232, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x231.is_boolean()), at232, "not boolean")?;
            }
            _ => {
                return at232.fail("unknown field");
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
    for (k233, x234) in v.as_object().into_iter().flatten() {
        let at235 = &At::Key(at, k233);
        match k233.as_str() {
            "name" => {
                check_template_name(x234, at235)?;
            }
            "origin" => {
                check_origin_id(x234, at235)?;
            }
            "start" => {
                check_template_start(x234, at235)?;
            }
            "object_compression" => {
                check_object_compression(x234, at235)?;
            }
            "published" => {
                refuse(!(x234.is_boolean()), at235, "not boolean")?;
            }
            "grants" => {
                refuse(!(x234.is_array()), at235, "not array")?;
                refuse(items_above(x234, 1024), at235, "more than 1024 items")?;
                refuse(!unique(x234), at235, "items repeat")?;
                for (i, x236) in x234.as_array().into_iter().flatten().enumerate() {
                    let at237 = &At::Index(at235, i);
                    check_tenant_id(x236, at237)?;
                }
            }
            "memory" => {
                refuse(!(x234.is_string()), at235, "not string")?;
                refuse(
                    !(matches!(x234.as_str(), Some("none" | "source"))),
                    at235,
                    "not a value of the enumeration",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x234, at235)?;
            }
            "tools_release" => {
                check_tools_release_name(x234, at235)?;
            }
            "drop_page_cache" => {
                refuse(!(x234.is_boolean()), at235, "not boolean")?;
            }
            _ => {
                return at235.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rate_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "bytes_per_sec" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 1), at240, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 1), at240, "below 1")?;
            }
            _ => {
                return at240.fail("unknown field");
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
    for (i, x241) in v.as_array().into_iter().flatten().enumerate() {
        let at242 = &At::Index(at, i);
        check_remote_memory_backend(x241, at242)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k243, x244) in v.as_object().into_iter().flatten() {
        let at245 = &At::Key(at, k243);
        match k243.as_str() {
            "kind" => {
                refuse(!(x244.is_string()), at245, "not string")?;
                refuse(
                    !(matches!(x244.as_str(), Some("remote"))),
                    at245,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x244.is_array()), at245, "not array")?;
                refuse(items_below(x244, 1), at245, "fewer than 1 items")?;
                refuse(items_above(x244, 5), at245, "more than 5 items")?;
                for (i, x246) in x244.as_array().into_iter().flatten().enumerate() {
                    let at247 = &At::Index(at245, i);
                    check_source_class(x246, at247)?;
                }
            }
            _ => {
                return at245.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k248, x249) in v.as_object().into_iter().flatten() {
        let at250 = &At::Key(at, k248);
        match k248.as_str() {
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
    for (k251, x252) in v.as_object().into_iter().flatten() {
        let at253 = &At::Key(at, k251);
        match k251.as_str() {
            "expected_epoch" => {
                refuse(!(x252.is_string()), at253, "not string")?;
                refuse(!fits(&RE_2, x252), at253, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x252)), at253, "not integer")?;
                refuse(below(x252, 0), at253, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x252)), at253, "not integer")?;
                refuse(below(x252, 0), at253, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x252)), at253, "not integer")?;
                refuse(below(x252, 100), at253, "below 100")?;
                refuse(above(x252, 1860000), at253, "above 1860000")?;
            }
            _ => {
                return at253.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k254, x255) in v.as_object().into_iter().flatten() {
        let at256 = &At::Key(at, k254);
        match k254.as_str() {
            "family" => {
                refuse(!(x255.is_string()), at256, "not string")?;
                refuse(chars_below(x255, 1), at256, "shorter than 1 characters")?;
                refuse(chars_above(x255, 512), at256, "longer than 512 characters")?;
            }
            "revision" => {
                refuse(!(is_integer(x255)), at256, "not integer")?;
                refuse(below(x255, 0), at256, "below 0")?;
            }
            "virt" => {
                check_virtualization(x255, at256)?;
            }
            _ => {
                return at256.fail("unknown field");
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
    for (k257, x258) in v.as_object().into_iter().flatten() {
        let at259 = &At::Key(at, k257);
        match k257.as_str() {
            "kind" => {
                refuse(!(x258.is_string()), at259, "not string")?;
                refuse(
                    !(matches!(x258.as_str(), Some("restore"))),
                    at259,
                    "not a value of the enumeration",
                )?;
            }
            "from" => {
                check_restore_from(x258, at259)?;
            }
            "template" => {
                check_template_ref(x258, at259)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x258, at259)?;
            }
            "root" => {
                check_rootfs_realizations(x258, at259)?;
            }
            _ => {
                return at259.fail("unknown field");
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
    for (k260, x261) in v.as_object().into_iter().flatten() {
        let at262 = &At::Key(at, k260);
        match k260.as_str() {
            "restart_application" => {
                refuse(!(x261.is_boolean()), at262, "not boolean")?;
            }
            "placement" => {
                check_resume_placement(x261, at262)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x261, at262)?;
            }
            "root" => {
                check_rootfs_realizations(x261, at262)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x261)), at262, "not integer")?;
                refuse(below(x261, 1), at262, "below 1")?;
                refuse(above(x261, 32), at262, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x261)), at262, "not integer")?;
                refuse(below(x261, 1), at262, "below 1")?;
            }
            _ => {
                return at262.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot_id"), at, "missing field snapshot_id")?;
    for (k263, x264) in v.as_object().into_iter().flatten() {
        let at265 = &At::Key(at, k263);
        match k263.as_str() {
            "snapshot_id" => {
                check_artifact_id(x264, at265)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x264, at265)?;
            }
            "root" => {
                check_rootfs_realizations(x264, at265)?;
            }
            _ => {
                return at265.fail("unknown field");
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
    for (i, x266) in v.as_array().into_iter().flatten().enumerate() {
        let at267 = &At::Index(at, i);
        check_rootfs_realization(x266, at267)?;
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
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x269, at270)?;
            }
            "tenant_id" => {
                check_tenant_id(x269, at270)?;
            }
            "template" => {
                check_template_ref(x269, at270)?;
            }
            "tools_image" => {
                check_digest(x269, at270)?;
            }
            "state" => {
                check_sandbox_state(x269, at270)?;
            }
            "archived" => {
                refuse(!(x269.is_boolean()), at270, "not boolean")?;
            }
            "execution_id" => {
                refuse(
                    !(x269.is_string() || x269.is_null()),
                    at270,
                    "not string or null",
                )?;
                refuse(!fits(&RE_2, x269), at270, "does not match ^[0-9a-f]{32}$")?;
            }
            "backend" => {
                check_backend(x269, at270)?;
            }
            "cpu_template" => {
                refuse(
                    !(x269.is_string() || x269.is_null()),
                    at270,
                    "not string or null",
                )?;
            }
            "vcpus" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 1), at270, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 1), at270, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 1), at270, "below 1")?;
            }
            "vcpus_resize" => {
                let matched = usize::from(check_vcpus_resize(x269, at270).is_ok())
                    + usize::from(x269.is_null());
                refuse(
                    matched != 1,
                    at270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mem_resize" => {
                let matched = usize::from(check_mem_resize(x269, at270).is_ok())
                    + usize::from(x269.is_null());
                refuse(
                    matched != 1,
                    at270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "class" => {
                check_sandbox_class(x269, at270)?;
            }
            "limits" => {
                check_sandbox_limits(x269, at270)?;
            }
            "labels" => {
                check_labels(x269, at270)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x269, at270)?;
            }
            "effective_network" => {
                check_effective_network(x269, at270)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x269, at270).is_ok())
                    + usize::from(x269.is_null());
                refuse(
                    matched != 1,
                    at270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x269, at270).is_ok())
                    + usize::from(x269.is_null());
                refuse(
                    matched != 1,
                    at270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x269, at270).is_ok())
                    + usize::from(x269.is_null());
                refuse(
                    matched != 1,
                    at270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "survives_node_failure" => {
                refuse(!(x269.is_boolean()), at270, "not boolean")?;
            }
            "served_from" => {
                check_served_from(x269, at270)?;
            }
            "connect_ticket" => {
                refuse(!(x269.is_string()), at270, "not string")?;
            }
            "ticket_expires_at" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 0), at270, "below 0")?;
            }
            "application_start" => {
                check_application_start(x269, at270)?;
            }
            "data_plane" => {
                check_data_plane(x269, at270)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 0), at270, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 0), at270, "below 0")?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x269) || x269.is_null()),
                    at270,
                    "not integer or null",
                )?;
                refuse(below(x269, 0), at270, "below 0")?;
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
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x272, at273)?;
            }
            "samples" => {
                refuse(!(x272.is_array()), at273, "not array")?;
                for (i, x274) in x272.as_array().into_iter().flatten().enumerate() {
                    let at275 = &At::Index(at273, i);
                    check_sandbox_diagnostics_sample(x274, at275)?;
                }
            }
            "truncated" => {
                refuse(!(x272.is_boolean()), at273, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x272.is_array()), at273, "not array")?;
                for (i, x276) in x272.as_array().into_iter().flatten().enumerate() {
                    let at277 = &At::Index(at273, i);
                    check_sandbox_sentry_report(x276, at277)?;
                }
            }
            _ => {
                return at273.fail("unknown field");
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
    for (k278, x279) in v.as_object().into_iter().flatten() {
        let at280 = &At::Key(at, k278);
        match k278.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x279)), at280, "not integer")?;
                refuse(below(x279, 1), at280, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x279)), at280, "not integer")?;
                refuse(below(x279, 1), at280, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x279)), at280, "not integer")?;
                refuse(below(x279, 1), at280, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x279, at280)?;
            }
            "template_ref" => {
                refuse(!(x279.is_string()), at280, "not string")?;
            }
            _ => {
                return at280.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k281, x282) in v.as_object().into_iter().flatten() {
        let at283 = &At::Key(at, k281);
        match k281.as_str() {
            "enabled" => {
                refuse(!(x282.is_boolean()), at283, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x282)), at283, "not integer")?;
                refuse(below(x282, 1), at283, "below 1")?;
                refuse(above(x282, 60), at283, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x282)), at283, "not integer")?;
                refuse(below(x282, 1), at283, "below 1")?;
                refuse(above(x282, 32), at283, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x282)), at283, "not integer")?;
                refuse(below(x282, 0), at283, "below 0")?;
                refuse(above(x282, 100), at283, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x282.is_boolean()), at283, "not boolean")?;
            }
            _ => {
                return at283.fail("unknown field");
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
    for (k284, x285) in v.as_object().into_iter().flatten() {
        let at286 = &At::Key(at, k284);
        match k284.as_str() {
            "execution_id" => {
                refuse(!(x285.is_string()), at286, "not string")?;
                refuse(!fits(&RE_2, x285), at286, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x285)), at286, "not integer")?;
                refuse(below(x285, 0), at286, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x285, at286)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x285, at286)?;
            }
            _ => {
                return at286.fail("unknown field");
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
    for (k287, x288) in v.as_object().into_iter().flatten() {
        let at289 = &At::Key(at, k287);
        match k287.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x288.is_number()), at289, "not number")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "disk_total" => {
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

fn check_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k290, x291) in v.as_object().into_iter().flatten() {
        let at292 = &At::Key(at, k290);
        match k290.as_str() {
            "export_path" => {
                refuse(!(x291.is_string()), at292, "not string")?;
                refuse(chars_below(x291, 2), at292, "shorter than 2 characters")?;
                refuse(
                    chars_above(x291, 4096),
                    at292,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x291.is_array()), at292, "not array")?;
                refuse(items_above(x291, 16), at292, "more than 16 items")?;
                for (i, x293) in x291.as_array().into_iter().flatten().enumerate() {
                    let at294 = &At::Index(at292, i);
                    check_export(x293, at294)?;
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
    for (k295, x296) in v.as_object().into_iter().flatten() {
        let at297 = &At::Key(at, k295);
        match k295.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x296.is_array()), at297, "not array")?;
                refuse(items_above(x296, 32), at297, "more than 32 items")?;
                for (i, x298) in x296.as_array().into_iter().flatten().enumerate() {
                    let at299 = &At::Index(at297, i);
                    check_guest_oom_kill(x298, at299)?;
                }
            }
            "supervised" => {
                refuse(!(x296.is_array()), at297, "not array")?;
                refuse(items_above(x296, 32), at297, "more than 32 items")?;
                for (i, x300) in x296.as_array().into_iter().flatten().enumerate() {
                    let at301 = &At::Index(at297, i);
                    check_guest_supervised_command(x300, at301)?;
                }
            }
            "hooks" => {
                refuse(!(x296.is_array()), at297, "not array")?;
                refuse(items_above(x296, 2), at297, "more than 2 items")?;
                for (i, x302) in x296.as_array().into_iter().flatten().enumerate() {
                    let at303 = &At::Index(at297, i);
                    check_guest_hook_run(x302, at303)?;
                }
            }
            _ => {
                return at297.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k304, x305) in v.as_object().into_iter().flatten() {
        let at306 = &At::Key(at, k304);
        match k304.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            _ => {
                return at306.fail("unknown field");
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
    for (k307, x308) in v.as_object().into_iter().flatten() {
        let at309 = &At::Key(at, k307);
        match k307.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x308, at309).is_ok())
                    + usize::from(x308.is_null());
                refuse(
                    matched != 1,
                    at309,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x308, at309).is_ok())
                    + usize::from(x308.is_null());
                refuse(
                    matched != 1,
                    at309,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at309.fail("unknown field");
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
    for (k310, x311) in v.as_object().into_iter().flatten() {
        let at312 = &At::Key(at, k310);
        match k310.as_str() {
            "sandboxes" => {
                refuse(!(x311.is_array()), at312, "not array")?;
                for (i, x313) in x311.as_array().into_iter().flatten().enumerate() {
                    let at314 = &At::Index(at312, i);
                    check_sandbox(x313, at314)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x311, at312)?;
            }
            "unreached_nodes" => {
                refuse(!(is_integer(x311)), at312, "not integer")?;
                refuse(below(x311, 0), at312, "below 0")?;
            }
            "anchors_unread" => {
                refuse(!(x311.is_boolean()), at312, "not boolean")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k315, x316) in v.as_object().into_iter().flatten() {
        let at317 = &At::Key(at, k315);
        match k315.as_str() {
            "early_kill" => {
                refuse(!(x316.is_boolean()), at317, "not boolean")?;
            }
            _ => {
                return at317.fail("unknown field");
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
    for (k318, x319) in v.as_object().into_iter().flatten() {
        let at320 = &At::Key(at, k318);
        match k318.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            _ => {
                return at320.fail("unknown field");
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
    for (k321, x322) in v.as_object().into_iter().flatten() {
        let at323 = &At::Key(at, k321);
        match k321.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x322, at323)?;
            }
            "container" => {
                refuse(!(x322.is_string()), at323, "not string")?;
                refuse(
                    chars_above(x322, 1024),
                    at323,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x322.is_string()), at323, "not string")?;
                refuse(
                    chars_above(x322, 1048576),
                    at323,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x322.is_string()), at323, "not string")?;
                refuse(
                    chars_above(x322, 65536),
                    at323,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x322, at323)?;
            }
            "error" => {
                refuse(!(x322.is_string()), at323, "not string")?;
                refuse(
                    chars_above(x322, 1024),
                    at323,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at323.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x325, at326)?;
            }
            "sentries" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(items_above(x325, 64), at326, "more than 64 items")?;
                for (i, x327) in x325.as_array().into_iter().flatten().enumerate() {
                    let at328 = &At::Index(at326, i);
                    check_sandbox_sentry_dump(x327, at328)?;
                }
            }
            _ => {
                return at326.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k329, x330) in v.as_object().into_iter().flatten() {
        let at331 = &At::Key(at, k329);
        match k329.as_str() {
            "containers" => {
                refuse(!(x330.is_array()), at331, "not array")?;
                refuse(items_above(x330, 64), at331, "more than 64 items")?;
                for (i, x332) in x330.as_array().into_iter().flatten().enumerate() {
                    let at333 = &At::Index(at331, i);
                    refuse(!(x332.is_string()), at333, "not string")?;
                    refuse(
                        chars_above(x332, 1024),
                        at333,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at331.fail("unknown field");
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
    for (k334, x335) in v.as_object().into_iter().flatten() {
        let at336 = &At::Key(at, k334);
        match k334.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x335)), at336, "not integer")?;
                refuse(below(x335, 0), at336, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x335.is_boolean()), at336, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x335)), at336, "not integer")?;
                refuse(below(x335, 0), at336, "below 0")?;
            }
            "stuck" => {
                refuse(!(x335.is_array()), at336, "not array")?;
                refuse(items_above(x335, 1024), at336, "more than 1024 items")?;
                for (i, x337) in x335.as_array().into_iter().flatten().enumerate() {
                    let at338 = &At::Index(at336, i);
                    check_sandbox_sentry_stuck(x337, at338)?;
                }
            }
            _ => {
                return at336.fail("unknown field");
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
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "name" => {
                refuse(!(x340.is_string()), at341, "not string")?;
                refuse(chars_above(x340, 128), at341, "longer than 128 characters")?;
            }
            "kind" => {
                refuse(!(x340.is_string()), at341, "not string")?;
                refuse(
                    !(matches!(x340.as_str(), Some("counter" | "gauge"))),
                    at341,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x340.is_object()), at341, "not object")?;
                for (k342, x343) in x340.as_object().into_iter().flatten() {
                    let at344 = &At::Key(at341, k342);
                    refuse(!(x343.is_string()), at344, "not string")?;
                    refuse(chars_above(x343, 256), at344, "longer than 256 characters")?;
                }
            }
            "value" => {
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
    for (k345, x346) in v.as_object().into_iter().flatten() {
        let at347 = &At::Key(at, k345);
        match k345.as_str() {
            "execution_id" => {
                refuse(!(x346.is_string()), at347, "not string")?;
                refuse(!fits(&RE_2, x346), at347, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x346)), at347, "not integer")?;
                refuse(below(x346, 0), at347, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x346, at347)?;
            }
            "container" => {
                refuse(!(x346.is_string()), at347, "not string")?;
                refuse(
                    chars_above(x346, 1024),
                    at347,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x346.is_string()), at347, "not string")?;
                refuse(
                    chars_above(x346, 65536),
                    at347,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x346)), at347, "not integer")?;
                refuse(below(x346, 0), at347, "below 0")?;
            }
            "metrics" => {
                refuse(!(x346.is_array()), at347, "not array")?;
                refuse(items_above(x346, 4096), at347, "more than 4096 items")?;
                for (i, x348) in x346.as_array().into_iter().flatten().enumerate() {
                    let at349 = &At::Index(at347, i);
                    check_sandbox_sentry_metric(x348, at349)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x346, at347)?;
            }
            "error" => {
                refuse(!(x346.is_string()), at347, "not string")?;
                refuse(
                    chars_above(x346, 1024),
                    at347,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at347.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k350, x351) in v.as_object().into_iter().flatten() {
        let at352 = &At::Key(at, k350);
        match k350.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x351)), at352, "not integer")?;
                refuse(below(x351, 0), at352, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x351)), at352, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x351)), at352, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x351)), at352, "not integer")?;
            }
            "comm" => {
                refuse(!(x351.is_string()), at352, "not string")?;
                refuse(chars_above(x351, 64), at352, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x351)), at352, "not integer")?;
                refuse(below(x351, 0), at352, "below 0")?;
            }
            "request" => {
                refuse(!(x351.is_string()), at352, "not string")?;
                refuse(chars_above(x351, 64), at352, "longer than 64 characters")?;
            }
            _ => {
                return at352.fail("unknown field");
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
    for (k353, x354) in v.as_object().into_iter().flatten() {
        let at355 = &At::Key(at, k353);
        match k353.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x354, at355)?;
            }
            "execution_id" => {
                check_execution_id(x354, at355)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x354)), at355, "not integer")?;
                refuse(below(x354, 0), at355, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x354, at355)?;
            }
            "network" => {
                check_sandbox_network_usage(x354, at355)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x354, at355)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x354, at355)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x354)), at355, "not integer")?;
                refuse(below(x354, 0), at355, "below 0")?;
            }
            _ => {
                return at355.fail("unknown field");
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
    for (k356, x357) in v.as_object().into_iter().flatten() {
        let at358 = &At::Key(at, k356);
        match k356.as_str() {
            "artifact_id" => {
                check_artifact_id(x357, at358)?;
            }
            "tenant_id" => {
                check_tenant_id(x357, at358)?;
            }
            "state" => {
                check_artifact_state(x357, at358)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x357, at358).is_ok())
                    + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x357) || x357.is_null()),
                    at358,
                    "not integer or null",
                )?;
                refuse(below(x357, 1), at358, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x357) || x357.is_null()),
                    at358,
                    "not integer or null",
                )?;
                refuse(below(x357, 1), at358, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x357) || x357.is_null()),
                    at358,
                    "not integer or null",
                )?;
                refuse(below(x357, 1), at358, "below 1")?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
                refuse(below(x357, 0), at358, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
                refuse(below(x357, 0), at358, "below 0")?;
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
    for (k359, x360) in v.as_object().into_iter().flatten() {
        let at361 = &At::Key(at, k359);
        match k359.as_str() {
            "snapshots" => {
                refuse(!(x360.is_array()), at361, "not array")?;
                for (i, x362) in x360.as_array().into_iter().flatten().enumerate() {
                    let at363 = &At::Index(at361, i);
                    check_snapshot(x362, at363)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x360, at361)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_snapshot_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "publish" => {
                refuse(!(x365.is_boolean()), at366, "not boolean")?;
            }
            "memory_compression" => {
                check_memory_compression(x365, at366)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x365)), at366, "not integer")?;
                refuse(below(x365, 1), at366, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x365.is_boolean()), at366, "not boolean")?;
            }
            _ => {
                return at366.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_snapshot_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "kind" => {
                refuse(!(x368.is_string()), at369, "not string")?;
                refuse(
                    !(matches!(x368.as_str(), Some("snapshot"))),
                    at369,
                    "not a value of the enumeration",
                )?;
            }
            "snapshot" => {
                check_artifact_id(x368, at369)?;
            }
            _ => {
                return at369.fail("unknown field");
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
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "artifact_id" => {
                check_artifact_id(x371, at372)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "built_at_ms" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "class" => {
                check_node_class(x371, at372)?;
            }
            "ready" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            "nodes" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_startup_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "kind" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(
                    !(matches!(x374.as_str(), Some("startup"))),
                    at375,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at375.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "kind" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(
                    !(matches!(x377.as_str(), Some("tcp"))),
                    at378,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 1), at378, "below 1")?;
                refuse(above(x377, 65535), at378, "above 65535")?;
            }
            _ => {
                return at378.fail("unknown field");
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
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "owner" => {
                check_tenant_id(x380, at381)?;
            }
            "name" => {
                check_template_name(x380, at381)?;
            }
            "latest" => {
                check_template_version(x380, at381)?;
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
    for (k382, x383) in v.as_object().into_iter().flatten() {
        let at384 = &At::Key(at, k382);
        match k382.as_str() {
            "class" => {
                check_node_class(x383, at384)?;
            }
            "nodes" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
                refuse(below(x383, 1), at384, "below 1")?;
            }
            "covered" => {
                refuse(!(x383.is_boolean()), at384, "not boolean")?;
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
    for (k385, x386) in v.as_object().into_iter().flatten() {
        let at387 = &At::Key(at, k385);
        match k385.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x386)), at387, "not integer")?;
                refuse(below(x386, 1), at387, "below 1")?;
            }
            "physical_sector_bytes" => {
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

fn check_template_distribution(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    refuse(missing(v, "wanted_nodes"), at, "missing field wanted_nodes")?;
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
    for (k388, x389) in v.as_object().into_iter().flatten() {
        let at390 = &At::Key(at, k388);
        match k388.as_str() {
            "level" => {
                let matched = usize::from(check_distribution_level(x389, at390).is_ok())
                    + usize::from(x389.is_null());
                refuse(
                    matched != 1,
                    at390,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x389.is_boolean()), at390, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x389.is_boolean()), at390, "not boolean")?;
            }
            "wanted_nodes" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 0), at390, "below 0")?;
            }
            "holders" => {
                refuse(!(x389.is_array()), at390, "not array")?;
                for (i, x391) in x389.as_array().into_iter().flatten().enumerate() {
                    let at392 = &At::Index(at390, i);
                    check_distribution_holders(x391, at392)?;
                }
            }
            "flat_disk_nodes" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 0), at390, "below 0")?;
            }
            "flat_memory_nodes" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
                refuse(below(x389, 0), at390, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    for (k393, x394) in v.as_object().into_iter().flatten() {
        let at395 = &At::Key(at, k393);
        match k393.as_str() {
            "level" => {
                check_distribution_level(x394, at395)?;
            }
            "flat_disk" => {
                refuse(!(x394.is_boolean()), at395, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x394.is_boolean()), at395, "not boolean")?;
            }
            _ => {
                return at395.fail("unknown field");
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
    for (k396, x397) in v.as_object().into_iter().flatten() {
        let at398 = &At::Key(at, k396);
        match k396.as_str() {
            "sha256" => {
                refuse(!(x397.is_string()), at398, "not string")?;
                refuse(!fits(&RE_12, x397), at398, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x397)), at398, "not integer")?;
                refuse(below(x397, 1), at398, "below 1")?;
            }
            _ => {
                return at398.fail("unknown field");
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
    for (k399, x400) in v.as_object().into_iter().flatten() {
        let at401 = &At::Key(at, k399);
        match k399.as_str() {
            "kind" => {
                refuse(!(x400.is_string()), at401, "not string")?;
                refuse(
                    !(matches!(x400.as_str(), Some("uefi"))),
                    at401,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x400, at401)?;
            }
            "firmware_state" => {
                refuse(!(x400.is_string()), at401, "not string")?;
                refuse(
                    !(matches!(x400.as_str(), Some("volatile"))),
                    at401,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x400, at401)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x400, at401)?;
            }
            _ => {
                return at401.fail("unknown field");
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
    for (k402, x403) in v.as_object().into_iter().flatten() {
        let at404 = &At::Key(at, k402);
        match k402.as_str() {
            "action" => {
                check_template_hook_action(x403, at404)?;
            }
            "mode" => {
                check_template_hook_mode(x403, at404)?;
            }
            "on_failure" => {
                check_template_hook_failure(x403, at404)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x403)), at404, "not integer")?;
                refuse(below(x403, 100), at404, "below 100")?;
                refuse(above(x403, 600000), at404, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x403, at404)?;
            }
            _ => {
                return at404.fail("unknown field");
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
    for (k405, x406) in v.as_object().into_iter().flatten() {
        let at407 = &At::Key(at, k405);
        match k405.as_str() {
            "before_checkpoint" => {
                check_template_hook(x406, at407)?;
            }
            "after_restore" => {
                check_template_hook(x406, at407)?;
            }
            _ => {
                return at407.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k408, x409) in v.as_object().into_iter().flatten() {
        let at410 = &At::Key(at, k408);
        match k408.as_str() {
            "kind" => {
                refuse(!(x409.is_string()), at410, "not string")?;
                refuse(
                    !(matches!(x409.as_str(), Some("linux_kernel"))),
                    at410,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at410.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "templates" => {
                refuse(!(x412.is_array()), at413, "not array")?;
                for (i, x414) in x412.as_array().into_iter().flatten().enumerate() {
                    let at415 = &At::Index(at413, i);
                    check_template(x414, at415)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x412, at413)?;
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
    for (k416, x417) in v.as_object().into_iter().flatten() {
        let at418 = &At::Key(at, k416);
        match k416.as_str() {
            "probe" => {
                check_template_liveness_probe(x417, at418)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x417)), at418, "not integer")?;
                refuse(below(x417, 1000), at418, "below 1000")?;
                refuse(above(x417, 600000), at418, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x417)), at418, "not integer")?;
                refuse(below(x417, 100), at418, "below 100")?;
                refuse(above(x417, 60000), at418, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x417)), at418, "not integer")?;
                refuse(below(x417, 1), at418, "below 1")?;
                refuse(above(x417, 100), at418, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x417)), at418, "not integer")?;
                refuse(below(x417, 0), at418, "below 0")?;
                refuse(above(x417, 3600000), at418, "above 3600000")?;
            }
            _ => {
                return at418.fail("unknown field");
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
    for (k419, x420) in v.as_object().into_iter().flatten() {
        let at421 = &At::Key(at, k419);
        match k419.as_str() {
            "name" => {
                refuse(!(x420.is_string()), at421, "not string")?;
                refuse(chars_above(x420, 32), at421, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x420),
                    at421,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x420.is_string()), at421, "not string")?;
                refuse(chars_below(x420, 2), at421, "shorter than 2 characters")?;
                refuse(
                    chars_above(x420, 4096),
                    at421,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x420.is_string()), at421, "not string")?;
                refuse(chars_above(x420, 64), at421, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x420),
                    at421,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x420.is_string()), at421, "not string")?;
                refuse(chars_below(x420, 1), at421, "shorter than 1 characters")?;
                refuse(chars_above(x420, 256), at421, "longer than 256 characters")?;
            }
            "access" => {
                check_sandbox_mount_access(x420, at421)?;
            }
            "required" => {
                refuse(!(x420.is_boolean()), at421, "not boolean")?;
            }
            _ => {
                return at421.fail("unknown field");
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
    for (k422, x423) in v.as_object().into_iter().flatten() {
        let at424 = &At::Key(at, k422);
        match k422.as_str() {
            "os" => {
                refuse(!(x423.is_string()), at424, "not string")?;
                refuse(
                    !(matches!(
                        x423.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at424,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x423.is_string()), at424, "not string")?;
                refuse(
                    !(matches!(x423.as_str(), Some("x86_64" | "aarch64"))),
                    at424,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at424.fail("unknown field");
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
    for (k425, x426) in v.as_object().into_iter().flatten() {
        let at427 = &At::Key(at, k425);
        match k425.as_str() {
            "probe" => {
                check_readiness_probe(x426, at427)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 100), at427, "below 100")?;
                refuse(above(x426, 60000), at427, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 1), at427, "below 1")?;
                refuse(above(x426, 1800), at427, "above 1800")?;
            }
            _ => {
                return at427.fail("unknown field");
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
    for (k428, x429) in v.as_object().into_iter().flatten() {
        let at430 = &At::Key(at, k428);
        match k428.as_str() {
            "backend" => {
                check_backend(x429, at430)?;
            }
            "manifest_digest" => {
                check_digest(x429, at430)?;
            }
            "manifest" => {
                refuse(!(x429.is_object()), at430, "not object")?;
            }
            "chain" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(chars_below(x429, 2), at430, "shorter than 2 characters")?;
                refuse(
                    chars_above(x429, 1048576),
                    at430,
                    "longer than 1048576 characters",
                )?;
            }
            "lower_manifests" => {
                refuse(!(x429.is_array()), at430, "not array")?;
                refuse(items_above(x429, 5), at430, "more than 5 items")?;
                for (i, x431) in x429.as_array().into_iter().flatten().enumerate() {
                    let at432 = &At::Index(at430, i);
                    refuse(!(x431.is_object()), at432, "not object")?;
                }
            }
            "origin" => {
                check_origin_id(x429, at430)?;
            }
            "root" => {
                check_object_copy(x429, at430)?;
            }
            "copies" => {
                refuse(!(x429.is_array()), at430, "not array")?;
                refuse(items_above(x429, 4096), at430, "more than 4096 items")?;
                for (i, x433) in x429.as_array().into_iter().flatten().enumerate() {
                    let at434 = &At::Index(at430, i);
                    check_object_copy(x433, at434)?;
                }
            }
            "start" => {
                check_template_start(x429, at430)?;
            }
            "mount_slots" => {
                refuse(!(x429.is_array()), at430, "not array")?;
                refuse(items_above(x429, 16), at430, "more than 16 items")?;
                for (i, x435) in x429.as_array().into_iter().flatten().enumerate() {
                    let at436 = &At::Index(at430, i);
                    check_template_mount_slot(x435, at436)?;
                }
            }
            "published" => {
                refuse(!(x429.is_boolean()), at430, "not boolean")?;
            }
            "grants" => {
                refuse(!(x429.is_array()), at430, "not array")?;
                refuse(items_above(x429, 1024), at430, "more than 1024 items")?;
                refuse(!unique(x429), at430, "items repeat")?;
                for (i, x437) in x429.as_array().into_iter().flatten().enumerate() {
                    let at438 = &At::Index(at430, i);
                    check_tenant_id(x437, at438)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x429, at430)?;
            }
            _ => {
                return at430.fail("unknown field");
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
    for (k439, x440) in v.as_object().into_iter().flatten() {
        let at441 = &At::Key(at, k439);
        match k439.as_str() {
            "platform" => {
                check_template_platform(x440, at441)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x440, at441).is_ok())
                    + usize::from(check_template_firmware_boot(x440, at441).is_ok());
                refuse(
                    matched != 1,
                    at441,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at441.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k442, x443) in v.as_object().into_iter().flatten() {
        let at444 = &At::Key(at, k442);
        match k442.as_str() {
            "cpu_mitigations" => {
                refuse(!(x443.is_boolean()), at444, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x443.is_boolean()), at444, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x443.is_boolean()), at444, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x443.is_boolean()), at444, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x443.is_boolean()), at444, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x443.is_boolean()), at444, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x443.is_boolean()), at444, "not boolean")?;
            }
            _ => {
                return at444.fail("unknown field");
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
    for (k445, x446) in v.as_object().into_iter().flatten() {
        let at447 = &At::Key(at, k445);
        match k445.as_str() {
            "stop" => {
                check_application_stop(x446, at447)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x446)), at447, "not integer")?;
                refuse(below(x446, 0), at447, "below 0")?;
                refuse(above(x446, 4294967294), at447, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x446.is_array()), at447, "not array")?;
                refuse(items_below(x446, 1), at447, "fewer than 1 items")?;
                refuse(items_above(x446, 256), at447, "more than 256 items")?;
                for (i, x448) in x446.as_array().into_iter().flatten().enumerate() {
                    let at449 = &At::Index(at447, i);
                    refuse(!(x448.is_string()), at449, "not string")?;
                    refuse(chars_below(x448, 1), at449, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x448, 4096),
                        at449,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x446.is_object()), at447, "not object")?;
                refuse(fields_above(x446, 128), at447, "more than 128 fields")?;
                for (k450, x451) in x446.as_object().into_iter().flatten() {
                    let at452 = &At::Key(at447, k450);
                    refuse(!(x451.is_string()), at452, "not string")?;
                    refuse(
                        chars_above(x451, 32768),
                        at452,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x446, at447).is_ok())
                    + usize::from(x446.is_null());
                refuse(
                    matched != 1,
                    at447,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x446, at447).is_ok())
                    + usize::from(x446.is_null());
                refuse(
                    matched != 1,
                    at447,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x446, at447)?;
            }
            "liveness" => {
                check_template_liveness(x446, at447)?;
            }
            "restart" => {
                check_template_restart(x446, at447)?;
            }
            "envd" => {
                refuse(!(x446.is_boolean()), at447, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x446.is_boolean()), at447, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x446, at447)?;
            }
            "disk_atime" => {
                check_disk_atime(x446, at447)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x446)), at447, "not integer")?;
                refuse(below(x446, 1), at447, "below 1")?;
                refuse(above(x446, 1048576), at447, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x446, at447)?;
            }
            _ => {
                return at447.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "version" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 1), at455, "below 1")?;
                refuse(above(x454, 4294967295), at455, "above 4294967295")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 1), at455, "below 1")?;
                refuse(above(x454, 32), at455, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 1), at455, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x454, at455)?;
            }
            "node_class" => {
                check_node_class(x454, at455)?;
            }
            "memory_compression" => {
                check_memory_compression(x454, at455)?;
            }
            "hydrate" => {
                refuse(!(x454.is_boolean()), at455, "not boolean")?;
            }
            _ => {
                return at455.fail("unknown field");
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
    for (k456, x457) in v.as_object().into_iter().flatten() {
        let at458 = &At::Key(at, k456);
        match k456.as_str() {
            "owner" => {
                check_tenant_id(x457, at458)?;
            }
            "name" => {
                check_template_name(x457, at458)?;
            }
            "version" => {
                refuse(!(is_integer(x457)), at458, "not integer")?;
                refuse(below(x457, 1), at458, "below 1")?;
                refuse(above(x457, 4294967295), at458, "above 4294967295")?;
            }
            "backend" => {
                check_backend(x457, at458)?;
            }
            "manifest_digest" => {
                check_digest(x457, at458)?;
            }
            "origin" => {
                check_origin_id(x457, at458)?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x457, at458).is_ok())
                    + usize::from(x457.is_null());
                refuse(
                    matched != 1,
                    at458,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mount_slots" => {
                refuse(!(x457.is_array()), at458, "not array")?;
                refuse(items_above(x457, 16), at458, "more than 16 items")?;
                for (i, x459) in x457.as_array().into_iter().flatten().enumerate() {
                    let at460 = &At::Index(at458, i);
                    check_template_mount_slot(x459, at460)?;
                }
            }
            "tools_release" => {
                let matched = usize::from(check_tools_release_name(x457, at458).is_ok())
                    + usize::from(x457.is_null());
                refuse(
                    matched != 1,
                    at458,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "published" => {
                refuse(!(x457.is_boolean()), at458, "not boolean")?;
            }
            "startups" => {
                refuse(!(x457.is_array()), at458, "not array")?;
                refuse(items_above(x457, 8), at458, "more than 8 items")?;
                for (i, x461) in x457.as_array().into_iter().flatten().enumerate() {
                    let at462 = &At::Index(at458, i);
                    check_startup_checkpoint(x461, at462)?;
                }
            }
            "coverage" => {
                refuse(!(x457.is_array()), at458, "not array")?;
                for (i, x463) in x457.as_array().into_iter().flatten().enumerate() {
                    let at464 = &At::Index(at458, i);
                    check_template_coverage(x463, at464)?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x457)), at458, "not integer")?;
                refuse(below(x457, 0), at458, "below 0")?;
            }
            "runtime" => {
                check_template_runtime(x457, at458)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x457)), at458, "not integer")?;
                refuse(below(x457, 0), at458, "below 0")?;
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
    for (k465, x466) in v.as_object().into_iter().flatten() {
        let at467 = &At::Key(at, k465);
        match k465.as_str() {
            "versions" => {
                refuse(!(x466.is_array()), at467, "not array")?;
                for (i, x468) in x466.as_array().into_iter().flatten().enumerate() {
                    let at469 = &At::Index(at467, i);
                    check_template_version(x468, at469)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x466, at467)?;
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
    for (k470, x471) in v.as_object().into_iter().flatten() {
        let at472 = &At::Key(at, k470);
        match k470.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x471)), at472, "not integer")?;
                refuse(below(x471, 1), at472, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x471)), at472, "not integer")?;
                refuse(below(x471, 1), at472, "below 1")?;
            }
            _ => {
                return at472.fail("unknown field");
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
    for (k473, x474) in v.as_object().into_iter().flatten() {
        let at475 = &At::Key(at, k473);
        match k473.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x474) || x474.is_null()),
                    at475,
                    "not integer or null",
                )?;
                refuse(below(x474, 1), at475, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x474) || x474.is_null()),
                    at475,
                    "not integer or null",
                )?;
                refuse(below(x474, 1), at475, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x474)), at475, "not integer")?;
                refuse(below(x474, 1), at475, "below 1")?;
                refuse(above(x474, 3600), at475, "above 3600")?;
            }
            _ => {
                return at475.fail("unknown field");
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
    for (k476, x477) in v.as_object().into_iter().flatten() {
        let at478 = &At::Key(at, k476);
        match k476.as_str() {
            "toolkit_id" => {
                check_artifact_id(x477, at478)?;
            }
            "state" => {
                check_toolkit_state(x477, at478)?;
            }
            "digest" => {
                check_image_digest(x477, at478)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x477)), at478, "not integer")?;
                refuse(below(x477, 1), at478, "below 1")?;
            }
            "pushed" => {
                refuse(!(x477.is_boolean()), at478, "not boolean")?;
            }
            "description" => {
                refuse(!(x477.is_string()), at478, "not string")?;
                refuse(
                    chars_above(x477, 1024),
                    at478,
                    "longer than 1024 characters",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x477)), at478, "not integer")?;
                refuse(below(x477, 0), at478, "below 0")?;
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
    for (k479, x480) in v.as_object().into_iter().flatten() {
        let at481 = &At::Key(at, k479);
        match k479.as_str() {
            "toolkit" => {
                check_toolkit(x480, at481)?;
            }
            "operation" => {
                check_operation(x480, at481)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k482, x483) in v.as_object().into_iter().flatten() {
        let at484 = &At::Key(at, k482);
        match k482.as_str() {
            "pushed" => {
                refuse(!(x483.is_boolean()), at484, "not boolean")?;
            }
            _ => {
                return at484.fail("unknown field");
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
    for (k485, x486) in v.as_object().into_iter().flatten() {
        let at487 = &At::Key(at, k485);
        match k485.as_str() {
            "toolkits" => {
                refuse(!(x486.is_array()), at487, "not array")?;
                for (i, x488) in x486.as_array().into_iter().flatten().enumerate() {
                    let at489 = &At::Index(at487, i);
                    check_toolkit(x488, at489)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x486, at487)?;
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
    for (k490, x491) in v.as_object().into_iter().flatten() {
        let at492 = &At::Key(at, k490);
        match k490.as_str() {
            "toolkit" => {
                check_artifact_id(x491, at492)?;
            }
            "path" => {
                refuse(!(x491.is_string()), at492, "not string")?;
                refuse(chars_below(x491, 2), at492, "shorter than 2 characters")?;
                refuse(
                    chars_above(x491, 4096),
                    at492,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_mount_mode(x491, at492)?;
            }
            _ => {
                return at492.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k493, x494) in v.as_object().into_iter().flatten() {
        let at495 = &At::Key(at, k493);
        match k493.as_str() {
            "uid" => {
                refuse(!(is_integer(x494)), at495, "not integer")?;
                refuse(below(x494, 0), at495, "below 0")?;
                refuse(above(x494, 4294967294), at495, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x494)), at495, "not integer")?;
                refuse(below(x494, 0), at495, "below 0")?;
                refuse(above(x494, 4294967294), at495, "above 4294967294")?;
            }
            _ => {
                return at495.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    for (k496, x497) in v.as_object().into_iter().flatten() {
        let at498 = &At::Key(at, k496);
        match k496.as_str() {
            "source" => {
                check_toolkit_source(x497, at498)?;
            }
            "format" => {
                check_toolkit_format(x497, at498)?;
            }
            "extract" => {
                refuse(!(x497.is_boolean()), at498, "not boolean")?;
            }
            "owner" => {
                check_toolkit_owner(x497, at498)?;
            }
            "pushed" => {
                refuse(!(x497.is_boolean()), at498, "not boolean")?;
            }
            "description" => {
                refuse(!(x497.is_string()), at498, "not string")?;
                refuse(
                    chars_above(x497, 1024),
                    at498,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at498.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k499, x500) in v.as_object().into_iter().flatten() {
        let at501 = &At::Key(at, k499);
        match k499.as_str() {
            "url" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 8), at501, "shorter than 8 characters")?;
                refuse(
                    chars_above(x500, 4096),
                    at501,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 8), at501, "shorter than 8 characters")?;
                refuse(
                    chars_above(x500, 1024),
                    at501,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 1), at501, "shorter than 1 characters")?;
                refuse(chars_above(x500, 64), at501, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 1), at501, "shorter than 1 characters")?;
                refuse(chars_above(x500, 256), at501, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 1), at501, "shorter than 1 characters")?;
                refuse(
                    chars_above(x500, 1024),
                    at501,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 1), at501, "shorter than 1 characters")?;
                refuse(
                    chars_above(x500, 4096),
                    at501,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at501.fail("unknown field");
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
    for (k502, x503) in v.as_object().into_iter().flatten() {
        let at504 = &At::Key(at, k502);
        match k502.as_str() {
            "expected_epoch" => {
                refuse(!(x503.is_string()), at504, "not string")?;
                refuse(!fits(&RE_2, x503), at504, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 0), at504, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x503, at504)?;
            }
            "env" => {
                check_env(x503, at504)?;
            }
            "remove" => {
                refuse(!(x503.is_array()), at504, "not array")?;
                refuse(items_above(x503, 128), at504, "more than 128 items")?;
                refuse(!unique(x503), at504, "items repeat")?;
                for (i, x505) in x503.as_array().into_iter().flatten().enumerate() {
                    let at506 = &At::Index(at504, i);
                    refuse(!(x505.is_string()), at506, "not string")?;
                    refuse(chars_above(x505, 256), at506, "longer than 256 characters")?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 0), at504, "below 0")?;
                refuse(above(x503, 4294967294), at504, "above 4294967294")?;
            }
            _ => {
                return at504.fail("unknown field");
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
    for (k507, x508) in v.as_object().into_iter().flatten() {
        let at509 = &At::Key(at, k507);
        match k507.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x508)), at509, "not integer")?;
                refuse(below(x508, 1), at509, "below 1")?;
            }
            "policy" => {
                check_network_policy_selection(x508, at509)?;
            }
            _ => {
                return at509.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k510, x511) in v.as_object().into_iter().flatten() {
        let at512 = &At::Key(at, k510);
        match k510.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x511)), at512, "not integer")?;
                refuse(below(x511, 1), at512, "below 1")?;
                refuse(above(x511, 32), at512, "above 32")?;
            }
            _ => {
                return at512.fail("unknown field");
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
    for (k513, x514) in v.as_object().into_iter().flatten() {
        let at515 = &At::Key(at, k513);
        match k513.as_str() {
            "reason" => {
                refuse(!(x514.is_string()), at515, "not string")?;
                refuse(
                    !(matches!(
                        x514.as_str(),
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
                    at515,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x514.is_string()), at515, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x514)), at515, "not integer")?;
            }
            _ => {
                return at515.fail("unknown field");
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
    for (k516, x517) in v.as_object().into_iter().flatten() {
        let at518 = &At::Key(at, k516);
        match k516.as_str() {
            "profile_id" => {
                check_warm_profile_id(x517, at518)?;
            }
            "source" => {
                check_warm_source(x517, at518)?;
            }
            "count" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 1), at518, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_network_input(x517, at518).is_ok())
                    + usize::from(x517.is_null());
                refuse(
                    matched != 1,
                    at518,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
            }
            "creating" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
            }
            "frozen_ready" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
            }
            "frozen_creating" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x517, at518).is_ok())
                    + usize::from(x517.is_null());
                refuse(
                    matched != 1,
                    at518,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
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
    for (k519, x520) in v.as_object().into_iter().flatten() {
        let at521 = &At::Key(at, k519);
        match k519.as_str() {
            "profiles" => {
                refuse(!(x520.is_array()), at521, "not array")?;
                for (i, x522) in x520.as_array().into_iter().flatten().enumerate() {
                    let at523 = &At::Index(at521, i);
                    check_warm_profile(x522, at523)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x520, at521)?;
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
    for (k524, x525) in v.as_object().into_iter().flatten() {
        let at526 = &At::Key(at, k524);
        match k524.as_str() {
            "source" => {
                check_warm_source(x525, at526)?;
            }
            "count" => {
                refuse(!(is_integer(x525)), at526, "not integer")?;
                refuse(below(x525, 1), at526, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x525)), at526, "not integer")?;
                refuse(below(x525, 0), at526, "below 0")?;
            }
            "network" => {
                check_network_input(x525, at526)?;
            }
            _ => {
                return at526.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k527, x528) in v.as_object().into_iter().flatten() {
        let at529 = &At::Key(at, k527);
        match k527.as_str() {
            "kind" => {
                refuse(!(x528.is_string()), at529, "not string")?;
                refuse(
                    !(matches!(x528.as_str(), Some("restore"))),
                    at529,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x528.is_string()), at529, "not string")?;
                refuse(chars_below(x528, 1), at529, "shorter than 1 characters")?;
                refuse(chars_above(x528, 256), at529, "longer than 256 characters")?;
            }
            _ => {
                return at529.fail("unknown field");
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

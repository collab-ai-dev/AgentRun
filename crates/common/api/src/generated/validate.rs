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
        "AmendDiskVersionRequest" => check_amend_disk_version_request,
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
        "DataDisk" => check_data_disk,
        "DataPlane" => check_data_plane,
        "Delivery" => check_delivery,
        "Digest" => check_digest,
        "DiskAtime" => check_disk_atime,
        "DiskVersion" => check_disk_version,
        "DiskVersionDurability" => check_disk_version_durability,
        "DiskVersionId" => check_disk_version_id,
        "DiskVersionLabels" => check_disk_version_labels,
        "DiskVersionList" => check_disk_version_list,
        "DiskVersionPage" => check_disk_version_page,
        "DiskVersionRules" => check_disk_version_rules,
        "DiskVersionState" => check_disk_version_state,
        "DiskVersionUploadRefused" => check_disk_version_upload_refused,
        "DiskVersionUsage" => check_disk_version_usage,
        "DiskVersionUsageList" => check_disk_version_usage_list,
        "DiskVersionsRequest" => check_disk_versions_request,
        "DistributionHolders" => check_distribution_holders,
        "DistributionLevel" => check_distribution_level,
        "DurableDiskVersionUsage" => check_durable_disk_version_usage,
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
        "FlowLimits" => check_flow_limits,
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
        "PortTicket" => check_port_ticket,
        "PortTicketRequest" => check_port_ticket_request,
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
        "SandboxIdleReclaimRequest" => check_sandbox_idle_reclaim_request,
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
        "TakeDiskVersionRequest" => check_take_disk_version_request,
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
        "TemplateLayer" => check_template_layer,
        "TemplateList" => check_template_list,
        "TemplateLiveness" => check_template_liveness,
        "TemplateLivenessProbe" => check_template_liveness_probe,
        "TemplateMountSlot" => check_template_mount_slot,
        "TemplateName" => check_template_name,
        "TemplatePlatform" => check_template_platform,
        "TemplatePrimeCommand" => check_template_prime_command,
        "TemplateReadiness" => check_template_readiness,
        "TemplateRef" => check_template_ref,
        "TemplateRegistration" => check_template_registration,
        "TemplateRestart" => check_template_restart,
        "TemplateRuntime" => check_template_runtime,
        "TemplateScratchDisk" => check_template_scratch_disk,
        "TemplateSentryOptions" => check_template_sentry_options,
        "TemplateStart" => check_template_start,
        "TemplateStartupRequest" => check_template_startup_request,
        "TemplateVersion" => check_template_version,
        "TemplateVersionList" => check_template_version_list,
        "TemplateVmShape" => check_template_vm_shape,
        "TenantDiskVersion" => check_tenant_disk_version,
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
    "AmendDiskVersionRequest",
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
    "DataDisk",
    "DataPlane",
    "Delivery",
    "Digest",
    "DiskAtime",
    "DiskVersion",
    "DiskVersionDurability",
    "DiskVersionId",
    "DiskVersionLabels",
    "DiskVersionList",
    "DiskVersionPage",
    "DiskVersionRules",
    "DiskVersionState",
    "DiskVersionUploadRefused",
    "DiskVersionUsage",
    "DiskVersionUsageList",
    "DiskVersionsRequest",
    "DistributionHolders",
    "DistributionLevel",
    "DurableDiskVersionUsage",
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
    "FlowLimits",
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
    "PortTicket",
    "PortTicketRequest",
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
    "SandboxIdleReclaimRequest",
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
    "TakeDiskVersionRequest",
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
    "TemplateLayer",
    "TemplateList",
    "TemplateLiveness",
    "TemplateLivenessProbe",
    "TemplateMountSlot",
    "TemplateName",
    "TemplatePlatform",
    "TemplatePrimeCommand",
    "TemplateReadiness",
    "TemplateRef",
    "TemplateRegistration",
    "TemplateRestart",
    "TemplateRuntime",
    "TemplateScratchDisk",
    "TemplateSentryOptions",
    "TemplateStart",
    "TemplateStartupRequest",
    "TemplateVersion",
    "TemplateVersionList",
    "TemplateVmShape",
    "TenantDiskVersion",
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
    ("DiskVersionDurability", &["local", "uploading", "durable"]),
    (
        "DiskVersionState",
        &["local", "uploading", "durable", "ended", "lost"],
    ),
    ("DiskVersionUploadRefused", &["over_quota", "failed"]),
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
        &[
            "pending",
            "preparing",
            "transferring",
            "applied",
            "closing",
            "closed",
        ],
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
        &RE_12, &RE_13, &RE_14, &RE_15, &RE_16, &RE_17,
    ]
    .iter()
    .all(|r| r.is_some())
}

impl Validated for models::AmendDiskVersionRequest {
    const NAME: &'static str = "AmendDiskVersionRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_amend_disk_version_request(value, &At::Root)
    }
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

impl Validated for models::DataDisk {
    const NAME: &'static str = "DataDisk";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_disk(value, &At::Root)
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

impl Validated for models::DiskVersion {
    const NAME: &'static str = "DiskVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version(value, &At::Root)
    }
}

impl Validated for models::DiskVersionDurability {
    const NAME: &'static str = "DiskVersionDurability";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_durability(value, &At::Root)
    }
}

impl Validated for models::DiskVersionList {
    const NAME: &'static str = "DiskVersionList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_list(value, &At::Root)
    }
}

impl Validated for models::DiskVersionPage {
    const NAME: &'static str = "DiskVersionPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_page(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRules {
    const NAME: &'static str = "DiskVersionRules";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_rules(value, &At::Root)
    }
}

impl Validated for models::DiskVersionState {
    const NAME: &'static str = "DiskVersionState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_state(value, &At::Root)
    }
}

impl Validated for models::DiskVersionUploadRefused {
    const NAME: &'static str = "DiskVersionUploadRefused";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_upload_refused(value, &At::Root)
    }
}

impl Validated for models::DiskVersionUsage {
    const NAME: &'static str = "DiskVersionUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_usage(value, &At::Root)
    }
}

impl Validated for models::DiskVersionUsageList {
    const NAME: &'static str = "DiskVersionUsageList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_usage_list(value, &At::Root)
    }
}

impl Validated for models::DiskVersionsRequest {
    const NAME: &'static str = "DiskVersionsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_versions_request(value, &At::Root)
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

impl Validated for models::DurableDiskVersionUsage {
    const NAME: &'static str = "DurableDiskVersionUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_durable_disk_version_usage(value, &At::Root)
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

impl Validated for models::FlowLimits {
    const NAME: &'static str = "FlowLimits";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_flow_limits(value, &At::Root)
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

impl Validated for models::PortTicket {
    const NAME: &'static str = "PortTicket";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_port_ticket(value, &At::Root)
    }
}

impl Validated for models::PortTicketRequest {
    const NAME: &'static str = "PortTicketRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_port_ticket_request(value, &At::Root)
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

impl Validated for models::SandboxIdleReclaimRequest {
    const NAME: &'static str = "SandboxIdleReclaimRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_idle_reclaim_request(value, &At::Root)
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

impl Validated for models::TakeDiskVersionRequest {
    const NAME: &'static str = "TakeDiskVersionRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_take_disk_version_request(value, &At::Root)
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

impl Validated for models::TemplateLayer {
    const NAME: &'static str = "TemplateLayer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_layer(value, &At::Root)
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

impl Validated for models::TemplatePrimeCommand {
    const NAME: &'static str = "TemplatePrimeCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_prime_command(value, &At::Root)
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

impl Validated for models::TemplateScratchDisk {
    const NAME: &'static str = "TemplateScratchDisk";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_scratch_disk(value, &At::Root)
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

impl Validated for models::TenantDiskVersion {
    const NAME: &'static str = "TenantDiskVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_disk_version(value, &At::Root)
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
static RE_1: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$").ok());
static RE_2: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^sha256:[0-9a-f]{64}$").ok());
static RE_3: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^dv1-ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}-[0-9a-f]{32}$").ok()
});
static RE_4: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").ok());
static RE_5: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,64}$").ok());
static RE_6: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/").ok());
static RE_7: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$").ok());
static RE_8: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9.-]*$").ok());
static RE_9: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").ok());
static RE_10: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_-]{0,63}$").ok());
static RE_11: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").ok());
static RE_12: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
static RE_13: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").ok());
static RE_14: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_15: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{8}$").ok());
static RE_16: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_17: LazyLock<Option<Regex>> =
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

fn check_amend_disk_version_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1, x2) in v.as_object().into_iter().flatten() {
        let at3 = &At::Key(at, k1);
        match k1.as_str() {
            "labels" => {
                check_disk_version_labels(x2, at3)?;
            }
            "keep" => {
                refuse(!(x2.is_boolean()), at3, "not boolean")?;
            }
            "durable" => {
                refuse(!(x2.is_boolean()), at3, "not boolean")?;
            }
            "expires_after_secs" => {
                refuse(!(is_integer(x2)), at3, "not integer")?;
                refuse(below(x2, 0), at3, "below 0")?;
                refuse(above(x2, 3153600000), at3, "above 3153600000")?;
            }
            _ => {
                return at3.fail("unknown field");
            }
        }
    }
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
    for (k4, x5) in v.as_object().into_iter().flatten() {
        let at6 = &At::Key(at, k4);
        match k4.as_str() {
            "generation" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
                refuse(below(x5, 0), at6, "below 0")?;
            }
            "phase" => {
                check_application_phase(x5, at6)?;
            }
            "environment_epoch" => {
                refuse(!(x5.is_string()), at6, "not string")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
                refuse(below(x5, 0), at6, "below 0")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
                refuse(below(x5, 0), at6, "below 0")?;
            }
            "failure" => {
                refuse(!(x5.is_string()), at6, "not string")?;
            }
            "operation_id" => {
                refuse(!(x5.is_string()), at6, "not string")?;
            }
            _ => {
                return at6.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k7, x8) in v.as_object().into_iter().flatten() {
        let at9 = &At::Key(at, k7);
        match k7.as_str() {
            "argv" => {
                refuse(!(x8.is_array()), at9, "not array")?;
                refuse(items_below(x8, 1), at9, "fewer than 1 items")?;
                refuse(items_above(x8, 256), at9, "more than 256 items")?;
                for (i, x10) in x8.as_array().into_iter().flatten().enumerate() {
                    let at11 = &At::Index(at9, i);
                    refuse(!(x10.is_string()), at11, "not string")?;
                    refuse(chars_below(x10, 1), at11, "shorter than 1 characters")?;
                    refuse(chars_above(x10, 4096), at11, "longer than 4096 characters")?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x8)), at9, "not integer")?;
                refuse(below(x8, 100), at9, "below 100")?;
                refuse(above(x8, 60000), at9, "above 60000")?;
            }
            _ => {
                return at9.fail("unknown field");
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
                check_template_ref(x13, at14)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x13)), at14, "not integer")?;
                refuse(below(x13, 1), at14, "below 1")?;
                refuse(above(x13, 32), at14, "above 32")?;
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

fn check_boot_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k15, x16) in v.as_object().into_iter().flatten() {
        let at17 = &At::Key(at, k15);
        match k15.as_str() {
            "kind" => {
                refuse(!(x16.is_string()), at17, "not string")?;
                refuse(
                    !(matches!(x16.as_str(), Some("boot"))),
                    at17,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x16.is_string()), at17, "not string")?;
                refuse(chars_below(x16, 1), at17, "shorter than 1 characters")?;
                refuse(chars_above(x16, 256), at17, "longer than 256 characters")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x16)), at17, "not integer")?;
                refuse(below(x16, 1), at17, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x16)), at17, "not integer")?;
                refuse(below(x16, 1), at17, "below 1")?;
            }
            "vcpus_resize" => {
                check_vcpus_resize(x16, at17)?;
            }
            "mem_resize" => {
                check_mem_resize(x16, at17)?;
            }
            _ => {
                return at17.fail("unknown field");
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
    for (k18, x19) in v.as_object().into_iter().flatten() {
        let at20 = &At::Key(at, k18);
        match k18.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x19, at20)?;
            }
            "ticket" => {
                refuse(!(x19.is_string()), at20, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x19)), at20, "not integer")?;
                refuse(below(x19, 0), at20, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_create_sandbox_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k21, x22) in v.as_object().into_iter().flatten() {
        let at23 = &At::Key(at, k21);
        match k21.as_str() {
            "source" => {
                check_create_source(x22, at23)?;
            }
            "delivery" => {
                check_delivery(x22, at23)?;
            }
            "restart_application" => {
                refuse(!(x22.is_boolean()), at23, "not boolean")?;
            }
            "lifecycle" => {
                check_lifecycle_request(x22, at23)?;
            }
            "network" => {
                check_network_input(x22, at23)?;
            }
            "labels" => {
                check_labels(x22, at23)?;
            }
            "class" => {
                check_sandbox_class(x22, at23)?;
            }
            "limits" => {
                check_limits_request(x22, at23)?;
            }
            "env" => {
                check_env(x22, at23)?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x22)), at23, "not integer")?;
                refuse(below(x22, 1), at23, "below 1")?;
            }
            "mounts" => {
                refuse(!(x22.is_array()), at23, "not array")?;
                refuse(items_above(x22, 16), at23, "more than 16 items")?;
                for (i, x24) in x22.as_array().into_iter().flatten().enumerate() {
                    let at25 = &At::Index(at23, i);
                    check_mount_declaration(x24, at25)?;
                }
            }
            "live_fs" => {
                check_live_fs(x22, at23)?;
            }
            "toolkits" => {
                refuse(!(x22.is_array()), at23, "not array")?;
                refuse(items_above(x22, 8), at23, "more than 8 items")?;
                for (i, x26) in x22.as_array().into_iter().flatten().enumerate() {
                    let at27 = &At::Index(at23, i);
                    check_toolkit_mount_request(x26, at27)?;
                }
            }
            "exports" => {
                refuse(!(x22.is_string()), at23, "not string")?;
                refuse(chars_below(x22, 2), at23, "shorter than 2 characters")?;
                refuse(chars_above(x22, 4096), at23, "longer than 4096 characters")?;
            }
            "data_disk" => {
                check_data_disk(x22, at23)?;
            }
            "disk_versions" => {
                check_disk_versions_request(x22, at23)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x22, at23)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x22, at23)?;
            }
            "idle_reclaim" => {
                check_sandbox_idle_reclaim_request(x22, at23)?;
            }
            "source_policy" => {
                check_source_policy(x22, at23)?;
            }
            _ => {
                return at23.fail("unknown field");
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

fn check_data_disk(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    refuse(missing(v, "size_gib"), at, "missing field size_gib")?;
    for (k28, x29) in v.as_object().into_iter().flatten() {
        let at30 = &At::Key(at, k28);
        match k28.as_str() {
            "path" => {
                refuse(!(x29.is_string()), at30, "not string")?;
                refuse(chars_below(x29, 2), at30, "shorter than 2 characters")?;
                refuse(chars_above(x29, 4096), at30, "longer than 4096 characters")?;
            }
            "size_gib" => {
                refuse(!(is_integer(x29)), at30, "not integer")?;
                refuse(below(x29, 1), at30, "below 1")?;
                refuse(above(x29, 256), at30, "above 256")?;
            }
            "owner" => {
                refuse(!(x29.is_string()), at30, "not string")?;
                refuse(
                    !fits(&RE_1, x29),
                    at30,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x29)), at30, "not integer")?;
                refuse(below(x29, 0), at30, "below 0")?;
                refuse(above(x29, 4095), at30, "above 4095")?;
            }
            "from_version" => {
                check_disk_version_id(x29, at30)?;
            }
            _ => {
                return at30.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "endpoint"), at, "missing field endpoint")?;
    refuse(missing(v, "protocol"), at, "missing field protocol")?;
    for (k31, x32) in v.as_object().into_iter().flatten() {
        let at33 = &At::Key(at, k31);
        match k31.as_str() {
            "mode" => {
                refuse(!(x32.is_string()), at33, "not string")?;
                refuse(
                    !(matches!(x32.as_str(), Some("redirect"))),
                    at33,
                    "not a value of the enumeration",
                )?;
            }
            "endpoint" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            "protocol" => {
                refuse(!(x32.is_string()), at33, "not string")?;
                refuse(
                    !(matches!(x32.as_str(), Some("sandbox-vsock-http-upgrade-v1"))),
                    at33,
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
    for (k34, x35) in v.as_object().into_iter().flatten() {
        let at36 = &At::Key(at, k34);
        match k34.as_str() {
            "warm" => {
                refuse(!(x35.is_string()), at36, "not string")?;
                refuse(
                    !(matches!(x35.as_str(), Some("prefer" | "never"))),
                    at36,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at36.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_2, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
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

fn check_disk_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "sequence"), at, "missing field sequence")?;
    refuse(missing(v, "taken_at_ms"), at, "missing field taken_at_ms")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(missing(v, "keep"), at, "missing field keep")?;
    refuse(missing(v, "durability"), at, "missing field durability")?;
    for (k37, x38) in v.as_object().into_iter().flatten() {
        let at39 = &At::Key(at, k37);
        match k37.as_str() {
            "id" => {
                check_disk_version_id(x38, at39)?;
            }
            "sequence" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 0), at39, "below 0")?;
            }
            "taken_at_ms" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 0), at39, "below 0")?;
            }
            "data_disk_bytes" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 1), at39, "below 1")?;
            }
            "root_disk_bytes" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 1), at39, "below 1")?;
            }
            "labels" => {
                check_disk_version_labels(x38, at39)?;
            }
            "keep" => {
                refuse(!(x38.is_boolean()), at39, "not boolean")?;
            }
            "durability" => {
                check_disk_version_durability(x38, at39)?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 0), at39, "below 0")?;
            }
            "upload_refused" => {
                check_disk_version_upload_refused(x38, at39)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_disk_version_durability(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("local" | "uploading" | "durable"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_version_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_3, v),
        at,
        "does not match ^dv1-ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}-[0-9a-f]{32}$",
    )?;
    Ok(())
}

fn check_disk_version_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 16), at, "more than 16 fields")?;
    for (k40, x41) in v.as_object().into_iter().flatten() {
        let at42 = &At::Key(at, k40);
        refuse(!(x41.is_string()), at42, "not string")?;
        refuse(chars_above(x41, 128), at42, "longer than 128 characters")?;
    }
    Ok(())
}

fn check_disk_version_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k43, x44) in v.as_object().into_iter().flatten() {
        let at45 = &At::Key(at, k43);
        match k43.as_str() {
            "versions" => {
                refuse(!(x44.is_array()), at45, "not array")?;
                for (i, x46) in x44.as_array().into_iter().flatten().enumerate() {
                    let at47 = &At::Index(at45, i);
                    check_tenant_disk_version(x46, at47)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x44, at45)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_disk_version_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    refuse(missing(v, "rules"), at, "missing field rules")?;
    refuse(
        missing(v, "versions_bytes"),
        at,
        "missing field versions_bytes",
    )?;
    refuse(missing(v, "layers"), at, "missing field layers")?;
    for (k48, x49) in v.as_object().into_iter().flatten() {
        let at50 = &At::Key(at, k48);
        match k48.as_str() {
            "versions" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                for (i, x51) in x49.as_array().into_iter().flatten().enumerate() {
                    let at52 = &At::Index(at50, i);
                    check_disk_version(x51, at52)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x49, at50)?;
            }
            "rules" => {
                check_disk_version_rules(x49, at50)?;
            }
            "versions_bytes" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 0), at50, "below 0")?;
            }
            "layers" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 0), at50, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_disk_version_rules(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k53, x54) in v.as_object().into_iter().flatten() {
        let at55 = &At::Key(at, k53);
        match k53.as_str() {
            "keep_last_count" => {
                refuse(!(is_integer(x54)), at55, "not integer")?;
                refuse(below(x54, 1), at55, "below 1")?;
                refuse(above(x54, 4294967295), at55, "above 4294967295")?;
            }
            "keep_last_secs" => {
                refuse(!(is_integer(x54)), at55, "not integer")?;
                refuse(below(x54, 1), at55, "below 1")?;
            }
            "max_bytes" => {
                refuse(!(is_integer(x54)), at55, "not integer")?;
                refuse(below(x54, 1), at55, "below 1")?;
            }
            _ => {
                return at55.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("local" | "uploading" | "durable" | "ended" | "lost")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_version_upload_refused(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("over_quota" | "failed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_version_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "held_bytes"), at, "missing field held_bytes")?;
    refuse(
        missing(v, "held_mib_seconds"),
        at,
        "missing field held_mib_seconds",
    )?;
    refuse(
        missing(v, "dropped_versions"),
        at,
        "missing field dropped_versions",
    )?;
    for (k56, x57) in v.as_object().into_iter().flatten() {
        let at58 = &At::Key(at, k56);
        match k56.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x57, at58)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x57)), at58, "not integer")?;
                refuse(below(x57, 1), at58, "below 1")?;
            }
            "held_bytes" => {
                refuse(!(is_integer(x57)), at58, "not integer")?;
                refuse(below(x57, 0), at58, "below 0")?;
            }
            "held_mib_seconds" => {
                refuse(!(is_integer(x57)), at58, "not integer")?;
                refuse(below(x57, 0), at58, "below 0")?;
            }
            "dropped_versions" => {
                refuse(!(is_integer(x57)), at58, "not integer")?;
                refuse(below(x57, 0), at58, "below 0")?;
            }
            "ended_at_ms" => {
                refuse(!(is_integer(x57)), at58, "not integer")?;
                refuse(below(x57, 0), at58, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_disk_version_usage_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "disks"), at, "missing field disks")?;
    refuse(missing(v, "durable"), at, "missing field durable")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k59, x60) in v.as_object().into_iter().flatten() {
        let at61 = &At::Key(at, k59);
        match k59.as_str() {
            "disks" => {
                refuse(!(x60.is_array()), at61, "not array")?;
                for (i, x62) in x60.as_array().into_iter().flatten().enumerate() {
                    let at63 = &At::Index(at61, i);
                    check_disk_version_usage(x62, at63)?;
                }
            }
            "durable" => {
                check_durable_disk_version_usage(x60, at61)?;
            }
            "next_cursor" => {
                check_next_cursor(x60, at61)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_disk_versions_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k64, x65) in v.as_object().into_iter().flatten() {
        let at66 = &At::Key(at, k64);
        match k64.as_str() {
            "root" => {
                refuse(!(x65.is_boolean()), at66, "not boolean")?;
            }
            "root_from_version" => {
                check_disk_version_id(x65, at66)?;
            }
            "rules" => {
                check_disk_version_rules(x65, at66)?;
            }
            _ => {
                return at66.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_distribution_holders(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k67, x68) in v.as_object().into_iter().flatten() {
        let at69 = &At::Key(at, k67);
        match k67.as_str() {
            "level" => {
                check_distribution_level(x68, at69)?;
            }
            "nodes" => {
                refuse(!(is_integer(x68)), at69, "not integer")?;
                refuse(below(x68, 0), at69, "below 0")?;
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

fn check_durable_disk_version_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    refuse(missing(v, "stored_bytes"), at, "missing field stored_bytes")?;
    refuse(missing(v, "versions_max"), at, "missing field versions_max")?;
    refuse(missing(v, "bytes_max"), at, "missing field bytes_max")?;
    for (k70, x71) in v.as_object().into_iter().flatten() {
        let at72 = &At::Key(at, k70);
        match k70.as_str() {
            "versions" => {
                refuse(!(is_integer(x71)), at72, "not integer")?;
                refuse(below(x71, 0), at72, "below 0")?;
            }
            "stored_bytes" => {
                refuse(!(is_integer(x71)), at72, "not integer")?;
                refuse(below(x71, 0), at72, "below 0")?;
            }
            "versions_max" => {
                refuse(!(is_integer(x71)), at72, "not integer")?;
                refuse(below(x71, 0), at72, "below 0")?;
            }
            "bytes_max" => {
                refuse(!(is_integer(x71)), at72, "not integer")?;
                refuse(below(x71, 0), at72, "below 0")?;
            }
            _ => {}
        }
    }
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
    for (k73, x74) in v.as_object().into_iter().flatten() {
        let at75 = &At::Key(at, k73);
        match k73.as_str() {
            "egress_mode" => {
                check_egress_mode(x74, at75)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x74)), at75, "not integer")?;
                refuse(below(x74, 1), at75, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x74, at75)?;
            }
            "policy_digest" => {
                check_digest(x74, at75)?;
            }
            "policy" => {
                check_network_policy_selection(x74, at75)?;
            }
            "dns" => {
                check_network_dns(x74, at75)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x74)), at75, "not integer")?;
                refuse(below(x74, 1), at75, "below 1")?;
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
    for (k76, x77) in v.as_object().into_iter().flatten() {
        let at78 = &At::Key(at, k76);
        refuse(!(x77.is_string()), at78, "not string")?;
        refuse(
            chars_above(x77, 32768),
            at78,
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
    for (k79, x80) in v.as_object().into_iter().flatten() {
        let at81 = &At::Key(at, k79);
        match k79.as_str() {
            "epoch" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(!fits(&RE_4, x80), at81, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x80)), at81, "not integer")?;
                refuse(below(x80, 0), at81, "below 0")?;
            }
            "names" => {
                refuse(!(x80.is_array()), at81, "not array")?;
                refuse(items_above(x80, 128), at81, "more than 128 items")?;
                for (i, x82) in x80.as_array().into_iter().flatten().enumerate() {
                    let at83 = &At::Index(at81, i);
                    refuse(!(x82.is_string()), at83, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x80.is_boolean()), at81, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x80.is_boolean()), at81, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x80.is_boolean()), at81, "not boolean")?;
            }
            "envd_pending" => {
                refuse(!(x80.is_boolean()), at81, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(!fits(&RE_4, x80), at81, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(chars_above(x80, 4096), at81, "longer than 4096 characters")?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x80)), at81, "not integer")?;
                refuse(below(x80, 0), at81, "below 0")?;
                refuse(above(x80, 4294967294), at81, "above 4294967294")?;
            }
            _ => {
                return at81.fail("unknown field");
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
    for (k84, x85) in v.as_object().into_iter().flatten() {
        let at86 = &At::Key(at, k84);
        match k84.as_str() {
            "code" => {
                check_error_code(x85, at86)?;
            }
            "message" => {
                refuse(!(x85.is_string()), at86, "not string")?;
            }
            "retryable" => {
                refuse(!(x85.is_boolean()), at86, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x85.is_string()), at86, "not string")?;
                refuse(!fits(&RE_4, x85), at86, "does not match ^[0-9a-f]{32}$")?;
            }
            "sandbox_ids" => {
                refuse(!(x85.is_array()), at86, "not array")?;
                for (i, x87) in x85.as_array().into_iter().flatten().enumerate() {
                    let at88 = &At::Index(at86, i);
                    check_sandbox_id(x87, at88)?;
                }
            }
            "retry_after_ms" => {
                refuse(!(is_integer(x85)), at86, "not integer")?;
                refuse(below(x85, 0), at86, "below 0")?;
            }
            "replicated_at_ms" => {
                refuse(!(is_integer(x85)), at86, "not integer")?;
                refuse(below(x85, 0), at86, "below 0")?;
            }
            "reason" => {
                refuse(!(x85.is_string()), at86, "not string")?;
                refuse(chars_above(x85, 64), at86, "longer than 64 characters")?;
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
    for (k89, x90) in v.as_object().into_iter().flatten() {
        let at91 = &At::Key(at, k89);
        match k89.as_str() {
            "kind" => {
                refuse(!(x90.is_string()), at91, "not string")?;
                refuse(
                    !(matches!(x90.as_str(), Some("exec"))),
                    at91,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x90.is_array()), at91, "not array")?;
                refuse(items_below(x90, 1), at91, "fewer than 1 items")?;
                refuse(items_above(x90, 256), at91, "more than 256 items")?;
                for (i, x92) in x90.as_array().into_iter().flatten().enumerate() {
                    let at93 = &At::Index(at91, i);
                    refuse(!(x92.is_string()), at93, "not string")?;
                    refuse(chars_below(x92, 1), at93, "shorter than 1 characters")?;
                    refuse(chars_above(x92, 4096), at93, "longer than 4096 characters")?;
                }
            }
            _ => {
                return at91.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_execution_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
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
    for (k94, x95) in v.as_object().into_iter().flatten() {
        let at96 = &At::Key(at, k94);
        match k94.as_str() {
            "toolkit" => {
                check_artifact_id(x95, at96)?;
            }
            "name" => {
                refuse(!(x95.is_string()), at96, "not string")?;
                refuse(
                    !fits(&RE_5, x95),
                    at96,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_image_digest(x95, at96)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 1), at96, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 0), at96, "below 0")?;
                refuse(above(x95, 23), at96, "above 23")?;
            }
            _ => {
                return at96.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_export_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "as"), at, "missing field as")?;
    for (k97, x98) in v.as_object().into_iter().flatten() {
        let at99 = &At::Key(at, k97);
        match k97.as_str() {
            "toolkit" => {
                check_artifact_id(x98, at99)?;
            }
            "as" => {
                refuse(!(x98.is_string()), at99, "not string")?;
                refuse(
                    !fits(&RE_5, x98),
                    at99,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            _ => {
                return at99.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_flow_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k100, x101) in v.as_object().into_iter().flatten() {
        let at102 = &At::Key(at, k100);
        match k100.as_str() {
            "new_per_sec" => {
                refuse(!(is_integer(x101)), at102, "not integer")?;
                refuse(below(x101, 1), at102, "below 1")?;
            }
            "open" => {
                refuse(!(is_integer(x101)), at102, "not integer")?;
                refuse(below(x101, 1), at102, "below 1")?;
            }
            _ => {
                return at102.fail("unknown field");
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
    for (k103, x104) in v.as_object().into_iter().flatten() {
        let at105 = &At::Key(at, k103);
        match k103.as_str() {
            "code" => {
                check_error_code(x104, at105)?;
            }
            "retryable" => {
                refuse(!(x104.is_boolean()), at105, "not boolean")?;
            }
            "count" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 1), at105, "below 1")?;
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
    for (k106, x107) in v.as_object().into_iter().flatten() {
        let at108 = &At::Key(at, k106);
        match k106.as_str() {
            "requested" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 1), at108, "below 1")?;
            }
            "ready" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
            }
            "failed" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
            }
            "ready_nodes" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
            }
            "max_ready_per_node" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
            }
            "failures" => {
                refuse(!(x107.is_array()), at108, "not array")?;
                for (i, x109) in x107.as_array().into_iter().flatten().enumerate() {
                    let at110 = &At::Index(at108, i);
                    check_fork_failure(x109, at110)?;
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
    for (k111, x112) in v.as_object().into_iter().flatten() {
        let at113 = &At::Key(at, k111);
        match k111.as_str() {
            "count" => {
                refuse(!(is_integer(x112)), at113, "not integer")?;
                refuse(below(x112, 1), at113, "below 1")?;
            }
            "labels" => {
                check_labels(x112, at113)?;
            }
            "publish" => {
                refuse(!(x112.is_boolean()), at113, "not boolean")?;
            }
            "spread" => {
                check_fork_spread(x112, at113)?;
            }
            "memory_compression" => {
                check_memory_compression(x112, at113)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x112, at113)?;
            }
            "root" => {
                check_rootfs_realizations(x112, at113)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x112)), at113, "not integer")?;
                refuse(below(x112, 100), at113, "below 100")?;
                refuse(above(x112, 600000), at113, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x112.is_boolean()), at113, "not boolean")?;
            }
            _ => {
                return at113.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_fork_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    for (k114, x115) in v.as_object().into_iter().flatten() {
        let at116 = &At::Key(at, k114);
        match k114.as_str() {
            "operation_id" => {
                check_operation_id(x115, at116)?;
            }
            "sandboxes" => {
                refuse(!(x115.is_array()), at116, "not array")?;
                for (i, x117) in x115.as_array().into_iter().flatten().enumerate() {
                    let at118 = &At::Index(at116, i);
                    check_sandbox(x117, at118)?;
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
    for (k119, x120) in v.as_object().into_iter().flatten() {
        let at121 = &At::Key(at, k119);
        match k119.as_str() {
            "max_per_node" => {
                refuse(!(is_integer(x120)), at121, "not integer")?;
                refuse(below(x120, 1), at121, "below 1")?;
            }
            "when_unsatisfiable" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(
                    !(matches!(x120.as_str(), Some("reject" | "relax"))),
                    at121,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at121.fail("unknown field");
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
    for (k122, x123) in v.as_object().into_iter().flatten() {
        let at124 = &At::Key(at, k122);
        match k122.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 0), at124, "below 0")?;
                refuse(above(x123, 1000), at124, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 0), at124, "below 0")?;
                refuse(above(x123, 1000), at124, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 0), at124, "below 0")?;
                refuse(above(x123, 1000), at124, "above 1000")?;
            }
            _ => {
                return at124.fail("unknown field");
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
    for (k125, x126) in v.as_object().into_iter().flatten() {
        let at127 = &At::Key(at, k125);
        match k125.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 0), at127, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 0), at127, "below 0")?;
            }
            "rescued" => {
                refuse(!(x126.is_boolean()), at127, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x126.is_boolean()), at127, "not boolean")?;
            }
            _ => {
                return at127.fail("unknown field");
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
    for (k128, x129) in v.as_object().into_iter().flatten() {
        let at130 = &At::Key(at, k128);
        match k128.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x129)), at130, "not integer")?;
                refuse(below(x129, 0), at130, "below 0")?;
            }
            _ => {
                return at130.fail("unknown field");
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
    for (k131, x132) in v.as_object().into_iter().flatten() {
        let at133 = &At::Key(at, k131);
        match k131.as_str() {
            "pid" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 1), at133, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 0), at133, "below 0")?;
            }
            "state" => {
                refuse(!(x132.is_string()), at133, "not string")?;
                refuse(chars_above(x132, 1), at133, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x132.is_string()), at133, "not string")?;
                refuse(chars_above(x132, 64), at133, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 0), at133, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 0), at133, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, 0), at133, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x132)), at133, "not integer")?;
                refuse(below(x132, -1000), at133, "below -1000")?;
                refuse(above(x132, 1000), at133, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x132.is_string()), at133, "not string")?;
                refuse(chars_above(x132, 256), at133, "longer than 256 characters")?;
            }
            _ => {
                return at133.fail("unknown field");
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
    for (k134, x135) in v.as_object().into_iter().flatten() {
        let at136 = &At::Key(at, k134);
        match k134.as_str() {
            "seq" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "trigger" => {
                refuse(!(x135.is_string()), at136, "not string")?;
                refuse(
                    !(matches!(x135.as_str(), Some("timer" | "event"))),
                    at136,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "truncated" => {
                refuse(!(x135.is_boolean()), at136, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x135, at136)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x135, at136)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x135, at136)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x135, at136)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
            }
            "top" => {
                refuse(!(x135.is_array()), at136, "not array")?;
                refuse(items_above(x135, 64), at136, "more than 64 items")?;
                for (i, x137) in x135.as_array().into_iter().flatten().enumerate() {
                    let at138 = &At::Index(at136, i);
                    check_guest_diagnostic_process(x137, at138)?;
                }
            }
            "kills" => {
                refuse(!(x135.is_array()), at136, "not array")?;
                refuse(items_above(x135, 32), at136, "more than 32 items")?;
                for (i, x139) in x135.as_array().into_iter().flatten().enumerate() {
                    let at140 = &At::Index(at136, i);
                    check_guest_oom_kill(x139, at140)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x135.is_array()), at136, "not array")?;
                refuse(items_above(x135, 32), at136, "more than 32 items")?;
                for (i, x141) in x135.as_array().into_iter().flatten().enumerate() {
                    let at142 = &At::Index(at136, i);
                    refuse(!(x141.is_string()), at142, "not string")?;
                    refuse(chars_above(x141, 256), at142, "longer than 256 characters")?;
                }
            }
            _ => {
                return at136.fail("unknown field");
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
    for (k143, x144) in v.as_object().into_iter().flatten() {
        let at145 = &At::Key(at, k143);
        match k143.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            _ => {
                return at145.fail("unknown field");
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
    for (k146, x147) in v.as_object().into_iter().flatten() {
        let at148 = &At::Key(at, k146);
        match k146.as_str() {
            "point" => {
                refuse(!(x147.is_string()), at148, "not string")?;
                refuse(
                    !(matches!(x147.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at148,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x147.is_string()), at148, "not string")?;
                refuse(
                    !(matches!(
                        x147.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at148,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x147.is_string()), at148, "not string")?;
                refuse(
                    !(matches!(
                        x147.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at148,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x147)), at148, "not integer")?;
                refuse(below(x147, 0), at148, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x147)), at148, "not integer")?;
                refuse(below(x147, 0), at148, "below 0")?;
            }
            _ => {
                return at148.fail("unknown field");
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
    for (k149, x150) in v.as_object().into_iter().flatten() {
        let at151 = &At::Key(at, k149);
        match k149.as_str() {
            "pid" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 1), at151, "below 1")?;
            }
            "process" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(chars_above(x150, 64), at151, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 0), at151, "below 0")?;
            }
            "scope" => {
                refuse(!(x150.is_string()), at151, "not string")?;
                refuse(
                    !(matches!(x150.as_str(), Some("cgroup" | "guest" | "early"))),
                    at151,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 0), at151, "below 0")?;
            }
            _ => {
                return at151.fail("unknown field");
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
    for (k152, x153) in v.as_object().into_iter().flatten() {
        let at154 = &At::Key(at, k152);
        match k152.as_str() {
            "name" => {
                refuse(!(x153.is_string()), at154, "not string")?;
                refuse(chars_below(x153, 1), at154, "shorter than 1 characters")?;
                refuse(chars_above(x153, 128), at154, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x153.is_boolean()), at154, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
                refuse(below(x153, 0), at154, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
                refuse(below(x153, 0), at154, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x153, at154)?;
            }
            _ => {
                return at154.fail("unknown field");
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
    for (k155, x156) in v.as_object().into_iter().flatten() {
        let at157 = &At::Key(at, k155);
        match k155.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, -1), at157, "below -1")?;
                refuse(above(x156, 255), at157, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x156.is_boolean()), at157, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x156.is_boolean()), at157, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 0), at157, "below 0")?;
            }
            _ => {
                return at157.fail("unknown field");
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
    for (k158, x159) in v.as_object().into_iter().flatten() {
        let at160 = &At::Key(at, k158);
        match k158.as_str() {
            "kind" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(
                    !(matches!(x159.as_str(), Some("http"))),
                    at160,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x159)), at160, "not integer")?;
                refuse(below(x159, 1), at160, "below 1")?;
                refuse(above(x159, 65535), at160, "above 65535")?;
            }
            "path" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(
                    chars_above(x159, 2048),
                    at160,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_6, x159), at160, "does not match ^/")?;
            }
            _ => {
                return at160.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_image_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_2, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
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
    for (k161, x162) in v.as_object().into_iter().flatten() {
        let at163 = &At::Key(at, k161);
        match k161.as_str() {
            "ticket" => {
                refuse(!(x162.is_string()), at163, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x162)), at163, "not integer")?;
                refuse(below(x162, 0), at163, "below 0")?;
            }
            "url" => {
                refuse(!(x162.is_string()), at163, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_ingress_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k164, x165) in v.as_object().into_iter().flatten() {
        let at166 = &At::Key(at, k164);
        match k164.as_str() {
            "port" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 1), at166, "below 1")?;
                refuse(above(x165, 65535), at166, "above 65535")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 1), at166, "below 1")?;
                refuse(above(x165, 86400), at166, "above 86400")?;
            }
            _ => {
                return at166.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k167, x168) in v.as_object().into_iter().flatten() {
        let at169 = &At::Key(at, k167);
        refuse(!(x168.is_string()), at169, "not string")?;
        refuse(
            chars_above(x168, 4096),
            at169,
            "longer than 4096 characters",
        )?;
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k170, x171) in v.as_object().into_iter().flatten() {
        let at172 = &At::Key(at, k170);
        match k170.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x171) || x171.is_null()),
                    at172,
                    "not integer or null",
                )?;
                refuse(below(x171, 1), at172, "below 1")?;
                refuse(above(x171, 604800), at172, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x171, at172)?;
            }
            "auto_resume" => {
                refuse(!(x171.is_boolean()), at172, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x171, at172)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x171)), at172, "not integer")?;
                refuse(below(x171, 0), at172, "below 0")?;
                refuse(above(x171, 604800), at172, "above 604800")?;
            }
            _ => {
                return at172.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k173, x174) in v.as_object().into_iter().flatten() {
        let at175 = &At::Key(at, k173);
        match k173.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x174)), at175, "not integer")?;
                refuse(below(x174, 1), at175, "below 1")?;
                refuse(above(x174, 604800), at175, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x174, at175)?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x174, at175)?;
            }
            "auto_resume" => {
                refuse(!(x174.is_boolean()), at175, "not boolean")?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x174)), at175, "not integer")?;
                refuse(below(x174, 0), at175, "below 0")?;
                refuse(above(x174, 604800), at175, "above 604800")?;
            }
            _ => {
                return at175.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_limits_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k176, x177) in v.as_object().into_iter().flatten() {
        let at178 = &At::Key(at, k176);
        match k176.as_str() {
            "disk" => {
                check_rate_request(x177, at178)?;
            }
            "egress" => {
                check_rate_request(x177, at178)?;
            }
            "flows" => {
                check_flow_limits(x177, at178)?;
            }
            _ => {
                return at178.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k179, x180) in v.as_object().into_iter().flatten() {
        let at181 = &At::Key(at, k179);
        match k179.as_str() {
            "delivery" => {
                check_live_fs_delivery(x180, at181)?;
            }
            "capture" => {
                check_live_fs_capture(x180, at181)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x180)), at181, "not integer")?;
                refuse(below(x180, 1), at181, "below 1")?;
                refuse(above(x180, 600000), at181, "above 600000")?;
            }
            _ => {
                return at181.fail("unknown field");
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
    for (k182, x183) in v.as_object().into_iter().flatten() {
        let at184 = &At::Key(at, k182);
        match k182.as_str() {
            "kind" => {
                refuse(!(x183.is_string()), at184, "not string")?;
                refuse(
                    !(matches!(x183.as_str(), Some("local_only"))),
                    at184,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at184.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_manifest_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_2, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_mem_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "max_mib"), at, "missing field max_mib")?;
    for (k185, x186) in v.as_object().into_iter().flatten() {
        let at187 = &At::Key(at, k185);
        match k185.as_str() {
            "mode" => {
                check_mem_resize_mode(x186, at187)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x186)), at187, "not integer")?;
                refuse(below(x186, 1), at187, "below 1")?;
            }
            _ => {
                return at187.fail("unknown field");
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
    for (k188, x189) in v.as_object().into_iter().flatten() {
        let at190 = &At::Key(at, k188);
        match k188.as_str() {
            "mode" => {
                check_mount_dax_mode(x189, at190)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
                refuse(below(x189, 2), at190, "below 2")?;
                refuse(above(x189, 1048576), at190, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x189.is_boolean()), at190, "not boolean")?;
            }
            _ => {
                return at190.fail("unknown field");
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
    for (k191, x192) in v.as_object().into_iter().flatten() {
        let at193 = &At::Key(at, k191);
        match k191.as_str() {
            "name" => {
                refuse(!(x192.is_string()), at193, "not string")?;
                refuse(chars_above(x192, 32), at193, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_7, x192),
                    at193,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x192.is_string()), at193, "not string")?;
                refuse(chars_below(x192, 2), at193, "shorter than 2 characters")?;
                refuse(
                    chars_above(x192, 4096),
                    at193,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_mount_source(x192, at193)?;
            }
            "snapshot_policy" => {
                check_mount_snapshot_policy(x192, at193)?;
            }
            "device_profile" => {
                check_mount_device_profile(x192, at193)?;
            }
            "cache" => {
                refuse(!(x192.is_boolean()), at193, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x192)), at193, "not integer")?;
                refuse(below(x192, 1), at193, "below 1")?;
                refuse(above(x192, 3600), at193, "above 3600")?;
            }
            "cache_lookups" => {
                check_mount_cache_lookups(x192, at193)?;
            }
            _ => {
                return at193.fail("unknown field");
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
    for (k194, x195) in v.as_object().into_iter().flatten() {
        let at196 = &At::Key(at, k194);
        match k194.as_str() {
            "dax" => {
                check_mount_dax(x195, at196)?;
            }
            "cache" => {
                check_mount_cache_preset(x195, at196)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x195)), at196, "not integer")?;
                refuse(below(x195, 1), at196, "below 1")?;
                refuse(above(x195, 64), at196, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x195)), at196, "not integer")?;
                refuse(below(x195, 1), at196, "below 1")?;
                refuse(above(x195, 32768), at196, "above 32768")?;
            }
            _ => {
                return at196.fail("unknown field");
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
    for (k197, x198) in v.as_object().into_iter().flatten() {
        let at199 = &At::Key(at, k197);
        match k197.as_str() {
            "kind" => {
                check_mount_source_kind(x198, at199)?;
            }
            "path" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(chars_below(x198, 1), at199, "shorter than 1 characters")?;
                refuse(
                    chars_above(x198, 4096),
                    at199,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(chars_below(x198, 1), at199, "shorter than 1 characters")?;
                refuse(chars_above(x198, 107), at199, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(chars_below(x198, 1), at199, "shorter than 1 characters")?;
                refuse(chars_above(x198, 512), at199, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(chars_above(x198, 64), at199, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_8, x198),
                    at199,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(chars_below(x198, 1), at199, "shorter than 1 characters")?;
                refuse(chars_above(x198, 256), at199, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x198.is_object()), at199, "not object")?;
                for (k200, x201) in x198.as_object().into_iter().flatten() {
                    let at202 = &At::Key(at199, k200);
                    refuse(!(x201.is_string()), at202, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x198)), at199, "not integer")?;
                refuse(below(x198, 1), at199, "below 1")?;
            }
            "fs" => {
                check_mount_ephemeral_fs(x198, at199)?;
            }
            "owner" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(
                    !fits(&RE_1, x198),
                    at199,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x198)), at199, "not integer")?;
                refuse(below(x198, 0), at199, "below 0")?;
                refuse(above(x198, 4095), at199, "above 4095")?;
            }
            "access" => {
                check_mount_access(x198, at199)?;
            }
            "subpath" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(chars_below(x198, 1), at199, "shorter than 1 characters")?;
                refuse(chars_above(x198, 512), at199, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x198.is_string()), at199, "not string")?;
                refuse(
                    !fits(&RE_9, x198),
                    at199,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at199.fail("unknown field");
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
            Some("pending" | "preparing" | "transferring" | "applied" | "closing" | "closed")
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
    for (k203, x204) in v.as_object().into_iter().flatten() {
        let at205 = &At::Key(at, k203);
        match k203.as_str() {
            "run_id" => {
                refuse(!(x204.is_string()), at205, "not string")?;
                refuse(!fits(&RE_4, x204), at205, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x204.is_string()), at205, "not string")?;
                refuse(!fits(&RE_4, x204), at205, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
                refuse(below(x204, 1), at205, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
                refuse(below(x204, 1), at205, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
                refuse(below(x204, 1), at205, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
                refuse(below(x204, 1), at205, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
                refuse(below(x204, 1), at205, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x204, at205)?;
            }
            "active_digest" => {
                check_manifest_digest(x204, at205)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
            }
            "failure" => {
                refuse(!(x204.is_string()), at205, "not string")?;
                refuse(
                    chars_above(x204, 4096),
                    at205,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at205.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k206, x207) in v.as_object().into_iter().flatten() {
        let at208 = &At::Key(at, k206);
        match k206.as_str() {
            "servers" => {
                refuse(!(x207.is_array()), at208, "not array")?;
                refuse(items_below(x207, 1), at208, "fewer than 1 items")?;
                refuse(items_above(x207, 3), at208, "more than 3 items")?;
                refuse(!unique(x207), at208, "items repeat")?;
                for (i, x209) in x207.as_array().into_iter().flatten().enumerate() {
                    let at210 = &At::Index(at208, i);
                    check_network_dns_server(x209, at210)?;
                }
            }
            _ => {
                return at208.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k211, x212) in v.as_object().into_iter().flatten() {
        let at213 = &At::Key(at, k211);
        match k211.as_str() {
            "address" => {
                refuse(!(x212.is_string()), at213, "not string")?;
                refuse(chars_below(x212, 2), at213, "shorter than 2 characters")?;
                refuse(chars_above(x212, 45), at213, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x212)), at213, "not integer")?;
                refuse(below(x212, 1), at213, "below 1")?;
                refuse(above(x212, 65535), at213, "above 65535")?;
            }
            _ => {
                return at213.fail("unknown field");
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
    for (k214, x215) in v.as_object().into_iter().flatten() {
        let at216 = &At::Key(at, k214);
        match k214.as_str() {
            "egress_mode" => {
                check_egress_mode(x215, at216)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x215)), at216, "not integer")?;
                refuse(below(x215, 1), at216, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x215, at216)?;
            }
            "policy" => {
                check_network_policy_selection(x215, at216)?;
            }
            "dns" => {
                check_network_dns(x215, at216)?;
            }
            _ => {
                return at216.fail("unknown field");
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
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x218, at219)?;
            }
            "rules" => {
                refuse(!(x218.is_array()), at219, "not array")?;
                refuse(items_below(x218, 1), at219, "fewer than 1 items")?;
                refuse(items_above(x218, 1024), at219, "more than 1024 items")?;
                for (i, x220) in x218.as_array().into_iter().flatten().enumerate() {
                    let at221 = &At::Index(at219, i);
                    check_network_policy_rule(x220, at221)?;
                }
            }
            _ => {
                return at219.fail("unknown field");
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
    for (k222, x223) in v.as_object().into_iter().flatten() {
        let at224 = &At::Key(at, k222);
        match k222.as_str() {
            "allow" => {
                check_network_policy_allow(x223, at224)?;
            }
            "deny" => {
                refuse(!(x223.is_array()), at224, "not array")?;
                refuse(items_above(x223, 1024), at224, "more than 1024 items")?;
                for (i, x225) in x223.as_array().into_iter().flatten().enumerate() {
                    let at226 = &At::Index(at224, i);
                    check_network_policy_rule(x225, at226)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x223, at224)?;
            }
            _ => {
                return at224.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_10, v),
        at,
        "does not match ^[a-z][a-z0-9_-]{0,63}$",
    )?;
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k227, x228) in v.as_object().into_iter().flatten() {
        let at229 = &At::Key(at, k227);
        match k227.as_str() {
            "first" => {
                refuse(!(is_integer(x228)), at229, "not integer")?;
                refuse(below(x228, 1), at229, "below 1")?;
                refuse(above(x228, 65535), at229, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x228)), at229, "not integer")?;
                refuse(below(x228, 1), at229, "below 1")?;
                refuse(above(x228, 65535), at229, "above 65535")?;
            }
            _ => {
                return at229.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k230, x231) in v.as_object().into_iter().flatten() {
        let at232 = &At::Key(at, k230);
        match k230.as_str() {
            "policy_id" => {
                check_network_policy_id(x231, at232)?;
            }
            "version" => {
                check_network_policy_version_name(x231, at232)?;
            }
            _ => {
                return at232.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k233, x234) in v.as_object().into_iter().flatten() {
        let at235 = &At::Key(at, k233);
        match k233.as_str() {
            "domains" => {
                refuse(!(x234.is_array()), at235, "not array")?;
                refuse(items_below(x234, 1), at235, "fewer than 1 items")?;
                refuse(items_above(x234, 16384), at235, "more than 16384 items")?;
                for (i, x236) in x234.as_array().into_iter().flatten().enumerate() {
                    let at237 = &At::Index(at235, i);
                    refuse(!(x236.is_string()), at237, "not string")?;
                    refuse(chars_below(x236, 1), at237, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x236, 1024),
                        at237,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x234.is_array()), at235, "not array")?;
                refuse(items_below(x234, 1), at235, "fewer than 1 items")?;
                refuse(items_above(x234, 16384), at235, "more than 16384 items")?;
                for (i, x238) in x234.as_array().into_iter().flatten().enumerate() {
                    let at239 = &At::Index(at235, i);
                    refuse(!(x238.is_string()), at239, "not string")?;
                    refuse(chars_below(x238, 1), at239, "shorter than 1 characters")?;
                    refuse(chars_above(x238, 64), at239, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x234, at235)?;
            }
            "ports" => {
                refuse(!(x234.is_array()), at235, "not array")?;
                refuse(items_below(x234, 1), at235, "fewer than 1 items")?;
                refuse(items_above(x234, 1024), at235, "more than 1024 items")?;
                for (i, x240) in x234.as_array().into_iter().flatten().enumerate() {
                    let at241 = &At::Index(at235, i);
                    check_network_policy_port_range(x240, at241)?;
                }
            }
            _ => {
                return at235.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k242, x243) in v.as_object().into_iter().flatten() {
        let at244 = &At::Key(at, k242);
        match k242.as_str() {
            "restrictions" => {
                refuse(!(x243.is_array()), at244, "not array")?;
                refuse(items_above(x243, 16), at244, "more than 16 items")?;
                refuse(!unique(x243), at244, "items repeat")?;
                for (i, x245) in x243.as_array().into_iter().flatten().enumerate() {
                    let at246 = &At::Index(at244, i);
                    check_network_policy_reference(x245, at246)?;
                }
            }
            "grants" => {
                refuse(!(x243.is_array()), at244, "not array")?;
                refuse(items_above(x243, 16), at244, "more than 16 items")?;
                refuse(!unique(x243), at244, "items repeat")?;
                for (i, x247) in x243.as_array().into_iter().flatten().enumerate() {
                    let at248 = &At::Index(at244, i);
                    check_network_policy_reference(x247, at248)?;
                }
            }
            "inline" => {
                check_network_policy_document(x243, at244)?;
            }
            _ => {
                return at244.fail("unknown field");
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
    for (k249, x250) in v.as_object().into_iter().flatten() {
        let at251 = &At::Key(at, k249);
        match k249.as_str() {
            "policy_id" => {
                check_network_policy_id(x250, at251)?;
            }
            "version" => {
                check_network_policy_version_name(x250, at251)?;
            }
            "digest" => {
                check_digest(x250, at251)?;
            }
            "state" => {
                check_network_policy_version_state(x250, at251)?;
            }
            "document" => {
                check_network_policy_document(x250, at251)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x250)), at251, "not integer")?;
                refuse(below(x250, 0), at251, "below 0")?;
            }
            "revoked_at_ms" => {
                refuse(
                    !(is_integer(x250) || x250.is_null()),
                    at251,
                    "not integer or null",
                )?;
                refuse(below(x250, 0), at251, "below 0")?;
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
    for (k252, x253) in v.as_object().into_iter().flatten() {
        let at254 = &At::Key(at, k252);
        match k252.as_str() {
            "versions" => {
                refuse(!(x253.is_array()), at254, "not array")?;
                for (i, x255) in x253.as_array().into_iter().flatten().enumerate() {
                    let at256 = &At::Index(at254, i);
                    check_network_policy_version(x255, at256)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x253, at254)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_network_policy_version_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_9, v),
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
    for (k257, x258) in v.as_object().into_iter().flatten() {
        let at259 = &At::Key(at, k257);
        match k257.as_str() {
            "restore_format" => {
                check_restore_format(x258, at259)?;
            }
            "cpu_template" => {
                refuse(!(x258.is_string()), at259, "not string")?;
                refuse(chars_below(x258, 1), at259, "shorter than 1 characters")?;
                refuse(chars_above(x258, 512), at259, "longer than 512 characters")?;
            }
            _ => {
                return at259.fail("unknown field");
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
    for (k260, x261) in v.as_object().into_iter().flatten() {
        let at262 = &At::Key(at, k260);
        match k260.as_str() {
            "name" => {
                refuse(!(x261.is_string()), at262, "not string")?;
                refuse(chars_below(x261, 1), at262, "shorter than 1 characters")?;
                refuse(chars_above(x261, 512), at262, "longer than 512 characters")?;
            }
            "copy" => {
                refuse(!(x261.is_string()), at262, "not string")?;
                refuse(chars_below(x261, 1), at262, "shorter than 1 characters")?;
                refuse(chars_above(x261, 512), at262, "longer than 512 characters")?;
            }
            _ => {
                return at262.fail("unknown field");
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
    for (k263, x264) in v.as_object().into_iter().flatten() {
        let at265 = &At::Key(at, k263);
        match k263.as_str() {
            "operation_id" => {
                check_operation_id(x264, at265)?;
            }
            "kind" => {
                check_operation_kind(x264, at265)?;
            }
            "state" => {
                check_operation_state(x264, at265)?;
            }
            "revision" => {
                refuse(!(is_integer(x264)), at265, "not integer")?;
                refuse(below(x264, 1), at265, "below 1")?;
            }
            "resource" => {
                check_operation_resource(x264, at265)?;
            }
            "result" => {
                refuse(
                    !(x264.is_object() || x264.is_null()),
                    at265,
                    "not object or null",
                )?;
            }
            "fork" => {
                check_fork_progress(x264, at265)?;
            }
            "error" => {
                let matched = usize::from(check_error_body(x264, at265).is_ok())
                    + usize::from(x264.is_null());
                refuse(
                    matched != 1,
                    at265,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x264)), at265, "not integer")?;
                refuse(below(x264, 0), at265, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x264)), at265, "not integer")?;
                refuse(below(x264, 0), at265, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_operation_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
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
    for (k266, x267) in v.as_object().into_iter().flatten() {
        let at268 = &At::Key(at, k266);
        match k266.as_str() {
            "kind" => {
                refuse(!(x267.is_string()), at268, "not string")?;
                refuse(
                    !(matches!(x267.as_str(), Some("sandbox" | "template" | "toolkit"))),
                    at268,
                    "not a value of the enumeration",
                )?;
            }
            "id" => {
                refuse(!(x267.is_string()), at268, "not string")?;
                refuse(chars_below(x267, 1), at268, "shorter than 1 characters")?;
                refuse(chars_above(x267, 512), at268, "longer than 512 characters")?;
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
        !fits(&RE_11, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_patch_sandbox_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k269, x270) in v.as_object().into_iter().flatten() {
        let at271 = &At::Key(at, k269);
        match k269.as_str() {
            "labels" => {
                check_labels(x270, at271)?;
            }
            "lifecycle" => {
                check_lifecycle_request(x270, at271)?;
            }
            _ => {
                return at271.fail("unknown field");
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
    for (k272, x273) in v.as_object().into_iter().flatten() {
        let at274 = &At::Key(at, k272);
        match k272.as_str() {
            "kind" => {
                check_pause_kind(x273, at274)?;
            }
            "retention" => {
                check_pause_retention(x273, at274)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x273)), at274, "not integer")?;
                refuse(below(x273, 1), at274, "below 1")?;
            }
            "memory_compression" => {
                check_memory_compression(x273, at274)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x273)), at274, "not integer")?;
                refuse(below(x273, 100), at274, "below 100")?;
                refuse(above(x273, 600000), at274, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x273.is_boolean()), at274, "not boolean")?;
            }
            _ => {
                return at274.fail("unknown field");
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

fn check_port_ticket(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "ticket"), at, "missing field ticket")?;
    refuse(
        missing(v, "expires_at_ms"),
        at,
        "missing field expires_at_ms",
    )?;
    for (k275, x276) in v.as_object().into_iter().flatten() {
        let at277 = &At::Key(at, k275);
        match k275.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x276, at277)?;
            }
            "port" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 1), at277, "below 1")?;
                refuse(above(x276, 65535), at277, "above 65535")?;
            }
            "ticket" => {
                refuse(!(x276.is_string()), at277, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 0), at277, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_port_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k278, x279) in v.as_object().into_iter().flatten() {
        let at280 = &At::Key(at, k278);
        match k278.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x279)), at280, "not integer")?;
                refuse(below(x279, 60), at280, "below 60")?;
                refuse(above(x279, 86400), at280, "above 86400")?;
            }
            _ => {
                return at280.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_publish_template_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k281, x282) in v.as_object().into_iter().flatten() {
        let at283 = &At::Key(at, k281);
        match k281.as_str() {
            "name" => {
                check_template_name(x282, at283)?;
            }
            "origin" => {
                check_origin_id(x282, at283)?;
            }
            "start" => {
                check_template_start(x282, at283)?;
            }
            "object_compression" => {
                check_object_compression(x282, at283)?;
            }
            "published" => {
                refuse(!(x282.is_boolean()), at283, "not boolean")?;
            }
            "grants" => {
                refuse(!(x282.is_array()), at283, "not array")?;
                refuse(items_above(x282, 1024), at283, "more than 1024 items")?;
                refuse(!unique(x282), at283, "items repeat")?;
                for (i, x284) in x282.as_array().into_iter().flatten().enumerate() {
                    let at285 = &At::Index(at283, i);
                    check_tenant_id(x284, at285)?;
                }
            }
            "memory" => {
                refuse(!(x282.is_string()), at283, "not string")?;
                refuse(
                    !(matches!(x282.as_str(), Some("none" | "source"))),
                    at283,
                    "not a value of the enumeration",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x282, at283)?;
            }
            "tools_release" => {
                check_tools_release_name(x282, at283)?;
            }
            "drop_page_cache" => {
                refuse(!(x282.is_boolean()), at283, "not boolean")?;
            }
            _ => {
                return at283.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rate_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "bytes_per_sec" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (i, x289) in v.as_array().into_iter().flatten().enumerate() {
        let at290 = &At::Index(at, i);
        check_remote_memory_backend(x289, at290)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k291, x292) in v.as_object().into_iter().flatten() {
        let at293 = &At::Key(at, k291);
        match k291.as_str() {
            "kind" => {
                refuse(!(x292.is_string()), at293, "not string")?;
                refuse(
                    !(matches!(x292.as_str(), Some("remote"))),
                    at293,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x292.is_array()), at293, "not array")?;
                refuse(items_below(x292, 1), at293, "fewer than 1 items")?;
                refuse(items_above(x292, 5), at293, "more than 5 items")?;
                for (i, x294) in x292.as_array().into_iter().flatten().enumerate() {
                    let at295 = &At::Index(at293, i);
                    check_source_class(x294, at295)?;
                }
            }
            _ => {
                return at293.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k296, x297) in v.as_object().into_iter().flatten() {
        let at298 = &At::Key(at, k296);
        match k296.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 1), at298, "below 1")?;
                refuse(above(x297, 32), at298, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 1), at298, "below 1")?;
            }
            _ => {
                return at298.fail("unknown field");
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
    for (k299, x300) in v.as_object().into_iter().flatten() {
        let at301 = &At::Key(at, k299);
        match k299.as_str() {
            "expected_epoch" => {
                refuse(!(x300.is_string()), at301, "not string")?;
                refuse(!fits(&RE_4, x300), at301, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 0), at301, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 0), at301, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 100), at301, "below 100")?;
                refuse(above(x300, 1860000), at301, "above 1860000")?;
            }
            _ => {
                return at301.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k302, x303) in v.as_object().into_iter().flatten() {
        let at304 = &At::Key(at, k302);
        match k302.as_str() {
            "family" => {
                refuse(!(x303.is_string()), at304, "not string")?;
                refuse(chars_below(x303, 1), at304, "shorter than 1 characters")?;
                refuse(chars_above(x303, 512), at304, "longer than 512 characters")?;
            }
            "revision" => {
                refuse(!(is_integer(x303)), at304, "not integer")?;
                refuse(below(x303, 0), at304, "below 0")?;
            }
            "virt" => {
                check_virtualization(x303, at304)?;
            }
            _ => {
                return at304.fail("unknown field");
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
    for (k305, x306) in v.as_object().into_iter().flatten() {
        let at307 = &At::Key(at, k305);
        match k305.as_str() {
            "kind" => {
                refuse(!(x306.is_string()), at307, "not string")?;
                refuse(
                    !(matches!(x306.as_str(), Some("restore"))),
                    at307,
                    "not a value of the enumeration",
                )?;
            }
            "from" => {
                check_restore_from(x306, at307)?;
            }
            "template" => {
                check_template_ref(x306, at307)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x306, at307)?;
            }
            "root" => {
                check_rootfs_realizations(x306, at307)?;
            }
            _ => {
                return at307.fail("unknown field");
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
    for (k308, x309) in v.as_object().into_iter().flatten() {
        let at310 = &At::Key(at, k308);
        match k308.as_str() {
            "restart_application" => {
                refuse(!(x309.is_boolean()), at310, "not boolean")?;
            }
            "placement" => {
                check_resume_placement(x309, at310)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x309, at310)?;
            }
            "root" => {
                check_rootfs_realizations(x309, at310)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
                refuse(above(x309, 32), at310, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
            }
            _ => {
                return at310.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot_id"), at, "missing field snapshot_id")?;
    for (k311, x312) in v.as_object().into_iter().flatten() {
        let at313 = &At::Key(at, k311);
        match k311.as_str() {
            "snapshot_id" => {
                check_artifact_id(x312, at313)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x312, at313)?;
            }
            "root" => {
                check_rootfs_realizations(x312, at313)?;
            }
            _ => {
                return at313.fail("unknown field");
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
    for (i, x314) in v.as_array().into_iter().flatten().enumerate() {
        let at315 = &At::Index(at, i);
        check_rootfs_realization(x314, at315)?;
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
    for (k316, x317) in v.as_object().into_iter().flatten() {
        let at318 = &At::Key(at, k316);
        match k316.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x317, at318)?;
            }
            "tenant_id" => {
                check_tenant_id(x317, at318)?;
            }
            "template" => {
                check_template_ref(x317, at318)?;
            }
            "tools_image" => {
                check_digest(x317, at318)?;
            }
            "state" => {
                check_sandbox_state(x317, at318)?;
            }
            "archived" => {
                refuse(!(x317.is_boolean()), at318, "not boolean")?;
            }
            "execution_id" => {
                refuse(
                    !(x317.is_string() || x317.is_null()),
                    at318,
                    "not string or null",
                )?;
                refuse(!fits(&RE_4, x317), at318, "does not match ^[0-9a-f]{32}$")?;
            }
            "backend" => {
                check_backend(x317, at318)?;
            }
            "cpu_template" => {
                refuse(
                    !(x317.is_string() || x317.is_null()),
                    at318,
                    "not string or null",
                )?;
            }
            "vcpus" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 1), at318, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 1), at318, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 1), at318, "below 1")?;
            }
            "vcpus_resize" => {
                let matched = usize::from(check_vcpus_resize(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mem_resize" => {
                let matched = usize::from(check_mem_resize(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "class" => {
                check_sandbox_class(x317, at318)?;
            }
            "limits" => {
                check_sandbox_limits(x317, at318)?;
            }
            "labels" => {
                check_labels(x317, at318)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x317, at318)?;
            }
            "effective_network" => {
                check_effective_network(x317, at318)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "survives_node_failure" => {
                refuse(!(x317.is_boolean()), at318, "not boolean")?;
            }
            "replicated_at_ms" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 0), at318, "below 0")?;
            }
            "served_from" => {
                check_served_from(x317, at318)?;
            }
            "connect_ticket" => {
                refuse(!(x317.is_string()), at318, "not string")?;
            }
            "ticket_expires_at" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 0), at318, "below 0")?;
            }
            "application_start" => {
                check_application_start(x317, at318)?;
            }
            "mounts" => {
                refuse(!(x317.is_array()), at318, "not array")?;
                refuse(items_above(x317, 64), at318, "more than 64 items")?;
                for (i, x319) in x317.as_array().into_iter().flatten().enumerate() {
                    let at320 = &At::Index(at318, i);
                    check_mount_declaration(x319, at320)?;
                }
            }
            "toolkits" => {
                refuse(!(x317.is_array()), at318, "not array")?;
                refuse(items_above(x317, 8), at318, "more than 8 items")?;
                for (i, x321) in x317.as_array().into_iter().flatten().enumerate() {
                    let at322 = &At::Index(at318, i);
                    check_toolkit_mount_request(x321, at322)?;
                }
            }
            "exports" => {
                refuse(!(x317.is_string()), at318, "not string")?;
                refuse(chars_below(x317, 2), at318, "shorter than 2 characters")?;
                refuse(
                    chars_above(x317, 4096),
                    at318,
                    "longer than 4096 characters",
                )?;
            }
            "data_plane" => {
                check_data_plane(x317, at318)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 0), at318, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 0), at318, "below 0")?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x317) || x317.is_null()),
                    at318,
                    "not integer or null",
                )?;
                refuse(below(x317, 0), at318, "below 0")?;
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
    for (k323, x324) in v.as_object().into_iter().flatten() {
        let at325 = &At::Key(at, k323);
        match k323.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x324, at325)?;
            }
            "samples" => {
                refuse(!(x324.is_array()), at325, "not array")?;
                for (i, x326) in x324.as_array().into_iter().flatten().enumerate() {
                    let at327 = &At::Index(at325, i);
                    check_sandbox_diagnostics_sample(x326, at327)?;
                }
            }
            "truncated" => {
                refuse(!(x324.is_boolean()), at325, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x324.is_array()), at325, "not array")?;
                for (i, x328) in x324.as_array().into_iter().flatten().enumerate() {
                    let at329 = &At::Index(at325, i);
                    check_sandbox_sentry_report(x328, at329)?;
                }
            }
            _ => {
                return at325.fail("unknown field");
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
    for (k330, x331) in v.as_object().into_iter().flatten() {
        let at332 = &At::Key(at, k330);
        match k330.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 1), at332, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 1), at332, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 1), at332, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x331, at332)?;
            }
            "template_ref" => {
                refuse(!(x331.is_string()), at332, "not string")?;
            }
            _ => {
                return at332.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k333, x334) in v.as_object().into_iter().flatten() {
        let at335 = &At::Key(at, k333);
        match k333.as_str() {
            "enabled" => {
                refuse(!(x334.is_boolean()), at335, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x334)), at335, "not integer")?;
                refuse(below(x334, 1), at335, "below 1")?;
                refuse(above(x334, 60), at335, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x334)), at335, "not integer")?;
                refuse(below(x334, 1), at335, "below 1")?;
                refuse(above(x334, 32), at335, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x334)), at335, "not integer")?;
                refuse(below(x334, 0), at335, "below 0")?;
                refuse(above(x334, 100), at335, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x334.is_boolean()), at335, "not boolean")?;
            }
            _ => {
                return at335.fail("unknown field");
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
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "execution_id" => {
                refuse(!(x337.is_string()), at338, "not string")?;
                refuse(!fits(&RE_4, x337), at338, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x337, at338)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x337, at338)?;
            }
            _ => {
                return at338.fail("unknown field");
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
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x340.is_number()), at341, "not number")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "disk_total" => {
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

fn check_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k342, x343) in v.as_object().into_iter().flatten() {
        let at344 = &At::Key(at, k342);
        match k342.as_str() {
            "export_path" => {
                refuse(!(x343.is_string()), at344, "not string")?;
                refuse(chars_below(x343, 2), at344, "shorter than 2 characters")?;
                refuse(
                    chars_above(x343, 4096),
                    at344,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x343.is_array()), at344, "not array")?;
                refuse(items_above(x343, 16), at344, "more than 16 items")?;
                for (i, x345) in x343.as_array().into_iter().flatten().enumerate() {
                    let at346 = &At::Index(at344, i);
                    check_export(x345, at346)?;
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
    for (k347, x348) in v.as_object().into_iter().flatten() {
        let at349 = &At::Key(at, k347);
        match k347.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(items_above(x348, 32), at349, "more than 32 items")?;
                for (i, x350) in x348.as_array().into_iter().flatten().enumerate() {
                    let at351 = &At::Index(at349, i);
                    check_guest_oom_kill(x350, at351)?;
                }
            }
            "supervised" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(items_above(x348, 32), at349, "more than 32 items")?;
                for (i, x352) in x348.as_array().into_iter().flatten().enumerate() {
                    let at353 = &At::Index(at349, i);
                    check_guest_supervised_command(x352, at353)?;
                }
            }
            "hooks" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(items_above(x348, 2), at349, "more than 2 items")?;
                for (i, x354) in x348.as_array().into_iter().flatten().enumerate() {
                    let at355 = &At::Index(at349, i);
                    check_guest_hook_run(x354, at355)?;
                }
            }
            _ => {
                return at349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k356, x357) in v.as_object().into_iter().flatten() {
        let at358 = &At::Key(at, k356);
        match k356.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
                refuse(below(x357, 0), at358, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
                refuse(below(x357, 0), at358, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
                refuse(below(x357, 0), at358, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
                refuse(below(x357, 0), at358, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
                refuse(below(x357, 0), at358, "below 0")?;
            }
            _ => {
                return at358.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_12, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_idle_reclaim_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "after_secs"), at, "missing field after_secs")?;
    for (k359, x360) in v.as_object().into_iter().flatten() {
        let at361 = &At::Key(at, k359);
        match k359.as_str() {
            "after_secs" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 0), at361, "below 0")?;
                refuse(above(x360, 86400), at361, "above 86400")?;
            }
            "min_growth_mib" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 1), at361, "below 1")?;
                refuse(above(x360, 1048576), at361, "above 1048576")?;
            }
            "max_cpu_millicores" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 1), at361, "below 1")?;
                refuse(above(x360, 1000000), at361, "above 1000000")?;
            }
            _ => {
                return at361.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k362, x363) in v.as_object().into_iter().flatten() {
        let at364 = &At::Key(at, k362);
        match k362.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x363, at364).is_ok())
                    + usize::from(x363.is_null());
                refuse(
                    matched != 1,
                    at364,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x363, at364).is_ok())
                    + usize::from(x363.is_null());
                refuse(
                    matched != 1,
                    at364,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x363, at364).is_ok())
                    + usize::from(x363.is_null());
                refuse(
                    matched != 1,
                    at364,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at364.fail("unknown field");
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
    for (k365, x366) in v.as_object().into_iter().flatten() {
        let at367 = &At::Key(at, k365);
        match k365.as_str() {
            "sandboxes" => {
                refuse(!(x366.is_array()), at367, "not array")?;
                for (i, x368) in x366.as_array().into_iter().flatten().enumerate() {
                    let at369 = &At::Index(at367, i);
                    check_sandbox(x368, at369)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x366, at367)?;
            }
            "unreached_nodes" => {
                refuse(!(is_integer(x366)), at367, "not integer")?;
                refuse(below(x366, 0), at367, "below 0")?;
            }
            "anchors_unread" => {
                refuse(!(x366.is_boolean()), at367, "not boolean")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "early_kill" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            _ => {
                return at372.fail("unknown field");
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
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            _ => {
                return at375.fail("unknown field");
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
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x377, at378)?;
            }
            "container" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(
                    chars_above(x377, 1024),
                    at378,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(
                    chars_above(x377, 1048576),
                    at378,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(
                    chars_above(x377, 65536),
                    at378,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x377, at378)?;
            }
            "error" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(
                    chars_above(x377, 1024),
                    at378,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at378.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x380, at381)?;
            }
            "sentries" => {
                refuse(!(x380.is_array()), at381, "not array")?;
                refuse(items_above(x380, 64), at381, "more than 64 items")?;
                for (i, x382) in x380.as_array().into_iter().flatten().enumerate() {
                    let at383 = &At::Index(at381, i);
                    check_sandbox_sentry_dump(x382, at383)?;
                }
            }
            _ => {
                return at381.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k384, x385) in v.as_object().into_iter().flatten() {
        let at386 = &At::Key(at, k384);
        match k384.as_str() {
            "containers" => {
                refuse(!(x385.is_array()), at386, "not array")?;
                refuse(items_above(x385, 64), at386, "more than 64 items")?;
                for (i, x387) in x385.as_array().into_iter().flatten().enumerate() {
                    let at388 = &At::Index(at386, i);
                    refuse(!(x387.is_string()), at388, "not string")?;
                    refuse(
                        chars_above(x387, 1024),
                        at388,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at386.fail("unknown field");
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
    for (k389, x390) in v.as_object().into_iter().flatten() {
        let at391 = &At::Key(at, k389);
        match k389.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x390)), at391, "not integer")?;
                refuse(below(x390, 0), at391, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x390.is_boolean()), at391, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x390)), at391, "not integer")?;
                refuse(below(x390, 0), at391, "below 0")?;
            }
            "stuck" => {
                refuse(!(x390.is_array()), at391, "not array")?;
                refuse(items_above(x390, 1024), at391, "more than 1024 items")?;
                for (i, x392) in x390.as_array().into_iter().flatten().enumerate() {
                    let at393 = &At::Index(at391, i);
                    check_sandbox_sentry_stuck(x392, at393)?;
                }
            }
            _ => {
                return at391.fail("unknown field");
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
    for (k394, x395) in v.as_object().into_iter().flatten() {
        let at396 = &At::Key(at, k394);
        match k394.as_str() {
            "name" => {
                refuse(!(x395.is_string()), at396, "not string")?;
                refuse(chars_above(x395, 128), at396, "longer than 128 characters")?;
            }
            "kind" => {
                refuse(!(x395.is_string()), at396, "not string")?;
                refuse(
                    !(matches!(x395.as_str(), Some("counter" | "gauge"))),
                    at396,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x395.is_object()), at396, "not object")?;
                for (k397, x398) in x395.as_object().into_iter().flatten() {
                    let at399 = &At::Key(at396, k397);
                    refuse(!(x398.is_string()), at399, "not string")?;
                    refuse(chars_above(x398, 256), at399, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x395)), at396, "not integer")?;
                refuse(below(x395, 0), at396, "below 0")?;
            }
            _ => {
                return at396.fail("unknown field");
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
    for (k400, x401) in v.as_object().into_iter().flatten() {
        let at402 = &At::Key(at, k400);
        match k400.as_str() {
            "execution_id" => {
                refuse(!(x401.is_string()), at402, "not string")?;
                refuse(!fits(&RE_4, x401), at402, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x401)), at402, "not integer")?;
                refuse(below(x401, 0), at402, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x401, at402)?;
            }
            "container" => {
                refuse(!(x401.is_string()), at402, "not string")?;
                refuse(
                    chars_above(x401, 1024),
                    at402,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x401.is_string()), at402, "not string")?;
                refuse(
                    chars_above(x401, 65536),
                    at402,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x401)), at402, "not integer")?;
                refuse(below(x401, 0), at402, "below 0")?;
            }
            "metrics" => {
                refuse(!(x401.is_array()), at402, "not array")?;
                refuse(items_above(x401, 4096), at402, "more than 4096 items")?;
                for (i, x403) in x401.as_array().into_iter().flatten().enumerate() {
                    let at404 = &At::Index(at402, i);
                    check_sandbox_sentry_metric(x403, at404)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x401, at402)?;
            }
            "error" => {
                refuse(!(x401.is_string()), at402, "not string")?;
                refuse(
                    chars_above(x401, 1024),
                    at402,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at402.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k405, x406) in v.as_object().into_iter().flatten() {
        let at407 = &At::Key(at, k405);
        match k405.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
                refuse(below(x406, 0), at407, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
            }
            "comm" => {
                refuse(!(x406.is_string()), at407, "not string")?;
                refuse(chars_above(x406, 64), at407, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
                refuse(below(x406, 0), at407, "below 0")?;
            }
            "request" => {
                refuse(!(x406.is_string()), at407, "not string")?;
                refuse(chars_above(x406, 64), at407, "longer than 64 characters")?;
            }
            _ => {
                return at407.fail("unknown field");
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
    for (k408, x409) in v.as_object().into_iter().flatten() {
        let at410 = &At::Key(at, k408);
        match k408.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x409, at410)?;
            }
            "execution_id" => {
                check_execution_id(x409, at410)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x409)), at410, "not integer")?;
                refuse(below(x409, 0), at410, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x409, at410)?;
            }
            "network" => {
                check_sandbox_network_usage(x409, at410)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x409, at410)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x409, at410)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x409)), at410, "not integer")?;
                refuse(below(x409, 0), at410, "below 0")?;
            }
            _ => {
                return at410.fail("unknown field");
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
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "artifact_id" => {
                check_artifact_id(x412, at413)?;
            }
            "tenant_id" => {
                check_tenant_id(x412, at413)?;
            }
            "state" => {
                check_artifact_state(x412, at413)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x412, at413).is_ok())
                    + usize::from(x412.is_null());
                refuse(
                    matched != 1,
                    at413,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x412) || x412.is_null()),
                    at413,
                    "not integer or null",
                )?;
                refuse(below(x412, 1), at413, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x412) || x412.is_null()),
                    at413,
                    "not integer or null",
                )?;
                refuse(below(x412, 1), at413, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x412) || x412.is_null()),
                    at413,
                    "not integer or null",
                )?;
                refuse(below(x412, 1), at413, "below 1")?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 0), at413, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 0), at413, "below 0")?;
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
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "snapshots" => {
                refuse(!(x415.is_array()), at416, "not array")?;
                for (i, x417) in x415.as_array().into_iter().flatten().enumerate() {
                    let at418 = &At::Index(at416, i);
                    check_snapshot(x417, at418)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x415, at416)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_snapshot_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k419, x420) in v.as_object().into_iter().flatten() {
        let at421 = &At::Key(at, k419);
        match k419.as_str() {
            "publish" => {
                refuse(!(x420.is_boolean()), at421, "not boolean")?;
            }
            "memory_compression" => {
                check_memory_compression(x420, at421)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x420)), at421, "not integer")?;
                refuse(below(x420, 100), at421, "below 100")?;
                refuse(above(x420, 600000), at421, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x420.is_boolean()), at421, "not boolean")?;
            }
            _ => {
                return at421.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_snapshot_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    for (k422, x423) in v.as_object().into_iter().flatten() {
        let at424 = &At::Key(at, k422);
        match k422.as_str() {
            "kind" => {
                refuse(!(x423.is_string()), at424, "not string")?;
                refuse(
                    !(matches!(x423.as_str(), Some("snapshot"))),
                    at424,
                    "not a value of the enumeration",
                )?;
            }
            "snapshot" => {
                check_artifact_id(x423, at424)?;
            }
            _ => {
                return at424.fail("unknown field");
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
    for (k425, x426) in v.as_object().into_iter().flatten() {
        let at427 = &At::Key(at, k425);
        match k425.as_str() {
            "artifact_id" => {
                check_artifact_id(x426, at427)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 1), at427, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 1), at427, "below 1")?;
            }
            "built_at_ms" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 0), at427, "below 0")?;
            }
            "class" => {
                check_node_class(x426, at427)?;
            }
            "ready" => {
                refuse(!(x426.is_boolean()), at427, "not boolean")?;
            }
            "nodes" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 0), at427, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_startup_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k428, x429) in v.as_object().into_iter().flatten() {
        let at430 = &At::Key(at, k428);
        match k428.as_str() {
            "kind" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(
                    !(matches!(x429.as_str(), Some("startup"))),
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

fn check_take_disk_version_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k431, x432) in v.as_object().into_iter().flatten() {
        let at433 = &At::Key(at, k431);
        match k431.as_str() {
            "labels" => {
                check_disk_version_labels(x432, at433)?;
            }
            "keep" => {
                refuse(!(x432.is_boolean()), at433, "not boolean")?;
            }
            "durable" => {
                refuse(!(x432.is_boolean()), at433, "not boolean")?;
            }
            "expires_after_secs" => {
                refuse(!(is_integer(x432)), at433, "not integer")?;
                refuse(below(x432, 1), at433, "below 1")?;
                refuse(above(x432, 3153600000), at433, "above 3153600000")?;
            }
            "root" => {
                refuse(!(x432.is_boolean()), at433, "not boolean")?;
            }
            _ => {
                return at433.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k434, x435) in v.as_object().into_iter().flatten() {
        let at436 = &At::Key(at, k434);
        match k434.as_str() {
            "kind" => {
                refuse(!(x435.is_string()), at436, "not string")?;
                refuse(
                    !(matches!(x435.as_str(), Some("tcp"))),
                    at436,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x435)), at436, "not integer")?;
                refuse(below(x435, 1), at436, "below 1")?;
                refuse(above(x435, 65535), at436, "above 65535")?;
            }
            _ => {
                return at436.fail("unknown field");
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
    for (k437, x438) in v.as_object().into_iter().flatten() {
        let at439 = &At::Key(at, k437);
        match k437.as_str() {
            "owner" => {
                check_tenant_id(x438, at439)?;
            }
            "name" => {
                check_template_name(x438, at439)?;
            }
            "latest" => {
                check_template_version(x438, at439)?;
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
    for (k440, x441) in v.as_object().into_iter().flatten() {
        let at442 = &At::Key(at, k440);
        match k440.as_str() {
            "class" => {
                check_node_class(x441, at442)?;
            }
            "nodes" => {
                refuse(!(is_integer(x441)), at442, "not integer")?;
                refuse(below(x441, 1), at442, "below 1")?;
            }
            "covered" => {
                refuse(!(x441.is_boolean()), at442, "not boolean")?;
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
    for (k443, x444) in v.as_object().into_iter().flatten() {
        let at445 = &At::Key(at, k443);
        match k443.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x444)), at445, "not integer")?;
                refuse(below(x444, 1), at445, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x444)), at445, "not integer")?;
                refuse(below(x444, 1), at445, "below 1")?;
            }
            _ => {
                return at445.fail("unknown field");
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
    for (k446, x447) in v.as_object().into_iter().flatten() {
        let at448 = &At::Key(at, k446);
        match k446.as_str() {
            "level" => {
                let matched = usize::from(check_distribution_level(x447, at448).is_ok())
                    + usize::from(x447.is_null());
                refuse(
                    matched != 1,
                    at448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x447.is_boolean()), at448, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x447.is_boolean()), at448, "not boolean")?;
            }
            "wanted_nodes" => {
                refuse(!(is_integer(x447)), at448, "not integer")?;
                refuse(below(x447, 0), at448, "below 0")?;
            }
            "holders" => {
                refuse(!(x447.is_array()), at448, "not array")?;
                for (i, x449) in x447.as_array().into_iter().flatten().enumerate() {
                    let at450 = &At::Index(at448, i);
                    check_distribution_holders(x449, at450)?;
                }
            }
            "flat_disk_nodes" => {
                refuse(!(is_integer(x447)), at448, "not integer")?;
                refuse(below(x447, 0), at448, "below 0")?;
            }
            "flat_memory_nodes" => {
                refuse(!(is_integer(x447)), at448, "not integer")?;
                refuse(below(x447, 0), at448, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    for (k451, x452) in v.as_object().into_iter().flatten() {
        let at453 = &At::Key(at, k451);
        match k451.as_str() {
            "level" => {
                check_distribution_level(x452, at453)?;
            }
            "flat_disk" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            _ => {
                return at453.fail("unknown field");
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
    for (k454, x455) in v.as_object().into_iter().flatten() {
        let at456 = &At::Key(at, k454);
        match k454.as_str() {
            "sha256" => {
                refuse(!(x455.is_string()), at456, "not string")?;
                refuse(!fits(&RE_13, x455), at456, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x455)), at456, "not integer")?;
                refuse(below(x455, 1), at456, "below 1")?;
            }
            _ => {
                return at456.fail("unknown field");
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
    for (k457, x458) in v.as_object().into_iter().flatten() {
        let at459 = &At::Key(at, k457);
        match k457.as_str() {
            "kind" => {
                refuse(!(x458.is_string()), at459, "not string")?;
                refuse(
                    !(matches!(x458.as_str(), Some("uefi"))),
                    at459,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x458, at459)?;
            }
            "firmware_state" => {
                refuse(!(x458.is_string()), at459, "not string")?;
                refuse(
                    !(matches!(x458.as_str(), Some("volatile"))),
                    at459,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x458, at459)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x458, at459)?;
            }
            _ => {
                return at459.fail("unknown field");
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
    for (k460, x461) in v.as_object().into_iter().flatten() {
        let at462 = &At::Key(at, k460);
        match k460.as_str() {
            "action" => {
                check_template_hook_action(x461, at462)?;
            }
            "mode" => {
                check_template_hook_mode(x461, at462)?;
            }
            "on_failure" => {
                check_template_hook_failure(x461, at462)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x461)), at462, "not integer")?;
                refuse(below(x461, 100), at462, "below 100")?;
                refuse(above(x461, 600000), at462, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x461, at462)?;
            }
            _ => {
                return at462.fail("unknown field");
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
    for (k463, x464) in v.as_object().into_iter().flatten() {
        let at465 = &At::Key(at, k463);
        match k463.as_str() {
            "before_checkpoint" => {
                check_template_hook(x464, at465)?;
            }
            "after_restore" => {
                check_template_hook(x464, at465)?;
            }
            _ => {
                return at465.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k466, x467) in v.as_object().into_iter().flatten() {
        let at468 = &At::Key(at, k466);
        match k466.as_str() {
            "kind" => {
                refuse(!(x467.is_string()), at468, "not string")?;
                refuse(
                    !(matches!(x467.as_str(), Some("linux_kernel"))),
                    at468,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at468.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_layer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k469, x470) in v.as_object().into_iter().flatten() {
        let at471 = &At::Key(at, k469);
        match k469.as_str() {
            "digest" => {
                check_digest(x470, at471)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x470)), at471, "not integer")?;
                refuse(below(x470, 0), at471, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k472, x473) in v.as_object().into_iter().flatten() {
        let at474 = &At::Key(at, k472);
        match k472.as_str() {
            "templates" => {
                refuse(!(x473.is_array()), at474, "not array")?;
                for (i, x475) in x473.as_array().into_iter().flatten().enumerate() {
                    let at476 = &At::Index(at474, i);
                    check_template(x475, at476)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x473, at474)?;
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
    for (k477, x478) in v.as_object().into_iter().flatten() {
        let at479 = &At::Key(at, k477);
        match k477.as_str() {
            "probe" => {
                check_template_liveness_probe(x478, at479)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x478)), at479, "not integer")?;
                refuse(below(x478, 1000), at479, "below 1000")?;
                refuse(above(x478, 600000), at479, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x478)), at479, "not integer")?;
                refuse(below(x478, 100), at479, "below 100")?;
                refuse(above(x478, 60000), at479, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x478)), at479, "not integer")?;
                refuse(below(x478, 1), at479, "below 1")?;
                refuse(above(x478, 100), at479, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x478)), at479, "not integer")?;
                refuse(below(x478, 0), at479, "below 0")?;
                refuse(above(x478, 3600000), at479, "above 3600000")?;
            }
            _ => {
                return at479.fail("unknown field");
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
    for (k480, x481) in v.as_object().into_iter().flatten() {
        let at482 = &At::Key(at, k480);
        match k480.as_str() {
            "name" => {
                refuse(!(x481.is_string()), at482, "not string")?;
                refuse(chars_above(x481, 32), at482, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_7, x481),
                    at482,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x481.is_string()), at482, "not string")?;
                refuse(chars_below(x481, 2), at482, "shorter than 2 characters")?;
                refuse(
                    chars_above(x481, 4096),
                    at482,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x481.is_string()), at482, "not string")?;
                refuse(chars_above(x481, 64), at482, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_8, x481),
                    at482,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x481.is_string()), at482, "not string")?;
                refuse(chars_below(x481, 1), at482, "shorter than 1 characters")?;
                refuse(chars_above(x481, 256), at482, "longer than 256 characters")?;
            }
            "access" => {
                check_sandbox_mount_access(x481, at482)?;
            }
            "required" => {
                refuse(!(x481.is_boolean()), at482, "not boolean")?;
            }
            _ => {
                return at482.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_14, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
    )?;
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k483, x484) in v.as_object().into_iter().flatten() {
        let at485 = &At::Key(at, k483);
        match k483.as_str() {
            "os" => {
                refuse(!(x484.is_string()), at485, "not string")?;
                refuse(
                    !(matches!(
                        x484.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at485,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x484.is_string()), at485, "not string")?;
                refuse(
                    !(matches!(x484.as_str(), Some("x86_64" | "aarch64"))),
                    at485,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at485.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_prime_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "argv" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_below(x487, 1), at488, "fewer than 1 items")?;
                refuse(items_above(x487, 256), at488, "more than 256 items")?;
                for (i, x489) in x487.as_array().into_iter().flatten().enumerate() {
                    let at490 = &At::Index(at488, i);
                    refuse(!(x489.is_string()), at490, "not string")?;
                    refuse(chars_below(x489, 1), at490, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x489, 4096),
                        at490,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 100), at488, "below 100")?;
                refuse(above(x487, 600000), at488, "above 600000")?;
            }
            _ => {
                return at488.fail("unknown field");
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
    for (k491, x492) in v.as_object().into_iter().flatten() {
        let at493 = &At::Key(at, k491);
        match k491.as_str() {
            "probe" => {
                check_readiness_probe(x492, at493)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x492)), at493, "not integer")?;
                refuse(below(x492, 100), at493, "below 100")?;
                refuse(above(x492, 60000), at493, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x492)), at493, "not integer")?;
                refuse(below(x492, 1), at493, "below 1")?;
                refuse(above(x492, 1800), at493, "above 1800")?;
            }
            _ => {
                return at493.fail("unknown field");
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
    for (k494, x495) in v.as_object().into_iter().flatten() {
        let at496 = &At::Key(at, k494);
        match k494.as_str() {
            "backend" => {
                check_backend(x495, at496)?;
            }
            "manifest_digest" => {
                check_digest(x495, at496)?;
            }
            "manifest" => {
                refuse(!(x495.is_object()), at496, "not object")?;
            }
            "chain" => {
                refuse(!(x495.is_string()), at496, "not string")?;
                refuse(chars_below(x495, 2), at496, "shorter than 2 characters")?;
                refuse(
                    chars_above(x495, 1048576),
                    at496,
                    "longer than 1048576 characters",
                )?;
            }
            "lower_manifests" => {
                refuse(!(x495.is_array()), at496, "not array")?;
                refuse(items_above(x495, 5), at496, "more than 5 items")?;
                for (i, x497) in x495.as_array().into_iter().flatten().enumerate() {
                    let at498 = &At::Index(at496, i);
                    refuse(!(x497.is_object()), at498, "not object")?;
                }
            }
            "origin" => {
                check_origin_id(x495, at496)?;
            }
            "root" => {
                check_object_copy(x495, at496)?;
            }
            "copies" => {
                refuse(!(x495.is_array()), at496, "not array")?;
                refuse(items_above(x495, 4096), at496, "more than 4096 items")?;
                for (i, x499) in x495.as_array().into_iter().flatten().enumerate() {
                    let at500 = &At::Index(at496, i);
                    check_object_copy(x499, at500)?;
                }
            }
            "start" => {
                check_template_start(x495, at496)?;
            }
            "mount_slots" => {
                refuse(!(x495.is_array()), at496, "not array")?;
                refuse(items_above(x495, 16), at496, "more than 16 items")?;
                for (i, x501) in x495.as_array().into_iter().flatten().enumerate() {
                    let at502 = &At::Index(at496, i);
                    check_template_mount_slot(x501, at502)?;
                }
            }
            "scratch_disks" => {
                refuse(!(x495.is_array()), at496, "not array")?;
                refuse(items_above(x495, 4), at496, "more than 4 items")?;
                for (i, x503) in x495.as_array().into_iter().flatten().enumerate() {
                    let at504 = &At::Index(at496, i);
                    check_template_scratch_disk(x503, at504)?;
                }
            }
            "published" => {
                refuse(!(x495.is_boolean()), at496, "not boolean")?;
            }
            "grants" => {
                refuse(!(x495.is_array()), at496, "not array")?;
                refuse(items_above(x495, 1024), at496, "more than 1024 items")?;
                refuse(!unique(x495), at496, "items repeat")?;
                for (i, x505) in x495.as_array().into_iter().flatten().enumerate() {
                    let at506 = &At::Index(at496, i);
                    check_tenant_id(x505, at506)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x495, at496)?;
            }
            _ => {
                return at496.fail("unknown field");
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
    for (k507, x508) in v.as_object().into_iter().flatten() {
        let at509 = &At::Key(at, k507);
        match k507.as_str() {
            "platform" => {
                check_template_platform(x508, at509)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x508, at509).is_ok())
                    + usize::from(check_template_firmware_boot(x508, at509).is_ok());
                refuse(
                    matched != 1,
                    at509,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at509.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_scratch_disk(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "fs"), at, "missing field fs")?;
    for (k510, x511) in v.as_object().into_iter().flatten() {
        let at512 = &At::Key(at, k510);
        match k510.as_str() {
            "size_bytes" => {
                refuse(!(is_integer(x511)), at512, "not integer")?;
                refuse(below(x511, 1), at512, "below 1")?;
            }
            "fs" => {
                check_mount_ephemeral_fs(x511, at512)?;
            }
            _ => {
                return at512.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k513, x514) in v.as_object().into_iter().flatten() {
        let at515 = &At::Key(at, k513);
        match k513.as_str() {
            "cpu_mitigations" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "multicast" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "urgent_data" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "congestion_control" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "socket_timestamps" => {
                refuse(!(x514.is_boolean()), at515, "not boolean")?;
            }
            "network_namespaces_max" => {
                refuse(!(is_integer(x514)), at515, "not integer")?;
                refuse(below(x514, 0), at515, "below 0")?;
                refuse(above(x514, 64), at515, "above 64")?;
            }
            _ => {
                return at515.fail("unknown field");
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
    for (k516, x517) in v.as_object().into_iter().flatten() {
        let at518 = &At::Key(at, k516);
        match k516.as_str() {
            "stop" => {
                check_application_stop(x517, at518)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
                refuse(above(x517, 4294967294), at518, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x517.is_array()), at518, "not array")?;
                refuse(items_below(x517, 1), at518, "fewer than 1 items")?;
                refuse(items_above(x517, 256), at518, "more than 256 items")?;
                for (i, x519) in x517.as_array().into_iter().flatten().enumerate() {
                    let at520 = &At::Index(at518, i);
                    refuse(!(x519.is_string()), at520, "not string")?;
                    refuse(chars_below(x519, 1), at520, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x519, 4096),
                        at520,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x517.is_object()), at518, "not object")?;
                refuse(fields_above(x517, 128), at518, "more than 128 fields")?;
                for (k521, x522) in x517.as_object().into_iter().flatten() {
                    let at523 = &At::Key(at518, k521);
                    refuse(!(x522.is_string()), at523, "not string")?;
                    refuse(
                        chars_above(x522, 32768),
                        at523,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x517, at518).is_ok())
                    + usize::from(x517.is_null());
                refuse(
                    matched != 1,
                    at518,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x517, at518).is_ok())
                    + usize::from(x517.is_null());
                refuse(
                    matched != 1,
                    at518,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x517, at518)?;
            }
            "liveness" => {
                check_template_liveness(x517, at518)?;
            }
            "restart" => {
                check_template_restart(x517, at518)?;
            }
            "envd" => {
                refuse(!(x517.is_boolean()), at518, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x517.is_boolean()), at518, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x517, at518)?;
            }
            "disk_atime" => {
                check_disk_atime(x517, at518)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 1), at518, "below 1")?;
                refuse(above(x517, 1048576), at518, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x517, at518)?;
            }
            "prime" => {
                refuse(!(x517.is_array()), at518, "not array")?;
                refuse(items_below(x517, 1), at518, "fewer than 1 items")?;
                refuse(items_above(x517, 32), at518, "more than 32 items")?;
                for (i, x524) in x517.as_array().into_iter().flatten().enumerate() {
                    let at525 = &At::Index(at518, i);
                    check_template_prime_command(x524, at525)?;
                }
            }
            _ => {
                return at518.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k526, x527) in v.as_object().into_iter().flatten() {
        let at528 = &At::Key(at, k526);
        match k526.as_str() {
            "version" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 1), at528, "below 1")?;
                refuse(above(x527, 4294967295), at528, "above 4294967295")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 1), at528, "below 1")?;
                refuse(above(x527, 32), at528, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 1), at528, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x527, at528)?;
            }
            "node_class" => {
                check_node_class(x527, at528)?;
            }
            "memory_compression" => {
                check_memory_compression(x527, at528)?;
            }
            "hydrate" => {
                refuse(!(x527.is_boolean()), at528, "not boolean")?;
            }
            _ => {
                return at528.fail("unknown field");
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
        missing(v, "scratch_disks"),
        at,
        "missing field scratch_disks",
    )?;
    refuse(
        missing(v, "tools_release"),
        at,
        "missing field tools_release",
    )?;
    refuse(missing(v, "published"), at, "missing field published")?;
    refuse(missing(v, "startups"), at, "missing field startups")?;
    refuse(missing(v, "layers"), at, "missing field layers")?;
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    refuse(
        missing(v, "created_at_ms"),
        at,
        "missing field created_at_ms",
    )?;
    for (k529, x530) in v.as_object().into_iter().flatten() {
        let at531 = &At::Key(at, k529);
        match k529.as_str() {
            "owner" => {
                check_tenant_id(x530, at531)?;
            }
            "name" => {
                check_template_name(x530, at531)?;
            }
            "version" => {
                refuse(!(is_integer(x530)), at531, "not integer")?;
                refuse(below(x530, 1), at531, "below 1")?;
                refuse(above(x530, 4294967295), at531, "above 4294967295")?;
            }
            "backend" => {
                check_backend(x530, at531)?;
            }
            "manifest_digest" => {
                check_digest(x530, at531)?;
            }
            "origin" => {
                check_origin_id(x530, at531)?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x530, at531).is_ok())
                    + usize::from(x530.is_null());
                refuse(
                    matched != 1,
                    at531,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mount_slots" => {
                refuse(!(x530.is_array()), at531, "not array")?;
                refuse(items_above(x530, 16), at531, "more than 16 items")?;
                for (i, x532) in x530.as_array().into_iter().flatten().enumerate() {
                    let at533 = &At::Index(at531, i);
                    check_template_mount_slot(x532, at533)?;
                }
            }
            "scratch_disks" => {
                refuse(!(x530.is_array()), at531, "not array")?;
                refuse(items_above(x530, 4), at531, "more than 4 items")?;
                for (i, x534) in x530.as_array().into_iter().flatten().enumerate() {
                    let at535 = &At::Index(at531, i);
                    check_template_scratch_disk(x534, at535)?;
                }
            }
            "tools_release" => {
                let matched = usize::from(check_tools_release_name(x530, at531).is_ok())
                    + usize::from(x530.is_null());
                refuse(
                    matched != 1,
                    at531,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "published" => {
                refuse(!(x530.is_boolean()), at531, "not boolean")?;
            }
            "startups" => {
                refuse(!(x530.is_array()), at531, "not array")?;
                refuse(items_above(x530, 8), at531, "more than 8 items")?;
                for (i, x536) in x530.as_array().into_iter().flatten().enumerate() {
                    let at537 = &At::Index(at531, i);
                    check_startup_checkpoint(x536, at537)?;
                }
            }
            "coverage" => {
                refuse(!(x530.is_array()), at531, "not array")?;
                for (i, x538) in x530.as_array().into_iter().flatten().enumerate() {
                    let at539 = &At::Index(at531, i);
                    check_template_coverage(x538, at539)?;
                }
            }
            "layers" => {
                refuse(!(x530.is_array()), at531, "not array")?;
                refuse(items_above(x530, 4), at531, "more than 4 items")?;
                for (i, x540) in x530.as_array().into_iter().flatten().enumerate() {
                    let at541 = &At::Index(at531, i);
                    check_template_layer(x540, at541)?;
                }
            }
            "disk_digest" => {
                check_digest(x530, at531)?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x530)), at531, "not integer")?;
                refuse(below(x530, 0), at531, "below 0")?;
            }
            "runtime" => {
                check_template_runtime(x530, at531)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x530)), at531, "not integer")?;
                refuse(below(x530, 0), at531, "below 0")?;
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
    for (k542, x543) in v.as_object().into_iter().flatten() {
        let at544 = &At::Key(at, k542);
        match k542.as_str() {
            "versions" => {
                refuse(!(x543.is_array()), at544, "not array")?;
                for (i, x545) in x543.as_array().into_iter().flatten().enumerate() {
                    let at546 = &At::Index(at544, i);
                    check_template_version(x545, at546)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x543, at544)?;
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
    for (k547, x548) in v.as_object().into_iter().flatten() {
        let at549 = &At::Key(at, k547);
        match k547.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x548)), at549, "not integer")?;
                refuse(below(x548, 1), at549, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x548)), at549, "not integer")?;
                refuse(below(x548, 1), at549, "below 1")?;
            }
            _ => {
                return at549.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_disk_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k550, x551) in v.as_object().into_iter().flatten() {
        let at552 = &At::Key(at, k550);
        match k550.as_str() {
            "version" => {
                check_disk_version(x551, at552)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x551, at552)?;
            }
            "state" => {
                check_disk_version_state(x551, at552)?;
            }
            "ended_at_ms" => {
                refuse(!(is_integer(x551)), at552, "not integer")?;
                refuse(below(x551, 0), at552, "below 0")?;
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
    refuse(!fits(&RE_15, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_token_rate(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "burst_secs"), at, "missing field burst_secs")?;
    for (k553, x554) in v.as_object().into_iter().flatten() {
        let at555 = &At::Key(at, k553);
        match k553.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x554) || x554.is_null()),
                    at555,
                    "not integer or null",
                )?;
                refuse(below(x554, 1), at555, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x554) || x554.is_null()),
                    at555,
                    "not integer or null",
                )?;
                refuse(below(x554, 1), at555, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x554)), at555, "not integer")?;
                refuse(below(x554, 1), at555, "below 1")?;
                refuse(above(x554, 3600), at555, "above 3600")?;
            }
            _ => {
                return at555.fail("unknown field");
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
    for (k556, x557) in v.as_object().into_iter().flatten() {
        let at558 = &At::Key(at, k556);
        match k556.as_str() {
            "toolkit_id" => {
                check_artifact_id(x557, at558)?;
            }
            "state" => {
                check_toolkit_state(x557, at558)?;
            }
            "digest" => {
                check_image_digest(x557, at558)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x557)), at558, "not integer")?;
                refuse(below(x557, 1), at558, "below 1")?;
            }
            "pushed" => {
                refuse(!(x557.is_boolean()), at558, "not boolean")?;
            }
            "error" => {
                refuse(!(x557.is_string()), at558, "not string")?;
                refuse(
                    chars_above(x557, 4096),
                    at558,
                    "longer than 4096 characters",
                )?;
            }
            "description" => {
                refuse(!(x557.is_string()), at558, "not string")?;
                refuse(
                    chars_above(x557, 1024),
                    at558,
                    "longer than 1024 characters",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x557)), at558, "not integer")?;
                refuse(below(x557, 0), at558, "below 0")?;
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
    for (k559, x560) in v.as_object().into_iter().flatten() {
        let at561 = &At::Key(at, k559);
        match k559.as_str() {
            "toolkit" => {
                check_toolkit(x560, at561)?;
            }
            "operation" => {
                check_operation(x560, at561)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "pushed" => {
                refuse(!(x563.is_boolean()), at564, "not boolean")?;
            }
            _ => {
                return at564.fail("unknown field");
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
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "toolkits" => {
                refuse(!(x566.is_array()), at567, "not array")?;
                for (i, x568) in x566.as_array().into_iter().flatten().enumerate() {
                    let at569 = &At::Index(at567, i);
                    check_toolkit(x568, at569)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x566, at567)?;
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
    for (k570, x571) in v.as_object().into_iter().flatten() {
        let at572 = &At::Key(at, k570);
        match k570.as_str() {
            "toolkit" => {
                check_artifact_id(x571, at572)?;
            }
            "path" => {
                refuse(!(x571.is_string()), at572, "not string")?;
                refuse(chars_below(x571, 2), at572, "shorter than 2 characters")?;
                refuse(
                    chars_above(x571, 4096),
                    at572,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_mount_mode(x571, at572)?;
            }
            _ => {
                return at572.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "uid" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
                refuse(above(x574, 4294967294), at575, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
                refuse(above(x574, 4294967294), at575, "above 4294967294")?;
            }
            _ => {
                return at575.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    for (k576, x577) in v.as_object().into_iter().flatten() {
        let at578 = &At::Key(at, k576);
        match k576.as_str() {
            "source" => {
                check_toolkit_source(x577, at578)?;
            }
            "format" => {
                check_toolkit_format(x577, at578)?;
            }
            "extract" => {
                refuse(!(x577.is_boolean()), at578, "not boolean")?;
            }
            "owner" => {
                check_toolkit_owner(x577, at578)?;
            }
            "pushed" => {
                refuse(!(x577.is_boolean()), at578, "not boolean")?;
            }
            "description" => {
                refuse(!(x577.is_string()), at578, "not string")?;
                refuse(
                    chars_above(x577, 1024),
                    at578,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at578.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "url" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(chars_below(x580, 8), at581, "shorter than 8 characters")?;
                refuse(
                    chars_above(x580, 4096),
                    at581,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(chars_below(x580, 8), at581, "shorter than 8 characters")?;
                refuse(
                    chars_above(x580, 1024),
                    at581,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(chars_below(x580, 1), at581, "shorter than 1 characters")?;
                refuse(chars_above(x580, 64), at581, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(chars_below(x580, 1), at581, "shorter than 1 characters")?;
                refuse(chars_above(x580, 256), at581, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(chars_below(x580, 1), at581, "shorter than 1 characters")?;
                refuse(
                    chars_above(x580, 1024),
                    at581,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(chars_below(x580, 1), at581, "shorter than 1 characters")?;
                refuse(
                    chars_above(x580, 4096),
                    at581,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at581.fail("unknown field");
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
        !fits(&RE_16, v),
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
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "expected_epoch" => {
                refuse(!(x583.is_string()), at584, "not string")?;
                refuse(!fits(&RE_4, x583), at584, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x583)), at584, "not integer")?;
                refuse(below(x583, 0), at584, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x583, at584)?;
            }
            "env" => {
                check_env(x583, at584)?;
            }
            "remove" => {
                refuse(!(x583.is_array()), at584, "not array")?;
                refuse(items_above(x583, 128), at584, "more than 128 items")?;
                refuse(!unique(x583), at584, "items repeat")?;
                for (i, x585) in x583.as_array().into_iter().flatten().enumerate() {
                    let at586 = &At::Index(at584, i);
                    refuse(!(x585.is_string()), at586, "not string")?;
                    refuse(chars_above(x585, 256), at586, "longer than 256 characters")?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x583)), at584, "not integer")?;
                refuse(below(x583, 0), at584, "below 0")?;
                refuse(above(x583, 4294967294), at584, "above 4294967294")?;
            }
            _ => {
                return at584.fail("unknown field");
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
    for (k587, x588) in v.as_object().into_iter().flatten() {
        let at589 = &At::Key(at, k587);
        match k587.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x588)), at589, "not integer")?;
                refuse(below(x588, 1), at589, "below 1")?;
            }
            "policy" => {
                check_network_policy_selection(x588, at589)?;
            }
            _ => {
                return at589.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k590, x591) in v.as_object().into_iter().flatten() {
        let at592 = &At::Key(at, k590);
        match k590.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x591)), at592, "not integer")?;
                refuse(below(x591, 1), at592, "below 1")?;
                refuse(above(x591, 32), at592, "above 32")?;
            }
            _ => {
                return at592.fail("unknown field");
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
    for (k593, x594) in v.as_object().into_iter().flatten() {
        let at595 = &At::Key(at, k593);
        match k593.as_str() {
            "reason" => {
                refuse(!(x594.is_string()), at595, "not string")?;
                refuse(
                    !(matches!(
                        x594.as_str(),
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
                    at595,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x594.is_string()), at595, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
            }
            _ => {
                return at595.fail("unknown field");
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
    for (k596, x597) in v.as_object().into_iter().flatten() {
        let at598 = &At::Key(at, k596);
        match k596.as_str() {
            "profile_id" => {
                check_warm_profile_id(x597, at598)?;
            }
            "source" => {
                check_warm_source(x597, at598)?;
            }
            "count" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 1), at598, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_network_input(x597, at598).is_ok())
                    + usize::from(x597.is_null());
                refuse(
                    matched != 1,
                    at598,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
            }
            "creating" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
            }
            "frozen_ready" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
            }
            "frozen_creating" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x597, at598).is_ok())
                    + usize::from(x597.is_null());
                refuse(
                    matched != 1,
                    at598,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_warm_profile_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_17, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,62}$",
    )?;
    Ok(())
}

fn check_warm_profile_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "profiles"), at, "missing field profiles")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k599, x600) in v.as_object().into_iter().flatten() {
        let at601 = &At::Key(at, k599);
        match k599.as_str() {
            "profiles" => {
                refuse(!(x600.is_array()), at601, "not array")?;
                for (i, x602) in x600.as_array().into_iter().flatten().enumerate() {
                    let at603 = &At::Index(at601, i);
                    check_warm_profile(x602, at603)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x600, at601)?;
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
    for (k604, x605) in v.as_object().into_iter().flatten() {
        let at606 = &At::Key(at, k604);
        match k604.as_str() {
            "source" => {
                check_warm_source(x605, at606)?;
            }
            "count" => {
                refuse(!(is_integer(x605)), at606, "not integer")?;
                refuse(below(x605, 1), at606, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x605)), at606, "not integer")?;
                refuse(below(x605, 0), at606, "below 0")?;
            }
            "network" => {
                check_network_input(x605, at606)?;
            }
            _ => {
                return at606.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k607, x608) in v.as_object().into_iter().flatten() {
        let at609 = &At::Key(at, k607);
        match k607.as_str() {
            "kind" => {
                refuse(!(x608.is_string()), at609, "not string")?;
                refuse(
                    !(matches!(x608.as_str(), Some("restore"))),
                    at609,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x608.is_string()), at609, "not string")?;
                refuse(chars_below(x608, 1), at609, "shorter than 1 characters")?;
                refuse(chars_above(x608, 256), at609, "longer than 256 characters")?;
            }
            _ => {
                return at609.fail("unknown field");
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

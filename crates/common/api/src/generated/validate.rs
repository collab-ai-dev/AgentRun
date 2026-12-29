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
        "DiskVersionPage" => check_disk_version_page,
        "DiskVersionRules" => check_disk_version_rules,
        "DiskVersionUploadRefused" => check_disk_version_upload_refused,
        "DiskVersionsRequest" => check_disk_versions_request,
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
    "DiskVersionPage",
    "DiskVersionRules",
    "DiskVersionUploadRefused",
    "DiskVersionsRequest",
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
    ("DiskVersionDurability", &["local", "uploading", "durable"]),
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

impl Validated for models::DiskVersionUploadRefused {
    const NAME: &'static str = "DiskVersionUploadRefused";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_upload_refused(value, &At::Root)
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
    for (k43, x44) in v.as_object().into_iter().flatten() {
        let at45 = &At::Key(at, k43);
        match k43.as_str() {
            "versions" => {
                refuse(!(x44.is_array()), at45, "not array")?;
                for (i, x46) in x44.as_array().into_iter().flatten().enumerate() {
                    let at47 = &At::Index(at45, i);
                    check_disk_version(x46, at47)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x44, at45)?;
            }
            "rules" => {
                check_disk_version_rules(x44, at45)?;
            }
            "versions_bytes" => {
                refuse(!(is_integer(x44)), at45, "not integer")?;
                refuse(below(x44, 0), at45, "below 0")?;
            }
            "layers" => {
                refuse(!(is_integer(x44)), at45, "not integer")?;
                refuse(below(x44, 0), at45, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_disk_version_rules(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k48, x49) in v.as_object().into_iter().flatten() {
        let at50 = &At::Key(at, k48);
        match k48.as_str() {
            "keep_last_count" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
                refuse(above(x49, 4294967295), at50, "above 4294967295")?;
            }
            "keep_last_secs" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            "max_bytes" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            _ => {
                return at50.fail("unknown field");
            }
        }
    }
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

fn check_disk_versions_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k51, x52) in v.as_object().into_iter().flatten() {
        let at53 = &At::Key(at, k51);
        match k51.as_str() {
            "root" => {
                refuse(!(x52.is_boolean()), at53, "not boolean")?;
            }
            "root_from_version" => {
                check_disk_version_id(x52, at53)?;
            }
            "rules" => {
                check_disk_version_rules(x52, at53)?;
            }
            _ => {
                return at53.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_distribution_holders(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k54, x55) in v.as_object().into_iter().flatten() {
        let at56 = &At::Key(at, k54);
        match k54.as_str() {
            "level" => {
                check_distribution_level(x55, at56)?;
            }
            "nodes" => {
                refuse(!(is_integer(x55)), at56, "not integer")?;
                refuse(below(x55, 0), at56, "below 0")?;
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
    for (k57, x58) in v.as_object().into_iter().flatten() {
        let at59 = &At::Key(at, k57);
        match k57.as_str() {
            "egress_mode" => {
                check_egress_mode(x58, at59)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x58)), at59, "not integer")?;
                refuse(below(x58, 1), at59, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x58, at59)?;
            }
            "policy_digest" => {
                check_digest(x58, at59)?;
            }
            "policy" => {
                check_network_policy_selection(x58, at59)?;
            }
            "dns" => {
                check_network_dns(x58, at59)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x58)), at59, "not integer")?;
                refuse(below(x58, 1), at59, "below 1")?;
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
    for (k60, x61) in v.as_object().into_iter().flatten() {
        let at62 = &At::Key(at, k60);
        refuse(!(x61.is_string()), at62, "not string")?;
        refuse(
            chars_above(x61, 32768),
            at62,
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
    for (k63, x64) in v.as_object().into_iter().flatten() {
        let at65 = &At::Key(at, k63);
        match k63.as_str() {
            "epoch" => {
                refuse(!(x64.is_string()), at65, "not string")?;
                refuse(!fits(&RE_4, x64), at65, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x64)), at65, "not integer")?;
                refuse(below(x64, 0), at65, "below 0")?;
            }
            "names" => {
                refuse(!(x64.is_array()), at65, "not array")?;
                refuse(items_above(x64, 128), at65, "more than 128 items")?;
                for (i, x66) in x64.as_array().into_iter().flatten().enumerate() {
                    let at67 = &At::Index(at65, i);
                    refuse(!(x66.is_string()), at67, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x64.is_boolean()), at65, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x64.is_boolean()), at65, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x64.is_boolean()), at65, "not boolean")?;
            }
            "envd_pending" => {
                refuse(!(x64.is_boolean()), at65, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x64.is_string()), at65, "not string")?;
                refuse(!fits(&RE_4, x64), at65, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x64.is_string()), at65, "not string")?;
                refuse(chars_above(x64, 4096), at65, "longer than 4096 characters")?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x64)), at65, "not integer")?;
                refuse(below(x64, 0), at65, "below 0")?;
                refuse(above(x64, 4294967294), at65, "above 4294967294")?;
            }
            _ => {
                return at65.fail("unknown field");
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
    for (k68, x69) in v.as_object().into_iter().flatten() {
        let at70 = &At::Key(at, k68);
        match k68.as_str() {
            "code" => {
                check_error_code(x69, at70)?;
            }
            "message" => {
                refuse(!(x69.is_string()), at70, "not string")?;
            }
            "retryable" => {
                refuse(!(x69.is_boolean()), at70, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x69.is_string()), at70, "not string")?;
                refuse(!fits(&RE_4, x69), at70, "does not match ^[0-9a-f]{32}$")?;
            }
            "sandbox_ids" => {
                refuse(!(x69.is_array()), at70, "not array")?;
                for (i, x71) in x69.as_array().into_iter().flatten().enumerate() {
                    let at72 = &At::Index(at70, i);
                    check_sandbox_id(x71, at72)?;
                }
            }
            "retry_after_ms" => {
                refuse(!(is_integer(x69)), at70, "not integer")?;
                refuse(below(x69, 0), at70, "below 0")?;
            }
            "replicated_at_ms" => {
                refuse(!(is_integer(x69)), at70, "not integer")?;
                refuse(below(x69, 0), at70, "below 0")?;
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
    for (k73, x74) in v.as_object().into_iter().flatten() {
        let at75 = &At::Key(at, k73);
        match k73.as_str() {
            "kind" => {
                refuse(!(x74.is_string()), at75, "not string")?;
                refuse(
                    !(matches!(x74.as_str(), Some("exec"))),
                    at75,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x74.is_array()), at75, "not array")?;
                refuse(items_below(x74, 1), at75, "fewer than 1 items")?;
                refuse(items_above(x74, 256), at75, "more than 256 items")?;
                for (i, x76) in x74.as_array().into_iter().flatten().enumerate() {
                    let at77 = &At::Index(at75, i);
                    refuse(!(x76.is_string()), at77, "not string")?;
                    refuse(chars_below(x76, 1), at77, "shorter than 1 characters")?;
                    refuse(chars_above(x76, 4096), at77, "longer than 4096 characters")?;
                }
            }
            _ => {
                return at75.fail("unknown field");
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
    for (k78, x79) in v.as_object().into_iter().flatten() {
        let at80 = &At::Key(at, k78);
        match k78.as_str() {
            "toolkit" => {
                check_artifact_id(x79, at80)?;
            }
            "name" => {
                refuse(!(x79.is_string()), at80, "not string")?;
                refuse(
                    !fits(&RE_5, x79),
                    at80,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_image_digest(x79, at80)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x79)), at80, "not integer")?;
                refuse(below(x79, 1), at80, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x79)), at80, "not integer")?;
                refuse(below(x79, 0), at80, "below 0")?;
                refuse(above(x79, 23), at80, "above 23")?;
            }
            _ => {
                return at80.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_export_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "as"), at, "missing field as")?;
    for (k81, x82) in v.as_object().into_iter().flatten() {
        let at83 = &At::Key(at, k81);
        match k81.as_str() {
            "toolkit" => {
                check_artifact_id(x82, at83)?;
            }
            "as" => {
                refuse(!(x82.is_string()), at83, "not string")?;
                refuse(
                    !fits(&RE_5, x82),
                    at83,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            _ => {
                return at83.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_flow_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k84, x85) in v.as_object().into_iter().flatten() {
        let at86 = &At::Key(at, k84);
        match k84.as_str() {
            "new_per_sec" => {
                refuse(!(is_integer(x85)), at86, "not integer")?;
                refuse(below(x85, 1), at86, "below 1")?;
            }
            "open" => {
                refuse(!(is_integer(x85)), at86, "not integer")?;
                refuse(below(x85, 1), at86, "below 1")?;
            }
            _ => {
                return at86.fail("unknown field");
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
    for (k87, x88) in v.as_object().into_iter().flatten() {
        let at89 = &At::Key(at, k87);
        match k87.as_str() {
            "code" => {
                check_error_code(x88, at89)?;
            }
            "retryable" => {
                refuse(!(x88.is_boolean()), at89, "not boolean")?;
            }
            "count" => {
                refuse(!(is_integer(x88)), at89, "not integer")?;
                refuse(below(x88, 1), at89, "below 1")?;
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
    for (k90, x91) in v.as_object().into_iter().flatten() {
        let at92 = &At::Key(at, k90);
        match k90.as_str() {
            "requested" => {
                refuse(!(is_integer(x91)), at92, "not integer")?;
                refuse(below(x91, 1), at92, "below 1")?;
            }
            "ready" => {
                refuse(!(is_integer(x91)), at92, "not integer")?;
                refuse(below(x91, 0), at92, "below 0")?;
            }
            "failed" => {
                refuse(!(is_integer(x91)), at92, "not integer")?;
                refuse(below(x91, 0), at92, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x91)), at92, "not integer")?;
                refuse(below(x91, 0), at92, "below 0")?;
            }
            "ready_nodes" => {
                refuse(!(is_integer(x91)), at92, "not integer")?;
                refuse(below(x91, 0), at92, "below 0")?;
            }
            "max_ready_per_node" => {
                refuse(!(is_integer(x91)), at92, "not integer")?;
                refuse(below(x91, 0), at92, "below 0")?;
            }
            "failures" => {
                refuse(!(x91.is_array()), at92, "not array")?;
                for (i, x93) in x91.as_array().into_iter().flatten().enumerate() {
                    let at94 = &At::Index(at92, i);
                    check_fork_failure(x93, at94)?;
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
    for (k95, x96) in v.as_object().into_iter().flatten() {
        let at97 = &At::Key(at, k95);
        match k95.as_str() {
            "count" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 1), at97, "below 1")?;
            }
            "labels" => {
                check_labels(x96, at97)?;
            }
            "publish" => {
                refuse(!(x96.is_boolean()), at97, "not boolean")?;
            }
            "spread" => {
                check_fork_spread(x96, at97)?;
            }
            "memory_compression" => {
                check_memory_compression(x96, at97)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x96, at97)?;
            }
            "root" => {
                check_rootfs_realizations(x96, at97)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 1), at97, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x96.is_boolean()), at97, "not boolean")?;
            }
            _ => {
                return at97.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_fork_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    for (k98, x99) in v.as_object().into_iter().flatten() {
        let at100 = &At::Key(at, k98);
        match k98.as_str() {
            "operation_id" => {
                check_operation_id(x99, at100)?;
            }
            "sandboxes" => {
                refuse(!(x99.is_array()), at100, "not array")?;
                for (i, x101) in x99.as_array().into_iter().flatten().enumerate() {
                    let at102 = &At::Index(at100, i);
                    check_sandbox(x101, at102)?;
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
    for (k103, x104) in v.as_object().into_iter().flatten() {
        let at105 = &At::Key(at, k103);
        match k103.as_str() {
            "max_per_node" => {
                refuse(!(is_integer(x104)), at105, "not integer")?;
                refuse(below(x104, 1), at105, "below 1")?;
            }
            "when_unsatisfiable" => {
                refuse(!(x104.is_string()), at105, "not string")?;
                refuse(
                    !(matches!(x104.as_str(), Some("reject" | "relax"))),
                    at105,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at105.fail("unknown field");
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
    for (k106, x107) in v.as_object().into_iter().flatten() {
        let at108 = &At::Key(at, k106);
        match k106.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
                refuse(above(x107, 1000), at108, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
                refuse(above(x107, 1000), at108, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x107)), at108, "not integer")?;
                refuse(below(x107, 0), at108, "below 0")?;
                refuse(above(x107, 1000), at108, "above 1000")?;
            }
            _ => {
                return at108.fail("unknown field");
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
    for (k109, x110) in v.as_object().into_iter().flatten() {
        let at111 = &At::Key(at, k109);
        match k109.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x110)), at111, "not integer")?;
                refuse(below(x110, 0), at111, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x110)), at111, "not integer")?;
                refuse(below(x110, 0), at111, "below 0")?;
            }
            "rescued" => {
                refuse(!(x110.is_boolean()), at111, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x110.is_boolean()), at111, "not boolean")?;
            }
            _ => {
                return at111.fail("unknown field");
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
    for (k112, x113) in v.as_object().into_iter().flatten() {
        let at114 = &At::Key(at, k112);
        match k112.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x113)), at114, "not integer")?;
                refuse(below(x113, 0), at114, "below 0")?;
            }
            _ => {
                return at114.fail("unknown field");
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
    for (k115, x116) in v.as_object().into_iter().flatten() {
        let at117 = &At::Key(at, k115);
        match k115.as_str() {
            "pid" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, 1), at117, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, 0), at117, "below 0")?;
            }
            "state" => {
                refuse(!(x116.is_string()), at117, "not string")?;
                refuse(chars_above(x116, 1), at117, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x116.is_string()), at117, "not string")?;
                refuse(chars_above(x116, 64), at117, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, 0), at117, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, 0), at117, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, 0), at117, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x116)), at117, "not integer")?;
                refuse(below(x116, -1000), at117, "below -1000")?;
                refuse(above(x116, 1000), at117, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x116.is_string()), at117, "not string")?;
                refuse(chars_above(x116, 256), at117, "longer than 256 characters")?;
            }
            _ => {
                return at117.fail("unknown field");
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
    for (k118, x119) in v.as_object().into_iter().flatten() {
        let at120 = &At::Key(at, k118);
        match k118.as_str() {
            "seq" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "trigger" => {
                refuse(!(x119.is_string()), at120, "not string")?;
                refuse(
                    !(matches!(x119.as_str(), Some("timer" | "event"))),
                    at120,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "truncated" => {
                refuse(!(x119.is_boolean()), at120, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x119, at120)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x119, at120)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x119, at120)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x119, at120)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x119)), at120, "not integer")?;
                refuse(below(x119, 0), at120, "below 0")?;
            }
            "top" => {
                refuse(!(x119.is_array()), at120, "not array")?;
                refuse(items_above(x119, 64), at120, "more than 64 items")?;
                for (i, x121) in x119.as_array().into_iter().flatten().enumerate() {
                    let at122 = &At::Index(at120, i);
                    check_guest_diagnostic_process(x121, at122)?;
                }
            }
            "kills" => {
                refuse(!(x119.is_array()), at120, "not array")?;
                refuse(items_above(x119, 32), at120, "more than 32 items")?;
                for (i, x123) in x119.as_array().into_iter().flatten().enumerate() {
                    let at124 = &At::Index(at120, i);
                    check_guest_oom_kill(x123, at124)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x119.is_array()), at120, "not array")?;
                refuse(items_above(x119, 32), at120, "more than 32 items")?;
                for (i, x125) in x119.as_array().into_iter().flatten().enumerate() {
                    let at126 = &At::Index(at120, i);
                    refuse(!(x125.is_string()), at126, "not string")?;
                    refuse(chars_above(x125, 256), at126, "longer than 256 characters")?;
                }
            }
            _ => {
                return at120.fail("unknown field");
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
    for (k127, x128) in v.as_object().into_iter().flatten() {
        let at129 = &At::Key(at, k127);
        match k127.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x128)), at129, "not integer")?;
                refuse(below(x128, 0), at129, "below 0")?;
            }
            _ => {
                return at129.fail("unknown field");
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
    for (k130, x131) in v.as_object().into_iter().flatten() {
        let at132 = &At::Key(at, k130);
        match k130.as_str() {
            "point" => {
                refuse(!(x131.is_string()), at132, "not string")?;
                refuse(
                    !(matches!(x131.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at132,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x131.is_string()), at132, "not string")?;
                refuse(
                    !(matches!(
                        x131.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at132,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x131.is_string()), at132, "not string")?;
                refuse(
                    !(matches!(
                        x131.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at132,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x131)), at132, "not integer")?;
                refuse(below(x131, 0), at132, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x131)), at132, "not integer")?;
                refuse(below(x131, 0), at132, "below 0")?;
            }
            _ => {
                return at132.fail("unknown field");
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
    for (k133, x134) in v.as_object().into_iter().flatten() {
        let at135 = &At::Key(at, k133);
        match k133.as_str() {
            "pid" => {
                refuse(!(is_integer(x134)), at135, "not integer")?;
                refuse(below(x134, 1), at135, "below 1")?;
            }
            "process" => {
                refuse(!(x134.is_string()), at135, "not string")?;
                refuse(chars_above(x134, 64), at135, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x134)), at135, "not integer")?;
                refuse(below(x134, 0), at135, "below 0")?;
            }
            "scope" => {
                refuse(!(x134.is_string()), at135, "not string")?;
                refuse(
                    !(matches!(x134.as_str(), Some("cgroup" | "guest" | "early"))),
                    at135,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x134)), at135, "not integer")?;
                refuse(below(x134, 0), at135, "below 0")?;
            }
            _ => {
                return at135.fail("unknown field");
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
    for (k136, x137) in v.as_object().into_iter().flatten() {
        let at138 = &At::Key(at, k136);
        match k136.as_str() {
            "name" => {
                refuse(!(x137.is_string()), at138, "not string")?;
                refuse(chars_below(x137, 1), at138, "shorter than 1 characters")?;
                refuse(chars_above(x137, 128), at138, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x137.is_boolean()), at138, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x137)), at138, "not integer")?;
                refuse(below(x137, 0), at138, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x137)), at138, "not integer")?;
                refuse(below(x137, 0), at138, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x137, at138)?;
            }
            _ => {
                return at138.fail("unknown field");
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
    for (k139, x140) in v.as_object().into_iter().flatten() {
        let at141 = &At::Key(at, k139);
        match k139.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x140)), at141, "not integer")?;
                refuse(below(x140, -1), at141, "below -1")?;
                refuse(above(x140, 255), at141, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x140.is_boolean()), at141, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x140.is_boolean()), at141, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x140)), at141, "not integer")?;
                refuse(below(x140, 0), at141, "below 0")?;
            }
            _ => {
                return at141.fail("unknown field");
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
    for (k142, x143) in v.as_object().into_iter().flatten() {
        let at144 = &At::Key(at, k142);
        match k142.as_str() {
            "kind" => {
                refuse(!(x143.is_string()), at144, "not string")?;
                refuse(
                    !(matches!(x143.as_str(), Some("http"))),
                    at144,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x143)), at144, "not integer")?;
                refuse(below(x143, 1), at144, "below 1")?;
                refuse(above(x143, 65535), at144, "above 65535")?;
            }
            "path" => {
                refuse(!(x143.is_string()), at144, "not string")?;
                refuse(
                    chars_above(x143, 2048),
                    at144,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_6, x143), at144, "does not match ^/")?;
            }
            _ => {
                return at144.fail("unknown field");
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
    for (k145, x146) in v.as_object().into_iter().flatten() {
        let at147 = &At::Key(at, k145);
        match k145.as_str() {
            "ticket" => {
                refuse(!(x146.is_string()), at147, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x146)), at147, "not integer")?;
                refuse(below(x146, 0), at147, "below 0")?;
            }
            "url" => {
                refuse(!(x146.is_string()), at147, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_ingress_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k148, x149) in v.as_object().into_iter().flatten() {
        let at150 = &At::Key(at, k148);
        match k148.as_str() {
            "port" => {
                refuse(!(is_integer(x149)), at150, "not integer")?;
                refuse(below(x149, 1), at150, "below 1")?;
                refuse(above(x149, 65535), at150, "above 65535")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x149)), at150, "not integer")?;
                refuse(below(x149, 1), at150, "below 1")?;
                refuse(above(x149, 86400), at150, "above 86400")?;
            }
            _ => {
                return at150.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k151, x152) in v.as_object().into_iter().flatten() {
        let at153 = &At::Key(at, k151);
        refuse(!(x152.is_string()), at153, "not string")?;
        refuse(
            chars_above(x152, 4096),
            at153,
            "longer than 4096 characters",
        )?;
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k154, x155) in v.as_object().into_iter().flatten() {
        let at156 = &At::Key(at, k154);
        match k154.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x155) || x155.is_null()),
                    at156,
                    "not integer or null",
                )?;
                refuse(below(x155, 1), at156, "below 1")?;
                refuse(above(x155, 604800), at156, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x155, at156)?;
            }
            "auto_resume" => {
                refuse(!(x155.is_boolean()), at156, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x155, at156)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x155)), at156, "not integer")?;
                refuse(below(x155, 0), at156, "below 0")?;
                refuse(above(x155, 604800), at156, "above 604800")?;
            }
            _ => {
                return at156.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k157, x158) in v.as_object().into_iter().flatten() {
        let at159 = &At::Key(at, k157);
        match k157.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x158)), at159, "not integer")?;
                refuse(below(x158, 1), at159, "below 1")?;
                refuse(above(x158, 604800), at159, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x158, at159)?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x158, at159)?;
            }
            "auto_resume" => {
                refuse(!(x158.is_boolean()), at159, "not boolean")?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x158)), at159, "not integer")?;
                refuse(below(x158, 0), at159, "below 0")?;
                refuse(above(x158, 604800), at159, "above 604800")?;
            }
            _ => {
                return at159.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_limits_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k160, x161) in v.as_object().into_iter().flatten() {
        let at162 = &At::Key(at, k160);
        match k160.as_str() {
            "disk" => {
                check_rate_request(x161, at162)?;
            }
            "egress" => {
                check_rate_request(x161, at162)?;
            }
            "flows" => {
                check_flow_limits(x161, at162)?;
            }
            _ => {
                return at162.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k163, x164) in v.as_object().into_iter().flatten() {
        let at165 = &At::Key(at, k163);
        match k163.as_str() {
            "delivery" => {
                check_live_fs_delivery(x164, at165)?;
            }
            "capture" => {
                check_live_fs_capture(x164, at165)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x164)), at165, "not integer")?;
                refuse(below(x164, 1), at165, "below 1")?;
                refuse(above(x164, 600000), at165, "above 600000")?;
            }
            _ => {
                return at165.fail("unknown field");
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
    for (k166, x167) in v.as_object().into_iter().flatten() {
        let at168 = &At::Key(at, k166);
        match k166.as_str() {
            "kind" => {
                refuse(!(x167.is_string()), at168, "not string")?;
                refuse(
                    !(matches!(x167.as_str(), Some("local_only"))),
                    at168,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at168.fail("unknown field");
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
    for (k169, x170) in v.as_object().into_iter().flatten() {
        let at171 = &At::Key(at, k169);
        match k169.as_str() {
            "mode" => {
                check_mem_resize_mode(x170, at171)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x170)), at171, "not integer")?;
                refuse(below(x170, 1), at171, "below 1")?;
            }
            _ => {
                return at171.fail("unknown field");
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
    for (k172, x173) in v.as_object().into_iter().flatten() {
        let at174 = &At::Key(at, k172);
        match k172.as_str() {
            "mode" => {
                check_mount_dax_mode(x173, at174)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x173)), at174, "not integer")?;
                refuse(below(x173, 2), at174, "below 2")?;
                refuse(above(x173, 1048576), at174, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x173.is_boolean()), at174, "not boolean")?;
            }
            _ => {
                return at174.fail("unknown field");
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
    for (k175, x176) in v.as_object().into_iter().flatten() {
        let at177 = &At::Key(at, k175);
        match k175.as_str() {
            "name" => {
                refuse(!(x176.is_string()), at177, "not string")?;
                refuse(chars_above(x176, 32), at177, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_7, x176),
                    at177,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x176.is_string()), at177, "not string")?;
                refuse(chars_below(x176, 2), at177, "shorter than 2 characters")?;
                refuse(
                    chars_above(x176, 4096),
                    at177,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_mount_source(x176, at177)?;
            }
            "snapshot_policy" => {
                check_mount_snapshot_policy(x176, at177)?;
            }
            "device_profile" => {
                check_mount_device_profile(x176, at177)?;
            }
            "cache" => {
                refuse(!(x176.is_boolean()), at177, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x176)), at177, "not integer")?;
                refuse(below(x176, 1), at177, "below 1")?;
                refuse(above(x176, 3600), at177, "above 3600")?;
            }
            "cache_lookups" => {
                check_mount_cache_lookups(x176, at177)?;
            }
            _ => {
                return at177.fail("unknown field");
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
    for (k178, x179) in v.as_object().into_iter().flatten() {
        let at180 = &At::Key(at, k178);
        match k178.as_str() {
            "dax" => {
                check_mount_dax(x179, at180)?;
            }
            "cache" => {
                check_mount_cache_preset(x179, at180)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x179)), at180, "not integer")?;
                refuse(below(x179, 1), at180, "below 1")?;
                refuse(above(x179, 64), at180, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x179)), at180, "not integer")?;
                refuse(below(x179, 1), at180, "below 1")?;
                refuse(above(x179, 32768), at180, "above 32768")?;
            }
            _ => {
                return at180.fail("unknown field");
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
    for (k181, x182) in v.as_object().into_iter().flatten() {
        let at183 = &At::Key(at, k181);
        match k181.as_str() {
            "kind" => {
                check_mount_source_kind(x182, at183)?;
            }
            "path" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(chars_below(x182, 1), at183, "shorter than 1 characters")?;
                refuse(
                    chars_above(x182, 4096),
                    at183,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(chars_below(x182, 1), at183, "shorter than 1 characters")?;
                refuse(chars_above(x182, 107), at183, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(chars_below(x182, 1), at183, "shorter than 1 characters")?;
                refuse(chars_above(x182, 512), at183, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(chars_above(x182, 64), at183, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_8, x182),
                    at183,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(chars_below(x182, 1), at183, "shorter than 1 characters")?;
                refuse(chars_above(x182, 256), at183, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x182.is_object()), at183, "not object")?;
                for (k184, x185) in x182.as_object().into_iter().flatten() {
                    let at186 = &At::Key(at183, k184);
                    refuse(!(x185.is_string()), at186, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x182)), at183, "not integer")?;
                refuse(below(x182, 1), at183, "below 1")?;
            }
            "fs" => {
                check_mount_ephemeral_fs(x182, at183)?;
            }
            "owner" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(
                    !fits(&RE_1, x182),
                    at183,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x182)), at183, "not integer")?;
                refuse(below(x182, 0), at183, "below 0")?;
                refuse(above(x182, 4095), at183, "above 4095")?;
            }
            "access" => {
                check_mount_access(x182, at183)?;
            }
            "subpath" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(chars_below(x182, 1), at183, "shorter than 1 characters")?;
                refuse(chars_above(x182, 512), at183, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(
                    !fits(&RE_9, x182),
                    at183,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at183.fail("unknown field");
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
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "run_id" => {
                refuse(!(x188.is_string()), at189, "not string")?;
                refuse(!fits(&RE_4, x188), at189, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x188.is_string()), at189, "not string")?;
                refuse(!fits(&RE_4, x188), at189, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x188, at189)?;
            }
            "active_digest" => {
                check_manifest_digest(x188, at189)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
            }
            "failure" => {
                refuse(!(x188.is_string()), at189, "not string")?;
                refuse(
                    chars_above(x188, 4096),
                    at189,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "servers" => {
                refuse(!(x191.is_array()), at192, "not array")?;
                refuse(items_below(x191, 1), at192, "fewer than 1 items")?;
                refuse(items_above(x191, 3), at192, "more than 3 items")?;
                refuse(!unique(x191), at192, "items repeat")?;
                for (i, x193) in x191.as_array().into_iter().flatten().enumerate() {
                    let at194 = &At::Index(at192, i);
                    check_network_dns_server(x193, at194)?;
                }
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k195, x196) in v.as_object().into_iter().flatten() {
        let at197 = &At::Key(at, k195);
        match k195.as_str() {
            "address" => {
                refuse(!(x196.is_string()), at197, "not string")?;
                refuse(chars_below(x196, 2), at197, "shorter than 2 characters")?;
                refuse(chars_above(x196, 45), at197, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x196)), at197, "not integer")?;
                refuse(below(x196, 1), at197, "below 1")?;
                refuse(above(x196, 65535), at197, "above 65535")?;
            }
            _ => {
                return at197.fail("unknown field");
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
    for (k198, x199) in v.as_object().into_iter().flatten() {
        let at200 = &At::Key(at, k198);
        match k198.as_str() {
            "egress_mode" => {
                check_egress_mode(x199, at200)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
                refuse(below(x199, 1), at200, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x199, at200)?;
            }
            "policy" => {
                check_network_policy_selection(x199, at200)?;
            }
            "dns" => {
                check_network_dns(x199, at200)?;
            }
            _ => {
                return at200.fail("unknown field");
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
    for (k201, x202) in v.as_object().into_iter().flatten() {
        let at203 = &At::Key(at, k201);
        match k201.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x202, at203)?;
            }
            "rules" => {
                refuse(!(x202.is_array()), at203, "not array")?;
                refuse(items_below(x202, 1), at203, "fewer than 1 items")?;
                refuse(items_above(x202, 1024), at203, "more than 1024 items")?;
                for (i, x204) in x202.as_array().into_iter().flatten().enumerate() {
                    let at205 = &At::Index(at203, i);
                    check_network_policy_rule(x204, at205)?;
                }
            }
            _ => {
                return at203.fail("unknown field");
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
    for (k206, x207) in v.as_object().into_iter().flatten() {
        let at208 = &At::Key(at, k206);
        match k206.as_str() {
            "allow" => {
                check_network_policy_allow(x207, at208)?;
            }
            "deny" => {
                refuse(!(x207.is_array()), at208, "not array")?;
                refuse(items_above(x207, 1024), at208, "more than 1024 items")?;
                for (i, x209) in x207.as_array().into_iter().flatten().enumerate() {
                    let at210 = &At::Index(at208, i);
                    check_network_policy_rule(x209, at210)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x207, at208)?;
            }
            _ => {
                return at208.fail("unknown field");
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
    for (k211, x212) in v.as_object().into_iter().flatten() {
        let at213 = &At::Key(at, k211);
        match k211.as_str() {
            "first" => {
                refuse(!(is_integer(x212)), at213, "not integer")?;
                refuse(below(x212, 1), at213, "below 1")?;
                refuse(above(x212, 65535), at213, "above 65535")?;
            }
            "last" => {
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

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k214, x215) in v.as_object().into_iter().flatten() {
        let at216 = &At::Key(at, k214);
        match k214.as_str() {
            "policy_id" => {
                check_network_policy_id(x215, at216)?;
            }
            "version" => {
                check_network_policy_version_name(x215, at216)?;
            }
            _ => {
                return at216.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "domains" => {
                refuse(!(x218.is_array()), at219, "not array")?;
                refuse(items_below(x218, 1), at219, "fewer than 1 items")?;
                refuse(items_above(x218, 16384), at219, "more than 16384 items")?;
                for (i, x220) in x218.as_array().into_iter().flatten().enumerate() {
                    let at221 = &At::Index(at219, i);
                    refuse(!(x220.is_string()), at221, "not string")?;
                    refuse(chars_below(x220, 1), at221, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x220, 1024),
                        at221,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x218.is_array()), at219, "not array")?;
                refuse(items_below(x218, 1), at219, "fewer than 1 items")?;
                refuse(items_above(x218, 16384), at219, "more than 16384 items")?;
                for (i, x222) in x218.as_array().into_iter().flatten().enumerate() {
                    let at223 = &At::Index(at219, i);
                    refuse(!(x222.is_string()), at223, "not string")?;
                    refuse(chars_below(x222, 1), at223, "shorter than 1 characters")?;
                    refuse(chars_above(x222, 64), at223, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x218, at219)?;
            }
            "ports" => {
                refuse(!(x218.is_array()), at219, "not array")?;
                refuse(items_below(x218, 1), at219, "fewer than 1 items")?;
                refuse(items_above(x218, 1024), at219, "more than 1024 items")?;
                for (i, x224) in x218.as_array().into_iter().flatten().enumerate() {
                    let at225 = &At::Index(at219, i);
                    check_network_policy_port_range(x224, at225)?;
                }
            }
            _ => {
                return at219.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "restrictions" => {
                refuse(!(x227.is_array()), at228, "not array")?;
                refuse(items_above(x227, 16), at228, "more than 16 items")?;
                refuse(!unique(x227), at228, "items repeat")?;
                for (i, x229) in x227.as_array().into_iter().flatten().enumerate() {
                    let at230 = &At::Index(at228, i);
                    check_network_policy_reference(x229, at230)?;
                }
            }
            "grants" => {
                refuse(!(x227.is_array()), at228, "not array")?;
                refuse(items_above(x227, 16), at228, "more than 16 items")?;
                refuse(!unique(x227), at228, "items repeat")?;
                for (i, x231) in x227.as_array().into_iter().flatten().enumerate() {
                    let at232 = &At::Index(at228, i);
                    check_network_policy_reference(x231, at232)?;
                }
            }
            "inline" => {
                check_network_policy_document(x227, at228)?;
            }
            _ => {
                return at228.fail("unknown field");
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
    for (k233, x234) in v.as_object().into_iter().flatten() {
        let at235 = &At::Key(at, k233);
        match k233.as_str() {
            "policy_id" => {
                check_network_policy_id(x234, at235)?;
            }
            "version" => {
                check_network_policy_version_name(x234, at235)?;
            }
            "digest" => {
                check_digest(x234, at235)?;
            }
            "state" => {
                check_network_policy_version_state(x234, at235)?;
            }
            "document" => {
                check_network_policy_document(x234, at235)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x234)), at235, "not integer")?;
                refuse(below(x234, 0), at235, "below 0")?;
            }
            "revoked_at_ms" => {
                refuse(
                    !(is_integer(x234) || x234.is_null()),
                    at235,
                    "not integer or null",
                )?;
                refuse(below(x234, 0), at235, "below 0")?;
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
    for (k236, x237) in v.as_object().into_iter().flatten() {
        let at238 = &At::Key(at, k236);
        match k236.as_str() {
            "versions" => {
                refuse(!(x237.is_array()), at238, "not array")?;
                for (i, x239) in x237.as_array().into_iter().flatten().enumerate() {
                    let at240 = &At::Index(at238, i);
                    check_network_policy_version(x239, at240)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x237, at238)?;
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
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "restore_format" => {
                check_restore_format(x242, at243)?;
            }
            "cpu_template" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_below(x242, 1), at243, "shorter than 1 characters")?;
                refuse(chars_above(x242, 512), at243, "longer than 512 characters")?;
            }
            _ => {
                return at243.fail("unknown field");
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
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "name" => {
                refuse(!(x245.is_string()), at246, "not string")?;
                refuse(chars_below(x245, 1), at246, "shorter than 1 characters")?;
                refuse(chars_above(x245, 512), at246, "longer than 512 characters")?;
            }
            "copy" => {
                refuse(!(x245.is_string()), at246, "not string")?;
                refuse(chars_below(x245, 1), at246, "shorter than 1 characters")?;
                refuse(chars_above(x245, 512), at246, "longer than 512 characters")?;
            }
            _ => {
                return at246.fail("unknown field");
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
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "operation_id" => {
                check_operation_id(x248, at249)?;
            }
            "kind" => {
                check_operation_kind(x248, at249)?;
            }
            "state" => {
                check_operation_state(x248, at249)?;
            }
            "revision" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 1), at249, "below 1")?;
            }
            "resource" => {
                check_operation_resource(x248, at249)?;
            }
            "result" => {
                refuse(
                    !(x248.is_object() || x248.is_null()),
                    at249,
                    "not object or null",
                )?;
            }
            "fork" => {
                check_fork_progress(x248, at249)?;
            }
            "error" => {
                let matched = usize::from(check_error_body(x248, at249).is_ok())
                    + usize::from(x248.is_null());
                refuse(
                    matched != 1,
                    at249,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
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
    for (k250, x251) in v.as_object().into_iter().flatten() {
        let at252 = &At::Key(at, k250);
        match k250.as_str() {
            "kind" => {
                refuse(!(x251.is_string()), at252, "not string")?;
                refuse(
                    !(matches!(x251.as_str(), Some("sandbox" | "template" | "toolkit"))),
                    at252,
                    "not a value of the enumeration",
                )?;
            }
            "id" => {
                refuse(!(x251.is_string()), at252, "not string")?;
                refuse(chars_below(x251, 1), at252, "shorter than 1 characters")?;
                refuse(chars_above(x251, 512), at252, "longer than 512 characters")?;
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
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "labels" => {
                check_labels(x254, at255)?;
            }
            "lifecycle" => {
                check_lifecycle_request(x254, at255)?;
            }
            _ => {
                return at255.fail("unknown field");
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
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "kind" => {
                check_pause_kind(x257, at258)?;
            }
            "retention" => {
                check_pause_retention(x257, at258)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 1), at258, "below 1")?;
            }
            "memory_compression" => {
                check_memory_compression(x257, at258)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 1), at258, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x257.is_boolean()), at258, "not boolean")?;
            }
            _ => {
                return at258.fail("unknown field");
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
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x260, at261)?;
            }
            "port" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 1), at261, "below 1")?;
                refuse(above(x260, 65535), at261, "above 65535")?;
            }
            "ticket" => {
                refuse(!(x260.is_string()), at261, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_port_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 60), at264, "below 60")?;
                refuse(above(x263, 86400), at264, "above 86400")?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_publish_template_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "name" => {
                check_template_name(x266, at267)?;
            }
            "origin" => {
                check_origin_id(x266, at267)?;
            }
            "start" => {
                check_template_start(x266, at267)?;
            }
            "object_compression" => {
                check_object_compression(x266, at267)?;
            }
            "published" => {
                refuse(!(x266.is_boolean()), at267, "not boolean")?;
            }
            "grants" => {
                refuse(!(x266.is_array()), at267, "not array")?;
                refuse(items_above(x266, 1024), at267, "more than 1024 items")?;
                refuse(!unique(x266), at267, "items repeat")?;
                for (i, x268) in x266.as_array().into_iter().flatten().enumerate() {
                    let at269 = &At::Index(at267, i);
                    check_tenant_id(x268, at269)?;
                }
            }
            "memory" => {
                refuse(!(x266.is_string()), at267, "not string")?;
                refuse(
                    !(matches!(x266.as_str(), Some("none" | "source"))),
                    at267,
                    "not a value of the enumeration",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x266, at267)?;
            }
            "tools_release" => {
                check_tools_release_name(x266, at267)?;
            }
            "drop_page_cache" => {
                refuse(!(x266.is_boolean()), at267, "not boolean")?;
            }
            _ => {
                return at267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rate_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k270, x271) in v.as_object().into_iter().flatten() {
        let at272 = &At::Key(at, k270);
        match k270.as_str() {
            "bytes_per_sec" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 1), at272, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 1), at272, "below 1")?;
            }
            _ => {
                return at272.fail("unknown field");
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
    for (i, x273) in v.as_array().into_iter().flatten().enumerate() {
        let at274 = &At::Index(at, i);
        check_remote_memory_backend(x273, at274)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k275, x276) in v.as_object().into_iter().flatten() {
        let at277 = &At::Key(at, k275);
        match k275.as_str() {
            "kind" => {
                refuse(!(x276.is_string()), at277, "not string")?;
                refuse(
                    !(matches!(x276.as_str(), Some("remote"))),
                    at277,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x276.is_array()), at277, "not array")?;
                refuse(items_below(x276, 1), at277, "fewer than 1 items")?;
                refuse(items_above(x276, 5), at277, "more than 5 items")?;
                for (i, x278) in x276.as_array().into_iter().flatten().enumerate() {
                    let at279 = &At::Index(at277, i);
                    check_source_class(x278, at279)?;
                }
            }
            _ => {
                return at277.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 1), at282, "below 1")?;
                refuse(above(x281, 32), at282, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 1), at282, "below 1")?;
            }
            _ => {
                return at282.fail("unknown field");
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
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "expected_epoch" => {
                refuse(!(x284.is_string()), at285, "not string")?;
                refuse(!fits(&RE_4, x284), at285, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 100), at285, "below 100")?;
                refuse(above(x284, 1860000), at285, "above 1860000")?;
            }
            _ => {
                return at285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "family" => {
                refuse(!(x287.is_string()), at288, "not string")?;
                refuse(chars_below(x287, 1), at288, "shorter than 1 characters")?;
                refuse(chars_above(x287, 512), at288, "longer than 512 characters")?;
            }
            "revision" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 0), at288, "below 0")?;
            }
            "virt" => {
                check_virtualization(x287, at288)?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "kind" => {
                refuse(!(x290.is_string()), at291, "not string")?;
                refuse(
                    !(matches!(x290.as_str(), Some("restore"))),
                    at291,
                    "not a value of the enumeration",
                )?;
            }
            "from" => {
                check_restore_from(x290, at291)?;
            }
            "template" => {
                check_template_ref(x290, at291)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x290, at291)?;
            }
            "root" => {
                check_rootfs_realizations(x290, at291)?;
            }
            _ => {
                return at291.fail("unknown field");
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
    for (k292, x293) in v.as_object().into_iter().flatten() {
        let at294 = &At::Key(at, k292);
        match k292.as_str() {
            "restart_application" => {
                refuse(!(x293.is_boolean()), at294, "not boolean")?;
            }
            "placement" => {
                check_resume_placement(x293, at294)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x293, at294)?;
            }
            "root" => {
                check_rootfs_realizations(x293, at294)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 1), at294, "below 1")?;
                refuse(above(x293, 32), at294, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 1), at294, "below 1")?;
            }
            _ => {
                return at294.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot_id"), at, "missing field snapshot_id")?;
    for (k295, x296) in v.as_object().into_iter().flatten() {
        let at297 = &At::Key(at, k295);
        match k295.as_str() {
            "snapshot_id" => {
                check_artifact_id(x296, at297)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x296, at297)?;
            }
            "root" => {
                check_rootfs_realizations(x296, at297)?;
            }
            _ => {
                return at297.fail("unknown field");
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
    for (i, x298) in v.as_array().into_iter().flatten().enumerate() {
        let at299 = &At::Index(at, i);
        check_rootfs_realization(x298, at299)?;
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
    for (k300, x301) in v.as_object().into_iter().flatten() {
        let at302 = &At::Key(at, k300);
        match k300.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x301, at302)?;
            }
            "tenant_id" => {
                check_tenant_id(x301, at302)?;
            }
            "template" => {
                check_template_ref(x301, at302)?;
            }
            "tools_image" => {
                check_digest(x301, at302)?;
            }
            "state" => {
                check_sandbox_state(x301, at302)?;
            }
            "archived" => {
                refuse(!(x301.is_boolean()), at302, "not boolean")?;
            }
            "execution_id" => {
                refuse(
                    !(x301.is_string() || x301.is_null()),
                    at302,
                    "not string or null",
                )?;
                refuse(!fits(&RE_4, x301), at302, "does not match ^[0-9a-f]{32}$")?;
            }
            "backend" => {
                check_backend(x301, at302)?;
            }
            "cpu_template" => {
                refuse(
                    !(x301.is_string() || x301.is_null()),
                    at302,
                    "not string or null",
                )?;
            }
            "vcpus" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 1), at302, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 1), at302, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 1), at302, "below 1")?;
            }
            "vcpus_resize" => {
                let matched = usize::from(check_vcpus_resize(x301, at302).is_ok())
                    + usize::from(x301.is_null());
                refuse(
                    matched != 1,
                    at302,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mem_resize" => {
                let matched = usize::from(check_mem_resize(x301, at302).is_ok())
                    + usize::from(x301.is_null());
                refuse(
                    matched != 1,
                    at302,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "class" => {
                check_sandbox_class(x301, at302)?;
            }
            "limits" => {
                check_sandbox_limits(x301, at302)?;
            }
            "labels" => {
                check_labels(x301, at302)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x301, at302)?;
            }
            "effective_network" => {
                check_effective_network(x301, at302)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x301, at302).is_ok())
                    + usize::from(x301.is_null());
                refuse(
                    matched != 1,
                    at302,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x301, at302).is_ok())
                    + usize::from(x301.is_null());
                refuse(
                    matched != 1,
                    at302,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x301, at302).is_ok())
                    + usize::from(x301.is_null());
                refuse(
                    matched != 1,
                    at302,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "survives_node_failure" => {
                refuse(!(x301.is_boolean()), at302, "not boolean")?;
            }
            "replicated_at_ms" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "served_from" => {
                check_served_from(x301, at302)?;
            }
            "connect_ticket" => {
                refuse(!(x301.is_string()), at302, "not string")?;
            }
            "ticket_expires_at" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "application_start" => {
                check_application_start(x301, at302)?;
            }
            "mounts" => {
                refuse(!(x301.is_array()), at302, "not array")?;
                refuse(items_above(x301, 64), at302, "more than 64 items")?;
                for (i, x303) in x301.as_array().into_iter().flatten().enumerate() {
                    let at304 = &At::Index(at302, i);
                    check_mount_declaration(x303, at304)?;
                }
            }
            "toolkits" => {
                refuse(!(x301.is_array()), at302, "not array")?;
                refuse(items_above(x301, 8), at302, "more than 8 items")?;
                for (i, x305) in x301.as_array().into_iter().flatten().enumerate() {
                    let at306 = &At::Index(at302, i);
                    check_toolkit_mount_request(x305, at306)?;
                }
            }
            "exports" => {
                refuse(!(x301.is_string()), at302, "not string")?;
                refuse(chars_below(x301, 2), at302, "shorter than 2 characters")?;
                refuse(
                    chars_above(x301, 4096),
                    at302,
                    "longer than 4096 characters",
                )?;
            }
            "data_plane" => {
                check_data_plane(x301, at302)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x301) || x301.is_null()),
                    at302,
                    "not integer or null",
                )?;
                refuse(below(x301, 0), at302, "below 0")?;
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
    for (k307, x308) in v.as_object().into_iter().flatten() {
        let at309 = &At::Key(at, k307);
        match k307.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x308, at309)?;
            }
            "samples" => {
                refuse(!(x308.is_array()), at309, "not array")?;
                for (i, x310) in x308.as_array().into_iter().flatten().enumerate() {
                    let at311 = &At::Index(at309, i);
                    check_sandbox_diagnostics_sample(x310, at311)?;
                }
            }
            "truncated" => {
                refuse(!(x308.is_boolean()), at309, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x308.is_array()), at309, "not array")?;
                for (i, x312) in x308.as_array().into_iter().flatten().enumerate() {
                    let at313 = &At::Index(at309, i);
                    check_sandbox_sentry_report(x312, at313)?;
                }
            }
            _ => {
                return at309.fail("unknown field");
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
    for (k314, x315) in v.as_object().into_iter().flatten() {
        let at316 = &At::Key(at, k314);
        match k314.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x315, at316)?;
            }
            "template_ref" => {
                refuse(!(x315.is_string()), at316, "not string")?;
            }
            _ => {
                return at316.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k317, x318) in v.as_object().into_iter().flatten() {
        let at319 = &At::Key(at, k317);
        match k317.as_str() {
            "enabled" => {
                refuse(!(x318.is_boolean()), at319, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x318)), at319, "not integer")?;
                refuse(below(x318, 1), at319, "below 1")?;
                refuse(above(x318, 60), at319, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x318)), at319, "not integer")?;
                refuse(below(x318, 1), at319, "below 1")?;
                refuse(above(x318, 32), at319, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x318)), at319, "not integer")?;
                refuse(below(x318, 0), at319, "below 0")?;
                refuse(above(x318, 100), at319, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x318.is_boolean()), at319, "not boolean")?;
            }
            _ => {
                return at319.fail("unknown field");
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
    for (k320, x321) in v.as_object().into_iter().flatten() {
        let at322 = &At::Key(at, k320);
        match k320.as_str() {
            "execution_id" => {
                refuse(!(x321.is_string()), at322, "not string")?;
                refuse(!fits(&RE_4, x321), at322, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x321)), at322, "not integer")?;
                refuse(below(x321, 0), at322, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x321, at322)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x321, at322)?;
            }
            _ => {
                return at322.fail("unknown field");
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
    for (k323, x324) in v.as_object().into_iter().flatten() {
        let at325 = &At::Key(at, k323);
        match k323.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x324)), at325, "not integer")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x324.is_number()), at325, "not number")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x324)), at325, "not integer")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x324)), at325, "not integer")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x324)), at325, "not integer")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x324)), at325, "not integer")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x324)), at325, "not integer")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            _ => {
                return at325.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k326, x327) in v.as_object().into_iter().flatten() {
        let at328 = &At::Key(at, k326);
        match k326.as_str() {
            "export_path" => {
                refuse(!(x327.is_string()), at328, "not string")?;
                refuse(chars_below(x327, 2), at328, "shorter than 2 characters")?;
                refuse(
                    chars_above(x327, 4096),
                    at328,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x327.is_array()), at328, "not array")?;
                refuse(items_above(x327, 16), at328, "more than 16 items")?;
                for (i, x329) in x327.as_array().into_iter().flatten().enumerate() {
                    let at330 = &At::Index(at328, i);
                    check_export(x329, at330)?;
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
    for (k331, x332) in v.as_object().into_iter().flatten() {
        let at333 = &At::Key(at, k331);
        match k331.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 0), at333, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 0), at333, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 0), at333, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 0), at333, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 0), at333, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 0), at333, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x332.is_array()), at333, "not array")?;
                refuse(items_above(x332, 32), at333, "more than 32 items")?;
                for (i, x334) in x332.as_array().into_iter().flatten().enumerate() {
                    let at335 = &At::Index(at333, i);
                    check_guest_oom_kill(x334, at335)?;
                }
            }
            "supervised" => {
                refuse(!(x332.is_array()), at333, "not array")?;
                refuse(items_above(x332, 32), at333, "more than 32 items")?;
                for (i, x336) in x332.as_array().into_iter().flatten().enumerate() {
                    let at337 = &At::Index(at333, i);
                    check_guest_supervised_command(x336, at337)?;
                }
            }
            "hooks" => {
                refuse(!(x332.is_array()), at333, "not array")?;
                refuse(items_above(x332, 2), at333, "more than 2 items")?;
                for (i, x338) in x332.as_array().into_iter().flatten().enumerate() {
                    let at339 = &At::Index(at333, i);
                    check_guest_hook_run(x338, at339)?;
                }
            }
            _ => {
                return at333.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k340, x341) in v.as_object().into_iter().flatten() {
        let at342 = &At::Key(at, k340);
        match k340.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
                refuse(below(x341, 0), at342, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
                refuse(below(x341, 0), at342, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
                refuse(below(x341, 0), at342, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
                refuse(below(x341, 0), at342, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x341)), at342, "not integer")?;
                refuse(below(x341, 0), at342, "below 0")?;
            }
            _ => {
                return at342.fail("unknown field");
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

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k343, x344) in v.as_object().into_iter().flatten() {
        let at345 = &At::Key(at, k343);
        match k343.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x344, at345).is_ok())
                    + usize::from(x344.is_null());
                refuse(
                    matched != 1,
                    at345,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x344, at345).is_ok())
                    + usize::from(x344.is_null());
                refuse(
                    matched != 1,
                    at345,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x344, at345).is_ok())
                    + usize::from(x344.is_null());
                refuse(
                    matched != 1,
                    at345,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at345.fail("unknown field");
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
    for (k346, x347) in v.as_object().into_iter().flatten() {
        let at348 = &At::Key(at, k346);
        match k346.as_str() {
            "sandboxes" => {
                refuse(!(x347.is_array()), at348, "not array")?;
                for (i, x349) in x347.as_array().into_iter().flatten().enumerate() {
                    let at350 = &At::Index(at348, i);
                    check_sandbox(x349, at350)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x347, at348)?;
            }
            "unreached_nodes" => {
                refuse(!(is_integer(x347)), at348, "not integer")?;
                refuse(below(x347, 0), at348, "below 0")?;
            }
            "anchors_unread" => {
                refuse(!(x347.is_boolean()), at348, "not boolean")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k351, x352) in v.as_object().into_iter().flatten() {
        let at353 = &At::Key(at, k351);
        match k351.as_str() {
            "early_kill" => {
                refuse(!(x352.is_boolean()), at353, "not boolean")?;
            }
            _ => {
                return at353.fail("unknown field");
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
    for (k354, x355) in v.as_object().into_iter().flatten() {
        let at356 = &At::Key(at, k354);
        match k354.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "since_ms" => {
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

fn check_sandbox_sentry_dump(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "launcher"), at, "missing field launcher")?;
    refuse(missing(v, "log"), at, "missing field log")?;
    refuse(missing(v, "health"), at, "missing field health")?;
    for (k357, x358) in v.as_object().into_iter().flatten() {
        let at359 = &At::Key(at, k357);
        match k357.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x358, at359)?;
            }
            "container" => {
                refuse(!(x358.is_string()), at359, "not string")?;
                refuse(
                    chars_above(x358, 1024),
                    at359,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x358.is_string()), at359, "not string")?;
                refuse(
                    chars_above(x358, 1048576),
                    at359,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x358.is_string()), at359, "not string")?;
                refuse(
                    chars_above(x358, 65536),
                    at359,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x358, at359)?;
            }
            "error" => {
                refuse(!(x358.is_string()), at359, "not string")?;
                refuse(
                    chars_above(x358, 1024),
                    at359,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at359.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k360, x361) in v.as_object().into_iter().flatten() {
        let at362 = &At::Key(at, k360);
        match k360.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x361, at362)?;
            }
            "sentries" => {
                refuse(!(x361.is_array()), at362, "not array")?;
                refuse(items_above(x361, 64), at362, "more than 64 items")?;
                for (i, x363) in x361.as_array().into_iter().flatten().enumerate() {
                    let at364 = &At::Index(at362, i);
                    check_sandbox_sentry_dump(x363, at364)?;
                }
            }
            _ => {
                return at362.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k365, x366) in v.as_object().into_iter().flatten() {
        let at367 = &At::Key(at, k365);
        match k365.as_str() {
            "containers" => {
                refuse(!(x366.is_array()), at367, "not array")?;
                refuse(items_above(x366, 64), at367, "more than 64 items")?;
                for (i, x368) in x366.as_array().into_iter().flatten().enumerate() {
                    let at369 = &At::Index(at367, i);
                    refuse(!(x368.is_string()), at369, "not string")?;
                    refuse(
                        chars_above(x368, 1024),
                        at369,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at367.fail("unknown field");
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
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "stuck" => {
                refuse(!(x371.is_array()), at372, "not array")?;
                refuse(items_above(x371, 1024), at372, "more than 1024 items")?;
                for (i, x373) in x371.as_array().into_iter().flatten().enumerate() {
                    let at374 = &At::Index(at372, i);
                    check_sandbox_sentry_stuck(x373, at374)?;
                }
            }
            _ => {
                return at372.fail("unknown field");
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
    for (k375, x376) in v.as_object().into_iter().flatten() {
        let at377 = &At::Key(at, k375);
        match k375.as_str() {
            "name" => {
                refuse(!(x376.is_string()), at377, "not string")?;
                refuse(chars_above(x376, 128), at377, "longer than 128 characters")?;
            }
            "kind" => {
                refuse(!(x376.is_string()), at377, "not string")?;
                refuse(
                    !(matches!(x376.as_str(), Some("counter" | "gauge"))),
                    at377,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x376.is_object()), at377, "not object")?;
                for (k378, x379) in x376.as_object().into_iter().flatten() {
                    let at380 = &At::Key(at377, k378);
                    refuse(!(x379.is_string()), at380, "not string")?;
                    refuse(chars_above(x379, 256), at380, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x376)), at377, "not integer")?;
                refuse(below(x376, 0), at377, "below 0")?;
            }
            _ => {
                return at377.fail("unknown field");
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
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "execution_id" => {
                refuse(!(x382.is_string()), at383, "not string")?;
                refuse(!fits(&RE_4, x382), at383, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x382)), at383, "not integer")?;
                refuse(below(x382, 0), at383, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x382, at383)?;
            }
            "container" => {
                refuse(!(x382.is_string()), at383, "not string")?;
                refuse(
                    chars_above(x382, 1024),
                    at383,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x382.is_string()), at383, "not string")?;
                refuse(
                    chars_above(x382, 65536),
                    at383,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x382)), at383, "not integer")?;
                refuse(below(x382, 0), at383, "below 0")?;
            }
            "metrics" => {
                refuse(!(x382.is_array()), at383, "not array")?;
                refuse(items_above(x382, 4096), at383, "more than 4096 items")?;
                for (i, x384) in x382.as_array().into_iter().flatten().enumerate() {
                    let at385 = &At::Index(at383, i);
                    check_sandbox_sentry_metric(x384, at385)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x382, at383)?;
            }
            "error" => {
                refuse(!(x382.is_string()), at383, "not string")?;
                refuse(
                    chars_above(x382, 1024),
                    at383,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at383.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k386, x387) in v.as_object().into_iter().flatten() {
        let at388 = &At::Key(at, k386);
        match k386.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
                refuse(below(x387, 0), at388, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
            }
            "comm" => {
                refuse(!(x387.is_string()), at388, "not string")?;
                refuse(chars_above(x387, 64), at388, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
                refuse(below(x387, 0), at388, "below 0")?;
            }
            "request" => {
                refuse(!(x387.is_string()), at388, "not string")?;
                refuse(chars_above(x387, 64), at388, "longer than 64 characters")?;
            }
            _ => {
                return at388.fail("unknown field");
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
    for (k389, x390) in v.as_object().into_iter().flatten() {
        let at391 = &At::Key(at, k389);
        match k389.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x390, at391)?;
            }
            "execution_id" => {
                check_execution_id(x390, at391)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x390)), at391, "not integer")?;
                refuse(below(x390, 0), at391, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x390, at391)?;
            }
            "network" => {
                check_sandbox_network_usage(x390, at391)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x390, at391)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x390, at391)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x390)), at391, "not integer")?;
                refuse(below(x390, 0), at391, "below 0")?;
            }
            _ => {
                return at391.fail("unknown field");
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
    for (k392, x393) in v.as_object().into_iter().flatten() {
        let at394 = &At::Key(at, k392);
        match k392.as_str() {
            "artifact_id" => {
                check_artifact_id(x393, at394)?;
            }
            "tenant_id" => {
                check_tenant_id(x393, at394)?;
            }
            "state" => {
                check_artifact_state(x393, at394)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x393, at394).is_ok())
                    + usize::from(x393.is_null());
                refuse(
                    matched != 1,
                    at394,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x393) || x393.is_null()),
                    at394,
                    "not integer or null",
                )?;
                refuse(below(x393, 1), at394, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x393) || x393.is_null()),
                    at394,
                    "not integer or null",
                )?;
                refuse(below(x393, 1), at394, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x393) || x393.is_null()),
                    at394,
                    "not integer or null",
                )?;
                refuse(below(x393, 1), at394, "below 1")?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x393)), at394, "not integer")?;
                refuse(below(x393, 0), at394, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x393)), at394, "not integer")?;
                refuse(below(x393, 0), at394, "below 0")?;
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
    for (k395, x396) in v.as_object().into_iter().flatten() {
        let at397 = &At::Key(at, k395);
        match k395.as_str() {
            "snapshots" => {
                refuse(!(x396.is_array()), at397, "not array")?;
                for (i, x398) in x396.as_array().into_iter().flatten().enumerate() {
                    let at399 = &At::Index(at397, i);
                    check_snapshot(x398, at399)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x396, at397)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_snapshot_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k400, x401) in v.as_object().into_iter().flatten() {
        let at402 = &At::Key(at, k400);
        match k400.as_str() {
            "publish" => {
                refuse(!(x401.is_boolean()), at402, "not boolean")?;
            }
            "memory_compression" => {
                check_memory_compression(x401, at402)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x401)), at402, "not integer")?;
                refuse(below(x401, 1), at402, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x401.is_boolean()), at402, "not boolean")?;
            }
            _ => {
                return at402.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_snapshot_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    for (k403, x404) in v.as_object().into_iter().flatten() {
        let at405 = &At::Key(at, k403);
        match k403.as_str() {
            "kind" => {
                refuse(!(x404.is_string()), at405, "not string")?;
                refuse(
                    !(matches!(x404.as_str(), Some("snapshot"))),
                    at405,
                    "not a value of the enumeration",
                )?;
            }
            "snapshot" => {
                check_artifact_id(x404, at405)?;
            }
            _ => {
                return at405.fail("unknown field");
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
    for (k406, x407) in v.as_object().into_iter().flatten() {
        let at408 = &At::Key(at, k406);
        match k406.as_str() {
            "artifact_id" => {
                check_artifact_id(x407, at408)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
                refuse(below(x407, 1), at408, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
                refuse(below(x407, 1), at408, "below 1")?;
            }
            "built_at_ms" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
                refuse(below(x407, 0), at408, "below 0")?;
            }
            "class" => {
                check_node_class(x407, at408)?;
            }
            "ready" => {
                refuse(!(x407.is_boolean()), at408, "not boolean")?;
            }
            "nodes" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
                refuse(below(x407, 0), at408, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_startup_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k409, x410) in v.as_object().into_iter().flatten() {
        let at411 = &At::Key(at, k409);
        match k409.as_str() {
            "kind" => {
                refuse(!(x410.is_string()), at411, "not string")?;
                refuse(
                    !(matches!(x410.as_str(), Some("startup"))),
                    at411,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at411.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_take_disk_version_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k412, x413) in v.as_object().into_iter().flatten() {
        let at414 = &At::Key(at, k412);
        match k412.as_str() {
            "labels" => {
                check_disk_version_labels(x413, at414)?;
            }
            "keep" => {
                refuse(!(x413.is_boolean()), at414, "not boolean")?;
            }
            "durable" => {
                refuse(!(x413.is_boolean()), at414, "not boolean")?;
            }
            "expires_after_secs" => {
                refuse(!(is_integer(x413)), at414, "not integer")?;
                refuse(below(x413, 1), at414, "below 1")?;
                refuse(above(x413, 3153600000), at414, "above 3153600000")?;
            }
            "root" => {
                refuse(!(x413.is_boolean()), at414, "not boolean")?;
            }
            _ => {
                return at414.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k415, x416) in v.as_object().into_iter().flatten() {
        let at417 = &At::Key(at, k415);
        match k415.as_str() {
            "kind" => {
                refuse(!(x416.is_string()), at417, "not string")?;
                refuse(
                    !(matches!(x416.as_str(), Some("tcp"))),
                    at417,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x416)), at417, "not integer")?;
                refuse(below(x416, 1), at417, "below 1")?;
                refuse(above(x416, 65535), at417, "above 65535")?;
            }
            _ => {
                return at417.fail("unknown field");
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
    for (k418, x419) in v.as_object().into_iter().flatten() {
        let at420 = &At::Key(at, k418);
        match k418.as_str() {
            "owner" => {
                check_tenant_id(x419, at420)?;
            }
            "name" => {
                check_template_name(x419, at420)?;
            }
            "latest" => {
                check_template_version(x419, at420)?;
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
    for (k421, x422) in v.as_object().into_iter().flatten() {
        let at423 = &At::Key(at, k421);
        match k421.as_str() {
            "class" => {
                check_node_class(x422, at423)?;
            }
            "nodes" => {
                refuse(!(is_integer(x422)), at423, "not integer")?;
                refuse(below(x422, 1), at423, "below 1")?;
            }
            "covered" => {
                refuse(!(x422.is_boolean()), at423, "not boolean")?;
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
    for (k424, x425) in v.as_object().into_iter().flatten() {
        let at426 = &At::Key(at, k424);
        match k424.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x425)), at426, "not integer")?;
                refuse(below(x425, 1), at426, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x425)), at426, "not integer")?;
                refuse(below(x425, 1), at426, "below 1")?;
            }
            _ => {
                return at426.fail("unknown field");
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
    for (k427, x428) in v.as_object().into_iter().flatten() {
        let at429 = &At::Key(at, k427);
        match k427.as_str() {
            "level" => {
                let matched = usize::from(check_distribution_level(x428, at429).is_ok())
                    + usize::from(x428.is_null());
                refuse(
                    matched != 1,
                    at429,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x428.is_boolean()), at429, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x428.is_boolean()), at429, "not boolean")?;
            }
            "wanted_nodes" => {
                refuse(!(is_integer(x428)), at429, "not integer")?;
                refuse(below(x428, 0), at429, "below 0")?;
            }
            "holders" => {
                refuse(!(x428.is_array()), at429, "not array")?;
                for (i, x430) in x428.as_array().into_iter().flatten().enumerate() {
                    let at431 = &At::Index(at429, i);
                    check_distribution_holders(x430, at431)?;
                }
            }
            "flat_disk_nodes" => {
                refuse(!(is_integer(x428)), at429, "not integer")?;
                refuse(below(x428, 0), at429, "below 0")?;
            }
            "flat_memory_nodes" => {
                refuse(!(is_integer(x428)), at429, "not integer")?;
                refuse(below(x428, 0), at429, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    for (k432, x433) in v.as_object().into_iter().flatten() {
        let at434 = &At::Key(at, k432);
        match k432.as_str() {
            "level" => {
                check_distribution_level(x433, at434)?;
            }
            "flat_disk" => {
                refuse(!(x433.is_boolean()), at434, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x433.is_boolean()), at434, "not boolean")?;
            }
            _ => {
                return at434.fail("unknown field");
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
    for (k435, x436) in v.as_object().into_iter().flatten() {
        let at437 = &At::Key(at, k435);
        match k435.as_str() {
            "sha256" => {
                refuse(!(x436.is_string()), at437, "not string")?;
                refuse(!fits(&RE_13, x436), at437, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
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
    for (k438, x439) in v.as_object().into_iter().flatten() {
        let at440 = &At::Key(at, k438);
        match k438.as_str() {
            "kind" => {
                refuse(!(x439.is_string()), at440, "not string")?;
                refuse(
                    !(matches!(x439.as_str(), Some("uefi"))),
                    at440,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x439, at440)?;
            }
            "firmware_state" => {
                refuse(!(x439.is_string()), at440, "not string")?;
                refuse(
                    !(matches!(x439.as_str(), Some("volatile"))),
                    at440,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x439, at440)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x439, at440)?;
            }
            _ => {
                return at440.fail("unknown field");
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
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "action" => {
                check_template_hook_action(x442, at443)?;
            }
            "mode" => {
                check_template_hook_mode(x442, at443)?;
            }
            "on_failure" => {
                check_template_hook_failure(x442, at443)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 100), at443, "below 100")?;
                refuse(above(x442, 600000), at443, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x442, at443)?;
            }
            _ => {
                return at443.fail("unknown field");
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
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "before_checkpoint" => {
                check_template_hook(x445, at446)?;
            }
            "after_restore" => {
                check_template_hook(x445, at446)?;
            }
            _ => {
                return at446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "kind" => {
                refuse(!(x448.is_string()), at449, "not string")?;
                refuse(
                    !(matches!(x448.as_str(), Some("linux_kernel"))),
                    at449,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at449.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "templates" => {
                refuse(!(x451.is_array()), at452, "not array")?;
                for (i, x453) in x451.as_array().into_iter().flatten().enumerate() {
                    let at454 = &At::Index(at452, i);
                    check_template(x453, at454)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x451, at452)?;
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
    for (k455, x456) in v.as_object().into_iter().flatten() {
        let at457 = &At::Key(at, k455);
        match k455.as_str() {
            "probe" => {
                check_template_liveness_probe(x456, at457)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x456)), at457, "not integer")?;
                refuse(below(x456, 1000), at457, "below 1000")?;
                refuse(above(x456, 600000), at457, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x456)), at457, "not integer")?;
                refuse(below(x456, 100), at457, "below 100")?;
                refuse(above(x456, 60000), at457, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x456)), at457, "not integer")?;
                refuse(below(x456, 1), at457, "below 1")?;
                refuse(above(x456, 100), at457, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x456)), at457, "not integer")?;
                refuse(below(x456, 0), at457, "below 0")?;
                refuse(above(x456, 3600000), at457, "above 3600000")?;
            }
            _ => {
                return at457.fail("unknown field");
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
    for (k458, x459) in v.as_object().into_iter().flatten() {
        let at460 = &At::Key(at, k458);
        match k458.as_str() {
            "name" => {
                refuse(!(x459.is_string()), at460, "not string")?;
                refuse(chars_above(x459, 32), at460, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_7, x459),
                    at460,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x459.is_string()), at460, "not string")?;
                refuse(chars_below(x459, 2), at460, "shorter than 2 characters")?;
                refuse(
                    chars_above(x459, 4096),
                    at460,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x459.is_string()), at460, "not string")?;
                refuse(chars_above(x459, 64), at460, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_8, x459),
                    at460,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x459.is_string()), at460, "not string")?;
                refuse(chars_below(x459, 1), at460, "shorter than 1 characters")?;
                refuse(chars_above(x459, 256), at460, "longer than 256 characters")?;
            }
            "access" => {
                check_sandbox_mount_access(x459, at460)?;
            }
            "required" => {
                refuse(!(x459.is_boolean()), at460, "not boolean")?;
            }
            _ => {
                return at460.fail("unknown field");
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
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "os" => {
                refuse(!(x462.is_string()), at463, "not string")?;
                refuse(
                    !(matches!(
                        x462.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at463,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x462.is_string()), at463, "not string")?;
                refuse(
                    !(matches!(x462.as_str(), Some("x86_64" | "aarch64"))),
                    at463,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at463.fail("unknown field");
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
    for (k464, x465) in v.as_object().into_iter().flatten() {
        let at466 = &At::Key(at, k464);
        match k464.as_str() {
            "probe" => {
                check_readiness_probe(x465, at466)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x465)), at466, "not integer")?;
                refuse(below(x465, 100), at466, "below 100")?;
                refuse(above(x465, 60000), at466, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x465)), at466, "not integer")?;
                refuse(below(x465, 1), at466, "below 1")?;
                refuse(above(x465, 1800), at466, "above 1800")?;
            }
            _ => {
                return at466.fail("unknown field");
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
    for (k467, x468) in v.as_object().into_iter().flatten() {
        let at469 = &At::Key(at, k467);
        match k467.as_str() {
            "backend" => {
                check_backend(x468, at469)?;
            }
            "manifest_digest" => {
                check_digest(x468, at469)?;
            }
            "manifest" => {
                refuse(!(x468.is_object()), at469, "not object")?;
            }
            "chain" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 2), at469, "shorter than 2 characters")?;
                refuse(
                    chars_above(x468, 1048576),
                    at469,
                    "longer than 1048576 characters",
                )?;
            }
            "lower_manifests" => {
                refuse(!(x468.is_array()), at469, "not array")?;
                refuse(items_above(x468, 5), at469, "more than 5 items")?;
                for (i, x470) in x468.as_array().into_iter().flatten().enumerate() {
                    let at471 = &At::Index(at469, i);
                    refuse(!(x470.is_object()), at471, "not object")?;
                }
            }
            "origin" => {
                check_origin_id(x468, at469)?;
            }
            "root" => {
                check_object_copy(x468, at469)?;
            }
            "copies" => {
                refuse(!(x468.is_array()), at469, "not array")?;
                refuse(items_above(x468, 4096), at469, "more than 4096 items")?;
                for (i, x472) in x468.as_array().into_iter().flatten().enumerate() {
                    let at473 = &At::Index(at469, i);
                    check_object_copy(x472, at473)?;
                }
            }
            "start" => {
                check_template_start(x468, at469)?;
            }
            "mount_slots" => {
                refuse(!(x468.is_array()), at469, "not array")?;
                refuse(items_above(x468, 16), at469, "more than 16 items")?;
                for (i, x474) in x468.as_array().into_iter().flatten().enumerate() {
                    let at475 = &At::Index(at469, i);
                    check_template_mount_slot(x474, at475)?;
                }
            }
            "published" => {
                refuse(!(x468.is_boolean()), at469, "not boolean")?;
            }
            "grants" => {
                refuse(!(x468.is_array()), at469, "not array")?;
                refuse(items_above(x468, 1024), at469, "more than 1024 items")?;
                refuse(!unique(x468), at469, "items repeat")?;
                for (i, x476) in x468.as_array().into_iter().flatten().enumerate() {
                    let at477 = &At::Index(at469, i);
                    check_tenant_id(x476, at477)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x468, at469)?;
            }
            _ => {
                return at469.fail("unknown field");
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
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "platform" => {
                check_template_platform(x479, at480)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x479, at480).is_ok())
                    + usize::from(check_template_firmware_boot(x479, at480).is_ok());
                refuse(
                    matched != 1,
                    at480,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "cpu_mitigations" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x482.is_boolean()), at483, "not boolean")?;
            }
            _ => {
                return at483.fail("unknown field");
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
    for (k484, x485) in v.as_object().into_iter().flatten() {
        let at486 = &At::Key(at, k484);
        match k484.as_str() {
            "stop" => {
                check_application_stop(x485, at486)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 0), at486, "below 0")?;
                refuse(above(x485, 4294967294), at486, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x485.is_array()), at486, "not array")?;
                refuse(items_below(x485, 1), at486, "fewer than 1 items")?;
                refuse(items_above(x485, 256), at486, "more than 256 items")?;
                for (i, x487) in x485.as_array().into_iter().flatten().enumerate() {
                    let at488 = &At::Index(at486, i);
                    refuse(!(x487.is_string()), at488, "not string")?;
                    refuse(chars_below(x487, 1), at488, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x487, 4096),
                        at488,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x485.is_object()), at486, "not object")?;
                refuse(fields_above(x485, 128), at486, "more than 128 fields")?;
                for (k489, x490) in x485.as_object().into_iter().flatten() {
                    let at491 = &At::Key(at486, k489);
                    refuse(!(x490.is_string()), at491, "not string")?;
                    refuse(
                        chars_above(x490, 32768),
                        at491,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x485, at486).is_ok())
                    + usize::from(x485.is_null());
                refuse(
                    matched != 1,
                    at486,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x485, at486).is_ok())
                    + usize::from(x485.is_null());
                refuse(
                    matched != 1,
                    at486,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x485, at486)?;
            }
            "liveness" => {
                check_template_liveness(x485, at486)?;
            }
            "restart" => {
                check_template_restart(x485, at486)?;
            }
            "envd" => {
                refuse(!(x485.is_boolean()), at486, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x485.is_boolean()), at486, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x485, at486)?;
            }
            "disk_atime" => {
                check_disk_atime(x485, at486)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x485)), at486, "not integer")?;
                refuse(below(x485, 1), at486, "below 1")?;
                refuse(above(x485, 1048576), at486, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x485, at486)?;
            }
            _ => {
                return at486.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k492, x493) in v.as_object().into_iter().flatten() {
        let at494 = &At::Key(at, k492);
        match k492.as_str() {
            "version" => {
                refuse(!(is_integer(x493)), at494, "not integer")?;
                refuse(below(x493, 1), at494, "below 1")?;
                refuse(above(x493, 4294967295), at494, "above 4294967295")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x493)), at494, "not integer")?;
                refuse(below(x493, 1), at494, "below 1")?;
                refuse(above(x493, 32), at494, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x493)), at494, "not integer")?;
                refuse(below(x493, 1), at494, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x493, at494)?;
            }
            "node_class" => {
                check_node_class(x493, at494)?;
            }
            "memory_compression" => {
                check_memory_compression(x493, at494)?;
            }
            "hydrate" => {
                refuse(!(x493.is_boolean()), at494, "not boolean")?;
            }
            _ => {
                return at494.fail("unknown field");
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
    for (k495, x496) in v.as_object().into_iter().flatten() {
        let at497 = &At::Key(at, k495);
        match k495.as_str() {
            "owner" => {
                check_tenant_id(x496, at497)?;
            }
            "name" => {
                check_template_name(x496, at497)?;
            }
            "version" => {
                refuse(!(is_integer(x496)), at497, "not integer")?;
                refuse(below(x496, 1), at497, "below 1")?;
                refuse(above(x496, 4294967295), at497, "above 4294967295")?;
            }
            "backend" => {
                check_backend(x496, at497)?;
            }
            "manifest_digest" => {
                check_digest(x496, at497)?;
            }
            "origin" => {
                check_origin_id(x496, at497)?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x496, at497).is_ok())
                    + usize::from(x496.is_null());
                refuse(
                    matched != 1,
                    at497,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mount_slots" => {
                refuse(!(x496.is_array()), at497, "not array")?;
                refuse(items_above(x496, 16), at497, "more than 16 items")?;
                for (i, x498) in x496.as_array().into_iter().flatten().enumerate() {
                    let at499 = &At::Index(at497, i);
                    check_template_mount_slot(x498, at499)?;
                }
            }
            "tools_release" => {
                let matched = usize::from(check_tools_release_name(x496, at497).is_ok())
                    + usize::from(x496.is_null());
                refuse(
                    matched != 1,
                    at497,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "published" => {
                refuse(!(x496.is_boolean()), at497, "not boolean")?;
            }
            "startups" => {
                refuse(!(x496.is_array()), at497, "not array")?;
                refuse(items_above(x496, 8), at497, "more than 8 items")?;
                for (i, x500) in x496.as_array().into_iter().flatten().enumerate() {
                    let at501 = &At::Index(at497, i);
                    check_startup_checkpoint(x500, at501)?;
                }
            }
            "coverage" => {
                refuse(!(x496.is_array()), at497, "not array")?;
                for (i, x502) in x496.as_array().into_iter().flatten().enumerate() {
                    let at503 = &At::Index(at497, i);
                    check_template_coverage(x502, at503)?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x496)), at497, "not integer")?;
                refuse(below(x496, 0), at497, "below 0")?;
            }
            "runtime" => {
                check_template_runtime(x496, at497)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x496)), at497, "not integer")?;
                refuse(below(x496, 0), at497, "below 0")?;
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
    for (k504, x505) in v.as_object().into_iter().flatten() {
        let at506 = &At::Key(at, k504);
        match k504.as_str() {
            "versions" => {
                refuse(!(x505.is_array()), at506, "not array")?;
                for (i, x507) in x505.as_array().into_iter().flatten().enumerate() {
                    let at508 = &At::Index(at506, i);
                    check_template_version(x507, at508)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x505, at506)?;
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
    for (k509, x510) in v.as_object().into_iter().flatten() {
        let at511 = &At::Key(at, k509);
        match k509.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x510)), at511, "not integer")?;
                refuse(below(x510, 1), at511, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x510)), at511, "not integer")?;
                refuse(below(x510, 1), at511, "below 1")?;
            }
            _ => {
                return at511.fail("unknown field");
            }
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
    for (k512, x513) in v.as_object().into_iter().flatten() {
        let at514 = &At::Key(at, k512);
        match k512.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x513) || x513.is_null()),
                    at514,
                    "not integer or null",
                )?;
                refuse(below(x513, 1), at514, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x513) || x513.is_null()),
                    at514,
                    "not integer or null",
                )?;
                refuse(below(x513, 1), at514, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x513)), at514, "not integer")?;
                refuse(below(x513, 1), at514, "below 1")?;
                refuse(above(x513, 3600), at514, "above 3600")?;
            }
            _ => {
                return at514.fail("unknown field");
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
    for (k515, x516) in v.as_object().into_iter().flatten() {
        let at517 = &At::Key(at, k515);
        match k515.as_str() {
            "toolkit_id" => {
                check_artifact_id(x516, at517)?;
            }
            "state" => {
                check_toolkit_state(x516, at517)?;
            }
            "digest" => {
                check_image_digest(x516, at517)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x516)), at517, "not integer")?;
                refuse(below(x516, 1), at517, "below 1")?;
            }
            "pushed" => {
                refuse(!(x516.is_boolean()), at517, "not boolean")?;
            }
            "error" => {
                refuse(!(x516.is_string()), at517, "not string")?;
                refuse(
                    chars_above(x516, 4096),
                    at517,
                    "longer than 4096 characters",
                )?;
            }
            "description" => {
                refuse(!(x516.is_string()), at517, "not string")?;
                refuse(
                    chars_above(x516, 1024),
                    at517,
                    "longer than 1024 characters",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x516)), at517, "not integer")?;
                refuse(below(x516, 0), at517, "below 0")?;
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
    for (k518, x519) in v.as_object().into_iter().flatten() {
        let at520 = &At::Key(at, k518);
        match k518.as_str() {
            "toolkit" => {
                check_toolkit(x519, at520)?;
            }
            "operation" => {
                check_operation(x519, at520)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k521, x522) in v.as_object().into_iter().flatten() {
        let at523 = &At::Key(at, k521);
        match k521.as_str() {
            "pushed" => {
                refuse(!(x522.is_boolean()), at523, "not boolean")?;
            }
            _ => {
                return at523.fail("unknown field");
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
    for (k524, x525) in v.as_object().into_iter().flatten() {
        let at526 = &At::Key(at, k524);
        match k524.as_str() {
            "toolkits" => {
                refuse(!(x525.is_array()), at526, "not array")?;
                for (i, x527) in x525.as_array().into_iter().flatten().enumerate() {
                    let at528 = &At::Index(at526, i);
                    check_toolkit(x527, at528)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x525, at526)?;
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
    for (k529, x530) in v.as_object().into_iter().flatten() {
        let at531 = &At::Key(at, k529);
        match k529.as_str() {
            "toolkit" => {
                check_artifact_id(x530, at531)?;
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
            "mode" => {
                check_toolkit_mount_mode(x530, at531)?;
            }
            _ => {
                return at531.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k532, x533) in v.as_object().into_iter().flatten() {
        let at534 = &At::Key(at, k532);
        match k532.as_str() {
            "uid" => {
                refuse(!(is_integer(x533)), at534, "not integer")?;
                refuse(below(x533, 0), at534, "below 0")?;
                refuse(above(x533, 4294967294), at534, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x533)), at534, "not integer")?;
                refuse(below(x533, 0), at534, "below 0")?;
                refuse(above(x533, 4294967294), at534, "above 4294967294")?;
            }
            _ => {
                return at534.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    for (k535, x536) in v.as_object().into_iter().flatten() {
        let at537 = &At::Key(at, k535);
        match k535.as_str() {
            "source" => {
                check_toolkit_source(x536, at537)?;
            }
            "format" => {
                check_toolkit_format(x536, at537)?;
            }
            "extract" => {
                refuse(!(x536.is_boolean()), at537, "not boolean")?;
            }
            "owner" => {
                check_toolkit_owner(x536, at537)?;
            }
            "pushed" => {
                refuse(!(x536.is_boolean()), at537, "not boolean")?;
            }
            "description" => {
                refuse(!(x536.is_string()), at537, "not string")?;
                refuse(
                    chars_above(x536, 1024),
                    at537,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at537.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k538, x539) in v.as_object().into_iter().flatten() {
        let at540 = &At::Key(at, k538);
        match k538.as_str() {
            "url" => {
                refuse(!(x539.is_string()), at540, "not string")?;
                refuse(chars_below(x539, 8), at540, "shorter than 8 characters")?;
                refuse(
                    chars_above(x539, 4096),
                    at540,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x539.is_string()), at540, "not string")?;
                refuse(chars_below(x539, 8), at540, "shorter than 8 characters")?;
                refuse(
                    chars_above(x539, 1024),
                    at540,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x539.is_string()), at540, "not string")?;
                refuse(chars_below(x539, 1), at540, "shorter than 1 characters")?;
                refuse(chars_above(x539, 64), at540, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x539.is_string()), at540, "not string")?;
                refuse(chars_below(x539, 1), at540, "shorter than 1 characters")?;
                refuse(chars_above(x539, 256), at540, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x539.is_string()), at540, "not string")?;
                refuse(chars_below(x539, 1), at540, "shorter than 1 characters")?;
                refuse(
                    chars_above(x539, 1024),
                    at540,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x539.is_string()), at540, "not string")?;
                refuse(chars_below(x539, 1), at540, "shorter than 1 characters")?;
                refuse(
                    chars_above(x539, 4096),
                    at540,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at540.fail("unknown field");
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
    for (k541, x542) in v.as_object().into_iter().flatten() {
        let at543 = &At::Key(at, k541);
        match k541.as_str() {
            "expected_epoch" => {
                refuse(!(x542.is_string()), at543, "not string")?;
                refuse(!fits(&RE_4, x542), at543, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x542)), at543, "not integer")?;
                refuse(below(x542, 0), at543, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x542, at543)?;
            }
            "env" => {
                check_env(x542, at543)?;
            }
            "remove" => {
                refuse(!(x542.is_array()), at543, "not array")?;
                refuse(items_above(x542, 128), at543, "more than 128 items")?;
                refuse(!unique(x542), at543, "items repeat")?;
                for (i, x544) in x542.as_array().into_iter().flatten().enumerate() {
                    let at545 = &At::Index(at543, i);
                    refuse(!(x544.is_string()), at545, "not string")?;
                    refuse(chars_above(x544, 256), at545, "longer than 256 characters")?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x542)), at543, "not integer")?;
                refuse(below(x542, 0), at543, "below 0")?;
                refuse(above(x542, 4294967294), at543, "above 4294967294")?;
            }
            _ => {
                return at543.fail("unknown field");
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
    for (k546, x547) in v.as_object().into_iter().flatten() {
        let at548 = &At::Key(at, k546);
        match k546.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 1), at548, "below 1")?;
            }
            "policy" => {
                check_network_policy_selection(x547, at548)?;
            }
            _ => {
                return at548.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k549, x550) in v.as_object().into_iter().flatten() {
        let at551 = &At::Key(at, k549);
        match k549.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x550)), at551, "not integer")?;
                refuse(below(x550, 1), at551, "below 1")?;
                refuse(above(x550, 32), at551, "above 32")?;
            }
            _ => {
                return at551.fail("unknown field");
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
    for (k552, x553) in v.as_object().into_iter().flatten() {
        let at554 = &At::Key(at, k552);
        match k552.as_str() {
            "reason" => {
                refuse(!(x553.is_string()), at554, "not string")?;
                refuse(
                    !(matches!(
                        x553.as_str(),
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
                    at554,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x553.is_string()), at554, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x553)), at554, "not integer")?;
            }
            _ => {
                return at554.fail("unknown field");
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
    for (k555, x556) in v.as_object().into_iter().flatten() {
        let at557 = &At::Key(at, k555);
        match k555.as_str() {
            "profile_id" => {
                check_warm_profile_id(x556, at557)?;
            }
            "source" => {
                check_warm_source(x556, at557)?;
            }
            "count" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 1), at557, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 0), at557, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_network_input(x556, at557).is_ok())
                    + usize::from(x556.is_null());
                refuse(
                    matched != 1,
                    at557,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 0), at557, "below 0")?;
            }
            "creating" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 0), at557, "below 0")?;
            }
            "frozen_ready" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 0), at557, "below 0")?;
            }
            "frozen_creating" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 0), at557, "below 0")?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x556, at557).is_ok())
                    + usize::from(x556.is_null());
                refuse(
                    matched != 1,
                    at557,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 0), at557, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 0), at557, "below 0")?;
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
    for (k558, x559) in v.as_object().into_iter().flatten() {
        let at560 = &At::Key(at, k558);
        match k558.as_str() {
            "profiles" => {
                refuse(!(x559.is_array()), at560, "not array")?;
                for (i, x561) in x559.as_array().into_iter().flatten().enumerate() {
                    let at562 = &At::Index(at560, i);
                    check_warm_profile(x561, at562)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x559, at560)?;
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
    for (k563, x564) in v.as_object().into_iter().flatten() {
        let at565 = &At::Key(at, k563);
        match k563.as_str() {
            "source" => {
                check_warm_source(x564, at565)?;
            }
            "count" => {
                refuse(!(is_integer(x564)), at565, "not integer")?;
                refuse(below(x564, 1), at565, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x564)), at565, "not integer")?;
                refuse(below(x564, 0), at565, "below 0")?;
            }
            "network" => {
                check_network_input(x564, at565)?;
            }
            _ => {
                return at565.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k566, x567) in v.as_object().into_iter().flatten() {
        let at568 = &At::Key(at, k566);
        match k566.as_str() {
            "kind" => {
                refuse(!(x567.is_string()), at568, "not string")?;
                refuse(
                    !(matches!(x567.as_str(), Some("restore"))),
                    at568,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x567.is_string()), at568, "not string")?;
                refuse(chars_below(x567, 1), at568, "shorter than 1 characters")?;
                refuse(chars_above(x567, 256), at568, "longer than 256 characters")?;
            }
            _ => {
                return at568.fail("unknown field");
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

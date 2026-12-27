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
            "envd_pending" => {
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
            "replicated_at_ms" => {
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

fn check_flow_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k61, x62) in v.as_object().into_iter().flatten() {
        let at63 = &At::Key(at, k61);
        match k61.as_str() {
            "new_per_sec" => {
                refuse(!(is_integer(x62)), at63, "not integer")?;
                refuse(below(x62, 1), at63, "below 1")?;
            }
            "open" => {
                refuse(!(is_integer(x62)), at63, "not integer")?;
                refuse(below(x62, 1), at63, "below 1")?;
            }
            _ => {
                return at63.fail("unknown field");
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
    for (k64, x65) in v.as_object().into_iter().flatten() {
        let at66 = &At::Key(at, k64);
        match k64.as_str() {
            "code" => {
                check_error_code(x65, at66)?;
            }
            "retryable" => {
                refuse(!(x65.is_boolean()), at66, "not boolean")?;
            }
            "count" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
                refuse(below(x65, 1), at66, "below 1")?;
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
    for (k67, x68) in v.as_object().into_iter().flatten() {
        let at69 = &At::Key(at, k67);
        match k67.as_str() {
            "requested" => {
                refuse(!(is_integer(x68)), at69, "not integer")?;
                refuse(below(x68, 1), at69, "below 1")?;
            }
            "ready" => {
                refuse(!(is_integer(x68)), at69, "not integer")?;
                refuse(below(x68, 0), at69, "below 0")?;
            }
            "failed" => {
                refuse(!(is_integer(x68)), at69, "not integer")?;
                refuse(below(x68, 0), at69, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x68)), at69, "not integer")?;
                refuse(below(x68, 0), at69, "below 0")?;
            }
            "ready_nodes" => {
                refuse(!(is_integer(x68)), at69, "not integer")?;
                refuse(below(x68, 0), at69, "below 0")?;
            }
            "max_ready_per_node" => {
                refuse(!(is_integer(x68)), at69, "not integer")?;
                refuse(below(x68, 0), at69, "below 0")?;
            }
            "failures" => {
                refuse(!(x68.is_array()), at69, "not array")?;
                for (i, x70) in x68.as_array().into_iter().flatten().enumerate() {
                    let at71 = &At::Index(at69, i);
                    check_fork_failure(x70, at71)?;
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
    for (k72, x73) in v.as_object().into_iter().flatten() {
        let at74 = &At::Key(at, k72);
        match k72.as_str() {
            "count" => {
                refuse(!(is_integer(x73)), at74, "not integer")?;
                refuse(below(x73, 1), at74, "below 1")?;
            }
            "labels" => {
                check_labels(x73, at74)?;
            }
            "publish" => {
                refuse(!(x73.is_boolean()), at74, "not boolean")?;
            }
            "spread" => {
                check_fork_spread(x73, at74)?;
            }
            "memory_compression" => {
                check_memory_compression(x73, at74)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x73, at74)?;
            }
            "root" => {
                check_rootfs_realizations(x73, at74)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x73)), at74, "not integer")?;
                refuse(below(x73, 1), at74, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x73.is_boolean()), at74, "not boolean")?;
            }
            _ => {
                return at74.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_fork_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    for (k75, x76) in v.as_object().into_iter().flatten() {
        let at77 = &At::Key(at, k75);
        match k75.as_str() {
            "operation_id" => {
                check_operation_id(x76, at77)?;
            }
            "sandboxes" => {
                refuse(!(x76.is_array()), at77, "not array")?;
                for (i, x78) in x76.as_array().into_iter().flatten().enumerate() {
                    let at79 = &At::Index(at77, i);
                    check_sandbox(x78, at79)?;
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
    for (k80, x81) in v.as_object().into_iter().flatten() {
        let at82 = &At::Key(at, k80);
        match k80.as_str() {
            "max_per_node" => {
                refuse(!(is_integer(x81)), at82, "not integer")?;
                refuse(below(x81, 1), at82, "below 1")?;
            }
            "when_unsatisfiable" => {
                refuse(!(x81.is_string()), at82, "not string")?;
                refuse(
                    !(matches!(x81.as_str(), Some("reject" | "relax"))),
                    at82,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at82.fail("unknown field");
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
    for (k83, x84) in v.as_object().into_iter().flatten() {
        let at85 = &At::Key(at, k83);
        match k83.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
                refuse(above(x84, 1000), at85, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
                refuse(above(x84, 1000), at85, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 0), at85, "below 0")?;
                refuse(above(x84, 1000), at85, "above 1000")?;
            }
            _ => {
                return at85.fail("unknown field");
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
    for (k86, x87) in v.as_object().into_iter().flatten() {
        let at88 = &At::Key(at, k86);
        match k86.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x87)), at88, "not integer")?;
                refuse(below(x87, 0), at88, "below 0")?;
            }
            "rescued" => {
                refuse(!(x87.is_boolean()), at88, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x87.is_boolean()), at88, "not boolean")?;
            }
            _ => {
                return at88.fail("unknown field");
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
    for (k89, x90) in v.as_object().into_iter().flatten() {
        let at91 = &At::Key(at, k89);
        match k89.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x90)), at91, "not integer")?;
                refuse(below(x90, 0), at91, "below 0")?;
            }
            _ => {
                return at91.fail("unknown field");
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
    for (k92, x93) in v.as_object().into_iter().flatten() {
        let at94 = &At::Key(at, k92);
        match k92.as_str() {
            "pid" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 1), at94, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "state" => {
                refuse(!(x93.is_string()), at94, "not string")?;
                refuse(chars_above(x93, 1), at94, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x93.is_string()), at94, "not string")?;
                refuse(chars_above(x93, 64), at94, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, 0), at94, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x93)), at94, "not integer")?;
                refuse(below(x93, -1000), at94, "below -1000")?;
                refuse(above(x93, 1000), at94, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x93.is_string()), at94, "not string")?;
                refuse(chars_above(x93, 256), at94, "longer than 256 characters")?;
            }
            _ => {
                return at94.fail("unknown field");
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
    for (k95, x96) in v.as_object().into_iter().flatten() {
        let at97 = &At::Key(at, k95);
        match k95.as_str() {
            "seq" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "trigger" => {
                refuse(!(x96.is_string()), at97, "not string")?;
                refuse(
                    !(matches!(x96.as_str(), Some("timer" | "event"))),
                    at97,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "truncated" => {
                refuse(!(x96.is_boolean()), at97, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x96, at97)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x96, at97)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x96, at97)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x96, at97)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x96)), at97, "not integer")?;
                refuse(below(x96, 0), at97, "below 0")?;
            }
            "top" => {
                refuse(!(x96.is_array()), at97, "not array")?;
                refuse(items_above(x96, 64), at97, "more than 64 items")?;
                for (i, x98) in x96.as_array().into_iter().flatten().enumerate() {
                    let at99 = &At::Index(at97, i);
                    check_guest_diagnostic_process(x98, at99)?;
                }
            }
            "kills" => {
                refuse(!(x96.is_array()), at97, "not array")?;
                refuse(items_above(x96, 32), at97, "more than 32 items")?;
                for (i, x100) in x96.as_array().into_iter().flatten().enumerate() {
                    let at101 = &At::Index(at97, i);
                    check_guest_oom_kill(x100, at101)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x96.is_array()), at97, "not array")?;
                refuse(items_above(x96, 32), at97, "more than 32 items")?;
                for (i, x102) in x96.as_array().into_iter().flatten().enumerate() {
                    let at103 = &At::Index(at97, i);
                    refuse(!(x102.is_string()), at103, "not string")?;
                    refuse(chars_above(x102, 256), at103, "longer than 256 characters")?;
                }
            }
            _ => {
                return at97.fail("unknown field");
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
    for (k104, x105) in v.as_object().into_iter().flatten() {
        let at106 = &At::Key(at, k104);
        match k104.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x105)), at106, "not integer")?;
                refuse(below(x105, 0), at106, "below 0")?;
            }
            "oom_kills" => {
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

fn check_guest_hook_run(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k107, x108) in v.as_object().into_iter().flatten() {
        let at109 = &At::Key(at, k107);
        match k107.as_str() {
            "point" => {
                refuse(!(x108.is_string()), at109, "not string")?;
                refuse(
                    !(matches!(x108.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at109,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x108.is_string()), at109, "not string")?;
                refuse(
                    !(matches!(
                        x108.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at109,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x108.is_string()), at109, "not string")?;
                refuse(
                    !(matches!(
                        x108.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at109,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x108)), at109, "not integer")?;
                refuse(below(x108, 0), at109, "below 0")?;
            }
            "duration_ms" => {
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

fn check_guest_oom_kill(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pid"), at, "missing field pid")?;
    refuse(missing(v, "process"), at, "missing field process")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "scope"), at, "missing field scope")?;
    for (k110, x111) in v.as_object().into_iter().flatten() {
        let at112 = &At::Key(at, k110);
        match k110.as_str() {
            "pid" => {
                refuse(!(is_integer(x111)), at112, "not integer")?;
                refuse(below(x111, 1), at112, "below 1")?;
            }
            "process" => {
                refuse(!(x111.is_string()), at112, "not string")?;
                refuse(chars_above(x111, 64), at112, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x111)), at112, "not integer")?;
                refuse(below(x111, 0), at112, "below 0")?;
            }
            "scope" => {
                refuse(!(x111.is_string()), at112, "not string")?;
                refuse(
                    !(matches!(x111.as_str(), Some("cgroup" | "guest" | "early"))),
                    at112,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x111)), at112, "not integer")?;
                refuse(below(x111, 0), at112, "below 0")?;
            }
            _ => {
                return at112.fail("unknown field");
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
    for (k113, x114) in v.as_object().into_iter().flatten() {
        let at115 = &At::Key(at, k113);
        match k113.as_str() {
            "name" => {
                refuse(!(x114.is_string()), at115, "not string")?;
                refuse(chars_below(x114, 1), at115, "shorter than 1 characters")?;
                refuse(chars_above(x114, 128), at115, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x114.is_boolean()), at115, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x114)), at115, "not integer")?;
                refuse(below(x114, 0), at115, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x114)), at115, "not integer")?;
                refuse(below(x114, 0), at115, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x114, at115)?;
            }
            _ => {
                return at115.fail("unknown field");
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
    for (k116, x117) in v.as_object().into_iter().flatten() {
        let at118 = &At::Key(at, k116);
        match k116.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x117)), at118, "not integer")?;
                refuse(below(x117, -1), at118, "below -1")?;
                refuse(above(x117, 255), at118, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x117.is_boolean()), at118, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x117.is_boolean()), at118, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x117)), at118, "not integer")?;
                refuse(below(x117, 0), at118, "below 0")?;
            }
            _ => {
                return at118.fail("unknown field");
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
    for (k119, x120) in v.as_object().into_iter().flatten() {
        let at121 = &At::Key(at, k119);
        match k119.as_str() {
            "kind" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(
                    !(matches!(x120.as_str(), Some("http"))),
                    at121,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x120)), at121, "not integer")?;
                refuse(below(x120, 1), at121, "below 1")?;
                refuse(above(x120, 65535), at121, "above 65535")?;
            }
            "path" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(
                    chars_above(x120, 2048),
                    at121,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_4, x120), at121, "does not match ^/")?;
            }
            _ => {
                return at121.fail("unknown field");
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
    for (k122, x123) in v.as_object().into_iter().flatten() {
        let at124 = &At::Key(at, k122);
        match k122.as_str() {
            "ticket" => {
                refuse(!(x123.is_string()), at124, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 0), at124, "below 0")?;
            }
            "url" => {
                refuse(!(x123.is_string()), at124, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_ingress_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k125, x126) in v.as_object().into_iter().flatten() {
        let at127 = &At::Key(at, k125);
        match k125.as_str() {
            "port" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 1), at127, "below 1")?;
                refuse(above(x126, 65535), at127, "above 65535")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 1), at127, "below 1")?;
                refuse(above(x126, 86400), at127, "above 86400")?;
            }
            _ => {
                return at127.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k128, x129) in v.as_object().into_iter().flatten() {
        let at130 = &At::Key(at, k128);
        refuse(!(x129.is_string()), at130, "not string")?;
        refuse(
            chars_above(x129, 4096),
            at130,
            "longer than 4096 characters",
        )?;
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k131, x132) in v.as_object().into_iter().flatten() {
        let at133 = &At::Key(at, k131);
        match k131.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x132) || x132.is_null()),
                    at133,
                    "not integer or null",
                )?;
                refuse(below(x132, 1), at133, "below 1")?;
                refuse(above(x132, 604800), at133, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x132, at133)?;
            }
            "auto_resume" => {
                refuse(!(x132.is_boolean()), at133, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x132, at133)?;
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

fn check_lifecycle_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k134, x135) in v.as_object().into_iter().flatten() {
        let at136 = &At::Key(at, k134);
        match k134.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 1), at136, "below 1")?;
                refuse(above(x135, 604800), at136, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x135, at136)?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x135, at136)?;
            }
            "auto_resume" => {
                refuse(!(x135.is_boolean()), at136, "not boolean")?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x135)), at136, "not integer")?;
                refuse(below(x135, 0), at136, "below 0")?;
                refuse(above(x135, 604800), at136, "above 604800")?;
            }
            _ => {
                return at136.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_limits_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k137, x138) in v.as_object().into_iter().flatten() {
        let at139 = &At::Key(at, k137);
        match k137.as_str() {
            "disk" => {
                check_rate_request(x138, at139)?;
            }
            "egress" => {
                check_rate_request(x138, at139)?;
            }
            "flows" => {
                check_flow_limits(x138, at139)?;
            }
            _ => {
                return at139.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k140, x141) in v.as_object().into_iter().flatten() {
        let at142 = &At::Key(at, k140);
        match k140.as_str() {
            "delivery" => {
                check_live_fs_delivery(x141, at142)?;
            }
            "capture" => {
                check_live_fs_capture(x141, at142)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x141)), at142, "not integer")?;
                refuse(below(x141, 1), at142, "below 1")?;
                refuse(above(x141, 600000), at142, "above 600000")?;
            }
            _ => {
                return at142.fail("unknown field");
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
    for (k143, x144) in v.as_object().into_iter().flatten() {
        let at145 = &At::Key(at, k143);
        match k143.as_str() {
            "kind" => {
                refuse(!(x144.is_string()), at145, "not string")?;
                refuse(
                    !(matches!(x144.as_str(), Some("local_only"))),
                    at145,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at145.fail("unknown field");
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
    for (k146, x147) in v.as_object().into_iter().flatten() {
        let at148 = &At::Key(at, k146);
        match k146.as_str() {
            "mode" => {
                check_mem_resize_mode(x147, at148)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x147)), at148, "not integer")?;
                refuse(below(x147, 1), at148, "below 1")?;
            }
            _ => {
                return at148.fail("unknown field");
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
    for (k149, x150) in v.as_object().into_iter().flatten() {
        let at151 = &At::Key(at, k149);
        match k149.as_str() {
            "mode" => {
                check_mount_dax_mode(x150, at151)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 2), at151, "below 2")?;
                refuse(above(x150, 1048576), at151, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x150.is_boolean()), at151, "not boolean")?;
            }
            _ => {
                return at151.fail("unknown field");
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
    for (k152, x153) in v.as_object().into_iter().flatten() {
        let at154 = &At::Key(at, k152);
        match k152.as_str() {
            "name" => {
                refuse(!(x153.is_string()), at154, "not string")?;
                refuse(chars_above(x153, 32), at154, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x153),
                    at154,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x153.is_string()), at154, "not string")?;
                refuse(chars_below(x153, 2), at154, "shorter than 2 characters")?;
                refuse(
                    chars_above(x153, 4096),
                    at154,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_mount_source(x153, at154)?;
            }
            "snapshot_policy" => {
                check_mount_snapshot_policy(x153, at154)?;
            }
            "device_profile" => {
                check_mount_device_profile(x153, at154)?;
            }
            "cache" => {
                refuse(!(x153.is_boolean()), at154, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
                refuse(below(x153, 1), at154, "below 1")?;
                refuse(above(x153, 3600), at154, "above 3600")?;
            }
            "cache_lookups" => {
                check_mount_cache_lookups(x153, at154)?;
            }
            _ => {
                return at154.fail("unknown field");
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
    for (k155, x156) in v.as_object().into_iter().flatten() {
        let at157 = &At::Key(at, k155);
        match k155.as_str() {
            "dax" => {
                check_mount_dax(x156, at157)?;
            }
            "cache" => {
                check_mount_cache_preset(x156, at157)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
                refuse(above(x156, 64), at157, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x156)), at157, "not integer")?;
                refuse(below(x156, 1), at157, "below 1")?;
                refuse(above(x156, 32768), at157, "above 32768")?;
            }
            _ => {
                return at157.fail("unknown field");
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
    for (k158, x159) in v.as_object().into_iter().flatten() {
        let at160 = &At::Key(at, k158);
        match k158.as_str() {
            "kind" => {
                check_mount_source_kind(x159, at160)?;
            }
            "path" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(chars_below(x159, 1), at160, "shorter than 1 characters")?;
                refuse(
                    chars_above(x159, 4096),
                    at160,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(chars_below(x159, 1), at160, "shorter than 1 characters")?;
                refuse(chars_above(x159, 107), at160, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(chars_below(x159, 1), at160, "shorter than 1 characters")?;
                refuse(chars_above(x159, 512), at160, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(chars_above(x159, 64), at160, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x159),
                    at160,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(chars_below(x159, 1), at160, "shorter than 1 characters")?;
                refuse(chars_above(x159, 256), at160, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x159.is_object()), at160, "not object")?;
                for (k161, x162) in x159.as_object().into_iter().flatten() {
                    let at163 = &At::Key(at160, k161);
                    refuse(!(x162.is_string()), at163, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x159)), at160, "not integer")?;
                refuse(below(x159, 1), at160, "below 1")?;
            }
            "fs" => {
                check_mount_ephemeral_fs(x159, at160)?;
            }
            "owner" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(
                    !fits(&RE_7, x159),
                    at160,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x159)), at160, "not integer")?;
                refuse(below(x159, 0), at160, "below 0")?;
                refuse(above(x159, 4095), at160, "above 4095")?;
            }
            "access" => {
                check_mount_access(x159, at160)?;
            }
            "subpath" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(chars_below(x159, 1), at160, "shorter than 1 characters")?;
                refuse(chars_above(x159, 512), at160, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x159.is_string()), at160, "not string")?;
                refuse(
                    !fits(&RE_8, x159),
                    at160,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at160.fail("unknown field");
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
    for (k164, x165) in v.as_object().into_iter().flatten() {
        let at166 = &At::Key(at, k164);
        match k164.as_str() {
            "run_id" => {
                refuse(!(x165.is_string()), at166, "not string")?;
                refuse(!fits(&RE_2, x165), at166, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x165.is_string()), at166, "not string")?;
                refuse(!fits(&RE_2, x165), at166, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 1), at166, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 1), at166, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 1), at166, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 1), at166, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 1), at166, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x165, at166)?;
            }
            "active_digest" => {
                check_manifest_digest(x165, at166)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
            }
            "failure" => {
                refuse(!(x165.is_string()), at166, "not string")?;
                refuse(
                    chars_above(x165, 4096),
                    at166,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at166.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k167, x168) in v.as_object().into_iter().flatten() {
        let at169 = &At::Key(at, k167);
        match k167.as_str() {
            "servers" => {
                refuse(!(x168.is_array()), at169, "not array")?;
                refuse(items_below(x168, 1), at169, "fewer than 1 items")?;
                refuse(items_above(x168, 3), at169, "more than 3 items")?;
                refuse(!unique(x168), at169, "items repeat")?;
                for (i, x170) in x168.as_array().into_iter().flatten().enumerate() {
                    let at171 = &At::Index(at169, i);
                    check_network_dns_server(x170, at171)?;
                }
            }
            _ => {
                return at169.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k172, x173) in v.as_object().into_iter().flatten() {
        let at174 = &At::Key(at, k172);
        match k172.as_str() {
            "address" => {
                refuse(!(x173.is_string()), at174, "not string")?;
                refuse(chars_below(x173, 2), at174, "shorter than 2 characters")?;
                refuse(chars_above(x173, 45), at174, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x173)), at174, "not integer")?;
                refuse(below(x173, 1), at174, "below 1")?;
                refuse(above(x173, 65535), at174, "above 65535")?;
            }
            _ => {
                return at174.fail("unknown field");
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
    for (k175, x176) in v.as_object().into_iter().flatten() {
        let at177 = &At::Key(at, k175);
        match k175.as_str() {
            "egress_mode" => {
                check_egress_mode(x176, at177)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x176)), at177, "not integer")?;
                refuse(below(x176, 1), at177, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x176, at177)?;
            }
            "policy" => {
                check_network_policy_selection(x176, at177)?;
            }
            "dns" => {
                check_network_dns(x176, at177)?;
            }
            _ => {
                return at177.fail("unknown field");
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
    for (k178, x179) in v.as_object().into_iter().flatten() {
        let at180 = &At::Key(at, k178);
        match k178.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x179, at180)?;
            }
            "rules" => {
                refuse(!(x179.is_array()), at180, "not array")?;
                refuse(items_below(x179, 1), at180, "fewer than 1 items")?;
                refuse(items_above(x179, 1024), at180, "more than 1024 items")?;
                for (i, x181) in x179.as_array().into_iter().flatten().enumerate() {
                    let at182 = &At::Index(at180, i);
                    check_network_policy_rule(x181, at182)?;
                }
            }
            _ => {
                return at180.fail("unknown field");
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
    for (k183, x184) in v.as_object().into_iter().flatten() {
        let at185 = &At::Key(at, k183);
        match k183.as_str() {
            "allow" => {
                check_network_policy_allow(x184, at185)?;
            }
            "deny" => {
                refuse(!(x184.is_array()), at185, "not array")?;
                refuse(items_above(x184, 1024), at185, "more than 1024 items")?;
                for (i, x186) in x184.as_array().into_iter().flatten().enumerate() {
                    let at187 = &At::Index(at185, i);
                    check_network_policy_rule(x186, at187)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x184, at185)?;
            }
            _ => {
                return at185.fail("unknown field");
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
    for (k188, x189) in v.as_object().into_iter().flatten() {
        let at190 = &At::Key(at, k188);
        match k188.as_str() {
            "first" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
                refuse(below(x189, 1), at190, "below 1")?;
                refuse(above(x189, 65535), at190, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
                refuse(below(x189, 1), at190, "below 1")?;
                refuse(above(x189, 65535), at190, "above 65535")?;
            }
            _ => {
                return at190.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k191, x192) in v.as_object().into_iter().flatten() {
        let at193 = &At::Key(at, k191);
        match k191.as_str() {
            "policy_id" => {
                check_network_policy_id(x192, at193)?;
            }
            "version" => {
                check_network_policy_version_name(x192, at193)?;
            }
            _ => {
                return at193.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k194, x195) in v.as_object().into_iter().flatten() {
        let at196 = &At::Key(at, k194);
        match k194.as_str() {
            "domains" => {
                refuse(!(x195.is_array()), at196, "not array")?;
                refuse(items_below(x195, 1), at196, "fewer than 1 items")?;
                refuse(items_above(x195, 16384), at196, "more than 16384 items")?;
                for (i, x197) in x195.as_array().into_iter().flatten().enumerate() {
                    let at198 = &At::Index(at196, i);
                    refuse(!(x197.is_string()), at198, "not string")?;
                    refuse(chars_below(x197, 1), at198, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x197, 1024),
                        at198,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x195.is_array()), at196, "not array")?;
                refuse(items_below(x195, 1), at196, "fewer than 1 items")?;
                refuse(items_above(x195, 16384), at196, "more than 16384 items")?;
                for (i, x199) in x195.as_array().into_iter().flatten().enumerate() {
                    let at200 = &At::Index(at196, i);
                    refuse(!(x199.is_string()), at200, "not string")?;
                    refuse(chars_below(x199, 1), at200, "shorter than 1 characters")?;
                    refuse(chars_above(x199, 64), at200, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x195, at196)?;
            }
            "ports" => {
                refuse(!(x195.is_array()), at196, "not array")?;
                refuse(items_below(x195, 1), at196, "fewer than 1 items")?;
                refuse(items_above(x195, 1024), at196, "more than 1024 items")?;
                for (i, x201) in x195.as_array().into_iter().flatten().enumerate() {
                    let at202 = &At::Index(at196, i);
                    check_network_policy_port_range(x201, at202)?;
                }
            }
            _ => {
                return at196.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k203, x204) in v.as_object().into_iter().flatten() {
        let at205 = &At::Key(at, k203);
        match k203.as_str() {
            "restrictions" => {
                refuse(!(x204.is_array()), at205, "not array")?;
                refuse(items_above(x204, 16), at205, "more than 16 items")?;
                refuse(!unique(x204), at205, "items repeat")?;
                for (i, x206) in x204.as_array().into_iter().flatten().enumerate() {
                    let at207 = &At::Index(at205, i);
                    check_network_policy_reference(x206, at207)?;
                }
            }
            "grants" => {
                refuse(!(x204.is_array()), at205, "not array")?;
                refuse(items_above(x204, 16), at205, "more than 16 items")?;
                refuse(!unique(x204), at205, "items repeat")?;
                for (i, x208) in x204.as_array().into_iter().flatten().enumerate() {
                    let at209 = &At::Index(at205, i);
                    check_network_policy_reference(x208, at209)?;
                }
            }
            "inline" => {
                check_network_policy_document(x204, at205)?;
            }
            _ => {
                return at205.fail("unknown field");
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
    for (k210, x211) in v.as_object().into_iter().flatten() {
        let at212 = &At::Key(at, k210);
        match k210.as_str() {
            "policy_id" => {
                check_network_policy_id(x211, at212)?;
            }
            "version" => {
                check_network_policy_version_name(x211, at212)?;
            }
            "digest" => {
                check_digest(x211, at212)?;
            }
            "state" => {
                check_network_policy_version_state(x211, at212)?;
            }
            "document" => {
                check_network_policy_document(x211, at212)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x211)), at212, "not integer")?;
                refuse(below(x211, 0), at212, "below 0")?;
            }
            "revoked_at_ms" => {
                refuse(
                    !(is_integer(x211) || x211.is_null()),
                    at212,
                    "not integer or null",
                )?;
                refuse(below(x211, 0), at212, "below 0")?;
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
    for (k213, x214) in v.as_object().into_iter().flatten() {
        let at215 = &At::Key(at, k213);
        match k213.as_str() {
            "versions" => {
                refuse(!(x214.is_array()), at215, "not array")?;
                for (i, x216) in x214.as_array().into_iter().flatten().enumerate() {
                    let at217 = &At::Index(at215, i);
                    check_network_policy_version(x216, at217)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x214, at215)?;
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
    for (k218, x219) in v.as_object().into_iter().flatten() {
        let at220 = &At::Key(at, k218);
        match k218.as_str() {
            "restore_format" => {
                check_restore_format(x219, at220)?;
            }
            "cpu_template" => {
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
    for (k221, x222) in v.as_object().into_iter().flatten() {
        let at223 = &At::Key(at, k221);
        match k221.as_str() {
            "name" => {
                refuse(!(x222.is_string()), at223, "not string")?;
                refuse(chars_below(x222, 1), at223, "shorter than 1 characters")?;
                refuse(chars_above(x222, 512), at223, "longer than 512 characters")?;
            }
            "copy" => {
                refuse(!(x222.is_string()), at223, "not string")?;
                refuse(chars_below(x222, 1), at223, "shorter than 1 characters")?;
                refuse(chars_above(x222, 512), at223, "longer than 512 characters")?;
            }
            _ => {
                return at223.fail("unknown field");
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
    for (k224, x225) in v.as_object().into_iter().flatten() {
        let at226 = &At::Key(at, k224);
        match k224.as_str() {
            "operation_id" => {
                check_operation_id(x225, at226)?;
            }
            "kind" => {
                check_operation_kind(x225, at226)?;
            }
            "state" => {
                check_operation_state(x225, at226)?;
            }
            "revision" => {
                refuse(!(is_integer(x225)), at226, "not integer")?;
                refuse(below(x225, 1), at226, "below 1")?;
            }
            "resource" => {
                check_operation_resource(x225, at226)?;
            }
            "result" => {
                refuse(
                    !(x225.is_object() || x225.is_null()),
                    at226,
                    "not object or null",
                )?;
            }
            "fork" => {
                check_fork_progress(x225, at226)?;
            }
            "error" => {
                let matched = usize::from(check_error_body(x225, at226).is_ok())
                    + usize::from(x225.is_null());
                refuse(
                    matched != 1,
                    at226,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x225)), at226, "not integer")?;
                refuse(below(x225, 0), at226, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x225)), at226, "not integer")?;
                refuse(below(x225, 0), at226, "below 0")?;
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
    for (k227, x228) in v.as_object().into_iter().flatten() {
        let at229 = &At::Key(at, k227);
        match k227.as_str() {
            "kind" => {
                refuse(!(x228.is_string()), at229, "not string")?;
                refuse(
                    !(matches!(x228.as_str(), Some("sandbox" | "template" | "toolkit"))),
                    at229,
                    "not a value of the enumeration",
                )?;
            }
            "id" => {
                refuse(!(x228.is_string()), at229, "not string")?;
                refuse(chars_below(x228, 1), at229, "shorter than 1 characters")?;
                refuse(chars_above(x228, 512), at229, "longer than 512 characters")?;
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
    for (k230, x231) in v.as_object().into_iter().flatten() {
        let at232 = &At::Key(at, k230);
        match k230.as_str() {
            "labels" => {
                check_labels(x231, at232)?;
            }
            "lifecycle" => {
                check_lifecycle_request(x231, at232)?;
            }
            _ => {
                return at232.fail("unknown field");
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
    for (k233, x234) in v.as_object().into_iter().flatten() {
        let at235 = &At::Key(at, k233);
        match k233.as_str() {
            "kind" => {
                check_pause_kind(x234, at235)?;
            }
            "retention" => {
                check_pause_retention(x234, at235)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x234)), at235, "not integer")?;
                refuse(below(x234, 1), at235, "below 1")?;
            }
            "memory_compression" => {
                check_memory_compression(x234, at235)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x234)), at235, "not integer")?;
                refuse(below(x234, 1), at235, "below 1")?;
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
    for (k236, x237) in v.as_object().into_iter().flatten() {
        let at238 = &At::Key(at, k236);
        match k236.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x237, at238)?;
            }
            "port" => {
                refuse(!(is_integer(x237)), at238, "not integer")?;
                refuse(below(x237, 1), at238, "below 1")?;
                refuse(above(x237, 65535), at238, "above 65535")?;
            }
            "ticket" => {
                refuse(!(x237.is_string()), at238, "not string")?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x237)), at238, "not integer")?;
                refuse(below(x237, 0), at238, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_port_ticket_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k239, x240) in v.as_object().into_iter().flatten() {
        let at241 = &At::Key(at, k239);
        match k239.as_str() {
            "ttl_secs" => {
                refuse(!(is_integer(x240)), at241, "not integer")?;
                refuse(below(x240, 60), at241, "below 60")?;
                refuse(above(x240, 86400), at241, "above 86400")?;
            }
            _ => {
                return at241.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_publish_template_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k242, x243) in v.as_object().into_iter().flatten() {
        let at244 = &At::Key(at, k242);
        match k242.as_str() {
            "name" => {
                check_template_name(x243, at244)?;
            }
            "origin" => {
                check_origin_id(x243, at244)?;
            }
            "start" => {
                check_template_start(x243, at244)?;
            }
            "object_compression" => {
                check_object_compression(x243, at244)?;
            }
            "published" => {
                refuse(!(x243.is_boolean()), at244, "not boolean")?;
            }
            "grants" => {
                refuse(!(x243.is_array()), at244, "not array")?;
                refuse(items_above(x243, 1024), at244, "more than 1024 items")?;
                refuse(!unique(x243), at244, "items repeat")?;
                for (i, x245) in x243.as_array().into_iter().flatten().enumerate() {
                    let at246 = &At::Index(at244, i);
                    check_tenant_id(x245, at246)?;
                }
            }
            "memory" => {
                refuse(!(x243.is_string()), at244, "not string")?;
                refuse(
                    !(matches!(x243.as_str(), Some("none" | "source"))),
                    at244,
                    "not a value of the enumeration",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x243, at244)?;
            }
            "tools_release" => {
                check_tools_release_name(x243, at244)?;
            }
            "drop_page_cache" => {
                refuse(!(x243.is_boolean()), at244, "not boolean")?;
            }
            _ => {
                return at244.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rate_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "bytes_per_sec" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 1), at249, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 1), at249, "below 1")?;
            }
            _ => {
                return at249.fail("unknown field");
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
    for (i, x250) in v.as_array().into_iter().flatten().enumerate() {
        let at251 = &At::Index(at, i);
        check_remote_memory_backend(x250, at251)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k252, x253) in v.as_object().into_iter().flatten() {
        let at254 = &At::Key(at, k252);
        match k252.as_str() {
            "kind" => {
                refuse(!(x253.is_string()), at254, "not string")?;
                refuse(
                    !(matches!(x253.as_str(), Some("remote"))),
                    at254,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x253.is_array()), at254, "not array")?;
                refuse(items_below(x253, 1), at254, "fewer than 1 items")?;
                refuse(items_above(x253, 5), at254, "more than 5 items")?;
                for (i, x255) in x253.as_array().into_iter().flatten().enumerate() {
                    let at256 = &At::Index(at254, i);
                    check_source_class(x255, at256)?;
                }
            }
            _ => {
                return at254.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k257, x258) in v.as_object().into_iter().flatten() {
        let at259 = &At::Key(at, k257);
        match k257.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x258)), at259, "not integer")?;
                refuse(below(x258, 1), at259, "below 1")?;
                refuse(above(x258, 32), at259, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x258)), at259, "not integer")?;
                refuse(below(x258, 1), at259, "below 1")?;
            }
            _ => {
                return at259.fail("unknown field");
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
    for (k260, x261) in v.as_object().into_iter().flatten() {
        let at262 = &At::Key(at, k260);
        match k260.as_str() {
            "expected_epoch" => {
                refuse(!(x261.is_string()), at262, "not string")?;
                refuse(!fits(&RE_2, x261), at262, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x261)), at262, "not integer")?;
                refuse(below(x261, 0), at262, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x261)), at262, "not integer")?;
                refuse(below(x261, 0), at262, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x261)), at262, "not integer")?;
                refuse(below(x261, 100), at262, "below 100")?;
                refuse(above(x261, 1860000), at262, "above 1860000")?;
            }
            _ => {
                return at262.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k263, x264) in v.as_object().into_iter().flatten() {
        let at265 = &At::Key(at, k263);
        match k263.as_str() {
            "family" => {
                refuse(!(x264.is_string()), at265, "not string")?;
                refuse(chars_below(x264, 1), at265, "shorter than 1 characters")?;
                refuse(chars_above(x264, 512), at265, "longer than 512 characters")?;
            }
            "revision" => {
                refuse(!(is_integer(x264)), at265, "not integer")?;
                refuse(below(x264, 0), at265, "below 0")?;
            }
            "virt" => {
                check_virtualization(x264, at265)?;
            }
            _ => {
                return at265.fail("unknown field");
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
    for (k266, x267) in v.as_object().into_iter().flatten() {
        let at268 = &At::Key(at, k266);
        match k266.as_str() {
            "kind" => {
                refuse(!(x267.is_string()), at268, "not string")?;
                refuse(
                    !(matches!(x267.as_str(), Some("restore"))),
                    at268,
                    "not a value of the enumeration",
                )?;
            }
            "from" => {
                check_restore_from(x267, at268)?;
            }
            "template" => {
                check_template_ref(x267, at268)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x267, at268)?;
            }
            "root" => {
                check_rootfs_realizations(x267, at268)?;
            }
            _ => {
                return at268.fail("unknown field");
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
    for (k269, x270) in v.as_object().into_iter().flatten() {
        let at271 = &At::Key(at, k269);
        match k269.as_str() {
            "restart_application" => {
                refuse(!(x270.is_boolean()), at271, "not boolean")?;
            }
            "placement" => {
                check_resume_placement(x270, at271)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x270, at271)?;
            }
            "root" => {
                check_rootfs_realizations(x270, at271)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x270)), at271, "not integer")?;
                refuse(below(x270, 1), at271, "below 1")?;
                refuse(above(x270, 32), at271, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x270)), at271, "not integer")?;
                refuse(below(x270, 1), at271, "below 1")?;
            }
            _ => {
                return at271.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot_id"), at, "missing field snapshot_id")?;
    for (k272, x273) in v.as_object().into_iter().flatten() {
        let at274 = &At::Key(at, k272);
        match k272.as_str() {
            "snapshot_id" => {
                check_artifact_id(x273, at274)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x273, at274)?;
            }
            "root" => {
                check_rootfs_realizations(x273, at274)?;
            }
            _ => {
                return at274.fail("unknown field");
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
    for (i, x275) in v.as_array().into_iter().flatten().enumerate() {
        let at276 = &At::Index(at, i);
        check_rootfs_realization(x275, at276)?;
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
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x278, at279)?;
            }
            "tenant_id" => {
                check_tenant_id(x278, at279)?;
            }
            "template" => {
                check_template_ref(x278, at279)?;
            }
            "tools_image" => {
                check_digest(x278, at279)?;
            }
            "state" => {
                check_sandbox_state(x278, at279)?;
            }
            "archived" => {
                refuse(!(x278.is_boolean()), at279, "not boolean")?;
            }
            "execution_id" => {
                refuse(
                    !(x278.is_string() || x278.is_null()),
                    at279,
                    "not string or null",
                )?;
                refuse(!fits(&RE_2, x278), at279, "does not match ^[0-9a-f]{32}$")?;
            }
            "backend" => {
                check_backend(x278, at279)?;
            }
            "cpu_template" => {
                refuse(
                    !(x278.is_string() || x278.is_null()),
                    at279,
                    "not string or null",
                )?;
            }
            "vcpus" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 1), at279, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 1), at279, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 1), at279, "below 1")?;
            }
            "vcpus_resize" => {
                let matched = usize::from(check_vcpus_resize(x278, at279).is_ok())
                    + usize::from(x278.is_null());
                refuse(
                    matched != 1,
                    at279,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mem_resize" => {
                let matched = usize::from(check_mem_resize(x278, at279).is_ok())
                    + usize::from(x278.is_null());
                refuse(
                    matched != 1,
                    at279,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "class" => {
                check_sandbox_class(x278, at279)?;
            }
            "limits" => {
                check_sandbox_limits(x278, at279)?;
            }
            "labels" => {
                check_labels(x278, at279)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x278, at279)?;
            }
            "effective_network" => {
                check_effective_network(x278, at279)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x278, at279).is_ok())
                    + usize::from(x278.is_null());
                refuse(
                    matched != 1,
                    at279,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x278, at279).is_ok())
                    + usize::from(x278.is_null());
                refuse(
                    matched != 1,
                    at279,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x278, at279).is_ok())
                    + usize::from(x278.is_null());
                refuse(
                    matched != 1,
                    at279,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "survives_node_failure" => {
                refuse(!(x278.is_boolean()), at279, "not boolean")?;
            }
            "replicated_at_ms" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            "served_from" => {
                check_served_from(x278, at279)?;
            }
            "connect_ticket" => {
                refuse(!(x278.is_string()), at279, "not string")?;
            }
            "ticket_expires_at" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            "application_start" => {
                check_application_start(x278, at279)?;
            }
            "data_plane" => {
                check_data_plane(x278, at279)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x278) || x278.is_null()),
                    at279,
                    "not integer or null",
                )?;
                refuse(below(x278, 0), at279, "below 0")?;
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
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x281, at282)?;
            }
            "samples" => {
                refuse(!(x281.is_array()), at282, "not array")?;
                for (i, x283) in x281.as_array().into_iter().flatten().enumerate() {
                    let at284 = &At::Index(at282, i);
                    check_sandbox_diagnostics_sample(x283, at284)?;
                }
            }
            "truncated" => {
                refuse(!(x281.is_boolean()), at282, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x281.is_array()), at282, "not array")?;
                for (i, x285) in x281.as_array().into_iter().flatten().enumerate() {
                    let at286 = &At::Index(at282, i);
                    check_sandbox_sentry_report(x285, at286)?;
                }
            }
            _ => {
                return at282.fail("unknown field");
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
    for (k287, x288) in v.as_object().into_iter().flatten() {
        let at289 = &At::Key(at, k287);
        match k287.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 1), at289, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 1), at289, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 1), at289, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x288, at289)?;
            }
            "template_ref" => {
                refuse(!(x288.is_string()), at289, "not string")?;
            }
            _ => {
                return at289.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k290, x291) in v.as_object().into_iter().flatten() {
        let at292 = &At::Key(at, k290);
        match k290.as_str() {
            "enabled" => {
                refuse(!(x291.is_boolean()), at292, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 1), at292, "below 1")?;
                refuse(above(x291, 60), at292, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 1), at292, "below 1")?;
                refuse(above(x291, 32), at292, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 0), at292, "below 0")?;
                refuse(above(x291, 100), at292, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x291.is_boolean()), at292, "not boolean")?;
            }
            _ => {
                return at292.fail("unknown field");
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
    for (k293, x294) in v.as_object().into_iter().flatten() {
        let at295 = &At::Key(at, k293);
        match k293.as_str() {
            "execution_id" => {
                refuse(!(x294.is_string()), at295, "not string")?;
                refuse(!fits(&RE_2, x294), at295, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x294)), at295, "not integer")?;
                refuse(below(x294, 0), at295, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x294, at295)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x294, at295)?;
            }
            _ => {
                return at295.fail("unknown field");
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
    for (k296, x297) in v.as_object().into_iter().flatten() {
        let at298 = &At::Key(at, k296);
        match k296.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x297.is_number()), at298, "not number")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            _ => {
                return at298.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k299, x300) in v.as_object().into_iter().flatten() {
        let at301 = &At::Key(at, k299);
        match k299.as_str() {
            "export_path" => {
                refuse(!(x300.is_string()), at301, "not string")?;
                refuse(chars_below(x300, 2), at301, "shorter than 2 characters")?;
                refuse(
                    chars_above(x300, 4096),
                    at301,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x300.is_array()), at301, "not array")?;
                refuse(items_above(x300, 16), at301, "more than 16 items")?;
                for (i, x302) in x300.as_array().into_iter().flatten().enumerate() {
                    let at303 = &At::Index(at301, i);
                    check_export(x302, at303)?;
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
    for (k304, x305) in v.as_object().into_iter().flatten() {
        let at306 = &At::Key(at, k304);
        match k304.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x305)), at306, "not integer")?;
                refuse(below(x305, 0), at306, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x305.is_array()), at306, "not array")?;
                refuse(items_above(x305, 32), at306, "more than 32 items")?;
                for (i, x307) in x305.as_array().into_iter().flatten().enumerate() {
                    let at308 = &At::Index(at306, i);
                    check_guest_oom_kill(x307, at308)?;
                }
            }
            "supervised" => {
                refuse(!(x305.is_array()), at306, "not array")?;
                refuse(items_above(x305, 32), at306, "more than 32 items")?;
                for (i, x309) in x305.as_array().into_iter().flatten().enumerate() {
                    let at310 = &At::Index(at306, i);
                    check_guest_supervised_command(x309, at310)?;
                }
            }
            "hooks" => {
                refuse(!(x305.is_array()), at306, "not array")?;
                refuse(items_above(x305, 2), at306, "more than 2 items")?;
                for (i, x311) in x305.as_array().into_iter().flatten().enumerate() {
                    let at312 = &At::Index(at306, i);
                    check_guest_hook_run(x311, at312)?;
                }
            }
            _ => {
                return at306.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k313, x314) in v.as_object().into_iter().flatten() {
        let at315 = &At::Key(at, k313);
        match k313.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x314)), at315, "not integer")?;
                refuse(below(x314, 0), at315, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x314)), at315, "not integer")?;
                refuse(below(x314, 0), at315, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x314)), at315, "not integer")?;
                refuse(below(x314, 0), at315, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x314)), at315, "not integer")?;
                refuse(below(x314, 0), at315, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x314)), at315, "not integer")?;
                refuse(below(x314, 0), at315, "below 0")?;
            }
            _ => {
                return at315.fail("unknown field");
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
    for (k316, x317) in v.as_object().into_iter().flatten() {
        let at318 = &At::Key(at, k316);
        match k316.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x317, at318).is_ok())
                    + usize::from(x317.is_null());
                refuse(
                    matched != 1,
                    at318,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at318.fail("unknown field");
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
    for (k319, x320) in v.as_object().into_iter().flatten() {
        let at321 = &At::Key(at, k319);
        match k319.as_str() {
            "sandboxes" => {
                refuse(!(x320.is_array()), at321, "not array")?;
                for (i, x322) in x320.as_array().into_iter().flatten().enumerate() {
                    let at323 = &At::Index(at321, i);
                    check_sandbox(x322, at323)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x320, at321)?;
            }
            "unreached_nodes" => {
                refuse(!(is_integer(x320)), at321, "not integer")?;
                refuse(below(x320, 0), at321, "below 0")?;
            }
            "anchors_unread" => {
                refuse(!(x320.is_boolean()), at321, "not boolean")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "early_kill" => {
                refuse(!(x325.is_boolean()), at326, "not boolean")?;
            }
            _ => {
                return at326.fail("unknown field");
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
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            _ => {
                return at329.fail("unknown field");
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
    for (k330, x331) in v.as_object().into_iter().flatten() {
        let at332 = &At::Key(at, k330);
        match k330.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x331, at332)?;
            }
            "container" => {
                refuse(!(x331.is_string()), at332, "not string")?;
                refuse(
                    chars_above(x331, 1024),
                    at332,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x331.is_string()), at332, "not string")?;
                refuse(
                    chars_above(x331, 1048576),
                    at332,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x331.is_string()), at332, "not string")?;
                refuse(
                    chars_above(x331, 65536),
                    at332,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x331, at332)?;
            }
            "error" => {
                refuse(!(x331.is_string()), at332, "not string")?;
                refuse(
                    chars_above(x331, 1024),
                    at332,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at332.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k333, x334) in v.as_object().into_iter().flatten() {
        let at335 = &At::Key(at, k333);
        match k333.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x334, at335)?;
            }
            "sentries" => {
                refuse(!(x334.is_array()), at335, "not array")?;
                refuse(items_above(x334, 64), at335, "more than 64 items")?;
                for (i, x336) in x334.as_array().into_iter().flatten().enumerate() {
                    let at337 = &At::Index(at335, i);
                    check_sandbox_sentry_dump(x336, at337)?;
                }
            }
            _ => {
                return at335.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k338, x339) in v.as_object().into_iter().flatten() {
        let at340 = &At::Key(at, k338);
        match k338.as_str() {
            "containers" => {
                refuse(!(x339.is_array()), at340, "not array")?;
                refuse(items_above(x339, 64), at340, "more than 64 items")?;
                for (i, x341) in x339.as_array().into_iter().flatten().enumerate() {
                    let at342 = &At::Index(at340, i);
                    refuse(!(x341.is_string()), at342, "not string")?;
                    refuse(
                        chars_above(x341, 1024),
                        at342,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at340.fail("unknown field");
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
    for (k343, x344) in v.as_object().into_iter().flatten() {
        let at345 = &At::Key(at, k343);
        match k343.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x344)), at345, "not integer")?;
                refuse(below(x344, 0), at345, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x344.is_boolean()), at345, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x344)), at345, "not integer")?;
                refuse(below(x344, 0), at345, "below 0")?;
            }
            "stuck" => {
                refuse(!(x344.is_array()), at345, "not array")?;
                refuse(items_above(x344, 1024), at345, "more than 1024 items")?;
                for (i, x346) in x344.as_array().into_iter().flatten().enumerate() {
                    let at347 = &At::Index(at345, i);
                    check_sandbox_sentry_stuck(x346, at347)?;
                }
            }
            _ => {
                return at345.fail("unknown field");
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
    for (k348, x349) in v.as_object().into_iter().flatten() {
        let at350 = &At::Key(at, k348);
        match k348.as_str() {
            "name" => {
                refuse(!(x349.is_string()), at350, "not string")?;
                refuse(chars_above(x349, 128), at350, "longer than 128 characters")?;
            }
            "kind" => {
                refuse(!(x349.is_string()), at350, "not string")?;
                refuse(
                    !(matches!(x349.as_str(), Some("counter" | "gauge"))),
                    at350,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x349.is_object()), at350, "not object")?;
                for (k351, x352) in x349.as_object().into_iter().flatten() {
                    let at353 = &At::Key(at350, k351);
                    refuse(!(x352.is_string()), at353, "not string")?;
                    refuse(chars_above(x352, 256), at353, "longer than 256 characters")?;
                }
            }
            "value" => {
                refuse(!(is_integer(x349)), at350, "not integer")?;
                refuse(below(x349, 0), at350, "below 0")?;
            }
            _ => {
                return at350.fail("unknown field");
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
    for (k354, x355) in v.as_object().into_iter().flatten() {
        let at356 = &At::Key(at, k354);
        match k354.as_str() {
            "execution_id" => {
                refuse(!(x355.is_string()), at356, "not string")?;
                refuse(!fits(&RE_2, x355), at356, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x355, at356)?;
            }
            "container" => {
                refuse(!(x355.is_string()), at356, "not string")?;
                refuse(
                    chars_above(x355, 1024),
                    at356,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x355.is_string()), at356, "not string")?;
                refuse(
                    chars_above(x355, 65536),
                    at356,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x355)), at356, "not integer")?;
                refuse(below(x355, 0), at356, "below 0")?;
            }
            "metrics" => {
                refuse(!(x355.is_array()), at356, "not array")?;
                refuse(items_above(x355, 4096), at356, "more than 4096 items")?;
                for (i, x357) in x355.as_array().into_iter().flatten().enumerate() {
                    let at358 = &At::Index(at356, i);
                    check_sandbox_sentry_metric(x357, at358)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x355, at356)?;
            }
            "error" => {
                refuse(!(x355.is_string()), at356, "not string")?;
                refuse(
                    chars_above(x355, 1024),
                    at356,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at356.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k359, x360) in v.as_object().into_iter().flatten() {
        let at361 = &At::Key(at, k359);
        match k359.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 0), at361, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
            }
            "comm" => {
                refuse(!(x360.is_string()), at361, "not string")?;
                refuse(chars_above(x360, 64), at361, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 0), at361, "below 0")?;
            }
            "request" => {
                refuse(!(x360.is_string()), at361, "not string")?;
                refuse(chars_above(x360, 64), at361, "longer than 64 characters")?;
            }
            _ => {
                return at361.fail("unknown field");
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
    for (k362, x363) in v.as_object().into_iter().flatten() {
        let at364 = &At::Key(at, k362);
        match k362.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x363, at364)?;
            }
            "execution_id" => {
                check_execution_id(x363, at364)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
                refuse(below(x363, 0), at364, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x363, at364)?;
            }
            "network" => {
                check_sandbox_network_usage(x363, at364)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x363, at364)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x363, at364)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
                refuse(below(x363, 0), at364, "below 0")?;
            }
            _ => {
                return at364.fail("unknown field");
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
    for (k365, x366) in v.as_object().into_iter().flatten() {
        let at367 = &At::Key(at, k365);
        match k365.as_str() {
            "artifact_id" => {
                check_artifact_id(x366, at367)?;
            }
            "tenant_id" => {
                check_tenant_id(x366, at367)?;
            }
            "state" => {
                check_artifact_state(x366, at367)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x366, at367).is_ok())
                    + usize::from(x366.is_null());
                refuse(
                    matched != 1,
                    at367,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x366) || x366.is_null()),
                    at367,
                    "not integer or null",
                )?;
                refuse(below(x366, 1), at367, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x366) || x366.is_null()),
                    at367,
                    "not integer or null",
                )?;
                refuse(below(x366, 1), at367, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x366) || x366.is_null()),
                    at367,
                    "not integer or null",
                )?;
                refuse(below(x366, 1), at367, "below 1")?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x366)), at367, "not integer")?;
                refuse(below(x366, 0), at367, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x366)), at367, "not integer")?;
                refuse(below(x366, 0), at367, "below 0")?;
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
    for (k368, x369) in v.as_object().into_iter().flatten() {
        let at370 = &At::Key(at, k368);
        match k368.as_str() {
            "snapshots" => {
                refuse(!(x369.is_array()), at370, "not array")?;
                for (i, x371) in x369.as_array().into_iter().flatten().enumerate() {
                    let at372 = &At::Index(at370, i);
                    check_snapshot(x371, at372)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x369, at370)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_snapshot_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "publish" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            "memory_compression" => {
                check_memory_compression(x374, at375)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "drop_page_cache" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            _ => {
                return at375.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_snapshot_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "kind" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(
                    !(matches!(x377.as_str(), Some("snapshot"))),
                    at378,
                    "not a value of the enumeration",
                )?;
            }
            "snapshot" => {
                check_artifact_id(x377, at378)?;
            }
            _ => {
                return at378.fail("unknown field");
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
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "artifact_id" => {
                check_artifact_id(x380, at381)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "built_at_ms" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 0), at381, "below 0")?;
            }
            "class" => {
                check_node_class(x380, at381)?;
            }
            "ready" => {
                refuse(!(x380.is_boolean()), at381, "not boolean")?;
            }
            "nodes" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 0), at381, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_startup_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k382, x383) in v.as_object().into_iter().flatten() {
        let at384 = &At::Key(at, k382);
        match k382.as_str() {
            "kind" => {
                refuse(!(x383.is_string()), at384, "not string")?;
                refuse(
                    !(matches!(x383.as_str(), Some("startup"))),
                    at384,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at384.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k385, x386) in v.as_object().into_iter().flatten() {
        let at387 = &At::Key(at, k385);
        match k385.as_str() {
            "kind" => {
                refuse(!(x386.is_string()), at387, "not string")?;
                refuse(
                    !(matches!(x386.as_str(), Some("tcp"))),
                    at387,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x386)), at387, "not integer")?;
                refuse(below(x386, 1), at387, "below 1")?;
                refuse(above(x386, 65535), at387, "above 65535")?;
            }
            _ => {
                return at387.fail("unknown field");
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
    for (k388, x389) in v.as_object().into_iter().flatten() {
        let at390 = &At::Key(at, k388);
        match k388.as_str() {
            "owner" => {
                check_tenant_id(x389, at390)?;
            }
            "name" => {
                check_template_name(x389, at390)?;
            }
            "latest" => {
                check_template_version(x389, at390)?;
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
    for (k391, x392) in v.as_object().into_iter().flatten() {
        let at393 = &At::Key(at, k391);
        match k391.as_str() {
            "class" => {
                check_node_class(x392, at393)?;
            }
            "nodes" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 1), at393, "below 1")?;
            }
            "covered" => {
                refuse(!(x392.is_boolean()), at393, "not boolean")?;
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
    for (k394, x395) in v.as_object().into_iter().flatten() {
        let at396 = &At::Key(at, k394);
        match k394.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x395)), at396, "not integer")?;
                refuse(below(x395, 1), at396, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x395)), at396, "not integer")?;
                refuse(below(x395, 1), at396, "below 1")?;
            }
            _ => {
                return at396.fail("unknown field");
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
    for (k397, x398) in v.as_object().into_iter().flatten() {
        let at399 = &At::Key(at, k397);
        match k397.as_str() {
            "level" => {
                let matched = usize::from(check_distribution_level(x398, at399).is_ok())
                    + usize::from(x398.is_null());
                refuse(
                    matched != 1,
                    at399,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x398.is_boolean()), at399, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x398.is_boolean()), at399, "not boolean")?;
            }
            "wanted_nodes" => {
                refuse(!(is_integer(x398)), at399, "not integer")?;
                refuse(below(x398, 0), at399, "below 0")?;
            }
            "holders" => {
                refuse(!(x398.is_array()), at399, "not array")?;
                for (i, x400) in x398.as_array().into_iter().flatten().enumerate() {
                    let at401 = &At::Index(at399, i);
                    check_distribution_holders(x400, at401)?;
                }
            }
            "flat_disk_nodes" => {
                refuse(!(is_integer(x398)), at399, "not integer")?;
                refuse(below(x398, 0), at399, "below 0")?;
            }
            "flat_memory_nodes" => {
                refuse(!(is_integer(x398)), at399, "not integer")?;
                refuse(below(x398, 0), at399, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_template_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    for (k402, x403) in v.as_object().into_iter().flatten() {
        let at404 = &At::Key(at, k402);
        match k402.as_str() {
            "level" => {
                check_distribution_level(x403, at404)?;
            }
            "flat_disk" => {
                refuse(!(x403.is_boolean()), at404, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x403.is_boolean()), at404, "not boolean")?;
            }
            _ => {
                return at404.fail("unknown field");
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
    for (k405, x406) in v.as_object().into_iter().flatten() {
        let at407 = &At::Key(at, k405);
        match k405.as_str() {
            "sha256" => {
                refuse(!(x406.is_string()), at407, "not string")?;
                refuse(!fits(&RE_12, x406), at407, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
                refuse(below(x406, 1), at407, "below 1")?;
            }
            _ => {
                return at407.fail("unknown field");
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
    for (k408, x409) in v.as_object().into_iter().flatten() {
        let at410 = &At::Key(at, k408);
        match k408.as_str() {
            "kind" => {
                refuse(!(x409.is_string()), at410, "not string")?;
                refuse(
                    !(matches!(x409.as_str(), Some("uefi"))),
                    at410,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x409, at410)?;
            }
            "firmware_state" => {
                refuse(!(x409.is_string()), at410, "not string")?;
                refuse(
                    !(matches!(x409.as_str(), Some("volatile"))),
                    at410,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x409, at410)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x409, at410)?;
            }
            _ => {
                return at410.fail("unknown field");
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
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "action" => {
                check_template_hook_action(x412, at413)?;
            }
            "mode" => {
                check_template_hook_mode(x412, at413)?;
            }
            "on_failure" => {
                check_template_hook_failure(x412, at413)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 100), at413, "below 100")?;
                refuse(above(x412, 600000), at413, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x412, at413)?;
            }
            _ => {
                return at413.fail("unknown field");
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
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "before_checkpoint" => {
                check_template_hook(x415, at416)?;
            }
            "after_restore" => {
                check_template_hook(x415, at416)?;
            }
            _ => {
                return at416.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k417, x418) in v.as_object().into_iter().flatten() {
        let at419 = &At::Key(at, k417);
        match k417.as_str() {
            "kind" => {
                refuse(!(x418.is_string()), at419, "not string")?;
                refuse(
                    !(matches!(x418.as_str(), Some("linux_kernel"))),
                    at419,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at419.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k420, x421) in v.as_object().into_iter().flatten() {
        let at422 = &At::Key(at, k420);
        match k420.as_str() {
            "templates" => {
                refuse(!(x421.is_array()), at422, "not array")?;
                for (i, x423) in x421.as_array().into_iter().flatten().enumerate() {
                    let at424 = &At::Index(at422, i);
                    check_template(x423, at424)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x421, at422)?;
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
    for (k425, x426) in v.as_object().into_iter().flatten() {
        let at427 = &At::Key(at, k425);
        match k425.as_str() {
            "probe" => {
                check_template_liveness_probe(x426, at427)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 1000), at427, "below 1000")?;
                refuse(above(x426, 600000), at427, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 100), at427, "below 100")?;
                refuse(above(x426, 60000), at427, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 1), at427, "below 1")?;
                refuse(above(x426, 100), at427, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 0), at427, "below 0")?;
                refuse(above(x426, 3600000), at427, "above 3600000")?;
            }
            _ => {
                return at427.fail("unknown field");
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
    for (k428, x429) in v.as_object().into_iter().flatten() {
        let at430 = &At::Key(at, k428);
        match k428.as_str() {
            "name" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(chars_above(x429, 32), at430, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_5, x429),
                    at430,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(chars_below(x429, 2), at430, "shorter than 2 characters")?;
                refuse(
                    chars_above(x429, 4096),
                    at430,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(chars_above(x429, 64), at430, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_6, x429),
                    at430,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(chars_below(x429, 1), at430, "shorter than 1 characters")?;
                refuse(chars_above(x429, 256), at430, "longer than 256 characters")?;
            }
            "access" => {
                check_sandbox_mount_access(x429, at430)?;
            }
            "required" => {
                refuse(!(x429.is_boolean()), at430, "not boolean")?;
            }
            _ => {
                return at430.fail("unknown field");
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
    for (k431, x432) in v.as_object().into_iter().flatten() {
        let at433 = &At::Key(at, k431);
        match k431.as_str() {
            "os" => {
                refuse(!(x432.is_string()), at433, "not string")?;
                refuse(
                    !(matches!(
                        x432.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at433,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x432.is_string()), at433, "not string")?;
                refuse(
                    !(matches!(x432.as_str(), Some("x86_64" | "aarch64"))),
                    at433,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at433.fail("unknown field");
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
    for (k434, x435) in v.as_object().into_iter().flatten() {
        let at436 = &At::Key(at, k434);
        match k434.as_str() {
            "probe" => {
                check_readiness_probe(x435, at436)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x435)), at436, "not integer")?;
                refuse(below(x435, 100), at436, "below 100")?;
                refuse(above(x435, 60000), at436, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x435)), at436, "not integer")?;
                refuse(below(x435, 1), at436, "below 1")?;
                refuse(above(x435, 1800), at436, "above 1800")?;
            }
            _ => {
                return at436.fail("unknown field");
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
    for (k437, x438) in v.as_object().into_iter().flatten() {
        let at439 = &At::Key(at, k437);
        match k437.as_str() {
            "backend" => {
                check_backend(x438, at439)?;
            }
            "manifest_digest" => {
                check_digest(x438, at439)?;
            }
            "manifest" => {
                refuse(!(x438.is_object()), at439, "not object")?;
            }
            "chain" => {
                refuse(!(x438.is_string()), at439, "not string")?;
                refuse(chars_below(x438, 2), at439, "shorter than 2 characters")?;
                refuse(
                    chars_above(x438, 1048576),
                    at439,
                    "longer than 1048576 characters",
                )?;
            }
            "lower_manifests" => {
                refuse(!(x438.is_array()), at439, "not array")?;
                refuse(items_above(x438, 5), at439, "more than 5 items")?;
                for (i, x440) in x438.as_array().into_iter().flatten().enumerate() {
                    let at441 = &At::Index(at439, i);
                    refuse(!(x440.is_object()), at441, "not object")?;
                }
            }
            "origin" => {
                check_origin_id(x438, at439)?;
            }
            "root" => {
                check_object_copy(x438, at439)?;
            }
            "copies" => {
                refuse(!(x438.is_array()), at439, "not array")?;
                refuse(items_above(x438, 4096), at439, "more than 4096 items")?;
                for (i, x442) in x438.as_array().into_iter().flatten().enumerate() {
                    let at443 = &At::Index(at439, i);
                    check_object_copy(x442, at443)?;
                }
            }
            "start" => {
                check_template_start(x438, at439)?;
            }
            "mount_slots" => {
                refuse(!(x438.is_array()), at439, "not array")?;
                refuse(items_above(x438, 16), at439, "more than 16 items")?;
                for (i, x444) in x438.as_array().into_iter().flatten().enumerate() {
                    let at445 = &At::Index(at439, i);
                    check_template_mount_slot(x444, at445)?;
                }
            }
            "published" => {
                refuse(!(x438.is_boolean()), at439, "not boolean")?;
            }
            "grants" => {
                refuse(!(x438.is_array()), at439, "not array")?;
                refuse(items_above(x438, 1024), at439, "more than 1024 items")?;
                refuse(!unique(x438), at439, "items repeat")?;
                for (i, x446) in x438.as_array().into_iter().flatten().enumerate() {
                    let at447 = &At::Index(at439, i);
                    check_tenant_id(x446, at447)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x438, at439)?;
            }
            _ => {
                return at439.fail("unknown field");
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
    for (k448, x449) in v.as_object().into_iter().flatten() {
        let at450 = &At::Key(at, k448);
        match k448.as_str() {
            "platform" => {
                check_template_platform(x449, at450)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x449, at450).is_ok())
                    + usize::from(check_template_firmware_boot(x449, at450).is_ok());
                refuse(
                    matched != 1,
                    at450,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at450.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k451, x452) in v.as_object().into_iter().flatten() {
        let at453 = &At::Key(at, k451);
        match k451.as_str() {
            "cpu_mitigations" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            _ => {
                return at453.fail("unknown field");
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
    for (k454, x455) in v.as_object().into_iter().flatten() {
        let at456 = &At::Key(at, k454);
        match k454.as_str() {
            "stop" => {
                check_application_stop(x455, at456)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x455)), at456, "not integer")?;
                refuse(below(x455, 0), at456, "below 0")?;
                refuse(above(x455, 4294967294), at456, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x455.is_array()), at456, "not array")?;
                refuse(items_below(x455, 1), at456, "fewer than 1 items")?;
                refuse(items_above(x455, 256), at456, "more than 256 items")?;
                for (i, x457) in x455.as_array().into_iter().flatten().enumerate() {
                    let at458 = &At::Index(at456, i);
                    refuse(!(x457.is_string()), at458, "not string")?;
                    refuse(chars_below(x457, 1), at458, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x457, 4096),
                        at458,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x455.is_object()), at456, "not object")?;
                refuse(fields_above(x455, 128), at456, "more than 128 fields")?;
                for (k459, x460) in x455.as_object().into_iter().flatten() {
                    let at461 = &At::Key(at456, k459);
                    refuse(!(x460.is_string()), at461, "not string")?;
                    refuse(
                        chars_above(x460, 32768),
                        at461,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x455, at456).is_ok())
                    + usize::from(x455.is_null());
                refuse(
                    matched != 1,
                    at456,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x455, at456).is_ok())
                    + usize::from(x455.is_null());
                refuse(
                    matched != 1,
                    at456,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x455, at456)?;
            }
            "liveness" => {
                check_template_liveness(x455, at456)?;
            }
            "restart" => {
                check_template_restart(x455, at456)?;
            }
            "envd" => {
                refuse(!(x455.is_boolean()), at456, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x455.is_boolean()), at456, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x455, at456)?;
            }
            "disk_atime" => {
                check_disk_atime(x455, at456)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x455)), at456, "not integer")?;
                refuse(below(x455, 1), at456, "below 1")?;
                refuse(above(x455, 1048576), at456, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x455, at456)?;
            }
            _ => {
                return at456.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k462, x463) in v.as_object().into_iter().flatten() {
        let at464 = &At::Key(at, k462);
        match k462.as_str() {
            "version" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 1), at464, "below 1")?;
                refuse(above(x463, 4294967295), at464, "above 4294967295")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 1), at464, "below 1")?;
                refuse(above(x463, 32), at464, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 1), at464, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x463, at464)?;
            }
            "node_class" => {
                check_node_class(x463, at464)?;
            }
            "memory_compression" => {
                check_memory_compression(x463, at464)?;
            }
            "hydrate" => {
                refuse(!(x463.is_boolean()), at464, "not boolean")?;
            }
            _ => {
                return at464.fail("unknown field");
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
    for (k465, x466) in v.as_object().into_iter().flatten() {
        let at467 = &At::Key(at, k465);
        match k465.as_str() {
            "owner" => {
                check_tenant_id(x466, at467)?;
            }
            "name" => {
                check_template_name(x466, at467)?;
            }
            "version" => {
                refuse(!(is_integer(x466)), at467, "not integer")?;
                refuse(below(x466, 1), at467, "below 1")?;
                refuse(above(x466, 4294967295), at467, "above 4294967295")?;
            }
            "backend" => {
                check_backend(x466, at467)?;
            }
            "manifest_digest" => {
                check_digest(x466, at467)?;
            }
            "origin" => {
                check_origin_id(x466, at467)?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x466, at467).is_ok())
                    + usize::from(x466.is_null());
                refuse(
                    matched != 1,
                    at467,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "mount_slots" => {
                refuse(!(x466.is_array()), at467, "not array")?;
                refuse(items_above(x466, 16), at467, "more than 16 items")?;
                for (i, x468) in x466.as_array().into_iter().flatten().enumerate() {
                    let at469 = &At::Index(at467, i);
                    check_template_mount_slot(x468, at469)?;
                }
            }
            "tools_release" => {
                let matched = usize::from(check_tools_release_name(x466, at467).is_ok())
                    + usize::from(x466.is_null());
                refuse(
                    matched != 1,
                    at467,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "published" => {
                refuse(!(x466.is_boolean()), at467, "not boolean")?;
            }
            "startups" => {
                refuse(!(x466.is_array()), at467, "not array")?;
                refuse(items_above(x466, 8), at467, "more than 8 items")?;
                for (i, x470) in x466.as_array().into_iter().flatten().enumerate() {
                    let at471 = &At::Index(at467, i);
                    check_startup_checkpoint(x470, at471)?;
                }
            }
            "coverage" => {
                refuse(!(x466.is_array()), at467, "not array")?;
                for (i, x472) in x466.as_array().into_iter().flatten().enumerate() {
                    let at473 = &At::Index(at467, i);
                    check_template_coverage(x472, at473)?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x466)), at467, "not integer")?;
                refuse(below(x466, 0), at467, "below 0")?;
            }
            "runtime" => {
                check_template_runtime(x466, at467)?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x466)), at467, "not integer")?;
                refuse(below(x466, 0), at467, "below 0")?;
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
    for (k474, x475) in v.as_object().into_iter().flatten() {
        let at476 = &At::Key(at, k474);
        match k474.as_str() {
            "versions" => {
                refuse(!(x475.is_array()), at476, "not array")?;
                for (i, x477) in x475.as_array().into_iter().flatten().enumerate() {
                    let at478 = &At::Index(at476, i);
                    check_template_version(x477, at478)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x475, at476)?;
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
    for (k479, x480) in v.as_object().into_iter().flatten() {
        let at481 = &At::Key(at, k479);
        match k479.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x480)), at481, "not integer")?;
                refuse(below(x480, 1), at481, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x480)), at481, "not integer")?;
                refuse(below(x480, 1), at481, "below 1")?;
            }
            _ => {
                return at481.fail("unknown field");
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
    for (k482, x483) in v.as_object().into_iter().flatten() {
        let at484 = &At::Key(at, k482);
        match k482.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x483) || x483.is_null()),
                    at484,
                    "not integer or null",
                )?;
                refuse(below(x483, 1), at484, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x483) || x483.is_null()),
                    at484,
                    "not integer or null",
                )?;
                refuse(below(x483, 1), at484, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x483)), at484, "not integer")?;
                refuse(below(x483, 1), at484, "below 1")?;
                refuse(above(x483, 3600), at484, "above 3600")?;
            }
            _ => {
                return at484.fail("unknown field");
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
    for (k485, x486) in v.as_object().into_iter().flatten() {
        let at487 = &At::Key(at, k485);
        match k485.as_str() {
            "toolkit_id" => {
                check_artifact_id(x486, at487)?;
            }
            "state" => {
                check_toolkit_state(x486, at487)?;
            }
            "digest" => {
                check_image_digest(x486, at487)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x486)), at487, "not integer")?;
                refuse(below(x486, 1), at487, "below 1")?;
            }
            "pushed" => {
                refuse(!(x486.is_boolean()), at487, "not boolean")?;
            }
            "description" => {
                refuse(!(x486.is_string()), at487, "not string")?;
                refuse(
                    chars_above(x486, 1024),
                    at487,
                    "longer than 1024 characters",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x486)), at487, "not integer")?;
                refuse(below(x486, 0), at487, "below 0")?;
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
    for (k488, x489) in v.as_object().into_iter().flatten() {
        let at490 = &At::Key(at, k488);
        match k488.as_str() {
            "toolkit" => {
                check_toolkit(x489, at490)?;
            }
            "operation" => {
                check_operation(x489, at490)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_toolkit_distribution_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k491, x492) in v.as_object().into_iter().flatten() {
        let at493 = &At::Key(at, k491);
        match k491.as_str() {
            "pushed" => {
                refuse(!(x492.is_boolean()), at493, "not boolean")?;
            }
            _ => {
                return at493.fail("unknown field");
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
    for (k494, x495) in v.as_object().into_iter().flatten() {
        let at496 = &At::Key(at, k494);
        match k494.as_str() {
            "toolkits" => {
                refuse(!(x495.is_array()), at496, "not array")?;
                for (i, x497) in x495.as_array().into_iter().flatten().enumerate() {
                    let at498 = &At::Index(at496, i);
                    check_toolkit(x497, at498)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x495, at496)?;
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
    for (k499, x500) in v.as_object().into_iter().flatten() {
        let at501 = &At::Key(at, k499);
        match k499.as_str() {
            "toolkit" => {
                check_artifact_id(x500, at501)?;
            }
            "path" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 2), at501, "shorter than 2 characters")?;
                refuse(
                    chars_above(x500, 4096),
                    at501,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_toolkit_mount_mode(x500, at501)?;
            }
            _ => {
                return at501.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k502, x503) in v.as_object().into_iter().flatten() {
        let at504 = &At::Key(at, k502);
        match k502.as_str() {
            "uid" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 0), at504, "below 0")?;
                refuse(above(x503, 4294967294), at504, "above 4294967294")?;
            }
            "gid" => {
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

fn check_toolkit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    for (k505, x506) in v.as_object().into_iter().flatten() {
        let at507 = &At::Key(at, k505);
        match k505.as_str() {
            "source" => {
                check_toolkit_source(x506, at507)?;
            }
            "format" => {
                check_toolkit_format(x506, at507)?;
            }
            "extract" => {
                refuse(!(x506.is_boolean()), at507, "not boolean")?;
            }
            "owner" => {
                check_toolkit_owner(x506, at507)?;
            }
            "pushed" => {
                refuse(!(x506.is_boolean()), at507, "not boolean")?;
            }
            "description" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(
                    chars_above(x506, 1024),
                    at507,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at507.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k508, x509) in v.as_object().into_iter().flatten() {
        let at510 = &At::Key(at, k508);
        match k508.as_str() {
            "url" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(chars_below(x509, 8), at510, "shorter than 8 characters")?;
                refuse(
                    chars_above(x509, 4096),
                    at510,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(chars_below(x509, 8), at510, "shorter than 8 characters")?;
                refuse(
                    chars_above(x509, 1024),
                    at510,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(chars_below(x509, 1), at510, "shorter than 1 characters")?;
                refuse(chars_above(x509, 64), at510, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(chars_below(x509, 1), at510, "shorter than 1 characters")?;
                refuse(chars_above(x509, 256), at510, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(chars_below(x509, 1), at510, "shorter than 1 characters")?;
                refuse(
                    chars_above(x509, 1024),
                    at510,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x509.is_string()), at510, "not string")?;
                refuse(chars_below(x509, 1), at510, "shorter than 1 characters")?;
                refuse(
                    chars_above(x509, 4096),
                    at510,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at510.fail("unknown field");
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
    for (k511, x512) in v.as_object().into_iter().flatten() {
        let at513 = &At::Key(at, k511);
        match k511.as_str() {
            "expected_epoch" => {
                refuse(!(x512.is_string()), at513, "not string")?;
                refuse(!fits(&RE_2, x512), at513, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x512)), at513, "not integer")?;
                refuse(below(x512, 0), at513, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x512, at513)?;
            }
            "env" => {
                check_env(x512, at513)?;
            }
            "remove" => {
                refuse(!(x512.is_array()), at513, "not array")?;
                refuse(items_above(x512, 128), at513, "more than 128 items")?;
                refuse(!unique(x512), at513, "items repeat")?;
                for (i, x514) in x512.as_array().into_iter().flatten().enumerate() {
                    let at515 = &At::Index(at513, i);
                    refuse(!(x514.is_string()), at515, "not string")?;
                    refuse(chars_above(x514, 256), at515, "longer than 256 characters")?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x512)), at513, "not integer")?;
                refuse(below(x512, 0), at513, "below 0")?;
                refuse(above(x512, 4294967294), at513, "above 4294967294")?;
            }
            _ => {
                return at513.fail("unknown field");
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
    for (k516, x517) in v.as_object().into_iter().flatten() {
        let at518 = &At::Key(at, k516);
        match k516.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 1), at518, "below 1")?;
            }
            "policy" => {
                check_network_policy_selection(x517, at518)?;
            }
            _ => {
                return at518.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k519, x520) in v.as_object().into_iter().flatten() {
        let at521 = &At::Key(at, k519);
        match k519.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x520)), at521, "not integer")?;
                refuse(below(x520, 1), at521, "below 1")?;
                refuse(above(x520, 32), at521, "above 32")?;
            }
            _ => {
                return at521.fail("unknown field");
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
    for (k522, x523) in v.as_object().into_iter().flatten() {
        let at524 = &At::Key(at, k522);
        match k522.as_str() {
            "reason" => {
                refuse(!(x523.is_string()), at524, "not string")?;
                refuse(
                    !(matches!(
                        x523.as_str(),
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
                    at524,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x523.is_string()), at524, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
            }
            _ => {
                return at524.fail("unknown field");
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
    for (k525, x526) in v.as_object().into_iter().flatten() {
        let at527 = &At::Key(at, k525);
        match k525.as_str() {
            "profile_id" => {
                check_warm_profile_id(x526, at527)?;
            }
            "source" => {
                check_warm_source(x526, at527)?;
            }
            "count" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 1), at527, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
            }
            "network" => {
                let matched = usize::from(check_network_input(x526, at527).is_ok())
                    + usize::from(x526.is_null());
                refuse(
                    matched != 1,
                    at527,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
            }
            "creating" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
            }
            "frozen_ready" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
            }
            "frozen_creating" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x526, at527).is_ok())
                    + usize::from(x526.is_null());
                refuse(
                    matched != 1,
                    at527,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at_ms" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
            }
            "updated_at_ms" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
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
    for (k528, x529) in v.as_object().into_iter().flatten() {
        let at530 = &At::Key(at, k528);
        match k528.as_str() {
            "profiles" => {
                refuse(!(x529.is_array()), at530, "not array")?;
                for (i, x531) in x529.as_array().into_iter().flatten().enumerate() {
                    let at532 = &At::Index(at530, i);
                    check_warm_profile(x531, at532)?;
                }
            }
            "next_cursor" => {
                check_next_cursor(x529, at530)?;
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
    for (k533, x534) in v.as_object().into_iter().flatten() {
        let at535 = &At::Key(at, k533);
        match k533.as_str() {
            "source" => {
                check_warm_source(x534, at535)?;
            }
            "count" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 1), at535, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "network" => {
                check_network_input(x534, at535)?;
            }
            _ => {
                return at535.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k536, x537) in v.as_object().into_iter().flatten() {
        let at538 = &At::Key(at, k536);
        match k536.as_str() {
            "kind" => {
                refuse(!(x537.is_string()), at538, "not string")?;
                refuse(
                    !(matches!(x537.as_str(), Some("restore"))),
                    at538,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x537.is_string()), at538, "not string")?;
                refuse(chars_below(x537, 1), at538, "shorter than 1 characters")?;
                refuse(chars_above(x537, 256), at538, "longer than 256 characters")?;
            }
            _ => {
                return at538.fail("unknown field");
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

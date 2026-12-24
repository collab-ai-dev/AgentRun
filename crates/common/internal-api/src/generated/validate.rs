// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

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
        "AbsentAnchorExpectation" => check_absent_anchor_expectation,
        "ActiveAnchor" => check_active_anchor,
        "ActiveAnchorExpectation" => check_active_anchor_expectation,
        "AgentWire" => check_agent_wire,
        "AnchorCommand" => check_anchor_command,
        "AnchorExpectation" => check_anchor_expectation,
        "AnchorPruneAnswer" => check_anchor_prune_answer,
        "AnchorPruneRequest" => check_anchor_prune_request,
        "AnchorReplica" => check_anchor_replica,
        "AnchorStateQuery" => check_anchor_state_query,
        "AnchorStates" => check_anchor_states,
        "AnchorWrite" => check_anchor_write,
        "ApplicationPhase" => check_application_phase,
        "ApplicationStart" => check_application_start,
        "ApplicationStatus" => check_application_status,
        "ApplicationStop" => check_application_stop,
        "ArchiveAbandonAnswer" => check_archive_abandon_answer,
        "ArchiveAbandonOutcome" => check_archive_abandon_outcome,
        "ArchiveAbandonRequest" => check_archive_abandon_request,
        "ArchiveArtifact" => check_archive_artifact,
        "ArchiveCommitAnswer" => check_archive_commit_answer,
        "ArchiveCommitOutcome" => check_archive_commit_outcome,
        "ArchiveCommitRequest" => check_archive_commit_request,
        "ArchiveFailRequest" => check_archive_fail_request,
        "ArchiveFailure" => check_archive_failure,
        "ArchiveTarget" => check_archive_target,
        "ArchivedAnchor" => check_archived_anchor,
        "ArchivedAnchorCounts" => check_archived_anchor_counts,
        "ArchivedAnchorExpectation" => check_archived_anchor_expectation,
        "ArtifactBlob" => check_artifact_blob,
        "ArtifactId" => check_artifact_id,
        "ArtifactKind" => check_artifact_kind,
        "ArtifactManifest" => check_artifact_manifest,
        "ArtifactProgress" => check_artifact_progress,
        "ArtifactProgressState" => check_artifact_progress_state,
        "ArtifactProviderIdentity" => check_artifact_provider_identity,
        "ArtifactQueryRequest" => check_artifact_query_request,
        "ArtifactReadyAnswer" => check_artifact_ready_answer,
        "ArtifactReadyOutcome" => check_artifact_ready_outcome,
        "ArtifactReadyRequest" => check_artifact_ready_request,
        "ArtifactSealRequest" => check_artifact_seal_request,
        "ArtifactSharing" => check_artifact_sharing,
        "ArtifactStageRequest" => check_artifact_stage_request,
        "ArtifactState" => check_artifact_state,
        "AuthorizedArtifactDescriptor" => check_authorized_artifact_descriptor,
        "AuthorizedArtifactKind" => check_authorized_artifact_kind,
        "BlobDigest" => check_blob_digest,
        "BootFingerprint" => check_boot_fingerprint,
        "BootStart" => check_boot_start,
        "CommittedArtifactDescriptor" => check_committed_artifact_descriptor,
        "Condemnation" => check_condemnation,
        "CondemnationDecisionRequest" => check_condemnation_decision_request,
        "CondemnationList" => check_condemnation_list,
        "CondemnationMode" => check_condemnation_mode,
        "CondemnationPurgeRequest" => check_condemnation_purge_request,
        "CondemnationRecordRequest" => check_condemnation_record_request,
        "CondemnationState" => check_condemnation_state,
        "CondemnedObject" => check_condemned_object,
        "ConfirmAnchorCommand" => check_confirm_anchor_command,
        "CoordinatorPlan" => check_coordinator_plan,
        "CopyId" => check_copy_id,
        "DataPlaneEndpoint" => check_data_plane_endpoint,
        "DataPlaneNode" => check_data_plane_node,
        "DataPlaneNodeTable" => check_data_plane_node_table,
        "DataPlaneOwner" => check_data_plane_owner,
        "DeleteAnchorCommand" => check_delete_anchor_command,
        "DeletedAnchor" => check_deleted_anchor,
        "DeletedReason" => check_deleted_reason,
        "DiskAtime" => check_disk_atime,
        "Disposition" => check_disposition,
        "DistributionLevel" => check_distribution_level,
        "EgressMode" => check_egress_mode,
        "EnvdVersion" => check_envd_version,
        "EnvironmentStatus" => check_environment_status,
        "EnvironmentUpdateMode" => check_environment_update_mode,
        "Evacuation" => check_evacuation,
        "EvacuationFailure" => check_evacuation_failure,
        "EvacuationPage" => check_evacuation_page,
        "EvacuationProgress" => check_evacuation_progress,
        "EvacuationRequest" => check_evacuation_request,
        "EvacuationStart" => check_evacuation_start,
        "EvacuationState" => check_evacuation_state,
        "ExecReadiness" => check_exec_readiness,
        "ExecutionId" => check_execution_id,
        "ExpiredOperationPage" => check_expired_operation_page,
        "ExpiryAction" => check_expiry_action,
        "GuestDiagnosticCpu" => check_guest_diagnostic_cpu,
        "GuestDiagnosticGuard" => check_guest_diagnostic_guard,
        "GuestDiagnosticMemory" => check_guest_diagnostic_memory,
        "GuestDiagnosticProcess" => check_guest_diagnostic_process,
        "GuestDiagnosticSample" => check_guest_diagnostic_sample,
        "GuestDiagnosticWorkload" => check_guest_diagnostic_workload,
        "GuestHookRun" => check_guest_hook_run,
        "GuestNetworkShape" => check_guest_network_shape,
        "GuestOomKill" => check_guest_oom_kill,
        "GuestSupervisedCommand" => check_guest_supervised_command,
        "GuestSupervisedEnd" => check_guest_supervised_end,
        "HandoffAdoptedMode" => check_handoff_adopted_mode,
        "HandoffAssignRequest" => check_handoff_assign_request,
        "HandoffAttempt" => check_handoff_attempt,
        "HandoffCommitRequest" => check_handoff_commit_request,
        "HandoffConfirmRequest" => check_handoff_confirm_request,
        "HandoffExpiryMode" => check_handoff_expiry_mode,
        "HandoffMode" => check_handoff_mode,
        "HandoffOnTimeout" => check_handoff_on_timeout,
        "HandoffOutcome" => check_handoff_outcome,
        "HandoffPausedMode" => check_handoff_paused_mode,
        "HandoffPlan" => check_handoff_plan,
        "HandoffRecovery" => check_handoff_recovery,
        "HandoffRecoveryPage" => check_handoff_recovery_page,
        "HandoffRestorePlan" => check_handoff_restore_plan,
        "HandoffRoundRequest" => check_handoff_round_request,
        "HandoffRounds" => check_handoff_rounds,
        "HandoffRunningMode" => check_handoff_running_mode,
        "HeldArtifactDescriptor" => check_held_artifact_descriptor,
        "HttpReadiness" => check_http_readiness,
        "InstanceUid" => check_instance_uid,
        "InternalArtifactListResponse" => check_internal_artifact_list_response,
        "InternalArtifactRecord" => check_internal_artifact_record,
        "InternalError" => check_internal_error,
        "InternalErrorCode" => check_internal_error_code,
        "InternalOperationChild" => check_internal_operation_child,
        "InternalOperationView" => check_internal_operation_view,
        "LifecyclePolicy" => check_lifecycle_policy,
        "LocalOnlySourcePolicy" => check_local_only_source_policy,
        "ManifestDigest" => check_manifest_digest,
        "MemResize" => check_mem_resize,
        "MemResizeMode" => check_mem_resize_mode,
        "MemoryChainRef" => check_memory_chain_ref,
        "MemoryCompression" => check_memory_compression,
        "MigrationError" => check_migration_error,
        "MigrationFailureRequest" => check_migration_failure_request,
        "MigrationReason" => check_migration_reason,
        "MigrationRequest" => check_migration_request,
        "MigrationStep" => check_migration_step,
        "MigrationStop" => check_migration_stop,
        "MigrationView" => check_migration_view,
        "NetworkBindingPhase" => check_network_binding_phase,
        "NetworkBindingStatus" => check_network_binding_status,
        "NetworkCapability" => check_network_capability,
        "NetworkDns" => check_network_dns,
        "NetworkDnsServer" => check_network_dns_server,
        "NetworkInput" => check_network_input,
        "NetworkInspectionProfile" => check_network_inspection_profile,
        "NetworkPolicyAllow" => check_network_policy_allow,
        "NetworkPolicyAllowMode" => check_network_policy_allow_mode,
        "NetworkPolicyAudit" => check_network_policy_audit,
        "NetworkPolicyBinding" => check_network_policy_binding,
        "NetworkPolicyContentRequest" => check_network_policy_content_request,
        "NetworkPolicyCursor" => check_network_policy_cursor,
        "NetworkPolicyDocument" => check_network_policy_document,
        "NetworkPolicyId" => check_network_policy_id,
        "NetworkPolicyMetadata" => check_network_policy_metadata,
        "NetworkPolicyPin" => check_network_policy_pin,
        "NetworkPolicyPortRange" => check_network_policy_port_range,
        "NetworkPolicyRecord" => check_network_policy_record,
        "NetworkPolicyReference" => check_network_policy_reference,
        "NetworkPolicyRule" => check_network_policy_rule,
        "NetworkPolicySelection" => check_network_policy_selection,
        "NetworkPolicySyncMode" => check_network_policy_sync_mode,
        "NetworkPolicySyncRequest" => check_network_policy_sync_request,
        "NetworkPolicySyncResponse" => check_network_policy_sync_response,
        "NetworkPolicyTransport" => check_network_policy_transport,
        "NetworkPolicyVersion" => check_network_policy_version,
        "NetworkPolicyVersionState" => check_network_policy_version_state,
        "NodeAnchorFence" => check_node_anchor_fence,
        "NodeArtifactHoldRequest" => check_node_artifact_hold_request,
        "NodeArtifactHoldResult" => check_node_artifact_hold_result,
        "NodeArtifactPrefetchRequest" => check_node_artifact_prefetch_request,
        "NodeArtifactPrefetchResult" => check_node_artifact_prefetch_result,
        "NodeArtifactReleaseRequest" => check_node_artifact_release_request,
        "NodeArtifactReleaseResult" => check_node_artifact_release_result,
        "NodeBackend" => check_node_backend,
        "NodeBootConfigured" => check_node_boot_configured,
        "NodeBootMarks" => check_node_boot_marks,
        "NodeBootRegistered" => check_node_boot_registered,
        "NodeCancelCreateAnswer" => check_node_cancel_create_answer,
        "NodeCancelCreateOutcome" => check_node_cancel_create_outcome,
        "NodeCancelCreateRequest" => check_node_cancel_create_request,
        "NodeCheckpointFailure" => check_node_checkpoint_failure,
        "NodeCheckpointParentState" => check_node_checkpoint_parent_state,
        "NodeCheckpointSnapshotState" => check_node_checkpoint_snapshot_state,
        "NodeClass" => check_node_class,
        "NodeCondemnation" => check_node_condemnation,
        "NodeCondemnationAck" => check_node_condemnation_ack,
        "NodeContactRecord" => check_node_contact_record,
        "NodeCpuLabel" => check_node_cpu_label,
        "NodeCreateOutcome" => check_node_create_outcome,
        "NodeCreateRequest" => check_node_create_request,
        "NodeCreateResponse" => check_node_create_response,
        "NodeCreateTiming" => check_node_create_timing,
        "NodeDiscardRunAnswer" => check_node_discard_run_answer,
        "NodeDiscardRunOutcome" => check_node_discard_run_outcome,
        "NodeDiscardRunRequest" => check_node_discard_run_request,
        "NodeEffectiveNetwork" => check_node_effective_network,
        "NodeExport" => check_node_export,
        "NodeExportRequest" => check_node_export_request,
        "NodeForkSourceRequest" => check_node_fork_source_request,
        "NodeForkSourceSealed" => check_node_fork_source_sealed,
        "NodeId" => check_node_id,
        "NodeImageDigest" => check_node_image_digest,
        "NodeInboundHoldRequest" => check_node_inbound_hold_request,
        "NodeInboundHoldResult" => check_node_inbound_hold_result,
        "NodeInboundReleaseRequest" => check_node_inbound_release_request,
        "NodeInboundReleaseResult" => check_node_inbound_release_result,
        "NodeInstanceKey" => check_node_instance_key,
        "NodeKillRequest" => check_node_kill_request,
        "NodeLiveFs" => check_node_live_fs,
        "NodeLiveFsCapture" => check_node_live_fs_capture,
        "NodeLiveFsDelivery" => check_node_live_fs_delivery,
        "NodeMaterializeOutcome" => check_node_materialize_outcome,
        "NodeMaterializeRequest" => check_node_materialize_request,
        "NodeMaterializeResult" => check_node_materialize_result,
        "NodeMountAccess" => check_node_mount_access,
        "NodeMountCacheLookups" => check_node_mount_cache_lookups,
        "NodeMountCachePreset" => check_node_mount_cache_preset,
        "NodeMountDax" => check_node_mount_dax,
        "NodeMountDaxMode" => check_node_mount_dax_mode,
        "NodeMountDeclaration" => check_node_mount_declaration,
        "NodeMountDeviceProfile" => check_node_mount_device_profile,
        "NodeMountEphemeralFs" => check_node_mount_ephemeral_fs,
        "NodeMountSnapshotPolicy" => check_node_mount_snapshot_policy,
        "NodeMountSource" => check_node_mount_source,
        "NodeMountSourceKind" => check_node_mount_source_kind,
        "NodeMutationRequest" => check_node_mutation_request,
        "NodeNetworkAuthority" => check_node_network_authority,
        "NodeNetworkInput" => check_node_network_input,
        "NodeNetworkPolicyPrepareRequest" => check_node_network_policy_prepare_request,
        "NodeNetworkPolicySyncResponse" => check_node_network_policy_sync_response,
        "NodeNetworkRequirement" => check_node_network_requirement,
        "NodeNotice" => check_node_notice,
        "NodeNoticeBatch" => check_node_notice_batch,
        "NodeNoticeKind" => check_node_notice_kind,
        "NodeNoticePage" => check_node_notice_page,
        "NodeNoticeRequest" => check_node_notice_request,
        "NodeOperationAccepted" => check_node_operation_accepted,
        "NodeOperationDisposition" => check_node_operation_disposition,
        "NodeOperationPhase" => check_node_operation_phase,
        "NodePauseRequest" => check_node_pause_request,
        "NodePauseSealed" => check_node_pause_sealed,
        "NodePeerEndpoint" => check_node_peer_endpoint,
        "NodeProbe" => check_node_probe,
        "NodePublicationFailure" => check_node_publication_failure,
        "NodePublicationFailureClass" => check_node_publication_failure_class,
        "NodePublicationPhase" => check_node_publication_phase,
        "NodePublicationRequest" => check_node_publication_request,
        "NodePublicationStatus" => check_node_publication_status,
        "NodePublishStartup" => check_node_publish_startup,
        "NodeRecord" => check_node_record,
        "NodeRegistrationAccepted" => check_node_registration_accepted,
        "NodeRegistrationRequest" => check_node_registration_request,
        "NodeRegistrySnapshot" => check_node_registry_snapshot,
        "NodeResizeRequest" => check_node_resize_request,
        "NodeResourceAmounts" => check_node_resource_amounts,
        "NodeResourceCatalog" => check_node_resource_catalog,
        "NodeRestartApplicationRequest" => check_node_restart_application_request,
        "NodeRestoreAttempt" => check_node_restore_attempt,
        "NodeRestoreFence" => check_node_restore_fence,
        "NodeRestoreFenceAnswer" => check_node_restore_fence_answer,
        "NodeRestoreFenceOutcome" => check_node_restore_fence_outcome,
        "NodeRestoreRequest" => check_node_restore_request,
        "NodeRestoreSnapshotConfigured" => check_node_restore_snapshot_configured,
        "NodeRestoreSnapshotRegistered" => check_node_restore_snapshot_registered,
        "NodeRestoreStartupLocal" => check_node_restore_startup_local,
        "NodeRestoreStartupRegistered" => check_node_restore_startup_registered,
        "NodeRestoreState" => check_node_restore_state,
        "NodeRestoreStatus" => check_node_restore_status,
        "NodeResumeReady" => check_node_resume_ready,
        "NodeResumeRequest" => check_node_resume_request,
        "NodeRollbackRequest" => check_node_rollback_request,
        "NodeRootfsCheckpointAccepted" => check_node_rootfs_checkpoint_accepted,
        "NodeRootfsCheckpointRequest" => check_node_rootfs_checkpoint_request,
        "NodeRunFence" => check_node_run_fence,
        "NodeSandboxExports" => check_node_sandbox_exports,
        "NodeSandboxLifecycle" => check_node_sandbox_lifecycle,
        "NodeSandboxPatchRequest" => check_node_sandbox_patch_request,
        "NodeSandboxQueryRequest" => check_node_sandbox_query_request,
        "NodeSandboxQueryResponse" => check_node_sandbox_query_response,
        "NodeSandboxRecord" => check_node_sandbox_record,
        "NodeSequence" => check_node_sequence,
        "NodeStart" => check_node_start,
        "NodeTag" => check_node_tag,
        "NodeTakeOutcome" => check_node_take_outcome,
        "NodeTakeRequest" => check_node_take_request,
        "NodeTakeResponse" => check_node_take_response,
        "NodeTemplatePrepareRequest" => check_node_template_prepare_request,
        "NodeTemplatePublishRequest" => check_node_template_publish_request,
        "NodeTemplatePublished" => check_node_template_published,
        "NodeToolkitBuild" => check_node_toolkit_build,
        "NodeToolkitBuildRequest" => check_node_toolkit_build_request,
        "NodeToolkitBuildState" => check_node_toolkit_build_state,
        "NodeToolkitFormat" => check_node_toolkit_format,
        "NodeToolkitMount" => check_node_toolkit_mount,
        "NodeToolkitMountMode" => check_node_toolkit_mount_mode,
        "NodeToolkitOwner" => check_node_toolkit_owner,
        "NodeToolkitSource" => check_node_toolkit_source,
        "NodeUpdateEnvironmentRequest" => check_node_update_environment_request,
        "NodeUpdateNetworkPolicyRequest" => check_node_update_network_policy_request,
        "NodeWarmKillOutcome" => check_node_warm_kill_outcome,
        "NodeWarmKillRequest" => check_node_warm_kill_request,
        "NodeWarmKillResponse" => check_node_warm_kill_response,
        "NodeWarmListRequest" => check_node_warm_list_request,
        "NodeWarmListResponse" => check_node_warm_list_response,
        "NodeWarmListed" => check_node_warm_listed,
        "NodeWarmSpec" => check_node_warm_spec,
        "NodeWatchBatch" => check_node_watch_batch,
        "NodeWatchEvent" => check_node_watch_event,
        "NodeWorkload" => check_node_workload,
        "ObjectCompression" => check_object_compression,
        "ObjectCopyRef" => check_object_copy_ref,
        "ObjectReachAnswer" => check_object_reach_answer,
        "ObjectReachQuery" => check_object_reach_query,
        "OperationChildState" => check_operation_child_state,
        "OperationCreateRequest" => check_operation_create_request,
        "OperationEvent" => check_operation_event,
        "OperationEventBatch" => check_operation_event_batch,
        "OperationFailureRequest" => check_operation_failure_request,
        "OperationId" => check_operation_id,
        "OperationKind" => check_operation_kind,
        "OperationLease" => check_operation_lease,
        "OperationLeaseRequest" => check_operation_lease_request,
        "OperationPhase" => check_operation_phase,
        "OperationStatus" => check_operation_status,
        "OperationUpdateRequest" => check_operation_update_request,
        "OriginCopiesAnswer" => check_origin_copies_answer,
        "OriginCopiesAnswerCopiesItem" => check_origin_copies_answer_copies_item,
        "OriginCopiesRequest" => check_origin_copies_request,
        "OriginId" => check_origin_id,
        "OriginObjectKey" => check_origin_object_key,
        "OriginObjectName" => check_origin_object_name,
        "ParentContinuation" => check_parent_continuation,
        "PauseKind" => check_pause_kind,
        "PauseRetention" => check_pause_retention,
        "PeerHeld" => check_peer_held,
        "PeerHolder" => check_peer_holder,
        "PendingAnchorExpectation" => check_pending_anchor_expectation,
        "PendingRestore" => check_pending_restore,
        "PublishedImage" => check_published_image,
        "PublishedImageRole" => check_published_image_role,
        "PublishedStartupPlan" => check_published_startup_plan,
        "PushedToolkit" => check_pushed_toolkit,
        "PushedToolkits" => check_pushed_toolkits,
        "QualifiedRemoteMemoryBackends" => check_qualified_remote_memory_backends,
        "QualifiedRootfsRealizations" => check_qualified_rootfs_realizations,
        "QuotaMode" => check_quota_mode,
        "RangeDiscoveryCoverage" => check_range_discovery_coverage,
        "RangeDiscoveryInterest" => check_range_discovery_interest,
        "RangeDiscoveryRequest" => check_range_discovery_request,
        "RangeDiscoveryResponse" => check_range_discovery_response,
        "RangePeerMember" => check_range_peer_member,
        "RangeProviderHint" => check_range_provider_hint,
        "ReadinessProbe" => check_readiness_probe,
        "ReadyArtifactDescriptor" => check_ready_artifact_descriptor,
        "ReapLease" => check_reap_lease,
        "ReapLeaseClaim" => check_reap_lease_claim,
        "RecoveryBinding" => check_recovery_binding,
        "RedisDegradeMode" => check_redis_degrade_mode,
        "RegisteredStartupRef" => check_registered_startup_ref,
        "RegisteredTemplateRef" => check_registered_template_ref,
        "RemoteMemoryBackend" => check_remote_memory_backend,
        "RemoteMemoryBackends" => check_remote_memory_backends,
        "RemoteSourcePolicy" => check_remote_source_policy,
        "ReplicaCommitAnswer" => check_replica_commit_answer,
        "ReplicaCommitOutcome" => check_replica_commit_outcome,
        "ReplicaCommitRequest" => check_replica_commit_request,
        "ReplicaPeriodSecs" => check_replica_period_secs,
        "ReplicaReleaseAnswer" => check_replica_release_answer,
        "ReplicaReleaseOutcome" => check_replica_release_outcome,
        "ReplicaReleaseRequest" => check_replica_release_request,
        "RequestedCompletion" => check_requested_completion,
        "ResourceRequest" => check_resource_request,
        "RestartApplicationRequest" => check_restart_application_request,
        "RestoreActivation" => check_restore_activation,
        "RestoreExpiry" => check_restore_expiry,
        "RestoreFormat" => check_restore_format,
        "ResumeAnchorCommand" => check_resume_anchor_command,
        "ResumeMode" => check_resume_mode,
        "RevertAnchorCommand" => check_revert_anchor_command,
        "RootfsChainBase" => check_rootfs_chain_base,
        "RootfsChainRef" => check_rootfs_chain_ref,
        "RootfsRealization" => check_rootfs_realization,
        "RootfsRealizations" => check_rootfs_realizations,
        "SandboxAnchor" => check_sandbox_anchor,
        "SandboxAnchorSnapshot" => check_sandbox_anchor_snapshot,
        "SandboxClass" => check_sandbox_class,
        "SandboxDiagnostics" => check_sandbox_diagnostics,
        "SandboxDiagnosticsInstance" => check_sandbox_diagnostics_instance,
        "SandboxDiagnosticsRequest" => check_sandbox_diagnostics_request,
        "SandboxDiagnosticsSample" => check_sandbox_diagnostics_sample,
        "SandboxEndReason" => check_sandbox_end_reason,
        "SandboxEnvdUsage" => check_sandbox_envd_usage,
        "SandboxGuestUsage" => check_sandbox_guest_usage,
        "SandboxHostUsage" => check_sandbox_host_usage,
        "SandboxId" => check_sandbox_id,
        "SandboxLimits" => check_sandbox_limits,
        "SandboxMemoryGuardRequest" => check_sandbox_memory_guard_request,
        "SandboxMountAccess" => check_sandbox_mount_access,
        "SandboxNetworkUsage" => check_sandbox_network_usage,
        "SandboxProgress" => check_sandbox_progress,
        "SandboxRestoreSpec" => check_sandbox_restore_spec,
        "SandboxSentryDump" => check_sandbox_sentry_dump,
        "SandboxSentryDumps" => check_sandbox_sentry_dumps,
        "SandboxSentryDumpsRequest" => check_sandbox_sentry_dumps_request,
        "SandboxSentryHealth" => check_sandbox_sentry_health,
        "SandboxSentryLauncher" => check_sandbox_sentry_launcher,
        "SandboxSentryMetric" => check_sandbox_sentry_metric,
        "SandboxSentryReport" => check_sandbox_sentry_report,
        "SandboxSentryStuck" => check_sandbox_sentry_stuck,
        "SandboxUsage" => check_sandbox_usage,
        "SealedArtifactDescriptor" => check_sealed_artifact_descriptor,
        "SealedToolkitSource" => check_sealed_toolkit_source,
        "ServedFrom" => check_served_from,
        "SnapshotReuse" => check_snapshot_reuse,
        "SourceClass" => check_source_class,
        "SourcePolicy" => check_source_policy,
        "StartupSnapshotOf" => check_startup_snapshot_of,
        "StoreArchiveAbandon" => check_store_archive_abandon,
        "StoreArchiveCommit" => check_store_archive_commit,
        "StoreDistributedTemplates" => check_store_distributed_templates,
        "StoreHandoffCommit" => check_store_handoff_commit,
        "StoreReplicaCommit" => check_store_replica_commit,
        "StoreReplicaRelease" => check_store_replica_release,
        "StoreTemplateDistribution" => check_store_template_distribution,
        "StoreTemplatePage" => check_store_template_page,
        "StoreTemplateRecord" => check_store_template_record,
        "StoreTemplateRegistration" => check_store_template_registration,
        "StoreTemplateStartupRecord" => check_store_template_startup_record,
        "StoreToolkit" => check_store_toolkit,
        "StoreToolkitBody" => check_store_toolkit_body,
        "StoreToolkitCatalog" => check_store_toolkit_catalog,
        "StoreToolkitState" => check_store_toolkit_state,
        "StoreWarmFailureRecord" => check_store_warm_failure_record,
        "StoreWarmProfile" => check_store_warm_profile,
        "StoreWarmProfileSet" => check_store_warm_profile_set,
        "TcpReadiness" => check_tcp_readiness,
        "TemplateCatalogChanges" => check_template_catalog_changes,
        "TemplateCatalogEntry" => check_template_catalog_entry,
        "TemplateCatalogPage" => check_template_catalog_page,
        "TemplateCatalogVersion" => check_template_catalog_version,
        "TemplateExpiryHookAbort" => check_template_expiry_hook_abort,
        "TemplateFilesystem" => check_template_filesystem,
        "TemplateHook" => check_template_hook,
        "TemplateHookAction" => check_template_hook_action,
        "TemplateHookFailure" => check_template_hook_failure,
        "TemplateHookMode" => check_template_hook_mode,
        "TemplateHooks" => check_template_hooks,
        "TemplateLiveness" => check_template_liveness,
        "TemplateLivenessProbe" => check_template_liveness_probe,
        "TemplateMountSlot" => check_template_mount_slot,
        "TemplatePublishPlan" => check_template_publish_plan,
        "TemplateReadiness" => check_template_readiness,
        "TemplateRestart" => check_template_restart,
        "TemplateSentryOptions" => check_template_sentry_options,
        "TemplateStart" => check_template_start,
        "TemplateStartup" => check_template_startup,
        "TemplateStartupProducer" => check_template_startup_producer,
        "TemplateTargetAck" => check_template_target_ack,
        "TemplateTargetPush" => check_template_target_push,
        "TemplateTargetRefusal" => check_template_target_refusal,
        "TemplateTools" => check_template_tools,
        "Tenancy" => check_tenancy,
        "TenantArchivedCount" => check_tenant_archived_count,
        "TenantId" => check_tenant_id,
        "TenantName" => check_tenant_name,
        "TenantPolicy" => check_tenant_policy,
        "TenantPolicySnapshot" => check_tenant_policy_snapshot,
        "TenantRecord" => check_tenant_record,
        "TenantRegistration" => check_tenant_registration,
        "TenantVirt" => check_tenant_virt,
        "TokenRate" => check_token_rate,
        "ToolkitBuildPlan" => check_toolkit_build_plan,
        "ToolkitFailRequest" => check_toolkit_fail_request,
        "ToolkitHost" => check_toolkit_host,
        "ToolkitHosts" => check_toolkit_hosts,
        "ToolkitPushRequest" => check_toolkit_push_request,
        "ToolkitReadyRequest" => check_toolkit_ready_request,
        "ToolkitStage" => check_toolkit_stage,
        "ToolsImage" => check_tools_image,
        "ToolsKernel" => check_tools_kernel,
        "ToolsRelease" => check_tools_release,
        "ToolsReleaseName" => check_tools_release_name,
        "ToolsReleaseStage" => check_tools_release_stage,
        "ToolsReleaseState" => check_tools_release_state,
        "ToolsReleases" => check_tools_releases,
        "UpdateEnvironmentRequest" => check_update_environment_request,
        "VcpusResize" => check_vcpus_resize,
        "Virt" => check_virt,
        "WarmCreateRequest" => check_warm_create_request,
        "WarmCreated" => check_warm_created,
        "WarmFailure" => check_warm_failure,
        "WarmKey" => check_warm_key,
        "WarmProfileId" => check_warm_profile_id,
        "WarmResolution" => check_warm_resolution,
        "WarmResolutionState" => check_warm_resolution_state,
        "WarmResolveRequest" => check_warm_resolve_request,
        "WarmRestoreStart" => check_warm_restore_start,
        "WarmSource" => check_warm_source,
        "WarmStockKillOutcome" => check_warm_stock_kill_outcome,
        "WarmStockKillRequest" => check_warm_stock_kill_request,
        "WarmStockKillResult" => check_warm_stock_kill_result,
        "WarmStockKilled" => check_warm_stock_killed,
        "WarmStockList" => check_warm_stock_list,
        "WarmStockListRequest" => check_warm_stock_list_request,
        "WarmStockListed" => check_warm_stock_listed,
        "WarmTemplateKind" => check_warm_template_kind,
        "WarmTemplateView" => check_warm_template_view,
        _ => return None,
    };
    Some(check(value, &At::Root))
}

/// Every schema name of the document, sorted.
pub const NAMES: &[&str] = &[
    "AbsentAnchorExpectation",
    "ActiveAnchor",
    "ActiveAnchorExpectation",
    "AgentWire",
    "AnchorCommand",
    "AnchorExpectation",
    "AnchorPruneAnswer",
    "AnchorPruneRequest",
    "AnchorReplica",
    "AnchorStateQuery",
    "AnchorStates",
    "AnchorWrite",
    "ApplicationPhase",
    "ApplicationStart",
    "ApplicationStatus",
    "ApplicationStop",
    "ArchiveAbandonAnswer",
    "ArchiveAbandonOutcome",
    "ArchiveAbandonRequest",
    "ArchiveArtifact",
    "ArchiveCommitAnswer",
    "ArchiveCommitOutcome",
    "ArchiveCommitRequest",
    "ArchiveFailRequest",
    "ArchiveFailure",
    "ArchiveTarget",
    "ArchivedAnchor",
    "ArchivedAnchorCounts",
    "ArchivedAnchorExpectation",
    "ArtifactBlob",
    "ArtifactId",
    "ArtifactKind",
    "ArtifactManifest",
    "ArtifactProgress",
    "ArtifactProgressState",
    "ArtifactProviderIdentity",
    "ArtifactQueryRequest",
    "ArtifactReadyAnswer",
    "ArtifactReadyOutcome",
    "ArtifactReadyRequest",
    "ArtifactSealRequest",
    "ArtifactSharing",
    "ArtifactStageRequest",
    "ArtifactState",
    "AuthorizedArtifactDescriptor",
    "AuthorizedArtifactKind",
    "BlobDigest",
    "BootFingerprint",
    "BootStart",
    "CommittedArtifactDescriptor",
    "Condemnation",
    "CondemnationDecisionRequest",
    "CondemnationList",
    "CondemnationMode",
    "CondemnationPurgeRequest",
    "CondemnationRecordRequest",
    "CondemnationState",
    "CondemnedObject",
    "ConfirmAnchorCommand",
    "CoordinatorPlan",
    "CopyId",
    "DataPlaneEndpoint",
    "DataPlaneNode",
    "DataPlaneNodeTable",
    "DataPlaneOwner",
    "DeleteAnchorCommand",
    "DeletedAnchor",
    "DeletedReason",
    "DiskAtime",
    "Disposition",
    "DistributionLevel",
    "EgressMode",
    "EnvdVersion",
    "EnvironmentStatus",
    "EnvironmentUpdateMode",
    "Evacuation",
    "EvacuationFailure",
    "EvacuationPage",
    "EvacuationProgress",
    "EvacuationRequest",
    "EvacuationStart",
    "EvacuationState",
    "ExecReadiness",
    "ExecutionId",
    "ExpiredOperationPage",
    "ExpiryAction",
    "GuestDiagnosticCpu",
    "GuestDiagnosticGuard",
    "GuestDiagnosticMemory",
    "GuestDiagnosticProcess",
    "GuestDiagnosticSample",
    "GuestDiagnosticWorkload",
    "GuestHookRun",
    "GuestNetworkShape",
    "GuestOomKill",
    "GuestSupervisedCommand",
    "GuestSupervisedEnd",
    "HandoffAdoptedMode",
    "HandoffAssignRequest",
    "HandoffAttempt",
    "HandoffCommitRequest",
    "HandoffConfirmRequest",
    "HandoffExpiryMode",
    "HandoffMode",
    "HandoffOnTimeout",
    "HandoffOutcome",
    "HandoffPausedMode",
    "HandoffPlan",
    "HandoffRecovery",
    "HandoffRecoveryPage",
    "HandoffRestorePlan",
    "HandoffRoundRequest",
    "HandoffRounds",
    "HandoffRunningMode",
    "HeldArtifactDescriptor",
    "HttpReadiness",
    "InstanceUid",
    "InternalArtifactListResponse",
    "InternalArtifactRecord",
    "InternalError",
    "InternalErrorCode",
    "InternalOperationChild",
    "InternalOperationView",
    "LifecyclePolicy",
    "LocalOnlySourcePolicy",
    "ManifestDigest",
    "MemResize",
    "MemResizeMode",
    "MemoryChainRef",
    "MemoryCompression",
    "MigrationError",
    "MigrationFailureRequest",
    "MigrationReason",
    "MigrationRequest",
    "MigrationStep",
    "MigrationStop",
    "MigrationView",
    "NetworkBindingPhase",
    "NetworkBindingStatus",
    "NetworkCapability",
    "NetworkDns",
    "NetworkDnsServer",
    "NetworkInput",
    "NetworkInspectionProfile",
    "NetworkPolicyAllow",
    "NetworkPolicyAllowMode",
    "NetworkPolicyAudit",
    "NetworkPolicyBinding",
    "NetworkPolicyContentRequest",
    "NetworkPolicyCursor",
    "NetworkPolicyDocument",
    "NetworkPolicyId",
    "NetworkPolicyMetadata",
    "NetworkPolicyPin",
    "NetworkPolicyPortRange",
    "NetworkPolicyRecord",
    "NetworkPolicyReference",
    "NetworkPolicyRule",
    "NetworkPolicySelection",
    "NetworkPolicySyncMode",
    "NetworkPolicySyncRequest",
    "NetworkPolicySyncResponse",
    "NetworkPolicyTransport",
    "NetworkPolicyVersion",
    "NetworkPolicyVersionState",
    "NodeAnchorFence",
    "NodeArtifactHoldRequest",
    "NodeArtifactHoldResult",
    "NodeArtifactPrefetchRequest",
    "NodeArtifactPrefetchResult",
    "NodeArtifactReleaseRequest",
    "NodeArtifactReleaseResult",
    "NodeBackend",
    "NodeBootConfigured",
    "NodeBootMarks",
    "NodeBootRegistered",
    "NodeCancelCreateAnswer",
    "NodeCancelCreateOutcome",
    "NodeCancelCreateRequest",
    "NodeCheckpointFailure",
    "NodeCheckpointParentState",
    "NodeCheckpointSnapshotState",
    "NodeClass",
    "NodeCondemnation",
    "NodeCondemnationAck",
    "NodeContactRecord",
    "NodeCpuLabel",
    "NodeCreateOutcome",
    "NodeCreateRequest",
    "NodeCreateResponse",
    "NodeCreateTiming",
    "NodeDiscardRunAnswer",
    "NodeDiscardRunOutcome",
    "NodeDiscardRunRequest",
    "NodeEffectiveNetwork",
    "NodeExport",
    "NodeExportRequest",
    "NodeForkSourceRequest",
    "NodeForkSourceSealed",
    "NodeId",
    "NodeImageDigest",
    "NodeInboundHoldRequest",
    "NodeInboundHoldResult",
    "NodeInboundReleaseRequest",
    "NodeInboundReleaseResult",
    "NodeInstanceKey",
    "NodeKillRequest",
    "NodeLiveFs",
    "NodeLiveFsCapture",
    "NodeLiveFsDelivery",
    "NodeMaterializeOutcome",
    "NodeMaterializeRequest",
    "NodeMaterializeResult",
    "NodeMountAccess",
    "NodeMountCacheLookups",
    "NodeMountCachePreset",
    "NodeMountDax",
    "NodeMountDaxMode",
    "NodeMountDeclaration",
    "NodeMountDeviceProfile",
    "NodeMountEphemeralFs",
    "NodeMountSnapshotPolicy",
    "NodeMountSource",
    "NodeMountSourceKind",
    "NodeMutationRequest",
    "NodeNetworkAuthority",
    "NodeNetworkInput",
    "NodeNetworkPolicyPrepareRequest",
    "NodeNetworkPolicySyncResponse",
    "NodeNetworkRequirement",
    "NodeNotice",
    "NodeNoticeBatch",
    "NodeNoticeKind",
    "NodeNoticePage",
    "NodeNoticeRequest",
    "NodeOperationAccepted",
    "NodeOperationDisposition",
    "NodeOperationPhase",
    "NodePauseRequest",
    "NodePauseSealed",
    "NodePeerEndpoint",
    "NodeProbe",
    "NodePublicationFailure",
    "NodePublicationFailureClass",
    "NodePublicationPhase",
    "NodePublicationRequest",
    "NodePublicationStatus",
    "NodePublishStartup",
    "NodeRecord",
    "NodeRegistrationAccepted",
    "NodeRegistrationRequest",
    "NodeRegistrySnapshot",
    "NodeResizeRequest",
    "NodeResourceAmounts",
    "NodeResourceCatalog",
    "NodeRestartApplicationRequest",
    "NodeRestoreAttempt",
    "NodeRestoreFence",
    "NodeRestoreFenceAnswer",
    "NodeRestoreFenceOutcome",
    "NodeRestoreRequest",
    "NodeRestoreSnapshotConfigured",
    "NodeRestoreSnapshotRegistered",
    "NodeRestoreStartupLocal",
    "NodeRestoreStartupRegistered",
    "NodeRestoreState",
    "NodeRestoreStatus",
    "NodeResumeReady",
    "NodeResumeRequest",
    "NodeRollbackRequest",
    "NodeRootfsCheckpointAccepted",
    "NodeRootfsCheckpointRequest",
    "NodeRunFence",
    "NodeSandboxExports",
    "NodeSandboxLifecycle",
    "NodeSandboxPatchRequest",
    "NodeSandboxQueryRequest",
    "NodeSandboxQueryResponse",
    "NodeSandboxRecord",
    "NodeSequence",
    "NodeStart",
    "NodeTag",
    "NodeTakeOutcome",
    "NodeTakeRequest",
    "NodeTakeResponse",
    "NodeTemplatePrepareRequest",
    "NodeTemplatePublishRequest",
    "NodeTemplatePublished",
    "NodeToolkitBuild",
    "NodeToolkitBuildRequest",
    "NodeToolkitBuildState",
    "NodeToolkitFormat",
    "NodeToolkitMount",
    "NodeToolkitMountMode",
    "NodeToolkitOwner",
    "NodeToolkitSource",
    "NodeUpdateEnvironmentRequest",
    "NodeUpdateNetworkPolicyRequest",
    "NodeWarmKillOutcome",
    "NodeWarmKillRequest",
    "NodeWarmKillResponse",
    "NodeWarmListRequest",
    "NodeWarmListResponse",
    "NodeWarmListed",
    "NodeWarmSpec",
    "NodeWatchBatch",
    "NodeWatchEvent",
    "NodeWorkload",
    "ObjectCompression",
    "ObjectCopyRef",
    "ObjectReachAnswer",
    "ObjectReachQuery",
    "OperationChildState",
    "OperationCreateRequest",
    "OperationEvent",
    "OperationEventBatch",
    "OperationFailureRequest",
    "OperationId",
    "OperationKind",
    "OperationLease",
    "OperationLeaseRequest",
    "OperationPhase",
    "OperationStatus",
    "OperationUpdateRequest",
    "OriginCopiesAnswer",
    "OriginCopiesAnswerCopiesItem",
    "OriginCopiesRequest",
    "OriginId",
    "OriginObjectKey",
    "OriginObjectName",
    "ParentContinuation",
    "PauseKind",
    "PauseRetention",
    "PeerHeld",
    "PeerHolder",
    "PendingAnchorExpectation",
    "PendingRestore",
    "PublishedImage",
    "PublishedImageRole",
    "PublishedStartupPlan",
    "PushedToolkit",
    "PushedToolkits",
    "QualifiedRemoteMemoryBackends",
    "QualifiedRootfsRealizations",
    "QuotaMode",
    "RangeDiscoveryCoverage",
    "RangeDiscoveryInterest",
    "RangeDiscoveryRequest",
    "RangeDiscoveryResponse",
    "RangePeerMember",
    "RangeProviderHint",
    "ReadinessProbe",
    "ReadyArtifactDescriptor",
    "ReapLease",
    "ReapLeaseClaim",
    "RecoveryBinding",
    "RedisDegradeMode",
    "RegisteredStartupRef",
    "RegisteredTemplateRef",
    "RemoteMemoryBackend",
    "RemoteMemoryBackends",
    "RemoteSourcePolicy",
    "ReplicaCommitAnswer",
    "ReplicaCommitOutcome",
    "ReplicaCommitRequest",
    "ReplicaPeriodSecs",
    "ReplicaReleaseAnswer",
    "ReplicaReleaseOutcome",
    "ReplicaReleaseRequest",
    "RequestedCompletion",
    "ResourceRequest",
    "RestartApplicationRequest",
    "RestoreActivation",
    "RestoreExpiry",
    "RestoreFormat",
    "ResumeAnchorCommand",
    "ResumeMode",
    "RevertAnchorCommand",
    "RootfsChainBase",
    "RootfsChainRef",
    "RootfsRealization",
    "RootfsRealizations",
    "SandboxAnchor",
    "SandboxAnchorSnapshot",
    "SandboxClass",
    "SandboxDiagnostics",
    "SandboxDiagnosticsInstance",
    "SandboxDiagnosticsRequest",
    "SandboxDiagnosticsSample",
    "SandboxEndReason",
    "SandboxEnvdUsage",
    "SandboxGuestUsage",
    "SandboxHostUsage",
    "SandboxId",
    "SandboxLimits",
    "SandboxMemoryGuardRequest",
    "SandboxMountAccess",
    "SandboxNetworkUsage",
    "SandboxProgress",
    "SandboxRestoreSpec",
    "SandboxSentryDump",
    "SandboxSentryDumps",
    "SandboxSentryDumpsRequest",
    "SandboxSentryHealth",
    "SandboxSentryLauncher",
    "SandboxSentryMetric",
    "SandboxSentryReport",
    "SandboxSentryStuck",
    "SandboxUsage",
    "SealedArtifactDescriptor",
    "SealedToolkitSource",
    "ServedFrom",
    "SnapshotReuse",
    "SourceClass",
    "SourcePolicy",
    "StartupSnapshotOf",
    "StoreArchiveAbandon",
    "StoreArchiveCommit",
    "StoreDistributedTemplates",
    "StoreHandoffCommit",
    "StoreReplicaCommit",
    "StoreReplicaRelease",
    "StoreTemplateDistribution",
    "StoreTemplatePage",
    "StoreTemplateRecord",
    "StoreTemplateRegistration",
    "StoreTemplateStartupRecord",
    "StoreToolkit",
    "StoreToolkitBody",
    "StoreToolkitCatalog",
    "StoreToolkitState",
    "StoreWarmFailureRecord",
    "StoreWarmProfile",
    "StoreWarmProfileSet",
    "TcpReadiness",
    "TemplateCatalogChanges",
    "TemplateCatalogEntry",
    "TemplateCatalogPage",
    "TemplateCatalogVersion",
    "TemplateExpiryHookAbort",
    "TemplateFilesystem",
    "TemplateHook",
    "TemplateHookAction",
    "TemplateHookFailure",
    "TemplateHookMode",
    "TemplateHooks",
    "TemplateLiveness",
    "TemplateLivenessProbe",
    "TemplateMountSlot",
    "TemplatePublishPlan",
    "TemplateReadiness",
    "TemplateRestart",
    "TemplateSentryOptions",
    "TemplateStart",
    "TemplateStartup",
    "TemplateStartupProducer",
    "TemplateTargetAck",
    "TemplateTargetPush",
    "TemplateTargetRefusal",
    "TemplateTools",
    "Tenancy",
    "TenantArchivedCount",
    "TenantId",
    "TenantName",
    "TenantPolicy",
    "TenantPolicySnapshot",
    "TenantRecord",
    "TenantRegistration",
    "TenantVirt",
    "TokenRate",
    "ToolkitBuildPlan",
    "ToolkitFailRequest",
    "ToolkitHost",
    "ToolkitHosts",
    "ToolkitPushRequest",
    "ToolkitReadyRequest",
    "ToolkitStage",
    "ToolsImage",
    "ToolsKernel",
    "ToolsRelease",
    "ToolsReleaseName",
    "ToolsReleaseStage",
    "ToolsReleaseState",
    "ToolsReleases",
    "UpdateEnvironmentRequest",
    "VcpusResize",
    "Virt",
    "WarmCreateRequest",
    "WarmCreated",
    "WarmFailure",
    "WarmKey",
    "WarmProfileId",
    "WarmResolution",
    "WarmResolutionState",
    "WarmResolveRequest",
    "WarmRestoreStart",
    "WarmSource",
    "WarmStockKillOutcome",
    "WarmStockKillRequest",
    "WarmStockKillResult",
    "WarmStockKilled",
    "WarmStockList",
    "WarmStockListRequest",
    "WarmStockListed",
    "WarmTemplateKind",
    "WarmTemplateView",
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
    ("ArchiveAbandonOutcome", &["committed", "abandoned"]),
    (
        "ArchiveCommitOutcome",
        &[
            "committed",
            "superseded",
            "deleted",
            "abandoned",
            "expired",
            "refused",
            "stale_copies",
        ],
    ),
    (
        "ArchiveFailure",
        &[
            "publication_failed",
            "resumed",
            "expired",
            "not_converging",
            "target_failed",
        ],
    ),
    ("ArchiveTarget", &["object_storage", "none"]),
    ("ArtifactKind", &["rootfs", "snapshot", "toolkit"]),
    (
        "ArtifactProgressState",
        &[
            "building",
            "sealed",
            "publishing",
            "ready",
            "publication_failed",
        ],
    ),
    ("ArtifactReadyOutcome", &["ready", "stale_copies"]),
    ("ArtifactSharing", &["none", "grants", "publish"]),
    (
        "ArtifactState",
        &[
            "staging", "sealed", "ready", "deleting", "purging", "purged",
        ],
    ),
    (
        "AuthorizedArtifactKind",
        &["sealed", "committed", "ready", "held"],
    ),
    ("CondemnationMode", &["dry_run", "observe", "enforce"]),
    ("CondemnationState", &["recorded", "decided", "purged"]),
    ("DeletedReason", &["killed", "expired"]),
    ("DiskAtime", &["noatime", "relatime"]),
    (
        "Disposition",
        &["applied", "not_applied", "gone", "indeterminate"],
    ),
    ("DistributionLevel", &["head", "hot", "disk", "full"]),
    ("EgressMode", &["native"]),
    ("EnvironmentUpdateMode", &["replace", "patch"]),
    (
        "EvacuationState",
        &["running", "completed", "incomplete", "cancelled"],
    ),
    ("ExpiryAction", &["kill", "pause"]),
    ("HandoffAdoptedMode", &["running", "paused"]),
    ("HandoffExpiryMode", &["running", "paused"]),
    ("HandoffOnTimeout", &["abort", "force_complete"]),
    (
        "HandoffOutcome",
        &[
            "running_on_target",
            "paused_on_target",
            "running_on_source",
            "paused_on_source",
            "archived",
            "ended",
        ],
    ),
    (
        "InternalErrorCode",
        &[
            "invalid_request",
            "unsupported_combination",
            "unauthenticated",
            "forbidden",
            "not_found",
            "lifecycle_conflict",
            "node_registration_required",
            "idempotency_conflict",
            "operation_superseded",
            "anchor_superseded",
            "auth_epoch_conflict",
            "explicit_resume_required",
            "gone",
            "quota_exceeded",
            "capacity_unavailable",
            "owner_unavailable",
            "create_outcome_ambiguous",
            "operation_outcome_ambiguous",
            "artifact_unavailable",
            "publication_failed",
            "restoring",
            "revision_gap",
            "node_tag_conflict",
            "node_tag_taken",
            "not_here",
            "attempt_cancelled",
            "attempt_expired",
            "snapshot_not_ready",
            "snapshot_not_restorable",
            "no_warm",
            "stock_held",
            "warm_ceiling",
            "warm_not_ready",
            "internal",
        ],
    ),
    ("MemResizeMode", &["grow", "grow_and_shrink"]),
    (
        "MemoryCompression",
        &[
            "none", "lz4", "zstd:1", "zstd:2", "zstd:3", "zstd:4", "zstd:5", "zstd:6", "zstd:7",
            "zstd:8", "zstd:9", "zstd:10", "zstd:11", "zstd:12", "zstd:13", "zstd:14", "zstd:15",
            "zstd:16", "zstd:17", "zstd:18", "zstd:19", "zstd:20", "zstd:21", "zstd:22",
        ],
    ),
    (
        "MigrationReason",
        &[
            "unmovable",
            "operation_in_flight",
            "not_running",
            "no_target",
            "stop_timeout",
            "store_unavailable",
            "target_failed",
            "source_failed",
            "aborted",
            "sandbox_ended",
            "deadline",
            "not_converging",
        ],
    ),
    ("MigrationStep", &["queued", "restoring", "done"]),
    (
        "NetworkBindingPhase",
        &["preparing", "transferring", "applied", "closing", "closed"],
    ),
    ("NetworkInspectionProfile", &["packet", "http_tls_sni"]),
    ("NetworkPolicyAllowMode", &["unrestricted", "none", "rules"]),
    ("NetworkPolicyAudit", &["none", "metadata", "full"]),
    ("NetworkPolicySyncMode", &["baseline", "changes"]),
    (
        "NetworkPolicyTransport",
        &["any", "tcp", "udp", "icmp", "icmpv6"],
    ),
    (
        "NetworkPolicyVersionState",
        &["active", "retired", "revoked"],
    ),
    ("NodeBackend", &["firecracker", "cloud-hv", "simulated"]),
    ("NodeCancelCreateOutcome", &["ended", "ready"]),
    (
        "NodeCheckpointParentState",
        &["running", "stopped", "indeterminate"],
    ),
    (
        "NodeCheckpointSnapshotState",
        &["not_created", "created", "indeterminate"],
    ),
    ("NodeCreateOutcome", &["ready", "rejected"]),
    (
        "NodeDiscardRunOutcome",
        &["discarded", "already_ended", "stale"],
    ),
    (
        "NodeLiveFsCapture",
        &["no_capture", "detach_on_pause", "remount_on_resume"],
    ),
    ("NodeLiveFsDelivery", &["nfs"]),
    (
        "NodeMaterializeOutcome",
        &["ready", "rejected", "indeterminate"],
    ),
    (
        "NodeMountAccess",
        &["read_only", "exclusive", "shared_write"],
    ),
    ("NodeMountCacheLookups", &["all", "positive"]),
    (
        "NodeMountCachePreset",
        &[
            "immutable_long_ttl",
            "exclusive_writeback",
            "shared_conservative",
        ],
    ),
    ("NodeMountDaxMode", &["disabled", "window"]),
    ("NodeMountEphemeralFs", &["ext4", "xfs"]),
    ("NodeMountSnapshotPolicy", &["excluded", "read_only"]),
    (
        "NodeMountSourceKind",
        &[
            "host_directory",
            "external_socket",
            "ephemeral",
            "in_band",
            "provider",
        ],
    ),
    (
        "NodeNetworkRequirement",
        &[
            "egress_connect_v4",
            "egress_connect_v6",
            "nat64",
            "dns",
            "native_ipv4",
            "native_ipv6",
            "native_udp",
        ],
    ),
    (
        "NodeNoticeKind",
        &["release_kept_copy", "cancel_fork_child"],
    ),
    (
        "NodeOperationPhase",
        &[
            "prepared",
            "checkpointing",
            "sealed",
            "restoring",
            "applied",
            "failed",
        ],
    ),
    (
        "NodePublicationFailureClass",
        &["retryable", "blocked", "terminal"],
    ),
    (
        "NodePublicationPhase",
        &[
            "local_checkpoint_sealed",
            "encoding",
            "encoded",
            "uploading",
            "published",
            "failed",
            "cancelled",
        ],
    ),
    (
        "NodeRestoreFenceOutcome",
        &["restoring", "running", "failed", "fenced"],
    ),
    (
        "NodeRestoreState",
        &["restoring", "running", "failed", "unknown"],
    ),
    (
        "NodeSandboxLifecycle",
        &[
            "creating",
            "creating_from_artifact",
            "warm",
            "running",
            "snapshotting",
            "pausing",
            "paused_local_ready",
            "resuming",
            "forking",
            "rolling_back",
            "killing",
            "archiving",
            "quarantined",
            "terminal_local",
        ],
    ),
    ("NodeTakeOutcome", &["taken", "no_warm", "rejected"]),
    ("NodeToolkitBuildState", &["building", "ready", "failed"]),
    (
        "NodeToolkitFormat",
        &["directory", "file", "tar", "tar.gz", "zip"],
    ),
    ("NodeToolkitMountMode", &["ro", "rw"]),
    (
        "NodeWarmKillOutcome",
        &["killed", "taken", "held_for_offer", "busy", "not_found"],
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
        "OperationChildState",
        &["pending", "ready", "rejected", "indeterminate"],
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
        "OperationPhase",
        &["validating", "checkpointing", "distributing", "finalizing"],
    ),
    (
        "OperationStatus",
        &["accepted", "running", "completed", "failed", "reconciling"],
    ),
    ("ParentContinuation", &["continued", "replaced"]),
    ("PauseKind", &["memory", "filesystem_only"]),
    ("PauseRetention", &["archived", "node_local"]),
    (
        "PublishedImageRole",
        &["disk", "upper", "lower", "metadata"],
    ),
    ("QuotaMode", &["off", "approx"]),
    ("RedisDegradeMode", &["local_rate_limit", "fail_closed"]),
    ("RemoteMemoryBackend", &["device"]),
    (
        "ReplicaCommitOutcome",
        &[
            "committed",
            "stale",
            "pending",
            "superseded",
            "deleted",
            "stale_copies",
        ],
    ),
    ("ReplicaReleaseOutcome", &["released", "superseded"]),
    (
        "RequestedCompletion",
        &[
            "archive_committed",
            "children_terminal",
            "children_terminal_and_artifact_ready",
            "artifact_ready",
            "template_registered",
            "migration_settled",
        ],
    ),
    ("RestoreActivation", &["run", "pause"]),
    ("RestoreExpiry", &["fresh", "inherited"]),
    ("ResumeMode", &["memory_restore", "cold_boot"]),
    ("RootfsRealization", &["served", "assembled"]),
    ("SandboxClass", &["latency_sensitive", "best_effort"]),
    (
        "SandboxEndReason",
        &[
            "disk_pressure",
            "oom_killed",
            "vmm_exited",
            "hook_aborted",
            "backing_lost",
            "host_lost",
        ],
    ),
    (
        "SandboxMountAccess",
        &["read_only", "exclusive", "shared_write"],
    ),
    ("SandboxProgress", &["running_source", "archive_committed"]),
    ("SandboxSentryLauncher", &["agent", "oci"]),
    ("ServedFrom", &["warm", "snapshot", "template"]),
    ("SnapshotReuse", &["once", "many"]),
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
    ("StartupSnapshotOf", &["source", "version"]),
    (
        "StoreToolkitState",
        &["building", "ready", "failed", "deleted"],
    ),
    ("TemplateExpiryHookAbort", &["kill", "filesystem_only"]),
    ("TemplateFilesystem", &["ext4", "erofs", "whole_disk"]),
    ("TemplateHookFailure", &["ignore", "abort"]),
    ("TemplateHookMode", &["sync", "async"]),
    ("TemplateRestart", &["never", "on_failure", "always"]),
    ("TemplateStartupProducer", &["source", "start"]),
    ("TenantVirt", &["any", "hardware", "pvm"]),
    ("ToolsReleaseState", &["staged", "active", "retired"]),
    ("Virt", &["hardware", "pvm"]),
    (
        "WarmResolutionState",
        &[
            "ready",
            "snapshot_not_ready",
            "snapshot_not_restorable",
            "template_unavailable",
        ],
    ),
    (
        "WarmStockKillOutcome",
        &[
            "killed",
            "taken",
            "held_for_offer",
            "busy",
            "not_found",
            "unavailable",
        ],
    ),
    ("WarmTemplateKind", &["latest", "ready_snapshot"]),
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
        &RE_12, &RE_13, &RE_14, &RE_15, &RE_16, &RE_17, &RE_18, &RE_19, &RE_20, &RE_21, &RE_22,
        &RE_23, &RE_24, &RE_25, &RE_26, &RE_27,
    ]
    .iter()
    .all(|r| r.is_some())
}

impl Validated for models::AbsentAnchorExpectation {
    const NAME: &'static str = "AbsentAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_absent_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::ActiveAnchor {
    const NAME: &'static str = "ActiveAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_active_anchor(value, &At::Root)
    }
}

impl Validated for models::ActiveAnchorExpectation {
    const NAME: &'static str = "ActiveAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_active_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::AnchorCommand {
    const NAME: &'static str = "AnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_command(value, &At::Root)
    }
}

impl Validated for models::AnchorExpectation {
    const NAME: &'static str = "AnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::AnchorPruneAnswer {
    const NAME: &'static str = "AnchorPruneAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_prune_answer(value, &At::Root)
    }
}

impl Validated for models::AnchorPruneRequest {
    const NAME: &'static str = "AnchorPruneRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_prune_request(value, &At::Root)
    }
}

impl Validated for models::AnchorReplica {
    const NAME: &'static str = "AnchorReplica";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_replica(value, &At::Root)
    }
}

impl Validated for models::AnchorStateQuery {
    const NAME: &'static str = "AnchorStateQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_state_query(value, &At::Root)
    }
}

impl Validated for models::AnchorStates {
    const NAME: &'static str = "AnchorStates";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_states(value, &At::Root)
    }
}

impl Validated for models::AnchorWrite {
    const NAME: &'static str = "AnchorWrite";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_write(value, &At::Root)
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

impl Validated for models::ArchiveAbandonAnswer {
    const NAME: &'static str = "ArchiveAbandonAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_abandon_answer(value, &At::Root)
    }
}

impl Validated for models::ArchiveAbandonOutcome {
    const NAME: &'static str = "ArchiveAbandonOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_abandon_outcome(value, &At::Root)
    }
}

impl Validated for models::ArchiveAbandonRequest {
    const NAME: &'static str = "ArchiveAbandonRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_abandon_request(value, &At::Root)
    }
}

impl Validated for models::ArchiveArtifact {
    const NAME: &'static str = "ArchiveArtifact";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_artifact(value, &At::Root)
    }
}

impl Validated for models::ArchiveCommitAnswer {
    const NAME: &'static str = "ArchiveCommitAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_commit_answer(value, &At::Root)
    }
}

impl Validated for models::ArchiveCommitOutcome {
    const NAME: &'static str = "ArchiveCommitOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_commit_outcome(value, &At::Root)
    }
}

impl Validated for models::ArchiveCommitRequest {
    const NAME: &'static str = "ArchiveCommitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_commit_request(value, &At::Root)
    }
}

impl Validated for models::ArchiveFailRequest {
    const NAME: &'static str = "ArchiveFailRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_fail_request(value, &At::Root)
    }
}

impl Validated for models::ArchiveFailure {
    const NAME: &'static str = "ArchiveFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_failure(value, &At::Root)
    }
}

impl Validated for models::ArchiveTarget {
    const NAME: &'static str = "ArchiveTarget";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_target(value, &At::Root)
    }
}

impl Validated for models::ArchivedAnchor {
    const NAME: &'static str = "ArchivedAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archived_anchor(value, &At::Root)
    }
}

impl Validated for models::ArchivedAnchorCounts {
    const NAME: &'static str = "ArchivedAnchorCounts";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archived_anchor_counts(value, &At::Root)
    }
}

impl Validated for models::ArchivedAnchorExpectation {
    const NAME: &'static str = "ArchivedAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archived_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::ArtifactBlob {
    const NAME: &'static str = "ArtifactBlob";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_blob(value, &At::Root)
    }
}

impl Validated for models::ArtifactKind {
    const NAME: &'static str = "ArtifactKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_kind(value, &At::Root)
    }
}

impl Validated for models::ArtifactManifest {
    const NAME: &'static str = "ArtifactManifest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_manifest(value, &At::Root)
    }
}

impl Validated for models::ArtifactProgress {
    const NAME: &'static str = "ArtifactProgress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_progress(value, &At::Root)
    }
}

impl Validated for models::ArtifactProgressState {
    const NAME: &'static str = "ArtifactProgressState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_progress_state(value, &At::Root)
    }
}

impl Validated for models::ArtifactProviderIdentity {
    const NAME: &'static str = "ArtifactProviderIdentity";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_provider_identity(value, &At::Root)
    }
}

impl Validated for models::ArtifactQueryRequest {
    const NAME: &'static str = "ArtifactQueryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_query_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactReadyAnswer {
    const NAME: &'static str = "ArtifactReadyAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_ready_answer(value, &At::Root)
    }
}

impl Validated for models::ArtifactReadyOutcome {
    const NAME: &'static str = "ArtifactReadyOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_ready_outcome(value, &At::Root)
    }
}

impl Validated for models::ArtifactReadyRequest {
    const NAME: &'static str = "ArtifactReadyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_ready_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactSealRequest {
    const NAME: &'static str = "ArtifactSealRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_seal_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactSharing {
    const NAME: &'static str = "ArtifactSharing";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_sharing(value, &At::Root)
    }
}

impl Validated for models::ArtifactStageRequest {
    const NAME: &'static str = "ArtifactStageRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_stage_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactState {
    const NAME: &'static str = "ArtifactState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_state(value, &At::Root)
    }
}

impl Validated for models::AuthorizedArtifactDescriptor {
    const NAME: &'static str = "AuthorizedArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_authorized_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::AuthorizedArtifactKind {
    const NAME: &'static str = "AuthorizedArtifactKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_authorized_artifact_kind(value, &At::Root)
    }
}

impl Validated for models::BootStart {
    const NAME: &'static str = "BootStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_boot_start(value, &At::Root)
    }
}

impl Validated for models::CommittedArtifactDescriptor {
    const NAME: &'static str = "CommittedArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_committed_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::Condemnation {
    const NAME: &'static str = "Condemnation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation(value, &At::Root)
    }
}

impl Validated for models::CondemnationDecisionRequest {
    const NAME: &'static str = "CondemnationDecisionRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_decision_request(value, &At::Root)
    }
}

impl Validated for models::CondemnationList {
    const NAME: &'static str = "CondemnationList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_list(value, &At::Root)
    }
}

impl Validated for models::CondemnationMode {
    const NAME: &'static str = "CondemnationMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_mode(value, &At::Root)
    }
}

impl Validated for models::CondemnationPurgeRequest {
    const NAME: &'static str = "CondemnationPurgeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_purge_request(value, &At::Root)
    }
}

impl Validated for models::CondemnationRecordRequest {
    const NAME: &'static str = "CondemnationRecordRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_record_request(value, &At::Root)
    }
}

impl Validated for models::CondemnationState {
    const NAME: &'static str = "CondemnationState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_state(value, &At::Root)
    }
}

impl Validated for models::CondemnedObject {
    const NAME: &'static str = "CondemnedObject";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemned_object(value, &At::Root)
    }
}

impl Validated for models::ConfirmAnchorCommand {
    const NAME: &'static str = "ConfirmAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_confirm_anchor_command(value, &At::Root)
    }
}

impl Validated for models::CoordinatorPlan {
    const NAME: &'static str = "CoordinatorPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_coordinator_plan(value, &At::Root)
    }
}

impl Validated for models::DataPlaneEndpoint {
    const NAME: &'static str = "DataPlaneEndpoint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_endpoint(value, &At::Root)
    }
}

impl Validated for models::DataPlaneNode {
    const NAME: &'static str = "DataPlaneNode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_node(value, &At::Root)
    }
}

impl Validated for models::DataPlaneNodeTable {
    const NAME: &'static str = "DataPlaneNodeTable";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_node_table(value, &At::Root)
    }
}

impl Validated for models::DataPlaneOwner {
    const NAME: &'static str = "DataPlaneOwner";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_owner(value, &At::Root)
    }
}

impl Validated for models::DeleteAnchorCommand {
    const NAME: &'static str = "DeleteAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_delete_anchor_command(value, &At::Root)
    }
}

impl Validated for models::DeletedAnchor {
    const NAME: &'static str = "DeletedAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_deleted_anchor(value, &At::Root)
    }
}

impl Validated for models::DeletedReason {
    const NAME: &'static str = "DeletedReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_deleted_reason(value, &At::Root)
    }
}

impl Validated for models::DiskAtime {
    const NAME: &'static str = "DiskAtime";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_atime(value, &At::Root)
    }
}

impl Validated for models::Disposition {
    const NAME: &'static str = "Disposition";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disposition(value, &At::Root)
    }
}

impl Validated for models::DistributionLevel {
    const NAME: &'static str = "DistributionLevel";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_distribution_level(value, &At::Root)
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

impl Validated for models::Evacuation {
    const NAME: &'static str = "Evacuation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation(value, &At::Root)
    }
}

impl Validated for models::EvacuationFailure {
    const NAME: &'static str = "EvacuationFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_failure(value, &At::Root)
    }
}

impl Validated for models::EvacuationPage {
    const NAME: &'static str = "EvacuationPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_page(value, &At::Root)
    }
}

impl Validated for models::EvacuationProgress {
    const NAME: &'static str = "EvacuationProgress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_progress(value, &At::Root)
    }
}

impl Validated for models::EvacuationRequest {
    const NAME: &'static str = "EvacuationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_request(value, &At::Root)
    }
}

impl Validated for models::EvacuationStart {
    const NAME: &'static str = "EvacuationStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_start(value, &At::Root)
    }
}

impl Validated for models::EvacuationState {
    const NAME: &'static str = "EvacuationState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_state(value, &At::Root)
    }
}

impl Validated for models::ExecReadiness {
    const NAME: &'static str = "ExecReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exec_readiness(value, &At::Root)
    }
}

impl Validated for models::ExpiredOperationPage {
    const NAME: &'static str = "ExpiredOperationPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_expired_operation_page(value, &At::Root)
    }
}

impl Validated for models::ExpiryAction {
    const NAME: &'static str = "ExpiryAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_expiry_action(value, &At::Root)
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

impl Validated for models::GuestNetworkShape {
    const NAME: &'static str = "GuestNetworkShape";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_network_shape(value, &At::Root)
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

impl Validated for models::HandoffAdoptedMode {
    const NAME: &'static str = "HandoffAdoptedMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_adopted_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffAssignRequest {
    const NAME: &'static str = "HandoffAssignRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_assign_request(value, &At::Root)
    }
}

impl Validated for models::HandoffAttempt {
    const NAME: &'static str = "HandoffAttempt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_attempt(value, &At::Root)
    }
}

impl Validated for models::HandoffCommitRequest {
    const NAME: &'static str = "HandoffCommitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_commit_request(value, &At::Root)
    }
}

impl Validated for models::HandoffConfirmRequest {
    const NAME: &'static str = "HandoffConfirmRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_confirm_request(value, &At::Root)
    }
}

impl Validated for models::HandoffExpiryMode {
    const NAME: &'static str = "HandoffExpiryMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_expiry_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffMode {
    const NAME: &'static str = "HandoffMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffOnTimeout {
    const NAME: &'static str = "HandoffOnTimeout";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_on_timeout(value, &At::Root)
    }
}

impl Validated for models::HandoffOutcome {
    const NAME: &'static str = "HandoffOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_outcome(value, &At::Root)
    }
}

impl Validated for models::HandoffPausedMode {
    const NAME: &'static str = "HandoffPausedMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_paused_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffPlan {
    const NAME: &'static str = "HandoffPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_plan(value, &At::Root)
    }
}

impl Validated for models::HandoffRecovery {
    const NAME: &'static str = "HandoffRecovery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_recovery(value, &At::Root)
    }
}

impl Validated for models::HandoffRecoveryPage {
    const NAME: &'static str = "HandoffRecoveryPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_recovery_page(value, &At::Root)
    }
}

impl Validated for models::HandoffRestorePlan {
    const NAME: &'static str = "HandoffRestorePlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_restore_plan(value, &At::Root)
    }
}

impl Validated for models::HandoffRoundRequest {
    const NAME: &'static str = "HandoffRoundRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_round_request(value, &At::Root)
    }
}

impl Validated for models::HandoffRounds {
    const NAME: &'static str = "HandoffRounds";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_rounds(value, &At::Root)
    }
}

impl Validated for models::HandoffRunningMode {
    const NAME: &'static str = "HandoffRunningMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_running_mode(value, &At::Root)
    }
}

impl Validated for models::HeldArtifactDescriptor {
    const NAME: &'static str = "HeldArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_held_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::HttpReadiness {
    const NAME: &'static str = "HttpReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_http_readiness(value, &At::Root)
    }
}

impl Validated for models::InternalArtifactListResponse {
    const NAME: &'static str = "InternalArtifactListResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_artifact_list_response(value, &At::Root)
    }
}

impl Validated for models::InternalArtifactRecord {
    const NAME: &'static str = "InternalArtifactRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_artifact_record(value, &At::Root)
    }
}

impl Validated for models::InternalError {
    const NAME: &'static str = "InternalError";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_error(value, &At::Root)
    }
}

impl Validated for models::InternalErrorCode {
    const NAME: &'static str = "InternalErrorCode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_error_code(value, &At::Root)
    }
}

impl Validated for models::InternalOperationChild {
    const NAME: &'static str = "InternalOperationChild";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_operation_child(value, &At::Root)
    }
}

impl Validated for models::InternalOperationView {
    const NAME: &'static str = "InternalOperationView";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_operation_view(value, &At::Root)
    }
}

impl Validated for models::LifecyclePolicy {
    const NAME: &'static str = "LifecyclePolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lifecycle_policy(value, &At::Root)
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

impl Validated for models::MemoryChainRef {
    const NAME: &'static str = "MemoryChainRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_memory_chain_ref(value, &At::Root)
    }
}

impl Validated for models::MemoryCompression {
    const NAME: &'static str = "MemoryCompression";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_memory_compression(value, &At::Root)
    }
}

impl Validated for models::MigrationError {
    const NAME: &'static str = "MigrationError";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_error(value, &At::Root)
    }
}

impl Validated for models::MigrationFailureRequest {
    const NAME: &'static str = "MigrationFailureRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_failure_request(value, &At::Root)
    }
}

impl Validated for models::MigrationReason {
    const NAME: &'static str = "MigrationReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_reason(value, &At::Root)
    }
}

impl Validated for models::MigrationRequest {
    const NAME: &'static str = "MigrationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_request(value, &At::Root)
    }
}

impl Validated for models::MigrationStep {
    const NAME: &'static str = "MigrationStep";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_step(value, &At::Root)
    }
}

impl Validated for models::MigrationStop {
    const NAME: &'static str = "MigrationStop";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_stop(value, &At::Root)
    }
}

impl Validated for models::MigrationView {
    const NAME: &'static str = "MigrationView";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_view(value, &At::Root)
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

impl Validated for models::NetworkCapability {
    const NAME: &'static str = "NetworkCapability";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_capability(value, &At::Root)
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

impl Validated for models::NetworkPolicyBinding {
    const NAME: &'static str = "NetworkPolicyBinding";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_binding(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyContentRequest {
    const NAME: &'static str = "NetworkPolicyContentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_content_request(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyCursor {
    const NAME: &'static str = "NetworkPolicyCursor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_cursor(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyDocument {
    const NAME: &'static str = "NetworkPolicyDocument";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_document(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyMetadata {
    const NAME: &'static str = "NetworkPolicyMetadata";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_metadata(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyPin {
    const NAME: &'static str = "NetworkPolicyPin";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_pin(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyPortRange {
    const NAME: &'static str = "NetworkPolicyPortRange";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_port_range(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyRecord {
    const NAME: &'static str = "NetworkPolicyRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_record(value, &At::Root)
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

impl Validated for models::NetworkPolicySyncMode {
    const NAME: &'static str = "NetworkPolicySyncMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_sync_mode(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicySyncRequest {
    const NAME: &'static str = "NetworkPolicySyncRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_sync_request(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicySyncResponse {
    const NAME: &'static str = "NetworkPolicySyncResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_sync_response(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyTransport {
    const NAME: &'static str = "NetworkPolicyTransport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_transport(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyVersionState {
    const NAME: &'static str = "NetworkPolicyVersionState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_version_state(value, &At::Root)
    }
}

impl Validated for models::NodeAnchorFence {
    const NAME: &'static str = "NodeAnchorFence";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_anchor_fence(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactHoldRequest {
    const NAME: &'static str = "NodeArtifactHoldRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_hold_request(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactHoldResult {
    const NAME: &'static str = "NodeArtifactHoldResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_hold_result(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactPrefetchRequest {
    const NAME: &'static str = "NodeArtifactPrefetchRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_prefetch_request(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactPrefetchResult {
    const NAME: &'static str = "NodeArtifactPrefetchResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_prefetch_result(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactReleaseRequest {
    const NAME: &'static str = "NodeArtifactReleaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_release_request(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactReleaseResult {
    const NAME: &'static str = "NodeArtifactReleaseResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_release_result(value, &At::Root)
    }
}

impl Validated for models::NodeBackend {
    const NAME: &'static str = "NodeBackend";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_backend(value, &At::Root)
    }
}

impl Validated for models::NodeBootConfigured {
    const NAME: &'static str = "NodeBootConfigured";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_boot_configured(value, &At::Root)
    }
}

impl Validated for models::NodeBootMarks {
    const NAME: &'static str = "NodeBootMarks";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_boot_marks(value, &At::Root)
    }
}

impl Validated for models::NodeBootRegistered {
    const NAME: &'static str = "NodeBootRegistered";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_boot_registered(value, &At::Root)
    }
}

impl Validated for models::NodeCancelCreateAnswer {
    const NAME: &'static str = "NodeCancelCreateAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cancel_create_answer(value, &At::Root)
    }
}

impl Validated for models::NodeCancelCreateOutcome {
    const NAME: &'static str = "NodeCancelCreateOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cancel_create_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeCancelCreateRequest {
    const NAME: &'static str = "NodeCancelCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cancel_create_request(value, &At::Root)
    }
}

impl Validated for models::NodeCheckpointFailure {
    const NAME: &'static str = "NodeCheckpointFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_checkpoint_failure(value, &At::Root)
    }
}

impl Validated for models::NodeCheckpointParentState {
    const NAME: &'static str = "NodeCheckpointParentState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_checkpoint_parent_state(value, &At::Root)
    }
}

impl Validated for models::NodeCheckpointSnapshotState {
    const NAME: &'static str = "NodeCheckpointSnapshotState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_checkpoint_snapshot_state(value, &At::Root)
    }
}

impl Validated for models::NodeClass {
    const NAME: &'static str = "NodeClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_class(value, &At::Root)
    }
}

impl Validated for models::NodeCondemnation {
    const NAME: &'static str = "NodeCondemnation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_condemnation(value, &At::Root)
    }
}

impl Validated for models::NodeCondemnationAck {
    const NAME: &'static str = "NodeCondemnationAck";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_condemnation_ack(value, &At::Root)
    }
}

impl Validated for models::NodeContactRecord {
    const NAME: &'static str = "NodeContactRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact_record(value, &At::Root)
    }
}

impl Validated for models::NodeCpuLabel {
    const NAME: &'static str = "NodeCpuLabel";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cpu_label(value, &At::Root)
    }
}

impl Validated for models::NodeCreateOutcome {
    const NAME: &'static str = "NodeCreateOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeCreateRequest {
    const NAME: &'static str = "NodeCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_request(value, &At::Root)
    }
}

impl Validated for models::NodeCreateResponse {
    const NAME: &'static str = "NodeCreateResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_response(value, &At::Root)
    }
}

impl Validated for models::NodeCreateTiming {
    const NAME: &'static str = "NodeCreateTiming";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_timing(value, &At::Root)
    }
}

impl Validated for models::NodeDiscardRunAnswer {
    const NAME: &'static str = "NodeDiscardRunAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_discard_run_answer(value, &At::Root)
    }
}

impl Validated for models::NodeDiscardRunOutcome {
    const NAME: &'static str = "NodeDiscardRunOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_discard_run_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeDiscardRunRequest {
    const NAME: &'static str = "NodeDiscardRunRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_discard_run_request(value, &At::Root)
    }
}

impl Validated for models::NodeEffectiveNetwork {
    const NAME: &'static str = "NodeEffectiveNetwork";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_effective_network(value, &At::Root)
    }
}

impl Validated for models::NodeExport {
    const NAME: &'static str = "NodeExport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_export(value, &At::Root)
    }
}

impl Validated for models::NodeExportRequest {
    const NAME: &'static str = "NodeExportRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_export_request(value, &At::Root)
    }
}

impl Validated for models::NodeForkSourceRequest {
    const NAME: &'static str = "NodeForkSourceRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_fork_source_request(value, &At::Root)
    }
}

impl Validated for models::NodeForkSourceSealed {
    const NAME: &'static str = "NodeForkSourceSealed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_fork_source_sealed(value, &At::Root)
    }
}

impl Validated for models::NodeInboundHoldRequest {
    const NAME: &'static str = "NodeInboundHoldRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_hold_request(value, &At::Root)
    }
}

impl Validated for models::NodeInboundHoldResult {
    const NAME: &'static str = "NodeInboundHoldResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_hold_result(value, &At::Root)
    }
}

impl Validated for models::NodeInboundReleaseRequest {
    const NAME: &'static str = "NodeInboundReleaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_release_request(value, &At::Root)
    }
}

impl Validated for models::NodeInboundReleaseResult {
    const NAME: &'static str = "NodeInboundReleaseResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_release_result(value, &At::Root)
    }
}

impl Validated for models::NodeInstanceKey {
    const NAME: &'static str = "NodeInstanceKey";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_instance_key(value, &At::Root)
    }
}

impl Validated for models::NodeKillRequest {
    const NAME: &'static str = "NodeKillRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_kill_request(value, &At::Root)
    }
}

impl Validated for models::NodeLiveFs {
    const NAME: &'static str = "NodeLiveFs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_live_fs(value, &At::Root)
    }
}

impl Validated for models::NodeLiveFsCapture {
    const NAME: &'static str = "NodeLiveFsCapture";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_live_fs_capture(value, &At::Root)
    }
}

impl Validated for models::NodeLiveFsDelivery {
    const NAME: &'static str = "NodeLiveFsDelivery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_live_fs_delivery(value, &At::Root)
    }
}

impl Validated for models::NodeMaterializeOutcome {
    const NAME: &'static str = "NodeMaterializeOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_materialize_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeMaterializeRequest {
    const NAME: &'static str = "NodeMaterializeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_materialize_request(value, &At::Root)
    }
}

impl Validated for models::NodeMaterializeResult {
    const NAME: &'static str = "NodeMaterializeResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_materialize_result(value, &At::Root)
    }
}

impl Validated for models::NodeMountAccess {
    const NAME: &'static str = "NodeMountAccess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_access(value, &At::Root)
    }
}

impl Validated for models::NodeMountCacheLookups {
    const NAME: &'static str = "NodeMountCacheLookups";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_cache_lookups(value, &At::Root)
    }
}

impl Validated for models::NodeMountCachePreset {
    const NAME: &'static str = "NodeMountCachePreset";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_cache_preset(value, &At::Root)
    }
}

impl Validated for models::NodeMountDax {
    const NAME: &'static str = "NodeMountDax";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_dax(value, &At::Root)
    }
}

impl Validated for models::NodeMountDaxMode {
    const NAME: &'static str = "NodeMountDaxMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_dax_mode(value, &At::Root)
    }
}

impl Validated for models::NodeMountDeclaration {
    const NAME: &'static str = "NodeMountDeclaration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_declaration(value, &At::Root)
    }
}

impl Validated for models::NodeMountDeviceProfile {
    const NAME: &'static str = "NodeMountDeviceProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_device_profile(value, &At::Root)
    }
}

impl Validated for models::NodeMountEphemeralFs {
    const NAME: &'static str = "NodeMountEphemeralFs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_ephemeral_fs(value, &At::Root)
    }
}

impl Validated for models::NodeMountSnapshotPolicy {
    const NAME: &'static str = "NodeMountSnapshotPolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_snapshot_policy(value, &At::Root)
    }
}

impl Validated for models::NodeMountSource {
    const NAME: &'static str = "NodeMountSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_source(value, &At::Root)
    }
}

impl Validated for models::NodeMountSourceKind {
    const NAME: &'static str = "NodeMountSourceKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_source_kind(value, &At::Root)
    }
}

impl Validated for models::NodeMutationRequest {
    const NAME: &'static str = "NodeMutationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mutation_request(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkAuthority {
    const NAME: &'static str = "NodeNetworkAuthority";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_authority(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkInput {
    const NAME: &'static str = "NodeNetworkInput";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_input(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkPolicyPrepareRequest {
    const NAME: &'static str = "NodeNetworkPolicyPrepareRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_policy_prepare_request(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkPolicySyncResponse {
    const NAME: &'static str = "NodeNetworkPolicySyncResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_policy_sync_response(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkRequirement {
    const NAME: &'static str = "NodeNetworkRequirement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_requirement(value, &At::Root)
    }
}

impl Validated for models::NodeNotice {
    const NAME: &'static str = "NodeNotice";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice(value, &At::Root)
    }
}

impl Validated for models::NodeNoticeBatch {
    const NAME: &'static str = "NodeNoticeBatch";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_batch(value, &At::Root)
    }
}

impl Validated for models::NodeNoticeKind {
    const NAME: &'static str = "NodeNoticeKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_kind(value, &At::Root)
    }
}

impl Validated for models::NodeNoticePage {
    const NAME: &'static str = "NodeNoticePage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_page(value, &At::Root)
    }
}

impl Validated for models::NodeNoticeRequest {
    const NAME: &'static str = "NodeNoticeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_request(value, &At::Root)
    }
}

impl Validated for models::NodeOperationAccepted {
    const NAME: &'static str = "NodeOperationAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_operation_accepted(value, &At::Root)
    }
}

impl Validated for models::NodeOperationDisposition {
    const NAME: &'static str = "NodeOperationDisposition";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_operation_disposition(value, &At::Root)
    }
}

impl Validated for models::NodeOperationPhase {
    const NAME: &'static str = "NodeOperationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_operation_phase(value, &At::Root)
    }
}

impl Validated for models::NodePauseRequest {
    const NAME: &'static str = "NodePauseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_pause_request(value, &At::Root)
    }
}

impl Validated for models::NodePauseSealed {
    const NAME: &'static str = "NodePauseSealed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_pause_sealed(value, &At::Root)
    }
}

impl Validated for models::NodePeerEndpoint {
    const NAME: &'static str = "NodePeerEndpoint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_peer_endpoint(value, &At::Root)
    }
}

impl Validated for models::NodeProbe {
    const NAME: &'static str = "NodeProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_probe(value, &At::Root)
    }
}

impl Validated for models::NodePublicationFailure {
    const NAME: &'static str = "NodePublicationFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_failure(value, &At::Root)
    }
}

impl Validated for models::NodePublicationFailureClass {
    const NAME: &'static str = "NodePublicationFailureClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_failure_class(value, &At::Root)
    }
}

impl Validated for models::NodePublicationPhase {
    const NAME: &'static str = "NodePublicationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_phase(value, &At::Root)
    }
}

impl Validated for models::NodePublicationRequest {
    const NAME: &'static str = "NodePublicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_request(value, &At::Root)
    }
}

impl Validated for models::NodePublicationStatus {
    const NAME: &'static str = "NodePublicationStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_status(value, &At::Root)
    }
}

impl Validated for models::NodePublishStartup {
    const NAME: &'static str = "NodePublishStartup";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publish_startup(value, &At::Root)
    }
}

impl Validated for models::NodeRecord {
    const NAME: &'static str = "NodeRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_record(value, &At::Root)
    }
}

impl Validated for models::NodeRegistrationAccepted {
    const NAME: &'static str = "NodeRegistrationAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_registration_accepted(value, &At::Root)
    }
}

impl Validated for models::NodeRegistrationRequest {
    const NAME: &'static str = "NodeRegistrationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_registration_request(value, &At::Root)
    }
}

impl Validated for models::NodeRegistrySnapshot {
    const NAME: &'static str = "NodeRegistrySnapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_registry_snapshot(value, &At::Root)
    }
}

impl Validated for models::NodeResizeRequest {
    const NAME: &'static str = "NodeResizeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resize_request(value, &At::Root)
    }
}

impl Validated for models::NodeResourceCatalog {
    const NAME: &'static str = "NodeResourceCatalog";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resource_catalog(value, &At::Root)
    }
}

impl Validated for models::NodeRestartApplicationRequest {
    const NAME: &'static str = "NodeRestartApplicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restart_application_request(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreAttempt {
    const NAME: &'static str = "NodeRestoreAttempt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_attempt(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreFence {
    const NAME: &'static str = "NodeRestoreFence";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_fence(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreFenceAnswer {
    const NAME: &'static str = "NodeRestoreFenceAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_fence_answer(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreFenceOutcome {
    const NAME: &'static str = "NodeRestoreFenceOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_fence_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreRequest {
    const NAME: &'static str = "NodeRestoreRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_request(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreSnapshotConfigured {
    const NAME: &'static str = "NodeRestoreSnapshotConfigured";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_snapshot_configured(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreSnapshotRegistered {
    const NAME: &'static str = "NodeRestoreSnapshotRegistered";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_snapshot_registered(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreStartupLocal {
    const NAME: &'static str = "NodeRestoreStartupLocal";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_startup_local(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreStartupRegistered {
    const NAME: &'static str = "NodeRestoreStartupRegistered";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_startup_registered(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreState {
    const NAME: &'static str = "NodeRestoreState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_state(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreStatus {
    const NAME: &'static str = "NodeRestoreStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_status(value, &At::Root)
    }
}

impl Validated for models::NodeResumeReady {
    const NAME: &'static str = "NodeResumeReady";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resume_ready(value, &At::Root)
    }
}

impl Validated for models::NodeResumeRequest {
    const NAME: &'static str = "NodeResumeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resume_request(value, &At::Root)
    }
}

impl Validated for models::NodeRollbackRequest {
    const NAME: &'static str = "NodeRollbackRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_rollback_request(value, &At::Root)
    }
}

impl Validated for models::NodeRootfsCheckpointAccepted {
    const NAME: &'static str = "NodeRootfsCheckpointAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_rootfs_checkpoint_accepted(value, &At::Root)
    }
}

impl Validated for models::NodeRootfsCheckpointRequest {
    const NAME: &'static str = "NodeRootfsCheckpointRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_rootfs_checkpoint_request(value, &At::Root)
    }
}

impl Validated for models::NodeRunFence {
    const NAME: &'static str = "NodeRunFence";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_run_fence(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxExports {
    const NAME: &'static str = "NodeSandboxExports";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_exports(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxLifecycle {
    const NAME: &'static str = "NodeSandboxLifecycle";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_lifecycle(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxPatchRequest {
    const NAME: &'static str = "NodeSandboxPatchRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_patch_request(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxQueryRequest {
    const NAME: &'static str = "NodeSandboxQueryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_query_request(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxQueryResponse {
    const NAME: &'static str = "NodeSandboxQueryResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_query_response(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxRecord {
    const NAME: &'static str = "NodeSandboxRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_record(value, &At::Root)
    }
}

impl Validated for models::NodeStart {
    const NAME: &'static str = "NodeStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_start(value, &At::Root)
    }
}

impl Validated for models::NodeTakeOutcome {
    const NAME: &'static str = "NodeTakeOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_take_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeTakeRequest {
    const NAME: &'static str = "NodeTakeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_take_request(value, &At::Root)
    }
}

impl Validated for models::NodeTakeResponse {
    const NAME: &'static str = "NodeTakeResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_take_response(value, &At::Root)
    }
}

impl Validated for models::NodeTemplatePrepareRequest {
    const NAME: &'static str = "NodeTemplatePrepareRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_template_prepare_request(value, &At::Root)
    }
}

impl Validated for models::NodeTemplatePublishRequest {
    const NAME: &'static str = "NodeTemplatePublishRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_template_publish_request(value, &At::Root)
    }
}

impl Validated for models::NodeTemplatePublished {
    const NAME: &'static str = "NodeTemplatePublished";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_template_published(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitBuild {
    const NAME: &'static str = "NodeToolkitBuild";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_build(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitBuildRequest {
    const NAME: &'static str = "NodeToolkitBuildRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_build_request(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitBuildState {
    const NAME: &'static str = "NodeToolkitBuildState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_build_state(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitFormat {
    const NAME: &'static str = "NodeToolkitFormat";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_format(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitMount {
    const NAME: &'static str = "NodeToolkitMount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_mount(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitMountMode {
    const NAME: &'static str = "NodeToolkitMountMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_mount_mode(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitOwner {
    const NAME: &'static str = "NodeToolkitOwner";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_owner(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitSource {
    const NAME: &'static str = "NodeToolkitSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_source(value, &At::Root)
    }
}

impl Validated for models::NodeUpdateEnvironmentRequest {
    const NAME: &'static str = "NodeUpdateEnvironmentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_update_environment_request(value, &At::Root)
    }
}

impl Validated for models::NodeUpdateNetworkPolicyRequest {
    const NAME: &'static str = "NodeUpdateNetworkPolicyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_update_network_policy_request(value, &At::Root)
    }
}

impl Validated for models::NodeWarmKillOutcome {
    const NAME: &'static str = "NodeWarmKillOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_kill_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeWarmKillRequest {
    const NAME: &'static str = "NodeWarmKillRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_kill_request(value, &At::Root)
    }
}

impl Validated for models::NodeWarmKillResponse {
    const NAME: &'static str = "NodeWarmKillResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_kill_response(value, &At::Root)
    }
}

impl Validated for models::NodeWarmListRequest {
    const NAME: &'static str = "NodeWarmListRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_list_request(value, &At::Root)
    }
}

impl Validated for models::NodeWarmListResponse {
    const NAME: &'static str = "NodeWarmListResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_list_response(value, &At::Root)
    }
}

impl Validated for models::NodeWarmListed {
    const NAME: &'static str = "NodeWarmListed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_listed(value, &At::Root)
    }
}

impl Validated for models::NodeWarmSpec {
    const NAME: &'static str = "NodeWarmSpec";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_spec(value, &At::Root)
    }
}

impl Validated for models::NodeWatchBatch {
    const NAME: &'static str = "NodeWatchBatch";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_watch_batch(value, &At::Root)
    }
}

impl Validated for models::NodeWatchEvent {
    const NAME: &'static str = "NodeWatchEvent";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_watch_event(value, &At::Root)
    }
}

impl Validated for models::NodeWorkload {
    const NAME: &'static str = "NodeWorkload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_workload(value, &At::Root)
    }
}

impl Validated for models::ObjectCompression {
    const NAME: &'static str = "ObjectCompression";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_compression(value, &At::Root)
    }
}

impl Validated for models::ObjectCopyRef {
    const NAME: &'static str = "ObjectCopyRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_copy_ref(value, &At::Root)
    }
}

impl Validated for models::ObjectReachAnswer {
    const NAME: &'static str = "ObjectReachAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_reach_answer(value, &At::Root)
    }
}

impl Validated for models::ObjectReachQuery {
    const NAME: &'static str = "ObjectReachQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_reach_query(value, &At::Root)
    }
}

impl Validated for models::OperationChildState {
    const NAME: &'static str = "OperationChildState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_child_state(value, &At::Root)
    }
}

impl Validated for models::OperationCreateRequest {
    const NAME: &'static str = "OperationCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_create_request(value, &At::Root)
    }
}

impl Validated for models::OperationEvent {
    const NAME: &'static str = "OperationEvent";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_event(value, &At::Root)
    }
}

impl Validated for models::OperationEventBatch {
    const NAME: &'static str = "OperationEventBatch";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_event_batch(value, &At::Root)
    }
}

impl Validated for models::OperationFailureRequest {
    const NAME: &'static str = "OperationFailureRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_failure_request(value, &At::Root)
    }
}

impl Validated for models::OperationKind {
    const NAME: &'static str = "OperationKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_kind(value, &At::Root)
    }
}

impl Validated for models::OperationLease {
    const NAME: &'static str = "OperationLease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_lease(value, &At::Root)
    }
}

impl Validated for models::OperationLeaseRequest {
    const NAME: &'static str = "OperationLeaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_lease_request(value, &At::Root)
    }
}

impl Validated for models::OperationPhase {
    const NAME: &'static str = "OperationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_phase(value, &At::Root)
    }
}

impl Validated for models::OperationStatus {
    const NAME: &'static str = "OperationStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_status(value, &At::Root)
    }
}

impl Validated for models::OperationUpdateRequest {
    const NAME: &'static str = "OperationUpdateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_update_request(value, &At::Root)
    }
}

impl Validated for models::OriginCopiesAnswer {
    const NAME: &'static str = "OriginCopiesAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copies_answer(value, &At::Root)
    }
}

impl Validated for models::OriginCopiesAnswerCopiesItem {
    const NAME: &'static str = "OriginCopiesAnswerCopiesItem";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copies_answer_copies_item(value, &At::Root)
    }
}

impl Validated for models::OriginCopiesRequest {
    const NAME: &'static str = "OriginCopiesRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copies_request(value, &At::Root)
    }
}

impl Validated for models::ParentContinuation {
    const NAME: &'static str = "ParentContinuation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_parent_continuation(value, &At::Root)
    }
}

impl Validated for models::PauseKind {
    const NAME: &'static str = "PauseKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_kind(value, &At::Root)
    }
}

impl Validated for models::PauseRetention {
    const NAME: &'static str = "PauseRetention";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_retention(value, &At::Root)
    }
}

impl Validated for models::PeerHeld {
    const NAME: &'static str = "PeerHeld";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_peer_held(value, &At::Root)
    }
}

impl Validated for models::PeerHolder {
    const NAME: &'static str = "PeerHolder";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_peer_holder(value, &At::Root)
    }
}

impl Validated for models::PendingAnchorExpectation {
    const NAME: &'static str = "PendingAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pending_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::PendingRestore {
    const NAME: &'static str = "PendingRestore";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pending_restore(value, &At::Root)
    }
}

impl Validated for models::PublishedImage {
    const NAME: &'static str = "PublishedImage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_published_image(value, &At::Root)
    }
}

impl Validated for models::PublishedImageRole {
    const NAME: &'static str = "PublishedImageRole";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_published_image_role(value, &At::Root)
    }
}

impl Validated for models::PublishedStartupPlan {
    const NAME: &'static str = "PublishedStartupPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_published_startup_plan(value, &At::Root)
    }
}

impl Validated for models::PushedToolkit {
    const NAME: &'static str = "PushedToolkit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pushed_toolkit(value, &At::Root)
    }
}

impl Validated for models::PushedToolkits {
    const NAME: &'static str = "PushedToolkits";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pushed_toolkits(value, &At::Root)
    }
}

impl Validated for models::QuotaMode {
    const NAME: &'static str = "QuotaMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_quota_mode(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryCoverage {
    const NAME: &'static str = "RangeDiscoveryCoverage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_coverage(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryInterest {
    const NAME: &'static str = "RangeDiscoveryInterest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_interest(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryRequest {
    const NAME: &'static str = "RangeDiscoveryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_request(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryResponse {
    const NAME: &'static str = "RangeDiscoveryResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_response(value, &At::Root)
    }
}

impl Validated for models::RangePeerMember {
    const NAME: &'static str = "RangePeerMember";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_peer_member(value, &At::Root)
    }
}

impl Validated for models::RangeProviderHint {
    const NAME: &'static str = "RangeProviderHint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_provider_hint(value, &At::Root)
    }
}

impl Validated for models::ReadinessProbe {
    const NAME: &'static str = "ReadinessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_readiness_probe(value, &At::Root)
    }
}

impl Validated for models::ReadyArtifactDescriptor {
    const NAME: &'static str = "ReadyArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ready_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::ReapLease {
    const NAME: &'static str = "ReapLease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reap_lease(value, &At::Root)
    }
}

impl Validated for models::ReapLeaseClaim {
    const NAME: &'static str = "ReapLeaseClaim";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reap_lease_claim(value, &At::Root)
    }
}

impl Validated for models::RecoveryBinding {
    const NAME: &'static str = "RecoveryBinding";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_recovery_binding(value, &At::Root)
    }
}

impl Validated for models::RedisDegradeMode {
    const NAME: &'static str = "RedisDegradeMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_redis_degrade_mode(value, &At::Root)
    }
}

impl Validated for models::RegisteredStartupRef {
    const NAME: &'static str = "RegisteredStartupRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_registered_startup_ref(value, &At::Root)
    }
}

impl Validated for models::RegisteredTemplateRef {
    const NAME: &'static str = "RegisteredTemplateRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_registered_template_ref(value, &At::Root)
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

impl Validated for models::ReplicaCommitAnswer {
    const NAME: &'static str = "ReplicaCommitAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_commit_answer(value, &At::Root)
    }
}

impl Validated for models::ReplicaCommitOutcome {
    const NAME: &'static str = "ReplicaCommitOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_commit_outcome(value, &At::Root)
    }
}

impl Validated for models::ReplicaCommitRequest {
    const NAME: &'static str = "ReplicaCommitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_commit_request(value, &At::Root)
    }
}

impl Validated for models::ReplicaReleaseAnswer {
    const NAME: &'static str = "ReplicaReleaseAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_release_answer(value, &At::Root)
    }
}

impl Validated for models::ReplicaReleaseOutcome {
    const NAME: &'static str = "ReplicaReleaseOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_release_outcome(value, &At::Root)
    }
}

impl Validated for models::ReplicaReleaseRequest {
    const NAME: &'static str = "ReplicaReleaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_release_request(value, &At::Root)
    }
}

impl Validated for models::RequestedCompletion {
    const NAME: &'static str = "RequestedCompletion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_requested_completion(value, &At::Root)
    }
}

impl Validated for models::ResourceRequest {
    const NAME: &'static str = "ResourceRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resource_request(value, &At::Root)
    }
}

impl Validated for models::RestartApplicationRequest {
    const NAME: &'static str = "RestartApplicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restart_application_request(value, &At::Root)
    }
}

impl Validated for models::RestoreActivation {
    const NAME: &'static str = "RestoreActivation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_activation(value, &At::Root)
    }
}

impl Validated for models::RestoreExpiry {
    const NAME: &'static str = "RestoreExpiry";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_expiry(value, &At::Root)
    }
}

impl Validated for models::RestoreFormat {
    const NAME: &'static str = "RestoreFormat";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_format(value, &At::Root)
    }
}

impl Validated for models::ResumeAnchorCommand {
    const NAME: &'static str = "ResumeAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resume_anchor_command(value, &At::Root)
    }
}

impl Validated for models::ResumeMode {
    const NAME: &'static str = "ResumeMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resume_mode(value, &At::Root)
    }
}

impl Validated for models::RevertAnchorCommand {
    const NAME: &'static str = "RevertAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_revert_anchor_command(value, &At::Root)
    }
}

impl Validated for models::RootfsChainBase {
    const NAME: &'static str = "RootfsChainBase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_chain_base(value, &At::Root)
    }
}

impl Validated for models::RootfsChainRef {
    const NAME: &'static str = "RootfsChainRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_chain_ref(value, &At::Root)
    }
}

impl Validated for models::RootfsRealization {
    const NAME: &'static str = "RootfsRealization";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_realization(value, &At::Root)
    }
}

impl Validated for models::SandboxAnchor {
    const NAME: &'static str = "SandboxAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_anchor(value, &At::Root)
    }
}

impl Validated for models::SandboxAnchorSnapshot {
    const NAME: &'static str = "SandboxAnchorSnapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_anchor_snapshot(value, &At::Root)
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

impl Validated for models::SandboxEndReason {
    const NAME: &'static str = "SandboxEndReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_end_reason(value, &At::Root)
    }
}

impl Validated for models::SandboxEnvdUsage {
    const NAME: &'static str = "SandboxEnvdUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_envd_usage(value, &At::Root)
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

impl Validated for models::SandboxProgress {
    const NAME: &'static str = "SandboxProgress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_progress(value, &At::Root)
    }
}

impl Validated for models::SandboxRestoreSpec {
    const NAME: &'static str = "SandboxRestoreSpec";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_restore_spec(value, &At::Root)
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

impl Validated for models::SandboxUsage {
    const NAME: &'static str = "SandboxUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_usage(value, &At::Root)
    }
}

impl Validated for models::SealedArtifactDescriptor {
    const NAME: &'static str = "SealedArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sealed_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::SealedToolkitSource {
    const NAME: &'static str = "SealedToolkitSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sealed_toolkit_source(value, &At::Root)
    }
}

impl Validated for models::ServedFrom {
    const NAME: &'static str = "ServedFrom";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_served_from(value, &At::Root)
    }
}

impl Validated for models::SnapshotReuse {
    const NAME: &'static str = "SnapshotReuse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_snapshot_reuse(value, &At::Root)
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

impl Validated for models::StartupSnapshotOf {
    const NAME: &'static str = "StartupSnapshotOf";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_startup_snapshot_of(value, &At::Root)
    }
}

impl Validated for models::StoreArchiveAbandon {
    const NAME: &'static str = "StoreArchiveAbandon";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_archive_abandon(value, &At::Root)
    }
}

impl Validated for models::StoreArchiveCommit {
    const NAME: &'static str = "StoreArchiveCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_archive_commit(value, &At::Root)
    }
}

impl Validated for models::StoreDistributedTemplates {
    const NAME: &'static str = "StoreDistributedTemplates";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_distributed_templates(value, &At::Root)
    }
}

impl Validated for models::StoreHandoffCommit {
    const NAME: &'static str = "StoreHandoffCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_handoff_commit(value, &At::Root)
    }
}

impl Validated for models::StoreReplicaCommit {
    const NAME: &'static str = "StoreReplicaCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_replica_commit(value, &At::Root)
    }
}

impl Validated for models::StoreReplicaRelease {
    const NAME: &'static str = "StoreReplicaRelease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_replica_release(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateDistribution {
    const NAME: &'static str = "StoreTemplateDistribution";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_distribution(value, &At::Root)
    }
}

impl Validated for models::StoreTemplatePage {
    const NAME: &'static str = "StoreTemplatePage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_page(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateRecord {
    const NAME: &'static str = "StoreTemplateRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_record(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateRegistration {
    const NAME: &'static str = "StoreTemplateRegistration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_registration(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateStartupRecord {
    const NAME: &'static str = "StoreTemplateStartupRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_startup_record(value, &At::Root)
    }
}

impl Validated for models::StoreToolkit {
    const NAME: &'static str = "StoreToolkit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit(value, &At::Root)
    }
}

impl Validated for models::StoreToolkitBody {
    const NAME: &'static str = "StoreToolkitBody";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit_body(value, &At::Root)
    }
}

impl Validated for models::StoreToolkitCatalog {
    const NAME: &'static str = "StoreToolkitCatalog";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit_catalog(value, &At::Root)
    }
}

impl Validated for models::StoreToolkitState {
    const NAME: &'static str = "StoreToolkitState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit_state(value, &At::Root)
    }
}

impl Validated for models::StoreWarmFailureRecord {
    const NAME: &'static str = "StoreWarmFailureRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_warm_failure_record(value, &At::Root)
    }
}

impl Validated for models::StoreWarmProfile {
    const NAME: &'static str = "StoreWarmProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_warm_profile(value, &At::Root)
    }
}

impl Validated for models::StoreWarmProfileSet {
    const NAME: &'static str = "StoreWarmProfileSet";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_warm_profile_set(value, &At::Root)
    }
}

impl Validated for models::TcpReadiness {
    const NAME: &'static str = "TcpReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tcp_readiness(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogChanges {
    const NAME: &'static str = "TemplateCatalogChanges";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_changes(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogEntry {
    const NAME: &'static str = "TemplateCatalogEntry";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_entry(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogPage {
    const NAME: &'static str = "TemplateCatalogPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_page(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogVersion {
    const NAME: &'static str = "TemplateCatalogVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_version(value, &At::Root)
    }
}

impl Validated for models::TemplateExpiryHookAbort {
    const NAME: &'static str = "TemplateExpiryHookAbort";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_expiry_hook_abort(value, &At::Root)
    }
}

impl Validated for models::TemplateFilesystem {
    const NAME: &'static str = "TemplateFilesystem";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_filesystem(value, &At::Root)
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

impl Validated for models::TemplatePublishPlan {
    const NAME: &'static str = "TemplatePublishPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_publish_plan(value, &At::Root)
    }
}

impl Validated for models::TemplateReadiness {
    const NAME: &'static str = "TemplateReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_readiness(value, &At::Root)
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

impl Validated for models::TemplateStartup {
    const NAME: &'static str = "TemplateStartup";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_startup(value, &At::Root)
    }
}

impl Validated for models::TemplateStartupProducer {
    const NAME: &'static str = "TemplateStartupProducer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_startup_producer(value, &At::Root)
    }
}

impl Validated for models::TemplateTargetAck {
    const NAME: &'static str = "TemplateTargetAck";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_target_ack(value, &At::Root)
    }
}

impl Validated for models::TemplateTargetPush {
    const NAME: &'static str = "TemplateTargetPush";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_target_push(value, &At::Root)
    }
}

impl Validated for models::TemplateTargetRefusal {
    const NAME: &'static str = "TemplateTargetRefusal";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_target_refusal(value, &At::Root)
    }
}

impl Validated for models::TemplateTools {
    const NAME: &'static str = "TemplateTools";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_tools(value, &At::Root)
    }
}

impl Validated for models::TenantArchivedCount {
    const NAME: &'static str = "TenantArchivedCount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_archived_count(value, &At::Root)
    }
}

impl Validated for models::TenantPolicy {
    const NAME: &'static str = "TenantPolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_policy(value, &At::Root)
    }
}

impl Validated for models::TenantPolicySnapshot {
    const NAME: &'static str = "TenantPolicySnapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_policy_snapshot(value, &At::Root)
    }
}

impl Validated for models::TenantRecord {
    const NAME: &'static str = "TenantRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_record(value, &At::Root)
    }
}

impl Validated for models::TenantRegistration {
    const NAME: &'static str = "TenantRegistration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_registration(value, &At::Root)
    }
}

impl Validated for models::TenantVirt {
    const NAME: &'static str = "TenantVirt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_virt(value, &At::Root)
    }
}

impl Validated for models::TokenRate {
    const NAME: &'static str = "TokenRate";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_token_rate(value, &At::Root)
    }
}

impl Validated for models::ToolkitBuildPlan {
    const NAME: &'static str = "ToolkitBuildPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_build_plan(value, &At::Root)
    }
}

impl Validated for models::ToolkitFailRequest {
    const NAME: &'static str = "ToolkitFailRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_fail_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitHosts {
    const NAME: &'static str = "ToolkitHosts";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_hosts(value, &At::Root)
    }
}

impl Validated for models::ToolkitPushRequest {
    const NAME: &'static str = "ToolkitPushRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_push_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitReadyRequest {
    const NAME: &'static str = "ToolkitReadyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_ready_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitStage {
    const NAME: &'static str = "ToolkitStage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_stage(value, &At::Root)
    }
}

impl Validated for models::ToolsImage {
    const NAME: &'static str = "ToolsImage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_image(value, &At::Root)
    }
}

impl Validated for models::ToolsKernel {
    const NAME: &'static str = "ToolsKernel";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_kernel(value, &At::Root)
    }
}

impl Validated for models::ToolsRelease {
    const NAME: &'static str = "ToolsRelease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_release(value, &At::Root)
    }
}

impl Validated for models::ToolsReleaseStage {
    const NAME: &'static str = "ToolsReleaseStage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_release_stage(value, &At::Root)
    }
}

impl Validated for models::ToolsReleaseState {
    const NAME: &'static str = "ToolsReleaseState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_release_state(value, &At::Root)
    }
}

impl Validated for models::ToolsReleases {
    const NAME: &'static str = "ToolsReleases";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_releases(value, &At::Root)
    }
}

impl Validated for models::UpdateEnvironmentRequest {
    const NAME: &'static str = "UpdateEnvironmentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_update_environment_request(value, &At::Root)
    }
}

impl Validated for models::VcpusResize {
    const NAME: &'static str = "VcpusResize";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_vcpus_resize(value, &At::Root)
    }
}

impl Validated for models::Virt {
    const NAME: &'static str = "Virt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_virt(value, &At::Root)
    }
}

impl Validated for models::WarmCreateRequest {
    const NAME: &'static str = "WarmCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_create_request(value, &At::Root)
    }
}

impl Validated for models::WarmCreated {
    const NAME: &'static str = "WarmCreated";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_created(value, &At::Root)
    }
}

impl Validated for models::WarmFailure {
    const NAME: &'static str = "WarmFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_failure(value, &At::Root)
    }
}

impl Validated for models::WarmResolution {
    const NAME: &'static str = "WarmResolution";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_resolution(value, &At::Root)
    }
}

impl Validated for models::WarmResolutionState {
    const NAME: &'static str = "WarmResolutionState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_resolution_state(value, &At::Root)
    }
}

impl Validated for models::WarmResolveRequest {
    const NAME: &'static str = "WarmResolveRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_resolve_request(value, &At::Root)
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

impl Validated for models::WarmStockKillOutcome {
    const NAME: &'static str = "WarmStockKillOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_kill_outcome(value, &At::Root)
    }
}

impl Validated for models::WarmStockKillRequest {
    const NAME: &'static str = "WarmStockKillRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_kill_request(value, &At::Root)
    }
}

impl Validated for models::WarmStockKillResult {
    const NAME: &'static str = "WarmStockKillResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_kill_result(value, &At::Root)
    }
}

impl Validated for models::WarmStockKilled {
    const NAME: &'static str = "WarmStockKilled";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_killed(value, &At::Root)
    }
}

impl Validated for models::WarmStockList {
    const NAME: &'static str = "WarmStockList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_list(value, &At::Root)
    }
}

impl Validated for models::WarmStockListRequest {
    const NAME: &'static str = "WarmStockListRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_list_request(value, &At::Root)
    }
}

impl Validated for models::WarmStockListed {
    const NAME: &'static str = "WarmStockListed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_listed(value, &At::Root)
    }
}

impl Validated for models::WarmTemplateKind {
    const NAME: &'static str = "WarmTemplateKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_template_kind(value, &At::Root)
    }
}

impl Validated for models::WarmTemplateView {
    const NAME: &'static str = "WarmTemplateView";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_template_view(value, &At::Root)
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
static RE_1: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").ok());
static RE_2: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{32}$").ok());
static RE_3: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^sha256:[0-9a-f]{64}$").ok());
static RE_4: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").ok());
static RE_5: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$").ok()
});
static RE_6: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/").ok());
static RE_7: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_-]{0,63}$").ok());
static RE_8: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").ok());
static RE_9: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,64}$").ok());
static RE_10: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").ok());
static RE_11: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$").ok());
static RE_12: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9.-]*$").ok());
static RE_13: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$").ok());
static RE_14: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,18}$").ok());
static RE_15: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{8}$").ok());
static RE_16: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$").ok()
});
static RE_17: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$").ok()
});
static RE_18: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,19}$").ok());
static RE_19: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
static RE_20: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}$").ok());
static RE_21: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").ok());
static RE_22: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_23: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,19})$").ok());
static RE_24: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$").ok());
static RE_25: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9A-Za-z._+-]+$").ok());
static RE_26: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_27: LazyLock<Option<Regex>> =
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

fn check_absent_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1, x2) in v.as_object().into_iter().flatten() {
        let at3 = &At::Key(at, k1);
        match k1.as_str() {
            "kind" => {
                refuse(!(x2.is_string()), at3, "not string")?;
                refuse(
                    !(matches!(x2.as_str(), Some("absent"))),
                    at3,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at3.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_active_anchor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "pending"), at, "missing field pending")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k4, x5) in v.as_object().into_iter().flatten() {
        let at6 = &At::Key(at, k4);
        match k4.as_str() {
            "state" => {
                refuse(!(x5.is_string()), at6, "not string")?;
                refuse(
                    !(matches!(x5.as_str(), Some("active"))),
                    at6,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x5, at6)?;
            }
            "tenant_id" => {
                check_tenant_id(x5, at6)?;
            }
            "tenancy" => {
                check_tenancy(x5, at6)?;
            }
            "owner" => {
                check_node_instance_key(x5, at6)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x5, at6)?;
            }
            "pending" => {
                let matched =
                    usize::from(check_pending_restore(x5, at6).is_ok()) + usize::from(x5.is_null());
                refuse(
                    matched != 1,
                    at6,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "replica" => {
                check_anchor_replica(x5, at6)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
            }
            _ => {
                return at6.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_active_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    for (k7, x8) in v.as_object().into_iter().flatten() {
        let at9 = &At::Key(at, k7);
        match k7.as_str() {
            "kind" => {
                refuse(!(x8.is_string()), at9, "not string")?;
                refuse(
                    !(matches!(x8.as_str(), Some("active"))),
                    at9,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x8, at9)?;
            }
            "tenancy" => {
                check_tenancy(x8, at9)?;
            }
            _ => {
                return at9.fail("unknown field");
            }
        }
    }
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

fn check_anchor_command(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_resume_anchor_command(v, at).is_ok())
        + usize::from(check_revert_anchor_command(v, at).is_ok())
        + usize::from(check_confirm_anchor_command(v, at).is_ok())
        + usize::from(check_delete_anchor_command(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_absent_anchor_expectation(v, at).is_ok())
        + usize::from(check_archived_anchor_expectation(v, at).is_ok())
        + usize::from(check_active_anchor_expectation(v, at).is_ok())
        + usize::from(check_pending_anchor_expectation(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_anchor_prune_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pruned"), at, "missing field pruned")?;
    for (k10, x11) in v.as_object().into_iter().flatten() {
        let at12 = &At::Key(at, k10);
        match k10.as_str() {
            "pruned" => {
                refuse(!(is_integer(x11)), at12, "not integer")?;
                refuse(below(x11, 0), at12, "below 0")?;
            }
            _ => {
                return at12.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_prune_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "retention_secs"),
        at,
        "missing field retention_secs",
    )?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    for (k13, x14) in v.as_object().into_iter().flatten() {
        let at15 = &At::Key(at, k13);
        match k13.as_str() {
            "retention_secs" => {
                refuse(!(is_integer(x14)), at15, "not integer")?;
                refuse(below(x14, 86400), at15, "below 86400")?;
            }
            "limit" => {
                refuse(!(is_integer(x14)), at15, "not integer")?;
                refuse(below(x14, 1), at15, "below 1")?;
                refuse(above(x14, 1024), at15, "above 1024")?;
            }
            _ => {
                return at15.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_replica(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "round"), at, "missing field round")?;
    refuse(missing(v, "committed_at"), at, "missing field committed_at")?;
    for (k16, x17) in v.as_object().into_iter().flatten() {
        let at18 = &At::Key(at, k16);
        match k16.as_str() {
            "artifact_id" => {
                check_artifact_id(x17, at18)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x17, at18)?;
            }
            "resume_mode" => {
                check_resume_mode(x17, at18)?;
            }
            "round" => {
                refuse(!(is_integer(x17)), at18, "not integer")?;
                refuse(below(x17, 1), at18, "below 1")?;
            }
            "committed_at" => {
                refuse(!(is_integer(x17)), at18, "not integer")?;
            }
            _ => {
                return at18.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_state_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_ids"), at, "missing field sandbox_ids")?;
    for (k19, x20) in v.as_object().into_iter().flatten() {
        let at21 = &At::Key(at, k19);
        match k19.as_str() {
            "sandbox_ids" => {
                refuse(!(x20.is_array()), at21, "not array")?;
                refuse(items_above(x20, 1024), at21, "more than 1024 items")?;
                for (i, x22) in x20.as_array().into_iter().flatten().enumerate() {
                    let at23 = &At::Index(at21, i);
                    check_sandbox_id(x22, at23)?;
                }
            }
            _ => {
                return at21.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    refuse(missing(v, "ended"), at, "missing field ended")?;
    for (k24, x25) in v.as_object().into_iter().flatten() {
        let at26 = &At::Key(at, k24);
        match k24.as_str() {
            "archived" => {
                refuse(!(x25.is_array()), at26, "not array")?;
                for (i, x27) in x25.as_array().into_iter().flatten().enumerate() {
                    let at28 = &At::Index(at26, i);
                    check_sandbox_id(x27, at28)?;
                }
            }
            "ended" => {
                refuse(!(x25.is_array()), at26, "not array")?;
                for (i, x29) in x25.as_array().into_iter().flatten().enumerate() {
                    let at30 = &At::Index(at26, i);
                    check_sandbox_id(x29, at30)?;
                }
            }
            _ => {
                return at26.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_write(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "anchor"), at, "missing field anchor")?;
    refuse(missing(v, "replaced"), at, "missing field replaced")?;
    for (k31, x32) in v.as_object().into_iter().flatten() {
        let at33 = &At::Key(at, k31);
        match k31.as_str() {
            "anchor" => {
                check_sandbox_anchor(x32, at33)?;
            }
            "replaced" => {
                let matched = usize::from(check_sandbox_anchor(x32, at33).is_ok())
                    + usize::from(x32.is_null());
                refuse(
                    matched != 1,
                    at33,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at33.fail("unknown field");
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
    for (k34, x35) in v.as_object().into_iter().flatten() {
        let at36 = &At::Key(at, k34);
        match k34.as_str() {
            "generation" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 0), at36, "below 0")?;
            }
            "phase" => {
                check_application_phase(x35, at36)?;
            }
            "environment_epoch" => {
                refuse(!(x35.is_string()), at36, "not string")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 0), at36, "below 0")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 0), at36, "below 0")?;
            }
            "failure" => {
                refuse(!(x35.is_string()), at36, "not string")?;
            }
            "operation_id" => {
                refuse(!(x35.is_string()), at36, "not string")?;
            }
            _ => {
                return at36.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k37, x38) in v.as_object().into_iter().flatten() {
        let at39 = &At::Key(at, k37);
        match k37.as_str() {
            "argv" => {
                refuse(!(x38.is_array()), at39, "not array")?;
                refuse(items_below(x38, 1), at39, "fewer than 1 items")?;
                refuse(items_above(x38, 256), at39, "more than 256 items")?;
                for (i, x40) in x38.as_array().into_iter().flatten().enumerate() {
                    let at41 = &At::Index(at39, i);
                    refuse(!(x40.is_string()), at41, "not string")?;
                    refuse(chars_below(x40, 1), at41, "shorter than 1 characters")?;
                    refuse(chars_above(x40, 4096), at41, "longer than 4096 characters")?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 100), at39, "below 100")?;
                refuse(above(x38, 60000), at39, "above 60000")?;
            }
            _ => {
                return at39.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_abandon_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k42, x43) in v.as_object().into_iter().flatten() {
        let at44 = &At::Key(at, k42);
        match k42.as_str() {
            "outcome" => {
                check_archive_abandon_outcome(x43, at44)?;
            }
            _ => {
                return at44.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_abandon_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("committed" | "abandoned"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archive_abandon_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(
        missing(v, "archive_attempt_id"),
        at,
        "missing field archive_attempt_id",
    )?;
    refuse(
        missing(v, "commit_not_after"),
        at,
        "missing field commit_not_after",
    )?;
    for (k45, x46) in v.as_object().into_iter().flatten() {
        let at47 = &At::Key(at, k45);
        match k45.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x46, at47)?;
            }
            "artifact_id" => {
                check_artifact_id(x46, at47)?;
            }
            "tenancy" => {
                check_tenancy(x46, at47)?;
            }
            "archive_attempt_id" => {
                check_operation_id(x46, at47)?;
            }
            "commit_not_after" => {
                refuse(!(is_integer(x46)), at47, "not integer")?;
            }
            _ => {
                return at47.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_artifact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "pause_operation_id"),
        at,
        "missing field pause_operation_id",
    )?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(missing(v, "memory_base"), at, "missing field memory_base")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(
        missing(v, "durable_locations"),
        at,
        "missing field durable_locations",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "object_count"), at, "missing field object_count")?;
    for (k48, x49) in v.as_object().into_iter().flatten() {
        let at50 = &At::Key(at, k48);
        match k48.as_str() {
            "artifact_id" => {
                check_artifact_id(x49, at50)?;
            }
            "pause_operation_id" => {
                check_operation_id(x49, at50)?;
            }
            "manifest" => {
                check_artifact_manifest(x49, at50)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x49, at50)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x49.is_string()), at50, "not string")?;
                refuse(chars_below(x49, 1), at50, "shorter than 1 characters")?;
            }
            "cpu_template" => {
                refuse(!(x49.is_string()), at50, "not string")?;
                refuse(chars_below(x49, 1), at50, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x49, at50)?;
            }
            "agent_wire" => {
                check_agent_wire(x49, at50)?;
            }
            "memory_base" => {
                let matched =
                    usize::from(check_artifact_id(x49, at50).is_ok()) + usize::from(x49.is_null());
                refuse(
                    matched != 1,
                    at50,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x49, at50)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            "durable_locations" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                refuse(items_below(x49, 0), at50, "fewer than 0 items")?;
                refuse(items_above(x49, 1024), at50, "more than 1024 items")?;
                refuse(!unique(x49), at50, "items repeat")?;
                for (i, x51) in x49.as_array().into_iter().flatten().enumerate() {
                    let at52 = &At::Index(at50, i);
                    refuse(!(x51.is_string()), at52, "not string")?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x49, at50).is_ok())
                    + usize::from(x49.is_null());
                refuse(
                    matched != 1,
                    at50,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x49, at50).is_ok())
                    + usize::from(x49.is_null());
                refuse(
                    matched != 1,
                    at50,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                refuse(items_above(x49, 4096), at50, "more than 4096 items")?;
                for (i, x53) in x49.as_array().into_iter().flatten().enumerate() {
                    let at54 = &At::Index(at50, i);
                    check_object_copy_ref(x53, at54)?;
                }
            }
            "object_digests" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                refuse(items_above(x49, 4096), at50, "more than 4096 items")?;
                refuse(!unique(x49), at50, "items repeat")?;
                for (i, x55) in x49.as_array().into_iter().flatten().enumerate() {
                    let at56 = &At::Index(at50, i);
                    check_origin_object_name(x55, at56)?;
                }
            }
            "object_count" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 0), at50, "below 0")?;
            }
            _ => {
                return at50.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k57, x58) in v.as_object().into_iter().flatten() {
        let at59 = &At::Key(at, k57);
        match k57.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x58, at59)?;
            }
            "stale" => {
                refuse(!(x58.is_array()), at59, "not array")?;
                refuse(items_above(x58, 4096), at59, "more than 4096 items")?;
                for (i, x60) in x58.as_array().into_iter().flatten().enumerate() {
                    let at61 = &At::Index(at59, i);
                    check_origin_object_name(x60, at61)?;
                }
            }
            _ => {
                return at59.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_commit_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "committed"
                    | "superseded"
                    | "deleted"
                    | "abandoned"
                    | "expired"
                    | "refused"
                    | "stale_copies"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archive_commit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(
        missing(v, "archive_attempt_id"),
        at,
        "missing field archive_attempt_id",
    )?;
    refuse(
        missing(v, "commit_not_after"),
        at,
        "missing field commit_not_after",
    )?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k62, x63) in v.as_object().into_iter().flatten() {
        let at64 = &At::Key(at, k62);
        match k62.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x63, at64)?;
            }
            "operation_id" => {
                let matched =
                    usize::from(check_operation_id(x63, at64).is_ok()) + usize::from(x63.is_null());
                refuse(
                    matched != 1,
                    at64,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenancy" => {
                check_tenancy(x63, at64)?;
            }
            "archive_attempt_id" => {
                check_operation_id(x63, at64)?;
            }
            "commit_not_after" => {
                refuse(!(is_integer(x63)), at64, "not integer")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x63, at64)?;
            }
            "artifact" => {
                check_archive_artifact(x63, at64)?;
            }
            "resume_mode" => {
                check_resume_mode(x63, at64)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x63, at64)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x63)), at64, "not integer")?;
            }
            _ => {
                return at64.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "failure"), at, "missing field failure")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k65, x66) in v.as_object().into_iter().flatten() {
        let at67 = &At::Key(at, k65);
        match k65.as_str() {
            "operation_id" => {
                check_operation_id(x66, at67)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x66, at67)?;
            }
            "failure" => {
                check_archive_failure(x66, at67)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x66, at67).is_ok())
                    + usize::from(x66.is_null());
                refuse(
                    matched != 1,
                    at67,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x66.is_string()), at67, "not string")?;
                refuse(chars_above(x66, 4096), at67, "longer than 4096 characters")?;
            }
            _ => {
                return at67.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("publication_failed" | "resumed" | "expired" | "not_converging" | "target_failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archive_target(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("object_storage" | "none"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archived_anchor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "reverted_owner"),
        at,
        "missing field reverted_owner",
    )?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k68, x69) in v.as_object().into_iter().flatten() {
        let at70 = &At::Key(at, k68);
        match k68.as_str() {
            "state" => {
                refuse(!(x69.is_string()), at70, "not string")?;
                refuse(
                    !(matches!(x69.as_str(), Some("archived"))),
                    at70,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x69, at70)?;
            }
            "tenant_id" => {
                check_tenant_id(x69, at70)?;
            }
            "tenancy" => {
                check_tenancy(x69, at70)?;
            }
            "artifact_id" => {
                check_artifact_id(x69, at70)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x69, at70)?;
            }
            "source" => {
                check_node_instance_key(x69, at70)?;
            }
            "reverted_owner" => {
                let matched = usize::from(check_node_instance_key(x69, at70).is_ok())
                    + usize::from(x69.is_null());
                refuse(
                    matched != 1,
                    at70,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x69, at70)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x69, at70)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x69)), at70, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x69)), at70, "not integer")?;
            }
            _ => {
                return at70.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archived_anchor_counts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenants"), at, "missing field tenants")?;
    for (k71, x72) in v.as_object().into_iter().flatten() {
        let at73 = &At::Key(at, k71);
        match k71.as_str() {
            "tenants" => {
                refuse(!(x72.is_array()), at73, "not array")?;
                for (i, x74) in x72.as_array().into_iter().flatten().enumerate() {
                    let at75 = &At::Index(at73, i);
                    check_tenant_archived_count(x74, at75)?;
                }
            }
            _ => {
                return at73.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archived_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    for (k76, x77) in v.as_object().into_iter().flatten() {
        let at78 = &At::Key(at, k76);
        match k76.as_str() {
            "kind" => {
                refuse(!(x77.is_string()), at78, "not string")?;
                refuse(
                    !(matches!(x77.as_str(), Some("archived"))),
                    at78,
                    "not a value of the enumeration",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x77, at78)?;
            }
            "tenancy" => {
                check_tenancy(x77, at78)?;
            }
            _ => {
                return at78.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_blob(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size"), at, "missing field size")?;
    refuse(missing(v, "media_type"), at, "missing field media_type")?;
    for (k79, x80) in v.as_object().into_iter().flatten() {
        let at81 = &At::Key(at, k79);
        match k79.as_str() {
            "name" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(chars_below(x80, 1), at81, "shorter than 1 characters")?;
                refuse(chars_above(x80, 240), at81, "longer than 240 characters")?;
            }
            "digest" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(!fits(&RE_1, x80), at81, "does not match ^[0-9a-f]{64}$")?;
            }
            "size" => {
                refuse(!(is_integer(x80)), at81, "not integer")?;
                refuse(below(x80, 0), at81, "below 0")?;
            }
            "media_type" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(chars_below(x80, 1), at81, "shorter than 1 characters")?;
                refuse(chars_above(x80, 256), at81, "longer than 256 characters")?;
            }
            _ => {
                return at81.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_2, v),
        at,
        "does not match ^art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{32}$",
    )?;
    Ok(())
}

fn check_artifact_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("rootfs" | "snapshot" | "toolkit"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_manifest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "parent"), at, "missing field parent")?;
    refuse(missing(v, "blobs"), at, "missing field blobs")?;
    for (k82, x83) in v.as_object().into_iter().flatten() {
        let at84 = &At::Key(at, k82);
        match k82.as_str() {
            "version" => {
                refuse(!(is_integer(x83)), at84, "not integer")?;
                refuse(below(x83, 1), at84, "below 1")?;
                refuse(above(x83, 65535), at84, "above 65535")?;
            }
            "artifact_id" => {
                check_artifact_id(x83, at84)?;
            }
            "kind" => {
                check_artifact_kind(x83, at84)?;
            }
            "tenant_id" => {
                check_tenant_id(x83, at84)?;
            }
            "parent" => {
                refuse(
                    !(x83.is_string() || x83.is_null()),
                    at84,
                    "not string or null",
                )?;
                refuse(!fits(&RE_1, x83), at84, "does not match ^[0-9a-f]{64}$")?;
            }
            "blobs" => {
                refuse(!(x83.is_array()), at84, "not array")?;
                refuse(items_below(x83, 1), at84, "fewer than 1 items")?;
                refuse(items_above(x83, 16384), at84, "more than 16384 items")?;
                for (i, x85) in x83.as_array().into_iter().flatten().enumerate() {
                    let at86 = &At::Index(at84, i);
                    check_artifact_blob(x85, at86)?;
                }
            }
            _ => {
                return at84.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_progress(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k87, x88) in v.as_object().into_iter().flatten() {
        let at89 = &At::Key(at, k87);
        match k87.as_str() {
            "state" => {
                check_artifact_progress_state(x88, at89)?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x88, at89).is_ok())
                    + usize::from(x88.is_null());
                refuse(
                    matched != 1,
                    at89,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x88) || x88.is_null()),
                    at89,
                    "not integer or null",
                )?;
                refuse(below(x88, 1), at89, "below 1")?;
            }
            "error" => {
                refuse(
                    !(x88.is_string() || x88.is_null()),
                    at89,
                    "not string or null",
                )?;
            }
            _ => {
                return at89.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_progress_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("building" | "sealed" | "publishing" | "ready" | "publication_failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_provider_identity(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "node_instance_key"),
        at,
        "missing field node_instance_key",
    )?;
    refuse(missing(v, "endpoint_id"), at, "missing field endpoint_id")?;
    for (k90, x91) in v.as_object().into_iter().flatten() {
        let at92 = &At::Key(at, k90);
        match k90.as_str() {
            "node_instance_key" => {
                refuse(!(x91.is_string()), at92, "not string")?;
                refuse(chars_below(x91, 1), at92, "shorter than 1 characters")?;
                refuse(chars_above(x91, 256), at92, "longer than 256 characters")?;
            }
            "endpoint_id" => {
                refuse(!(x91.is_string()), at92, "not string")?;
                refuse(chars_below(x91, 1), at92, "shorter than 1 characters")?;
                refuse(chars_above(x91, 256), at92, "longer than 256 characters")?;
            }
            _ => {
                return at92.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_query_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k93, x94) in v.as_object().into_iter().flatten() {
        let at95 = &At::Key(at, k93);
        match k93.as_str() {
            "tenant_id" => {
                check_tenant_id(x94, at95)?;
            }
            "kind" => {
                let matched = usize::from(check_artifact_kind(x94, at95).is_ok())
                    + usize::from(x94.is_null());
                refuse(
                    matched != 1,
                    at95,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at95.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_ready_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    for (k96, x97) in v.as_object().into_iter().flatten() {
        let at98 = &At::Key(at, k96);
        match k96.as_str() {
            "outcome" => {
                check_artifact_ready_outcome(x97, at98)?;
            }
            "record" => {
                let matched = usize::from(check_internal_artifact_record(x97, at98).is_ok())
                    + usize::from(x97.is_null());
                refuse(
                    matched != 1,
                    at98,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stale" => {
                refuse(!(x97.is_array()), at98, "not array")?;
                refuse(items_above(x97, 4096), at98, "more than 4096 items")?;
                for (i, x99) in x97.as_array().into_iter().flatten().enumerate() {
                    let at100 = &At::Index(at98, i);
                    check_origin_object_name(x99, at100)?;
                }
            }
            _ => {
                return at98.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_ready_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ready" | "stale_copies"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_ready_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "durable_locations"),
        at,
        "missing field durable_locations",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "object_count"), at, "missing field object_count")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    for (k101, x102) in v.as_object().into_iter().flatten() {
        let at103 = &At::Key(at, k101);
        match k101.as_str() {
            "operation_id" => {
                check_operation_id(x102, at103)?;
            }
            "manifest" => {
                check_artifact_manifest(x102, at103)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x102, at103)?;
            }
            "durable_locations" => {
                refuse(!(x102.is_array()), at103, "not array")?;
                refuse(items_below(x102, 1), at103, "fewer than 1 items")?;
                refuse(!unique(x102), at103, "items repeat")?;
                for (i, x104) in x102.as_array().into_iter().flatten().enumerate() {
                    let at105 = &At::Index(at103, i);
                    refuse(!(x104.is_string()), at105, "not string")?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x102, at103).is_ok())
                    + usize::from(x102.is_null());
                refuse(
                    matched != 1,
                    at103,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x102, at103).is_ok())
                    + usize::from(x102.is_null());
                refuse(
                    matched != 1,
                    at103,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x102.is_array()), at103, "not array")?;
                refuse(items_above(x102, 4096), at103, "more than 4096 items")?;
                for (i, x106) in x102.as_array().into_iter().flatten().enumerate() {
                    let at107 = &At::Index(at103, i);
                    check_object_copy_ref(x106, at107)?;
                }
            }
            "object_digests" => {
                refuse(!(x102.is_array()), at103, "not array")?;
                refuse(items_above(x102, 4096), at103, "more than 4096 items")?;
                refuse(!unique(x102), at103, "items repeat")?;
                for (i, x108) in x102.as_array().into_iter().flatten().enumerate() {
                    let at109 = &At::Index(at103, i);
                    check_origin_object_name(x108, at109)?;
                }
            }
            "object_count" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x102) || x102.is_null()),
                    at103,
                    "not integer or null",
                )?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x102) || x102.is_null()),
                    at103,
                    "not integer or null",
                )?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x102) || x102.is_null()),
                    at103,
                    "not integer or null",
                )?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            _ => {
                return at103.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_seal_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(missing(v, "memory_base"), at, "missing field memory_base")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k110, x111) in v.as_object().into_iter().flatten() {
        let at112 = &At::Key(at, k110);
        match k110.as_str() {
            "operation_id" => {
                check_operation_id(x111, at112)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x111.is_string()), at112, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x111.is_string()), at112, "not string")?;
                refuse(chars_below(x111, 1), at112, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x111, at112)?;
            }
            "agent_wire" => {
                check_agent_wire(x111, at112)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x111, at112).is_ok())
                    + usize::from(x111.is_null());
                refuse(
                    matched != 1,
                    at112,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x111, at112)?;
            }
            "origin" => {
                check_node_instance_key(x111, at112)?;
            }
            _ => {
                return at112.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_sharing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("none" | "grants" | "publish"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_stage_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "created_by"), at, "missing field created_by")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "parent_id"), at, "missing field parent_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k113, x114) in v.as_object().into_iter().flatten() {
        let at115 = &At::Key(at, k113);
        match k113.as_str() {
            "artifact_id" => {
                check_artifact_id(x114, at115)?;
            }
            "tenant_id" => {
                check_tenant_id(x114, at115)?;
            }
            "created_by" => {
                refuse(!(x114.is_string()), at115, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x114, at115)?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x114, at115).is_ok())
                    + usize::from(x114.is_null());
                refuse(
                    matched != 1,
                    at115,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "operation_id" => {
                check_operation_id(x114, at115)?;
            }
            "toolkit" => {
                check_toolkit_stage(x114, at115)?;
            }
            _ => {
                return at115.fail("unknown field");
            }
        }
    }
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

fn check_authorized_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k116, x117) in v.as_object().into_iter().flatten() {
        let at118 = &At::Key(at, k116);
        match k116.as_str() {
            "kind" => {
                check_authorized_artifact_kind(x117, at118)?;
            }
            "sealed" => {
                let matched = usize::from(check_sealed_artifact_descriptor(x117, at118).is_ok())
                    + usize::from(x117.is_null());
                refuse(
                    matched != 1,
                    at118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "committed" => {
                let matched = usize::from(check_committed_artifact_descriptor(x117, at118).is_ok())
                    + usize::from(x117.is_null());
                refuse(
                    matched != 1,
                    at118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                let matched = usize::from(check_ready_artifact_descriptor(x117, at118).is_ok())
                    + usize::from(x117.is_null());
                refuse(
                    matched != 1,
                    at118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "held" => {
                check_held_artifact_descriptor(x117, at118)?;
            }
            _ => {
                return at118.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_authorized_artifact_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("sealed" | "committed" | "ready" | "held"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_blob_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_boot_fingerprint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_boot_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k119, x120) in v.as_object().into_iter().flatten() {
        let at121 = &At::Key(at, k119);
        match k119.as_str() {
            "kind" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(
                    !(matches!(x120.as_str(), Some("boot"))),
                    at121,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(chars_below(x120, 1), at121, "shorter than 1 characters")?;
                refuse(chars_above(x120, 256), at121, "longer than 256 characters")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x120)), at121, "not integer")?;
                refuse(below(x120, 1), at121, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x120)), at121, "not integer")?;
                refuse(below(x120, 1), at121, "below 1")?;
            }
            "vcpus_resize" => {
                check_vcpus_resize(x120, at121)?;
            }
            "mem_resize" => {
                check_mem_resize(x120, at121)?;
            }
            _ => {
                return at121.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_committed_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k122, x123) in v.as_object().into_iter().flatten() {
        let at124 = &At::Key(at, k122);
        match k122.as_str() {
            "artifact_id" => {
                check_artifact_id(x123, at124)?;
            }
            "kind" => {
                check_artifact_kind(x123, at124)?;
            }
            "tenant_id" => {
                check_tenant_id(x123, at124)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x123.is_string()), at124, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x123.is_string()), at124, "not string")?;
                refuse(chars_below(x123, 1), at124, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x123, at124)?;
            }
            "agent_wire" => {
                check_agent_wire(x123, at124)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x123, at124).is_ok())
                    + usize::from(x123.is_null());
                refuse(
                    matched != 1,
                    at124,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x123, at124)?;
            }
            "origin" => {
                check_node_instance_key(x123, at124)?;
            }
            _ => {
                return at124.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(
        missing(v, "condemnation_id"),
        at,
        "missing field condemnation_id",
    )?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "listed_at"), at, "missing field listed_at")?;
    refuse(
        missing(v, "deleted_before"),
        at,
        "missing field deleted_before",
    )?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    refuse(
        missing(v, "candidate_count"),
        at,
        "missing field candidate_count",
    )?;
    refuse(missing(v, "doomed"), at, "missing field doomed")?;
    refuse(missing(v, "doomed_count"), at, "missing field doomed_count")?;
    refuse(missing(v, "acknowledged"), at, "missing field acknowledged")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "decided_at"), at, "missing field decided_at")?;
    refuse(missing(v, "purged_at"), at, "missing field purged_at")?;
    for (k125, x126) in v.as_object().into_iter().flatten() {
        let at127 = &At::Key(at, k125);
        match k125.as_str() {
            "origin_id" => {
                check_origin_id(x126, at127)?;
            }
            "condemnation_id" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 1), at127, "below 1")?;
            }
            "fence" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 1), at127, "below 1")?;
            }
            "holder" => {
                refuse(!(x126.is_string()), at127, "not string")?;
            }
            "mode" => {
                check_condemnation_mode(x126, at127)?;
            }
            "state" => {
                check_condemnation_state(x126, at127)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
            }
            "deleted_before" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
            }
            "candidates" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                for (i, x128) in x126.as_array().into_iter().flatten().enumerate() {
                    let at129 = &At::Index(at127, i);
                    check_condemned_object(x128, at129)?;
                }
            }
            "candidate_count" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 0), at127, "below 0")?;
            }
            "doomed" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                refuse(!unique(x126), at127, "items repeat")?;
                for (i, x130) in x126.as_array().into_iter().flatten().enumerate() {
                    let at131 = &At::Index(at127, i);
                    check_origin_object_key(x130, at131)?;
                }
            }
            "doomed_count" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 0), at127, "below 0")?;
            }
            "acknowledged" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                for (i, x132) in x126.as_array().into_iter().flatten().enumerate() {
                    let at133 = &At::Index(at127, i);
                    check_node_instance_key(x132, at133)?;
                }
            }
            "artifacts" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                refuse(!unique(x126), at127, "items repeat")?;
                for (i, x134) in x126.as_array().into_iter().flatten().enumerate() {
                    let at135 = &At::Index(at127, i);
                    check_artifact_id(x134, at135)?;
                }
            }
            "deleted" => {
                refuse(!(x126.is_boolean()), at127, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
            }
            "decided_at" => {
                refuse(
                    !(is_integer(x126) || x126.is_null()),
                    at127,
                    "not integer or null",
                )?;
            }
            "purged_at" => {
                refuse(
                    !(is_integer(x126) || x126.is_null()),
                    at127,
                    "not integer or null",
                )?;
            }
            _ => {
                return at127.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_decision_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "acknowledged"), at, "missing field acknowledged")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k136, x137) in v.as_object().into_iter().flatten() {
        let at138 = &At::Key(at, k136);
        match k136.as_str() {
            "holder" => {
                refuse(!(x137.is_string()), at138, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x137)), at138, "not integer")?;
                refuse(below(x137, 1), at138, "below 1")?;
            }
            "acknowledged" => {
                refuse(!(x137.is_array()), at138, "not array")?;
                for (i, x139) in x137.as_array().into_iter().flatten().enumerate() {
                    let at140 = &At::Index(at138, i);
                    check_node_instance_key(x139, at140)?;
                }
            }
            "claimed" => {
                refuse(!(x137.is_array()), at138, "not array")?;
                refuse(!unique(x137), at138, "items repeat")?;
                for (i, x141) in x137.as_array().into_iter().flatten().enumerate() {
                    let at142 = &At::Index(at138, i);
                    check_origin_object_key(x141, at142)?;
                }
            }
            _ => {
                return at138.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "condemnations"),
        at,
        "missing field condemnations",
    )?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k143, x144) in v.as_object().into_iter().flatten() {
        let at145 = &At::Key(at, k143);
        match k143.as_str() {
            "condemnations" => {
                refuse(!(x144.is_array()), at145, "not array")?;
                for (i, x146) in x144.as_array().into_iter().flatten().enumerate() {
                    let at147 = &At::Index(at145, i);
                    check_condemnation(x146, at147)?;
                }
            }
            "released" => {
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

fn check_condemnation_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("dry_run" | "observe" | "enforce"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_condemnation_purge_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    for (k148, x149) in v.as_object().into_iter().flatten() {
        let at150 = &At::Key(at, k148);
        match k148.as_str() {
            "holder" => {
                refuse(!(x149.is_string()), at150, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x149)), at150, "not integer")?;
                refuse(below(x149, 1), at150, "below 1")?;
            }
            "deleted" => {
                refuse(!(x149.is_boolean()), at150, "not boolean")?;
            }
            _ => {
                return at150.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_record_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "listed_at"), at, "missing field listed_at")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k151, x152) in v.as_object().into_iter().flatten() {
        let at153 = &At::Key(at, k151);
        match k151.as_str() {
            "holder" => {
                refuse(!(x152.is_string()), at153, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x152)), at153, "not integer")?;
                refuse(below(x152, 1), at153, "below 1")?;
            }
            "mode" => {
                check_condemnation_mode(x152, at153)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x152)), at153, "not integer")?;
            }
            "candidates" => {
                refuse(!(x152.is_array()), at153, "not array")?;
                refuse(items_above(x152, 50000), at153, "more than 50000 items")?;
                for (i, x154) in x152.as_array().into_iter().flatten().enumerate() {
                    let at155 = &At::Index(at153, i);
                    check_condemned_object(x154, at155)?;
                }
            }
            _ => {
                return at153.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("recorded" | "decided" | "purged"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_condemned_object(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k156, x157) in v.as_object().into_iter().flatten() {
        let at158 = &At::Key(at, k156);
        match k156.as_str() {
            "key" => {
                check_origin_object_key(x157, at158)?;
            }
            "copies" => {
                refuse(!(x157.is_array()), at158, "not array")?;
                refuse(items_below(x157, 1), at158, "fewer than 1 items")?;
                refuse(items_above(x157, 256), at158, "more than 256 items")?;
                refuse(!unique(x157), at158, "items repeat")?;
                for (i, x159) in x157.as_array().into_iter().flatten().enumerate() {
                    let at160 = &At::Index(at158, i);
                    check_copy_id(x159, at160)?;
                }
            }
            _ => {
                return at158.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_confirm_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k161, x162) in v.as_object().into_iter().flatten() {
        let at163 = &At::Key(at, k161);
        match k161.as_str() {
            "command" => {
                refuse(!(x162.is_string()), at163, "not string")?;
                refuse(
                    !(matches!(x162.as_str(), Some("confirm"))),
                    at163,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x162, at163)?;
            }
            "tenancy" => {
                check_tenancy(x162, at163)?;
            }
            "operation_id" => {
                check_operation_id(x162, at163)?;
            }
            _ => {
                return at163.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_coordinator_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source_node"), at, "missing field source_node")?;
    refuse(missing(v, "target_node"), at, "missing field target_node")?;
    refuse(
        missing(v, "fork_source_request"),
        at,
        "missing field fork_source_request",
    )?;
    refuse(missing(v, "accepted_at"), at, "missing field accepted_at")?;
    for (k164, x165) in v.as_object().into_iter().flatten() {
        let at166 = &At::Key(at, k164);
        match k164.as_str() {
            "source_node" => {
                let matched = usize::from(check_node_instance_key(x165, at166).is_ok())
                    + usize::from(x165.is_null());
                refuse(
                    matched != 1,
                    at166,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node" => {
                let matched = usize::from(check_node_instance_key(x165, at166).is_ok())
                    + usize::from(x165.is_null());
                refuse(
                    matched != 1,
                    at166,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_request" => {
                let matched = usize::from(check_node_fork_source_request(x165, at166).is_ok())
                    + usize::from(x165.is_null());
                refuse(
                    matched != 1,
                    at166,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "accepted_at" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 0), at166, "below 0")?;
            }
            "fork_network_authority" => {
                check_node_network_authority(x165, at166)?;
            }
            "template_prepare_request" => {
                check_node_template_prepare_request(x165, at166)?;
            }
            "template_publish" => {
                check_template_publish_plan(x165, at166)?;
            }
            "migration_on_timeout" => {
                check_handoff_on_timeout(x165, at166)?;
            }
            "toolkit_build" => {
                check_toolkit_build_plan(x165, at166)?;
            }
            _ => {
                return at166.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_copy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_data_plane_endpoint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "endpoint"), at, "missing field endpoint")?;
    refuse(missing(v, "protocol"), at, "missing field protocol")?;
    for (k167, x168) in v.as_object().into_iter().flatten() {
        let at169 = &At::Key(at, k167);
        match k167.as_str() {
            "mode" => {
                refuse(!(x168.is_string()), at169, "not string")?;
                refuse(
                    !(matches!(x168.as_str(), Some("redirect" | "proxy"))),
                    at169,
                    "not a value of the enumeration",
                )?;
            }
            "endpoint" => {
                refuse(!(x168.is_string()), at169, "not string")?;
            }
            "protocol" => {
                refuse(!(x168.is_string()), at169, "not string")?;
                refuse(
                    !(matches!(x168.as_str(), Some("sandbox-vsock-http-upgrade-v1"))),
                    at169,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at169.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_node(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_tag"), at, "missing field node_tag")?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    for (k170, x171) in v.as_object().into_iter().flatten() {
        let at172 = &At::Key(at, k170);
        match k170.as_str() {
            "node_tag" => {
                check_node_tag(x171, at172)?;
            }
            "data_plane_address" => {
                refuse(!(x171.is_string()), at172, "not string")?;
            }
            _ => {
                return at172.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_node_table(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k173, x174) in v.as_object().into_iter().flatten() {
        let at175 = &At::Key(at, k173);
        match k173.as_str() {
            "nodes" => {
                refuse(!(x174.is_array()), at175, "not array")?;
                for (i, x176) in x174.as_array().into_iter().flatten().enumerate() {
                    let at177 = &At::Index(at175, i);
                    check_data_plane_node(x176, at177)?;
                }
            }
            _ => {
                return at175.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    for (k178, x179) in v.as_object().into_iter().flatten() {
        let at180 = &At::Key(at, k178);
        match k178.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x179, at180)?;
            }
            "data_plane_address" => {
                refuse(!(x179.is_string()), at180, "not string")?;
            }
            _ => {
                return at180.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_delete_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "expect"), at, "missing field expect")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k181, x182) in v.as_object().into_iter().flatten() {
        let at183 = &At::Key(at, k181);
        match k181.as_str() {
            "command" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(
                    !(matches!(x182.as_str(), Some("delete"))),
                    at183,
                    "not a value of the enumeration",
                )?;
            }
            "expect" => {
                check_anchor_expectation(x182, at183)?;
            }
            "reason" => {
                check_deleted_reason(x182, at183)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x182, at183).is_ok())
                    + usize::from(x182.is_null());
                refuse(
                    matched != 1,
                    at183,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x182, at183).is_ok())
                    + usize::from(x182.is_null());
                refuse(
                    matched != 1,
                    at183,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x182, at183).is_ok())
                    + usize::from(x182.is_null());
                refuse(
                    matched != 1,
                    at183,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x182)), at183, "not integer")?;
            }
            "node_fence" => {
                check_node_anchor_fence(x182, at183)?;
            }
            _ => {
                return at183.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_deleted_anchor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k184, x185) in v.as_object().into_iter().flatten() {
        let at186 = &At::Key(at, k184);
        match k184.as_str() {
            "state" => {
                refuse(!(x185.is_string()), at186, "not string")?;
                refuse(
                    !(matches!(x185.as_str(), Some("deleted"))),
                    at186,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x185, at186)?;
            }
            "tenant_id" => {
                check_tenant_id(x185, at186)?;
            }
            "tenancy" => {
                check_tenancy(x185, at186)?;
            }
            "reason" => {
                check_deleted_reason(x185, at186)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
            }
            _ => {
                return at186.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_deleted_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("killed" | "expired"))),
        at,
        "not a value of the enumeration",
    )?;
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

fn check_disposition(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("applied" | "not_applied" | "gone" | "indeterminate")
        )),
        at,
        "not a value of the enumeration",
    )?;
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

fn check_egress_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("native"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_envd_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_5, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
    )?;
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
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "epoch" => {
                refuse(!(x188.is_string()), at189, "not string")?;
                refuse(!fits(&RE_4, x188), at189, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 0), at189, "below 0")?;
            }
            "names" => {
                refuse(!(x188.is_array()), at189, "not array")?;
                refuse(items_above(x188, 128), at189, "more than 128 items")?;
                for (i, x190) in x188.as_array().into_iter().flatten().enumerate() {
                    let at191 = &At::Index(at189, i);
                    refuse(!(x190.is_string()), at191, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x188.is_boolean()), at189, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x188.is_boolean()), at189, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x188.is_boolean()), at189, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x188.is_string()), at189, "not string")?;
                refuse(!fits(&RE_4, x188), at189, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x188.is_string()), at189, "not string")?;
                refuse(
                    chars_above(x188, 4096),
                    at189,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 0), at189, "below 0")?;
                refuse(above(x188, 4294967294), at189, "above 4294967294")?;
            }
            _ => {
                return at189.fail("unknown field");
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

fn check_evacuation_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_evacuation_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "started_at"), at, "missing field started_at")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(missing(v, "started"), at, "missing field started")?;
    refuse(missing(v, "remaining"), at, "missing field remaining")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    refuse(missing(v, "failures"), at, "missing field failures")?;
    refuse(
        missing(v, "failures_dropped"),
        at,
        "missing field failures_dropped",
    )?;
    refuse(
        missing(v, "admission_open_since"),
        at,
        "missing field admission_open_since",
    )?;
    for (k192, x193) in v.as_object().into_iter().flatten() {
        let at194 = &At::Key(at, k192);
        match k192.as_str() {
            "node_id" => {
                check_node_id(x193, at194)?;
            }
            "instance_uid" => {
                check_instance_uid(x193, at194)?;
            }
            "state" => {
                check_evacuation_state(x193, at194)?;
            }
            "started_at" => {
                refuse(!(is_integer(x193)), at194, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x193)), at194, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x193)), at194, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x193)), at194, "not integer")?;
                refuse(below(x193, 0), at194, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x193, at194).is_ok())
                    + usize::from(x193.is_null());
                refuse(
                    matched != 1,
                    at194,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x193, at194).is_ok())
                    + usize::from(x193.is_null());
                refuse(
                    matched != 1,
                    at194,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x193.is_array()), at194, "not array")?;
                refuse(items_above(x193, 1024), at194, "more than 1024 items")?;
                for (i, x195) in x193.as_array().into_iter().flatten().enumerate() {
                    let at196 = &At::Index(at194, i);
                    check_evacuation_failure(x195, at196)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x193)), at194, "not integer")?;
                refuse(below(x193, 0), at194, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x193, at194).is_ok())
                    + usize::from(x193.is_null());
                refuse(
                    matched != 1,
                    at194,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at194.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at"), at, "missing field at")?;
    for (k197, x198) in v.as_object().into_iter().flatten() {
        let at199 = &At::Key(at, k197);
        match k197.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x198, at199)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x198, at199)?;
            }
            "reason" => {
                check_migration_reason(x198, at199)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x198, at199).is_ok())
                    + usize::from(x198.is_null());
                refuse(
                    matched != 1,
                    at199,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x198, at199).is_ok())
                    + usize::from(x198.is_null());
                refuse(
                    matched != 1,
                    at199,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x198)), at199, "not integer")?;
            }
            _ => {
                return at199.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k200, x201) in v.as_object().into_iter().flatten() {
        let at202 = &At::Key(at, k200);
        match k200.as_str() {
            "evacuations" => {
                refuse(!(x201.is_array()), at202, "not array")?;
                for (i, x203) in x201.as_array().into_iter().flatten().enumerate() {
                    let at204 = &At::Index(at202, i);
                    check_evacuation(x203, at204)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x201, at202).is_ok()) + usize::from(x201.is_null());
                refuse(
                    matched != 1,
                    at202,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at202.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_progress_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_evacuation_progress_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation_progress_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation_progress(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "started"), at, "missing field started")?;
    refuse(missing(v, "remaining"), at, "missing field remaining")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    refuse(missing(v, "failures"), at, "missing field failures")?;
    refuse(
        missing(v, "failures_dropped"),
        at,
        "missing field failures_dropped",
    )?;
    refuse(
        missing(v, "admission_open_since"),
        at,
        "missing field admission_open_since",
    )?;
    for (k205, x206) in v.as_object().into_iter().flatten() {
        let at207 = &At::Key(at, k205);
        match k205.as_str() {
            "instance_uid" => {
                check_instance_uid(x206, at207)?;
            }
            "state" => {
                check_evacuation_state(x206, at207)?;
            }
            "started" => {
                refuse(!(is_integer(x206)), at207, "not integer")?;
                refuse(below(x206, 0), at207, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x206, at207).is_ok())
                    + usize::from(x206.is_null());
                refuse(
                    matched != 1,
                    at207,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x206, at207).is_ok())
                    + usize::from(x206.is_null());
                refuse(
                    matched != 1,
                    at207,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x206.is_array()), at207, "not array")?;
                refuse(items_above(x206, 1024), at207, "more than 1024 items")?;
                for (i, x208) in x206.as_array().into_iter().flatten().enumerate() {
                    let at209 = &At::Index(at207, i);
                    check_evacuation_failure(x208, at209)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x206)), at207, "not integer")?;
                refuse(below(x206, 0), at207, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x206, at207).is_ok())
                    + usize::from(x206.is_null());
                refuse(
                    matched != 1,
                    at207,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at207.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(
        missing(v, "deadline_secs"),
        at,
        "missing field deadline_secs",
    )?;
    for (k210, x211) in v.as_object().into_iter().flatten() {
        let at212 = &At::Key(at, k210);
        match k210.as_str() {
            "node_id" => {
                check_node_id(x211, at212)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x211)), at212, "not integer")?;
                refuse(below(x211, 1), at212, "below 1")?;
                refuse(above(x211, 604800), at212, "above 604800")?;
            }
            _ => {
                return at212.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k213, x214) in v.as_object().into_iter().flatten() {
        let at215 = &At::Key(at, k213);
        match k213.as_str() {
            "node_id" => {
                check_node_id(x214, at215)?;
            }
            "instance_uid" => {
                check_instance_uid(x214, at215)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x214)), at215, "not integer")?;
            }
            _ => {
                return at215.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("running" | "completed" | "incomplete" | "cancelled")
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
    for (k216, x217) in v.as_object().into_iter().flatten() {
        let at218 = &At::Key(at, k216);
        match k216.as_str() {
            "kind" => {
                refuse(!(x217.is_string()), at218, "not string")?;
                refuse(
                    !(matches!(x217.as_str(), Some("exec"))),
                    at218,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x217.is_array()), at218, "not array")?;
                refuse(items_below(x217, 1), at218, "fewer than 1 items")?;
                refuse(items_above(x217, 256), at218, "more than 256 items")?;
                for (i, x219) in x217.as_array().into_iter().flatten().enumerate() {
                    let at220 = &At::Index(at218, i);
                    refuse(!(x219.is_string()), at220, "not string")?;
                    refuse(chars_below(x219, 1), at220, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x219, 4096),
                        at220,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at218.fail("unknown field");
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

fn check_expired_operation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k221, x222) in v.as_object().into_iter().flatten() {
        let at223 = &At::Key(at, k221);
        match k221.as_str() {
            "operations" => {
                refuse(!(x222.is_array()), at223, "not array")?;
                for (i, x224) in x222.as_array().into_iter().flatten().enumerate() {
                    let at225 = &At::Index(at223, i);
                    check_internal_operation_view(x224, at225)?;
                }
            }
            "next" => {
                refuse(
                    !(x222.is_string() || x222.is_null()),
                    at223,
                    "not string or null",
                )?;
            }
            _ => {
                return at223.fail("unknown field");
            }
        }
    }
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
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 0), at228, "below 0")?;
                refuse(above(x227, 1000), at228, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 0), at228, "below 0")?;
                refuse(above(x227, 1000), at228, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 0), at228, "below 0")?;
                refuse(above(x227, 1000), at228, "above 1000")?;
            }
            _ => {
                return at228.fail("unknown field");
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
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "rescued" => {
                refuse(!(x230.is_boolean()), at231, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x230.is_boolean()), at231, "not boolean")?;
            }
            _ => {
                return at231.fail("unknown field");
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
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
            }
            _ => {
                return at234.fail("unknown field");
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
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "pid" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 1), at237, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "state" => {
                refuse(!(x236.is_string()), at237, "not string")?;
                refuse(chars_above(x236, 1), at237, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x236.is_string()), at237, "not string")?;
                refuse(chars_above(x236, 64), at237, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, -1000), at237, "below -1000")?;
                refuse(above(x236, 1000), at237, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x236.is_string()), at237, "not string")?;
                refuse(chars_above(x236, 256), at237, "longer than 256 characters")?;
            }
            _ => {
                return at237.fail("unknown field");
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
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "seq" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "trigger" => {
                refuse(!(x239.is_string()), at240, "not string")?;
                refuse(
                    !(matches!(x239.as_str(), Some("timer" | "event"))),
                    at240,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "truncated" => {
                refuse(!(x239.is_boolean()), at240, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x239, at240)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x239, at240)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x239, at240)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x239, at240)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "top" => {
                refuse(!(x239.is_array()), at240, "not array")?;
                refuse(items_above(x239, 64), at240, "more than 64 items")?;
                for (i, x241) in x239.as_array().into_iter().flatten().enumerate() {
                    let at242 = &At::Index(at240, i);
                    check_guest_diagnostic_process(x241, at242)?;
                }
            }
            "kills" => {
                refuse(!(x239.is_array()), at240, "not array")?;
                refuse(items_above(x239, 32), at240, "more than 32 items")?;
                for (i, x243) in x239.as_array().into_iter().flatten().enumerate() {
                    let at244 = &At::Index(at240, i);
                    check_guest_oom_kill(x243, at244)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x239.is_array()), at240, "not array")?;
                refuse(items_above(x239, 32), at240, "more than 32 items")?;
                for (i, x245) in x239.as_array().into_iter().flatten().enumerate() {
                    let at246 = &At::Index(at240, i);
                    refuse(!(x245.is_string()), at246, "not string")?;
                    refuse(chars_above(x245, 256), at246, "longer than 256 characters")?;
                }
            }
            _ => {
                return at240.fail("unknown field");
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
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            _ => {
                return at249.fail("unknown field");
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
    for (k250, x251) in v.as_object().into_iter().flatten() {
        let at252 = &At::Key(at, k250);
        match k250.as_str() {
            "point" => {
                refuse(!(x251.is_string()), at252, "not string")?;
                refuse(
                    !(matches!(x251.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at252,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x251.is_string()), at252, "not string")?;
                refuse(
                    !(matches!(
                        x251.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at252,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x251.is_string()), at252, "not string")?;
                refuse(
                    !(matches!(
                        x251.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at252,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x251)), at252, "not integer")?;
                refuse(below(x251, 0), at252, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x251)), at252, "not integer")?;
                refuse(below(x251, 0), at252, "below 0")?;
            }
            _ => {
                return at252.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_network_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "egress_mode" => {
                check_egress_mode(x254, at255)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 1), at255, "below 1")?;
            }
            _ => {
                return at255.fail("unknown field");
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
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "pid" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 1), at258, "below 1")?;
            }
            "process" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(chars_above(x257, 64), at258, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "scope" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(
                    !(matches!(x257.as_str(), Some("cgroup" | "guest" | "early"))),
                    at258,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            _ => {
                return at258.fail("unknown field");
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
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "name" => {
                refuse(!(x260.is_string()), at261, "not string")?;
                refuse(chars_below(x260, 1), at261, "shorter than 1 characters")?;
                refuse(chars_above(x260, 128), at261, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x260.is_boolean()), at261, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x260, at261)?;
            }
            _ => {
                return at261.fail("unknown field");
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
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, -1), at264, "below -1")?;
                refuse(above(x263, 255), at264, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x263.is_boolean()), at264, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x263.is_boolean()), at264, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 0), at264, "below 0")?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_adopted_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running" | "paused"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_assign_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "expect_tenancy"),
        at,
        "missing field expect_tenancy",
    )?;
    refuse(missing(v, "target"), at, "missing field target")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "expect_tenancy" => {
                check_tenancy(x266, at267)?;
            }
            "target" => {
                check_node_instance_key(x266, at267)?;
            }
            "operation_id" => {
                check_operation_id(x266, at267)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
            }
            _ => {
                return at267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "owner" => {
                check_node_instance_key(x269, at270)?;
            }
            "tenancy" => {
                check_tenancy(x269, at270)?;
            }
            "operation_id" => {
                check_operation_id(x269, at270)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
            }
            _ => {
                return at270.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_commit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    refuse(missing(v, "handoff"), at, "missing field handoff")?;
    refuse(missing(v, "peers"), at, "missing field peers")?;
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "commit" => {
                check_archive_commit_request(x272, at273)?;
            }
            "handoff" => {
                check_handoff_plan(x272, at273)?;
            }
            "peers" => {
                check_peer_held(x272, at273)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, 0), at273, "below 0")?;
            }
            _ => {
                return at273.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_confirm_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_handoff_confirm_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(
        missing(v, "activated_at_ms"),
        at,
        "missing field activated_at_ms",
    )?;
    refuse(
        missing(v, "after_commit_ms"),
        at,
        "missing field after_commit_ms",
    )?;
    for (k274, x275) in v.as_object().into_iter().flatten() {
        let at276 = &At::Key(at, k274);
        match k274.as_str() {
            "owner" => {
                check_node_instance_key(x275, at276)?;
            }
            "tenancy" => {
                check_tenancy(x275, at276)?;
            }
            "operation_id" => {
                check_operation_id(x275, at276)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x275, at276)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x275, at276).is_ok())
                    + usize::from(x275.is_null());
                refuse(
                    matched != 1,
                    at276,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x275, at276).is_ok())
                    + usize::from(x275.is_null());
                refuse(
                    matched != 1,
                    at276,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at276.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_expiry_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running" | "paused"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_mode(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_handoff_running_mode(v, at).is_ok())
        + usize::from(check_handoff_paused_mode(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_handoff_on_timeout(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("abort" | "force_complete"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "running_on_target"
                    | "paused_on_target"
                    | "running_on_source"
                    | "paused_on_source"
                    | "archived"
                    | "ended"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_paused_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "kind" => {
                refuse(!(x278.is_string()), at279, "not string")?;
                refuse(
                    !(matches!(x278.as_str(), Some("paused"))),
                    at279,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at279.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "target"), at, "missing field target")?;
    refuse(
        missing(v, "restore_operation_id"),
        at,
        "missing field restore_operation_id",
    )?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(
        missing(v, "restore_lease_secs"),
        at,
        "missing field restore_lease_secs",
    )?;
    refuse(
        missing(v, "retry_attempts"),
        at,
        "missing field retry_attempts",
    )?;
    refuse(
        missing(v, "retry_window_secs"),
        at,
        "missing field retry_window_secs",
    )?;
    refuse(missing(v, "restore_plan"), at, "missing field restore_plan")?;
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "migration_id" => {
                check_operation_id(x281, at282)?;
            }
            "target" => {
                check_node_instance_key(x281, at282)?;
            }
            "restore_operation_id" => {
                check_operation_id(x281, at282)?;
            }
            "mode" => {
                check_handoff_mode(x281, at282)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 60), at282, "below 60")?;
                refuse(above(x281, 3600), at282, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 2), at282, "below 2")?;
                refuse(above(x281, 16), at282, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 1), at282, "below 1")?;
                refuse(above(x281, 86400), at282, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x281, at282)?;
            }
            _ => {
                return at282.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(
        missing(v, "expires_at_ms"),
        at,
        "missing field expires_at_ms",
    )?;
    refuse(
        missing(v, "expiry_action"),
        at,
        "missing field expiry_action",
    )?;
    refuse(
        missing(v, "retry_attempts"),
        at,
        "missing field retry_attempts",
    )?;
    refuse(
        missing(v, "retry_until_ms"),
        at,
        "missing field retry_until_ms",
    )?;
    refuse(missing(v, "attempts"), at, "missing field attempts")?;
    refuse(missing(v, "restore_plan"), at, "missing field restore_plan")?;
    refuse(missing(v, "anchor"), at, "missing field anchor")?;
    refuse(missing(v, "peers"), at, "missing field peers")?;
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x284, at285)?;
            }
            "migration_id" => {
                check_operation_id(x284, at285)?;
            }
            "source" => {
                check_node_instance_key(x284, at285)?;
            }
            "artifact_id" => {
                check_artifact_id(x284, at285)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x284, at285)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x284, at285)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x284) || x284.is_null()),
                    at285,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x284, at285).is_ok())
                    + usize::from(x284.is_null());
                refuse(
                    matched != 1,
                    at285,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
            }
            "attempts" => {
                refuse(!(x284.is_array()), at285, "not array")?;
                for (i, x286) in x284.as_array().into_iter().flatten().enumerate() {
                    let at287 = &At::Index(at285, i);
                    check_handoff_attempt(x286, at287)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x284, at285)?;
            }
            "anchor" => {
                check_sandbox_anchor(x284, at285)?;
            }
            "peers" => {
                check_peer_held(x284, at285)?;
            }
            _ => {
                return at285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k288, x289) in v.as_object().into_iter().flatten() {
        let at290 = &At::Key(at, k288);
        match k288.as_str() {
            "recoveries" => {
                refuse(!(x289.is_array()), at290, "not array")?;
                for (i, x291) in x289.as_array().into_iter().flatten().enumerate() {
                    let at292 = &At::Index(at290, i);
                    check_handoff_recovery(x291, at292)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x289, at290).is_ok())
                    + usize::from(x289.is_null());
                refuse(
                    matched != 1,
                    at290,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at290.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_restore_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "network_authority"),
        at,
        "missing field network_authority",
    )?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k293, x294) in v.as_object().into_iter().flatten() {
        let at295 = &At::Key(at, k293);
        match k293.as_str() {
            "operation_digest" => {
                check_manifest_digest(x294, at295)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x294, at295)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x294, at295)?;
            }
            "network_authority" => {
                check_node_network_authority(x294, at295)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x294)), at295, "not integer")?;
                refuse(below(x294, 1), at295, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x294, at295)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x294, at295)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x294, at295)?;
            }
            _ => {
                return at295.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_round_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "round"), at, "missing field round")?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k296, x297) in v.as_object().into_iter().flatten() {
        let at298 = &At::Key(at, k296);
        match k296.as_str() {
            "migration_id" => {
                check_operation_id(x297, at298)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x297, at298)?;
            }
            "artifact_id" => {
                check_artifact_id(x297, at298)?;
            }
            "round" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 1), at298, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x297, at298)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 0), at298, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x297, at298)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x297, at298)?;
            }
            _ => {
                return at298.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_rounds(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_rounds"), at, "missing field max_rounds")?;
    refuse(missing(v, "residual_mib"), at, "missing field residual_mib")?;
    refuse(missing(v, "residual_ms"), at, "missing field residual_ms")?;
    refuse(missing(v, "budget_secs"), at, "missing field budget_secs")?;
    refuse(missing(v, "on_timeout"), at, "missing field on_timeout")?;
    for (k299, x300) in v.as_object().into_iter().flatten() {
        let at301 = &At::Key(at, k299);
        match k299.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 1), at301, "below 1")?;
                refuse(above(x300, 32), at301, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 1), at301, "below 1")?;
                refuse(above(x300, 65536), at301, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 1), at301, "below 1")?;
                refuse(above(x300, 60000), at301, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 1), at301, "below 1")?;
                refuse(above(x300, 600), at301, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x300, at301)?;
            }
            _ => {
                return at301.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_running_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "stop_timeout_secs"),
        at,
        "missing field stop_timeout_secs",
    )?;
    for (k302, x303) in v.as_object().into_iter().flatten() {
        let at304 = &At::Key(at, k302);
        match k302.as_str() {
            "kind" => {
                refuse(!(x303.is_string()), at304, "not string")?;
                refuse(
                    !(matches!(x303.as_str(), Some("running"))),
                    at304,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x303)), at304, "not integer")?;
                refuse(below(x303, 1), at304, "below 1")?;
                refuse(above(x303, 3600), at304, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x303, at304)?;
            }
            _ => {
                return at304.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_held_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    for (k305, x306) in v.as_object().into_iter().flatten() {
        let at307 = &At::Key(at, k305);
        match k305.as_str() {
            "artifact_id" => {
                check_artifact_id(x306, at307)?;
            }
            "kind" => {
                check_artifact_kind(x306, at307)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x306, at307)?;
            }
            "tenant_id" => {
                check_tenant_id(x306, at307)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x306.is_string()), at307, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x306.is_string()), at307, "not string")?;
                refuse(chars_below(x306, 1), at307, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x306, at307)?;
            }
            "agent_wire" => {
                check_agent_wire(x306, at307)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x306, at307)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "root" => {
                check_blob_digest(x306, at307)?;
            }
            "holders" => {
                refuse(!(x306.is_array()), at307, "not array")?;
                refuse(items_below(x306, 1), at307, "fewer than 1 items")?;
                refuse(items_above(x306, 16), at307, "more than 16 items")?;
                for (i, x308) in x306.as_array().into_iter().flatten().enumerate() {
                    let at309 = &At::Index(at307, i);
                    check_peer_holder(x308, at309)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at307.fail("unknown field");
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
    for (k310, x311) in v.as_object().into_iter().flatten() {
        let at312 = &At::Key(at, k310);
        match k310.as_str() {
            "kind" => {
                refuse(!(x311.is_string()), at312, "not string")?;
                refuse(
                    !(matches!(x311.as_str(), Some("http"))),
                    at312,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x311)), at312, "not integer")?;
                refuse(below(x311, 1), at312, "below 1")?;
                refuse(above(x311, 65535), at312, "above 65535")?;
            }
            "path" => {
                refuse(!(x311.is_string()), at312, "not string")?;
                refuse(
                    chars_above(x311, 2048),
                    at312,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_6, x311), at312, "does not match ^/")?;
            }
            _ => {
                return at312.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_instance_uid(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_internal_artifact_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    for (k313, x314) in v.as_object().into_iter().flatten() {
        let at315 = &At::Key(at, k313);
        match k313.as_str() {
            "artifacts" => {
                refuse(!(x314.is_array()), at315, "not array")?;
                for (i, x316) in x314.as_array().into_iter().flatten().enumerate() {
                    let at317 = &At::Index(at315, i);
                    check_internal_artifact_record(x316, at317)?;
                }
            }
            _ => {
                return at315.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_artifact_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "created_by"), at, "missing field created_by")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(missing(v, "memory_base"), at, "missing field memory_base")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(missing(v, "parent_id"), at, "missing field parent_id")?;
    refuse(missing(v, "refcount"), at, "missing field refcount")?;
    refuse(
        missing(v, "durable_locations"),
        at,
        "missing field durable_locations",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "recovery"), at, "missing field recovery")?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "deleted_at"), at, "missing field deleted_at")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k318, x319) in v.as_object().into_iter().flatten() {
        let at320 = &At::Key(at, k318);
        match k318.as_str() {
            "artifact_id" => {
                check_artifact_id(x319, at320)?;
            }
            "tenant_id" => {
                check_tenant_id(x319, at320)?;
            }
            "created_by" => {
                refuse(!(x319.is_string()), at320, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x319, at320)?;
            }
            "state" => {
                check_artifact_state(x319, at320)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x319.is_string() || x319.is_null()),
                    at320,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x319.is_string() || x319.is_null()),
                    at320,
                    "not string or null",
                )?;
                refuse(chars_below(x319, 1), at320, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x319) || x319.is_null()),
                    at320,
                    "not integer or null",
                )?;
                refuse(below(x319, 1), at320, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x319) || x319.is_null()),
                    at320,
                    "not integer or null",
                )?;
                refuse(below(x319, 1), at320, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x319) || x319.is_null()),
                    at320,
                    "not integer or null",
                )?;
                refuse(below(x319, 1), at320, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x319.is_array()), at320, "not array")?;
                refuse(!unique(x319), at320, "items repeat")?;
                for (i, x321) in x319.as_array().into_iter().flatten().enumerate() {
                    let at322 = &At::Index(at320, i);
                    refuse(!(x321.is_string()), at322, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x319, at320)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x319, at320)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x319.is_array()), at320, "not array")?;
                refuse(!unique(x319), at320, "items repeat")?;
                for (i, x323) in x319.as_array().into_iter().flatten().enumerate() {
                    let at324 = &At::Index(at320, i);
                    check_origin_object_name(x323, at324)?;
                }
            }
            "grants" => {
                refuse(!(x319.is_array()), at320, "not array")?;
                refuse(items_above(x319, 1024), at320, "more than 1024 items")?;
                refuse(!unique(x319), at320, "items repeat")?;
                for (i, x325) in x319.as_array().into_iter().flatten().enumerate() {
                    let at326 = &At::Index(at320, i);
                    check_tenant_id(x325, at326)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x319, at320).is_ok())
                    + usize::from(x319.is_null());
                refuse(
                    matched != 1,
                    at320,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x319) || x319.is_null()),
                    at320,
                    "not integer or null",
                )?;
                refuse(below(x319, 1), at320, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x319) || x319.is_null()),
                    at320,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
            }
            _ => {
                return at320.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_error(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "retryable"), at, "missing field retryable")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "code" => {
                check_internal_error_code(x328, at329)?;
            }
            "message" => {
                refuse(!(x328.is_string()), at329, "not string")?;
            }
            "retryable" => {
                refuse(!(x328.is_boolean()), at329, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x328.is_string()), at329, "not string")?;
                refuse(!fits(&RE_4, x328), at329, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at329.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_error_code(v: &Value, at: &At<'_>) -> R {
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
                    | "node_registration_required"
                    | "idempotency_conflict"
                    | "operation_superseded"
                    | "anchor_superseded"
                    | "auth_epoch_conflict"
                    | "explicit_resume_required"
                    | "gone"
                    | "quota_exceeded"
                    | "capacity_unavailable"
                    | "owner_unavailable"
                    | "create_outcome_ambiguous"
                    | "operation_outcome_ambiguous"
                    | "artifact_unavailable"
                    | "publication_failed"
                    | "restoring"
                    | "revision_gap"
                    | "node_tag_conflict"
                    | "node_tag_taken"
                    | "not_here"
                    | "attempt_cancelled"
                    | "attempt_expired"
                    | "snapshot_not_ready"
                    | "snapshot_not_restorable"
                    | "no_warm"
                    | "stock_held"
                    | "warm_ceiling"
                    | "warm_not_ready"
                    | "internal"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_internal_operation_child(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "slot"), at, "missing field slot")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "node_operation_id"),
        at,
        "missing field node_operation_id",
    )?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k330, x331) in v.as_object().into_iter().flatten() {
        let at332 = &At::Key(at, k330);
        match k330.as_str() {
            "slot" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x331, at332)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x331, at332).is_ok())
                    + usize::from(x331.is_null());
                refuse(
                    matched != 1,
                    at332,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x331, at332).is_ok())
                    + usize::from(x331.is_null());
                refuse(
                    matched != 1,
                    at332,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x331.is_array()), at332, "not array")?;
                refuse(items_above(x331, 8), at332, "more than 8 items")?;
                for (i, x333) in x331.as_array().into_iter().flatten().enumerate() {
                    let at334 = &At::Index(at332, i);
                    check_node_instance_key(x333, at334)?;
                }
            }
            "labels" => {
                refuse(!(x331.is_object()), at332, "not object")?;
                for (k335, x336) in x331.as_object().into_iter().flatten() {
                    let at337 = &At::Key(at332, k335);
                    refuse(!(x336.is_string()), at337, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x331, at332)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x331, at332)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x331, at332).is_ok())
                    + usize::from(x331.is_null());
                refuse(
                    matched != 1,
                    at332,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x331, at332)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x331, at332)?;
            }
            _ => {
                return at332.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_operation_view(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "idempotency_key"),
        at,
        "missing field idempotency_key",
    )?;
    refuse(
        missing(v, "request_digest"),
        at,
        "missing field request_digest",
    )?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "status"), at, "missing field status")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(
        missing(v, "requested_completion"),
        at,
        "missing field requested_completion",
    )?;
    refuse(
        missing(v, "coordinator_plan"),
        at,
        "missing field coordinator_plan",
    )?;
    refuse(
        missing(v, "artifact_stage"),
        at,
        "missing field artifact_stage",
    )?;
    refuse(
        missing(v, "artifact_progress"),
        at,
        "missing field artifact_progress",
    )?;
    refuse(
        missing(v, "sandbox_progress"),
        at,
        "missing field sandbox_progress",
    )?;
    refuse(missing(v, "children"), at, "missing field children")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "deadline"), at, "missing field deadline")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k338, x339) in v.as_object().into_iter().flatten() {
        let at340 = &At::Key(at, k338);
        match k338.as_str() {
            "operation_id" => {
                check_operation_id(x339, at340)?;
            }
            "tenant_id" => {
                check_tenant_id(x339, at340)?;
            }
            "idempotency_key" => {
                refuse(!(x339.is_string()), at340, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x339, at340)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x339, at340).is_ok())
                    + usize::from(x339.is_null());
                refuse(
                    matched != 1,
                    at340,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x339, at340)?;
            }
            "status" => {
                check_operation_status(x339, at340)?;
            }
            "phase" => {
                check_operation_phase(x339, at340)?;
            }
            "revision" => {
                refuse(!(is_integer(x339)), at340, "not integer")?;
                refuse(below(x339, 1), at340, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x339, at340)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x339, at340).is_ok())
                    + usize::from(x339.is_null());
                refuse(
                    matched != 1,
                    at340,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x339, at340).is_ok())
                    + usize::from(x339.is_null());
                refuse(
                    matched != 1,
                    at340,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x339, at340).is_ok())
                    + usize::from(x339.is_null());
                refuse(
                    matched != 1,
                    at340,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x339, at340).is_ok())
                    + usize::from(x339.is_null());
                refuse(
                    matched != 1,
                    at340,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x339.is_array()), at340, "not array")?;
                for (i, x341) in x339.as_array().into_iter().flatten().enumerate() {
                    let at342 = &At::Index(at340, i);
                    check_internal_operation_child(x341, at342)?;
                }
            }
            "result" => {
                refuse(
                    !(x339.is_object() || x339.is_null()),
                    at340,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x339, at340).is_ok())
                    + usize::from(x339.is_null());
                refuse(
                    matched != 1,
                    at340,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x339) || x339.is_null()),
                    at340,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x339)), at340, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x339)), at340, "not integer")?;
            }
            _ => {
                return at340.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k343, x344) in v.as_object().into_iter().flatten() {
        let at345 = &At::Key(at, k343);
        match k343.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x344) || x344.is_null()),
                    at345,
                    "not integer or null",
                )?;
                refuse(below(x344, 1), at345, "below 1")?;
                refuse(above(x344, 604800), at345, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x344, at345)?;
            }
            "auto_resume" => {
                refuse(!(x344.is_boolean()), at345, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x344, at345)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x344)), at345, "not integer")?;
                refuse(below(x344, 0), at345, "below 0")?;
                refuse(above(x344, 604800), at345, "above 604800")?;
            }
            _ => {
                return at345.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_local_only_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k346, x347) in v.as_object().into_iter().flatten() {
        let at348 = &At::Key(at, k346);
        match k346.as_str() {
            "kind" => {
                refuse(!(x347.is_string()), at348, "not string")?;
                refuse(
                    !(matches!(x347.as_str(), Some("local_only"))),
                    at348,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at348.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_manifest_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_mem_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "max_mib"), at, "missing field max_mib")?;
    for (k349, x350) in v.as_object().into_iter().flatten() {
        let at351 = &At::Key(at, k349);
        match k349.as_str() {
            "mode" => {
                check_mem_resize_mode(x350, at351)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x350)), at351, "not integer")?;
                refuse(below(x350, 1), at351, "below 1")?;
            }
            _ => {
                return at351.fail("unknown field");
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

fn check_memory_chain_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "document_digest"),
        at,
        "missing field document_digest",
    )?;
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "document_digest" => {
                check_manifest_digest(x353, at354)?;
            }
            _ => {
                return at354.fail("unknown field");
            }
        }
    }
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

fn check_migration_error(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "retryable"), at, "missing field retryable")?;
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "code" => {
                refuse(!(x356.is_string()), at357, "not string")?;
                refuse(
                    !(matches!(x356.as_str(), Some("migration_failed"))),
                    at357,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x356, at357)?;
            }
            "message" => {
                refuse(!(x356.is_string()), at357, "not string")?;
            }
            "retryable" => {
                refuse(!(x356.is_boolean()), at357, "not boolean")?;
            }
            _ => {
                return at357.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "reason" => {
                check_migration_reason(x359, at360)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x359, at360).is_ok())
                    + usize::from(x359.is_null());
                refuse(
                    matched != 1,
                    at360,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x359.is_string()), at360, "not string")?;
                refuse(
                    chars_above(x359, 4096),
                    at360,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at360.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "unmovable"
                    | "operation_in_flight"
                    | "not_running"
                    | "no_target"
                    | "stop_timeout"
                    | "store_unavailable"
                    | "target_failed"
                    | "source_failed"
                    | "aborted"
                    | "sandbox_ended"
                    | "deadline"
                    | "not_converging"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_migration_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "target_node_id"),
        at,
        "missing field target_node_id",
    )?;
    refuse(
        missing(v, "source_node_id"),
        at,
        "missing field source_node_id",
    )?;
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x362, at363)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x362, at363).is_ok()) + usize::from(x362.is_null());
                refuse(
                    matched != 1,
                    at363,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x362, at363).is_ok()) + usize::from(x362.is_null());
                refuse(
                    matched != 1,
                    at363,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x362, at363)?;
            }
            _ => {
                return at363.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_step(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("queued" | "restoring" | "done"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_migration_stop_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_migration_stop_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_migration_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source_ms"), at, "missing field source_ms")?;
    refuse(
        missing(v, "after_commit_ms"),
        at,
        "missing field after_commit_ms",
    )?;
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x365, at366).is_ok())
                    + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x365, at366).is_ok())
                    + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at366.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_view(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "status"), at, "missing field status")?;
    refuse(missing(v, "step"), at, "missing field step")?;
    refuse(
        missing(v, "source_node_id"),
        at,
        "missing field source_node_id",
    )?;
    refuse(
        missing(v, "target_node_id"),
        at,
        "missing field target_node_id",
    )?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "stop"), at, "missing field stop")?;
    refuse(missing(v, "started_at"), at, "missing field started_at")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "migration_id" => {
                check_operation_id(x368, at369)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x368, at369)?;
            }
            "status" => {
                check_operation_status(x368, at369)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x368, at369).is_ok()) + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x368, at369).is_ok()) + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
            }
            _ => {
                return at369.fail("unknown field");
            }
        }
    }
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
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "run_id" => {
                refuse(!(x371.is_string()), at372, "not string")?;
                refuse(!fits(&RE_4, x371), at372, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x371.is_string()), at372, "not string")?;
                refuse(!fits(&RE_4, x371), at372, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x371, at372)?;
            }
            "active_digest" => {
                check_manifest_digest(x371, at372)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
            }
            "failure" => {
                refuse(!(x371.is_string()), at372, "not string")?;
                refuse(
                    chars_above(x371, 4096),
                    at372,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at372.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_capability(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "egress_connect_v4"),
        at,
        "missing field egress_connect_v4",
    )?;
    refuse(
        missing(v, "egress_connect_v6"),
        at,
        "missing field egress_connect_v6",
    )?;
    refuse(missing(v, "nat64"), at, "missing field nat64")?;
    refuse(
        missing(v, "native_guest_families"),
        at,
        "missing field native_guest_families",
    )?;
    refuse(missing(v, "dns"), at, "missing field dns")?;
    refuse(missing(v, "mtu"), at, "missing field mtu")?;
    refuse(
        missing(v, "probe_generation"),
        at,
        "missing field probe_generation",
    )?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    refuse(missing(v, "valid_until"), at, "missing field valid_until")?;
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "egress_connect_v4" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x374.is_array()), at375, "not array")?;
                refuse(!unique(x374), at375, "items repeat")?;
                for (i, x376) in x374.as_array().into_iter().flatten().enumerate() {
                    let at377 = &At::Index(at375, i);
                    refuse(!(x376.is_string()), at377, "not string")?;
                    refuse(
                        !(matches!(x376.as_str(), Some("ipv4" | "ipv6"))),
                        at377,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x374.is_boolean()), at375, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 576), at375, "below 576")?;
                refuse(above(x374, 65535), at375, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
            }
            _ => {
                return at375.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k378, x379) in v.as_object().into_iter().flatten() {
        let at380 = &At::Key(at, k378);
        match k378.as_str() {
            "servers" => {
                refuse(!(x379.is_array()), at380, "not array")?;
                refuse(items_below(x379, 1), at380, "fewer than 1 items")?;
                refuse(items_above(x379, 3), at380, "more than 3 items")?;
                refuse(!unique(x379), at380, "items repeat")?;
                for (i, x381) in x379.as_array().into_iter().flatten().enumerate() {
                    let at382 = &At::Index(at380, i);
                    check_network_dns_server(x381, at382)?;
                }
            }
            _ => {
                return at380.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k383, x384) in v.as_object().into_iter().flatten() {
        let at385 = &At::Key(at, k383);
        match k383.as_str() {
            "address" => {
                refuse(!(x384.is_string()), at385, "not string")?;
                refuse(chars_below(x384, 2), at385, "shorter than 2 characters")?;
                refuse(chars_above(x384, 45), at385, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x384)), at385, "not integer")?;
                refuse(below(x384, 1), at385, "below 1")?;
                refuse(above(x384, 65535), at385, "above 65535")?;
            }
            _ => {
                return at385.fail("unknown field");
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
    for (k386, x387) in v.as_object().into_iter().flatten() {
        let at388 = &At::Key(at, k386);
        match k386.as_str() {
            "egress_mode" => {
                check_egress_mode(x387, at388)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
                refuse(below(x387, 1), at388, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x387, at388)?;
            }
            "policy" => {
                check_network_policy_selection(x387, at388)?;
            }
            "dns" => {
                check_network_dns(x387, at388)?;
            }
            _ => {
                return at388.fail("unknown field");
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
    for (k389, x390) in v.as_object().into_iter().flatten() {
        let at391 = &At::Key(at, k389);
        match k389.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x390, at391)?;
            }
            "rules" => {
                refuse(!(x390.is_array()), at391, "not array")?;
                refuse(items_below(x390, 1), at391, "fewer than 1 items")?;
                refuse(items_above(x390, 1024), at391, "more than 1024 items")?;
                for (i, x392) in x390.as_array().into_iter().flatten().enumerate() {
                    let at393 = &At::Index(at391, i);
                    check_network_policy_rule(x392, at393)?;
                }
            }
            _ => {
                return at391.fail("unknown field");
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

fn check_network_policy_binding(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "mandatory_epoch"),
        at,
        "missing field mandatory_epoch",
    )?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k394, x395) in v.as_object().into_iter().flatten() {
        let at396 = &At::Key(at, k394);
        match k394.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x395)), at396, "not integer")?;
                refuse(below(x395, 0), at396, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x395, at396)?;
            }
            "restrictions" => {
                refuse(!(x395.is_array()), at396, "not array")?;
                refuse(items_above(x395, 16), at396, "more than 16 items")?;
                refuse(!unique(x395), at396, "items repeat")?;
                for (i, x397) in x395.as_array().into_iter().flatten().enumerate() {
                    let at398 = &At::Index(at396, i);
                    check_network_policy_pin(x397, at398)?;
                }
            }
            "grants" => {
                refuse(!(x395.is_array()), at396, "not array")?;
                refuse(items_above(x395, 16), at396, "more than 16 items")?;
                refuse(!unique(x395), at396, "items repeat")?;
                for (i, x399) in x395.as_array().into_iter().flatten().enumerate() {
                    let at400 = &At::Index(at396, i);
                    check_network_policy_pin(x399, at400)?;
                }
            }
            "inline_digest" => {
                refuse(!(x395.is_string()), at396, "not string")?;
                refuse(
                    !fits(&RE_3, x395),
                    at396,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at396.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k401, x402) in v.as_object().into_iter().flatten() {
        let at403 = &At::Key(at, k401);
        match k401.as_str() {
            "tenant_id" => {
                check_tenant_id(x402, at403)?;
            }
            "digest" => {
                check_manifest_digest(x402, at403)?;
            }
            _ => {
                return at403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_cursor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "after"), at, "missing field after")?;
    refuse(missing(v, "watermark"), at, "missing field watermark")?;
    for (k404, x405) in v.as_object().into_iter().flatten() {
        let at406 = &At::Key(at, k404);
        match k404.as_str() {
            "tenant_id" => {
                check_tenant_id(x405, at406)?;
            }
            "epoch" => {
                refuse(!(x405.is_string()), at406, "not string")?;
                refuse(!fits(&RE_4, x405), at406, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x405, at406)?;
            }
            "after" => {
                refuse(!(is_integer(x405)), at406, "not integer")?;
                refuse(below(x405, 0), at406, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x405)), at406, "not integer")?;
                refuse(below(x405, 0), at406, "below 0")?;
            }
            _ => {
                return at406.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k407, x408) in v.as_object().into_iter().flatten() {
        let at409 = &At::Key(at, k407);
        match k407.as_str() {
            "allow" => {
                check_network_policy_allow(x408, at409)?;
            }
            "deny" => {
                refuse(!(x408.is_array()), at409, "not array")?;
                refuse(items_above(x408, 1024), at409, "more than 1024 items")?;
                for (i, x410) in x408.as_array().into_iter().flatten().enumerate() {
                    let at411 = &At::Index(at409, i);
                    check_network_policy_rule(x410, at411)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x408, at409)?;
            }
            _ => {
                return at409.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_7, v),
        at,
        "does not match ^[a-z][a-z0-9_-]{0,63}$",
    )?;
    Ok(())
}

fn check_network_policy_metadata(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(
        missing(v, "content_digest"),
        at,
        "missing field content_digest",
    )?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(
        missing(v, "catalog_epoch"),
        at,
        "missing field catalog_epoch",
    )?;
    for (k412, x413) in v.as_object().into_iter().flatten() {
        let at414 = &At::Key(at, k412);
        match k412.as_str() {
            "tenant_id" => {
                check_tenant_id(x413, at414)?;
            }
            "reference" => {
                check_network_policy_reference(x413, at414)?;
            }
            "content_digest" => {
                refuse(!(x413.is_string()), at414, "not string")?;
                refuse(
                    !fits(&RE_3, x413),
                    at414,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x413, at414)?;
            }
            "revision" => {
                refuse(!(is_integer(x413)), at414, "not integer")?;
                refuse(below(x413, 1), at414, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x413.is_string()), at414, "not string")?;
                refuse(!fits(&RE_4, x413), at414, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at414.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_pin(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(
        missing(v, "content_digest"),
        at,
        "missing field content_digest",
    )?;
    for (k415, x416) in v.as_object().into_iter().flatten() {
        let at417 = &At::Key(at, k415);
        match k415.as_str() {
            "reference" => {
                check_network_policy_reference(x416, at417)?;
            }
            "content_digest" => {
                refuse(!(x416.is_string()), at417, "not string")?;
                refuse(
                    !fits(&RE_3, x416),
                    at417,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at417.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k418, x419) in v.as_object().into_iter().flatten() {
        let at420 = &At::Key(at, k418);
        match k418.as_str() {
            "first" => {
                refuse(!(is_integer(x419)), at420, "not integer")?;
                refuse(below(x419, 1), at420, "below 1")?;
                refuse(above(x419, 65535), at420, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x419)), at420, "not integer")?;
                refuse(below(x419, 1), at420, "below 1")?;
                refuse(above(x419, 65535), at420, "above 65535")?;
            }
            _ => {
                return at420.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k421, x422) in v.as_object().into_iter().flatten() {
        let at423 = &At::Key(at, k421);
        match k421.as_str() {
            "metadata" => {
                check_network_policy_metadata(x422, at423)?;
            }
            "document" => {
                check_network_policy_document(x422, at423)?;
            }
            _ => {
                return at423.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k424, x425) in v.as_object().into_iter().flatten() {
        let at426 = &At::Key(at, k424);
        match k424.as_str() {
            "policy_id" => {
                check_network_policy_id(x425, at426)?;
            }
            "version" => {
                check_network_policy_version(x425, at426)?;
            }
            _ => {
                return at426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k427, x428) in v.as_object().into_iter().flatten() {
        let at429 = &At::Key(at, k427);
        match k427.as_str() {
            "domains" => {
                refuse(!(x428.is_array()), at429, "not array")?;
                refuse(items_below(x428, 1), at429, "fewer than 1 items")?;
                refuse(items_above(x428, 16384), at429, "more than 16384 items")?;
                for (i, x430) in x428.as_array().into_iter().flatten().enumerate() {
                    let at431 = &At::Index(at429, i);
                    refuse(!(x430.is_string()), at431, "not string")?;
                    refuse(chars_below(x430, 1), at431, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x430, 1024),
                        at431,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x428.is_array()), at429, "not array")?;
                refuse(items_below(x428, 1), at429, "fewer than 1 items")?;
                refuse(items_above(x428, 16384), at429, "more than 16384 items")?;
                for (i, x432) in x428.as_array().into_iter().flatten().enumerate() {
                    let at433 = &At::Index(at429, i);
                    refuse(!(x432.is_string()), at433, "not string")?;
                    refuse(chars_below(x432, 1), at433, "shorter than 1 characters")?;
                    refuse(chars_above(x432, 64), at433, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x428, at429)?;
            }
            "ports" => {
                refuse(!(x428.is_array()), at429, "not array")?;
                refuse(items_below(x428, 1), at429, "fewer than 1 items")?;
                refuse(items_above(x428, 1024), at429, "more than 1024 items")?;
                for (i, x434) in x428.as_array().into_iter().flatten().enumerate() {
                    let at435 = &At::Index(at429, i);
                    check_network_policy_port_range(x434, at435)?;
                }
            }
            _ => {
                return at429.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k436, x437) in v.as_object().into_iter().flatten() {
        let at438 = &At::Key(at, k436);
        match k436.as_str() {
            "restrictions" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                refuse(items_above(x437, 16), at438, "more than 16 items")?;
                refuse(!unique(x437), at438, "items repeat")?;
                for (i, x439) in x437.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at438, i);
                    check_network_policy_reference(x439, at440)?;
                }
            }
            "grants" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                refuse(items_above(x437, 16), at438, "more than 16 items")?;
                refuse(!unique(x437), at438, "items repeat")?;
                for (i, x441) in x437.as_array().into_iter().flatten().enumerate() {
                    let at442 = &At::Index(at438, i);
                    check_network_policy_reference(x441, at442)?;
                }
            }
            "inline" => {
                check_network_policy_document(x437, at438)?;
            }
            _ => {
                return at438.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_sync_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("baseline" | "changes"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_sync_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k443, x444) in v.as_object().into_iter().flatten() {
        let at445 = &At::Key(at, k443);
        match k443.as_str() {
            "tenant_id" => {
                check_tenant_id(x444, at445)?;
            }
            "cursor" => {
                check_network_policy_cursor(x444, at445)?;
            }
            "limit" => {
                refuse(!(is_integer(x444)), at445, "not integer")?;
                refuse(below(x444, 1), at445, "below 1")?;
                refuse(above(x444, 128), at445, "above 128")?;
            }
            "required" => {
                refuse(!(x444.is_array()), at445, "not array")?;
                refuse(items_above(x444, 16), at445, "more than 16 items")?;
                for (i, x446) in x444.as_array().into_iter().flatten().enumerate() {
                    let at447 = &At::Index(at445, i);
                    check_network_policy_reference(x446, at447)?;
                }
            }
            _ => {
                return at445.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_sync_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cursor"), at, "missing field cursor")?;
    refuse(missing(v, "has_more"), at, "missing field has_more")?;
    refuse(missing(v, "reset"), at, "missing field reset")?;
    refuse(missing(v, "changes"), at, "missing field changes")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k448, x449) in v.as_object().into_iter().flatten() {
        let at450 = &At::Key(at, k448);
        match k448.as_str() {
            "cursor" => {
                check_network_policy_cursor(x449, at450)?;
            }
            "has_more" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "reset" => {
                refuse(!(x449.is_boolean()), at450, "not boolean")?;
            }
            "changes" => {
                refuse(!(x449.is_array()), at450, "not array")?;
                refuse(items_above(x449, 128), at450, "more than 128 items")?;
                for (i, x451) in x449.as_array().into_iter().flatten().enumerate() {
                    let at452 = &At::Index(at450, i);
                    check_network_policy_metadata(x451, at452)?;
                }
            }
            "required" => {
                refuse(!(x449.is_array()), at450, "not array")?;
                refuse(items_above(x449, 16), at450, "more than 16 items")?;
                for (i, x453) in x449.as_array().into_iter().flatten().enumerate() {
                    let at454 = &At::Index(at450, i);
                    check_network_policy_record(x453, at454)?;
                }
            }
            _ => {
                return at450.fail("unknown field");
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

fn check_node_anchor_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(
        missing(v, "last_contact_at"),
        at,
        "missing field last_contact_at",
    )?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "reap_fence"), at, "missing field reap_fence")?;
    for (k455, x456) in v.as_object().into_iter().flatten() {
        let at457 = &At::Key(at, k455);
        match k455.as_str() {
            "instance" => {
                check_node_instance_key(x456, at457)?;
            }
            "probe" => {
                check_node_probe(x456, at457)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x456)), at457, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x456.is_string()), at457, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x456)), at457, "not integer")?;
                refuse(below(x456, 1), at457, "below 1")?;
            }
            _ => {
                return at457.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_hold_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "held"), at, "missing field held")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k458, x459) in v.as_object().into_iter().flatten() {
        let at460 = &At::Key(at, k458);
        match k458.as_str() {
            "migration_id" => {
                check_operation_id(x459, at460)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x459, at460)?;
            }
            "tenancy" => {
                check_tenancy(x459, at460)?;
            }
            "held" => {
                check_held_artifact_descriptor(x459, at460)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x459)), at460, "not integer")?;
                refuse(below(x459, 0), at460, "below 0")?;
            }
            _ => {
                return at460.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "already_held"), at, "missing field already_held")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "artifact_id" => {
                check_artifact_id(x462, at463)?;
            }
            "already_held" => {
                refuse(!(x462.is_boolean()), at463, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 0), at463, "below 0")?;
            }
            "bytes" => {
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

fn check_node_artifact_prefetch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k464, x465) in v.as_object().into_iter().flatten() {
        let at466 = &At::Key(at, k464);
        match k464.as_str() {
            "migration_id" => {
                check_operation_id(x465, at466)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x465, at466)?;
            }
            "memory_chain" => {
                check_blob_digest(x465, at466)?;
            }
            "holders" => {
                refuse(!(x465.is_array()), at466, "not array")?;
                refuse(items_below(x465, 1), at466, "fewer than 1 items")?;
                refuse(items_above(x465, 16), at466, "more than 16 items")?;
                for (i, x467) in x465.as_array().into_iter().flatten().enumerate() {
                    let at468 = &At::Index(at466, i);
                    check_peer_holder(x467, at468)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x465)), at466, "not integer")?;
                refuse(below(x465, 0), at466, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x465, at466)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x465, at466)?;
            }
            _ => {
                return at466.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_prefetch_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    refuse(
        missing(v, "fetched_bytes"),
        at,
        "missing field fetched_bytes",
    )?;
    for (k469, x470) in v.as_object().into_iter().flatten() {
        let at471 = &At::Key(at, k469);
        match k469.as_str() {
            "objects" => {
                refuse(!(is_integer(x470)), at471, "not integer")?;
                refuse(below(x470, 0), at471, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x470)), at471, "not integer")?;
                refuse(below(x470, 0), at471, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x470)), at471, "not integer")?;
                refuse(below(x470, 0), at471, "below 0")?;
            }
            _ => {
                return at471.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k472, x473) in v.as_object().into_iter().flatten() {
        let at474 = &At::Key(at, k472);
        match k472.as_str() {
            "tenant_id" => {
                check_tenant_id(x473, at474)?;
            }
            _ => {
                return at474.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k475, x476) in v.as_object().into_iter().flatten() {
        let at477 = &At::Key(at, k475);
        match k475.as_str() {
            "artifact_id" => {
                check_artifact_id(x476, at477)?;
            }
            "dropped" => {
                refuse(!(x476.is_boolean()), at477, "not boolean")?;
            }
            _ => {
                return at477.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_backend(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("firecracker" | "cloud-hv" | "simulated"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_boot_configured(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "kind" => {
                refuse(!(x479.is_string()), at480, "not string")?;
                refuse(
                    !(matches!(x479.as_str(), Some("boot_configured"))),
                    at480,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x479.is_string()), at480, "not string")?;
                refuse(chars_below(x479, 1), at480, "shorter than 1 characters")?;
                refuse(chars_above(x479, 256), at480, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x479, at480)?;
            }
            "mounts" => {
                refuse(!(x479.is_array()), at480, "not array")?;
                refuse(items_above(x479, 64), at480, "more than 64 items")?;
                for (i, x481) in x479.as_array().into_iter().flatten().enumerate() {
                    let at482 = &At::Index(at480, i);
                    check_node_mount_declaration(x481, at482)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x479, at480)?;
            }
            "toolkit_mounts" => {
                refuse(!(x479.is_array()), at480, "not array")?;
                refuse(items_above(x479, 8), at480, "more than 8 items")?;
                for (i, x483) in x479.as_array().into_iter().flatten().enumerate() {
                    let at484 = &At::Index(at480, i);
                    check_node_toolkit_mount(x483, at484)?;
                }
            }
            "export_path" => {
                refuse(!(x479.is_string()), at480, "not string")?;
                refuse(chars_below(x479, 2), at480, "shorter than 2 characters")?;
                refuse(
                    chars_above(x479, 4096),
                    at480,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x479, at480)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 1), at480, "below 1")?;
                refuse(above(x479, 32), at480, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x479, at480)?;
            }
            _ => {
                return at480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_marks(v: &Value, at: &At<'_>) -> R {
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
    for (k485, x486) in v.as_object().into_iter().flatten() {
        let at487 = &At::Key(at, k485);
        match k485.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x486)), at487, "not integer")?;
                refuse(below(x486, 0), at487, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x486)), at487, "not integer")?;
                refuse(below(x486, 0), at487, "below 0")?;
            }
            _ => {
                return at487.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k488, x489) in v.as_object().into_iter().flatten() {
        let at490 = &At::Key(at, k488);
        match k488.as_str() {
            "kind" => {
                refuse(!(x489.is_string()), at490, "not string")?;
                refuse(
                    !(matches!(x489.as_str(), Some("boot_registered"))),
                    at490,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x489, at490)?;
            }
            "application" => {
                check_template_start(x489, at490)?;
            }
            "mounts" => {
                refuse(!(x489.is_array()), at490, "not array")?;
                refuse(items_above(x489, 64), at490, "more than 64 items")?;
                for (i, x491) in x489.as_array().into_iter().flatten().enumerate() {
                    let at492 = &At::Index(at490, i);
                    check_node_mount_declaration(x491, at492)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x489, at490)?;
            }
            "toolkit_mounts" => {
                refuse(!(x489.is_array()), at490, "not array")?;
                refuse(items_above(x489, 8), at490, "more than 8 items")?;
                for (i, x493) in x489.as_array().into_iter().flatten().enumerate() {
                    let at494 = &At::Index(at490, i);
                    check_node_toolkit_mount(x493, at494)?;
                }
            }
            "export_path" => {
                refuse(!(x489.is_string()), at490, "not string")?;
                refuse(chars_below(x489, 2), at490, "shorter than 2 characters")?;
                refuse(
                    chars_above(x489, 4096),
                    at490,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x489.is_array()), at490, "not array")?;
                refuse(items_above(x489, 16), at490, "more than 16 items")?;
                for (i, x495) in x489.as_array().into_iter().flatten().enumerate() {
                    let at496 = &At::Index(at490, i);
                    refuse(!(x495.is_string()), at496, "not string")?;
                    refuse(chars_below(x495, 2), at496, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x495, 4096),
                        at496,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x489, at490)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x489)), at490, "not integer")?;
                refuse(below(x489, 1), at490, "below 1")?;
                refuse(above(x489, 32), at490, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x489, at490)?;
            }
            _ => {
                return at490.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k497, x498) in v.as_object().into_iter().flatten() {
        let at499 = &At::Key(at, k497);
        match k497.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x498, at499)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x498, at499).is_ok())
                    + usize::from(x498.is_null());
                refuse(
                    matched != 1,
                    at499,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at499.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ended" | "ready"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_cancel_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k500, x501) in v.as_object().into_iter().flatten() {
        let at502 = &At::Key(at, k500);
        match k500.as_str() {
            "instance_uid" => {
                refuse(!(x501.is_string()), at502, "not string")?;
                refuse(!fits(&RE_4, x501), at502, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at502.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_checkpoint_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "parent"), at, "missing field parent")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k503, x504) in v.as_object().into_iter().flatten() {
        let at505 = &At::Key(at, k503);
        match k503.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x504, at505)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x504, at505).is_ok())
                    + usize::from(x504.is_null());
                refuse(
                    matched != 1,
                    at505,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x504, at505)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x504, at505).is_ok())
                    + usize::from(x504.is_null());
                refuse(
                    matched != 1,
                    at505,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x504, at505)?;
            }
            _ => {
                return at505.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_checkpoint_parent_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running" | "stopped" | "indeterminate"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_checkpoint_snapshot_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("not_created" | "created" | "indeterminate")
        )),
        at,
        "not a value of the enumeration",
    )?;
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
    for (k506, x507) in v.as_object().into_iter().flatten() {
        let at508 = &At::Key(at, k506);
        match k506.as_str() {
            "restore_format" => {
                check_restore_format(x507, at508)?;
            }
            "cpu_template" => {
                refuse(!(x507.is_string()), at508, "not string")?;
                refuse(chars_below(x507, 1), at508, "shorter than 1 characters")?;
            }
            _ => {
                return at508.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k509, x510) in v.as_object().into_iter().flatten() {
        let at511 = &At::Key(at, k509);
        match k509.as_str() {
            "mode" => {
                check_condemnation_mode(x510, at511)?;
            }
            "candidates" => {
                refuse(!(x510.is_array()), at511, "not array")?;
                refuse(items_above(x510, 50000), at511, "more than 50000 items")?;
                for (i, x512) in x510.as_array().into_iter().flatten().enumerate() {
                    let at513 = &At::Index(at511, i);
                    check_condemned_object(x512, at513)?;
                }
            }
            _ => {
                return at511.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k514, x515) in v.as_object().into_iter().flatten() {
        let at516 = &At::Key(at, k514);
        match k514.as_str() {
            "instance" => {
                check_node_instance_key(x515, at516)?;
            }
            "claimed" => {
                refuse(!(x515.is_array()), at516, "not array")?;
                refuse(!unique(x515), at516, "items repeat")?;
                for (i, x517) in x515.as_array().into_iter().flatten().enumerate() {
                    let at518 = &At::Index(at516, i);
                    check_origin_object_key(x517, at518)?;
                }
            }
            _ => {
                return at516.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k519, x520) in v.as_object().into_iter().flatten() {
        let at521 = &At::Key(at, k519);
        match k519.as_str() {
            "instance" => {
                check_node_instance_key(x520, at521)?;
            }
            "cell_id" => {
                refuse(!(x520.is_string()), at521, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x520)), at521, "not integer")?;
                refuse(below(x520, 1), at521, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x520)), at521, "not integer")?;
            }
            _ => {
                return at521.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cpu_label(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vendor"), at, "missing field vendor")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "model"), at, "missing field model")?;
    refuse(
        missing(v, "current_template"),
        at,
        "missing field current_template",
    )?;
    refuse(
        missing(v, "qualified_templates"),
        at,
        "missing field qualified_templates",
    )?;
    for (k522, x523) in v.as_object().into_iter().flatten() {
        let at524 = &At::Key(at, k522);
        match k522.as_str() {
            "vendor" => {
                refuse(!(x523.is_string()), at524, "not string")?;
            }
            "family" => {
                refuse(!(x523.is_string()), at524, "not string")?;
            }
            "model" => {
                refuse(!(x523.is_string()), at524, "not string")?;
            }
            "meltdown" => {
                refuse(!(x523.is_string()), at524, "not string")?;
                refuse(chars_below(x523, 1), at524, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x523.is_string()), at524, "not string")?;
                refuse(chars_below(x523, 1), at524, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x523.is_array()), at524, "not array")?;
                refuse(items_above(x523, 32), at524, "more than 32 items")?;
                refuse(!unique(x523), at524, "items repeat")?;
                for (i, x525) in x523.as_array().into_iter().flatten().enumerate() {
                    let at526 = &At::Index(at524, i);
                    refuse(!(x525.is_string()), at526, "not string")?;
                    refuse(chars_below(x525, 1), at526, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at524.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_create_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ready" | "rejected"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "workload"), at, "missing field workload")?;
    for (k527, x528) in v.as_object().into_iter().flatten() {
        let at529 = &At::Key(at, k527);
        match k527.as_str() {
            "request_id" => {
                refuse(!(x528.is_string()), at529, "not string")?;
                refuse(!fits(&RE_4, x528), at529, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x528, at529)?;
            }
            "resources" => {
                check_resource_request(x528, at529)?;
            }
            "workload" => {
                check_node_workload(x528, at529)?;
            }
            "not_after" => {
                refuse(!(is_integer(x528)), at529, "not integer")?;
                refuse(below(x528, 0), at529, "below 0")?;
            }
            _ => {
                return at529.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_create_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "boot"), at, "missing field boot")?;
    refuse(missing(v, "timing"), at, "missing field timing")?;
    refuse(missing(v, "served_from"), at, "missing field served_from")?;
    for (k530, x531) in v.as_object().into_iter().flatten() {
        let at532 = &At::Key(at, k530);
        match k530.as_str() {
            "outcome" => {
                check_node_create_outcome(x531, at532)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x531, at532).is_ok())
                    + usize::from(x531.is_null());
                refuse(
                    matched != 1,
                    at532,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x531, at532).is_ok())
                    + usize::from(x531.is_null());
                refuse(
                    matched != 1,
                    at532,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x531, at532).is_ok())
                    + usize::from(x531.is_null());
                refuse(
                    matched != 1,
                    at532,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x531, at532).is_ok())
                    + usize::from(x531.is_null());
                refuse(
                    matched != 1,
                    at532,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x531, at532).is_ok())
                    + usize::from(x531.is_null());
                refuse(
                    matched != 1,
                    at532,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at532.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_create_timing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "preflight_us"), at, "missing field preflight_us")?;
    refuse(
        missing(v, "creating_commit_us"),
        at,
        "missing field creating_commit_us",
    )?;
    refuse(missing(v, "validate_us"), at, "missing field validate_us")?;
    refuse(missing(v, "vm_start_us"), at, "missing field vm_start_us")?;
    refuse(
        missing(v, "agent_connect_us"),
        at,
        "missing field agent_connect_us",
    )?;
    refuse(
        missing(v, "agent_handshake_us"),
        at,
        "missing field agent_handshake_us",
    )?;
    refuse(
        missing(v, "fs_device_wait_us"),
        at,
        "missing field fs_device_wait_us",
    )?;
    refuse(
        missing(v, "fs_mount_probe_us"),
        at,
        "missing field fs_mount_probe_us",
    )?;
    refuse(
        missing(v, "agent_ready_us"),
        at,
        "missing field agent_ready_us",
    )?;
    refuse(
        missing(v, "running_commit_us"),
        at,
        "missing field running_commit_us",
    )?;
    refuse(missing(v, "total_us"), at, "missing field total_us")?;
    for (k533, x534) in v.as_object().into_iter().flatten() {
        let at535 = &At::Key(at, k533);
        match k533.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 0), at535, "below 0")?;
            }
            _ => {
                return at535.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k536, x537) in v.as_object().into_iter().flatten() {
        let at538 = &At::Key(at, k536);
        match k536.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x537, at538)?;
            }
            _ => {
                return at538.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("discarded" | "already_ended" | "stale"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_discard_run_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k539, x540) in v.as_object().into_iter().flatten() {
        let at541 = &At::Key(at, k539);
        match k539.as_str() {
            "instance_uid" => {
                refuse(!(x540.is_string()), at541, "not string")?;
                refuse(!fits(&RE_4, x540), at541, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x540, at541)?;
            }
            "execution_id" => {
                check_execution_id(x540, at541)?;
            }
            _ => {
                return at541.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_effective_network(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "policy_digest"),
        at,
        "missing field policy_digest",
    )?;
    refuse(
        missing(v, "required_capabilities"),
        at,
        "missing field required_capabilities",
    )?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    refuse(missing(v, "inspection"), at, "missing field inspection")?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    refuse(
        missing(v, "binding_revision"),
        at,
        "missing field binding_revision",
    )?;
    for (k542, x543) in v.as_object().into_iter().flatten() {
        let at544 = &At::Key(at, k542);
        match k542.as_str() {
            "egress_mode" => {
                check_egress_mode(x543, at544)?;
            }
            "policy_digest" => {
                refuse(!(x543.is_string()), at544, "not string")?;
                refuse(
                    !fits(&RE_3, x543),
                    at544,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x543.is_array()), at544, "not array")?;
                refuse(!unique(x543), at544, "items repeat")?;
                for (i, x545) in x543.as_array().into_iter().flatten().enumerate() {
                    let at546 = &At::Index(at544, i);
                    check_node_network_requirement(x545, at546)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x543)), at544, "not integer")?;
                refuse(below(x543, 1), at544, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x543, at544)?;
            }
            "policy" => {
                check_network_policy_binding(x543, at544)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x543)), at544, "not integer")?;
                refuse(below(x543, 1), at544, "below 1")?;
            }
            "dns" => {
                check_network_dns(x543, at544)?;
            }
            _ => {
                return at544.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_export(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k547, x548) in v.as_object().into_iter().flatten() {
        let at549 = &At::Key(at, k547);
        match k547.as_str() {
            "toolkit" => {
                check_artifact_id(x548, at549)?;
            }
            "name" => {
                refuse(!(x548.is_string()), at549, "not string")?;
                refuse(
                    !fits(&RE_9, x548),
                    at549,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x548, at549)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x548)), at549, "not integer")?;
                refuse(below(x548, 1), at549, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x548)), at549, "not integer")?;
                refuse(below(x548, 0), at549, "below 0")?;
                refuse(above(x548, 23), at549, "above 23")?;
            }
            _ => {
                return at549.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_export_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k550, x551) in v.as_object().into_iter().flatten() {
        let at552 = &At::Key(at, k550);
        match k550.as_str() {
            "tenant_id" => {
                check_tenant_id(x551, at552)?;
            }
            "toolkit" => {
                check_artifact_id(x551, at552)?;
            }
            "name" => {
                refuse(!(x551.is_string()), at552, "not string")?;
                refuse(
                    !fits(&RE_9, x551),
                    at552,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x551, at552)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x551)), at552, "not integer")?;
                refuse(below(x551, 1), at552, "below 1")?;
            }
            "copy" => {
                refuse(!(x551.is_string()), at552, "not string")?;
                refuse(!fits(&RE_4, x551), at552, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at552.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_fork_source_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "fan_out"), at, "missing field fan_out")?;
    refuse(
        missing(v, "child_plan_digest"),
        at,
        "missing field child_plan_digest",
    )?;
    for (k553, x554) in v.as_object().into_iter().flatten() {
        let at555 = &At::Key(at, k553);
        match k553.as_str() {
            "mutation" => {
                check_node_mutation_request(x554, at555)?;
            }
            "artifact_id" => {
                check_artifact_id(x554, at555)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x554)), at555, "not integer")?;
                refuse(below(x554, 0), at555, "below 0")?;
                refuse(above(x554, 16), at555, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x554, at555)?;
            }
            "memory_compression" => {
                check_memory_compression(x554, at555)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x554)), at555, "not integer")?;
                refuse(below(x554, 100), at555, "below 100")?;
                refuse(above(x554, 600000), at555, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x554.is_boolean()), at555, "not boolean")?;
            }
            _ => {
                return at555.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_fork_source_sealed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "continuation"), at, "missing field continuation")?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    for (k556, x557) in v.as_object().into_iter().flatten() {
        let at558 = &At::Key(at, k556);
        match k556.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x557, at558)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x557, at558)?;
            }
            "execution_id" => {
                check_execution_id(x557, at558)?;
            }
            "continuation" => {
                check_parent_continuation(x557, at558)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x557, at558)?;
            }
            _ => {
                return at558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 63), at, "longer than 63 characters")?;
    refuse(
        !fits(&RE_10, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_node_image_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_node_inbound_hold_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(missing(v, "ceiling_secs"), at, "missing field ceiling_secs")?;
    for (k559, x560) in v.as_object().into_iter().flatten() {
        let at561 = &At::Key(at, k559);
        match k559.as_str() {
            "migration_id" => {
                check_operation_id(x560, at561)?;
            }
            "template_ref" => {
                refuse(!(x560.is_string()), at561, "not string")?;
                refuse(chars_below(x560, 1), at561, "shorter than 1 characters")?;
                refuse(chars_above(x560, 256), at561, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x560, at561)?;
            }
            "egress_mode" => {
                check_egress_mode(x560, at561)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 1), at561, "below 1")?;
                refuse(above(x560, 86400), at561, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x560.is_object()), at561, "not object")?;
                for (k562, x563) in x560.as_object().into_iter().flatten() {
                    let at564 = &At::Key(at561, k562);
                    refuse(!(is_integer(x563)), at564, "not integer")?;
                    refuse(below(x563, 1), at564, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x560.is_array()), at561, "not array")?;
                refuse(items_above(x560, 24), at561, "more than 24 items")?;
                for (i, x565) in x560.as_array().into_iter().flatten().enumerate() {
                    let at566 = &At::Index(at561, i);
                    check_pushed_toolkit(x565, at566)?;
                }
            }
            _ => {
                return at561.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k567, x568) in v.as_object().into_iter().flatten() {
        let at569 = &At::Key(at, k567);
        match k567.as_str() {
            "migration_id" => {
                check_operation_id(x568, at569)?;
            }
            "held_before" => {
                refuse(!(x568.is_boolean()), at569, "not boolean")?;
            }
            _ => {
                return at569.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k570, x571) in v.as_object().into_iter().flatten() {
        let at572 = &At::Key(at, k570);
        match k570.as_str() {
            "migration_id" => {
                check_operation_id(x571, at572)?;
            }
            _ => {
                return at572.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "released" => {
                refuse(!(x574.is_boolean()), at575, "not boolean")?;
            }
            _ => {
                return at575.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k576, x577) in v.as_object().into_iter().flatten() {
        let at578 = &At::Key(at, k576);
        match k576.as_str() {
            "node_id" => {
                check_node_id(x577, at578)?;
            }
            "instance_uid" => {
                check_instance_uid(x577, at578)?;
            }
            _ => {
                return at578.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "mutation" => {
                check_node_mutation_request(x580, at581)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x580, at581).is_ok())
                    + usize::from(x580.is_null());
                refuse(
                    matched != 1,
                    at581,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at581.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x583, at584)?;
            }
            "capture" => {
                check_node_live_fs_capture(x583, at584)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x583)), at584, "not integer")?;
                refuse(below(x583, 1), at584, "below 1")?;
                refuse(above(x583, 600000), at584, "above 600000")?;
            }
            _ => {
                return at584.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs_capture(v: &Value, at: &At<'_>) -> R {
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

fn check_node_live_fs_delivery(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("nfs"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_materialize_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ready" | "rejected" | "indeterminate"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_materialize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "slot"), at, "missing field slot")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k585, x586) in v.as_object().into_iter().flatten() {
        let at587 = &At::Key(at, k585);
        match k585.as_str() {
            "request_id" => {
                refuse(!(x586.is_string()), at587, "not string")?;
                refuse(!fits(&RE_4, x586), at587, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x586, at587)?;
            }
            "operation_id" => {
                check_operation_id(x586, at587)?;
            }
            "operation_digest" => {
                check_manifest_digest(x586, at587)?;
            }
            "slot" => {
                refuse(!(is_integer(x586)), at587, "not integer")?;
                refuse(below(x586, 0), at587, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x586, at587)?;
            }
            "tenant_id" => {
                check_tenant_id(x586, at587)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x586, at587)?;
            }
            "resources" => {
                check_resource_request(x586, at587)?;
            }
            "class" => {
                check_sandbox_class(x586, at587)?;
            }
            "limits" => {
                check_sandbox_limits(x586, at587)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x586, at587)?;
            }
            "network" => {
                check_node_network_input(x586, at587)?;
            }
            "labels" => {
                refuse(!(x586.is_object()), at587, "not object")?;
                for (k588, x589) in x586.as_object().into_iter().flatten() {
                    let at590 = &At::Key(at587, k588);
                    refuse(!(x589.is_string()), at590, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x586, at587)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x586, at587)?;
            }
            "archive_target" => {
                check_archive_target(x586, at587)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x586, at587)?;
            }
            _ => {
                return at587.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_materialize_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "slot"), at, "missing field slot")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k591, x592) in v.as_object().into_iter().flatten() {
        let at593 = &At::Key(at, k591);
        match k591.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x592, at593)?;
            }
            "slot" => {
                refuse(!(is_integer(x592)), at593, "not integer")?;
                refuse(below(x592, 0), at593, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x592, at593).is_ok())
                    + usize::from(x592.is_null());
                refuse(
                    matched != 1,
                    at593,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x592, at593).is_ok())
                    + usize::from(x592.is_null());
                refuse(
                    matched != 1,
                    at593,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at593.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_access(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("read_only" | "exclusive" | "shared_write"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_cache_lookups(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("all" | "positive"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_cache_preset(v: &Value, at: &At<'_>) -> R {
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

fn check_node_mount_dax(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    for (k594, x595) in v.as_object().into_iter().flatten() {
        let at596 = &At::Key(at, k594);
        match k594.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x595, at596)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x595)), at596, "not integer")?;
                refuse(below(x595, 2), at596, "below 2")?;
                refuse(above(x595, 1048576), at596, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x595.is_boolean()), at596, "not boolean")?;
            }
            _ => {
                return at596.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_dax_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("disabled" | "window"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_declaration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "snapshot_policy"),
        at,
        "missing field snapshot_policy",
    )?;
    for (k597, x598) in v.as_object().into_iter().flatten() {
        let at599 = &At::Key(at, k597);
        match k597.as_str() {
            "name" => {
                refuse(!(x598.is_string()), at599, "not string")?;
                refuse(chars_above(x598, 32), at599, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x598),
                    at599,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x598.is_string()), at599, "not string")?;
                refuse(chars_below(x598, 2), at599, "shorter than 2 characters")?;
                refuse(
                    chars_above(x598, 4096),
                    at599,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x598, at599)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x598, at599)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x598, at599)?;
            }
            "cache" => {
                refuse(!(x598.is_boolean()), at599, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x598)), at599, "not integer")?;
                refuse(below(x598, 1), at599, "below 1")?;
                refuse(above(x598, 3600), at599, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x598, at599)?;
            }
            _ => {
                return at599.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_device_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "dax"), at, "missing field dax")?;
    refuse(missing(v, "cache"), at, "missing field cache")?;
    refuse(
        missing(v, "request_queues"),
        at,
        "missing field request_queues",
    )?;
    refuse(missing(v, "queue_size"), at, "missing field queue_size")?;
    for (k600, x601) in v.as_object().into_iter().flatten() {
        let at602 = &At::Key(at, k600);
        match k600.as_str() {
            "dax" => {
                check_node_mount_dax(x601, at602)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x601, at602)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x601)), at602, "not integer")?;
                refuse(below(x601, 1), at602, "below 1")?;
                refuse(above(x601, 64), at602, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x601)), at602, "not integer")?;
                refuse(below(x601, 1), at602, "below 1")?;
                refuse(above(x601, 32768), at602, "above 32768")?;
            }
            _ => {
                return at602.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_ephemeral_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ext4" | "xfs"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_snapshot_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("excluded" | "read_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k603, x604) in v.as_object().into_iter().flatten() {
        let at605 = &At::Key(at, k603);
        match k603.as_str() {
            "kind" => {
                check_node_mount_source_kind(x604, at605)?;
            }
            "path" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(chars_below(x604, 1), at605, "shorter than 1 characters")?;
                refuse(
                    chars_above(x604, 4096),
                    at605,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(chars_below(x604, 1), at605, "shorter than 1 characters")?;
                refuse(chars_above(x604, 107), at605, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(chars_below(x604, 1), at605, "shorter than 1 characters")?;
                refuse(chars_above(x604, 512), at605, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(chars_above(x604, 64), at605, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x604),
                    at605,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(chars_below(x604, 1), at605, "shorter than 1 characters")?;
                refuse(chars_above(x604, 256), at605, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x604.is_object()), at605, "not object")?;
                for (k606, x607) in x604.as_object().into_iter().flatten() {
                    let at608 = &At::Key(at605, k606);
                    refuse(!(x607.is_string()), at608, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x604)), at605, "not integer")?;
                refuse(below(x604, 1), at605, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x604, at605)?;
            }
            "owner" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(
                    !fits(&RE_13, x604),
                    at605,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x604)), at605, "not integer")?;
                refuse(below(x604, 0), at605, "below 0")?;
                refuse(above(x604, 4095), at605, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x604, at605)?;
            }
            "subpath" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(chars_below(x604, 1), at605, "shorter than 1 characters")?;
                refuse(chars_above(x604, 512), at605, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x604.is_string()), at605, "not string")?;
                refuse(
                    !fits(&RE_8, x604),
                    at605,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at605.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_source_kind(v: &Value, at: &At<'_>) -> R {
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

fn check_node_mutation_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k609, x610) in v.as_object().into_iter().flatten() {
        let at611 = &At::Key(at, k609);
        match k609.as_str() {
            "request_id" => {
                refuse(!(x610.is_string()), at611, "not string")?;
                refuse(!fits(&RE_4, x610), at611, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x610, at611)?;
            }
            "operation_digest" => {
                check_manifest_digest(x610, at611)?;
            }
            "tenant_id" => {
                check_tenant_id(x610, at611)?;
            }
            _ => {
                return at611.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_authority(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "mandatory_epoch"),
        at,
        "missing field mandatory_epoch",
    )?;
    for (k612, x613) in v.as_object().into_iter().flatten() {
        let at614 = &At::Key(at, k612);
        match k612.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x613)), at614, "not integer")?;
                refuse(below(x613, 0), at614, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x613, at614)?;
            }
            _ => {
                return at614.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_input(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "required_capabilities"),
        at,
        "missing field required_capabilities",
    )?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    refuse(missing(v, "inspection"), at, "missing field inspection")?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    for (k615, x616) in v.as_object().into_iter().flatten() {
        let at617 = &At::Key(at, k615);
        match k615.as_str() {
            "egress_mode" => {
                check_egress_mode(x616, at617)?;
            }
            "required_capabilities" => {
                refuse(!(x616.is_array()), at617, "not array")?;
                refuse(!unique(x616), at617, "items repeat")?;
                for (i, x618) in x616.as_array().into_iter().flatten().enumerate() {
                    let at619 = &At::Index(at617, i);
                    check_node_network_requirement(x618, at619)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x616)), at617, "not integer")?;
                refuse(below(x616, 1), at617, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x616, at617)?;
            }
            "policy" => {
                check_network_policy_binding(x616, at617)?;
            }
            "inline" => {
                check_network_policy_document(x616, at617)?;
            }
            "dns" => {
                check_network_dns(x616, at617)?;
            }
            _ => {
                return at617.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k620, x621) in v.as_object().into_iter().flatten() {
        let at622 = &At::Key(at, k620);
        match k620.as_str() {
            "tenant_id" => {
                check_tenant_id(x621, at622)?;
            }
            "required" => {
                refuse(!(x621.is_array()), at622, "not array")?;
                refuse(items_above(x621, 16), at622, "more than 16 items")?;
                refuse(!unique(x621), at622, "items repeat")?;
                for (i, x623) in x621.as_array().into_iter().flatten().enumerate() {
                    let at624 = &At::Index(at622, i);
                    check_network_policy_reference(x623, at624)?;
                }
            }
            _ => {
                return at622.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_sync_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "catalog"), at, "missing field catalog")?;
    refuse(
        missing(v, "mandatory_epoch"),
        at,
        "missing field mandatory_epoch",
    )?;
    refuse(missing(v, "revoked"), at, "missing field revoked")?;
    for (k625, x626) in v.as_object().into_iter().flatten() {
        let at627 = &At::Key(at, k625);
        match k625.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x626, at627)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x626)), at627, "not integer")?;
                refuse(below(x626, 0), at627, "below 0")?;
            }
            "revoked" => {
                refuse(!(x626.is_boolean()), at627, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x626, at627)?;
            }
            _ => {
                return at627.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_requirement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "egress_connect_v4"
                    | "egress_connect_v6"
                    | "nat64"
                    | "dns"
                    | "native_ipv4"
                    | "native_ipv6"
                    | "native_udp"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_notice(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notice_id"), at, "missing field notice_id")?;
    refuse(missing(v, "notice"), at, "missing field notice")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k628, x629) in v.as_object().into_iter().flatten() {
        let at630 = &At::Key(at, k628);
        match k628.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x629)), at630, "not integer")?;
                refuse(below(x629, 1), at630, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x629, at630)?;
            }
            "created_at" => {
                refuse(!(is_integer(x629)), at630, "not integer")?;
            }
            _ => {
                return at630.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k631, x632) in v.as_object().into_iter().flatten() {
        let at633 = &At::Key(at, k631);
        match k631.as_str() {
            "notices" => {
                refuse(!(x632.is_array()), at633, "not array")?;
                refuse(items_below(x632, 1), at633, "fewer than 1 items")?;
                refuse(items_above(x632, 1024), at633, "more than 1024 items")?;
                for (i, x634) in x632.as_array().into_iter().flatten().enumerate() {
                    let at635 = &At::Index(at633, i);
                    check_node_notice_request(x634, at635)?;
                }
            }
            _ => {
                return at633.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("release_kept_copy" | "cancel_fork_child"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_notice_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k636, x637) in v.as_object().into_iter().flatten() {
        let at638 = &At::Key(at, k636);
        match k636.as_str() {
            "notices" => {
                refuse(!(x637.is_array()), at638, "not array")?;
                for (i, x639) in x637.as_array().into_iter().flatten().enumerate() {
                    let at640 = &At::Index(at638, i);
                    check_node_notice(x639, at640)?;
                }
            }
            _ => {
                return at638.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_node_notice_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "subject"), at, "missing field subject")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k641, x642) in v.as_object().into_iter().flatten() {
        let at643 = &At::Key(at, k641);
        match k641.as_str() {
            "kind" => {
                check_node_notice_kind(x642, at643)?;
            }
            "subject" => {
                refuse(!(x642.is_string()), at643, "not string")?;
                refuse(chars_below(x642, 1), at643, "shorter than 1 characters")?;
                refuse(chars_above(x642, 128), at643, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x642, at643)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x642, at643).is_ok())
                    + usize::from(x642.is_null());
                refuse(
                    matched != 1,
                    at643,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x642, at643)?;
            }
            _ => {
                return at643.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_operation_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "disposition_url"),
        at,
        "missing field disposition_url",
    )?;
    refuse(
        missing(v, "current_phase"),
        at,
        "missing field current_phase",
    )?;
    for (k644, x645) in v.as_object().into_iter().flatten() {
        let at646 = &At::Key(at, k644);
        match k644.as_str() {
            "operation_id" => {
                check_operation_id(x645, at646)?;
            }
            "disposition_url" => {
                refuse(!(x645.is_string()), at646, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x645, at646)?;
            }
            _ => {
                return at646.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_operation_disposition(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "disposition"), at, "missing field disposition")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "pause_sealed"), at, "missing field pause_sealed")?;
    refuse(
        missing(v, "fork_source_sealed"),
        at,
        "missing field fork_source_sealed",
    )?;
    refuse(
        missing(v, "checkpoint_failure"),
        at,
        "missing field checkpoint_failure",
    )?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(
        missing(v, "template_published"),
        at,
        "missing field template_published",
    )?;
    for (k647, x648) in v.as_object().into_iter().flatten() {
        let at649 = &At::Key(at, k647);
        match k647.as_str() {
            "operation_id" => {
                check_operation_id(x648, at649)?;
            }
            "disposition" => {
                check_disposition(x648, at649)?;
            }
            "phase" => {
                check_node_operation_phase(x648, at649)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x648, at649).is_ok())
                    + usize::from(x648.is_null());
                refuse(
                    matched != 1,
                    at649,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x648, at649).is_ok())
                    + usize::from(x648.is_null());
                refuse(
                    matched != 1,
                    at649,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x648, at649).is_ok())
                    + usize::from(x648.is_null());
                refuse(
                    matched != 1,
                    at649,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x648, at649).is_ok())
                    + usize::from(x648.is_null());
                refuse(
                    matched != 1,
                    at649,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x648, at649).is_ok())
                    + usize::from(x648.is_null());
                refuse(
                    matched != 1,
                    at649,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x648, at649).is_ok())
                    + usize::from(x648.is_null());
                refuse(
                    matched != 1,
                    at649,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x648)), at649, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x648, at649).is_ok())
                    + usize::from(x648.is_null());
                refuse(
                    matched != 1,
                    at649,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at649.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_operation_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("prepared" | "checkpointing" | "sealed" | "restoring" | "applied" | "failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_pause_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "retention"), at, "missing field retention")?;
    for (k650, x651) in v.as_object().into_iter().flatten() {
        let at652 = &At::Key(at, k650);
        match k650.as_str() {
            "mutation" => {
                check_node_mutation_request(x651, at652)?;
            }
            "kind" => {
                check_pause_kind(x651, at652)?;
            }
            "retention" => {
                check_pause_retention(x651, at652)?;
            }
            "reuse" => {
                check_snapshot_reuse(x651, at652)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x651)), at652, "not integer")?;
                refuse(below(x651, 1), at652, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x651, at652)?;
            }
            "memory_compression" => {
                check_memory_compression(x651, at652)?;
            }
            "handoff" => {
                check_handoff_plan(x651, at652)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x651)), at652, "not integer")?;
                refuse(below(x651, 100), at652, "below 100")?;
                refuse(above(x651, 600000), at652, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x651.is_boolean()), at652, "not boolean")?;
            }
            _ => {
                return at652.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_pause_sealed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "source_execution_id"),
        at,
        "missing field source_execution_id",
    )?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k653, x654) in v.as_object().into_iter().flatten() {
        let at655 = &At::Key(at, k653);
        match k653.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x654, at655)?;
            }
            "source_execution_id" => {
                check_execution_id(x654, at655)?;
            }
            "tenancy" => {
                check_tenancy(x654, at655)?;
            }
            "state" => {
                refuse(!(x654.is_string()), at655, "not string")?;
                refuse(
                    !(matches!(x654.as_str(), Some("paused_local_ready"))),
                    at655,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x654, at655)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x654, at655)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x654)), at655, "not integer")?;
            }
            _ => {
                return at655.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_peer_endpoint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "endpoint_id"), at, "missing field endpoint_id")?;
    refuse(
        missing(v, "direct_addresses"),
        at,
        "missing field direct_addresses",
    )?;
    for (k656, x657) in v.as_object().into_iter().flatten() {
        let at658 = &At::Key(at, k656);
        match k656.as_str() {
            "endpoint_id" => {
                refuse(!(x657.is_string()), at658, "not string")?;
                refuse(!fits(&RE_1, x657), at658, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x657.is_array()), at658, "not array")?;
                refuse(items_above(x657, 32), at658, "more than 32 items")?;
                for (i, x659) in x657.as_array().into_iter().flatten().enumerate() {
                    let at660 = &At::Index(at658, i);
                    refuse(!(x659.is_string()), at660, "not string")?;
                    refuse(chars_below(x659, 1), at660, "shorter than 1 characters")?;
                    refuse(chars_above(x659, 256), at660, "longer than 256 characters")?;
                }
            }
            _ => {
                return at658.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k661, x662) in v.as_object().into_iter().flatten() {
        let at663 = &At::Key(at, k661);
        match k661.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x662)), at663, "not integer")?;
            }
            "outcome" => {
                refuse(!(x662.is_string()), at663, "not string")?;
                refuse(
                    !(matches!(x662.as_str(), Some("unreachable"))),
                    at663,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at663.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k664, x665) in v.as_object().into_iter().flatten() {
        let at666 = &At::Key(at, k664);
        match k664.as_str() {
            "class" => {
                check_node_publication_failure_class(x665, at666)?;
            }
            "reason" => {
                refuse(!(x665.is_string()), at666, "not string")?;
            }
            _ => {
                return at666.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure_class(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("retryable" | "blocked" | "terminal"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_publication_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "local_checkpoint_sealed"
                    | "encoding"
                    | "encoded"
                    | "uploading"
                    | "published"
                    | "failed"
                    | "cancelled"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_publication_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k667, x668) in v.as_object().into_iter().flatten() {
        let at669 = &At::Key(at, k667);
        match k667.as_str() {
            "operation_id" => {
                check_operation_id(x668, at669)?;
            }
            "fence" => {
                refuse(!(is_integer(x668)), at669, "not integer")?;
                refuse(below(x668, 0), at669, "below 0")?;
            }
            "stale" => {
                refuse(!(x668.is_array()), at669, "not array")?;
                refuse(items_above(x668, 4096), at669, "more than 4096 items")?;
                for (i, x670) in x668.as_array().into_iter().flatten().enumerate() {
                    let at671 = &At::Index(at669, i);
                    check_origin_object_name(x670, at671)?;
                }
            }
            _ => {
                return at669.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(
        missing(v, "durable_location"),
        at,
        "missing field durable_location",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "object_count"), at, "missing field object_count")?;
    refuse(missing(v, "failure"), at, "missing field failure")?;
    for (k672, x673) in v.as_object().into_iter().flatten() {
        let at674 = &At::Key(at, k672);
        match k672.as_str() {
            "artifact_id" => {
                check_artifact_id(x673, at674)?;
            }
            "operation_id" => {
                check_operation_id(x673, at674)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x673, at674).is_ok())
                    + usize::from(x673.is_null());
                refuse(
                    matched != 1,
                    at674,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x673, at674).is_ok())
                    + usize::from(x673.is_null());
                refuse(
                    matched != 1,
                    at674,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
                refuse(below(x673, 0), at674, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x673, at674)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x673) || x673.is_null()),
                    at674,
                    "not integer or null",
                )?;
                refuse(below(x673, 1), at674, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x673) || x673.is_null()),
                    at674,
                    "not integer or null",
                )?;
                refuse(below(x673, 1), at674, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x673) || x673.is_null()),
                    at674,
                    "not integer or null",
                )?;
                refuse(below(x673, 1), at674, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x673.is_string() || x673.is_null()),
                    at674,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x673, at674).is_ok())
                    + usize::from(x673.is_null());
                refuse(
                    matched != 1,
                    at674,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x673, at674).is_ok())
                    + usize::from(x673.is_null());
                refuse(
                    matched != 1,
                    at674,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x673.is_array()), at674, "not array")?;
                refuse(items_above(x673, 4096), at674, "more than 4096 items")?;
                for (i, x675) in x673.as_array().into_iter().flatten().enumerate() {
                    let at676 = &At::Index(at674, i);
                    check_object_copy_ref(x675, at676)?;
                }
            }
            "object_digests" => {
                refuse(!(x673.is_array()), at674, "not array")?;
                refuse(!unique(x673), at674, "items repeat")?;
                for (i, x677) in x673.as_array().into_iter().flatten().enumerate() {
                    let at678 = &At::Index(at674, i);
                    check_origin_object_name(x677, at678)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x673) || x673.is_null()),
                    at674,
                    "not integer or null",
                )?;
                refuse(below(x673, 1), at674, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x673, at674).is_ok())
                    + usize::from(x673.is_null());
                refuse(
                    matched != 1,
                    at674,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x673, at674)?;
            }
            _ => {
                return at674.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publish_startup(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "snapshot_artifact_id"),
        at,
        "missing field snapshot_artifact_id",
    )?;
    refuse(
        missing(v, "version_artifact_id"),
        at,
        "missing field version_artifact_id",
    )?;
    refuse(missing(v, "snapshot_of"), at, "missing field snapshot_of")?;
    for (k679, x680) in v.as_object().into_iter().flatten() {
        let at681 = &At::Key(at, k679);
        match k679.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x680, at681)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x680, at681)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x680, at681)?;
            }
            "start" => {
                check_template_start(x680, at681)?;
            }
            "memory_compression" => {
                check_memory_compression(x680, at681)?;
            }
            "tools" => {
                check_template_tools(x680, at681)?;
            }
            _ => {
                return at681.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_record_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_node_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "node_tag"), at, "missing field node_tag")?;
    refuse(
        missing(v, "control_address"),
        at,
        "missing field control_address",
    )?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    refuse(missing(v, "fact_address"), at, "missing field fact_address")?;
    refuse(missing(v, "admitted"), at, "missing field admitted")?;
    refuse(
        missing(v, "beat_interval_secs"),
        at,
        "missing field beat_interval_secs",
    )?;
    refuse(
        missing(v, "last_contact_at"),
        at,
        "missing field last_contact_at",
    )?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(missing(v, "catalog"), at, "missing field catalog")?;
    refuse(missing(v, "capabilities"), at, "missing field capabilities")?;
    refuse(missing(v, "allocatable"), at, "missing field allocatable")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "cpu"), at, "missing field cpu")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "instance" => {
                check_node_instance_key(x683, at684)?;
            }
            "node_tag" => {
                check_node_tag(x683, at684)?;
            }
            "control_address" => {
                refuse(!(x683.is_string()), at684, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x683.is_string()), at684, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x683, at684).is_ok())
                    + usize::from(x683.is_null());
                refuse(
                    matched != 1,
                    at684,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x683.is_boolean()), at684, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 1), at684, "below 1")?;
                refuse(above(x683, 300), at684, "above 300")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x683, at684)?;
            }
            "capabilities" => {
                refuse(!(x683.is_array()), at684, "not array")?;
                refuse(!unique(x683), at684, "items repeat")?;
                for (i, x685) in x683.as_array().into_iter().flatten().enumerate() {
                    let at686 = &At::Index(at684, i);
                    refuse(!(x685.is_string()), at686, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x683, at684)?;
            }
            "network" => {
                check_network_capability(x683, at684)?;
            }
            "cpu" => {
                check_node_cpu_label(x683, at684)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x683, at684).is_ok())
                    + usize::from(x683.is_null());
                refuse(
                    matched != 1,
                    at684,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x683, at684)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x683, at684)?;
            }
            "peer" => {
                check_node_peer_endpoint(x683, at684)?;
            }
            _ => {
                return at684.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registration_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "view_epoch"), at, "missing field view_epoch")?;
    refuse(
        missing(v, "condemnations"),
        at,
        "missing field condemnations",
    )?;
    for (k687, x688) in v.as_object().into_iter().flatten() {
        let at689 = &At::Key(at, k687);
        match k687.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x688)), at689, "not integer")?;
                refuse(below(x688, 0), at689, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x688.is_array()), at689, "not array")?;
                for (i, x690) in x688.as_array().into_iter().flatten().enumerate() {
                    let at691 = &At::Index(at689, i);
                    check_condemnation(x690, at691)?;
                }
            }
            _ => {
                return at689.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registration_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_node_registration_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "node_tag"), at, "missing field node_tag")?;
    refuse(
        missing(v, "control_address"),
        at,
        "missing field control_address",
    )?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    refuse(missing(v, "fact_address"), at, "missing field fact_address")?;
    refuse(
        missing(v, "beat_interval_secs"),
        at,
        "missing field beat_interval_secs",
    )?;
    refuse(missing(v, "sent_at"), at, "missing field sent_at")?;
    refuse(missing(v, "catalog"), at, "missing field catalog")?;
    refuse(missing(v, "capabilities"), at, "missing field capabilities")?;
    refuse(missing(v, "allocatable"), at, "missing field allocatable")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "cpu"), at, "missing field cpu")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k692, x693) in v.as_object().into_iter().flatten() {
        let at694 = &At::Key(at, k692);
        match k692.as_str() {
            "instance" => {
                check_node_instance_key(x693, at694)?;
            }
            "node_tag" => {
                check_node_tag(x693, at694)?;
            }
            "control_address" => {
                refuse(!(x693.is_string()), at694, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x693.is_string()), at694, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x693, at694).is_ok())
                    + usize::from(x693.is_null());
                refuse(
                    matched != 1,
                    at694,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x693)), at694, "not integer")?;
                refuse(below(x693, 1), at694, "below 1")?;
                refuse(above(x693, 300), at694, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x693)), at694, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x693, at694)?;
            }
            "capabilities" => {
                refuse(!(x693.is_array()), at694, "not array")?;
                refuse(!unique(x693), at694, "items repeat")?;
                for (i, x695) in x693.as_array().into_iter().flatten().enumerate() {
                    let at696 = &At::Index(at694, i);
                    refuse(!(x695.is_string()), at696, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x693, at694)?;
            }
            "network" => {
                check_network_capability(x693, at694)?;
            }
            "cpu" => {
                check_node_cpu_label(x693, at694)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x693, at694).is_ok())
                    + usize::from(x693.is_null());
                refuse(
                    matched != 1,
                    at694,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x693, at694)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x693, at694)?;
            }
            "peer" => {
                check_node_peer_endpoint(x693, at694)?;
            }
            _ => {
                return at694.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registry_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k697, x698) in v.as_object().into_iter().flatten() {
        let at699 = &At::Key(at, k697);
        match k697.as_str() {
            "revision" => {
                refuse(!(is_integer(x698)), at699, "not integer")?;
                refuse(below(x698, 0), at699, "below 0")?;
            }
            "nodes" => {
                refuse(!(x698.is_array()), at699, "not array")?;
                for (i, x700) in x698.as_array().into_iter().flatten().enumerate() {
                    let at701 = &At::Index(at699, i);
                    check_node_record(x700, at701)?;
                }
            }
            _ => {
                return at699.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    for (k702, x703) in v.as_object().into_iter().flatten() {
        let at704 = &At::Key(at, k702);
        match k702.as_str() {
            "mutation" => {
                check_node_mutation_request(x703, at704)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x703)), at704, "not integer")?;
                refuse(below(x703, 1), at704, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x703)), at704, "not integer")?;
                refuse(below(x703, 1), at704, "below 1")?;
                refuse(above(x703, 32), at704, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x703)), at704, "not integer")?;
                refuse(below(x703, 1), at704, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x703, at704)?;
            }
            _ => {
                return at704.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k705, x706) in v.as_object().into_iter().flatten() {
        let at707 = &At::Key(at, k705);
        refuse(!(is_integer(x706)), at707, "not integer")?;
        refuse(below(x706, 0), at707, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k708, x709) in v.as_object().into_iter().flatten() {
        let at710 = &At::Key(at, k708);
        match k708.as_str() {
            "revision" => {
                refuse(!(is_integer(x709)), at710, "not integer")?;
                refuse(below(x709, 1), at710, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x709.is_array()), at710, "not array")?;
                for (i, x711) in x709.as_array().into_iter().flatten().enumerate() {
                    let at712 = &At::Index(at710, i);
                    refuse(!(x711.is_string()), at712, "not string")?;
                }
            }
            _ => {
                return at710.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restart_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "run"), at, "missing field run")?;
    refuse(missing(v, "restart"), at, "missing field restart")?;
    for (k713, x714) in v.as_object().into_iter().flatten() {
        let at715 = &At::Key(at, k713);
        match k713.as_str() {
            "mutation" => {
                check_node_mutation_request(x714, at715)?;
            }
            "expected_instance" => {
                check_node_instance_key(x714, at715)?;
            }
            "run" => {
                check_node_run_fence(x714, at715)?;
            }
            "restart" => {
                check_restart_application_request(x714, at715)?;
            }
            _ => {
                return at715.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k716, x717) in v.as_object().into_iter().flatten() {
        let at718 = &At::Key(at, k716);
        match k716.as_str() {
            "tenancy" => {
                check_tenancy(x717, at718)?;
            }
            "operation_id" => {
                check_operation_id(x717, at718)?;
            }
            _ => {
                return at718.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k719, x720) in v.as_object().into_iter().flatten() {
        let at721 = &At::Key(at, k719);
        match k719.as_str() {
            "tenancy" => {
                check_tenancy(x720, at721)?;
            }
            "operation_id" => {
                check_operation_id(x720, at721)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x720)), at721, "not integer")?;
            }
            _ => {
                return at721.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k722, x723) in v.as_object().into_iter().flatten() {
        let at724 = &At::Key(at, k722);
        match k722.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x723, at724)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x723, at724).is_ok())
                    + usize::from(x723.is_null());
                refuse(
                    matched != 1,
                    at724,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at724.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("restoring" | "running" | "failed" | "fenced")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_restore_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "lease_expires_at"),
        at,
        "missing field lease_expires_at",
    )?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(
        missing(v, "network_authority"),
        at,
        "missing field network_authority",
    )?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k725, x726) in v.as_object().into_iter().flatten() {
        let at727 = &At::Key(at, k725);
        match k725.as_str() {
            "restart_application" => {
                refuse(!(x726.is_boolean()), at727, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x726.is_string()), at727, "not string")?;
                refuse(!fits(&RE_4, x726), at727, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x726, at727)?;
            }
            "operation_digest" => {
                check_manifest_digest(x726, at727)?;
            }
            "tenant_id" => {
                check_tenant_id(x726, at727)?;
            }
            "tenancy" => {
                check_tenancy(x726, at727)?;
            }
            "instance_uid" => {
                refuse(!(x726.is_string()), at727, "not string")?;
                refuse(!fits(&RE_4, x726), at727, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x726, at727)?;
            }
            "resume_mode" => {
                check_resume_mode(x726, at727)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x726, at727)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x726, at727)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x726, at727)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x726, at727)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
                refuse(below(x726, 1), at727, "below 1")?;
            }
            "network_authority" => {
                check_node_network_authority(x726, at727)?;
            }
            "archive_target" => {
                check_archive_target(x726, at727)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x726, at727)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x726, at727)?;
            }
            "expiry" => {
                check_restore_expiry(x726, at727)?;
            }
            "activation" => {
                check_restore_activation(x726, at727)?;
            }
            _ => {
                return at727.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_snapshot_configured(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k728, x729) in v.as_object().into_iter().flatten() {
        let at730 = &At::Key(at, k728);
        match k728.as_str() {
            "kind" => {
                refuse(!(x729.is_string()), at730, "not string")?;
                refuse(
                    !(matches!(x729.as_str(), Some("restore_snapshot_configured"))),
                    at730,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x729.is_string()), at730, "not string")?;
                refuse(chars_below(x729, 1), at730, "shorter than 1 characters")?;
                refuse(chars_above(x729, 256), at730, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x729, at730)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x729, at730)?;
            }
            "mounts" => {
                refuse(!(x729.is_array()), at730, "not array")?;
                refuse(items_above(x729, 64), at730, "more than 64 items")?;
                for (i, x731) in x729.as_array().into_iter().flatten().enumerate() {
                    let at732 = &At::Index(at730, i);
                    check_node_mount_declaration(x731, at732)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x729, at730)?;
            }
            _ => {
                return at730.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_snapshot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k733, x734) in v.as_object().into_iter().flatten() {
        let at735 = &At::Key(at, k733);
        match k733.as_str() {
            "kind" => {
                refuse(!(x734.is_string()), at735, "not string")?;
                refuse(
                    !(matches!(x734.as_str(), Some("restore_snapshot_registered"))),
                    at735,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x734, at735)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x734, at735)?;
            }
            "application" => {
                check_template_start(x734, at735)?;
            }
            "mounts" => {
                refuse(!(x734.is_array()), at735, "not array")?;
                refuse(items_above(x734, 64), at735, "more than 64 items")?;
                for (i, x736) in x734.as_array().into_iter().flatten().enumerate() {
                    let at737 = &At::Index(at735, i);
                    check_node_mount_declaration(x736, at737)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x734, at735)?;
            }
            _ => {
                return at735.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k738, x739) in v.as_object().into_iter().flatten() {
        let at740 = &At::Key(at, k738);
        match k738.as_str() {
            "kind" => {
                refuse(!(x739.is_string()), at740, "not string")?;
                refuse(
                    !(matches!(x739.as_str(), Some("restore_startup_local"))),
                    at740,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x739.is_string()), at740, "not string")?;
                refuse(chars_below(x739, 1), at740, "shorter than 1 characters")?;
                refuse(chars_above(x739, 256), at740, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x739, at740)?;
            }
            "warm" => {
                check_node_warm_spec(x739, at740)?;
            }
            "mounts" => {
                refuse(!(x739.is_array()), at740, "not array")?;
                refuse(items_above(x739, 64), at740, "more than 64 items")?;
                for (i, x741) in x739.as_array().into_iter().flatten().enumerate() {
                    let at742 = &At::Index(at740, i);
                    check_node_mount_declaration(x741, at742)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x739, at740)?;
            }
            "toolkit_mounts" => {
                refuse(!(x739.is_array()), at740, "not array")?;
                refuse(items_above(x739, 8), at740, "more than 8 items")?;
                for (i, x743) in x739.as_array().into_iter().flatten().enumerate() {
                    let at744 = &At::Index(at740, i);
                    check_node_toolkit_mount(x743, at744)?;
                }
            }
            "export_path" => {
                refuse(!(x739.is_string()), at740, "not string")?;
                refuse(chars_below(x739, 2), at740, "shorter than 2 characters")?;
                refuse(
                    chars_above(x739, 4096),
                    at740,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at740.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k745, x746) in v.as_object().into_iter().flatten() {
        let at747 = &At::Key(at, k745);
        match k745.as_str() {
            "kind" => {
                refuse(!(x746.is_string()), at747, "not string")?;
                refuse(
                    !(matches!(x746.as_str(), Some("restore_startup_registered"))),
                    at747,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x746, at747)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x746, at747)?;
            }
            "warm" => {
                check_node_warm_spec(x746, at747)?;
            }
            "application" => {
                check_template_start(x746, at747)?;
            }
            "mounts" => {
                refuse(!(x746.is_array()), at747, "not array")?;
                refuse(items_above(x746, 64), at747, "more than 64 items")?;
                for (i, x748) in x746.as_array().into_iter().flatten().enumerate() {
                    let at749 = &At::Index(at747, i);
                    check_node_mount_declaration(x748, at749)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x746, at747)?;
            }
            "toolkit_mounts" => {
                refuse(!(x746.is_array()), at747, "not array")?;
                refuse(items_above(x746, 8), at747, "more than 8 items")?;
                for (i, x750) in x746.as_array().into_iter().flatten().enumerate() {
                    let at751 = &At::Index(at747, i);
                    check_node_toolkit_mount(x750, at751)?;
                }
            }
            "export_path" => {
                refuse(!(x746.is_string()), at747, "not string")?;
                refuse(chars_below(x746, 2), at747, "shorter than 2 characters")?;
                refuse(
                    chars_above(x746, 4096),
                    at747,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at747.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("restoring" | "running" | "failed" | "unknown")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_restore_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k752, x753) in v.as_object().into_iter().flatten() {
        let at754 = &At::Key(at, k752);
        match k752.as_str() {
            "state" => {
                check_node_restore_state(x753, at754)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x753, at754).is_ok())
                    + usize::from(x753.is_null());
                refuse(
                    matched != 1,
                    at754,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at754.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resume_ready(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "seq"), at, "missing field seq")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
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
    refuse(missing(v, "data_plane"), at, "missing field data_plane")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(
        missing(v, "application_start"),
        at,
        "missing field application_start",
    )?;
    for (k755, x756) in v.as_object().into_iter().flatten() {
        let at757 = &At::Key(at, k755);
        match k755.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x756, at757)?;
            }
            "execution_id" => {
                check_execution_id(x756, at757)?;
            }
            "tenancy" => {
                check_tenancy(x756, at757)?;
            }
            "seq" => {
                check_node_sequence(x756, at757)?;
            }
            "resume_mode" => {
                check_resume_mode(x756, at757)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x756, at757)?;
            }
            "effective_network" => {
                check_node_effective_network(x756, at757)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x756, at757)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x756)), at757, "not integer")?;
            }
            "application_start" => {
                check_application_start(x756, at757)?;
            }
            "resources" => {
                check_resource_request(x756, at757)?;
            }
            _ => {
                return at757.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resume_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "network_authority"),
        at,
        "missing field network_authority",
    )?;
    for (k758, x759) in v.as_object().into_iter().flatten() {
        let at760 = &At::Key(at, k758);
        match k758.as_str() {
            "restart_application" => {
                refuse(!(x759.is_boolean()), at760, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x759.is_string()), at760, "not string")?;
                refuse(!fits(&RE_4, x759), at760, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x759, at760)?;
            }
            "operation_digest" => {
                check_manifest_digest(x759, at760)?;
            }
            "tenant_id" => {
                check_tenant_id(x759, at760)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x759, at760)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x759, at760)?;
            }
            "network_authority" => {
                check_node_network_authority(x759, at760)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x759)), at760, "not integer")?;
                refuse(below(x759, 1), at760, "below 1")?;
                refuse(above(x759, 32), at760, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x759)), at760, "not integer")?;
                refuse(below(x759, 1), at760, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x759, at760)?;
            }
            _ => {
                return at760.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k761, x762) in v.as_object().into_iter().flatten() {
        let at763 = &At::Key(at, k761);
        match k761.as_str() {
            "mutation" => {
                check_node_mutation_request(x762, at763)?;
            }
            "execution_id" => {
                check_execution_id(x762, at763)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x762, at763)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x762, at763)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x762, at763)?;
            }
            _ => {
                return at763.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "blocks"), at, "missing field blocks")?;
    refuse(
        missing(v, "installs_revision"),
        at,
        "missing field installs_revision",
    )?;
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "operation_id" => {
                check_operation_id(x765, at766)?;
            }
            "blocks" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 0), at766, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 1), at766, "below 1")?;
            }
            _ => {
                return at766.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k767, x768) in v.as_object().into_iter().flatten() {
        let at769 = &At::Key(at, k767);
        match k767.as_str() {
            "mutation" => {
                check_node_mutation_request(x768, at769)?;
            }
            _ => {
                return at769.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k770, x771) in v.as_object().into_iter().flatten() {
        let at772 = &At::Key(at, k770);
        match k770.as_str() {
            "tenancy" => {
                check_tenancy(x771, at772)?;
            }
            "execution_id" => {
                check_execution_id(x771, at772)?;
            }
            _ => {
                return at772.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k773, x774) in v.as_object().into_iter().flatten() {
        let at775 = &At::Key(at, k773);
        match k773.as_str() {
            "export_path" => {
                refuse(!(x774.is_string()), at775, "not string")?;
                refuse(chars_below(x774, 2), at775, "shorter than 2 characters")?;
                refuse(
                    chars_above(x774, 4096),
                    at775,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x774.is_array()), at775, "not array")?;
                refuse(items_above(x774, 16), at775, "more than 16 items")?;
                for (i, x776) in x774.as_array().into_iter().flatten().enumerate() {
                    let at777 = &At::Index(at775, i);
                    check_node_export(x776, at777)?;
                }
            }
            _ => {
                return at775.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_lifecycle(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "creating"
                    | "creating_from_artifact"
                    | "warm"
                    | "running"
                    | "snapshotting"
                    | "pausing"
                    | "paused_local_ready"
                    | "resuming"
                    | "forking"
                    | "rolling_back"
                    | "killing"
                    | "archiving"
                    | "quarantined"
                    | "terminal_local"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_sandbox_patch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k778, x779) in v.as_object().into_iter().flatten() {
        let at780 = &At::Key(at, k778);
        match k778.as_str() {
            "mutation" => {
                check_node_mutation_request(x779, at780)?;
            }
            "labels" => {
                refuse(!(x779.is_object()), at780, "not object")?;
                for (k781, x782) in x779.as_object().into_iter().flatten() {
                    let at783 = &At::Key(at780, k781);
                    refuse(!(x782.is_string()), at783, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x779, at780)?;
            }
            _ => {
                return at780.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "cursor"), at, "missing field cursor")?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    for (k784, x785) in v.as_object().into_iter().flatten() {
        let at786 = &At::Key(at, k784);
        match k784.as_str() {
            "tenant_id" => {
                check_tenant_id(x785, at786)?;
            }
            "cursor" => {
                refuse(
                    !(x785.is_string() || x785.is_null()),
                    at786,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x785)), at786, "not integer")?;
                refuse(below(x785, 1), at786, "below 1")?;
                refuse(above(x785, 1000), at786, "above 1000")?;
            }
            "labels" => {
                refuse(!(x785.is_object()), at786, "not object")?;
                refuse(fields_above(x785, 16), at786, "more than 16 fields")?;
                for (k787, x788) in x785.as_object().into_iter().flatten() {
                    let at789 = &At::Key(at786, k787);
                    refuse(!(x788.is_string()), at789, "not string")?;
                }
            }
            "states" => {
                refuse(!(x785.is_array()), at786, "not array")?;
                refuse(items_above(x785, 32), at786, "more than 32 items")?;
                for (i, x790) in x785.as_array().into_iter().flatten().enumerate() {
                    let at791 = &At::Index(at786, i);
                    check_node_sandbox_lifecycle(x790, at791)?;
                }
            }
            _ => {
                return at786.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k792, x793) in v.as_object().into_iter().flatten() {
        let at794 = &At::Key(at, k792);
        match k792.as_str() {
            "sandboxes" => {
                refuse(!(x793.is_array()), at794, "not array")?;
                for (i, x795) in x793.as_array().into_iter().flatten().enumerate() {
                    let at796 = &At::Index(at794, i);
                    check_node_sandbox_record(x795, at796)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x793.is_string() || x793.is_null()),
                    at794,
                    "not string or null",
                )?;
            }
            _ => {
                return at794.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "seq"), at, "missing field seq")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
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
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k797, x798) in v.as_object().into_iter().flatten() {
        let at799 = &At::Key(at, k797);
        match k797.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x798, at799)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x798, at799).is_ok())
                    + usize::from(x798.is_null());
                refuse(
                    matched != 1,
                    at799,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x798, at799)?;
            }
            "template_ref" => {
                refuse(!(x798.is_string()), at799, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x798, at799)?;
            }
            "backend" => {
                check_node_backend(x798, at799)?;
            }
            "cpu_template" => {
                refuse(!(x798.is_string()), at799, "not string")?;
                refuse(chars_below(x798, 1), at799, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x798, at799)?;
            }
            "tenancy" => {
                check_tenancy(x798, at799)?;
            }
            "owner" => {
                check_node_instance_key(x798, at799)?;
            }
            "seq" => {
                check_node_sequence(x798, at799)?;
            }
            "resources" => {
                check_resource_request(x798, at799)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
                refuse(below(x798, 1), at799, "below 1")?;
                refuse(above(x798, 32), at799, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x798, at799)?;
            }
            "class" => {
                check_sandbox_class(x798, at799)?;
            }
            "limits" => {
                check_sandbox_limits(x798, at799)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x798, at799)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x798, at799)?;
            }
            "labels" => {
                refuse(!(x798.is_object()), at799, "not object")?;
                for (k800, x801) in x798.as_object().into_iter().flatten() {
                    let at802 = &At::Key(at799, k800);
                    refuse(!(x801.is_string()), at802, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x798, at799)?;
            }
            "effective_network" => {
                check_node_effective_network(x798, at799)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x798, at799).is_ok())
                    + usize::from(x798.is_null());
                refuse(
                    matched != 1,
                    at799,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x798, at799).is_ok())
                    + usize::from(x798.is_null());
                refuse(
                    matched != 1,
                    at799,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x798, at799).is_ok())
                    + usize::from(x798.is_null());
                refuse(
                    matched != 1,
                    at799,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x798, at799)?;
            }
            "application_start" => {
                check_application_start(x798, at799)?;
            }
            "warm_key" => {
                check_warm_key(x798, at799)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x798, at799)?;
            }
            "ended_here" => {
                refuse(!(x798.is_boolean()), at799, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x798.is_boolean()), at799, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x798.is_array()), at799, "not array")?;
                refuse(items_above(x798, 64), at799, "more than 64 items")?;
                for (i, x803) in x798.as_array().into_iter().flatten().enumerate() {
                    let at804 = &At::Index(at799, i);
                    check_node_mount_declaration(x803, at804)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x798, at799)?;
            }
            "toolkit_mounts" => {
                refuse(!(x798.is_array()), at799, "not array")?;
                refuse(items_above(x798, 8), at799, "more than 8 items")?;
                for (i, x805) in x798.as_array().into_iter().flatten().enumerate() {
                    let at806 = &At::Index(at799, i);
                    check_node_toolkit_mount(x805, at806)?;
                }
            }
            "export_path" => {
                refuse(!(x798.is_string()), at799, "not string")?;
                refuse(chars_below(x798, 2), at799, "shorter than 2 characters")?;
                refuse(
                    chars_above(x798, 4096),
                    at799,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x798.is_array()), at799, "not array")?;
                refuse(items_above(x798, 16), at799, "more than 16 items")?;
                for (i, x807) in x798.as_array().into_iter().flatten().enumerate() {
                    let at808 = &At::Index(at799, i);
                    check_node_export(x807, at808)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x798, at799)?;
            }
            "created_at" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
            }
            _ => {
                return at799.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sequence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_14, v), at, "does not match ^[1-9][0-9]{0,18}$")?;
    Ok(())
}

fn check_node_start(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_node_boot_configured(v, at).is_ok())
        + usize::from(check_node_boot_registered(v, at).is_ok())
        + usize::from(check_node_restore_startup_local(v, at).is_ok())
        + usize::from(check_node_restore_startup_registered(v, at).is_ok())
        + usize::from(check_node_restore_snapshot_configured(v, at).is_ok())
        + usize::from(check_node_restore_snapshot_registered(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_node_tag(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 8), at, "shorter than 8 characters")?;
    refuse(chars_above(v, 8), at, "longer than 8 characters")?;
    refuse(!fits(&RE_15, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_node_take_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("taken" | "no_warm" | "rejected"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_take_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    for (k809, x810) in v.as_object().into_iter().flatten() {
        let at811 = &At::Key(at, k809);
        match k809.as_str() {
            "restart_application" => {
                refuse(!(x810.is_boolean()), at811, "not boolean")?;
            }
            "env" => {
                refuse(!(x810.is_object()), at811, "not object")?;
                refuse(fields_above(x810, 128), at811, "more than 128 fields")?;
                for (k812, x813) in x810.as_object().into_iter().flatten() {
                    let at814 = &At::Key(at811, k812);
                    refuse(!(x813.is_string()), at814, "not string")?;
                    refuse(
                        chars_above(x813, 32768),
                        at814,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x810)), at811, "not integer")?;
                refuse(below(x810, 1), at811, "below 1")?;
            }
            "request_id" => {
                refuse(!(x810.is_string()), at811, "not string")?;
                refuse(!fits(&RE_4, x810), at811, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x810, at811)?;
            }
            "operation_id" => {
                check_operation_id(x810, at811)?;
            }
            "tenant_id" => {
                check_tenant_id(x810, at811)?;
            }
            "key" => {
                check_warm_key(x810, at811)?;
            }
            "resources" => {
                check_resource_request(x810, at811)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x810, at811)?;
            }
            "network" => {
                check_node_network_input(x810, at811)?;
            }
            "labels" => {
                refuse(!(x810.is_object()), at811, "not object")?;
                for (k815, x816) in x810.as_object().into_iter().flatten() {
                    let at817 = &At::Key(at811, k815);
                    refuse(!(x816.is_string()), at817, "not string")?;
                }
            }
            "source_policy" => {
                let matched = usize::from(check_source_policy(x810, at811).is_ok())
                    + usize::from(x810.is_null());
                refuse(
                    matched != 1,
                    at811,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x810, at811)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x810, at811)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x810, at811)?;
            }
            "mounts" => {
                refuse(!(x810.is_array()), at811, "not array")?;
                refuse(items_above(x810, 16), at811, "more than 16 items")?;
                for (i, x818) in x810.as_array().into_iter().flatten().enumerate() {
                    let at819 = &At::Index(at811, i);
                    check_node_mount_declaration(x818, at819)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x810, at811)?;
            }
            "toolkit_mounts" => {
                refuse(!(x810.is_array()), at811, "not array")?;
                refuse(items_above(x810, 8), at811, "more than 8 items")?;
                for (i, x820) in x810.as_array().into_iter().flatten().enumerate() {
                    let at821 = &At::Index(at811, i);
                    check_node_toolkit_mount(x820, at821)?;
                }
            }
            "export_path" => {
                refuse(!(x810.is_string()), at811, "not string")?;
                refuse(chars_below(x810, 2), at811, "shorter than 2 characters")?;
                refuse(
                    chars_above(x810, 4096),
                    at811,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at811.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_take_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k822, x823) in v.as_object().into_iter().flatten() {
        let at824 = &At::Key(at, k822);
        match k822.as_str() {
            "outcome" => {
                check_node_take_outcome(x823, at824)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x823, at824).is_ok())
                    + usize::from(x823.is_null());
                refuse(
                    matched != 1,
                    at824,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x823, at824).is_ok())
                    + usize::from(x823.is_null());
                refuse(
                    matched != 1,
                    at824,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at824.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_template_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "workload"), at, "missing field workload")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    for (k825, x826) in v.as_object().into_iter().flatten() {
        let at827 = &At::Key(at, k825);
        match k825.as_str() {
            "mutation" => {
                check_node_mutation_request(x826, at827)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x826, at827)?;
            }
            "workload" => {
                check_node_workload(x826, at827)?;
            }
            "resources" => {
                check_resource_request(x826, at827)?;
            }
            "artifact_id" => {
                check_artifact_id(x826, at827)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x826, at827).is_ok())
                    + usize::from(x826.is_null());
                refuse(
                    matched != 1,
                    at827,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x826, at827)?;
            }
            "hydrate" => {
                refuse(!(x826.is_boolean()), at827, "not boolean")?;
            }
            _ => {
                return at827.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_template_publish_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "object_compression"),
        at,
        "missing field object_compression",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k828, x829) in v.as_object().into_iter().flatten() {
        let at830 = &At::Key(at, k828);
        match k828.as_str() {
            "mutation" => {
                check_node_mutation_request(x829, at830)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x829, at830)?;
            }
            "object_compression" => {
                check_object_compression(x829, at830)?;
            }
            "origin" => {
                refuse(!(x829.is_string()), at830, "not string")?;
                refuse(chars_below(x829, 1), at830, "shorter than 1 characters")?;
                refuse(chars_above(x829, 128), at830, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x829, at830)?;
            }
            "startup" => {
                check_node_publish_startup(x829, at830)?;
            }
            "drop_page_cache" => {
                refuse(!(x829.is_boolean()), at830, "not boolean")?;
            }
            _ => {
                return at830.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_template_published(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "lower_manifests"),
        at,
        "missing field lower_manifests",
    )?;
    refuse(missing(v, "images"), at, "missing field images")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    refuse(
        missing(v, "durable_location"),
        at,
        "missing field durable_location",
    )?;
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    for (k831, x832) in v.as_object().into_iter().flatten() {
        let at833 = &At::Key(at, k831);
        match k831.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x832, at833)?;
            }
            "manifest" => {
                refuse(!(x832.is_object()), at833, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x832.is_array()), at833, "not array")?;
                refuse(items_above(x832, 5), at833, "more than 5 items")?;
                for (i, x834) in x832.as_array().into_iter().flatten().enumerate() {
                    let at835 = &At::Index(at833, i);
                    refuse(!(x834.is_object()), at835, "not object")?;
                }
            }
            "images" => {
                refuse(!(x832.is_array()), at833, "not array")?;
                refuse(items_below(x832, 1), at833, "fewer than 1 items")?;
                refuse(items_above(x832, 6), at833, "more than 6 items")?;
                for (i, x836) in x832.as_array().into_iter().flatten().enumerate() {
                    let at837 = &At::Index(at833, i);
                    check_published_image(x836, at837)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x832.is_string()), at833, "not string")?;
                refuse(
                    !fits(&RE_3, x832),
                    at833,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x832.is_array()), at833, "not array")?;
                refuse(items_above(x832, 4096), at833, "more than 4096 items")?;
                for (i, x838) in x832.as_array().into_iter().flatten().enumerate() {
                    let at839 = &At::Index(at833, i);
                    check_object_copy_ref(x838, at839)?;
                }
            }
            "durable_location" => {
                refuse(!(x832.is_string()), at833, "not string")?;
                refuse(chars_below(x832, 1), at833, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x832)), at833, "not integer")?;
                refuse(below(x832, 0), at833, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x832, at833)?;
            }
            _ => {
                return at833.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k840, x841) in v.as_object().into_iter().flatten() {
        let at842 = &At::Key(at, k840);
        match k840.as_str() {
            "operation_id" => {
                check_operation_id(x841, at842)?;
            }
            "state" => {
                check_node_toolkit_build_state(x841, at842)?;
            }
            "digest" => {
                check_node_image_digest(x841, at842)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x841)), at842, "not integer")?;
                refuse(below(x841, 1), at842, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x841, at842)?;
            }
            "origin" => {
                refuse(!(x841.is_string()), at842, "not string")?;
                refuse(chars_below(x841, 1), at842, "shorter than 1 characters")?;
                refuse(chars_above(x841, 256), at842, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x841.is_string()), at842, "not string")?;
                refuse(
                    chars_above(x841, 4096),
                    at842,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at842.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    refuse(missing(v, "extract"), at, "missing field extract")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(
        missing(v, "max_image_bytes"),
        at,
        "missing field max_image_bytes",
    )?;
    refuse(missing(v, "deadline_ms"), at, "missing field deadline_ms")?;
    refuse(
        missing(v, "allowed_hosts"),
        at,
        "missing field allowed_hosts",
    )?;
    for (k843, x844) in v.as_object().into_iter().flatten() {
        let at845 = &At::Key(at, k843);
        match k843.as_str() {
            "operation_id" => {
                check_operation_id(x844, at845)?;
            }
            "toolkit" => {
                check_artifact_id(x844, at845)?;
            }
            "tenant_id" => {
                check_tenant_id(x844, at845)?;
            }
            "source" => {
                check_node_toolkit_source(x844, at845)?;
            }
            "format" => {
                check_node_toolkit_format(x844, at845)?;
            }
            "extract" => {
                refuse(!(x844.is_boolean()), at845, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x844, at845)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x844)), at845, "not integer")?;
                refuse(below(x844, 4096), at845, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x844)), at845, "not integer")?;
                refuse(below(x844, 0), at845, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x844.is_array()), at845, "not array")?;
                refuse(items_above(x844, 256), at845, "more than 256 items")?;
                for (i, x846) in x844.as_array().into_iter().flatten().enumerate() {
                    let at847 = &At::Index(at845, i);
                    refuse(!(x846.is_string()), at847, "not string")?;
                    refuse(chars_below(x846, 1), at847, "shorter than 1 characters")?;
                    refuse(chars_above(x846, 253), at847, "longer than 253 characters")?;
                }
            }
            _ => {
                return at845.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("building" | "ready" | "failed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_toolkit_format(v: &Value, at: &At<'_>) -> R {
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

fn check_node_toolkit_mount(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k848, x849) in v.as_object().into_iter().flatten() {
        let at850 = &At::Key(at, k848);
        match k848.as_str() {
            "toolkit" => {
                check_artifact_id(x849, at850)?;
            }
            "digest" => {
                check_node_image_digest(x849, at850)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x849)), at850, "not integer")?;
                refuse(below(x849, 1), at850, "below 1")?;
            }
            "path" => {
                refuse(!(x849.is_string()), at850, "not string")?;
                refuse(chars_below(x849, 2), at850, "shorter than 2 characters")?;
                refuse(
                    chars_above(x849, 4096),
                    at850,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x849, at850)?;
            }
            "index" => {
                refuse(!(is_integer(x849)), at850, "not integer")?;
                refuse(below(x849, 0), at850, "below 0")?;
                refuse(above(x849, 23), at850, "above 23")?;
            }
            "copy" => {
                refuse(!(x849.is_string()), at850, "not string")?;
                refuse(!fits(&RE_4, x849), at850, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at850.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_mount_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ro" | "rw"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k851, x852) in v.as_object().into_iter().flatten() {
        let at853 = &At::Key(at, k851);
        match k851.as_str() {
            "uid" => {
                refuse(!(is_integer(x852)), at853, "not integer")?;
                refuse(below(x852, 0), at853, "below 0")?;
                refuse(above(x852, 4294967294), at853, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x852)), at853, "not integer")?;
                refuse(below(x852, 0), at853, "below 0")?;
                refuse(above(x852, 4294967294), at853, "above 4294967294")?;
            }
            _ => {
                return at853.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k854, x855) in v.as_object().into_iter().flatten() {
        let at856 = &At::Key(at, k854);
        match k854.as_str() {
            "url" => {
                refuse(!(x855.is_string()), at856, "not string")?;
                refuse(chars_below(x855, 8), at856, "shorter than 8 characters")?;
                refuse(
                    chars_above(x855, 4096),
                    at856,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x855.is_string()), at856, "not string")?;
                refuse(chars_below(x855, 8), at856, "shorter than 8 characters")?;
                refuse(
                    chars_above(x855, 1024),
                    at856,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x855.is_string()), at856, "not string")?;
                refuse(chars_below(x855, 1), at856, "shorter than 1 characters")?;
                refuse(chars_above(x855, 64), at856, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x855.is_string()), at856, "not string")?;
                refuse(chars_below(x855, 1), at856, "shorter than 1 characters")?;
                refuse(chars_above(x855, 256), at856, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x855.is_string()), at856, "not string")?;
                refuse(chars_below(x855, 1), at856, "shorter than 1 characters")?;
                refuse(
                    chars_above(x855, 1024),
                    at856,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x855.is_string()), at856, "not string")?;
                refuse(chars_below(x855, 1), at856, "shorter than 1 characters")?;
                refuse(
                    chars_above(x855, 4096),
                    at856,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at856.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_update_environment_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "run"), at, "missing field run")?;
    refuse(missing(v, "update"), at, "missing field update")?;
    for (k857, x858) in v.as_object().into_iter().flatten() {
        let at859 = &At::Key(at, k857);
        match k857.as_str() {
            "mutation" => {
                check_node_mutation_request(x858, at859)?;
            }
            "expected_instance" => {
                check_node_instance_key(x858, at859)?;
            }
            "run" => {
                check_node_run_fence(x858, at859)?;
            }
            "update" => {
                check_update_environment_request(x858, at859)?;
            }
            _ => {
                return at859.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_update_network_policy_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "run"), at, "missing field run")?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    for (k860, x861) in v.as_object().into_iter().flatten() {
        let at862 = &At::Key(at, k860);
        match k860.as_str() {
            "mutation" => {
                check_node_mutation_request(x861, at862)?;
            }
            "expected_instance" => {
                check_node_instance_key(x861, at862)?;
            }
            "run" => {
                check_node_run_fence(x861, at862)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x861)), at862, "not integer")?;
                refuse(below(x861, 1), at862, "below 1")?;
            }
            "network" => {
                check_node_network_input(x861, at862)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x861)), at862, "not integer")?;
                refuse(below(x861, 1), at862, "below 1")?;
                refuse(above(x861, 30000), at862, "above 30000")?;
            }
            _ => {
                return at862.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("killed" | "taken" | "held_for_offer" | "busy" | "not_found")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_warm_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k863, x864) in v.as_object().into_iter().flatten() {
        let at865 = &At::Key(at, k863);
        match k863.as_str() {
            "tenant_id" => {
                check_tenant_id(x864, at865)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x864, at865)?;
            }
            _ => {
                return at865.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k866, x867) in v.as_object().into_iter().flatten() {
        let at868 = &At::Key(at, k866);
        match k866.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x867, at868)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x867, at868).is_ok())
                    + usize::from(x867.is_null());
                refuse(
                    matched != 1,
                    at868,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at868.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k869, x870) in v.as_object().into_iter().flatten() {
        let at871 = &At::Key(at, k869);
        match k869.as_str() {
            "tenant_id" => {
                check_tenant_id(x870, at871)?;
            }
            "key" => {
                check_warm_key(x870, at871)?;
            }
            _ => {
                return at871.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k872, x873) in v.as_object().into_iter().flatten() {
        let at874 = &At::Key(at, k872);
        match k872.as_str() {
            "sandboxes" => {
                refuse(!(x873.is_array()), at874, "not array")?;
                refuse(items_above(x873, 1024), at874, "more than 1024 items")?;
                for (i, x875) in x873.as_array().into_iter().flatten().enumerate() {
                    let at876 = &At::Index(at874, i);
                    check_node_warm_listed(x875, at876)?;
                }
            }
            "truncated" => {
                refuse(!(x873.is_boolean()), at874, "not boolean")?;
            }
            _ => {
                return at874.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_listed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "ready_age_secs"),
        at,
        "missing field ready_age_secs",
    )?;
    refuse(
        missing(v, "held_for_offer"),
        at,
        "missing field held_for_offer",
    )?;
    for (k877, x878) in v.as_object().into_iter().flatten() {
        let at879 = &At::Key(at, k877);
        match k877.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x878, at879)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x878)), at879, "not integer")?;
                refuse(below(x878, 0), at879, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x878.is_boolean()), at879, "not boolean")?;
            }
            _ => {
                return at879.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k880, x881) in v.as_object().into_iter().flatten() {
        let at882 = &At::Key(at, k880);
        match k880.as_str() {
            "key" => {
                check_warm_key(x881, at882)?;
            }
            "frozen" => {
                refuse(!(x881.is_boolean()), at882, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x881.is_boolean()), at882, "not boolean")?;
            }
            _ => {
                return at882.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "requested_after"),
        at,
        "missing field requested_after",
    )?;
    refuse(
        missing(v, "current_revision"),
        at,
        "missing field current_revision",
    )?;
    refuse(missing(v, "events"), at, "missing field events")?;
    for (k883, x884) in v.as_object().into_iter().flatten() {
        let at885 = &At::Key(at, k883);
        match k883.as_str() {
            "requested_after" => {
                refuse(!(is_integer(x884)), at885, "not integer")?;
                refuse(below(x884, 0), at885, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x884)), at885, "not integer")?;
                refuse(below(x884, 0), at885, "below 0")?;
            }
            "events" => {
                refuse(!(x884.is_array()), at885, "not array")?;
                for (i, x886) in x884.as_array().into_iter().flatten().enumerate() {
                    let at887 = &At::Index(at885, i);
                    check_node_watch_event(x886, at887)?;
                }
            }
            _ => {
                return at885.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k888, x889) in v.as_object().into_iter().flatten() {
        let at890 = &At::Key(at, k888);
        match k888.as_str() {
            "revision" => {
                refuse(!(is_integer(x889)), at890, "not integer")?;
                refuse(below(x889, 1), at890, "below 1")?;
            }
            "node" => {
                check_node_record(x889, at890)?;
            }
            _ => {
                return at890.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_workload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "start"), at, "missing field start")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k891, x892) in v.as_object().into_iter().flatten() {
        let at893 = &At::Key(at, k891);
        match k891.as_str() {
            "restart_application" => {
                refuse(!(x892.is_boolean()), at893, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x892, at893)?;
            }
            "start" => {
                check_node_start(x892, at893)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x892)), at893, "not integer")?;
                refuse(below(x892, 1), at893, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x892, at893)?;
            }
            "network" => {
                check_node_network_input(x892, at893)?;
            }
            "labels" => {
                refuse(!(x892.is_object()), at893, "not object")?;
                for (k894, x895) in x892.as_object().into_iter().flatten() {
                    let at896 = &At::Key(at893, k894);
                    refuse(!(x895.is_string()), at896, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x892, at893)?;
            }
            "limits" => {
                check_sandbox_limits(x892, at893)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x892, at893)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x892, at893)?;
            }
            "remote_memory" => {
                refuse(!(x892.is_array()), at893, "not array")?;
                refuse(items_above(x892, 1), at893, "more than 1 items")?;
                refuse(!unique(x892), at893, "items repeat")?;
                for (i, x897) in x892.as_array().into_iter().flatten().enumerate() {
                    let at898 = &At::Index(at893, i);
                    check_remote_memory_backend(x897, at898)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x892, at893)?;
            }
            "archive_target" => {
                check_archive_target(x892, at893)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x892)), at893, "not integer")?;
                refuse(below(x892, 1), at893, "below 1")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x892, at893)?;
            }
            "env" => {
                refuse(!(x892.is_object()), at893, "not object")?;
                refuse(fields_above(x892, 128), at893, "more than 128 fields")?;
                for (k899, x900) in x892.as_object().into_iter().flatten() {
                    let at901 = &At::Key(at893, k899);
                    refuse(!(x900.is_string()), at901, "not string")?;
                    refuse(
                        chars_above(x900, 32768),
                        at901,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at893.fail("unknown field");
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

fn check_object_copy_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k902, x903) in v.as_object().into_iter().flatten() {
        let at904 = &At::Key(at, k902);
        match k902.as_str() {
            "name" => {
                check_origin_object_name(x903, at904)?;
            }
            "copy" => {
                check_copy_id(x903, at904)?;
            }
            "new" => {
                refuse(!(x903.is_boolean()), at904, "not boolean")?;
            }
            _ => {
                return at904.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k905, x906) in v.as_object().into_iter().flatten() {
        let at907 = &At::Key(at, k905);
        match k905.as_str() {
            "reached" => {
                refuse(!(x906.is_array()), at907, "not array")?;
                for (i, x908) in x906.as_array().into_iter().flatten().enumerate() {
                    let at909 = &At::Index(at907, i);
                    check_origin_object_key(x908, at909)?;
                }
            }
            _ => {
                return at907.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k910, x911) in v.as_object().into_iter().flatten() {
        let at912 = &At::Key(at, k910);
        match k910.as_str() {
            "keys" => {
                refuse(!(x911.is_array()), at912, "not array")?;
                refuse(items_above(x911, 1000), at912, "more than 1000 items")?;
                for (i, x913) in x911.as_array().into_iter().flatten().enumerate() {
                    let at914 = &At::Index(at912, i);
                    check_origin_object_key(x913, at914)?;
                }
            }
            _ => {
                return at912.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_child_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("pending" | "ready" | "rejected" | "indeterminate")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "idempotency_key"),
        at,
        "missing field idempotency_key",
    )?;
    refuse(
        missing(v, "request_digest"),
        at,
        "missing field request_digest",
    )?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "requested_completion"),
        at,
        "missing field requested_completion",
    )?;
    refuse(
        missing(v, "coordinator_plan"),
        at,
        "missing field coordinator_plan",
    )?;
    refuse(
        missing(v, "artifact_stage"),
        at,
        "missing field artifact_stage",
    )?;
    refuse(missing(v, "children"), at, "missing field children")?;
    refuse(missing(v, "deadline"), at, "missing field deadline")?;
    for (k915, x916) in v.as_object().into_iter().flatten() {
        let at917 = &At::Key(at, k915);
        match k915.as_str() {
            "operation_id" => {
                check_operation_id(x916, at917)?;
            }
            "tenant_id" => {
                check_tenant_id(x916, at917)?;
            }
            "idempotency_key" => {
                refuse(!(x916.is_string()), at917, "not string")?;
                refuse(chars_below(x916, 1), at917, "shorter than 1 characters")?;
                refuse(chars_above(x916, 256), at917, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x916, at917)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x916, at917).is_ok())
                    + usize::from(x916.is_null());
                refuse(
                    matched != 1,
                    at917,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x916, at917)?;
            }
            "requested_completion" => {
                check_requested_completion(x916, at917)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x916, at917).is_ok())
                    + usize::from(x916.is_null());
                refuse(
                    matched != 1,
                    at917,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x916, at917).is_ok())
                    + usize::from(x916.is_null());
                refuse(
                    matched != 1,
                    at917,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x916.is_array()), at917, "not array")?;
                for (i, x918) in x916.as_array().into_iter().flatten().enumerate() {
                    let at919 = &At::Index(at917, i);
                    check_internal_operation_child(x918, at919)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x916)), at917, "not integer")?;
            }
            _ => {
                return at917.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "global_revision"),
        at,
        "missing field global_revision",
    )?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k920, x921) in v.as_object().into_iter().flatten() {
        let at922 = &At::Key(at, k920);
        match k920.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x921)), at922, "not integer")?;
                refuse(below(x921, 1), at922, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x921, at922)?;
            }
            _ => {
                return at922.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_event_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "current_revision"),
        at,
        "missing field current_revision",
    )?;
    refuse(missing(v, "events"), at, "missing field events")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k923, x924) in v.as_object().into_iter().flatten() {
        let at925 = &At::Key(at, k923);
        match k923.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x924)), at925, "not integer")?;
                refuse(below(x924, 0), at925, "below 0")?;
            }
            "events" => {
                refuse(!(x924.is_array()), at925, "not array")?;
                for (i, x926) in x924.as_array().into_iter().flatten().enumerate() {
                    let at927 = &At::Index(at925, i);
                    check_operation_event(x926, at927)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x924) || x924.is_null()),
                    at925,
                    "not integer or null",
                )?;
            }
            _ => {
                return at925.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k928, x929) in v.as_object().into_iter().flatten() {
        let at930 = &At::Key(at, k928);
        match k928.as_str() {
            "error" => {
                check_internal_error(x929, at930)?;
            }
            _ => {
                return at930.fail("unknown field");
            }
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

fn check_operation_lease(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k931, x932) in v.as_object().into_iter().flatten() {
        let at933 = &At::Key(at, k931);
        match k931.as_str() {
            "operation_id" => {
                check_operation_id(x932, at933)?;
            }
            "holder" => {
                refuse(!(x932.is_string()), at933, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x932)), at933, "not integer")?;
                refuse(below(x932, 1), at933, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x932)), at933, "not integer")?;
            }
            _ => {
                return at933.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k934, x935) in v.as_object().into_iter().flatten() {
        let at936 = &At::Key(at, k934);
        match k934.as_str() {
            "holder" => {
                refuse(!(x935.is_string()), at936, "not string")?;
                refuse(chars_below(x935, 1), at936, "shorter than 1 characters")?;
                refuse(chars_above(x935, 256), at936, "longer than 256 characters")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x935)), at936, "not integer")?;
                refuse(below(x935, 1), at936, "below 1")?;
                refuse(above(x935, 3600), at936, "above 3600")?;
            }
            _ => {
                return at936.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("validating" | "checkpointing" | "distributing" | "finalizing")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("accepted" | "running" | "completed" | "failed" | "reconciling")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_update_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "lease_fence"), at, "missing field lease_fence")?;
    refuse(missing(v, "status"), at, "missing field status")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(
        missing(v, "artifact_progress"),
        at,
        "missing field artifact_progress",
    )?;
    refuse(
        missing(v, "sandbox_progress"),
        at,
        "missing field sandbox_progress",
    )?;
    refuse(missing(v, "children"), at, "missing field children")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k937, x938) in v.as_object().into_iter().flatten() {
        let at939 = &At::Key(at, k937);
        match k937.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x938)), at939, "not integer")?;
                refuse(below(x938, 1), at939, "below 1")?;
            }
            "holder" => {
                refuse(!(x938.is_string()), at939, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x938)), at939, "not integer")?;
                refuse(below(x938, 1), at939, "below 1")?;
            }
            "status" => {
                check_operation_status(x938, at939)?;
            }
            "phase" => {
                check_operation_phase(x938, at939)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x938, at939).is_ok())
                    + usize::from(x938.is_null());
                refuse(
                    matched != 1,
                    at939,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x938, at939).is_ok())
                    + usize::from(x938.is_null());
                refuse(
                    matched != 1,
                    at939,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x938.is_array()), at939, "not array")?;
                for (i, x940) in x938.as_array().into_iter().flatten().enumerate() {
                    let at941 = &At::Index(at939, i);
                    check_internal_operation_child(x940, at941)?;
                }
            }
            "result" => {
                refuse(
                    !(x938.is_object() || x938.is_null()),
                    at939,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x938, at939).is_ok())
                    + usize::from(x938.is_null());
                refuse(
                    matched != 1,
                    at939,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at939.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k942, x943) in v.as_object().into_iter().flatten() {
        let at944 = &At::Key(at, k942);
        match k942.as_str() {
            "copies" => {
                refuse(!(x943.is_array()), at944, "not array")?;
                for (i, x945) in x943.as_array().into_iter().flatten().enumerate() {
                    let at946 = &At::Index(at944, i);
                    check_origin_copies_answer_copies_item(x945, at946)?;
                }
            }
            _ => {
                return at944.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k947, x948) in v.as_object().into_iter().flatten() {
        let at949 = &At::Key(at, k947);
        match k947.as_str() {
            "name" => {
                refuse(!(x948.is_string()), at949, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x948.is_string() || x948.is_null()),
                    at949,
                    "not string or null",
                )?;
            }
            _ => {
                return at949.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k950, x951) in v.as_object().into_iter().flatten() {
        let at952 = &At::Key(at, k950);
        match k950.as_str() {
            "names" => {
                refuse(!(x951.is_array()), at952, "not array")?;
                refuse(items_below(x951, 1), at952, "fewer than 1 items")?;
                refuse(items_above(x951, 4096), at952, "more than 4096 items")?;
                refuse(!unique(x951), at952, "items repeat")?;
                for (i, x953) in x951.as_array().into_iter().flatten().enumerate() {
                    let at954 = &At::Index(at952, i);
                    refuse(!(x953.is_string()), at954, "not string")?;
                    refuse(chars_below(x953, 1), at954, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at952.fail("unknown field");
            }
        }
    }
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

fn check_origin_object_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_16, v),
        at,
        "does not match ^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$",
    )?;
    Ok(())
}

fn check_origin_object_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_17, v),
        at,
        "does not match ^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$",
    )?;
    Ok(())
}

fn check_parent_continuation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("continued" | "replaced"))),
        at,
        "not a value of the enumeration",
    )?;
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

fn check_pause_retention(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("archived" | "node_local"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_peer_held(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    for (k955, x956) in v.as_object().into_iter().flatten() {
        let at957 = &At::Key(at, k955);
        match k955.as_str() {
            "root" => {
                check_blob_digest(x956, at957)?;
            }
            "holders" => {
                refuse(!(x956.is_array()), at957, "not array")?;
                refuse(items_below(x956, 1), at957, "fewer than 1 items")?;
                refuse(items_above(x956, 16), at957, "more than 16 items")?;
                refuse(!unique(x956), at957, "items repeat")?;
                for (i, x958) in x956.as_array().into_iter().flatten().enumerate() {
                    let at959 = &At::Index(at957, i);
                    check_node_instance_key(x958, at959)?;
                }
            }
            _ => {
                return at957.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_peer_holder(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "endpoint_id"), at, "missing field endpoint_id")?;
    refuse(
        missing(v, "direct_addresses"),
        at,
        "missing field direct_addresses",
    )?;
    for (k960, x961) in v.as_object().into_iter().flatten() {
        let at962 = &At::Key(at, k960);
        match k960.as_str() {
            "instance" => {
                check_node_instance_key(x961, at962)?;
            }
            "endpoint_id" => {
                refuse(!(x961.is_string()), at962, "not string")?;
                refuse(chars_below(x961, 1), at962, "shorter than 1 characters")?;
                refuse(chars_above(x961, 256), at962, "longer than 256 characters")?;
            }
            "direct_addresses" => {
                refuse(!(x961.is_array()), at962, "not array")?;
                refuse(items_above(x961, 32), at962, "more than 32 items")?;
                for (i, x963) in x961.as_array().into_iter().flatten().enumerate() {
                    let at964 = &At::Index(at962, i);
                    refuse(!(x963.is_string()), at964, "not string")?;
                }
            }
            _ => {
                return at962.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pending_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k965, x966) in v.as_object().into_iter().flatten() {
        let at967 = &At::Key(at, k965);
        match k965.as_str() {
            "kind" => {
                refuse(!(x966.is_string()), at967, "not string")?;
                refuse(
                    !(matches!(x966.as_str(), Some("pending"))),
                    at967,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x966, at967)?;
            }
            "tenancy" => {
                check_tenancy(x966, at967)?;
            }
            "operation_id" => {
                check_operation_id(x966, at967)?;
            }
            _ => {
                return at967.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pending_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    refuse(missing(v, "assigned_at"), at, "missing field assigned_at")?;
    for (k968, x969) in v.as_object().into_iter().flatten() {
        let at970 = &At::Key(at, k968);
        match k968.as_str() {
            "artifact_id" => {
                check_artifact_id(x969, at970)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x969, at970)?;
            }
            "source" => {
                check_node_instance_key(x969, at970)?;
            }
            "resume_mode" => {
                check_resume_mode(x969, at970)?;
            }
            "operation_id" => {
                check_operation_id(x969, at970)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x969)), at970, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x969)), at970, "not integer")?;
            }
            _ => {
                return at970.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_published_image(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "role"), at, "missing field role")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "filesystem"), at, "missing field filesystem")?;
    refuse(
        missing(v, "object_compression"),
        at,
        "missing field object_compression",
    )?;
    for (k971, x972) in v.as_object().into_iter().flatten() {
        let at973 = &At::Key(at, k971);
        match k971.as_str() {
            "role" => {
                check_published_image_role(x972, at973)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x972, at973)?;
            }
            "filesystem" => {
                check_template_filesystem(x972, at973)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x972, at973).is_ok())
                    + usize::from(x972.is_null());
                refuse(
                    matched != 1,
                    at973,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at973.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_published_image_role(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("disk" | "upper" | "lower" | "metadata"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_published_startup_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "snapshot_artifact_id"),
        at,
        "missing field snapshot_artifact_id",
    )?;
    refuse(missing(v, "snapshot_of"), at, "missing field snapshot_of")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    for (k974, x975) in v.as_object().into_iter().flatten() {
        let at976 = &At::Key(at, k974);
        match k974.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x975, at976)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x975, at976)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x975)), at976, "not integer")?;
                refuse(below(x975, 1), at976, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x975)), at976, "not integer")?;
                refuse(below(x975, 128), at976, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x975, at976)?;
            }
            _ => {
                return at976.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k977, x978) in v.as_object().into_iter().flatten() {
        let at979 = &At::Key(at, k977);
        match k977.as_str() {
            "digest" => {
                check_node_image_digest(x978, at979)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x978)), at979, "not integer")?;
                refuse(below(x978, 1), at979, "below 1")?;
            }
            "copy" => {
                refuse(!(x978.is_string()), at979, "not string")?;
                refuse(!fits(&RE_4, x978), at979, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at979.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k980, x981) in v.as_object().into_iter().flatten() {
        let at982 = &At::Key(at, k980);
        match k980.as_str() {
            "toolkits" => {
                refuse(!(x981.is_array()), at982, "not array")?;
                for (i, x983) in x981.as_array().into_iter().flatten().enumerate() {
                    let at984 = &At::Index(at982, i);
                    check_pushed_toolkit(x983, at984)?;
                }
            }
            _ => {
                return at982.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x985) in v.as_array().into_iter().flatten().enumerate() {
        let at986 = &At::Index(at, i);
        check_remote_memory_backend(x985, at986)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x987) in v.as_array().into_iter().flatten().enumerate() {
        let at988 = &At::Index(at, i);
        check_rootfs_realization(x987, at988)?;
    }
    Ok(())
}

fn check_quota_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("off" | "approx"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_range_discovery_coverage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "providers"), at, "missing field providers")?;
    refuse(missing(v, "partial"), at, "missing field partial")?;
    refuse(
        missing(v, "publication_root"),
        at,
        "missing field publication_root",
    )?;
    refuse(
        missing(v, "blob_document"),
        at,
        "missing field blob_document",
    )?;
    for (k989, x990) in v.as_object().into_iter().flatten() {
        let at991 = &At::Key(at, k989);
        match k989.as_str() {
            "publication_root" => {
                refuse(!(x990.is_boolean()), at991, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x990.is_boolean()), at991, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x990.is_string()), at991, "not string")?;
                refuse(!fits(&RE_1, x990), at991, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x990.is_array()), at991, "not array")?;
                refuse(items_above(x990, 8), at991, "more than 8 items")?;
                for (i, x992) in x990.as_array().into_iter().flatten().enumerate() {
                    let at993 = &At::Index(at991, i);
                    check_range_provider_hint(x992, at993)?;
                }
            }
            "partial" => {
                refuse(!(x990.is_boolean()), at991, "not boolean")?;
                refuse(!(x990.as_bool() == Some(true)), at991, "not true")?;
            }
            _ => {
                return at991.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_discovery_interest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "blob"), at, "missing field blob")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "publication_root"),
        at,
        "missing field publication_root",
    )?;
    refuse(
        missing(v, "blob_document"),
        at,
        "missing field blob_document",
    )?;
    for (k994, x995) in v.as_object().into_iter().flatten() {
        let at996 = &At::Key(at, k994);
        match k994.as_str() {
            "publication_root" => {
                refuse(!(x995.is_boolean()), at996, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x995.is_boolean()), at996, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x995, at996).is_ok())
                    + usize::from(x995.is_null());
                refuse(
                    matched != 1,
                    at996,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x995.is_string()), at996, "not string")?;
                refuse(!fits(&RE_1, x995), at996, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched =
                    usize::from(check_tenant_id(x995, at996).is_ok()) + usize::from(x995.is_null());
                refuse(
                    matched != 1,
                    at996,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x995.is_string()), at996, "not string")?;
                refuse(chars_below(x995, 1), at996, "shorter than 1 characters")?;
                refuse(chars_above(x995, 240), at996, "longer than 240 characters")?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x995, at996).is_ok())
                    + usize::from(x995.is_null());
                refuse(
                    matched != 1,
                    at996,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at996.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_discovery_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "consumer_endpoint"),
        at,
        "missing field consumer_endpoint",
    )?;
    refuse(missing(v, "interests"), at, "missing field interests")?;
    refuse(
        missing(v, "member_cursor"),
        at,
        "missing field member_cursor",
    )?;
    for (k997, x998) in v.as_object().into_iter().flatten() {
        let at999 = &At::Key(at, k997);
        match k997.as_str() {
            "consumer_endpoint" => {
                refuse(!(x998.is_string()), at999, "not string")?;
                refuse(chars_below(x998, 1), at999, "shorter than 1 characters")?;
                refuse(chars_above(x998, 256), at999, "longer than 256 characters")?;
            }
            "member_cursor" => {
                refuse(
                    !(x998.is_string() || x998.is_null()),
                    at999,
                    "not string or null",
                )?;
                refuse(chars_above(x998, 256), at999, "longer than 256 characters")?;
            }
            "interests" => {
                refuse(!(x998.is_array()), at999, "not array")?;
                refuse(items_above(x998, 64), at999, "more than 64 items")?;
                for (i, x1000) in x998.as_array().into_iter().flatten().enumerate() {
                    let at1001 = &At::Index(at999, i);
                    check_range_discovery_interest(x1000, at1001)?;
                }
            }
            _ => {
                return at999.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_discovery_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "interests"), at, "missing field interests")?;
    refuse(missing(v, "members"), at, "missing field members")?;
    refuse(
        missing(v, "next_member_cursor"),
        at,
        "missing field next_member_cursor",
    )?;
    for (k1002, x1003) in v.as_object().into_iter().flatten() {
        let at1004 = &At::Key(at, k1002);
        match k1002.as_str() {
            "members" => {
                refuse(!(x1003.is_array()), at1004, "not array")?;
                refuse(items_above(x1003, 256), at1004, "more than 256 items")?;
                for (i, x1005) in x1003.as_array().into_iter().flatten().enumerate() {
                    let at1006 = &At::Index(at1004, i);
                    check_range_peer_member(x1005, at1006)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1003.is_string() || x1003.is_null()),
                    at1004,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1003, 256),
                    at1004,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1003.is_array()), at1004, "not array")?;
                refuse(items_above(x1003, 64), at1004, "more than 64 items")?;
                for (i, x1007) in x1003.as_array().into_iter().flatten().enumerate() {
                    let at1008 = &At::Index(at1004, i);
                    check_range_discovery_coverage(x1007, at1008)?;
                }
            }
            _ => {
                return at1004.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_peer_member(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "identity"), at, "missing field identity")?;
    refuse(
        missing(v, "expires_at_unix_seconds"),
        at,
        "missing field expires_at_unix_seconds",
    )?;
    for (k1009, x1010) in v.as_object().into_iter().flatten() {
        let at1011 = &At::Key(at, k1009);
        match k1009.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1010, at1011)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1010)), at1011, "not integer")?;
                refuse(below(x1010, 0), at1011, "below 0")?;
            }
            _ => {
                return at1011.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_provider_hint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "identity"), at, "missing field identity")?;
    refuse(
        missing(v, "direct_addresses"),
        at,
        "missing field direct_addresses",
    )?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "sequence"), at, "missing field sequence")?;
    refuse(
        missing(v, "available_read_permits"),
        at,
        "missing field available_read_permits",
    )?;
    refuse(
        missing(v, "available_buffer_bytes"),
        at,
        "missing field available_buffer_bytes",
    )?;
    refuse(
        missing(v, "expires_at_unix_seconds"),
        at,
        "missing field expires_at_unix_seconds",
    )?;
    for (k1012, x1013) in v.as_object().into_iter().flatten() {
        let at1014 = &At::Key(at, k1012);
        match k1012.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1013, at1014)?;
            }
            "direct_addresses" => {
                refuse(!(x1013.is_array()), at1014, "not array")?;
                refuse(items_above(x1013, 32), at1014, "more than 32 items")?;
                for (i, x1015) in x1013.as_array().into_iter().flatten().enumerate() {
                    let at1016 = &At::Index(at1014, i);
                    refuse(!(x1015.is_string()), at1016, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1013.is_string()), at1014, "not string")?;
                refuse(
                    !fits(&RE_18, x1013),
                    at1014,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1013.is_string()), at1014, "not string")?;
                refuse(
                    !fits(&RE_18, x1013),
                    at1014,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1013)), at1014, "not integer")?;
                refuse(below(x1013, 0), at1014, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1013)), at1014, "not integer")?;
                refuse(below(x1013, 0), at1014, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1013)), at1014, "not integer")?;
                refuse(below(x1013, 0), at1014, "below 0")?;
            }
            _ => {
                return at1014.fail("unknown field");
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

fn check_ready_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "object_url"), at, "missing field object_url")?;
    refuse(
        missing(v, "object_access_expires_at"),
        at,
        "missing field object_access_expires_at",
    )?;
    for (k1017, x1018) in v.as_object().into_iter().flatten() {
        let at1019 = &At::Key(at, k1017);
        match k1017.as_str() {
            "artifact_id" => {
                check_artifact_id(x1018, at1019)?;
            }
            "kind" => {
                check_artifact_kind(x1018, at1019)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1018, at1019)?;
            }
            "tenant_id" => {
                check_tenant_id(x1018, at1019)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1018.is_string()), at1019, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1018.is_string()), at1019, "not string")?;
                refuse(chars_below(x1018, 1), at1019, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1018, at1019)?;
            }
            "agent_wire" => {
                check_agent_wire(x1018, at1019)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1018, at1019).is_ok())
                    + usize::from(x1018.is_null());
                refuse(
                    matched != 1,
                    at1019,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1018, at1019)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1018) || x1018.is_null()),
                    at1019,
                    "not integer or null",
                )?;
                refuse(below(x1018, 1), at1019, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1018) || x1018.is_null()),
                    at1019,
                    "not integer or null",
                )?;
                refuse(below(x1018, 1), at1019, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1018) || x1018.is_null()),
                    at1019,
                    "not integer or null",
                )?;
                refuse(below(x1018, 1), at1019, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1018)), at1019, "not integer")?;
                refuse(below(x1018, 1), at1019, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1018.is_string()), at1019, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1018)), at1019, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1018, at1019).is_ok())
                    + usize::from(x1018.is_null());
                refuse(
                    matched != 1,
                    at1019,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1018, at1019).is_ok())
                    + usize::from(x1018.is_null());
                refuse(
                    matched != 1,
                    at1019,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1018.is_array()), at1019, "not array")?;
                refuse(items_above(x1018, 8), at1019, "more than 8 items")?;
                for (i, x1020) in x1018.as_array().into_iter().flatten().enumerate() {
                    let at1021 = &At::Index(at1019, i);
                    check_peer_holder(x1020, at1021)?;
                }
            }
            _ => {
                return at1019.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reap_lease(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    refuse(
        missing(v, "observer_resumed_at"),
        at,
        "missing field observer_resumed_at",
    )?;
    for (k1022, x1023) in v.as_object().into_iter().flatten() {
        let at1024 = &At::Key(at, k1022);
        match k1022.as_str() {
            "cell_id" => {
                refuse(!(x1023.is_string()), at1024, "not string")?;
            }
            "holder" => {
                refuse(!(x1023.is_string()), at1024, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
                refuse(below(x1023, 1), at1024, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
            }
            _ => {
                return at1024.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reap_lease_claim(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(
        missing(v, "lease_ttl_secs"),
        at,
        "missing field lease_ttl_secs",
    )?;
    for (k1025, x1026) in v.as_object().into_iter().flatten() {
        let at1027 = &At::Key(at, k1025);
        match k1025.as_str() {
            "holder" => {
                refuse(!(x1026.is_string()), at1027, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1026)), at1027, "not integer")?;
                refuse(below(x1026, 1), at1027, "below 1")?;
                refuse(above(x1026, 300), at1027, "above 300")?;
            }
            _ => {
                return at1027.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_recovery_binding(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1028, x1029) in v.as_object().into_iter().flatten() {
        let at1030 = &At::Key(at, k1028);
        match k1028.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1029, at1030)?;
            }
            "tenancy" => {
                check_tenancy(x1029, at1030)?;
            }
            "operation_id" => {
                check_operation_id(x1029, at1030)?;
            }
            _ => {
                return at1030.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_redis_degrade_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("local_rate_limit" | "fail_closed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_registered_startup_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "object_url"), at, "missing field object_url")?;
    for (k1031, x1032) in v.as_object().into_iter().flatten() {
        let at1033 = &At::Key(at, k1031);
        match k1031.as_str() {
            "artifact_id" => {
                check_artifact_id(x1032, at1033)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1032, at1033)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1032.is_string()), at1033, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1032.is_string()), at1033, "not string")?;
                refuse(chars_below(x1032, 1), at1033, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1032, at1033)?;
            }
            "agent_wire" => {
                check_agent_wire(x1032, at1033)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1032, at1033)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1032)), at1033, "not integer")?;
                refuse(below(x1032, 1), at1033, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1032)), at1033, "not integer")?;
                refuse(below(x1032, 1), at1033, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1032)), at1033, "not integer")?;
                refuse(below(x1032, 1), at1033, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1032)), at1033, "not integer")?;
                refuse(below(x1032, 1), at1033, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1032.is_string()), at1033, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1032, at1033).is_ok())
                    + usize::from(x1032.is_null());
                refuse(
                    matched != 1,
                    at1033,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1032, at1033).is_ok())
                    + usize::from(x1032.is_null());
                refuse(
                    matched != 1,
                    at1033,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1033.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_registered_template_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "startups"), at, "missing field startups")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    refuse(missing(v, "runtime"), at, "missing field runtime")?;
    for (k1034, x1035) in v.as_object().into_iter().flatten() {
        let at1036 = &At::Key(at, k1034);
        match k1034.as_str() {
            "runtime" => {
                refuse(!(x1035.is_object()), at1036, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1035, at1036)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1035, at1036)?;
            }
            "origin" => {
                refuse(!(x1035.is_string()), at1036, "not string")?;
                refuse(chars_below(x1035, 1), at1036, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1035, 128),
                    at1036,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1035.is_string()), at1036, "not string")?;
                refuse(chars_below(x1035, 1), at1036, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1035.is_array()), at1036, "not array")?;
                refuse(items_above(x1035, 4096), at1036, "more than 4096 items")?;
                for (i, x1037) in x1035.as_array().into_iter().flatten().enumerate() {
                    let at1038 = &At::Index(at1036, i);
                    check_object_copy_ref(x1037, at1038)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1035.is_array()), at1036, "not array")?;
                refuse(items_above(x1035, 5), at1036, "more than 5 items")?;
                for (i, x1039) in x1035.as_array().into_iter().flatten().enumerate() {
                    let at1040 = &At::Index(at1036, i);
                    refuse(!(x1039.is_object()), at1040, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1035, at1036)?;
            }
            "startups" => {
                refuse(!(x1035.is_array()), at1036, "not array")?;
                refuse(items_above(x1035, 8), at1036, "more than 8 items")?;
                for (i, x1041) in x1035.as_array().into_iter().flatten().enumerate() {
                    let at1042 = &At::Index(at1036, i);
                    check_registered_startup_ref(x1041, at1042)?;
                }
            }
            "level" => {
                check_distribution_level(x1035, at1036)?;
            }
            "flat_disk" => {
                refuse(!(x1035.is_boolean()), at1036, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1035.is_boolean()), at1036, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1035, at1036)?;
            }
            "kernel" => {
                check_tools_kernel(x1035, at1036)?;
            }
            _ => {
                return at1036.fail("unknown field");
            }
        }
    }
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
    for (i, x1043) in v.as_array().into_iter().flatten().enumerate() {
        let at1044 = &At::Index(at, i);
        check_remote_memory_backend(x1043, at1044)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k1045, x1046) in v.as_object().into_iter().flatten() {
        let at1047 = &At::Key(at, k1045);
        match k1045.as_str() {
            "kind" => {
                refuse(!(x1046.is_string()), at1047, "not string")?;
                refuse(
                    !(matches!(x1046.as_str(), Some("remote"))),
                    at1047,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x1046.is_array()), at1047, "not array")?;
                refuse(items_below(x1046, 1), at1047, "fewer than 1 items")?;
                refuse(items_above(x1046, 5), at1047, "more than 5 items")?;
                for (i, x1048) in x1046.as_array().into_iter().flatten().enumerate() {
                    let at1049 = &At::Index(at1047, i);
                    check_source_class(x1048, at1049)?;
                }
            }
            _ => {
                return at1047.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1050, x1051) in v.as_object().into_iter().flatten() {
        let at1052 = &At::Key(at, k1050);
        match k1050.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1051, at1052)?;
            }
            "stale" => {
                refuse(!(x1051.is_array()), at1052, "not array")?;
                refuse(items_above(x1051, 4096), at1052, "more than 4096 items")?;
                for (i, x1053) in x1051.as_array().into_iter().flatten().enumerate() {
                    let at1054 = &At::Index(at1052, i);
                    check_origin_object_name(x1053, at1054)?;
                }
            }
            _ => {
                return at1052.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_commit_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("committed" | "stale" | "pending" | "superseded" | "deleted" | "stale_copies")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_replica_commit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "round"), at, "missing field round")?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k1055, x1056) in v.as_object().into_iter().flatten() {
        let at1057 = &At::Key(at, k1055);
        match k1055.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1056, at1057)?;
            }
            "tenancy" => {
                check_tenancy(x1056, at1057)?;
            }
            "round" => {
                refuse(!(is_integer(x1056)), at1057, "not integer")?;
                refuse(below(x1056, 1), at1057, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1056, at1057)?;
            }
            "artifact" => {
                check_archive_artifact(x1056, at1057)?;
            }
            "resume_mode" => {
                check_resume_mode(x1056, at1057)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1056, at1057)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1056)), at1057, "not integer")?;
            }
            _ => {
                return at1057.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_period_secs(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 30), at, "below 30")?;
    Ok(())
}

fn check_replica_release_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1058, x1059) in v.as_object().into_iter().flatten() {
        let at1060 = &At::Key(at, k1058);
        match k1058.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1059, at1060)?;
            }
            _ => {
                return at1060.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_release_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("released" | "superseded"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_replica_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    for (k1061, x1062) in v.as_object().into_iter().flatten() {
        let at1063 = &At::Key(at, k1061);
        match k1061.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1062, at1063)?;
            }
            "tenancy" => {
                check_tenancy(x1062, at1063)?;
            }
            _ => {
                return at1063.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_requested_completion(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "archive_committed"
                    | "children_terminal"
                    | "children_terminal_and_artifact_ready"
                    | "artifact_ready"
                    | "template_registered"
                    | "migration_settled"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_resource_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    for (k1064, x1065) in v.as_object().into_iter().flatten() {
        let at1066 = &At::Key(at, k1064);
        match k1064.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 1), at1066, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 1), at1066, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 1), at1066, "below 1")?;
            }
            _ => {
                return at1066.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restart_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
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
    for (k1067, x1068) in v.as_object().into_iter().flatten() {
        let at1069 = &At::Key(at, k1067);
        match k1067.as_str() {
            "operation_id" => {
                refuse(!(x1068.is_string()), at1069, "not string")?;
                refuse(!fits(&RE_4, x1068), at1069, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1068.is_string()), at1069, "not string")?;
                refuse(!fits(&RE_4, x1068), at1069, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1068)), at1069, "not integer")?;
                refuse(below(x1068, 0), at1069, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1068)), at1069, "not integer")?;
                refuse(below(x1068, 0), at1069, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1068)), at1069, "not integer")?;
                refuse(below(x1068, 100), at1069, "below 100")?;
                refuse(above(x1068, 1860000), at1069, "above 1860000")?;
            }
            _ => {
                return at1069.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_activation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("run" | "pause"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_restore_expiry(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("fresh" | "inherited"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_restore_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k1070, x1071) in v.as_object().into_iter().flatten() {
        let at1072 = &At::Key(at, k1070);
        match k1070.as_str() {
            "family" => {
                refuse(!(x1071.is_string()), at1072, "not string")?;
                refuse(chars_below(x1071, 1), at1072, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1071, 512),
                    at1072,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1071)), at1072, "not integer")?;
                refuse(below(x1071, 0), at1072, "below 0")?;
            }
            "virt" => {
                check_virt(x1071, at1072)?;
            }
            _ => {
                return at1072.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resume_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(
        missing(v, "expect_artifact_id"),
        at,
        "missing field expect_artifact_id",
    )?;
    refuse(
        missing(v, "expect_tenancy"),
        at,
        "missing field expect_tenancy",
    )?;
    refuse(missing(v, "target"), at, "missing field target")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k1073, x1074) in v.as_object().into_iter().flatten() {
        let at1075 = &At::Key(at, k1073);
        match k1073.as_str() {
            "command" => {
                refuse(!(x1074.is_string()), at1075, "not string")?;
                refuse(
                    !(matches!(x1074.as_str(), Some("resume"))),
                    at1075,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1074, at1075)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1074, at1075)?;
            }
            "target" => {
                check_node_instance_key(x1074, at1075)?;
            }
            "operation_id" => {
                check_operation_id(x1074, at1075)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1074)), at1075, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1074, at1075)?;
            }
            _ => {
                return at1075.fail("unknown field");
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

fn check_revert_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1076, x1077) in v.as_object().into_iter().flatten() {
        let at1078 = &At::Key(at, k1076);
        match k1076.as_str() {
            "command" => {
                refuse(!(x1077.is_string()), at1078, "not string")?;
                refuse(
                    !(matches!(x1077.as_str(), Some("revert"))),
                    at1078,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1077, at1078)?;
            }
            "tenancy" => {
                check_tenancy(x1077, at1078)?;
            }
            "operation_id" => {
                check_operation_id(x1077, at1078)?;
            }
            _ => {
                return at1078.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_chain_base(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "layers"), at, "missing field layers")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    refuse(missing(v, "image_size"), at, "missing field image_size")?;
    for (k1079, x1080) in v.as_object().into_iter().flatten() {
        let at1081 = &At::Key(at, k1079);
        match k1079.as_str() {
            "layers" => {
                refuse(!(is_integer(x1080)), at1081, "not integer")?;
                refuse(below(x1080, 0), at1081, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1080, at1081)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1080)), at1081, "not integer")?;
                refuse(below(x1080, 1), at1081, "below 1")?;
            }
            _ => {
                return at1081.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_chain_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "document_digest"),
        at,
        "missing field document_digest",
    )?;
    for (k1082, x1083) in v.as_object().into_iter().flatten() {
        let at1084 = &At::Key(at, k1082);
        match k1082.as_str() {
            "document_digest" => {
                check_manifest_digest(x1083, at1084)?;
            }
            _ => {
                return at1084.fail("unknown field");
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
    for (i, x1085) in v.as_array().into_iter().flatten().enumerate() {
        let at1086 = &At::Index(at, i);
        check_rootfs_realization(x1085, at1086)?;
    }
    Ok(())
}

fn check_sandbox_anchor(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_active_anchor(v, at).is_ok())
        + usize::from(check_archived_anchor(v, at).is_ok())
        + usize::from(check_deleted_anchor(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_sandbox_anchor_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "anchors"), at, "missing field anchors")?;
    for (k1087, x1088) in v.as_object().into_iter().flatten() {
        let at1089 = &At::Key(at, k1087);
        match k1087.as_str() {
            "anchors" => {
                refuse(!(x1088.is_array()), at1089, "not array")?;
                for (i, x1090) in x1088.as_array().into_iter().flatten().enumerate() {
                    let at1091 = &At::Index(at1089, i);
                    check_sandbox_anchor(x1090, at1091)?;
                }
            }
            _ => {
                return at1089.fail("unknown field");
            }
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
    for (k1092, x1093) in v.as_object().into_iter().flatten() {
        let at1094 = &At::Key(at, k1092);
        match k1092.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1093, at1094)?;
            }
            "samples" => {
                refuse(!(x1093.is_array()), at1094, "not array")?;
                for (i, x1095) in x1093.as_array().into_iter().flatten().enumerate() {
                    let at1096 = &At::Index(at1094, i);
                    check_sandbox_diagnostics_sample(x1095, at1096)?;
                }
            }
            "truncated" => {
                refuse(!(x1093.is_boolean()), at1094, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1093.is_array()), at1094, "not array")?;
                for (i, x1097) in x1093.as_array().into_iter().flatten().enumerate() {
                    let at1098 = &At::Index(at1094, i);
                    check_sandbox_sentry_report(x1097, at1098)?;
                }
            }
            _ => {
                return at1094.fail("unknown field");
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
    for (k1099, x1100) in v.as_object().into_iter().flatten() {
        let at1101 = &At::Key(at, k1099);
        match k1099.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 1), at1101, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 1), at1101, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 1), at1101, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1100, at1101)?;
            }
            "template_ref" => {
                refuse(!(x1100.is_string()), at1101, "not string")?;
            }
            _ => {
                return at1101.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1102, x1103) in v.as_object().into_iter().flatten() {
        let at1104 = &At::Key(at, k1102);
        match k1102.as_str() {
            "enabled" => {
                refuse(!(x1103.is_boolean()), at1104, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 1), at1104, "below 1")?;
                refuse(above(x1103, 60), at1104, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 1), at1104, "below 1")?;
                refuse(above(x1103, 32), at1104, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
                refuse(above(x1103, 100), at1104, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1103.is_boolean()), at1104, "not boolean")?;
            }
            _ => {
                return at1104.fail("unknown field");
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
    for (k1105, x1106) in v.as_object().into_iter().flatten() {
        let at1107 = &At::Key(at, k1105);
        match k1105.as_str() {
            "execution_id" => {
                refuse(!(x1106.is_string()), at1107, "not string")?;
                refuse(!fits(&RE_4, x1106), at1107, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 0), at1107, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1106, at1107)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1106, at1107)?;
            }
            _ => {
                return at1107.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_end_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "disk_pressure"
                    | "oom_killed"
                    | "vmm_exited"
                    | "hook_aborted"
                    | "backing_lost"
                    | "host_lost"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_envd_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_count"), at, "missing field cpu_count")?;
    refuse(missing(v, "cpu_used_pct"), at, "missing field cpu_used_pct")?;
    refuse(missing(v, "mem_total"), at, "missing field mem_total")?;
    refuse(missing(v, "mem_used"), at, "missing field mem_used")?;
    for (k1108, x1109) in v.as_object().into_iter().flatten() {
        let at1110 = &At::Key(at, k1108);
        match k1108.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1109)), at1110, "not integer")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1109.is_number()), at1110, "not number")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1109)), at1110, "not integer")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1109)), at1110, "not integer")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1109)), at1110, "not integer")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1109)), at1110, "not integer")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1109)), at1110, "not integer")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            _ => {
                return at1110.fail("unknown field");
            }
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
    for (k1111, x1112) in v.as_object().into_iter().flatten() {
        let at1113 = &At::Key(at, k1111);
        match k1111.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1112.is_array()), at1113, "not array")?;
                refuse(items_above(x1112, 32), at1113, "more than 32 items")?;
                for (i, x1114) in x1112.as_array().into_iter().flatten().enumerate() {
                    let at1115 = &At::Index(at1113, i);
                    check_guest_oom_kill(x1114, at1115)?;
                }
            }
            "supervised" => {
                refuse(!(x1112.is_array()), at1113, "not array")?;
                refuse(items_above(x1112, 32), at1113, "more than 32 items")?;
                for (i, x1116) in x1112.as_array().into_iter().flatten().enumerate() {
                    let at1117 = &At::Index(at1113, i);
                    check_guest_supervised_command(x1116, at1117)?;
                }
            }
            "hooks" => {
                refuse(!(x1112.is_array()), at1113, "not array")?;
                refuse(items_above(x1112, 2), at1113, "more than 2 items")?;
                for (i, x1118) in x1112.as_array().into_iter().flatten().enumerate() {
                    let at1119 = &At::Index(at1113, i);
                    check_guest_hook_run(x1118, at1119)?;
                }
            }
            _ => {
                return at1113.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1120, x1121) in v.as_object().into_iter().flatten() {
        let at1122 = &At::Key(at, k1120);
        match k1120.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1121)), at1122, "not integer")?;
                refuse(below(x1121, 0), at1122, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1121)), at1122, "not integer")?;
                refuse(below(x1121, 0), at1122, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1121)), at1122, "not integer")?;
                refuse(below(x1121, 0), at1122, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1121)), at1122, "not integer")?;
                refuse(below(x1121, 0), at1122, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1121)), at1122, "not integer")?;
                refuse(below(x1121, 0), at1122, "below 0")?;
            }
            _ => {
                return at1122.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_19, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1123, x1124) in v.as_object().into_iter().flatten() {
        let at1125 = &At::Key(at, k1123);
        match k1123.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1124, at1125).is_ok())
                    + usize::from(x1124.is_null());
                refuse(
                    matched != 1,
                    at1125,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1124, at1125).is_ok())
                    + usize::from(x1124.is_null());
                refuse(
                    matched != 1,
                    at1125,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1125.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1126, x1127) in v.as_object().into_iter().flatten() {
        let at1128 = &At::Key(at, k1126);
        match k1126.as_str() {
            "early_kill" => {
                refuse(!(x1127.is_boolean()), at1128, "not boolean")?;
            }
            _ => {
                return at1128.fail("unknown field");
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
    for (k1129, x1130) in v.as_object().into_iter().flatten() {
        let at1131 = &At::Key(at, k1129);
        match k1129.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1130)), at1131, "not integer")?;
                refuse(below(x1130, 0), at1131, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1130)), at1131, "not integer")?;
                refuse(below(x1130, 0), at1131, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1130)), at1131, "not integer")?;
                refuse(below(x1130, 0), at1131, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1130)), at1131, "not integer")?;
                refuse(below(x1130, 0), at1131, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1130)), at1131, "not integer")?;
                refuse(below(x1130, 0), at1131, "below 0")?;
            }
            _ => {
                return at1131.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_progress(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running_source" | "archive_committed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_restore_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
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
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1132, x1133) in v.as_object().into_iter().flatten() {
        let at1134 = &At::Key(at, k1132);
        match k1132.as_str() {
            "template_ref" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
                refuse(chars_below(x1133, 1), at1134, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1133, 256),
                    at1134,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1133, at1134)?;
            }
            "backend" => {
                check_node_backend(x1133, at1134)?;
            }
            "cpu_template" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
                refuse(chars_below(x1133, 1), at1134, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1133, at1134)?;
            }
            "class" => {
                check_sandbox_class(x1133, at1134)?;
            }
            "limits" => {
                check_sandbox_limits(x1133, at1134)?;
            }
            "labels" => {
                refuse(!(x1133.is_object()), at1134, "not object")?;
                for (k1135, x1136) in x1133.as_object().into_iter().flatten() {
                    let at1137 = &At::Key(at1134, k1135);
                    refuse(!(x1136.is_string()), at1137, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1133, at1134)?;
            }
            "effective_network" => {
                check_node_effective_network(x1133, at1134)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 0), at1134, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 0), at1134, "below 0")?;
                refuse(above(x1133, 4294967294), at1134, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1133, at1134)?;
            }
            "env" => {
                refuse(!(x1133.is_object()), at1134, "not object")?;
                refuse(fields_above(x1133, 256), at1134, "more than 256 fields")?;
                for (k1138, x1139) in x1133.as_object().into_iter().flatten() {
                    let at1140 = &At::Key(at1134, k1138);
                    refuse(!(x1139.is_string()), at1140, "not string")?;
                    refuse(
                        chars_above(x1139, 32768),
                        at1140,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 1), at1134, "below 1")?;
                refuse(above(x1133, 32), at1134, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1133, at1134)?;
            }
            "mounts" => {
                refuse(!(x1133.is_array()), at1134, "not array")?;
                refuse(items_above(x1133, 64), at1134, "more than 64 items")?;
                for (i, x1141) in x1133.as_array().into_iter().flatten().enumerate() {
                    let at1142 = &At::Index(at1134, i);
                    check_node_mount_declaration(x1141, at1142)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1133, at1134)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1133.is_array()), at1134, "not array")?;
                refuse(items_above(x1133, 8), at1134, "more than 8 items")?;
                for (i, x1143) in x1133.as_array().into_iter().flatten().enumerate() {
                    let at1144 = &At::Index(at1134, i);
                    check_node_toolkit_mount(x1143, at1144)?;
                }
            }
            "export_path" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
                refuse(chars_below(x1133, 2), at1134, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1133, 4096),
                    at1134,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1133.is_array()), at1134, "not array")?;
                refuse(items_above(x1133, 16), at1134, "more than 16 items")?;
                for (i, x1145) in x1133.as_array().into_iter().flatten().enumerate() {
                    let at1146 = &At::Index(at1134, i);
                    check_node_export(x1145, at1146)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1133, at1134)?;
            }
            _ => {
                return at1134.fail("unknown field");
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
    for (k1147, x1148) in v.as_object().into_iter().flatten() {
        let at1149 = &At::Key(at, k1147);
        match k1147.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1148, at1149)?;
            }
            "container" => {
                refuse(!(x1148.is_string()), at1149, "not string")?;
                refuse(
                    chars_above(x1148, 1024),
                    at1149,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1148.is_string()), at1149, "not string")?;
                refuse(
                    chars_above(x1148, 1048576),
                    at1149,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1148.is_string()), at1149, "not string")?;
                refuse(
                    chars_above(x1148, 65536),
                    at1149,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1148, at1149)?;
            }
            "error" => {
                refuse(!(x1148.is_string()), at1149, "not string")?;
                refuse(
                    chars_above(x1148, 1024),
                    at1149,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1149.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1150, x1151) in v.as_object().into_iter().flatten() {
        let at1152 = &At::Key(at, k1150);
        match k1150.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1151, at1152)?;
            }
            "sentries" => {
                refuse(!(x1151.is_array()), at1152, "not array")?;
                refuse(items_above(x1151, 64), at1152, "more than 64 items")?;
                for (i, x1153) in x1151.as_array().into_iter().flatten().enumerate() {
                    let at1154 = &At::Index(at1152, i);
                    check_sandbox_sentry_dump(x1153, at1154)?;
                }
            }
            _ => {
                return at1152.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1155, x1156) in v.as_object().into_iter().flatten() {
        let at1157 = &At::Key(at, k1155);
        match k1155.as_str() {
            "containers" => {
                refuse(!(x1156.is_array()), at1157, "not array")?;
                refuse(items_above(x1156, 64), at1157, "more than 64 items")?;
                for (i, x1158) in x1156.as_array().into_iter().flatten().enumerate() {
                    let at1159 = &At::Index(at1157, i);
                    refuse(!(x1158.is_string()), at1159, "not string")?;
                    refuse(
                        chars_above(x1158, 1024),
                        at1159,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1157.fail("unknown field");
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
    for (k1160, x1161) in v.as_object().into_iter().flatten() {
        let at1162 = &At::Key(at, k1160);
        match k1160.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1161.is_boolean()), at1162, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1161.is_array()), at1162, "not array")?;
                refuse(items_above(x1161, 1024), at1162, "more than 1024 items")?;
                for (i, x1163) in x1161.as_array().into_iter().flatten().enumerate() {
                    let at1164 = &At::Index(at1162, i);
                    check_sandbox_sentry_stuck(x1163, at1164)?;
                }
            }
            _ => {
                return at1162.fail("unknown field");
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
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "name" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(
                    chars_above(x1166, 128),
                    at1167,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(
                    !(matches!(x1166.as_str(), Some("counter" | "gauge"))),
                    at1167,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1166.is_object()), at1167, "not object")?;
                for (k1168, x1169) in x1166.as_object().into_iter().flatten() {
                    let at1170 = &At::Key(at1167, k1168);
                    refuse(!(x1169.is_string()), at1170, "not string")?;
                    refuse(
                        chars_above(x1169, 256),
                        at1170,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
            }
            _ => {
                return at1167.fail("unknown field");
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
    for (k1171, x1172) in v.as_object().into_iter().flatten() {
        let at1173 = &At::Key(at, k1171);
        match k1171.as_str() {
            "execution_id" => {
                refuse(!(x1172.is_string()), at1173, "not string")?;
                refuse(!fits(&RE_4, x1172), at1173, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1172, at1173)?;
            }
            "container" => {
                refuse(!(x1172.is_string()), at1173, "not string")?;
                refuse(
                    chars_above(x1172, 1024),
                    at1173,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1172.is_string()), at1173, "not string")?;
                refuse(
                    chars_above(x1172, 65536),
                    at1173,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1172.is_array()), at1173, "not array")?;
                refuse(items_above(x1172, 4096), at1173, "more than 4096 items")?;
                for (i, x1174) in x1172.as_array().into_iter().flatten().enumerate() {
                    let at1175 = &At::Index(at1173, i);
                    check_sandbox_sentry_metric(x1174, at1175)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1172, at1173)?;
            }
            "error" => {
                refuse(!(x1172.is_string()), at1173, "not string")?;
                refuse(
                    chars_above(x1172, 1024),
                    at1173,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1173.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1176, x1177) in v.as_object().into_iter().flatten() {
        let at1178 = &At::Key(at, k1176);
        match k1176.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1177)), at1178, "not integer")?;
                refuse(below(x1177, 0), at1178, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1177)), at1178, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1177)), at1178, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1177)), at1178, "not integer")?;
            }
            "comm" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
                refuse(chars_above(x1177, 64), at1178, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1177)), at1178, "not integer")?;
                refuse(below(x1177, 0), at1178, "below 0")?;
            }
            "request" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
                refuse(chars_above(x1177, 64), at1178, "longer than 64 characters")?;
            }
            _ => {
                return at1178.fail("unknown field");
            }
        }
    }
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
    for (k1179, x1180) in v.as_object().into_iter().flatten() {
        let at1181 = &At::Key(at, k1179);
        match k1179.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1180, at1181)?;
            }
            "execution_id" => {
                check_execution_id(x1180, at1181)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1180)), at1181, "not integer")?;
                refuse(below(x1180, 0), at1181, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1180, at1181)?;
            }
            "network" => {
                check_sandbox_network_usage(x1180, at1181)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1180, at1181)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1180, at1181)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1180)), at1181, "not integer")?;
                refuse(below(x1180, 0), at1181, "below 0")?;
            }
            _ => {
                return at1181.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1182, x1183) in v.as_object().into_iter().flatten() {
        let at1184 = &At::Key(at, k1182);
        match k1182.as_str() {
            "artifact_id" => {
                check_artifact_id(x1183, at1184)?;
            }
            "tenant_id" => {
                check_tenant_id(x1183, at1184)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1183.is_string()), at1184, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1183.is_string()), at1184, "not string")?;
                refuse(chars_below(x1183, 1), at1184, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1183, at1184)?;
            }
            "agent_wire" => {
                check_agent_wire(x1183, at1184)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1183, at1184).is_ok())
                    + usize::from(x1183.is_null());
                refuse(
                    matched != 1,
                    at1184,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1183, at1184)?;
            }
            "origin" => {
                check_node_instance_key(x1183, at1184)?;
            }
            "operation_id" => {
                check_operation_id(x1183, at1184)?;
            }
            _ => {
                return at1184.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1185, x1186) in v.as_object().into_iter().flatten() {
        let at1187 = &At::Key(at, k1185);
        match k1185.as_str() {
            "key_id" => {
                refuse(!(x1186.is_string()), at1187, "not string")?;
                refuse(
                    !fits(&RE_20, x1186),
                    at1187,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1186.is_string()), at1187, "not string")?;
                refuse(chars_below(x1186, 38), at1187, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1186, 131072),
                    at1187,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_21, x1186),
                    at1187,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1187.fail("unknown field");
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

fn check_snapshot_reuse(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("once" | "many"))),
        at,
        "not a value of the enumeration",
    )?;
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

fn check_startup_snapshot_of(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("source" | "version"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_store_archive_abandon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "abandon"), at, "missing field abandon")?;
    for (k1188, x1189) in v.as_object().into_iter().flatten() {
        let at1190 = &At::Key(at, k1188);
        match k1188.as_str() {
            "caller" => {
                check_node_instance_key(x1189, at1190)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1189, at1190)?;
            }
            _ => {
                return at1190.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1191, x1192) in v.as_object().into_iter().flatten() {
        let at1193 = &At::Key(at, k1191);
        match k1191.as_str() {
            "caller" => {
                check_node_instance_key(x1192, at1193)?;
            }
            "commit" => {
                check_archive_commit_request(x1192, at1193)?;
            }
            _ => {
                return at1193.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1194, x1195) in v.as_object().into_iter().flatten() {
        let at1196 = &At::Key(at, k1194);
        match k1194.as_str() {
            "templates" => {
                refuse(!(x1195.is_array()), at1196, "not array")?;
                refuse(items_above(x1195, 1024), at1196, "more than 1024 items")?;
                for (i, x1197) in x1195.as_array().into_iter().flatten().enumerate() {
                    let at1198 = &At::Index(at1196, i);
                    check_registered_template_ref(x1197, at1198)?;
                }
            }
            _ => {
                return at1196.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1199, x1200) in v.as_object().into_iter().flatten() {
        let at1201 = &At::Key(at, k1199);
        match k1199.as_str() {
            "caller" => {
                check_node_instance_key(x1200, at1201)?;
            }
            "request" => {
                check_handoff_commit_request(x1200, at1201)?;
            }
            _ => {
                return at1201.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1202, x1203) in v.as_object().into_iter().flatten() {
        let at1204 = &At::Key(at, k1202);
        match k1202.as_str() {
            "caller" => {
                check_node_instance_key(x1203, at1204)?;
            }
            "commit" => {
                check_replica_commit_request(x1203, at1204)?;
            }
            _ => {
                return at1204.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1205, x1206) in v.as_object().into_iter().flatten() {
        let at1207 = &At::Key(at, k1205);
        match k1205.as_str() {
            "caller" => {
                check_node_instance_key(x1206, at1207)?;
            }
            "release" => {
                check_replica_release_request(x1206, at1207)?;
            }
            _ => {
                return at1207.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_distribution(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reader"), at, "missing field reader")?;
    refuse(missing(v, "distribution"), at, "missing field distribution")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    for (k1208, x1209) in v.as_object().into_iter().flatten() {
        let at1210 = &At::Key(at, k1208);
        match k1208.as_str() {
            "reader" => {
                check_tenant_id(x1209, at1210)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1209, at1210).is_ok())
                    + usize::from(x1209.is_null());
                refuse(
                    matched != 1,
                    at1210,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1209.is_boolean()), at1210, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1209.is_boolean()), at1210, "not boolean")?;
            }
            _ => {
                return at1210.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_page_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_store_template_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1211, x1212) in v.as_object().into_iter().flatten() {
        let at1213 = &At::Key(at, k1211);
        match k1211.as_str() {
            "templates" => {
                refuse(!(x1212.is_array()), at1213, "not array")?;
                for (i, x1214) in x1212.as_array().into_iter().flatten().enumerate() {
                    let at1215 = &At::Index(at1213, i);
                    check_store_template_record(x1214, at1215)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1212, at1213).is_ok())
                    + usize::from(x1212.is_null());
                refuse(
                    matched != 1,
                    at1213,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1213.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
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
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    refuse(missing(v, "distribution"), at, "missing field distribution")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "created"), at, "missing field created")?;
    refuse(missing(v, "start"), at, "missing field start")?;
    refuse(missing(v, "startups"), at, "missing field startups")?;
    refuse(
        missing(v, "startup_artifacts"),
        at,
        "missing field startup_artifacts",
    )?;
    refuse(missing(v, "runtime"), at, "missing field runtime")?;
    for (k1216, x1217) in v.as_object().into_iter().flatten() {
        let at1218 = &At::Key(at, k1216);
        match k1216.as_str() {
            "runtime" => {
                refuse(!(x1217.is_object()), at1218, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1217, at1218)?;
            }
            "owner" => {
                check_tenant_id(x1217, at1218)?;
            }
            "name" => {
                refuse(!(x1217.is_string()), at1218, "not string")?;
                refuse(
                    !fits(&RE_22, x1217),
                    at1218,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1217)), at1218, "not integer")?;
                refuse(below(x1217, 1), at1218, "below 1")?;
                refuse(above(x1217, 4294967295), at1218, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1217, at1218)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1217, at1218)?;
            }
            "origin" => {
                refuse(!(x1217.is_string()), at1218, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1217.is_string()), at1218, "not string")?;
                refuse(chars_below(x1217, 1), at1218, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1217.is_array()), at1218, "not array")?;
                refuse(items_above(x1217, 4096), at1218, "more than 4096 items")?;
                for (i, x1219) in x1217.as_array().into_iter().flatten().enumerate() {
                    let at1220 = &At::Index(at1218, i);
                    check_object_copy_ref(x1219, at1220)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1217.is_array()), at1218, "not array")?;
                refuse(items_above(x1217, 5), at1218, "more than 5 items")?;
                for (i, x1221) in x1217.as_array().into_iter().flatten().enumerate() {
                    let at1222 = &At::Index(at1218, i);
                    refuse(!(x1221.is_object()), at1222, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1217)), at1218, "not integer")?;
                refuse(below(x1217, 0), at1218, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1217, at1218).is_ok())
                    + usize::from(x1217.is_null());
                refuse(
                    matched != 1,
                    at1218,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1217.is_boolean()), at1218, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1217.is_boolean()), at1218, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1217)), at1218, "not integer")?;
            }
            "created" => {
                refuse(!(x1217.is_boolean()), at1218, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1217, at1218).is_ok())
                    + usize::from(x1217.is_null());
                refuse(
                    matched != 1,
                    at1218,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1217.is_array()), at1218, "not array")?;
                refuse(items_above(x1217, 8), at1218, "more than 8 items")?;
                for (i, x1223) in x1217.as_array().into_iter().flatten().enumerate() {
                    let at1224 = &At::Index(at1218, i);
                    check_template_startup(x1223, at1224)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1217.is_array()), at1218, "not array")?;
                refuse(items_above(x1217, 8), at1218, "more than 8 items")?;
                for (i, x1225) in x1217.as_array().into_iter().flatten().enumerate() {
                    let at1226 = &At::Index(at1218, i);
                    check_internal_artifact_record(x1225, at1226)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1217.is_array()), at1218, "not array")?;
                refuse(items_above(x1217, 16), at1218, "more than 16 items")?;
                for (i, x1227) in x1217.as_array().into_iter().flatten().enumerate() {
                    let at1228 = &At::Index(at1218, i);
                    check_template_mount_slot(x1227, at1228)?;
                }
            }
            "tools" => {
                check_template_tools(x1217, at1218)?;
            }
            _ => {
                return at1218.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "created_by"), at, "missing field created_by")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(
        missing(v, "durable_location"),
        at,
        "missing field durable_location",
    )?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    refuse(missing(v, "runtime"), at, "missing field runtime")?;
    for (k1229, x1230) in v.as_object().into_iter().flatten() {
        let at1231 = &At::Key(at, k1229);
        match k1229.as_str() {
            "runtime" => {
                refuse(!(x1230.is_object()), at1231, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1230, at1231)?;
            }
            "owner" => {
                check_tenant_id(x1230, at1231)?;
            }
            "name" => {
                refuse(!(x1230.is_string()), at1231, "not string")?;
                refuse(
                    !fits(&RE_22, x1230),
                    at1231,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1230.is_string()), at1231, "not string")?;
            }
            "backend" => {
                check_node_backend(x1230, at1231)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1230, at1231)?;
            }
            "origin" => {
                refuse(!(x1230.is_string()), at1231, "not string")?;
                refuse(chars_below(x1230, 1), at1231, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1230, 128),
                    at1231,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1230.is_string()), at1231, "not string")?;
                refuse(chars_below(x1230, 1), at1231, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1230.is_array()), at1231, "not array")?;
                refuse(items_above(x1230, 4096), at1231, "more than 4096 items")?;
                refuse(!unique(x1230), at1231, "items repeat")?;
                for (i, x1232) in x1230.as_array().into_iter().flatten().enumerate() {
                    let at1233 = &At::Index(at1231, i);
                    check_manifest_digest(x1232, at1233)?;
                }
            }
            "copies" => {
                refuse(!(x1230.is_array()), at1231, "not array")?;
                refuse(items_above(x1230, 4096), at1231, "more than 4096 items")?;
                for (i, x1234) in x1230.as_array().into_iter().flatten().enumerate() {
                    let at1235 = &At::Index(at1231, i);
                    check_object_copy_ref(x1234, at1235)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1230.is_array()), at1231, "not array")?;
                refuse(items_above(x1230, 5), at1231, "more than 5 items")?;
                for (i, x1236) in x1230.as_array().into_iter().flatten().enumerate() {
                    let at1237 = &At::Index(at1231, i);
                    refuse(!(x1236.is_object()), at1237, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1230)), at1231, "not integer")?;
                refuse(below(x1230, 0), at1231, "below 0")?;
            }
            "grants" => {
                refuse(!(x1230.is_array()), at1231, "not array")?;
                refuse(items_above(x1230, 1024), at1231, "more than 1024 items")?;
                refuse(!unique(x1230), at1231, "items repeat")?;
                for (i, x1238) in x1230.as_array().into_iter().flatten().enumerate() {
                    let at1239 = &At::Index(at1231, i);
                    check_tenant_id(x1238, at1239)?;
                }
            }
            "start" => {
                check_template_start(x1230, at1231)?;
            }
            "startup" => {
                check_template_startup(x1230, at1231)?;
            }
            "mount_slots" => {
                refuse(!(x1230.is_array()), at1231, "not array")?;
                refuse(items_above(x1230, 16), at1231, "more than 16 items")?;
                for (i, x1240) in x1230.as_array().into_iter().flatten().enumerate() {
                    let at1241 = &At::Index(at1231, i);
                    check_template_mount_slot(x1240, at1241)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x1230, at1231)?;
            }
            _ => {
                return at1231.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_startup_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    refuse(missing(v, "startup"), at, "missing field startup")?;
    for (k1242, x1243) in v.as_object().into_iter().flatten() {
        let at1244 = &At::Key(at, k1242);
        match k1242.as_str() {
            "owner" => {
                check_tenant_id(x1243, at1244)?;
            }
            "template" => {
                check_artifact_id(x1243, at1244)?;
            }
            "startup" => {
                check_template_startup(x1243, at1244)?;
            }
            _ => {
                return at1244.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1245, x1246) in v.as_object().into_iter().flatten() {
        let at1247 = &At::Key(at, k1245);
        match k1245.as_str() {
            "id" => {
                check_artifact_id(x1246, at1247)?;
            }
            "tenant_id" => {
                check_tenant_id(x1246, at1247)?;
            }
            "state" => {
                check_store_toolkit_state(x1246, at1247)?;
            }
            "description" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(
                    chars_above(x1246, 1024),
                    at1247,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1246, at1247)?;
            }
            "pushed" => {
                refuse(!(x1246.is_boolean()), at1247, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1246, at1247)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1246)), at1247, "not integer")?;
                refuse(below(x1246, 1), at1247, "below 1")?;
            }
            "error" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(
                    chars_above(x1246, 4096),
                    at1247,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1246, at1247)?;
            }
            "copy" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(!fits(&RE_4, x1246), at1247, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1246)), at1247, "not integer")?;
            }
            _ => {
                return at1247.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1248, x1249) in v.as_object().into_iter().flatten() {
        let at1250 = &At::Key(at, k1248);
        match k1248.as_str() {
            "description" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(
                    chars_above(x1249, 1024),
                    at1250,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1249, at1250)?;
            }
            "pushed" => {
                refuse(!(x1249.is_boolean()), at1250, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1249, at1250)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1249)), at1250, "not integer")?;
                refuse(below(x1249, 1), at1250, "below 1")?;
            }
            "origin" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(chars_below(x1249, 1), at1250, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1249, 256),
                    at1250,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(
                    chars_above(x1249, 4096),
                    at1250,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1250.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1251, x1252) in v.as_object().into_iter().flatten() {
        let at1253 = &At::Key(at, k1251);
        match k1251.as_str() {
            "toolkits" => {
                refuse(!(x1252.is_array()), at1253, "not array")?;
                for (i, x1254) in x1252.as_array().into_iter().flatten().enumerate() {
                    let at1255 = &At::Index(at1253, i);
                    check_store_toolkit(x1254, at1255)?;
                }
            }
            "hosts" => {
                refuse(!(x1252.is_array()), at1253, "not array")?;
                refuse(items_above(x1252, 256), at1253, "more than 256 items")?;
                for (i, x1256) in x1252.as_array().into_iter().flatten().enumerate() {
                    let at1257 = &At::Index(at1253, i);
                    check_toolkit_host(x1256, at1257)?;
                }
            }
            _ => {
                return at1253.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("building" | "ready" | "failed" | "deleted")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_store_warm_failure_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "failure"), at, "missing field failure")?;
    for (k1258, x1259) in v.as_object().into_iter().flatten() {
        let at1260 = &At::Key(at, k1258);
        match k1258.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1259, at1260).is_ok())
                    + usize::from(x1259.is_null());
                refuse(
                    matched != 1,
                    at1260,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1260.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_warm_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    refuse(missing(v, "last_failure"), at, "missing field last_failure")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k1261, x1262) in v.as_object().into_iter().flatten() {
        let at1263 = &At::Key(at, k1261);
        match k1261.as_str() {
            "tenant_id" => {
                check_tenant_id(x1262, at1263)?;
            }
            "id" => {
                check_warm_profile_id(x1262, at1263)?;
            }
            "source" => {
                check_warm_source(x1262, at1263)?;
            }
            "count" => {
                refuse(!(is_integer(x1262)), at1263, "not integer")?;
                refuse(below(x1262, 1), at1263, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1262)), at1263, "not integer")?;
                refuse(below(x1262, 0), at1263, "below 0")?;
            }
            "network" => {
                check_network_input(x1262, at1263)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1262, at1263).is_ok())
                    + usize::from(x1262.is_null());
                refuse(
                    matched != 1,
                    at1263,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1262)), at1263, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1262)), at1263, "not integer")?;
            }
            _ => {
                return at1263.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_warm_profile_set(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    refuse(missing(v, "budget"), at, "missing field budget")?;
    for (k1264, x1265) in v.as_object().into_iter().flatten() {
        let at1266 = &At::Key(at, k1264);
        match k1264.as_str() {
            "source" => {
                check_warm_source(x1265, at1266)?;
            }
            "count" => {
                refuse(!(is_integer(x1265)), at1266, "not integer")?;
                refuse(below(x1265, 1), at1266, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1265)), at1266, "not integer")?;
                refuse(below(x1265, 0), at1266, "below 0")?;
            }
            "network" => {
                check_network_input(x1265, at1266)?;
            }
            "budget" => {
                refuse(
                    !(is_integer(x1265) || x1265.is_null()),
                    at1266,
                    "not integer or null",
                )?;
                refuse(below(x1265, 0), at1266, "below 0")?;
            }
            _ => {
                return at1266.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1267, x1268) in v.as_object().into_iter().flatten() {
        let at1269 = &At::Key(at, k1267);
        match k1267.as_str() {
            "kind" => {
                refuse(!(x1268.is_string()), at1269, "not string")?;
                refuse(
                    !(matches!(x1268.as_str(), Some("tcp"))),
                    at1269,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1268)), at1269, "not integer")?;
                refuse(below(x1268, 1), at1269, "below 1")?;
                refuse(above(x1268, 65535), at1269, "above 65535")?;
            }
            _ => {
                return at1269.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "entries"), at, "missing field entries")?;
    refuse(missing(v, "complete"), at, "missing field complete")?;
    for (k1270, x1271) in v.as_object().into_iter().flatten() {
        let at1272 = &At::Key(at, k1270);
        match k1270.as_str() {
            "generation" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
                refuse(below(x1271, 0), at1272, "below 0")?;
            }
            "entries" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                for (i, x1273) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1274 = &At::Index(at1272, i);
                    check_template_catalog_entry(x1273, at1274)?;
                }
            }
            "complete" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            _ => {
                return at1272.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_entry(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "latest"), at, "missing field latest")?;
    refuse(
        missing(v, "ready_snapshot"),
        at,
        "missing field ready_snapshot",
    )?;
    for (k1275, x1276) in v.as_object().into_iter().flatten() {
        let at1277 = &At::Key(at, k1275);
        match k1275.as_str() {
            "owner" => {
                check_tenant_id(x1276, at1277)?;
            }
            "name" => {
                refuse(!(x1276.is_string()), at1277, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1276, at1277)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1276, at1277).is_ok())
                    + usize::from(x1276.is_null());
                refuse(
                    matched != 1,
                    at1277,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1277.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_page_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_template_catalog_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "entries"), at, "missing field entries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1278, x1279) in v.as_object().into_iter().flatten() {
        let at1280 = &At::Key(at, k1278);
        match k1278.as_str() {
            "generation" => {
                refuse(!(is_integer(x1279)), at1280, "not integer")?;
                refuse(below(x1279, 0), at1280, "below 0")?;
            }
            "entries" => {
                refuse(!(x1279.is_array()), at1280, "not array")?;
                for (i, x1281) in x1279.as_array().into_iter().flatten().enumerate() {
                    let at1282 = &At::Index(at1280, i);
                    check_template_catalog_entry(x1281, at1282)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1279, at1280).is_ok())
                    + usize::from(x1279.is_null());
                refuse(
                    matched != 1,
                    at1280,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1280.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    refuse(missing(v, "published"), at, "missing field published")?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k1283, x1284) in v.as_object().into_iter().flatten() {
        let at1285 = &At::Key(at, k1283);
        match k1283.as_str() {
            "record" => {
                check_store_template_record(x1284, at1285)?;
            }
            "published" => {
                refuse(!(x1284.is_boolean()), at1285, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 1024), at1285, "more than 1024 items")?;
                for (i, x1286) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1287 = &At::Index(at1285, i);
                    check_tenant_id(x1286, at1287)?;
                }
            }
            "ready" => {
                refuse(!(x1284.is_boolean()), at1285, "not boolean")?;
            }
            _ => {
                return at1285.fail("unknown field");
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

fn check_template_filesystem(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ext4" | "erofs" | "whole_disk"))),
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
    for (k1288, x1289) in v.as_object().into_iter().flatten() {
        let at1290 = &At::Key(at, k1288);
        match k1288.as_str() {
            "action" => {
                check_template_hook_action(x1289, at1290)?;
            }
            "mode" => {
                check_template_hook_mode(x1289, at1290)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1289, at1290)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
                refuse(below(x1289, 100), at1290, "below 100")?;
                refuse(above(x1289, 600000), at1290, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1289, at1290)?;
            }
            _ => {
                return at1290.fail("unknown field");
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
    for (k1291, x1292) in v.as_object().into_iter().flatten() {
        let at1293 = &At::Key(at, k1291);
        match k1291.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1292, at1293)?;
            }
            "after_restore" => {
                check_template_hook(x1292, at1293)?;
            }
            _ => {
                return at1293.fail("unknown field");
            }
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
    for (k1294, x1295) in v.as_object().into_iter().flatten() {
        let at1296 = &At::Key(at, k1294);
        match k1294.as_str() {
            "probe" => {
                check_template_liveness_probe(x1295, at1296)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1295)), at1296, "not integer")?;
                refuse(below(x1295, 1000), at1296, "below 1000")?;
                refuse(above(x1295, 600000), at1296, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1295)), at1296, "not integer")?;
                refuse(below(x1295, 100), at1296, "below 100")?;
                refuse(above(x1295, 60000), at1296, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1295)), at1296, "not integer")?;
                refuse(below(x1295, 1), at1296, "below 1")?;
                refuse(above(x1295, 100), at1296, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1295)), at1296, "not integer")?;
                refuse(below(x1295, 0), at1296, "below 0")?;
                refuse(above(x1295, 3600000), at1296, "above 3600000")?;
            }
            _ => {
                return at1296.fail("unknown field");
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
    for (k1297, x1298) in v.as_object().into_iter().flatten() {
        let at1299 = &At::Key(at, k1297);
        match k1297.as_str() {
            "name" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(chars_above(x1298, 32), at1299, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x1298),
                    at1299,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(chars_below(x1298, 2), at1299, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1298, 4096),
                    at1299,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(chars_above(x1298, 64), at1299, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x1298),
                    at1299,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(chars_below(x1298, 1), at1299, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1298, 256),
                    at1299,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1298, at1299)?;
            }
            "required" => {
                refuse(!(x1298.is_boolean()), at1299, "not boolean")?;
            }
            _ => {
                return at1299.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_publish_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    for (k1300, x1301) in v.as_object().into_iter().flatten() {
        let at1302 = &At::Key(at, k1300);
        match k1300.as_str() {
            "request" => {
                check_node_template_publish_request(x1301, at1302)?;
            }
            "backend" => {
                check_node_backend(x1301, at1302)?;
            }
            "name" => {
                refuse(!(x1301.is_string()), at1302, "not string")?;
                refuse(
                    !fits(&RE_22, x1301),
                    at1302,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1301, at1302)?;
            }
            "grants" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 1024), at1302, "more than 1024 items")?;
                refuse(!unique(x1301), at1302, "items repeat")?;
                for (i, x1303) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1304 = &At::Index(at1302, i);
                    check_tenant_id(x1303, at1304)?;
                }
            }
            "start" => {
                check_template_start(x1301, at1302)?;
            }
            "startup" => {
                check_published_startup_plan(x1301, at1302)?;
            }
            _ => {
                return at1302.fail("unknown field");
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
    for (k1305, x1306) in v.as_object().into_iter().flatten() {
        let at1307 = &At::Key(at, k1305);
        match k1305.as_str() {
            "probe" => {
                check_readiness_probe(x1306, at1307)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1306)), at1307, "not integer")?;
                refuse(below(x1306, 100), at1307, "below 100")?;
                refuse(above(x1306, 60000), at1307, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1306)), at1307, "not integer")?;
                refuse(below(x1306, 1), at1307, "below 1")?;
                refuse(above(x1306, 1800), at1307, "above 1800")?;
            }
            _ => {
                return at1307.fail("unknown field");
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
    for (k1308, x1309) in v.as_object().into_iter().flatten() {
        let at1310 = &At::Key(at, k1308);
        match k1308.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            _ => {
                return at1310.fail("unknown field");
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
    for (k1311, x1312) in v.as_object().into_iter().flatten() {
        let at1313 = &At::Key(at, k1311);
        match k1311.as_str() {
            "stop" => {
                check_application_stop(x1312, at1313)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1312)), at1313, "not integer")?;
                refuse(below(x1312, 0), at1313, "below 0")?;
                refuse(above(x1312, 4294967294), at1313, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1312.is_array()), at1313, "not array")?;
                refuse(items_below(x1312, 1), at1313, "fewer than 1 items")?;
                refuse(items_above(x1312, 256), at1313, "more than 256 items")?;
                for (i, x1314) in x1312.as_array().into_iter().flatten().enumerate() {
                    let at1315 = &At::Index(at1313, i);
                    refuse(!(x1314.is_string()), at1315, "not string")?;
                    refuse(chars_below(x1314, 1), at1315, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1314, 4096),
                        at1315,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1312.is_object()), at1313, "not object")?;
                refuse(fields_above(x1312, 128), at1313, "more than 128 fields")?;
                for (k1316, x1317) in x1312.as_object().into_iter().flatten() {
                    let at1318 = &At::Key(at1313, k1316);
                    refuse(!(x1317.is_string()), at1318, "not string")?;
                    refuse(
                        chars_above(x1317, 32768),
                        at1318,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1312, at1313).is_ok())
                    + usize::from(x1312.is_null());
                refuse(
                    matched != 1,
                    at1313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1312, at1313).is_ok())
                    + usize::from(x1312.is_null());
                refuse(
                    matched != 1,
                    at1313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1312, at1313)?;
            }
            "liveness" => {
                check_template_liveness(x1312, at1313)?;
            }
            "restart" => {
                check_template_restart(x1312, at1313)?;
            }
            "envd" => {
                refuse(!(x1312.is_boolean()), at1313, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1312.is_boolean()), at1313, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1312, at1313)?;
            }
            "disk_atime" => {
                check_disk_atime(x1312, at1313)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1312)), at1313, "not integer")?;
                refuse(below(x1312, 1), at1313, "below 1")?;
                refuse(above(x1312, 1048576), at1313, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1312, at1313)?;
            }
            _ => {
                return at1313.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "built_at"), at, "missing field built_at")?;
    refuse(missing(v, "producer"), at, "missing field producer")?;
    for (k1319, x1320) in v.as_object().into_iter().flatten() {
        let at1321 = &At::Key(at, k1319);
        match k1319.as_str() {
            "artifact_id" => {
                check_artifact_id(x1320, at1321)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1320)), at1321, "not integer")?;
                refuse(below(x1320, 1), at1321, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1320)), at1321, "not integer")?;
                refuse(below(x1320, 128), at1321, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1320, at1321)?;
            }
            "class" => {
                check_node_class(x1320, at1321)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1320.is_string()), at1321, "not string")?;
                refuse(
                    !fits(&RE_3, x1320),
                    at1321,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1320)), at1321, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1320, at1321)?;
            }
            _ => {
                return at1321.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_producer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("source" | "start"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_target_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "accepted_fence"),
        at,
        "missing field accepted_fence",
    )?;
    refuse(
        missing(v, "accepted_revision"),
        at,
        "missing field accepted_revision",
    )?;
    refuse(missing(v, "refused"), at, "missing field refused")?;
    for (k1322, x1323) in v.as_object().into_iter().flatten() {
        let at1324 = &At::Key(at, k1322);
        match k1322.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1323)), at1324, "not integer")?;
                refuse(below(x1323, 1), at1324, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1323)), at1324, "not integer")?;
                refuse(below(x1323, 1), at1324, "below 1")?;
            }
            "refused" => {
                refuse(!(x1323.is_array()), at1324, "not array")?;
                refuse(items_above(x1323, 1024), at1324, "more than 1024 items")?;
                for (i, x1325) in x1323.as_array().into_iter().flatten().enumerate() {
                    let at1326 = &At::Index(at1324, i);
                    check_template_target_refusal(x1325, at1326)?;
                }
            }
            _ => {
                return at1324.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_push(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1327, x1328) in v.as_object().into_iter().flatten() {
        let at1329 = &At::Key(at, k1327);
        match k1327.as_str() {
            "fence" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 1), at1329, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 1), at1329, "below 1")?;
            }
            "templates" => {
                refuse(!(x1328.is_array()), at1329, "not array")?;
                refuse(items_above(x1328, 1024), at1329, "more than 1024 items")?;
                for (i, x1330) in x1328.as_array().into_iter().flatten().enumerate() {
                    let at1331 = &At::Index(at1329, i);
                    check_registered_template_ref(x1330, at1331)?;
                }
            }
            "toolkits" => {
                refuse(!(x1328.is_array()), at1329, "not array")?;
                refuse(items_above(x1328, 8192), at1329, "more than 8192 items")?;
                for (i, x1332) in x1328.as_array().into_iter().flatten().enumerate() {
                    let at1333 = &At::Index(at1329, i);
                    check_pushed_toolkit(x1332, at1333)?;
                }
            }
            "tools" => {
                refuse(!(x1328.is_array()), at1329, "not array")?;
                refuse(items_above(x1328, 256), at1329, "more than 256 items")?;
                for (i, x1334) in x1328.as_array().into_iter().flatten().enumerate() {
                    let at1335 = &At::Index(at1329, i);
                    check_tools_image(x1334, at1335)?;
                }
            }
            "kernels" => {
                refuse(!(x1328.is_array()), at1329, "not array")?;
                refuse(items_above(x1328, 256), at1329, "more than 256 items")?;
                for (i, x1336) in x1328.as_array().into_iter().flatten().enumerate() {
                    let at1337 = &At::Index(at1329, i);
                    check_tools_kernel(x1336, at1337)?;
                }
            }
            _ => {
                return at1329.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1338, x1339) in v.as_object().into_iter().flatten() {
        let at1340 = &At::Key(at, k1338);
        match k1338.as_str() {
            "artifact_id" => {
                check_artifact_id(x1339, at1340)?;
            }
            "reason" => {
                refuse(!(x1339.is_string()), at1340, "not string")?;
                refuse(
                    !(matches!(
                        x1339.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1340,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1340.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1341, x1342) in v.as_object().into_iter().flatten() {
        let at1343 = &At::Key(at, k1341);
        match k1341.as_str() {
            "release" => {
                check_tools_release_name(x1342, at1343)?;
            }
            "image" => {
                check_tools_image(x1342, at1343)?;
            }
            "kernel" => {
                check_tools_kernel(x1342, at1343)?;
            }
            _ => {
                return at1343.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenancy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_23, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,19})$",
    )?;
    Ok(())
}

fn check_tenant_archived_count(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    for (k1344, x1345) in v.as_object().into_iter().flatten() {
        let at1346 = &At::Key(at, k1344);
        match k1344.as_str() {
            "tenant_id" => {
                check_tenant_id(x1345, at1346)?;
            }
            "archived" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            _ => {
                return at1346.fail("unknown field");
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

fn check_tenant_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 63), at, "longer than 63 characters")?;
    refuse(
        !fits(&RE_10, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_tenant_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "auth_epoch"), at, "missing field auth_epoch")?;
    refuse(missing(v, "revoked"), at, "missing field revoked")?;
    refuse(missing(v, "quota_mode"), at, "missing field quota_mode")?;
    refuse(missing(v, "quota_limit"), at, "missing field quota_limit")?;
    refuse(missing(v, "quota_margin"), at, "missing field quota_margin")?;
    refuse(
        missing(v, "redis_degrade"),
        at,
        "missing field redis_degrade",
    )?;
    refuse(
        missing(v, "local_bucket_capacity"),
        at,
        "missing field local_bucket_capacity",
    )?;
    refuse(
        missing(v, "local_refill_per_second"),
        at,
        "missing field local_refill_per_second",
    )?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    refuse(
        missing(v, "archive_after_secs"),
        at,
        "missing field archive_after_secs",
    )?;
    refuse(
        missing(v, "artifact_sharing"),
        at,
        "missing field artifact_sharing",
    )?;
    refuse(missing(v, "fork_max"), at, "missing field fork_max")?;
    refuse(
        missing(v, "sandbox_vcpus_max"),
        at,
        "missing field sandbox_vcpus_max",
    )?;
    refuse(
        missing(v, "sandbox_mem_mib_max"),
        at,
        "missing field sandbox_mem_mib_max",
    )?;
    refuse(
        missing(v, "default_class"),
        at,
        "missing field default_class",
    )?;
    refuse(missing(v, "max_class"), at, "missing field max_class")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(missing(v, "virt"), at, "missing field virt")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "tenant_id" => {
                check_tenant_id(x1348, at1349)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1348, at1349)?;
            }
            "revoked" => {
                refuse(!(x1348.is_boolean()), at1349, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1348, at1349)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1348, at1349)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1348.is_number()), at1349, "not number")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1348, at1349)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1348, at1349)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1348, at1349)?;
            }
            "max_class" => {
                check_sandbox_class(x1348, at1349)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1348, at1349)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1348, at1349)?;
            }
            "virt" => {
                check_tenant_virt(x1348, at1349)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1348, at1349)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
            }
            _ => {
                return at1349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_policy_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(
        missing(v, "template_generation"),
        at,
        "missing field template_generation",
    )?;
    refuse(missing(v, "policies"), at, "missing field policies")?;
    refuse(
        missing(v, "warm_profiles"),
        at,
        "missing field warm_profiles",
    )?;
    refuse(
        missing(v, "warm_templates"),
        at,
        "missing field warm_templates",
    )?;
    for (k1350, x1351) in v.as_object().into_iter().flatten() {
        let at1352 = &At::Key(at, k1350);
        match k1350.as_str() {
            "revision" => {
                refuse(!(is_integer(x1351)), at1352, "not integer")?;
                refuse(below(x1351, 0), at1352, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1351)), at1352, "not integer")?;
                refuse(below(x1351, 0), at1352, "below 0")?;
            }
            "policies" => {
                refuse(!(x1351.is_array()), at1352, "not array")?;
                for (i, x1353) in x1351.as_array().into_iter().flatten().enumerate() {
                    let at1354 = &At::Index(at1352, i);
                    check_tenant_policy(x1353, at1354)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1351.is_array()), at1352, "not array")?;
                for (i, x1355) in x1351.as_array().into_iter().flatten().enumerate() {
                    let at1356 = &At::Index(at1352, i);
                    check_store_warm_profile(x1355, at1356)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1351.is_array()), at1352, "not array")?;
                for (i, x1357) in x1351.as_array().into_iter().flatten().enumerate() {
                    let at1358 = &At::Index(at1352, i);
                    check_warm_template_view(x1357, at1358)?;
                }
            }
            _ => {
                return at1352.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1359, x1360) in v.as_object().into_iter().flatten() {
        let at1361 = &At::Key(at, k1359);
        match k1359.as_str() {
            "tenant_id" => {
                check_tenant_id(x1360, at1361)?;
            }
            "name" => {
                check_tenant_name(x1360, at1361)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
            }
            _ => {
                return at1361.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1362, x1363) in v.as_object().into_iter().flatten() {
        let at1364 = &At::Key(at, k1362);
        match k1362.as_str() {
            "name" => {
                check_tenant_name(x1363, at1364)?;
            }
            _ => {
                return at1364.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_virt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("any" | "hardware" | "pvm"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_token_rate(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "burst_secs"), at, "missing field burst_secs")?;
    for (k1365, x1366) in v.as_object().into_iter().flatten() {
        let at1367 = &At::Key(at, k1365);
        match k1365.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1366) || x1366.is_null()),
                    at1367,
                    "not integer or null",
                )?;
                refuse(below(x1366, 1), at1367, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1366) || x1366.is_null()),
                    at1367,
                    "not integer or null",
                )?;
                refuse(below(x1366, 1), at1367, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1366)), at1367, "not integer")?;
                refuse(below(x1366, 1), at1367, "below 1")?;
                refuse(above(x1366, 3600), at1367, "above 3600")?;
            }
            _ => {
                return at1367.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1369, at1370)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1369, at1370)?;
            }
            _ => {
                return at1370.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "operation_id" => {
                check_operation_id(x1372, at1373)?;
            }
            "error" => {
                refuse(!(x1372.is_string()), at1373, "not string")?;
                refuse(
                    chars_above(x1372, 4096),
                    at1373,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_host(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 253), at, "longer than 253 characters")?;
    refuse(
        !fits(&RE_24, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_toolkit_hosts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1374, x1375) in v.as_object().into_iter().flatten() {
        let at1376 = &At::Key(at, k1374);
        match k1374.as_str() {
            "hosts" => {
                refuse(!(x1375.is_array()), at1376, "not array")?;
                refuse(items_above(x1375, 256), at1376, "more than 256 items")?;
                refuse(!unique(x1375), at1376, "items repeat")?;
                for (i, x1377) in x1375.as_array().into_iter().flatten().enumerate() {
                    let at1378 = &At::Index(at1376, i);
                    check_toolkit_host(x1377, at1378)?;
                }
            }
            _ => {
                return at1376.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1379, x1380) in v.as_object().into_iter().flatten() {
        let at1381 = &At::Key(at, k1379);
        match k1379.as_str() {
            "tenant_id" => {
                check_tenant_id(x1380, at1381)?;
            }
            "pushed" => {
                refuse(!(x1380.is_boolean()), at1381, "not boolean")?;
            }
            _ => {
                return at1381.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_ready_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k1382, x1383) in v.as_object().into_iter().flatten() {
        let at1384 = &At::Key(at, k1382);
        match k1382.as_str() {
            "operation_id" => {
                check_operation_id(x1383, at1384)?;
            }
            "digest" => {
                check_node_image_digest(x1383, at1384)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1383)), at1384, "not integer")?;
                refuse(below(x1383, 1), at1384, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1383, at1384)?;
            }
            "origin" => {
                refuse(!(x1383.is_string()), at1384, "not string")?;
                refuse(chars_below(x1383, 1), at1384, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1383, 256),
                    at1384,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1384.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1385, x1386) in v.as_object().into_iter().flatten() {
        let at1387 = &At::Key(at, k1385);
        match k1385.as_str() {
            "description" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    chars_above(x1386, 1024),
                    at1387,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1386, at1387)?;
            }
            "pushed" => {
                refuse(!(x1386.is_boolean()), at1387, "not boolean")?;
            }
            _ => {
                return at1387.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_image(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "system"), at, "missing field system")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    refuse(missing(v, "flavor"), at, "missing field flavor")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    for (k1388, x1389) in v.as_object().into_iter().flatten() {
        let at1390 = &At::Key(at, k1388);
        match k1388.as_str() {
            "system" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !(matches!(x1389.as_str(), Some("linux" | "windows" | "macos"))),
                    at1390,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !(matches!(x1389.as_str(), Some("x86_64" | "aarch64"))),
                    at1390,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !(matches!(x1389.as_str(), Some("plain" | "envd" | "agent"))),
                    at1390,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1389, at1390)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1389)), at1390, "not integer")?;
                refuse(below(x1389, 1), at1390, "below 1")?;
            }
            "format" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !(matches!(x1389.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1390,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !fits(&RE_5, x1389),
                    at1390,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1389, at1390)?;
            }
            "envd_version" => {
                check_envd_version(x1389, at1390)?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1389)), at1390, "not integer")?;
                refuse(below(x1389, 1), at1390, "below 1")?;
            }
            "copy" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(!fits(&RE_4, x1389), at1390, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1390.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_kernel(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1391, x1392) in v.as_object().into_iter().flatten() {
        let at1393 = &At::Key(at, k1391);
        match k1391.as_str() {
            "architecture" => {
                refuse(!(x1392.is_string()), at1393, "not string")?;
                refuse(
                    !(matches!(x1392.as_str(), Some("x86_64" | "aarch64"))),
                    at1393,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1392.is_string()), at1393, "not string")?;
                refuse(
                    !(matches!(x1392.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1393,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1392, at1393)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1392)), at1393, "not integer")?;
                refuse(below(x1392, 1), at1393, "below 1")?;
            }
            "release" => {
                refuse(!(x1392.is_string()), at1393, "not string")?;
                refuse(chars_below(x1392, 1), at1393, "shorter than 1 characters")?;
                refuse(chars_above(x1392, 64), at1393, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_25, x1392),
                    at1393,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1392)), at1393, "not integer")?;
                refuse(below(x1392, 1), at1393, "below 1")?;
            }
            "copy" => {
                refuse(!(x1392.is_string()), at1393, "not string")?;
                refuse(!fits(&RE_4, x1392), at1393, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1393.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1394, x1395) in v.as_object().into_iter().flatten() {
        let at1396 = &At::Key(at, k1394);
        match k1394.as_str() {
            "name" => {
                check_tools_release_name(x1395, at1396)?;
            }
            "state" => {
                check_tools_release_state(x1395, at1396)?;
            }
            "images" => {
                refuse(!(x1395.is_array()), at1396, "not array")?;
                refuse(items_below(x1395, 1), at1396, "fewer than 1 items")?;
                refuse(items_above(x1395, 16), at1396, "more than 16 items")?;
                for (i, x1397) in x1395.as_array().into_iter().flatten().enumerate() {
                    let at1398 = &At::Index(at1396, i);
                    check_tools_image(x1397, at1398)?;
                }
            }
            "kernels" => {
                refuse(!(x1395.is_array()), at1396, "not array")?;
                refuse(items_above(x1395, 8), at1396, "more than 8 items")?;
                for (i, x1399) in x1395.as_array().into_iter().flatten().enumerate() {
                    let at1400 = &At::Index(at1396, i);
                    check_tools_kernel(x1399, at1400)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1395)), at1396, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1395)), at1396, "not integer")?;
                refuse(below(x1395, 1), at1396, "below 1")?;
            }
            _ => {
                return at1396.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_26, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_tools_release_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    for (k1401, x1402) in v.as_object().into_iter().flatten() {
        let at1403 = &At::Key(at, k1401);
        match k1401.as_str() {
            "origin_id" => {
                check_origin_id(x1402, at1403)?;
            }
            "images" => {
                refuse(!(x1402.is_array()), at1403, "not array")?;
                refuse(items_below(x1402, 1), at1403, "fewer than 1 items")?;
                refuse(items_above(x1402, 16), at1403, "more than 16 items")?;
                for (i, x1404) in x1402.as_array().into_iter().flatten().enumerate() {
                    let at1405 = &At::Index(at1403, i);
                    check_tools_image(x1404, at1405)?;
                }
            }
            "kernels" => {
                refuse(!(x1402.is_array()), at1403, "not array")?;
                refuse(items_above(x1402, 8), at1403, "more than 8 items")?;
                for (i, x1406) in x1402.as_array().into_iter().flatten().enumerate() {
                    let at1407 = &At::Index(at1403, i);
                    check_tools_kernel(x1406, at1407)?;
                }
            }
            _ => {
                return at1403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("staged" | "active" | "retired"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_tools_releases(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "releases"), at, "missing field releases")?;
    for (k1408, x1409) in v.as_object().into_iter().flatten() {
        let at1410 = &At::Key(at, k1408);
        match k1408.as_str() {
            "releases" => {
                refuse(!(x1409.is_array()), at1410, "not array")?;
                refuse(items_above(x1409, 4096), at1410, "more than 4096 items")?;
                for (i, x1411) in x1409.as_array().into_iter().flatten().enumerate() {
                    let at1412 = &At::Index(at1410, i);
                    check_tools_release(x1411, at1412)?;
                }
            }
            _ => {
                return at1410.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_update_environment_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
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
    for (k1413, x1414) in v.as_object().into_iter().flatten() {
        let at1415 = &At::Key(at, k1413);
        match k1413.as_str() {
            "operation_id" => {
                refuse(!(x1414.is_string()), at1415, "not string")?;
                refuse(!fits(&RE_4, x1414), at1415, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1414.is_string()), at1415, "not string")?;
                refuse(!fits(&RE_4, x1414), at1415, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1414)), at1415, "not integer")?;
                refuse(below(x1414, 0), at1415, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1414, at1415)?;
            }
            "env" => {
                refuse(!(x1414.is_object()), at1415, "not object")?;
                refuse(fields_above(x1414, 128), at1415, "more than 128 fields")?;
                for (k1416, x1417) in x1414.as_object().into_iter().flatten() {
                    let at1418 = &At::Key(at1415, k1416);
                    refuse(!(x1417.is_string()), at1418, "not string")?;
                    refuse(
                        chars_above(x1417, 32768),
                        at1418,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1414.is_array()), at1415, "not array")?;
                refuse(items_above(x1414, 128), at1415, "more than 128 items")?;
                refuse(!unique(x1414), at1415, "items repeat")?;
                for (i, x1419) in x1414.as_array().into_iter().flatten().enumerate() {
                    let at1420 = &At::Index(at1415, i);
                    refuse(!(x1419.is_string()), at1420, "not string")?;
                    refuse(
                        chars_above(x1419, 256),
                        at1420,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1414)), at1415, "not integer")?;
                refuse(below(x1414, 0), at1415, "below 0")?;
                refuse(above(x1414, 4294967294), at1415, "above 4294967294")?;
            }
            _ => {
                return at1415.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1421, x1422) in v.as_object().into_iter().flatten() {
        let at1423 = &At::Key(at, k1421);
        match k1421.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1422)), at1423, "not integer")?;
                refuse(below(x1422, 1), at1423, "below 1")?;
                refuse(above(x1422, 32), at1423, "above 32")?;
            }
            _ => {
                return at1423.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_virt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("hardware" | "pvm"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1424, x1425) in v.as_object().into_iter().flatten() {
        let at1426 = &At::Key(at, k1424);
        match k1424.as_str() {
            "tenant_id" => {
                check_tenant_id(x1425, at1426)?;
            }
            "operation_id" => {
                check_operation_id(x1425, at1426)?;
            }
            "source" => {
                check_warm_source(x1425, at1426)?;
            }
            "key" => {
                check_warm_key(x1425, at1426)?;
            }
            _ => {
                return at1426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1427, x1428) in v.as_object().into_iter().flatten() {
        let at1429 = &At::Key(at, k1427);
        match k1427.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1428, at1429)?;
            }
            _ => {
                return at1429.fail("unknown field");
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
    for (k1430, x1431) in v.as_object().into_iter().flatten() {
        let at1432 = &At::Key(at, k1430);
        match k1430.as_str() {
            "reason" => {
                refuse(!(x1431.is_string()), at1432, "not string")?;
                refuse(
                    !(matches!(
                        x1431.as_str(),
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
                    at1432,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1431.is_string()), at1432, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1431)), at1432, "not integer")?;
            }
            _ => {
                return at1432.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 240), at, "longer than 240 characters")?;
    Ok(())
}

fn check_warm_profile_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_27, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,62}$",
    )?;
    Ok(())
}

fn check_warm_resolution(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k1433, x1434) in v.as_object().into_iter().flatten() {
        let at1435 = &At::Key(at, k1433);
        match k1433.as_str() {
            "state" => {
                check_warm_resolution_state(x1434, at1435)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1434, at1435).is_ok())
                    + usize::from(x1434.is_null());
                refuse(
                    matched != 1,
                    at1435,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1434.is_string()), at1435, "not string")?;
            }
            _ => {
                return at1435.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_resolution_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "ready" | "snapshot_not_ready" | "snapshot_not_restorable" | "template_unavailable"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_resolve_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k1436, x1437) in v.as_object().into_iter().flatten() {
        let at1438 = &At::Key(at, k1436);
        match k1436.as_str() {
            "tenant_id" => {
                check_tenant_id(x1437, at1438)?;
            }
            "source" => {
                check_warm_source(x1437, at1438)?;
            }
            _ => {
                return at1438.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1439, x1440) in v.as_object().into_iter().flatten() {
        let at1441 = &At::Key(at, k1439);
        match k1439.as_str() {
            "kind" => {
                refuse(!(x1440.is_string()), at1441, "not string")?;
                refuse(
                    !(matches!(x1440.as_str(), Some("restore"))),
                    at1441,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1440.is_string()), at1441, "not string")?;
                refuse(chars_below(x1440, 1), at1441, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1440, 256),
                    at1441,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1441.fail("unknown field");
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

fn check_warm_stock_kill_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("killed" | "taken" | "held_for_offer" | "busy" | "not_found" | "unavailable")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_stock_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "sandbox_ids"), at, "missing field sandbox_ids")?;
    for (k1442, x1443) in v.as_object().into_iter().flatten() {
        let at1444 = &At::Key(at, k1442);
        match k1442.as_str() {
            "tenant_id" => {
                check_tenant_id(x1443, at1444)?;
            }
            "sandbox_ids" => {
                refuse(!(x1443.is_array()), at1444, "not array")?;
                refuse(items_below(x1443, 1), at1444, "fewer than 1 items")?;
                refuse(items_above(x1443, 64), at1444, "more than 64 items")?;
                refuse(!unique(x1443), at1444, "items repeat")?;
                for (i, x1445) in x1443.as_array().into_iter().flatten().enumerate() {
                    let at1446 = &At::Index(at1444, i);
                    check_sandbox_id(x1445, at1446)?;
                }
            }
            _ => {
                return at1444.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1447, x1448) in v.as_object().into_iter().flatten() {
        let at1449 = &At::Key(at, k1447);
        match k1447.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1448, at1449)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1448, at1449)?;
            }
            _ => {
                return at1449.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1450, x1451) in v.as_object().into_iter().flatten() {
        let at1452 = &At::Key(at, k1450);
        match k1450.as_str() {
            "results" => {
                refuse(!(x1451.is_array()), at1452, "not array")?;
                for (i, x1453) in x1451.as_array().into_iter().flatten().enumerate() {
                    let at1454 = &At::Index(at1452, i);
                    check_warm_stock_kill_result(x1453, at1454)?;
                }
            }
            _ => {
                return at1452.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1455, x1456) in v.as_object().into_iter().flatten() {
        let at1457 = &At::Key(at, k1455);
        match k1455.as_str() {
            "sandboxes" => {
                refuse(!(x1456.is_array()), at1457, "not array")?;
                refuse(items_above(x1456, 1024), at1457, "more than 1024 items")?;
                for (i, x1458) in x1456.as_array().into_iter().flatten().enumerate() {
                    let at1459 = &At::Index(at1457, i);
                    check_warm_stock_listed(x1458, at1459)?;
                }
            }
            "truncated" => {
                refuse(!(x1456.is_boolean()), at1457, "not boolean")?;
            }
            _ => {
                return at1457.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1460, x1461) in v.as_object().into_iter().flatten() {
        let at1462 = &At::Key(at, k1460);
        match k1460.as_str() {
            "tenant_id" => {
                check_tenant_id(x1461, at1462)?;
            }
            "key" => {
                check_warm_key(x1461, at1462)?;
            }
            _ => {
                return at1462.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_listed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    refuse(
        missing(v, "ready_age_secs"),
        at,
        "missing field ready_age_secs",
    )?;
    refuse(
        missing(v, "held_for_offer"),
        at,
        "missing field held_for_offer",
    )?;
    for (k1463, x1464) in v.as_object().into_iter().flatten() {
        let at1465 = &At::Key(at, k1463);
        match k1463.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1464, at1465)?;
            }
            "node" => {
                check_node_id(x1464, at1465)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1464)), at1465, "not integer")?;
                refuse(below(x1464, 0), at1465, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1464.is_boolean()), at1465, "not boolean")?;
            }
            _ => {
                return at1465.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_template_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("latest" | "ready_snapshot"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_template_view(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    for (k1466, x1467) in v.as_object().into_iter().flatten() {
        let at1468 = &At::Key(at, k1466);
        match k1466.as_str() {
            "tenant_id" => {
                check_tenant_id(x1467, at1468)?;
            }
            "template" => {
                refuse(!(x1467.is_string()), at1468, "not string")?;
                refuse(chars_below(x1467, 1), at1468, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1467, 256),
                    at1468,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1467, at1468)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1467, at1468).is_ok())
                    + usize::from(x1467.is_null());
                refuse(
                    matched != 1,
                    at1468,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1468.fail("unknown field");
            }
        }
    }
    Ok(())
}

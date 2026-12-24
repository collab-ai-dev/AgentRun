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
        "NodeObjectCopy" => check_node_object_copy,
        "NodeObjectVerification" => check_node_object_verification,
        "NodeObjectsVerified" => check_node_objects_verified,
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
        "StartupSnapshotOf" => check_startup_snapshot_of,
        "StoreArchiveAbandon" => check_store_archive_abandon,
        "StoreArchiveCommit" => check_store_archive_commit,
        "StoreDistributedTemplates" => check_store_distributed_templates,
        "StoreHandoffCommit" => check_store_handoff_commit,
        "StoreReplicaCommit" => check_store_replica_commit,
        "StoreReplicaRelease" => check_store_replica_release,
        "StoreTemplateDistribution" => check_store_template_distribution,
        "StoreTemplatePage" => check_store_template_page,
        "StoreTemplateProofs" => check_store_template_proofs,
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
        "TemplateDiskSectors" => check_template_disk_sectors,
        "TemplateExpiryHookAbort" => check_template_expiry_hook_abort,
        "TemplateFilesystem" => check_template_filesystem,
        "TemplateFirmware" => check_template_firmware,
        "TemplateFirmwareBoot" => check_template_firmware_boot,
        "TemplateHook" => check_template_hook,
        "TemplateHookAction" => check_template_hook_action,
        "TemplateHookFailure" => check_template_hook_failure,
        "TemplateHookMode" => check_template_hook_mode,
        "TemplateHooks" => check_template_hooks,
        "TemplateKernelBoot" => check_template_kernel_boot,
        "TemplateLiveness" => check_template_liveness,
        "TemplateLivenessProbe" => check_template_liveness_probe,
        "TemplateMountSlot" => check_template_mount_slot,
        "TemplatePlatform" => check_template_platform,
        "TemplatePublishPlan" => check_template_publish_plan,
        "TemplateReadiness" => check_template_readiness,
        "TemplateRestart" => check_template_restart,
        "TemplateRuntime" => check_template_runtime,
        "TemplateSentryOptions" => check_template_sentry_options,
        "TemplateStart" => check_template_start,
        "TemplateStartup" => check_template_startup,
        "TemplateStartupProducer" => check_template_startup_producer,
        "TemplateTargetAck" => check_template_target_ack,
        "TemplateTargetPush" => check_template_target_push,
        "TemplateTargetRefusal" => check_template_target_refusal,
        "TemplateTools" => check_template_tools,
        "TemplateVmShape" => check_template_vm_shape,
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
    "NodeObjectCopy",
    "NodeObjectVerification",
    "NodeObjectsVerified",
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
    "StartupSnapshotOf",
    "StoreArchiveAbandon",
    "StoreArchiveCommit",
    "StoreDistributedTemplates",
    "StoreHandoffCommit",
    "StoreReplicaCommit",
    "StoreReplicaRelease",
    "StoreTemplateDistribution",
    "StoreTemplatePage",
    "StoreTemplateProofs",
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
    "TemplateDiskSectors",
    "TemplateExpiryHookAbort",
    "TemplateFilesystem",
    "TemplateFirmware",
    "TemplateFirmwareBoot",
    "TemplateHook",
    "TemplateHookAction",
    "TemplateHookFailure",
    "TemplateHookMode",
    "TemplateHooks",
    "TemplateKernelBoot",
    "TemplateLiveness",
    "TemplateLivenessProbe",
    "TemplateMountSlot",
    "TemplatePlatform",
    "TemplatePublishPlan",
    "TemplateReadiness",
    "TemplateRestart",
    "TemplateRuntime",
    "TemplateSentryOptions",
    "TemplateStart",
    "TemplateStartup",
    "TemplateStartupProducer",
    "TemplateTargetAck",
    "TemplateTargetPush",
    "TemplateTargetRefusal",
    "TemplateTools",
    "TemplateVmShape",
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

impl Validated for models::NodeObjectCopy {
    const NAME: &'static str = "NodeObjectCopy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_object_copy(value, &At::Root)
    }
}

impl Validated for models::NodeObjectVerification {
    const NAME: &'static str = "NodeObjectVerification";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_object_verification(value, &At::Root)
    }
}

impl Validated for models::NodeObjectsVerified {
    const NAME: &'static str = "NodeObjectsVerified";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_objects_verified(value, &At::Root)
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

impl Validated for models::StoreTemplateProofs {
    const NAME: &'static str = "StoreTemplateProofs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_proofs(value, &At::Root)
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

impl Validated for models::TemplateDiskSectors {
    const NAME: &'static str = "TemplateDiskSectors";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_disk_sectors(value, &At::Root)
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

impl Validated for models::TemplateVmShape {
    const NAME: &'static str = "TemplateVmShape";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_vm_shape(value, &At::Root)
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

fn check_manifest_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_mem_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "max_mib"), at, "missing field max_mib")?;
    for (k346, x347) in v.as_object().into_iter().flatten() {
        let at348 = &At::Key(at, k346);
        match k346.as_str() {
            "mode" => {
                check_mem_resize_mode(x347, at348)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x347)), at348, "not integer")?;
                refuse(below(x347, 1), at348, "below 1")?;
            }
            _ => {
                return at348.fail("unknown field");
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
    for (k349, x350) in v.as_object().into_iter().flatten() {
        let at351 = &At::Key(at, k349);
        match k349.as_str() {
            "document_digest" => {
                check_manifest_digest(x350, at351)?;
            }
            _ => {
                return at351.fail("unknown field");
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
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "code" => {
                refuse(!(x353.is_string()), at354, "not string")?;
                refuse(
                    !(matches!(x353.as_str(), Some("migration_failed"))),
                    at354,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x353, at354)?;
            }
            "message" => {
                refuse(!(x353.is_string()), at354, "not string")?;
            }
            "retryable" => {
                refuse(!(x353.is_boolean()), at354, "not boolean")?;
            }
            _ => {
                return at354.fail("unknown field");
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
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "reason" => {
                check_migration_reason(x356, at357)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x356, at357).is_ok())
                    + usize::from(x356.is_null());
                refuse(
                    matched != 1,
                    at357,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x356.is_string()), at357, "not string")?;
                refuse(
                    chars_above(x356, 4096),
                    at357,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at357.fail("unknown field");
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
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x359, at360)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x359, at360).is_ok()) + usize::from(x359.is_null());
                refuse(
                    matched != 1,
                    at360,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x359, at360).is_ok()) + usize::from(x359.is_null());
                refuse(
                    matched != 1,
                    at360,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x359, at360)?;
            }
            _ => {
                return at360.fail("unknown field");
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
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x362, at363).is_ok())
                    + usize::from(x362.is_null());
                refuse(
                    matched != 1,
                    at363,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x362, at363).is_ok())
                    + usize::from(x362.is_null());
                refuse(
                    matched != 1,
                    at363,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at363.fail("unknown field");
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
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "migration_id" => {
                check_operation_id(x365, at366)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x365, at366)?;
            }
            "status" => {
                check_operation_status(x365, at366)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x365, at366).is_ok())
                    + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x365, at366).is_ok()) + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x365, at366).is_ok()) + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x365, at366).is_ok())
                    + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x365, at366).is_ok())
                    + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x365, at366).is_ok())
                    + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x365)), at366, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x365)), at366, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x365)), at366, "not integer")?;
            }
            _ => {
                return at366.fail("unknown field");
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
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "run_id" => {
                refuse(!(x368.is_string()), at369, "not string")?;
                refuse(!fits(&RE_4, x368), at369, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x368.is_string()), at369, "not string")?;
                refuse(!fits(&RE_4, x368), at369, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x368, at369)?;
            }
            "active_digest" => {
                check_manifest_digest(x368, at369)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
            }
            "failure" => {
                refuse(!(x368.is_string()), at369, "not string")?;
                refuse(
                    chars_above(x368, 4096),
                    at369,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at369.fail("unknown field");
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
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "egress_connect_v4" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x371.is_array()), at372, "not array")?;
                refuse(!unique(x371), at372, "items repeat")?;
                for (i, x373) in x371.as_array().into_iter().flatten().enumerate() {
                    let at374 = &At::Index(at372, i);
                    refuse(!(x373.is_string()), at374, "not string")?;
                    refuse(
                        !(matches!(x373.as_str(), Some("ipv4" | "ipv6"))),
                        at374,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x371.is_boolean()), at372, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 576), at372, "below 576")?;
                refuse(above(x371, 65535), at372, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
            }
            _ => {
                return at372.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k375, x376) in v.as_object().into_iter().flatten() {
        let at377 = &At::Key(at, k375);
        match k375.as_str() {
            "servers" => {
                refuse(!(x376.is_array()), at377, "not array")?;
                refuse(items_below(x376, 1), at377, "fewer than 1 items")?;
                refuse(items_above(x376, 3), at377, "more than 3 items")?;
                refuse(!unique(x376), at377, "items repeat")?;
                for (i, x378) in x376.as_array().into_iter().flatten().enumerate() {
                    let at379 = &At::Index(at377, i);
                    check_network_dns_server(x378, at379)?;
                }
            }
            _ => {
                return at377.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k380, x381) in v.as_object().into_iter().flatten() {
        let at382 = &At::Key(at, k380);
        match k380.as_str() {
            "address" => {
                refuse(!(x381.is_string()), at382, "not string")?;
                refuse(chars_below(x381, 2), at382, "shorter than 2 characters")?;
                refuse(chars_above(x381, 45), at382, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x381)), at382, "not integer")?;
                refuse(below(x381, 1), at382, "below 1")?;
                refuse(above(x381, 65535), at382, "above 65535")?;
            }
            _ => {
                return at382.fail("unknown field");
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
    for (k383, x384) in v.as_object().into_iter().flatten() {
        let at385 = &At::Key(at, k383);
        match k383.as_str() {
            "egress_mode" => {
                check_egress_mode(x384, at385)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x384)), at385, "not integer")?;
                refuse(below(x384, 1), at385, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x384, at385)?;
            }
            "policy" => {
                check_network_policy_selection(x384, at385)?;
            }
            "dns" => {
                check_network_dns(x384, at385)?;
            }
            _ => {
                return at385.fail("unknown field");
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
    for (k386, x387) in v.as_object().into_iter().flatten() {
        let at388 = &At::Key(at, k386);
        match k386.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x387, at388)?;
            }
            "rules" => {
                refuse(!(x387.is_array()), at388, "not array")?;
                refuse(items_below(x387, 1), at388, "fewer than 1 items")?;
                refuse(items_above(x387, 1024), at388, "more than 1024 items")?;
                for (i, x389) in x387.as_array().into_iter().flatten().enumerate() {
                    let at390 = &At::Index(at388, i);
                    check_network_policy_rule(x389, at390)?;
                }
            }
            _ => {
                return at388.fail("unknown field");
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
    for (k391, x392) in v.as_object().into_iter().flatten() {
        let at393 = &At::Key(at, k391);
        match k391.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
                refuse(below(x392, 0), at393, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x392, at393)?;
            }
            "restrictions" => {
                refuse(!(x392.is_array()), at393, "not array")?;
                refuse(items_above(x392, 16), at393, "more than 16 items")?;
                refuse(!unique(x392), at393, "items repeat")?;
                for (i, x394) in x392.as_array().into_iter().flatten().enumerate() {
                    let at395 = &At::Index(at393, i);
                    check_network_policy_pin(x394, at395)?;
                }
            }
            "grants" => {
                refuse(!(x392.is_array()), at393, "not array")?;
                refuse(items_above(x392, 16), at393, "more than 16 items")?;
                refuse(!unique(x392), at393, "items repeat")?;
                for (i, x396) in x392.as_array().into_iter().flatten().enumerate() {
                    let at397 = &At::Index(at393, i);
                    check_network_policy_pin(x396, at397)?;
                }
            }
            "inline_digest" => {
                refuse(!(x392.is_string()), at393, "not string")?;
                refuse(
                    !fits(&RE_3, x392),
                    at393,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at393.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k398, x399) in v.as_object().into_iter().flatten() {
        let at400 = &At::Key(at, k398);
        match k398.as_str() {
            "tenant_id" => {
                check_tenant_id(x399, at400)?;
            }
            "digest" => {
                check_manifest_digest(x399, at400)?;
            }
            _ => {
                return at400.fail("unknown field");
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
    for (k401, x402) in v.as_object().into_iter().flatten() {
        let at403 = &At::Key(at, k401);
        match k401.as_str() {
            "tenant_id" => {
                check_tenant_id(x402, at403)?;
            }
            "epoch" => {
                refuse(!(x402.is_string()), at403, "not string")?;
                refuse(!fits(&RE_4, x402), at403, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x402, at403)?;
            }
            "after" => {
                refuse(!(is_integer(x402)), at403, "not integer")?;
                refuse(below(x402, 0), at403, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x402)), at403, "not integer")?;
                refuse(below(x402, 0), at403, "below 0")?;
            }
            _ => {
                return at403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k404, x405) in v.as_object().into_iter().flatten() {
        let at406 = &At::Key(at, k404);
        match k404.as_str() {
            "allow" => {
                check_network_policy_allow(x405, at406)?;
            }
            "deny" => {
                refuse(!(x405.is_array()), at406, "not array")?;
                refuse(items_above(x405, 1024), at406, "more than 1024 items")?;
                for (i, x407) in x405.as_array().into_iter().flatten().enumerate() {
                    let at408 = &At::Index(at406, i);
                    check_network_policy_rule(x407, at408)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x405, at406)?;
            }
            _ => {
                return at406.fail("unknown field");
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
    for (k409, x410) in v.as_object().into_iter().flatten() {
        let at411 = &At::Key(at, k409);
        match k409.as_str() {
            "tenant_id" => {
                check_tenant_id(x410, at411)?;
            }
            "reference" => {
                check_network_policy_reference(x410, at411)?;
            }
            "content_digest" => {
                refuse(!(x410.is_string()), at411, "not string")?;
                refuse(
                    !fits(&RE_3, x410),
                    at411,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x410, at411)?;
            }
            "revision" => {
                refuse(!(is_integer(x410)), at411, "not integer")?;
                refuse(below(x410, 1), at411, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x410.is_string()), at411, "not string")?;
                refuse(!fits(&RE_4, x410), at411, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at411.fail("unknown field");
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
    for (k412, x413) in v.as_object().into_iter().flatten() {
        let at414 = &At::Key(at, k412);
        match k412.as_str() {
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
            _ => {
                return at414.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k415, x416) in v.as_object().into_iter().flatten() {
        let at417 = &At::Key(at, k415);
        match k415.as_str() {
            "first" => {
                refuse(!(is_integer(x416)), at417, "not integer")?;
                refuse(below(x416, 1), at417, "below 1")?;
                refuse(above(x416, 65535), at417, "above 65535")?;
            }
            "last" => {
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

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k418, x419) in v.as_object().into_iter().flatten() {
        let at420 = &At::Key(at, k418);
        match k418.as_str() {
            "metadata" => {
                check_network_policy_metadata(x419, at420)?;
            }
            "document" => {
                check_network_policy_document(x419, at420)?;
            }
            _ => {
                return at420.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k421, x422) in v.as_object().into_iter().flatten() {
        let at423 = &At::Key(at, k421);
        match k421.as_str() {
            "policy_id" => {
                check_network_policy_id(x422, at423)?;
            }
            "version" => {
                check_network_policy_version(x422, at423)?;
            }
            _ => {
                return at423.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k424, x425) in v.as_object().into_iter().flatten() {
        let at426 = &At::Key(at, k424);
        match k424.as_str() {
            "domains" => {
                refuse(!(x425.is_array()), at426, "not array")?;
                refuse(items_below(x425, 1), at426, "fewer than 1 items")?;
                refuse(items_above(x425, 16384), at426, "more than 16384 items")?;
                for (i, x427) in x425.as_array().into_iter().flatten().enumerate() {
                    let at428 = &At::Index(at426, i);
                    refuse(!(x427.is_string()), at428, "not string")?;
                    refuse(chars_below(x427, 1), at428, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x427, 1024),
                        at428,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x425.is_array()), at426, "not array")?;
                refuse(items_below(x425, 1), at426, "fewer than 1 items")?;
                refuse(items_above(x425, 16384), at426, "more than 16384 items")?;
                for (i, x429) in x425.as_array().into_iter().flatten().enumerate() {
                    let at430 = &At::Index(at426, i);
                    refuse(!(x429.is_string()), at430, "not string")?;
                    refuse(chars_below(x429, 1), at430, "shorter than 1 characters")?;
                    refuse(chars_above(x429, 64), at430, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x425, at426)?;
            }
            "ports" => {
                refuse(!(x425.is_array()), at426, "not array")?;
                refuse(items_below(x425, 1), at426, "fewer than 1 items")?;
                refuse(items_above(x425, 1024), at426, "more than 1024 items")?;
                for (i, x431) in x425.as_array().into_iter().flatten().enumerate() {
                    let at432 = &At::Index(at426, i);
                    check_network_policy_port_range(x431, at432)?;
                }
            }
            _ => {
                return at426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k433, x434) in v.as_object().into_iter().flatten() {
        let at435 = &At::Key(at, k433);
        match k433.as_str() {
            "restrictions" => {
                refuse(!(x434.is_array()), at435, "not array")?;
                refuse(items_above(x434, 16), at435, "more than 16 items")?;
                refuse(!unique(x434), at435, "items repeat")?;
                for (i, x436) in x434.as_array().into_iter().flatten().enumerate() {
                    let at437 = &At::Index(at435, i);
                    check_network_policy_reference(x436, at437)?;
                }
            }
            "grants" => {
                refuse(!(x434.is_array()), at435, "not array")?;
                refuse(items_above(x434, 16), at435, "more than 16 items")?;
                refuse(!unique(x434), at435, "items repeat")?;
                for (i, x438) in x434.as_array().into_iter().flatten().enumerate() {
                    let at439 = &At::Index(at435, i);
                    check_network_policy_reference(x438, at439)?;
                }
            }
            "inline" => {
                check_network_policy_document(x434, at435)?;
            }
            _ => {
                return at435.fail("unknown field");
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
    for (k440, x441) in v.as_object().into_iter().flatten() {
        let at442 = &At::Key(at, k440);
        match k440.as_str() {
            "tenant_id" => {
                check_tenant_id(x441, at442)?;
            }
            "cursor" => {
                check_network_policy_cursor(x441, at442)?;
            }
            "limit" => {
                refuse(!(is_integer(x441)), at442, "not integer")?;
                refuse(below(x441, 1), at442, "below 1")?;
                refuse(above(x441, 128), at442, "above 128")?;
            }
            "required" => {
                refuse(!(x441.is_array()), at442, "not array")?;
                refuse(items_above(x441, 16), at442, "more than 16 items")?;
                for (i, x443) in x441.as_array().into_iter().flatten().enumerate() {
                    let at444 = &At::Index(at442, i);
                    check_network_policy_reference(x443, at444)?;
                }
            }
            _ => {
                return at442.fail("unknown field");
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
    for (k445, x446) in v.as_object().into_iter().flatten() {
        let at447 = &At::Key(at, k445);
        match k445.as_str() {
            "cursor" => {
                check_network_policy_cursor(x446, at447)?;
            }
            "has_more" => {
                refuse(!(x446.is_boolean()), at447, "not boolean")?;
            }
            "reset" => {
                refuse(!(x446.is_boolean()), at447, "not boolean")?;
            }
            "changes" => {
                refuse(!(x446.is_array()), at447, "not array")?;
                refuse(items_above(x446, 128), at447, "more than 128 items")?;
                for (i, x448) in x446.as_array().into_iter().flatten().enumerate() {
                    let at449 = &At::Index(at447, i);
                    check_network_policy_metadata(x448, at449)?;
                }
            }
            "required" => {
                refuse(!(x446.is_array()), at447, "not array")?;
                refuse(items_above(x446, 16), at447, "more than 16 items")?;
                for (i, x450) in x446.as_array().into_iter().flatten().enumerate() {
                    let at451 = &At::Index(at447, i);
                    check_network_policy_record(x450, at451)?;
                }
            }
            _ => {
                return at447.fail("unknown field");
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
    for (k452, x453) in v.as_object().into_iter().flatten() {
        let at454 = &At::Key(at, k452);
        match k452.as_str() {
            "instance" => {
                check_node_instance_key(x453, at454)?;
            }
            "probe" => {
                check_node_probe(x453, at454)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x453.is_string()), at454, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
                refuse(below(x453, 1), at454, "below 1")?;
            }
            _ => {
                return at454.fail("unknown field");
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
    for (k455, x456) in v.as_object().into_iter().flatten() {
        let at457 = &At::Key(at, k455);
        match k455.as_str() {
            "migration_id" => {
                check_operation_id(x456, at457)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x456, at457)?;
            }
            "tenancy" => {
                check_tenancy(x456, at457)?;
            }
            "held" => {
                check_held_artifact_descriptor(x456, at457)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x456)), at457, "not integer")?;
                refuse(below(x456, 0), at457, "below 0")?;
            }
            _ => {
                return at457.fail("unknown field");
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
    for (k458, x459) in v.as_object().into_iter().flatten() {
        let at460 = &At::Key(at, k458);
        match k458.as_str() {
            "artifact_id" => {
                check_artifact_id(x459, at460)?;
            }
            "already_held" => {
                refuse(!(x459.is_boolean()), at460, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x459)), at460, "not integer")?;
                refuse(below(x459, 0), at460, "below 0")?;
            }
            "bytes" => {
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

fn check_node_artifact_prefetch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "migration_id" => {
                check_operation_id(x462, at463)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x462, at463)?;
            }
            "memory_chain" => {
                check_blob_digest(x462, at463)?;
            }
            "holders" => {
                refuse(!(x462.is_array()), at463, "not array")?;
                refuse(items_below(x462, 1), at463, "fewer than 1 items")?;
                refuse(items_above(x462, 16), at463, "more than 16 items")?;
                for (i, x464) in x462.as_array().into_iter().flatten().enumerate() {
                    let at465 = &At::Index(at463, i);
                    check_peer_holder(x464, at465)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 0), at463, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x462, at463)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x462, at463)?;
            }
            _ => {
                return at463.fail("unknown field");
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
    for (k466, x467) in v.as_object().into_iter().flatten() {
        let at468 = &At::Key(at, k466);
        match k466.as_str() {
            "objects" => {
                refuse(!(is_integer(x467)), at468, "not integer")?;
                refuse(below(x467, 0), at468, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x467)), at468, "not integer")?;
                refuse(below(x467, 0), at468, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x467)), at468, "not integer")?;
                refuse(below(x467, 0), at468, "below 0")?;
            }
            _ => {
                return at468.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k469, x470) in v.as_object().into_iter().flatten() {
        let at471 = &At::Key(at, k469);
        match k469.as_str() {
            "tenant_id" => {
                check_tenant_id(x470, at471)?;
            }
            _ => {
                return at471.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k472, x473) in v.as_object().into_iter().flatten() {
        let at474 = &At::Key(at, k472);
        match k472.as_str() {
            "artifact_id" => {
                check_artifact_id(x473, at474)?;
            }
            "dropped" => {
                refuse(!(x473.is_boolean()), at474, "not boolean")?;
            }
            _ => {
                return at474.fail("unknown field");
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
    for (k475, x476) in v.as_object().into_iter().flatten() {
        let at477 = &At::Key(at, k475);
        match k475.as_str() {
            "kind" => {
                refuse(!(x476.is_string()), at477, "not string")?;
                refuse(
                    !(matches!(x476.as_str(), Some("boot_configured"))),
                    at477,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x476.is_string()), at477, "not string")?;
                refuse(chars_below(x476, 1), at477, "shorter than 1 characters")?;
                refuse(chars_above(x476, 256), at477, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x476, at477)?;
            }
            "mounts" => {
                refuse(!(x476.is_array()), at477, "not array")?;
                refuse(items_above(x476, 64), at477, "more than 64 items")?;
                for (i, x478) in x476.as_array().into_iter().flatten().enumerate() {
                    let at479 = &At::Index(at477, i);
                    check_node_mount_declaration(x478, at479)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x476, at477)?;
            }
            "toolkit_mounts" => {
                refuse(!(x476.is_array()), at477, "not array")?;
                refuse(items_above(x476, 8), at477, "more than 8 items")?;
                for (i, x480) in x476.as_array().into_iter().flatten().enumerate() {
                    let at481 = &At::Index(at477, i);
                    check_node_toolkit_mount(x480, at481)?;
                }
            }
            "export_path" => {
                refuse(!(x476.is_string()), at477, "not string")?;
                refuse(chars_below(x476, 2), at477, "shorter than 2 characters")?;
                refuse(
                    chars_above(x476, 4096),
                    at477,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x476, at477)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x476)), at477, "not integer")?;
                refuse(below(x476, 1), at477, "below 1")?;
                refuse(above(x476, 32), at477, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x476, at477)?;
            }
            _ => {
                return at477.fail("unknown field");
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
    for (k482, x483) in v.as_object().into_iter().flatten() {
        let at484 = &At::Key(at, k482);
        match k482.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x483)), at484, "not integer")?;
                refuse(below(x483, 0), at484, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x483)), at484, "not integer")?;
                refuse(below(x483, 0), at484, "below 0")?;
            }
            _ => {
                return at484.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k485, x486) in v.as_object().into_iter().flatten() {
        let at487 = &At::Key(at, k485);
        match k485.as_str() {
            "kind" => {
                refuse(!(x486.is_string()), at487, "not string")?;
                refuse(
                    !(matches!(x486.as_str(), Some("boot_registered"))),
                    at487,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x486, at487)?;
            }
            "application" => {
                check_template_start(x486, at487)?;
            }
            "mounts" => {
                refuse(!(x486.is_array()), at487, "not array")?;
                refuse(items_above(x486, 64), at487, "more than 64 items")?;
                for (i, x488) in x486.as_array().into_iter().flatten().enumerate() {
                    let at489 = &At::Index(at487, i);
                    check_node_mount_declaration(x488, at489)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x486, at487)?;
            }
            "toolkit_mounts" => {
                refuse(!(x486.is_array()), at487, "not array")?;
                refuse(items_above(x486, 8), at487, "more than 8 items")?;
                for (i, x490) in x486.as_array().into_iter().flatten().enumerate() {
                    let at491 = &At::Index(at487, i);
                    check_node_toolkit_mount(x490, at491)?;
                }
            }
            "export_path" => {
                refuse(!(x486.is_string()), at487, "not string")?;
                refuse(chars_below(x486, 2), at487, "shorter than 2 characters")?;
                refuse(
                    chars_above(x486, 4096),
                    at487,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x486.is_array()), at487, "not array")?;
                refuse(items_above(x486, 16), at487, "more than 16 items")?;
                for (i, x492) in x486.as_array().into_iter().flatten().enumerate() {
                    let at493 = &At::Index(at487, i);
                    refuse(!(x492.is_string()), at493, "not string")?;
                    refuse(chars_below(x492, 2), at493, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x492, 4096),
                        at493,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x486, at487)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x486)), at487, "not integer")?;
                refuse(below(x486, 1), at487, "below 1")?;
                refuse(above(x486, 32), at487, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x486, at487)?;
            }
            _ => {
                return at487.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k494, x495) in v.as_object().into_iter().flatten() {
        let at496 = &At::Key(at, k494);
        match k494.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x495, at496)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x495, at496).is_ok())
                    + usize::from(x495.is_null());
                refuse(
                    matched != 1,
                    at496,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at496.fail("unknown field");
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
    for (k497, x498) in v.as_object().into_iter().flatten() {
        let at499 = &At::Key(at, k497);
        match k497.as_str() {
            "instance_uid" => {
                refuse(!(x498.is_string()), at499, "not string")?;
                refuse(!fits(&RE_4, x498), at499, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at499.fail("unknown field");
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
    for (k500, x501) in v.as_object().into_iter().flatten() {
        let at502 = &At::Key(at, k500);
        match k500.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x501, at502)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x501, at502).is_ok())
                    + usize::from(x501.is_null());
                refuse(
                    matched != 1,
                    at502,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x501, at502)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x501, at502).is_ok())
                    + usize::from(x501.is_null());
                refuse(
                    matched != 1,
                    at502,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x501, at502)?;
            }
            _ => {
                return at502.fail("unknown field");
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
    for (k503, x504) in v.as_object().into_iter().flatten() {
        let at505 = &At::Key(at, k503);
        match k503.as_str() {
            "restore_format" => {
                check_restore_format(x504, at505)?;
            }
            "cpu_template" => {
                refuse(!(x504.is_string()), at505, "not string")?;
                refuse(chars_below(x504, 1), at505, "shorter than 1 characters")?;
            }
            _ => {
                return at505.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k506, x507) in v.as_object().into_iter().flatten() {
        let at508 = &At::Key(at, k506);
        match k506.as_str() {
            "mode" => {
                check_condemnation_mode(x507, at508)?;
            }
            "candidates" => {
                refuse(!(x507.is_array()), at508, "not array")?;
                refuse(items_above(x507, 50000), at508, "more than 50000 items")?;
                for (i, x509) in x507.as_array().into_iter().flatten().enumerate() {
                    let at510 = &At::Index(at508, i);
                    check_condemned_object(x509, at510)?;
                }
            }
            _ => {
                return at508.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k511, x512) in v.as_object().into_iter().flatten() {
        let at513 = &At::Key(at, k511);
        match k511.as_str() {
            "instance" => {
                check_node_instance_key(x512, at513)?;
            }
            "claimed" => {
                refuse(!(x512.is_array()), at513, "not array")?;
                refuse(!unique(x512), at513, "items repeat")?;
                for (i, x514) in x512.as_array().into_iter().flatten().enumerate() {
                    let at515 = &At::Index(at513, i);
                    check_origin_object_key(x514, at515)?;
                }
            }
            _ => {
                return at513.fail("unknown field");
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
    for (k516, x517) in v.as_object().into_iter().flatten() {
        let at518 = &At::Key(at, k516);
        match k516.as_str() {
            "instance" => {
                check_node_instance_key(x517, at518)?;
            }
            "cell_id" => {
                refuse(!(x517.is_string()), at518, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 1), at518, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
            }
            _ => {
                return at518.fail("unknown field");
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
    for (k519, x520) in v.as_object().into_iter().flatten() {
        let at521 = &At::Key(at, k519);
        match k519.as_str() {
            "vendor" => {
                refuse(!(x520.is_string()), at521, "not string")?;
            }
            "family" => {
                refuse(!(x520.is_string()), at521, "not string")?;
            }
            "model" => {
                refuse(!(x520.is_string()), at521, "not string")?;
            }
            "meltdown" => {
                refuse(!(x520.is_string()), at521, "not string")?;
                refuse(chars_below(x520, 1), at521, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x520.is_string()), at521, "not string")?;
                refuse(chars_below(x520, 1), at521, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x520.is_array()), at521, "not array")?;
                refuse(items_above(x520, 32), at521, "more than 32 items")?;
                refuse(!unique(x520), at521, "items repeat")?;
                for (i, x522) in x520.as_array().into_iter().flatten().enumerate() {
                    let at523 = &At::Index(at521, i);
                    refuse(!(x522.is_string()), at523, "not string")?;
                    refuse(chars_below(x522, 1), at523, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at521.fail("unknown field");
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
    for (k524, x525) in v.as_object().into_iter().flatten() {
        let at526 = &At::Key(at, k524);
        match k524.as_str() {
            "request_id" => {
                refuse(!(x525.is_string()), at526, "not string")?;
                refuse(!fits(&RE_4, x525), at526, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x525, at526)?;
            }
            "resources" => {
                check_resource_request(x525, at526)?;
            }
            "workload" => {
                check_node_workload(x525, at526)?;
            }
            "not_after" => {
                refuse(!(is_integer(x525)), at526, "not integer")?;
                refuse(below(x525, 0), at526, "below 0")?;
            }
            _ => {
                return at526.fail("unknown field");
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
    for (k527, x528) in v.as_object().into_iter().flatten() {
        let at529 = &At::Key(at, k527);
        match k527.as_str() {
            "outcome" => {
                check_node_create_outcome(x528, at529)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x528, at529).is_ok())
                    + usize::from(x528.is_null());
                refuse(
                    matched != 1,
                    at529,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x528, at529).is_ok())
                    + usize::from(x528.is_null());
                refuse(
                    matched != 1,
                    at529,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x528, at529).is_ok())
                    + usize::from(x528.is_null());
                refuse(
                    matched != 1,
                    at529,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x528, at529).is_ok())
                    + usize::from(x528.is_null());
                refuse(
                    matched != 1,
                    at529,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x528, at529).is_ok())
                    + usize::from(x528.is_null());
                refuse(
                    matched != 1,
                    at529,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at529.fail("unknown field");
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
    for (k530, x531) in v.as_object().into_iter().flatten() {
        let at532 = &At::Key(at, k530);
        match k530.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            _ => {
                return at532.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k533, x534) in v.as_object().into_iter().flatten() {
        let at535 = &At::Key(at, k533);
        match k533.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x534, at535)?;
            }
            _ => {
                return at535.fail("unknown field");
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
    for (k536, x537) in v.as_object().into_iter().flatten() {
        let at538 = &At::Key(at, k536);
        match k536.as_str() {
            "instance_uid" => {
                refuse(!(x537.is_string()), at538, "not string")?;
                refuse(!fits(&RE_4, x537), at538, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x537, at538)?;
            }
            "execution_id" => {
                check_execution_id(x537, at538)?;
            }
            _ => {
                return at538.fail("unknown field");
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
    for (k539, x540) in v.as_object().into_iter().flatten() {
        let at541 = &At::Key(at, k539);
        match k539.as_str() {
            "egress_mode" => {
                check_egress_mode(x540, at541)?;
            }
            "policy_digest" => {
                refuse(!(x540.is_string()), at541, "not string")?;
                refuse(
                    !fits(&RE_3, x540),
                    at541,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x540.is_array()), at541, "not array")?;
                refuse(!unique(x540), at541, "items repeat")?;
                for (i, x542) in x540.as_array().into_iter().flatten().enumerate() {
                    let at543 = &At::Index(at541, i);
                    check_node_network_requirement(x542, at543)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x540)), at541, "not integer")?;
                refuse(below(x540, 1), at541, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x540, at541)?;
            }
            "policy" => {
                check_network_policy_binding(x540, at541)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x540)), at541, "not integer")?;
                refuse(below(x540, 1), at541, "below 1")?;
            }
            "dns" => {
                check_network_dns(x540, at541)?;
            }
            _ => {
                return at541.fail("unknown field");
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
    for (k544, x545) in v.as_object().into_iter().flatten() {
        let at546 = &At::Key(at, k544);
        match k544.as_str() {
            "toolkit" => {
                check_artifact_id(x545, at546)?;
            }
            "name" => {
                refuse(!(x545.is_string()), at546, "not string")?;
                refuse(
                    !fits(&RE_9, x545),
                    at546,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x545, at546)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x545)), at546, "not integer")?;
                refuse(below(x545, 1), at546, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x545)), at546, "not integer")?;
                refuse(below(x545, 0), at546, "below 0")?;
                refuse(above(x545, 23), at546, "above 23")?;
            }
            _ => {
                return at546.fail("unknown field");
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
    for (k547, x548) in v.as_object().into_iter().flatten() {
        let at549 = &At::Key(at, k547);
        match k547.as_str() {
            "tenant_id" => {
                check_tenant_id(x548, at549)?;
            }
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
            "copy" => {
                refuse(!(x548.is_string()), at549, "not string")?;
                refuse(!fits(&RE_4, x548), at549, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at549.fail("unknown field");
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
    for (k550, x551) in v.as_object().into_iter().flatten() {
        let at552 = &At::Key(at, k550);
        match k550.as_str() {
            "mutation" => {
                check_node_mutation_request(x551, at552)?;
            }
            "artifact_id" => {
                check_artifact_id(x551, at552)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x551)), at552, "not integer")?;
                refuse(below(x551, 0), at552, "below 0")?;
                refuse(above(x551, 16), at552, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x551, at552)?;
            }
            "memory_compression" => {
                check_memory_compression(x551, at552)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x551)), at552, "not integer")?;
                refuse(below(x551, 100), at552, "below 100")?;
                refuse(above(x551, 600000), at552, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x551.is_boolean()), at552, "not boolean")?;
            }
            _ => {
                return at552.fail("unknown field");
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
    for (k553, x554) in v.as_object().into_iter().flatten() {
        let at555 = &At::Key(at, k553);
        match k553.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x554, at555)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x554, at555)?;
            }
            "execution_id" => {
                check_execution_id(x554, at555)?;
            }
            "continuation" => {
                check_parent_continuation(x554, at555)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x554, at555)?;
            }
            _ => {
                return at555.fail("unknown field");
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
    for (k556, x557) in v.as_object().into_iter().flatten() {
        let at558 = &At::Key(at, k556);
        match k556.as_str() {
            "migration_id" => {
                check_operation_id(x557, at558)?;
            }
            "template_ref" => {
                refuse(!(x557.is_string()), at558, "not string")?;
                refuse(chars_below(x557, 1), at558, "shorter than 1 characters")?;
                refuse(chars_above(x557, 256), at558, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x557, at558)?;
            }
            "egress_mode" => {
                check_egress_mode(x557, at558)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x557)), at558, "not integer")?;
                refuse(below(x557, 1), at558, "below 1")?;
                refuse(above(x557, 86400), at558, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x557.is_object()), at558, "not object")?;
                for (k559, x560) in x557.as_object().into_iter().flatten() {
                    let at561 = &At::Key(at558, k559);
                    refuse(!(is_integer(x560)), at561, "not integer")?;
                    refuse(below(x560, 1), at561, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x557.is_array()), at558, "not array")?;
                refuse(items_above(x557, 24), at558, "more than 24 items")?;
                for (i, x562) in x557.as_array().into_iter().flatten().enumerate() {
                    let at563 = &At::Index(at558, i);
                    check_pushed_toolkit(x562, at563)?;
                }
            }
            _ => {
                return at558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k564, x565) in v.as_object().into_iter().flatten() {
        let at566 = &At::Key(at, k564);
        match k564.as_str() {
            "migration_id" => {
                check_operation_id(x565, at566)?;
            }
            "held_before" => {
                refuse(!(x565.is_boolean()), at566, "not boolean")?;
            }
            _ => {
                return at566.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k567, x568) in v.as_object().into_iter().flatten() {
        let at569 = &At::Key(at, k567);
        match k567.as_str() {
            "migration_id" => {
                check_operation_id(x568, at569)?;
            }
            _ => {
                return at569.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k570, x571) in v.as_object().into_iter().flatten() {
        let at572 = &At::Key(at, k570);
        match k570.as_str() {
            "released" => {
                refuse(!(x571.is_boolean()), at572, "not boolean")?;
            }
            _ => {
                return at572.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "node_id" => {
                check_node_id(x574, at575)?;
            }
            "instance_uid" => {
                check_instance_uid(x574, at575)?;
            }
            _ => {
                return at575.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k576, x577) in v.as_object().into_iter().flatten() {
        let at578 = &At::Key(at, k576);
        match k576.as_str() {
            "mutation" => {
                check_node_mutation_request(x577, at578)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x577, at578).is_ok())
                    + usize::from(x577.is_null());
                refuse(
                    matched != 1,
                    at578,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at578.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x580, at581)?;
            }
            "capture" => {
                check_node_live_fs_capture(x580, at581)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 1), at581, "below 1")?;
                refuse(above(x580, 600000), at581, "above 600000")?;
            }
            _ => {
                return at581.fail("unknown field");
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
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "request_id" => {
                refuse(!(x583.is_string()), at584, "not string")?;
                refuse(!fits(&RE_4, x583), at584, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x583, at584)?;
            }
            "operation_id" => {
                check_operation_id(x583, at584)?;
            }
            "operation_digest" => {
                check_manifest_digest(x583, at584)?;
            }
            "slot" => {
                refuse(!(is_integer(x583)), at584, "not integer")?;
                refuse(below(x583, 0), at584, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x583, at584)?;
            }
            "tenant_id" => {
                check_tenant_id(x583, at584)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x583, at584)?;
            }
            "resources" => {
                check_resource_request(x583, at584)?;
            }
            "class" => {
                check_sandbox_class(x583, at584)?;
            }
            "limits" => {
                check_sandbox_limits(x583, at584)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x583, at584)?;
            }
            "network" => {
                check_node_network_input(x583, at584)?;
            }
            "labels" => {
                refuse(!(x583.is_object()), at584, "not object")?;
                for (k585, x586) in x583.as_object().into_iter().flatten() {
                    let at587 = &At::Key(at584, k585);
                    refuse(!(x586.is_string()), at587, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x583, at584)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x583, at584)?;
            }
            "archive_target" => {
                check_archive_target(x583, at584)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x583, at584)?;
            }
            _ => {
                return at584.fail("unknown field");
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
    for (k588, x589) in v.as_object().into_iter().flatten() {
        let at590 = &At::Key(at, k588);
        match k588.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x589, at590)?;
            }
            "slot" => {
                refuse(!(is_integer(x589)), at590, "not integer")?;
                refuse(below(x589, 0), at590, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x589, at590).is_ok())
                    + usize::from(x589.is_null());
                refuse(
                    matched != 1,
                    at590,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x589, at590).is_ok())
                    + usize::from(x589.is_null());
                refuse(
                    matched != 1,
                    at590,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at590.fail("unknown field");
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
    for (k591, x592) in v.as_object().into_iter().flatten() {
        let at593 = &At::Key(at, k591);
        match k591.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x592, at593)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x592)), at593, "not integer")?;
                refuse(below(x592, 2), at593, "below 2")?;
                refuse(above(x592, 1048576), at593, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x592.is_boolean()), at593, "not boolean")?;
            }
            _ => {
                return at593.fail("unknown field");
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
    for (k594, x595) in v.as_object().into_iter().flatten() {
        let at596 = &At::Key(at, k594);
        match k594.as_str() {
            "name" => {
                refuse(!(x595.is_string()), at596, "not string")?;
                refuse(chars_above(x595, 32), at596, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x595),
                    at596,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x595.is_string()), at596, "not string")?;
                refuse(chars_below(x595, 2), at596, "shorter than 2 characters")?;
                refuse(
                    chars_above(x595, 4096),
                    at596,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x595, at596)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x595, at596)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x595, at596)?;
            }
            "cache" => {
                refuse(!(x595.is_boolean()), at596, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x595)), at596, "not integer")?;
                refuse(below(x595, 1), at596, "below 1")?;
                refuse(above(x595, 3600), at596, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x595, at596)?;
            }
            _ => {
                return at596.fail("unknown field");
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
    for (k597, x598) in v.as_object().into_iter().flatten() {
        let at599 = &At::Key(at, k597);
        match k597.as_str() {
            "dax" => {
                check_node_mount_dax(x598, at599)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x598, at599)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x598)), at599, "not integer")?;
                refuse(below(x598, 1), at599, "below 1")?;
                refuse(above(x598, 64), at599, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x598)), at599, "not integer")?;
                refuse(below(x598, 1), at599, "below 1")?;
                refuse(above(x598, 32768), at599, "above 32768")?;
            }
            _ => {
                return at599.fail("unknown field");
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
    for (k600, x601) in v.as_object().into_iter().flatten() {
        let at602 = &At::Key(at, k600);
        match k600.as_str() {
            "kind" => {
                check_node_mount_source_kind(x601, at602)?;
            }
            "path" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(chars_below(x601, 1), at602, "shorter than 1 characters")?;
                refuse(
                    chars_above(x601, 4096),
                    at602,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(chars_below(x601, 1), at602, "shorter than 1 characters")?;
                refuse(chars_above(x601, 107), at602, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(chars_below(x601, 1), at602, "shorter than 1 characters")?;
                refuse(chars_above(x601, 512), at602, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(chars_above(x601, 64), at602, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x601),
                    at602,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(chars_below(x601, 1), at602, "shorter than 1 characters")?;
                refuse(chars_above(x601, 256), at602, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x601.is_object()), at602, "not object")?;
                for (k603, x604) in x601.as_object().into_iter().flatten() {
                    let at605 = &At::Key(at602, k603);
                    refuse(!(x604.is_string()), at605, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x601)), at602, "not integer")?;
                refuse(below(x601, 1), at602, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x601, at602)?;
            }
            "owner" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(
                    !fits(&RE_13, x601),
                    at602,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x601)), at602, "not integer")?;
                refuse(below(x601, 0), at602, "below 0")?;
                refuse(above(x601, 4095), at602, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x601, at602)?;
            }
            "subpath" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(chars_below(x601, 1), at602, "shorter than 1 characters")?;
                refuse(chars_above(x601, 512), at602, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x601.is_string()), at602, "not string")?;
                refuse(
                    !fits(&RE_8, x601),
                    at602,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at602.fail("unknown field");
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
    for (k606, x607) in v.as_object().into_iter().flatten() {
        let at608 = &At::Key(at, k606);
        match k606.as_str() {
            "request_id" => {
                refuse(!(x607.is_string()), at608, "not string")?;
                refuse(!fits(&RE_4, x607), at608, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x607, at608)?;
            }
            "operation_digest" => {
                check_manifest_digest(x607, at608)?;
            }
            "tenant_id" => {
                check_tenant_id(x607, at608)?;
            }
            _ => {
                return at608.fail("unknown field");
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
    for (k609, x610) in v.as_object().into_iter().flatten() {
        let at611 = &At::Key(at, k609);
        match k609.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x610)), at611, "not integer")?;
                refuse(below(x610, 0), at611, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x610, at611)?;
            }
            _ => {
                return at611.fail("unknown field");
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
    for (k612, x613) in v.as_object().into_iter().flatten() {
        let at614 = &At::Key(at, k612);
        match k612.as_str() {
            "egress_mode" => {
                check_egress_mode(x613, at614)?;
            }
            "required_capabilities" => {
                refuse(!(x613.is_array()), at614, "not array")?;
                refuse(!unique(x613), at614, "items repeat")?;
                for (i, x615) in x613.as_array().into_iter().flatten().enumerate() {
                    let at616 = &At::Index(at614, i);
                    check_node_network_requirement(x615, at616)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x613)), at614, "not integer")?;
                refuse(below(x613, 1), at614, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x613, at614)?;
            }
            "policy" => {
                check_network_policy_binding(x613, at614)?;
            }
            "inline" => {
                check_network_policy_document(x613, at614)?;
            }
            "dns" => {
                check_network_dns(x613, at614)?;
            }
            _ => {
                return at614.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "tenant_id" => {
                check_tenant_id(x618, at619)?;
            }
            "required" => {
                refuse(!(x618.is_array()), at619, "not array")?;
                refuse(items_above(x618, 16), at619, "more than 16 items")?;
                refuse(!unique(x618), at619, "items repeat")?;
                for (i, x620) in x618.as_array().into_iter().flatten().enumerate() {
                    let at621 = &At::Index(at619, i);
                    check_network_policy_reference(x620, at621)?;
                }
            }
            _ => {
                return at619.fail("unknown field");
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
    for (k622, x623) in v.as_object().into_iter().flatten() {
        let at624 = &At::Key(at, k622);
        match k622.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x623, at624)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x623)), at624, "not integer")?;
                refuse(below(x623, 0), at624, "below 0")?;
            }
            "revoked" => {
                refuse(!(x623.is_boolean()), at624, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x623, at624)?;
            }
            _ => {
                return at624.fail("unknown field");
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
    for (k625, x626) in v.as_object().into_iter().flatten() {
        let at627 = &At::Key(at, k625);
        match k625.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x626)), at627, "not integer")?;
                refuse(below(x626, 1), at627, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x626, at627)?;
            }
            "created_at" => {
                refuse(!(is_integer(x626)), at627, "not integer")?;
            }
            _ => {
                return at627.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k628, x629) in v.as_object().into_iter().flatten() {
        let at630 = &At::Key(at, k628);
        match k628.as_str() {
            "notices" => {
                refuse(!(x629.is_array()), at630, "not array")?;
                refuse(items_below(x629, 1), at630, "fewer than 1 items")?;
                refuse(items_above(x629, 1024), at630, "more than 1024 items")?;
                for (i, x631) in x629.as_array().into_iter().flatten().enumerate() {
                    let at632 = &At::Index(at630, i);
                    check_node_notice_request(x631, at632)?;
                }
            }
            _ => {
                return at630.fail("unknown field");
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
    for (k633, x634) in v.as_object().into_iter().flatten() {
        let at635 = &At::Key(at, k633);
        match k633.as_str() {
            "notices" => {
                refuse(!(x634.is_array()), at635, "not array")?;
                for (i, x636) in x634.as_array().into_iter().flatten().enumerate() {
                    let at637 = &At::Index(at635, i);
                    check_node_notice(x636, at637)?;
                }
            }
            _ => {
                return at635.fail("unknown field");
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
    for (k638, x639) in v.as_object().into_iter().flatten() {
        let at640 = &At::Key(at, k638);
        match k638.as_str() {
            "kind" => {
                check_node_notice_kind(x639, at640)?;
            }
            "subject" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(chars_below(x639, 1), at640, "shorter than 1 characters")?;
                refuse(chars_above(x639, 128), at640, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x639, at640)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x639, at640).is_ok())
                    + usize::from(x639.is_null());
                refuse(
                    matched != 1,
                    at640,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x639, at640)?;
            }
            _ => {
                return at640.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_object_copy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k641, x642) in v.as_object().into_iter().flatten() {
        let at643 = &At::Key(at, k641);
        match k641.as_str() {
            "name" => {
                check_node_image_digest(x642, at643)?;
            }
            "copy" => {
                check_copy_id(x642, at643)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x642)), at643, "not integer")?;
                refuse(below(x642, 1), at643, "below 1")?;
            }
            _ => {
                return at643.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_object_verification(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k644, x645) in v.as_object().into_iter().flatten() {
        let at646 = &At::Key(at, k644);
        match k644.as_str() {
            "origin" => {
                check_origin_id(x645, at646)?;
            }
            "objects" => {
                refuse(!(x645.is_array()), at646, "not array")?;
                refuse(items_below(x645, 1), at646, "fewer than 1 items")?;
                refuse(items_above(x645, 64), at646, "more than 64 items")?;
                for (i, x647) in x645.as_array().into_iter().flatten().enumerate() {
                    let at648 = &At::Index(at646, i);
                    check_node_object_copy(x647, at648)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x645)), at646, "not integer")?;
            }
            _ => {
                return at646.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k649, x650) in v.as_object().into_iter().flatten() {
        let at651 = &At::Key(at, k649);
        match k649.as_str() {
            "verified" => {
                refuse(!(x650.is_array()), at651, "not array")?;
                refuse(items_above(x650, 64), at651, "more than 64 items")?;
                for (i, x652) in x650.as_array().into_iter().flatten().enumerate() {
                    let at653 = &At::Index(at651, i);
                    check_node_image_digest(x652, at653)?;
                }
            }
            _ => {
                return at651.fail("unknown field");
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
    for (k654, x655) in v.as_object().into_iter().flatten() {
        let at656 = &At::Key(at, k654);
        match k654.as_str() {
            "operation_id" => {
                check_operation_id(x655, at656)?;
            }
            "disposition_url" => {
                refuse(!(x655.is_string()), at656, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x655, at656)?;
            }
            _ => {
                return at656.fail("unknown field");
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
    for (k657, x658) in v.as_object().into_iter().flatten() {
        let at659 = &At::Key(at, k657);
        match k657.as_str() {
            "operation_id" => {
                check_operation_id(x658, at659)?;
            }
            "disposition" => {
                check_disposition(x658, at659)?;
            }
            "phase" => {
                check_node_operation_phase(x658, at659)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x658, at659).is_ok())
                    + usize::from(x658.is_null());
                refuse(
                    matched != 1,
                    at659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x658, at659).is_ok())
                    + usize::from(x658.is_null());
                refuse(
                    matched != 1,
                    at659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x658, at659).is_ok())
                    + usize::from(x658.is_null());
                refuse(
                    matched != 1,
                    at659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x658, at659).is_ok())
                    + usize::from(x658.is_null());
                refuse(
                    matched != 1,
                    at659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x658, at659).is_ok())
                    + usize::from(x658.is_null());
                refuse(
                    matched != 1,
                    at659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x658, at659).is_ok())
                    + usize::from(x658.is_null());
                refuse(
                    matched != 1,
                    at659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x658)), at659, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x658, at659).is_ok())
                    + usize::from(x658.is_null());
                refuse(
                    matched != 1,
                    at659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at659.fail("unknown field");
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
    for (k660, x661) in v.as_object().into_iter().flatten() {
        let at662 = &At::Key(at, k660);
        match k660.as_str() {
            "mutation" => {
                check_node_mutation_request(x661, at662)?;
            }
            "kind" => {
                check_pause_kind(x661, at662)?;
            }
            "retention" => {
                check_pause_retention(x661, at662)?;
            }
            "reuse" => {
                check_snapshot_reuse(x661, at662)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x661)), at662, "not integer")?;
                refuse(below(x661, 1), at662, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x661, at662)?;
            }
            "memory_compression" => {
                check_memory_compression(x661, at662)?;
            }
            "handoff" => {
                check_handoff_plan(x661, at662)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x661)), at662, "not integer")?;
                refuse(below(x661, 100), at662, "below 100")?;
                refuse(above(x661, 600000), at662, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x661.is_boolean()), at662, "not boolean")?;
            }
            _ => {
                return at662.fail("unknown field");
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
    for (k663, x664) in v.as_object().into_iter().flatten() {
        let at665 = &At::Key(at, k663);
        match k663.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x664, at665)?;
            }
            "source_execution_id" => {
                check_execution_id(x664, at665)?;
            }
            "tenancy" => {
                check_tenancy(x664, at665)?;
            }
            "state" => {
                refuse(!(x664.is_string()), at665, "not string")?;
                refuse(
                    !(matches!(x664.as_str(), Some("paused_local_ready"))),
                    at665,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x664, at665)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x664, at665)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x664)), at665, "not integer")?;
            }
            _ => {
                return at665.fail("unknown field");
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
    for (k666, x667) in v.as_object().into_iter().flatten() {
        let at668 = &At::Key(at, k666);
        match k666.as_str() {
            "endpoint_id" => {
                refuse(!(x667.is_string()), at668, "not string")?;
                refuse(!fits(&RE_1, x667), at668, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x667.is_array()), at668, "not array")?;
                refuse(items_above(x667, 32), at668, "more than 32 items")?;
                for (i, x669) in x667.as_array().into_iter().flatten().enumerate() {
                    let at670 = &At::Index(at668, i);
                    refuse(!(x669.is_string()), at670, "not string")?;
                    refuse(chars_below(x669, 1), at670, "shorter than 1 characters")?;
                    refuse(chars_above(x669, 256), at670, "longer than 256 characters")?;
                }
            }
            _ => {
                return at668.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k671, x672) in v.as_object().into_iter().flatten() {
        let at673 = &At::Key(at, k671);
        match k671.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x672)), at673, "not integer")?;
            }
            "outcome" => {
                refuse(!(x672.is_string()), at673, "not string")?;
                refuse(
                    !(matches!(x672.as_str(), Some("unreachable"))),
                    at673,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at673.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k674, x675) in v.as_object().into_iter().flatten() {
        let at676 = &At::Key(at, k674);
        match k674.as_str() {
            "class" => {
                check_node_publication_failure_class(x675, at676)?;
            }
            "reason" => {
                refuse(!(x675.is_string()), at676, "not string")?;
            }
            _ => {
                return at676.fail("unknown field");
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
    for (k677, x678) in v.as_object().into_iter().flatten() {
        let at679 = &At::Key(at, k677);
        match k677.as_str() {
            "operation_id" => {
                check_operation_id(x678, at679)?;
            }
            "fence" => {
                refuse(!(is_integer(x678)), at679, "not integer")?;
                refuse(below(x678, 0), at679, "below 0")?;
            }
            "stale" => {
                refuse(!(x678.is_array()), at679, "not array")?;
                refuse(items_above(x678, 4096), at679, "more than 4096 items")?;
                for (i, x680) in x678.as_array().into_iter().flatten().enumerate() {
                    let at681 = &At::Index(at679, i);
                    check_origin_object_name(x680, at681)?;
                }
            }
            _ => {
                return at679.fail("unknown field");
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
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "artifact_id" => {
                check_artifact_id(x683, at684)?;
            }
            "operation_id" => {
                check_operation_id(x683, at684)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x683, at684).is_ok())
                    + usize::from(x683.is_null());
                refuse(
                    matched != 1,
                    at684,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x683, at684).is_ok())
                    + usize::from(x683.is_null());
                refuse(
                    matched != 1,
                    at684,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 0), at684, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x683, at684)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x683) || x683.is_null()),
                    at684,
                    "not integer or null",
                )?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x683) || x683.is_null()),
                    at684,
                    "not integer or null",
                )?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x683) || x683.is_null()),
                    at684,
                    "not integer or null",
                )?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x683.is_string() || x683.is_null()),
                    at684,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x683, at684).is_ok())
                    + usize::from(x683.is_null());
                refuse(
                    matched != 1,
                    at684,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x683, at684).is_ok())
                    + usize::from(x683.is_null());
                refuse(
                    matched != 1,
                    at684,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x683.is_array()), at684, "not array")?;
                refuse(items_above(x683, 4096), at684, "more than 4096 items")?;
                for (i, x685) in x683.as_array().into_iter().flatten().enumerate() {
                    let at686 = &At::Index(at684, i);
                    check_object_copy_ref(x685, at686)?;
                }
            }
            "object_digests" => {
                refuse(!(x683.is_array()), at684, "not array")?;
                refuse(!unique(x683), at684, "items repeat")?;
                for (i, x687) in x683.as_array().into_iter().flatten().enumerate() {
                    let at688 = &At::Index(at684, i);
                    check_origin_object_name(x687, at688)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x683) || x683.is_null()),
                    at684,
                    "not integer or null",
                )?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x683, at684).is_ok())
                    + usize::from(x683.is_null());
                refuse(
                    matched != 1,
                    at684,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x683, at684)?;
            }
            _ => {
                return at684.fail("unknown field");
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
    for (k689, x690) in v.as_object().into_iter().flatten() {
        let at691 = &At::Key(at, k689);
        match k689.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x690, at691)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x690, at691)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x690, at691)?;
            }
            "start" => {
                check_template_start(x690, at691)?;
            }
            "memory_compression" => {
                check_memory_compression(x690, at691)?;
            }
            "tools" => {
                check_template_tools(x690, at691)?;
            }
            _ => {
                return at691.fail("unknown field");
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
                let matched = usize::from(check_node_record_m1(x693, at694).is_ok())
                    + usize::from(x693.is_null());
                refuse(
                    matched != 1,
                    at694,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x693.is_boolean()), at694, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x693)), at694, "not integer")?;
                refuse(below(x693, 1), at694, "below 1")?;
                refuse(above(x693, 300), at694, "above 300")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x693)), at694, "not integer")?;
            }
            "updated_at" => {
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

fn check_node_registration_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "view_epoch"), at, "missing field view_epoch")?;
    refuse(
        missing(v, "condemnations"),
        at,
        "missing field condemnations",
    )?;
    for (k697, x698) in v.as_object().into_iter().flatten() {
        let at699 = &At::Key(at, k697);
        match k697.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x698)), at699, "not integer")?;
                refuse(below(x698, 0), at699, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x698.is_array()), at699, "not array")?;
                for (i, x700) in x698.as_array().into_iter().flatten().enumerate() {
                    let at701 = &At::Index(at699, i);
                    check_condemnation(x700, at701)?;
                }
            }
            _ => {
                return at699.fail("unknown field");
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
    for (k702, x703) in v.as_object().into_iter().flatten() {
        let at704 = &At::Key(at, k702);
        match k702.as_str() {
            "instance" => {
                check_node_instance_key(x703, at704)?;
            }
            "node_tag" => {
                check_node_tag(x703, at704)?;
            }
            "control_address" => {
                refuse(!(x703.is_string()), at704, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x703.is_string()), at704, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x703, at704).is_ok())
                    + usize::from(x703.is_null());
                refuse(
                    matched != 1,
                    at704,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x703)), at704, "not integer")?;
                refuse(below(x703, 1), at704, "below 1")?;
                refuse(above(x703, 300), at704, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x703)), at704, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x703, at704)?;
            }
            "capabilities" => {
                refuse(!(x703.is_array()), at704, "not array")?;
                refuse(!unique(x703), at704, "items repeat")?;
                for (i, x705) in x703.as_array().into_iter().flatten().enumerate() {
                    let at706 = &At::Index(at704, i);
                    refuse(!(x705.is_string()), at706, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x703, at704)?;
            }
            "network" => {
                check_network_capability(x703, at704)?;
            }
            "cpu" => {
                check_node_cpu_label(x703, at704)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x703, at704).is_ok())
                    + usize::from(x703.is_null());
                refuse(
                    matched != 1,
                    at704,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x703, at704)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x703, at704)?;
            }
            "peer" => {
                check_node_peer_endpoint(x703, at704)?;
            }
            _ => {
                return at704.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registry_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k707, x708) in v.as_object().into_iter().flatten() {
        let at709 = &At::Key(at, k707);
        match k707.as_str() {
            "revision" => {
                refuse(!(is_integer(x708)), at709, "not integer")?;
                refuse(below(x708, 0), at709, "below 0")?;
            }
            "nodes" => {
                refuse(!(x708.is_array()), at709, "not array")?;
                for (i, x710) in x708.as_array().into_iter().flatten().enumerate() {
                    let at711 = &At::Index(at709, i);
                    check_node_record(x710, at711)?;
                }
            }
            _ => {
                return at709.fail("unknown field");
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
    for (k712, x713) in v.as_object().into_iter().flatten() {
        let at714 = &At::Key(at, k712);
        match k712.as_str() {
            "mutation" => {
                check_node_mutation_request(x713, at714)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x713)), at714, "not integer")?;
                refuse(below(x713, 1), at714, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x713)), at714, "not integer")?;
                refuse(below(x713, 1), at714, "below 1")?;
                refuse(above(x713, 32), at714, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x713)), at714, "not integer")?;
                refuse(below(x713, 1), at714, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x713, at714)?;
            }
            _ => {
                return at714.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k715, x716) in v.as_object().into_iter().flatten() {
        let at717 = &At::Key(at, k715);
        refuse(!(is_integer(x716)), at717, "not integer")?;
        refuse(below(x716, 0), at717, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k718, x719) in v.as_object().into_iter().flatten() {
        let at720 = &At::Key(at, k718);
        match k718.as_str() {
            "revision" => {
                refuse(!(is_integer(x719)), at720, "not integer")?;
                refuse(below(x719, 1), at720, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x719.is_array()), at720, "not array")?;
                for (i, x721) in x719.as_array().into_iter().flatten().enumerate() {
                    let at722 = &At::Index(at720, i);
                    refuse(!(x721.is_string()), at722, "not string")?;
                }
            }
            _ => {
                return at720.fail("unknown field");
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
    for (k723, x724) in v.as_object().into_iter().flatten() {
        let at725 = &At::Key(at, k723);
        match k723.as_str() {
            "mutation" => {
                check_node_mutation_request(x724, at725)?;
            }
            "expected_instance" => {
                check_node_instance_key(x724, at725)?;
            }
            "run" => {
                check_node_run_fence(x724, at725)?;
            }
            "restart" => {
                check_restart_application_request(x724, at725)?;
            }
            _ => {
                return at725.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k726, x727) in v.as_object().into_iter().flatten() {
        let at728 = &At::Key(at, k726);
        match k726.as_str() {
            "tenancy" => {
                check_tenancy(x727, at728)?;
            }
            "operation_id" => {
                check_operation_id(x727, at728)?;
            }
            _ => {
                return at728.fail("unknown field");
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
    for (k729, x730) in v.as_object().into_iter().flatten() {
        let at731 = &At::Key(at, k729);
        match k729.as_str() {
            "tenancy" => {
                check_tenancy(x730, at731)?;
            }
            "operation_id" => {
                check_operation_id(x730, at731)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x730)), at731, "not integer")?;
            }
            _ => {
                return at731.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k732, x733) in v.as_object().into_iter().flatten() {
        let at734 = &At::Key(at, k732);
        match k732.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x733, at734)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x733, at734).is_ok())
                    + usize::from(x733.is_null());
                refuse(
                    matched != 1,
                    at734,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at734.fail("unknown field");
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
    for (k735, x736) in v.as_object().into_iter().flatten() {
        let at737 = &At::Key(at, k735);
        match k735.as_str() {
            "restart_application" => {
                refuse(!(x736.is_boolean()), at737, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x736.is_string()), at737, "not string")?;
                refuse(!fits(&RE_4, x736), at737, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x736, at737)?;
            }
            "operation_digest" => {
                check_manifest_digest(x736, at737)?;
            }
            "tenant_id" => {
                check_tenant_id(x736, at737)?;
            }
            "tenancy" => {
                check_tenancy(x736, at737)?;
            }
            "instance_uid" => {
                refuse(!(x736.is_string()), at737, "not string")?;
                refuse(!fits(&RE_4, x736), at737, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x736, at737)?;
            }
            "resume_mode" => {
                check_resume_mode(x736, at737)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x736, at737)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x736, at737)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x736, at737)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x736, at737)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x736)), at737, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x736)), at737, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x736)), at737, "not integer")?;
                refuse(below(x736, 1), at737, "below 1")?;
            }
            "network_authority" => {
                check_node_network_authority(x736, at737)?;
            }
            "archive_target" => {
                check_archive_target(x736, at737)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x736, at737)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x736, at737)?;
            }
            "expiry" => {
                check_restore_expiry(x736, at737)?;
            }
            "activation" => {
                check_restore_activation(x736, at737)?;
            }
            _ => {
                return at737.fail("unknown field");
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
    for (k738, x739) in v.as_object().into_iter().flatten() {
        let at740 = &At::Key(at, k738);
        match k738.as_str() {
            "kind" => {
                refuse(!(x739.is_string()), at740, "not string")?;
                refuse(
                    !(matches!(x739.as_str(), Some("restore_snapshot_configured"))),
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
            "source" => {
                check_authorized_artifact_descriptor(x739, at740)?;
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
            _ => {
                return at740.fail("unknown field");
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
    for (k743, x744) in v.as_object().into_iter().flatten() {
        let at745 = &At::Key(at, k743);
        match k743.as_str() {
            "kind" => {
                refuse(!(x744.is_string()), at745, "not string")?;
                refuse(
                    !(matches!(x744.as_str(), Some("restore_snapshot_registered"))),
                    at745,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x744, at745)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x744, at745)?;
            }
            "application" => {
                check_template_start(x744, at745)?;
            }
            "mounts" => {
                refuse(!(x744.is_array()), at745, "not array")?;
                refuse(items_above(x744, 64), at745, "more than 64 items")?;
                for (i, x746) in x744.as_array().into_iter().flatten().enumerate() {
                    let at747 = &At::Index(at745, i);
                    check_node_mount_declaration(x746, at747)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x744, at745)?;
            }
            _ => {
                return at745.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k748, x749) in v.as_object().into_iter().flatten() {
        let at750 = &At::Key(at, k748);
        match k748.as_str() {
            "kind" => {
                refuse(!(x749.is_string()), at750, "not string")?;
                refuse(
                    !(matches!(x749.as_str(), Some("restore_startup_local"))),
                    at750,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x749.is_string()), at750, "not string")?;
                refuse(chars_below(x749, 1), at750, "shorter than 1 characters")?;
                refuse(chars_above(x749, 256), at750, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x749, at750)?;
            }
            "warm" => {
                check_node_warm_spec(x749, at750)?;
            }
            "mounts" => {
                refuse(!(x749.is_array()), at750, "not array")?;
                refuse(items_above(x749, 64), at750, "more than 64 items")?;
                for (i, x751) in x749.as_array().into_iter().flatten().enumerate() {
                    let at752 = &At::Index(at750, i);
                    check_node_mount_declaration(x751, at752)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x749, at750)?;
            }
            "toolkit_mounts" => {
                refuse(!(x749.is_array()), at750, "not array")?;
                refuse(items_above(x749, 8), at750, "more than 8 items")?;
                for (i, x753) in x749.as_array().into_iter().flatten().enumerate() {
                    let at754 = &At::Index(at750, i);
                    check_node_toolkit_mount(x753, at754)?;
                }
            }
            "export_path" => {
                refuse(!(x749.is_string()), at750, "not string")?;
                refuse(chars_below(x749, 2), at750, "shorter than 2 characters")?;
                refuse(
                    chars_above(x749, 4096),
                    at750,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at750.fail("unknown field");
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
    for (k755, x756) in v.as_object().into_iter().flatten() {
        let at757 = &At::Key(at, k755);
        match k755.as_str() {
            "kind" => {
                refuse(!(x756.is_string()), at757, "not string")?;
                refuse(
                    !(matches!(x756.as_str(), Some("restore_startup_registered"))),
                    at757,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x756, at757)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x756, at757)?;
            }
            "warm" => {
                check_node_warm_spec(x756, at757)?;
            }
            "application" => {
                check_template_start(x756, at757)?;
            }
            "mounts" => {
                refuse(!(x756.is_array()), at757, "not array")?;
                refuse(items_above(x756, 64), at757, "more than 64 items")?;
                for (i, x758) in x756.as_array().into_iter().flatten().enumerate() {
                    let at759 = &At::Index(at757, i);
                    check_node_mount_declaration(x758, at759)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x756, at757)?;
            }
            "toolkit_mounts" => {
                refuse(!(x756.is_array()), at757, "not array")?;
                refuse(items_above(x756, 8), at757, "more than 8 items")?;
                for (i, x760) in x756.as_array().into_iter().flatten().enumerate() {
                    let at761 = &At::Index(at757, i);
                    check_node_toolkit_mount(x760, at761)?;
                }
            }
            "export_path" => {
                refuse(!(x756.is_string()), at757, "not string")?;
                refuse(chars_below(x756, 2), at757, "shorter than 2 characters")?;
                refuse(
                    chars_above(x756, 4096),
                    at757,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at757.fail("unknown field");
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
    for (k762, x763) in v.as_object().into_iter().flatten() {
        let at764 = &At::Key(at, k762);
        match k762.as_str() {
            "state" => {
                check_node_restore_state(x763, at764)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x763, at764).is_ok())
                    + usize::from(x763.is_null());
                refuse(
                    matched != 1,
                    at764,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at764.fail("unknown field");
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
    for (k765, x766) in v.as_object().into_iter().flatten() {
        let at767 = &At::Key(at, k765);
        match k765.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x766, at767)?;
            }
            "execution_id" => {
                check_execution_id(x766, at767)?;
            }
            "tenancy" => {
                check_tenancy(x766, at767)?;
            }
            "seq" => {
                check_node_sequence(x766, at767)?;
            }
            "resume_mode" => {
                check_resume_mode(x766, at767)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x766, at767)?;
            }
            "effective_network" => {
                check_node_effective_network(x766, at767)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x766, at767)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x766)), at767, "not integer")?;
            }
            "application_start" => {
                check_application_start(x766, at767)?;
            }
            "resources" => {
                check_resource_request(x766, at767)?;
            }
            _ => {
                return at767.fail("unknown field");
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
    for (k768, x769) in v.as_object().into_iter().flatten() {
        let at770 = &At::Key(at, k768);
        match k768.as_str() {
            "restart_application" => {
                refuse(!(x769.is_boolean()), at770, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x769.is_string()), at770, "not string")?;
                refuse(!fits(&RE_4, x769), at770, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x769, at770)?;
            }
            "operation_digest" => {
                check_manifest_digest(x769, at770)?;
            }
            "tenant_id" => {
                check_tenant_id(x769, at770)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x769, at770)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x769, at770)?;
            }
            "network_authority" => {
                check_node_network_authority(x769, at770)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x769)), at770, "not integer")?;
                refuse(below(x769, 1), at770, "below 1")?;
                refuse(above(x769, 32), at770, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x769)), at770, "not integer")?;
                refuse(below(x769, 1), at770, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x769, at770)?;
            }
            _ => {
                return at770.fail("unknown field");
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
    for (k771, x772) in v.as_object().into_iter().flatten() {
        let at773 = &At::Key(at, k771);
        match k771.as_str() {
            "mutation" => {
                check_node_mutation_request(x772, at773)?;
            }
            "execution_id" => {
                check_execution_id(x772, at773)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x772, at773)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x772, at773)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x772, at773)?;
            }
            _ => {
                return at773.fail("unknown field");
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
    for (k774, x775) in v.as_object().into_iter().flatten() {
        let at776 = &At::Key(at, k774);
        match k774.as_str() {
            "operation_id" => {
                check_operation_id(x775, at776)?;
            }
            "blocks" => {
                refuse(!(is_integer(x775)), at776, "not integer")?;
                refuse(below(x775, 0), at776, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x775)), at776, "not integer")?;
                refuse(below(x775, 1), at776, "below 1")?;
            }
            _ => {
                return at776.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k777, x778) in v.as_object().into_iter().flatten() {
        let at779 = &At::Key(at, k777);
        match k777.as_str() {
            "mutation" => {
                check_node_mutation_request(x778, at779)?;
            }
            _ => {
                return at779.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k780, x781) in v.as_object().into_iter().flatten() {
        let at782 = &At::Key(at, k780);
        match k780.as_str() {
            "tenancy" => {
                check_tenancy(x781, at782)?;
            }
            "execution_id" => {
                check_execution_id(x781, at782)?;
            }
            _ => {
                return at782.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k783, x784) in v.as_object().into_iter().flatten() {
        let at785 = &At::Key(at, k783);
        match k783.as_str() {
            "export_path" => {
                refuse(!(x784.is_string()), at785, "not string")?;
                refuse(chars_below(x784, 2), at785, "shorter than 2 characters")?;
                refuse(
                    chars_above(x784, 4096),
                    at785,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x784.is_array()), at785, "not array")?;
                refuse(items_above(x784, 16), at785, "more than 16 items")?;
                for (i, x786) in x784.as_array().into_iter().flatten().enumerate() {
                    let at787 = &At::Index(at785, i);
                    check_node_export(x786, at787)?;
                }
            }
            _ => {
                return at785.fail("unknown field");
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
    for (k788, x789) in v.as_object().into_iter().flatten() {
        let at790 = &At::Key(at, k788);
        match k788.as_str() {
            "mutation" => {
                check_node_mutation_request(x789, at790)?;
            }
            "labels" => {
                refuse(!(x789.is_object()), at790, "not object")?;
                for (k791, x792) in x789.as_object().into_iter().flatten() {
                    let at793 = &At::Key(at790, k791);
                    refuse(!(x792.is_string()), at793, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x789, at790)?;
            }
            _ => {
                return at790.fail("unknown field");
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
    for (k794, x795) in v.as_object().into_iter().flatten() {
        let at796 = &At::Key(at, k794);
        match k794.as_str() {
            "tenant_id" => {
                check_tenant_id(x795, at796)?;
            }
            "cursor" => {
                refuse(
                    !(x795.is_string() || x795.is_null()),
                    at796,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x795)), at796, "not integer")?;
                refuse(below(x795, 1), at796, "below 1")?;
                refuse(above(x795, 1000), at796, "above 1000")?;
            }
            "labels" => {
                refuse(!(x795.is_object()), at796, "not object")?;
                refuse(fields_above(x795, 16), at796, "more than 16 fields")?;
                for (k797, x798) in x795.as_object().into_iter().flatten() {
                    let at799 = &At::Key(at796, k797);
                    refuse(!(x798.is_string()), at799, "not string")?;
                }
            }
            "states" => {
                refuse(!(x795.is_array()), at796, "not array")?;
                refuse(items_above(x795, 32), at796, "more than 32 items")?;
                for (i, x800) in x795.as_array().into_iter().flatten().enumerate() {
                    let at801 = &At::Index(at796, i);
                    check_node_sandbox_lifecycle(x800, at801)?;
                }
            }
            _ => {
                return at796.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k802, x803) in v.as_object().into_iter().flatten() {
        let at804 = &At::Key(at, k802);
        match k802.as_str() {
            "sandboxes" => {
                refuse(!(x803.is_array()), at804, "not array")?;
                for (i, x805) in x803.as_array().into_iter().flatten().enumerate() {
                    let at806 = &At::Index(at804, i);
                    check_node_sandbox_record(x805, at806)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x803.is_string() || x803.is_null()),
                    at804,
                    "not string or null",
                )?;
            }
            _ => {
                return at804.fail("unknown field");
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
    for (k807, x808) in v.as_object().into_iter().flatten() {
        let at809 = &At::Key(at, k807);
        match k807.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x808, at809)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x808, at809).is_ok())
                    + usize::from(x808.is_null());
                refuse(
                    matched != 1,
                    at809,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x808, at809)?;
            }
            "template_ref" => {
                refuse(!(x808.is_string()), at809, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x808, at809)?;
            }
            "backend" => {
                check_node_backend(x808, at809)?;
            }
            "cpu_template" => {
                refuse(!(x808.is_string()), at809, "not string")?;
                refuse(chars_below(x808, 1), at809, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x808, at809)?;
            }
            "tenancy" => {
                check_tenancy(x808, at809)?;
            }
            "owner" => {
                check_node_instance_key(x808, at809)?;
            }
            "seq" => {
                check_node_sequence(x808, at809)?;
            }
            "resources" => {
                check_resource_request(x808, at809)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x808)), at809, "not integer")?;
                refuse(below(x808, 1), at809, "below 1")?;
                refuse(above(x808, 32), at809, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x808, at809)?;
            }
            "class" => {
                check_sandbox_class(x808, at809)?;
            }
            "limits" => {
                check_sandbox_limits(x808, at809)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x808, at809)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x808, at809)?;
            }
            "labels" => {
                refuse(!(x808.is_object()), at809, "not object")?;
                for (k810, x811) in x808.as_object().into_iter().flatten() {
                    let at812 = &At::Key(at809, k810);
                    refuse(!(x811.is_string()), at812, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x808, at809)?;
            }
            "effective_network" => {
                check_node_effective_network(x808, at809)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x808, at809).is_ok())
                    + usize::from(x808.is_null());
                refuse(
                    matched != 1,
                    at809,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x808, at809).is_ok())
                    + usize::from(x808.is_null());
                refuse(
                    matched != 1,
                    at809,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x808, at809).is_ok())
                    + usize::from(x808.is_null());
                refuse(
                    matched != 1,
                    at809,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x808, at809)?;
            }
            "application_start" => {
                check_application_start(x808, at809)?;
            }
            "warm_key" => {
                check_warm_key(x808, at809)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x808, at809)?;
            }
            "ended_here" => {
                refuse(!(x808.is_boolean()), at809, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x808.is_boolean()), at809, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x808.is_array()), at809, "not array")?;
                refuse(items_above(x808, 64), at809, "more than 64 items")?;
                for (i, x813) in x808.as_array().into_iter().flatten().enumerate() {
                    let at814 = &At::Index(at809, i);
                    check_node_mount_declaration(x813, at814)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x808, at809)?;
            }
            "toolkit_mounts" => {
                refuse(!(x808.is_array()), at809, "not array")?;
                refuse(items_above(x808, 8), at809, "more than 8 items")?;
                for (i, x815) in x808.as_array().into_iter().flatten().enumerate() {
                    let at816 = &At::Index(at809, i);
                    check_node_toolkit_mount(x815, at816)?;
                }
            }
            "export_path" => {
                refuse(!(x808.is_string()), at809, "not string")?;
                refuse(chars_below(x808, 2), at809, "shorter than 2 characters")?;
                refuse(
                    chars_above(x808, 4096),
                    at809,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x808.is_array()), at809, "not array")?;
                refuse(items_above(x808, 16), at809, "more than 16 items")?;
                for (i, x817) in x808.as_array().into_iter().flatten().enumerate() {
                    let at818 = &At::Index(at809, i);
                    check_node_export(x817, at818)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x808, at809)?;
            }
            "created_at" => {
                refuse(!(is_integer(x808)), at809, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x808)), at809, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x808)), at809, "not integer")?;
            }
            _ => {
                return at809.fail("unknown field");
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
    for (k819, x820) in v.as_object().into_iter().flatten() {
        let at821 = &At::Key(at, k819);
        match k819.as_str() {
            "restart_application" => {
                refuse(!(x820.is_boolean()), at821, "not boolean")?;
            }
            "env" => {
                refuse(!(x820.is_object()), at821, "not object")?;
                refuse(fields_above(x820, 128), at821, "more than 128 fields")?;
                for (k822, x823) in x820.as_object().into_iter().flatten() {
                    let at824 = &At::Key(at821, k822);
                    refuse(!(x823.is_string()), at824, "not string")?;
                    refuse(
                        chars_above(x823, 32768),
                        at824,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x820)), at821, "not integer")?;
                refuse(below(x820, 1), at821, "below 1")?;
            }
            "request_id" => {
                refuse(!(x820.is_string()), at821, "not string")?;
                refuse(!fits(&RE_4, x820), at821, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x820, at821)?;
            }
            "operation_id" => {
                check_operation_id(x820, at821)?;
            }
            "tenant_id" => {
                check_tenant_id(x820, at821)?;
            }
            "key" => {
                check_warm_key(x820, at821)?;
            }
            "resources" => {
                check_resource_request(x820, at821)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x820, at821)?;
            }
            "network" => {
                check_node_network_input(x820, at821)?;
            }
            "labels" => {
                refuse(!(x820.is_object()), at821, "not object")?;
                for (k825, x826) in x820.as_object().into_iter().flatten() {
                    let at827 = &At::Key(at821, k825);
                    refuse(!(x826.is_string()), at827, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x820, at821)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x820, at821)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x820, at821)?;
            }
            "mounts" => {
                refuse(!(x820.is_array()), at821, "not array")?;
                refuse(items_above(x820, 16), at821, "more than 16 items")?;
                for (i, x828) in x820.as_array().into_iter().flatten().enumerate() {
                    let at829 = &At::Index(at821, i);
                    check_node_mount_declaration(x828, at829)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x820, at821)?;
            }
            "toolkit_mounts" => {
                refuse(!(x820.is_array()), at821, "not array")?;
                refuse(items_above(x820, 8), at821, "more than 8 items")?;
                for (i, x830) in x820.as_array().into_iter().flatten().enumerate() {
                    let at831 = &At::Index(at821, i);
                    check_node_toolkit_mount(x830, at831)?;
                }
            }
            "export_path" => {
                refuse(!(x820.is_string()), at821, "not string")?;
                refuse(chars_below(x820, 2), at821, "shorter than 2 characters")?;
                refuse(
                    chars_above(x820, 4096),
                    at821,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at821.fail("unknown field");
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
    for (k832, x833) in v.as_object().into_iter().flatten() {
        let at834 = &At::Key(at, k832);
        match k832.as_str() {
            "outcome" => {
                check_node_take_outcome(x833, at834)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x833, at834).is_ok())
                    + usize::from(x833.is_null());
                refuse(
                    matched != 1,
                    at834,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x833, at834).is_ok())
                    + usize::from(x833.is_null());
                refuse(
                    matched != 1,
                    at834,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at834.fail("unknown field");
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
    for (k835, x836) in v.as_object().into_iter().flatten() {
        let at837 = &At::Key(at, k835);
        match k835.as_str() {
            "mutation" => {
                check_node_mutation_request(x836, at837)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x836, at837)?;
            }
            "workload" => {
                check_node_workload(x836, at837)?;
            }
            "resources" => {
                check_resource_request(x836, at837)?;
            }
            "artifact_id" => {
                check_artifact_id(x836, at837)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x836, at837).is_ok())
                    + usize::from(x836.is_null());
                refuse(
                    matched != 1,
                    at837,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x836, at837)?;
            }
            "hydrate" => {
                refuse(!(x836.is_boolean()), at837, "not boolean")?;
            }
            _ => {
                return at837.fail("unknown field");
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
    for (k838, x839) in v.as_object().into_iter().flatten() {
        let at840 = &At::Key(at, k838);
        match k838.as_str() {
            "mutation" => {
                check_node_mutation_request(x839, at840)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x839, at840)?;
            }
            "object_compression" => {
                check_object_compression(x839, at840)?;
            }
            "origin" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 1), at840, "shorter than 1 characters")?;
                refuse(chars_above(x839, 128), at840, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x839, at840)?;
            }
            "startup" => {
                check_node_publish_startup(x839, at840)?;
            }
            "drop_page_cache" => {
                refuse(!(x839.is_boolean()), at840, "not boolean")?;
            }
            _ => {
                return at840.fail("unknown field");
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
    for (k841, x842) in v.as_object().into_iter().flatten() {
        let at843 = &At::Key(at, k841);
        match k841.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x842, at843)?;
            }
            "manifest" => {
                refuse(!(x842.is_object()), at843, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x842.is_array()), at843, "not array")?;
                refuse(items_above(x842, 5), at843, "more than 5 items")?;
                for (i, x844) in x842.as_array().into_iter().flatten().enumerate() {
                    let at845 = &At::Index(at843, i);
                    refuse(!(x844.is_object()), at845, "not object")?;
                }
            }
            "images" => {
                refuse(!(x842.is_array()), at843, "not array")?;
                refuse(items_below(x842, 1), at843, "fewer than 1 items")?;
                refuse(items_above(x842, 6), at843, "more than 6 items")?;
                for (i, x846) in x842.as_array().into_iter().flatten().enumerate() {
                    let at847 = &At::Index(at843, i);
                    check_published_image(x846, at847)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x842.is_string()), at843, "not string")?;
                refuse(
                    !fits(&RE_3, x842),
                    at843,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x842.is_array()), at843, "not array")?;
                refuse(items_above(x842, 4096), at843, "more than 4096 items")?;
                for (i, x848) in x842.as_array().into_iter().flatten().enumerate() {
                    let at849 = &At::Index(at843, i);
                    check_object_copy_ref(x848, at849)?;
                }
            }
            "durable_location" => {
                refuse(!(x842.is_string()), at843, "not string")?;
                refuse(chars_below(x842, 1), at843, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x842)), at843, "not integer")?;
                refuse(below(x842, 0), at843, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x842, at843)?;
            }
            _ => {
                return at843.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k850, x851) in v.as_object().into_iter().flatten() {
        let at852 = &At::Key(at, k850);
        match k850.as_str() {
            "operation_id" => {
                check_operation_id(x851, at852)?;
            }
            "state" => {
                check_node_toolkit_build_state(x851, at852)?;
            }
            "digest" => {
                check_node_image_digest(x851, at852)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x851)), at852, "not integer")?;
                refuse(below(x851, 1), at852, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x851, at852)?;
            }
            "origin" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(chars_below(x851, 1), at852, "shorter than 1 characters")?;
                refuse(chars_above(x851, 256), at852, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(
                    chars_above(x851, 4096),
                    at852,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at852.fail("unknown field");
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
    for (k853, x854) in v.as_object().into_iter().flatten() {
        let at855 = &At::Key(at, k853);
        match k853.as_str() {
            "operation_id" => {
                check_operation_id(x854, at855)?;
            }
            "toolkit" => {
                check_artifact_id(x854, at855)?;
            }
            "tenant_id" => {
                check_tenant_id(x854, at855)?;
            }
            "source" => {
                check_node_toolkit_source(x854, at855)?;
            }
            "format" => {
                check_node_toolkit_format(x854, at855)?;
            }
            "extract" => {
                refuse(!(x854.is_boolean()), at855, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x854, at855)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x854)), at855, "not integer")?;
                refuse(below(x854, 4096), at855, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x854)), at855, "not integer")?;
                refuse(below(x854, 0), at855, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x854.is_array()), at855, "not array")?;
                refuse(items_above(x854, 256), at855, "more than 256 items")?;
                for (i, x856) in x854.as_array().into_iter().flatten().enumerate() {
                    let at857 = &At::Index(at855, i);
                    refuse(!(x856.is_string()), at857, "not string")?;
                    refuse(chars_below(x856, 1), at857, "shorter than 1 characters")?;
                    refuse(chars_above(x856, 253), at857, "longer than 253 characters")?;
                }
            }
            _ => {
                return at855.fail("unknown field");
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
    for (k858, x859) in v.as_object().into_iter().flatten() {
        let at860 = &At::Key(at, k858);
        match k858.as_str() {
            "toolkit" => {
                check_artifact_id(x859, at860)?;
            }
            "digest" => {
                check_node_image_digest(x859, at860)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x859)), at860, "not integer")?;
                refuse(below(x859, 1), at860, "below 1")?;
            }
            "path" => {
                refuse(!(x859.is_string()), at860, "not string")?;
                refuse(chars_below(x859, 2), at860, "shorter than 2 characters")?;
                refuse(
                    chars_above(x859, 4096),
                    at860,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x859, at860)?;
            }
            "index" => {
                refuse(!(is_integer(x859)), at860, "not integer")?;
                refuse(below(x859, 0), at860, "below 0")?;
                refuse(above(x859, 23), at860, "above 23")?;
            }
            "copy" => {
                refuse(!(x859.is_string()), at860, "not string")?;
                refuse(!fits(&RE_4, x859), at860, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at860.fail("unknown field");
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
    for (k861, x862) in v.as_object().into_iter().flatten() {
        let at863 = &At::Key(at, k861);
        match k861.as_str() {
            "uid" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
                refuse(above(x862, 4294967294), at863, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
                refuse(above(x862, 4294967294), at863, "above 4294967294")?;
            }
            _ => {
                return at863.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k864, x865) in v.as_object().into_iter().flatten() {
        let at866 = &At::Key(at, k864);
        match k864.as_str() {
            "url" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 8), at866, "shorter than 8 characters")?;
                refuse(
                    chars_above(x865, 4096),
                    at866,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 8), at866, "shorter than 8 characters")?;
                refuse(
                    chars_above(x865, 1024),
                    at866,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 1), at866, "shorter than 1 characters")?;
                refuse(chars_above(x865, 64), at866, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 1), at866, "shorter than 1 characters")?;
                refuse(chars_above(x865, 256), at866, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 1), at866, "shorter than 1 characters")?;
                refuse(
                    chars_above(x865, 1024),
                    at866,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 1), at866, "shorter than 1 characters")?;
                refuse(
                    chars_above(x865, 4096),
                    at866,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at866.fail("unknown field");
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
    for (k867, x868) in v.as_object().into_iter().flatten() {
        let at869 = &At::Key(at, k867);
        match k867.as_str() {
            "mutation" => {
                check_node_mutation_request(x868, at869)?;
            }
            "expected_instance" => {
                check_node_instance_key(x868, at869)?;
            }
            "run" => {
                check_node_run_fence(x868, at869)?;
            }
            "update" => {
                check_update_environment_request(x868, at869)?;
            }
            _ => {
                return at869.fail("unknown field");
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
    for (k870, x871) in v.as_object().into_iter().flatten() {
        let at872 = &At::Key(at, k870);
        match k870.as_str() {
            "mutation" => {
                check_node_mutation_request(x871, at872)?;
            }
            "expected_instance" => {
                check_node_instance_key(x871, at872)?;
            }
            "run" => {
                check_node_run_fence(x871, at872)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x871)), at872, "not integer")?;
                refuse(below(x871, 1), at872, "below 1")?;
            }
            "network" => {
                check_node_network_input(x871, at872)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x871)), at872, "not integer")?;
                refuse(below(x871, 1), at872, "below 1")?;
                refuse(above(x871, 30000), at872, "above 30000")?;
            }
            _ => {
                return at872.fail("unknown field");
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
    for (k873, x874) in v.as_object().into_iter().flatten() {
        let at875 = &At::Key(at, k873);
        match k873.as_str() {
            "tenant_id" => {
                check_tenant_id(x874, at875)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x874, at875)?;
            }
            _ => {
                return at875.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k876, x877) in v.as_object().into_iter().flatten() {
        let at878 = &At::Key(at, k876);
        match k876.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x877, at878)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x877, at878).is_ok())
                    + usize::from(x877.is_null());
                refuse(
                    matched != 1,
                    at878,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at878.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k879, x880) in v.as_object().into_iter().flatten() {
        let at881 = &At::Key(at, k879);
        match k879.as_str() {
            "tenant_id" => {
                check_tenant_id(x880, at881)?;
            }
            "key" => {
                check_warm_key(x880, at881)?;
            }
            _ => {
                return at881.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k882, x883) in v.as_object().into_iter().flatten() {
        let at884 = &At::Key(at, k882);
        match k882.as_str() {
            "sandboxes" => {
                refuse(!(x883.is_array()), at884, "not array")?;
                refuse(items_above(x883, 1024), at884, "more than 1024 items")?;
                for (i, x885) in x883.as_array().into_iter().flatten().enumerate() {
                    let at886 = &At::Index(at884, i);
                    check_node_warm_listed(x885, at886)?;
                }
            }
            "truncated" => {
                refuse(!(x883.is_boolean()), at884, "not boolean")?;
            }
            _ => {
                return at884.fail("unknown field");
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
    for (k887, x888) in v.as_object().into_iter().flatten() {
        let at889 = &At::Key(at, k887);
        match k887.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x888, at889)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x888)), at889, "not integer")?;
                refuse(below(x888, 0), at889, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x888.is_boolean()), at889, "not boolean")?;
            }
            _ => {
                return at889.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k890, x891) in v.as_object().into_iter().flatten() {
        let at892 = &At::Key(at, k890);
        match k890.as_str() {
            "key" => {
                check_warm_key(x891, at892)?;
            }
            "frozen" => {
                refuse(!(x891.is_boolean()), at892, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x891.is_boolean()), at892, "not boolean")?;
            }
            _ => {
                return at892.fail("unknown field");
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
    for (k893, x894) in v.as_object().into_iter().flatten() {
        let at895 = &At::Key(at, k893);
        match k893.as_str() {
            "requested_after" => {
                refuse(!(is_integer(x894)), at895, "not integer")?;
                refuse(below(x894, 0), at895, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x894)), at895, "not integer")?;
                refuse(below(x894, 0), at895, "below 0")?;
            }
            "events" => {
                refuse(!(x894.is_array()), at895, "not array")?;
                for (i, x896) in x894.as_array().into_iter().flatten().enumerate() {
                    let at897 = &At::Index(at895, i);
                    check_node_watch_event(x896, at897)?;
                }
            }
            _ => {
                return at895.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k898, x899) in v.as_object().into_iter().flatten() {
        let at900 = &At::Key(at, k898);
        match k898.as_str() {
            "revision" => {
                refuse(!(is_integer(x899)), at900, "not integer")?;
                refuse(below(x899, 1), at900, "below 1")?;
            }
            "node" => {
                check_node_record(x899, at900)?;
            }
            _ => {
                return at900.fail("unknown field");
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
    for (k901, x902) in v.as_object().into_iter().flatten() {
        let at903 = &At::Key(at, k901);
        match k901.as_str() {
            "restart_application" => {
                refuse(!(x902.is_boolean()), at903, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x902, at903)?;
            }
            "start" => {
                check_node_start(x902, at903)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x902)), at903, "not integer")?;
                refuse(below(x902, 1), at903, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x902, at903)?;
            }
            "network" => {
                check_node_network_input(x902, at903)?;
            }
            "labels" => {
                refuse(!(x902.is_object()), at903, "not object")?;
                for (k904, x905) in x902.as_object().into_iter().flatten() {
                    let at906 = &At::Key(at903, k904);
                    refuse(!(x905.is_string()), at906, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x902, at903)?;
            }
            "limits" => {
                check_sandbox_limits(x902, at903)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x902, at903)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x902, at903)?;
            }
            "remote_memory" => {
                refuse(!(x902.is_array()), at903, "not array")?;
                refuse(items_above(x902, 1), at903, "more than 1 items")?;
                refuse(!unique(x902), at903, "items repeat")?;
                for (i, x907) in x902.as_array().into_iter().flatten().enumerate() {
                    let at908 = &At::Index(at903, i);
                    check_remote_memory_backend(x907, at908)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x902, at903)?;
            }
            "archive_target" => {
                check_archive_target(x902, at903)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x902)), at903, "not integer")?;
                refuse(below(x902, 1), at903, "below 1")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x902, at903)?;
            }
            "env" => {
                refuse(!(x902.is_object()), at903, "not object")?;
                refuse(fields_above(x902, 128), at903, "more than 128 fields")?;
                for (k909, x910) in x902.as_object().into_iter().flatten() {
                    let at911 = &At::Key(at903, k909);
                    refuse(!(x910.is_string()), at911, "not string")?;
                    refuse(
                        chars_above(x910, 32768),
                        at911,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at903.fail("unknown field");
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
    for (k912, x913) in v.as_object().into_iter().flatten() {
        let at914 = &At::Key(at, k912);
        match k912.as_str() {
            "name" => {
                check_origin_object_name(x913, at914)?;
            }
            "copy" => {
                check_copy_id(x913, at914)?;
            }
            "new" => {
                refuse(!(x913.is_boolean()), at914, "not boolean")?;
            }
            _ => {
                return at914.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k915, x916) in v.as_object().into_iter().flatten() {
        let at917 = &At::Key(at, k915);
        match k915.as_str() {
            "reached" => {
                refuse(!(x916.is_array()), at917, "not array")?;
                for (i, x918) in x916.as_array().into_iter().flatten().enumerate() {
                    let at919 = &At::Index(at917, i);
                    check_origin_object_key(x918, at919)?;
                }
            }
            _ => {
                return at917.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k920, x921) in v.as_object().into_iter().flatten() {
        let at922 = &At::Key(at, k920);
        match k920.as_str() {
            "keys" => {
                refuse(!(x921.is_array()), at922, "not array")?;
                refuse(items_above(x921, 1000), at922, "more than 1000 items")?;
                for (i, x923) in x921.as_array().into_iter().flatten().enumerate() {
                    let at924 = &At::Index(at922, i);
                    check_origin_object_key(x923, at924)?;
                }
            }
            _ => {
                return at922.fail("unknown field");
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
    for (k925, x926) in v.as_object().into_iter().flatten() {
        let at927 = &At::Key(at, k925);
        match k925.as_str() {
            "operation_id" => {
                check_operation_id(x926, at927)?;
            }
            "tenant_id" => {
                check_tenant_id(x926, at927)?;
            }
            "idempotency_key" => {
                refuse(!(x926.is_string()), at927, "not string")?;
                refuse(chars_below(x926, 1), at927, "shorter than 1 characters")?;
                refuse(chars_above(x926, 256), at927, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x926, at927)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x926, at927).is_ok())
                    + usize::from(x926.is_null());
                refuse(
                    matched != 1,
                    at927,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x926, at927)?;
            }
            "requested_completion" => {
                check_requested_completion(x926, at927)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x926, at927).is_ok())
                    + usize::from(x926.is_null());
                refuse(
                    matched != 1,
                    at927,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x926, at927).is_ok())
                    + usize::from(x926.is_null());
                refuse(
                    matched != 1,
                    at927,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x926.is_array()), at927, "not array")?;
                for (i, x928) in x926.as_array().into_iter().flatten().enumerate() {
                    let at929 = &At::Index(at927, i);
                    check_internal_operation_child(x928, at929)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x926)), at927, "not integer")?;
            }
            _ => {
                return at927.fail("unknown field");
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
    for (k930, x931) in v.as_object().into_iter().flatten() {
        let at932 = &At::Key(at, k930);
        match k930.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x931)), at932, "not integer")?;
                refuse(below(x931, 1), at932, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x931, at932)?;
            }
            _ => {
                return at932.fail("unknown field");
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
    for (k933, x934) in v.as_object().into_iter().flatten() {
        let at935 = &At::Key(at, k933);
        match k933.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x934)), at935, "not integer")?;
                refuse(below(x934, 0), at935, "below 0")?;
            }
            "events" => {
                refuse(!(x934.is_array()), at935, "not array")?;
                for (i, x936) in x934.as_array().into_iter().flatten().enumerate() {
                    let at937 = &At::Index(at935, i);
                    check_operation_event(x936, at937)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x934) || x934.is_null()),
                    at935,
                    "not integer or null",
                )?;
            }
            _ => {
                return at935.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k938, x939) in v.as_object().into_iter().flatten() {
        let at940 = &At::Key(at, k938);
        match k938.as_str() {
            "error" => {
                check_internal_error(x939, at940)?;
            }
            _ => {
                return at940.fail("unknown field");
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
    for (k941, x942) in v.as_object().into_iter().flatten() {
        let at943 = &At::Key(at, k941);
        match k941.as_str() {
            "operation_id" => {
                check_operation_id(x942, at943)?;
            }
            "holder" => {
                refuse(!(x942.is_string()), at943, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x942)), at943, "not integer")?;
                refuse(below(x942, 1), at943, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x942)), at943, "not integer")?;
            }
            _ => {
                return at943.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k944, x945) in v.as_object().into_iter().flatten() {
        let at946 = &At::Key(at, k944);
        match k944.as_str() {
            "holder" => {
                refuse(!(x945.is_string()), at946, "not string")?;
                refuse(chars_below(x945, 1), at946, "shorter than 1 characters")?;
                refuse(chars_above(x945, 256), at946, "longer than 256 characters")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x945)), at946, "not integer")?;
                refuse(below(x945, 1), at946, "below 1")?;
                refuse(above(x945, 3600), at946, "above 3600")?;
            }
            _ => {
                return at946.fail("unknown field");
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
    for (k947, x948) in v.as_object().into_iter().flatten() {
        let at949 = &At::Key(at, k947);
        match k947.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x948)), at949, "not integer")?;
                refuse(below(x948, 1), at949, "below 1")?;
            }
            "holder" => {
                refuse(!(x948.is_string()), at949, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x948)), at949, "not integer")?;
                refuse(below(x948, 1), at949, "below 1")?;
            }
            "status" => {
                check_operation_status(x948, at949)?;
            }
            "phase" => {
                check_operation_phase(x948, at949)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x948, at949).is_ok())
                    + usize::from(x948.is_null());
                refuse(
                    matched != 1,
                    at949,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x948, at949).is_ok())
                    + usize::from(x948.is_null());
                refuse(
                    matched != 1,
                    at949,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x948.is_array()), at949, "not array")?;
                for (i, x950) in x948.as_array().into_iter().flatten().enumerate() {
                    let at951 = &At::Index(at949, i);
                    check_internal_operation_child(x950, at951)?;
                }
            }
            "result" => {
                refuse(
                    !(x948.is_object() || x948.is_null()),
                    at949,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x948, at949).is_ok())
                    + usize::from(x948.is_null());
                refuse(
                    matched != 1,
                    at949,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at949.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k952, x953) in v.as_object().into_iter().flatten() {
        let at954 = &At::Key(at, k952);
        match k952.as_str() {
            "copies" => {
                refuse(!(x953.is_array()), at954, "not array")?;
                for (i, x955) in x953.as_array().into_iter().flatten().enumerate() {
                    let at956 = &At::Index(at954, i);
                    check_origin_copies_answer_copies_item(x955, at956)?;
                }
            }
            _ => {
                return at954.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k957, x958) in v.as_object().into_iter().flatten() {
        let at959 = &At::Key(at, k957);
        match k957.as_str() {
            "name" => {
                refuse(!(x958.is_string()), at959, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x958.is_string() || x958.is_null()),
                    at959,
                    "not string or null",
                )?;
            }
            _ => {
                return at959.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k960, x961) in v.as_object().into_iter().flatten() {
        let at962 = &At::Key(at, k960);
        match k960.as_str() {
            "names" => {
                refuse(!(x961.is_array()), at962, "not array")?;
                refuse(items_below(x961, 1), at962, "fewer than 1 items")?;
                refuse(items_above(x961, 4096), at962, "more than 4096 items")?;
                refuse(!unique(x961), at962, "items repeat")?;
                for (i, x963) in x961.as_array().into_iter().flatten().enumerate() {
                    let at964 = &At::Index(at962, i);
                    refuse(!(x963.is_string()), at964, "not string")?;
                    refuse(chars_below(x963, 1), at964, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at962.fail("unknown field");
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
    for (k965, x966) in v.as_object().into_iter().flatten() {
        let at967 = &At::Key(at, k965);
        match k965.as_str() {
            "root" => {
                check_blob_digest(x966, at967)?;
            }
            "holders" => {
                refuse(!(x966.is_array()), at967, "not array")?;
                refuse(items_below(x966, 1), at967, "fewer than 1 items")?;
                refuse(items_above(x966, 16), at967, "more than 16 items")?;
                refuse(!unique(x966), at967, "items repeat")?;
                for (i, x968) in x966.as_array().into_iter().flatten().enumerate() {
                    let at969 = &At::Index(at967, i);
                    check_node_instance_key(x968, at969)?;
                }
            }
            _ => {
                return at967.fail("unknown field");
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
    for (k970, x971) in v.as_object().into_iter().flatten() {
        let at972 = &At::Key(at, k970);
        match k970.as_str() {
            "instance" => {
                check_node_instance_key(x971, at972)?;
            }
            "endpoint_id" => {
                refuse(!(x971.is_string()), at972, "not string")?;
                refuse(chars_below(x971, 1), at972, "shorter than 1 characters")?;
                refuse(chars_above(x971, 256), at972, "longer than 256 characters")?;
            }
            "direct_addresses" => {
                refuse(!(x971.is_array()), at972, "not array")?;
                refuse(items_above(x971, 32), at972, "more than 32 items")?;
                for (i, x973) in x971.as_array().into_iter().flatten().enumerate() {
                    let at974 = &At::Index(at972, i);
                    refuse(!(x973.is_string()), at974, "not string")?;
                }
            }
            _ => {
                return at972.fail("unknown field");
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
    for (k975, x976) in v.as_object().into_iter().flatten() {
        let at977 = &At::Key(at, k975);
        match k975.as_str() {
            "kind" => {
                refuse(!(x976.is_string()), at977, "not string")?;
                refuse(
                    !(matches!(x976.as_str(), Some("pending"))),
                    at977,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x976, at977)?;
            }
            "tenancy" => {
                check_tenancy(x976, at977)?;
            }
            "operation_id" => {
                check_operation_id(x976, at977)?;
            }
            _ => {
                return at977.fail("unknown field");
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
    for (k978, x979) in v.as_object().into_iter().flatten() {
        let at980 = &At::Key(at, k978);
        match k978.as_str() {
            "artifact_id" => {
                check_artifact_id(x979, at980)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x979, at980)?;
            }
            "source" => {
                check_node_instance_key(x979, at980)?;
            }
            "resume_mode" => {
                check_resume_mode(x979, at980)?;
            }
            "operation_id" => {
                check_operation_id(x979, at980)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x979)), at980, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x979)), at980, "not integer")?;
            }
            _ => {
                return at980.fail("unknown field");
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
    for (k981, x982) in v.as_object().into_iter().flatten() {
        let at983 = &At::Key(at, k981);
        match k981.as_str() {
            "role" => {
                check_published_image_role(x982, at983)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x982, at983)?;
            }
            "filesystem" => {
                check_template_filesystem(x982, at983)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x982, at983).is_ok())
                    + usize::from(x982.is_null());
                refuse(
                    matched != 1,
                    at983,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at983.fail("unknown field");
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
    for (k984, x985) in v.as_object().into_iter().flatten() {
        let at986 = &At::Key(at, k984);
        match k984.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x985, at986)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x985, at986)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x985)), at986, "not integer")?;
                refuse(below(x985, 1), at986, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x985)), at986, "not integer")?;
                refuse(below(x985, 128), at986, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x985, at986)?;
            }
            _ => {
                return at986.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k987, x988) in v.as_object().into_iter().flatten() {
        let at989 = &At::Key(at, k987);
        match k987.as_str() {
            "digest" => {
                check_node_image_digest(x988, at989)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x988)), at989, "not integer")?;
                refuse(below(x988, 1), at989, "below 1")?;
            }
            "copy" => {
                refuse(!(x988.is_string()), at989, "not string")?;
                refuse(!fits(&RE_4, x988), at989, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at989.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k990, x991) in v.as_object().into_iter().flatten() {
        let at992 = &At::Key(at, k990);
        match k990.as_str() {
            "toolkits" => {
                refuse(!(x991.is_array()), at992, "not array")?;
                for (i, x993) in x991.as_array().into_iter().flatten().enumerate() {
                    let at994 = &At::Index(at992, i);
                    check_pushed_toolkit(x993, at994)?;
                }
            }
            _ => {
                return at992.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x995) in v.as_array().into_iter().flatten().enumerate() {
        let at996 = &At::Index(at, i);
        check_remote_memory_backend(x995, at996)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x997) in v.as_array().into_iter().flatten().enumerate() {
        let at998 = &At::Index(at, i);
        check_rootfs_realization(x997, at998)?;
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
    for (k999, x1000) in v.as_object().into_iter().flatten() {
        let at1001 = &At::Key(at, k999);
        match k999.as_str() {
            "publication_root" => {
                refuse(!(x1000.is_boolean()), at1001, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1000.is_boolean()), at1001, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(!fits(&RE_1, x1000), at1001, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1000.is_array()), at1001, "not array")?;
                refuse(items_above(x1000, 8), at1001, "more than 8 items")?;
                for (i, x1002) in x1000.as_array().into_iter().flatten().enumerate() {
                    let at1003 = &At::Index(at1001, i);
                    check_range_provider_hint(x1002, at1003)?;
                }
            }
            "partial" => {
                refuse(!(x1000.is_boolean()), at1001, "not boolean")?;
                refuse(!(x1000.as_bool() == Some(true)), at1001, "not true")?;
            }
            _ => {
                return at1001.fail("unknown field");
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
    for (k1004, x1005) in v.as_object().into_iter().flatten() {
        let at1006 = &At::Key(at, k1004);
        match k1004.as_str() {
            "publication_root" => {
                refuse(!(x1005.is_boolean()), at1006, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1005.is_boolean()), at1006, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1005, at1006).is_ok())
                    + usize::from(x1005.is_null());
                refuse(
                    matched != 1,
                    at1006,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(!fits(&RE_1, x1005), at1006, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1005, at1006).is_ok())
                    + usize::from(x1005.is_null());
                refuse(
                    matched != 1,
                    at1006,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 1), at1006, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1005, 240),
                    at1006,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1005, at1006).is_ok())
                    + usize::from(x1005.is_null());
                refuse(
                    matched != 1,
                    at1006,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1006.fail("unknown field");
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
    for (k1007, x1008) in v.as_object().into_iter().flatten() {
        let at1009 = &At::Key(at, k1007);
        match k1007.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1008.is_string()), at1009, "not string")?;
                refuse(chars_below(x1008, 1), at1009, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1008, 256),
                    at1009,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1008.is_string() || x1008.is_null()),
                    at1009,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1008, 256),
                    at1009,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1008.is_string() || x1008.is_null()),
                    at1009,
                    "not string or null",
                )?;
                refuse(chars_above(x1008, 64), at1009, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1008.is_array()), at1009, "not array")?;
                refuse(items_above(x1008, 64), at1009, "more than 64 items")?;
                for (i, x1010) in x1008.as_array().into_iter().flatten().enumerate() {
                    let at1011 = &At::Index(at1009, i);
                    check_range_discovery_interest(x1010, at1011)?;
                }
            }
            _ => {
                return at1009.fail("unknown field");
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
        missing(v, "members_generation"),
        at,
        "missing field members_generation",
    )?;
    refuse(
        missing(v, "members_expire_at_unix_seconds"),
        at,
        "missing field members_expire_at_unix_seconds",
    )?;
    refuse(
        missing(v, "next_member_cursor"),
        at,
        "missing field next_member_cursor",
    )?;
    for (k1012, x1013) in v.as_object().into_iter().flatten() {
        let at1014 = &At::Key(at, k1012);
        match k1012.as_str() {
            "members_generation" => {
                refuse(!(x1013.is_string()), at1014, "not string")?;
                refuse(chars_below(x1013, 1), at1014, "shorter than 1 characters")?;
                refuse(chars_above(x1013, 64), at1014, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1013)), at1014, "not integer")?;
                refuse(below(x1013, 0), at1014, "below 0")?;
            }
            "members" => {
                refuse(!(x1013.is_array()), at1014, "not array")?;
                refuse(items_above(x1013, 256), at1014, "more than 256 items")?;
                for (i, x1015) in x1013.as_array().into_iter().flatten().enumerate() {
                    let at1016 = &At::Index(at1014, i);
                    check_range_peer_member(x1015, at1016)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1013.is_string() || x1013.is_null()),
                    at1014,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1013, 256),
                    at1014,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1013.is_array()), at1014, "not array")?;
                refuse(items_above(x1013, 64), at1014, "more than 64 items")?;
                for (i, x1017) in x1013.as_array().into_iter().flatten().enumerate() {
                    let at1018 = &At::Index(at1014, i);
                    check_range_discovery_coverage(x1017, at1018)?;
                }
            }
            _ => {
                return at1014.fail("unknown field");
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
    for (k1019, x1020) in v.as_object().into_iter().flatten() {
        let at1021 = &At::Key(at, k1019);
        match k1019.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1020, at1021)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1020)), at1021, "not integer")?;
                refuse(below(x1020, 0), at1021, "below 0")?;
            }
            _ => {
                return at1021.fail("unknown field");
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
    for (k1022, x1023) in v.as_object().into_iter().flatten() {
        let at1024 = &At::Key(at, k1022);
        match k1022.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1023, at1024)?;
            }
            "direct_addresses" => {
                refuse(!(x1023.is_array()), at1024, "not array")?;
                refuse(items_above(x1023, 32), at1024, "more than 32 items")?;
                for (i, x1025) in x1023.as_array().into_iter().flatten().enumerate() {
                    let at1026 = &At::Index(at1024, i);
                    refuse(!(x1025.is_string()), at1026, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1023.is_string()), at1024, "not string")?;
                refuse(
                    !fits(&RE_18, x1023),
                    at1024,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1023.is_string()), at1024, "not string")?;
                refuse(
                    !fits(&RE_18, x1023),
                    at1024,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
                refuse(below(x1023, 0), at1024, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
                refuse(below(x1023, 0), at1024, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
                refuse(below(x1023, 0), at1024, "below 0")?;
            }
            _ => {
                return at1024.fail("unknown field");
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
    for (k1027, x1028) in v.as_object().into_iter().flatten() {
        let at1029 = &At::Key(at, k1027);
        match k1027.as_str() {
            "artifact_id" => {
                check_artifact_id(x1028, at1029)?;
            }
            "kind" => {
                check_artifact_kind(x1028, at1029)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1028, at1029)?;
            }
            "tenant_id" => {
                check_tenant_id(x1028, at1029)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1028.is_string()), at1029, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1028.is_string()), at1029, "not string")?;
                refuse(chars_below(x1028, 1), at1029, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1028, at1029)?;
            }
            "agent_wire" => {
                check_agent_wire(x1028, at1029)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1028, at1029).is_ok())
                    + usize::from(x1028.is_null());
                refuse(
                    matched != 1,
                    at1029,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1028, at1029)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1028) || x1028.is_null()),
                    at1029,
                    "not integer or null",
                )?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1028) || x1028.is_null()),
                    at1029,
                    "not integer or null",
                )?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1028) || x1028.is_null()),
                    at1029,
                    "not integer or null",
                )?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1028)), at1029, "not integer")?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1028.is_string()), at1029, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1028)), at1029, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1028, at1029).is_ok())
                    + usize::from(x1028.is_null());
                refuse(
                    matched != 1,
                    at1029,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1028, at1029).is_ok())
                    + usize::from(x1028.is_null());
                refuse(
                    matched != 1,
                    at1029,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1028.is_array()), at1029, "not array")?;
                refuse(items_above(x1028, 8), at1029, "more than 8 items")?;
                for (i, x1030) in x1028.as_array().into_iter().flatten().enumerate() {
                    let at1031 = &At::Index(at1029, i);
                    check_peer_holder(x1030, at1031)?;
                }
            }
            _ => {
                return at1029.fail("unknown field");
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
    for (k1032, x1033) in v.as_object().into_iter().flatten() {
        let at1034 = &At::Key(at, k1032);
        match k1032.as_str() {
            "cell_id" => {
                refuse(!(x1033.is_string()), at1034, "not string")?;
            }
            "holder" => {
                refuse(!(x1033.is_string()), at1034, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1033)), at1034, "not integer")?;
                refuse(below(x1033, 1), at1034, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1033)), at1034, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1033)), at1034, "not integer")?;
            }
            _ => {
                return at1034.fail("unknown field");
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
    for (k1035, x1036) in v.as_object().into_iter().flatten() {
        let at1037 = &At::Key(at, k1035);
        match k1035.as_str() {
            "holder" => {
                refuse(!(x1036.is_string()), at1037, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1036)), at1037, "not integer")?;
                refuse(below(x1036, 1), at1037, "below 1")?;
                refuse(above(x1036, 300), at1037, "above 300")?;
            }
            _ => {
                return at1037.fail("unknown field");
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
    for (k1038, x1039) in v.as_object().into_iter().flatten() {
        let at1040 = &At::Key(at, k1038);
        match k1038.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1039, at1040)?;
            }
            "tenancy" => {
                check_tenancy(x1039, at1040)?;
            }
            "operation_id" => {
                check_operation_id(x1039, at1040)?;
            }
            _ => {
                return at1040.fail("unknown field");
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
    for (k1041, x1042) in v.as_object().into_iter().flatten() {
        let at1043 = &At::Key(at, k1041);
        match k1041.as_str() {
            "artifact_id" => {
                check_artifact_id(x1042, at1043)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1042, at1043)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1042.is_string()), at1043, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1042.is_string()), at1043, "not string")?;
                refuse(chars_below(x1042, 1), at1043, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1042, at1043)?;
            }
            "agent_wire" => {
                check_agent_wire(x1042, at1043)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1042, at1043)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1042)), at1043, "not integer")?;
                refuse(below(x1042, 1), at1043, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1042)), at1043, "not integer")?;
                refuse(below(x1042, 1), at1043, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1042)), at1043, "not integer")?;
                refuse(below(x1042, 1), at1043, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1042)), at1043, "not integer")?;
                refuse(below(x1042, 1), at1043, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1042.is_string()), at1043, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1042, at1043).is_ok())
                    + usize::from(x1042.is_null());
                refuse(
                    matched != 1,
                    at1043,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1042, at1043).is_ok())
                    + usize::from(x1042.is_null());
                refuse(
                    matched != 1,
                    at1043,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1043.fail("unknown field");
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
    for (k1044, x1045) in v.as_object().into_iter().flatten() {
        let at1046 = &At::Key(at, k1044);
        match k1044.as_str() {
            "runtime" => {
                check_template_runtime(x1045, at1046)?;
            }
            "artifact_id" => {
                check_artifact_id(x1045, at1046)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1045, at1046)?;
            }
            "origin" => {
                refuse(!(x1045.is_string()), at1046, "not string")?;
                refuse(chars_below(x1045, 1), at1046, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1045, 128),
                    at1046,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1045.is_string()), at1046, "not string")?;
                refuse(chars_below(x1045, 1), at1046, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1045.is_array()), at1046, "not array")?;
                refuse(items_above(x1045, 4096), at1046, "more than 4096 items")?;
                for (i, x1047) in x1045.as_array().into_iter().flatten().enumerate() {
                    let at1048 = &At::Index(at1046, i);
                    check_object_copy_ref(x1047, at1048)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1045.is_array()), at1046, "not array")?;
                refuse(items_above(x1045, 5), at1046, "more than 5 items")?;
                for (i, x1049) in x1045.as_array().into_iter().flatten().enumerate() {
                    let at1050 = &At::Index(at1046, i);
                    refuse(!(x1049.is_object()), at1050, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1045, at1046)?;
            }
            "startups" => {
                refuse(!(x1045.is_array()), at1046, "not array")?;
                refuse(items_above(x1045, 8), at1046, "more than 8 items")?;
                for (i, x1051) in x1045.as_array().into_iter().flatten().enumerate() {
                    let at1052 = &At::Index(at1046, i);
                    check_registered_startup_ref(x1051, at1052)?;
                }
            }
            "level" => {
                check_distribution_level(x1045, at1046)?;
            }
            "flat_disk" => {
                refuse(!(x1045.is_boolean()), at1046, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1045.is_boolean()), at1046, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1045, at1046)?;
            }
            "kernel" => {
                check_tools_kernel(x1045, at1046)?;
            }
            _ => {
                return at1046.fail("unknown field");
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
    for (i, x1053) in v.as_array().into_iter().flatten().enumerate() {
        let at1054 = &At::Index(at, i);
        check_remote_memory_backend(x1053, at1054)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1055, x1056) in v.as_object().into_iter().flatten() {
        let at1057 = &At::Key(at, k1055);
        match k1055.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1056, at1057)?;
            }
            "stale" => {
                refuse(!(x1056.is_array()), at1057, "not array")?;
                refuse(items_above(x1056, 4096), at1057, "more than 4096 items")?;
                for (i, x1058) in x1056.as_array().into_iter().flatten().enumerate() {
                    let at1059 = &At::Index(at1057, i);
                    check_origin_object_name(x1058, at1059)?;
                }
            }
            _ => {
                return at1057.fail("unknown field");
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
    for (k1060, x1061) in v.as_object().into_iter().flatten() {
        let at1062 = &At::Key(at, k1060);
        match k1060.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1061, at1062)?;
            }
            "tenancy" => {
                check_tenancy(x1061, at1062)?;
            }
            "round" => {
                refuse(!(is_integer(x1061)), at1062, "not integer")?;
                refuse(below(x1061, 1), at1062, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1061, at1062)?;
            }
            "artifact" => {
                check_archive_artifact(x1061, at1062)?;
            }
            "resume_mode" => {
                check_resume_mode(x1061, at1062)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1061, at1062)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1061)), at1062, "not integer")?;
            }
            _ => {
                return at1062.fail("unknown field");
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
    for (k1063, x1064) in v.as_object().into_iter().flatten() {
        let at1065 = &At::Key(at, k1063);
        match k1063.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1064, at1065)?;
            }
            _ => {
                return at1065.fail("unknown field");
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
    for (k1066, x1067) in v.as_object().into_iter().flatten() {
        let at1068 = &At::Key(at, k1066);
        match k1066.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1067, at1068)?;
            }
            "tenancy" => {
                check_tenancy(x1067, at1068)?;
            }
            _ => {
                return at1068.fail("unknown field");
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
    for (k1069, x1070) in v.as_object().into_iter().flatten() {
        let at1071 = &At::Key(at, k1069);
        match k1069.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
                refuse(below(x1070, 1), at1071, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
                refuse(below(x1070, 1), at1071, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
                refuse(below(x1070, 1), at1071, "below 1")?;
            }
            _ => {
                return at1071.fail("unknown field");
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
    for (k1072, x1073) in v.as_object().into_iter().flatten() {
        let at1074 = &At::Key(at, k1072);
        match k1072.as_str() {
            "operation_id" => {
                refuse(!(x1073.is_string()), at1074, "not string")?;
                refuse(!fits(&RE_4, x1073), at1074, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1073.is_string()), at1074, "not string")?;
                refuse(!fits(&RE_4, x1073), at1074, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1073)), at1074, "not integer")?;
                refuse(below(x1073, 0), at1074, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1073)), at1074, "not integer")?;
                refuse(below(x1073, 0), at1074, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1073)), at1074, "not integer")?;
                refuse(below(x1073, 100), at1074, "below 100")?;
                refuse(above(x1073, 1860000), at1074, "above 1860000")?;
            }
            _ => {
                return at1074.fail("unknown field");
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
    for (k1075, x1076) in v.as_object().into_iter().flatten() {
        let at1077 = &At::Key(at, k1075);
        match k1075.as_str() {
            "family" => {
                refuse(!(x1076.is_string()), at1077, "not string")?;
                refuse(chars_below(x1076, 1), at1077, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1076, 512),
                    at1077,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            "virt" => {
                check_virt(x1076, at1077)?;
            }
            _ => {
                return at1077.fail("unknown field");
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
    for (k1078, x1079) in v.as_object().into_iter().flatten() {
        let at1080 = &At::Key(at, k1078);
        match k1078.as_str() {
            "command" => {
                refuse(!(x1079.is_string()), at1080, "not string")?;
                refuse(
                    !(matches!(x1079.as_str(), Some("resume"))),
                    at1080,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1079, at1080)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1079, at1080)?;
            }
            "target" => {
                check_node_instance_key(x1079, at1080)?;
            }
            "operation_id" => {
                check_operation_id(x1079, at1080)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1079, at1080)?;
            }
            _ => {
                return at1080.fail("unknown field");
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
    for (k1081, x1082) in v.as_object().into_iter().flatten() {
        let at1083 = &At::Key(at, k1081);
        match k1081.as_str() {
            "command" => {
                refuse(!(x1082.is_string()), at1083, "not string")?;
                refuse(
                    !(matches!(x1082.as_str(), Some("revert"))),
                    at1083,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1082, at1083)?;
            }
            "tenancy" => {
                check_tenancy(x1082, at1083)?;
            }
            "operation_id" => {
                check_operation_id(x1082, at1083)?;
            }
            _ => {
                return at1083.fail("unknown field");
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
    for (k1084, x1085) in v.as_object().into_iter().flatten() {
        let at1086 = &At::Key(at, k1084);
        match k1084.as_str() {
            "layers" => {
                refuse(!(is_integer(x1085)), at1086, "not integer")?;
                refuse(below(x1085, 0), at1086, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1085, at1086)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1085)), at1086, "not integer")?;
                refuse(below(x1085, 1), at1086, "below 1")?;
            }
            _ => {
                return at1086.fail("unknown field");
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
    for (k1087, x1088) in v.as_object().into_iter().flatten() {
        let at1089 = &At::Key(at, k1087);
        match k1087.as_str() {
            "document_digest" => {
                check_manifest_digest(x1088, at1089)?;
            }
            _ => {
                return at1089.fail("unknown field");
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
    for (i, x1090) in v.as_array().into_iter().flatten().enumerate() {
        let at1091 = &At::Index(at, i);
        check_rootfs_realization(x1090, at1091)?;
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
    for (k1092, x1093) in v.as_object().into_iter().flatten() {
        let at1094 = &At::Key(at, k1092);
        match k1092.as_str() {
            "anchors" => {
                refuse(!(x1093.is_array()), at1094, "not array")?;
                for (i, x1095) in x1093.as_array().into_iter().flatten().enumerate() {
                    let at1096 = &At::Index(at1094, i);
                    check_sandbox_anchor(x1095, at1096)?;
                }
            }
            _ => {
                return at1094.fail("unknown field");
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
    for (k1097, x1098) in v.as_object().into_iter().flatten() {
        let at1099 = &At::Key(at, k1097);
        match k1097.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1098, at1099)?;
            }
            "samples" => {
                refuse(!(x1098.is_array()), at1099, "not array")?;
                for (i, x1100) in x1098.as_array().into_iter().flatten().enumerate() {
                    let at1101 = &At::Index(at1099, i);
                    check_sandbox_diagnostics_sample(x1100, at1101)?;
                }
            }
            "truncated" => {
                refuse(!(x1098.is_boolean()), at1099, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1098.is_array()), at1099, "not array")?;
                for (i, x1102) in x1098.as_array().into_iter().flatten().enumerate() {
                    let at1103 = &At::Index(at1099, i);
                    check_sandbox_sentry_report(x1102, at1103)?;
                }
            }
            _ => {
                return at1099.fail("unknown field");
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
    for (k1104, x1105) in v.as_object().into_iter().flatten() {
        let at1106 = &At::Key(at, k1104);
        match k1104.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1105)), at1106, "not integer")?;
                refuse(below(x1105, 1), at1106, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1105)), at1106, "not integer")?;
                refuse(below(x1105, 1), at1106, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1105)), at1106, "not integer")?;
                refuse(below(x1105, 1), at1106, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1105, at1106)?;
            }
            "template_ref" => {
                refuse(!(x1105.is_string()), at1106, "not string")?;
            }
            _ => {
                return at1106.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1107, x1108) in v.as_object().into_iter().flatten() {
        let at1109 = &At::Key(at, k1107);
        match k1107.as_str() {
            "enabled" => {
                refuse(!(x1108.is_boolean()), at1109, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1108)), at1109, "not integer")?;
                refuse(below(x1108, 1), at1109, "below 1")?;
                refuse(above(x1108, 60), at1109, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1108)), at1109, "not integer")?;
                refuse(below(x1108, 1), at1109, "below 1")?;
                refuse(above(x1108, 32), at1109, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1108)), at1109, "not integer")?;
                refuse(below(x1108, 0), at1109, "below 0")?;
                refuse(above(x1108, 100), at1109, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1108.is_boolean()), at1109, "not boolean")?;
            }
            _ => {
                return at1109.fail("unknown field");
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
    for (k1110, x1111) in v.as_object().into_iter().flatten() {
        let at1112 = &At::Key(at, k1110);
        match k1110.as_str() {
            "execution_id" => {
                refuse(!(x1111.is_string()), at1112, "not string")?;
                refuse(!fits(&RE_4, x1111), at1112, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1111)), at1112, "not integer")?;
                refuse(below(x1111, 0), at1112, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1111, at1112)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1111, at1112)?;
            }
            _ => {
                return at1112.fail("unknown field");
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
    for (k1113, x1114) in v.as_object().into_iter().flatten() {
        let at1115 = &At::Key(at, k1113);
        match k1113.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1114.is_number()), at1115, "not number")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            _ => {
                return at1115.fail("unknown field");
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
    for (k1116, x1117) in v.as_object().into_iter().flatten() {
        let at1118 = &At::Key(at, k1116);
        match k1116.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1117.is_array()), at1118, "not array")?;
                refuse(items_above(x1117, 32), at1118, "more than 32 items")?;
                for (i, x1119) in x1117.as_array().into_iter().flatten().enumerate() {
                    let at1120 = &At::Index(at1118, i);
                    check_guest_oom_kill(x1119, at1120)?;
                }
            }
            "supervised" => {
                refuse(!(x1117.is_array()), at1118, "not array")?;
                refuse(items_above(x1117, 32), at1118, "more than 32 items")?;
                for (i, x1121) in x1117.as_array().into_iter().flatten().enumerate() {
                    let at1122 = &At::Index(at1118, i);
                    check_guest_supervised_command(x1121, at1122)?;
                }
            }
            "hooks" => {
                refuse(!(x1117.is_array()), at1118, "not array")?;
                refuse(items_above(x1117, 2), at1118, "more than 2 items")?;
                for (i, x1123) in x1117.as_array().into_iter().flatten().enumerate() {
                    let at1124 = &At::Index(at1118, i);
                    check_guest_hook_run(x1123, at1124)?;
                }
            }
            _ => {
                return at1118.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1125, x1126) in v.as_object().into_iter().flatten() {
        let at1127 = &At::Key(at, k1125);
        match k1125.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1126)), at1127, "not integer")?;
                refuse(below(x1126, 0), at1127, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1126)), at1127, "not integer")?;
                refuse(below(x1126, 0), at1127, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1126)), at1127, "not integer")?;
                refuse(below(x1126, 0), at1127, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1126)), at1127, "not integer")?;
                refuse(below(x1126, 0), at1127, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1126)), at1127, "not integer")?;
                refuse(below(x1126, 0), at1127, "below 0")?;
            }
            _ => {
                return at1127.fail("unknown field");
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
    for (k1128, x1129) in v.as_object().into_iter().flatten() {
        let at1130 = &At::Key(at, k1128);
        match k1128.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1129, at1130).is_ok())
                    + usize::from(x1129.is_null());
                refuse(
                    matched != 1,
                    at1130,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1129, at1130).is_ok())
                    + usize::from(x1129.is_null());
                refuse(
                    matched != 1,
                    at1130,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1130.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1131, x1132) in v.as_object().into_iter().flatten() {
        let at1133 = &At::Key(at, k1131);
        match k1131.as_str() {
            "early_kill" => {
                refuse(!(x1132.is_boolean()), at1133, "not boolean")?;
            }
            _ => {
                return at1133.fail("unknown field");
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
    for (k1134, x1135) in v.as_object().into_iter().flatten() {
        let at1136 = &At::Key(at, k1134);
        match k1134.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1135)), at1136, "not integer")?;
                refuse(below(x1135, 0), at1136, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1135)), at1136, "not integer")?;
                refuse(below(x1135, 0), at1136, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1135)), at1136, "not integer")?;
                refuse(below(x1135, 0), at1136, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1135)), at1136, "not integer")?;
                refuse(below(x1135, 0), at1136, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1135)), at1136, "not integer")?;
                refuse(below(x1135, 0), at1136, "below 0")?;
            }
            _ => {
                return at1136.fail("unknown field");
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
    for (k1137, x1138) in v.as_object().into_iter().flatten() {
        let at1139 = &At::Key(at, k1137);
        match k1137.as_str() {
            "template_ref" => {
                refuse(!(x1138.is_string()), at1139, "not string")?;
                refuse(chars_below(x1138, 1), at1139, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1138, 256),
                    at1139,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1138, at1139)?;
            }
            "backend" => {
                check_node_backend(x1138, at1139)?;
            }
            "cpu_template" => {
                refuse(!(x1138.is_string()), at1139, "not string")?;
                refuse(chars_below(x1138, 1), at1139, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1138, at1139)?;
            }
            "class" => {
                check_sandbox_class(x1138, at1139)?;
            }
            "limits" => {
                check_sandbox_limits(x1138, at1139)?;
            }
            "labels" => {
                refuse(!(x1138.is_object()), at1139, "not object")?;
                for (k1140, x1141) in x1138.as_object().into_iter().flatten() {
                    let at1142 = &At::Key(at1139, k1140);
                    refuse(!(x1141.is_string()), at1142, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1138, at1139)?;
            }
            "effective_network" => {
                check_node_effective_network(x1138, at1139)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1138)), at1139, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1138)), at1139, "not integer")?;
                refuse(below(x1138, 0), at1139, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1138)), at1139, "not integer")?;
                refuse(below(x1138, 0), at1139, "below 0")?;
                refuse(above(x1138, 4294967294), at1139, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1138, at1139)?;
            }
            "env" => {
                refuse(!(x1138.is_object()), at1139, "not object")?;
                refuse(fields_above(x1138, 256), at1139, "more than 256 fields")?;
                for (k1143, x1144) in x1138.as_object().into_iter().flatten() {
                    let at1145 = &At::Key(at1139, k1143);
                    refuse(!(x1144.is_string()), at1145, "not string")?;
                    refuse(
                        chars_above(x1144, 32768),
                        at1145,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1138)), at1139, "not integer")?;
                refuse(below(x1138, 1), at1139, "below 1")?;
                refuse(above(x1138, 32), at1139, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1138, at1139)?;
            }
            "mounts" => {
                refuse(!(x1138.is_array()), at1139, "not array")?;
                refuse(items_above(x1138, 64), at1139, "more than 64 items")?;
                for (i, x1146) in x1138.as_array().into_iter().flatten().enumerate() {
                    let at1147 = &At::Index(at1139, i);
                    check_node_mount_declaration(x1146, at1147)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1138, at1139)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1138.is_array()), at1139, "not array")?;
                refuse(items_above(x1138, 8), at1139, "more than 8 items")?;
                for (i, x1148) in x1138.as_array().into_iter().flatten().enumerate() {
                    let at1149 = &At::Index(at1139, i);
                    check_node_toolkit_mount(x1148, at1149)?;
                }
            }
            "export_path" => {
                refuse(!(x1138.is_string()), at1139, "not string")?;
                refuse(chars_below(x1138, 2), at1139, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1138, 4096),
                    at1139,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1138.is_array()), at1139, "not array")?;
                refuse(items_above(x1138, 16), at1139, "more than 16 items")?;
                for (i, x1150) in x1138.as_array().into_iter().flatten().enumerate() {
                    let at1151 = &At::Index(at1139, i);
                    check_node_export(x1150, at1151)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1138, at1139)?;
            }
            _ => {
                return at1139.fail("unknown field");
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
    for (k1152, x1153) in v.as_object().into_iter().flatten() {
        let at1154 = &At::Key(at, k1152);
        match k1152.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1153, at1154)?;
            }
            "container" => {
                refuse(!(x1153.is_string()), at1154, "not string")?;
                refuse(
                    chars_above(x1153, 1024),
                    at1154,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1153.is_string()), at1154, "not string")?;
                refuse(
                    chars_above(x1153, 1048576),
                    at1154,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1153.is_string()), at1154, "not string")?;
                refuse(
                    chars_above(x1153, 65536),
                    at1154,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1153, at1154)?;
            }
            "error" => {
                refuse(!(x1153.is_string()), at1154, "not string")?;
                refuse(
                    chars_above(x1153, 1024),
                    at1154,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1154.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1155, x1156) in v.as_object().into_iter().flatten() {
        let at1157 = &At::Key(at, k1155);
        match k1155.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1156, at1157)?;
            }
            "sentries" => {
                refuse(!(x1156.is_array()), at1157, "not array")?;
                refuse(items_above(x1156, 64), at1157, "more than 64 items")?;
                for (i, x1158) in x1156.as_array().into_iter().flatten().enumerate() {
                    let at1159 = &At::Index(at1157, i);
                    check_sandbox_sentry_dump(x1158, at1159)?;
                }
            }
            _ => {
                return at1157.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1160, x1161) in v.as_object().into_iter().flatten() {
        let at1162 = &At::Key(at, k1160);
        match k1160.as_str() {
            "containers" => {
                refuse(!(x1161.is_array()), at1162, "not array")?;
                refuse(items_above(x1161, 64), at1162, "more than 64 items")?;
                for (i, x1163) in x1161.as_array().into_iter().flatten().enumerate() {
                    let at1164 = &At::Index(at1162, i);
                    refuse(!(x1163.is_string()), at1164, "not string")?;
                    refuse(
                        chars_above(x1163, 1024),
                        at1164,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1162.fail("unknown field");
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
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1166.is_boolean()), at1167, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1166.is_array()), at1167, "not array")?;
                refuse(items_above(x1166, 1024), at1167, "more than 1024 items")?;
                for (i, x1168) in x1166.as_array().into_iter().flatten().enumerate() {
                    let at1169 = &At::Index(at1167, i);
                    check_sandbox_sentry_stuck(x1168, at1169)?;
                }
            }
            _ => {
                return at1167.fail("unknown field");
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
    for (k1170, x1171) in v.as_object().into_iter().flatten() {
        let at1172 = &At::Key(at, k1170);
        match k1170.as_str() {
            "name" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
                refuse(
                    chars_above(x1171, 128),
                    at1172,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
                refuse(
                    !(matches!(x1171.as_str(), Some("counter" | "gauge"))),
                    at1172,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1171.is_object()), at1172, "not object")?;
                for (k1173, x1174) in x1171.as_object().into_iter().flatten() {
                    let at1175 = &At::Key(at1172, k1173);
                    refuse(!(x1174.is_string()), at1175, "not string")?;
                    refuse(
                        chars_above(x1174, 256),
                        at1175,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1171)), at1172, "not integer")?;
                refuse(below(x1171, 0), at1172, "below 0")?;
            }
            _ => {
                return at1172.fail("unknown field");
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
    for (k1176, x1177) in v.as_object().into_iter().flatten() {
        let at1178 = &At::Key(at, k1176);
        match k1176.as_str() {
            "execution_id" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
                refuse(!fits(&RE_4, x1177), at1178, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1177)), at1178, "not integer")?;
                refuse(below(x1177, 0), at1178, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1177, at1178)?;
            }
            "container" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
                refuse(
                    chars_above(x1177, 1024),
                    at1178,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
                refuse(
                    chars_above(x1177, 65536),
                    at1178,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1177)), at1178, "not integer")?;
                refuse(below(x1177, 0), at1178, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1177.is_array()), at1178, "not array")?;
                refuse(items_above(x1177, 4096), at1178, "more than 4096 items")?;
                for (i, x1179) in x1177.as_array().into_iter().flatten().enumerate() {
                    let at1180 = &At::Index(at1178, i);
                    check_sandbox_sentry_metric(x1179, at1180)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1177, at1178)?;
            }
            "error" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
                refuse(
                    chars_above(x1177, 1024),
                    at1178,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1178.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1181, x1182) in v.as_object().into_iter().flatten() {
        let at1183 = &At::Key(at, k1181);
        match k1181.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
                refuse(below(x1182, 0), at1183, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
            }
            "comm" => {
                refuse(!(x1182.is_string()), at1183, "not string")?;
                refuse(chars_above(x1182, 64), at1183, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
                refuse(below(x1182, 0), at1183, "below 0")?;
            }
            "request" => {
                refuse(!(x1182.is_string()), at1183, "not string")?;
                refuse(chars_above(x1182, 64), at1183, "longer than 64 characters")?;
            }
            _ => {
                return at1183.fail("unknown field");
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
    for (k1184, x1185) in v.as_object().into_iter().flatten() {
        let at1186 = &At::Key(at, k1184);
        match k1184.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1185, at1186)?;
            }
            "execution_id" => {
                check_execution_id(x1185, at1186)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1185)), at1186, "not integer")?;
                refuse(below(x1185, 0), at1186, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1185, at1186)?;
            }
            "network" => {
                check_sandbox_network_usage(x1185, at1186)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1185, at1186)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1185, at1186)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1185)), at1186, "not integer")?;
                refuse(below(x1185, 0), at1186, "below 0")?;
            }
            _ => {
                return at1186.fail("unknown field");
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
    for (k1187, x1188) in v.as_object().into_iter().flatten() {
        let at1189 = &At::Key(at, k1187);
        match k1187.as_str() {
            "artifact_id" => {
                check_artifact_id(x1188, at1189)?;
            }
            "tenant_id" => {
                check_tenant_id(x1188, at1189)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1188.is_string()), at1189, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1188.is_string()), at1189, "not string")?;
                refuse(chars_below(x1188, 1), at1189, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1188, at1189)?;
            }
            "agent_wire" => {
                check_agent_wire(x1188, at1189)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1188, at1189).is_ok())
                    + usize::from(x1188.is_null());
                refuse(
                    matched != 1,
                    at1189,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1188, at1189)?;
            }
            "origin" => {
                check_node_instance_key(x1188, at1189)?;
            }
            "operation_id" => {
                check_operation_id(x1188, at1189)?;
            }
            _ => {
                return at1189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1190, x1191) in v.as_object().into_iter().flatten() {
        let at1192 = &At::Key(at, k1190);
        match k1190.as_str() {
            "key_id" => {
                refuse(!(x1191.is_string()), at1192, "not string")?;
                refuse(
                    !fits(&RE_20, x1191),
                    at1192,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1191.is_string()), at1192, "not string")?;
                refuse(chars_below(x1191, 38), at1192, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1191, 131072),
                    at1192,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_21, x1191),
                    at1192,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1192.fail("unknown field");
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
    for (k1193, x1194) in v.as_object().into_iter().flatten() {
        let at1195 = &At::Key(at, k1193);
        match k1193.as_str() {
            "caller" => {
                check_node_instance_key(x1194, at1195)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1194, at1195)?;
            }
            _ => {
                return at1195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1196, x1197) in v.as_object().into_iter().flatten() {
        let at1198 = &At::Key(at, k1196);
        match k1196.as_str() {
            "caller" => {
                check_node_instance_key(x1197, at1198)?;
            }
            "commit" => {
                check_archive_commit_request(x1197, at1198)?;
            }
            _ => {
                return at1198.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1199, x1200) in v.as_object().into_iter().flatten() {
        let at1201 = &At::Key(at, k1199);
        match k1199.as_str() {
            "templates" => {
                refuse(!(x1200.is_array()), at1201, "not array")?;
                refuse(items_above(x1200, 1024), at1201, "more than 1024 items")?;
                for (i, x1202) in x1200.as_array().into_iter().flatten().enumerate() {
                    let at1203 = &At::Index(at1201, i);
                    check_registered_template_ref(x1202, at1203)?;
                }
            }
            _ => {
                return at1201.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1204, x1205) in v.as_object().into_iter().flatten() {
        let at1206 = &At::Key(at, k1204);
        match k1204.as_str() {
            "caller" => {
                check_node_instance_key(x1205, at1206)?;
            }
            "request" => {
                check_handoff_commit_request(x1205, at1206)?;
            }
            _ => {
                return at1206.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1207, x1208) in v.as_object().into_iter().flatten() {
        let at1209 = &At::Key(at, k1207);
        match k1207.as_str() {
            "caller" => {
                check_node_instance_key(x1208, at1209)?;
            }
            "commit" => {
                check_replica_commit_request(x1208, at1209)?;
            }
            _ => {
                return at1209.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1210, x1211) in v.as_object().into_iter().flatten() {
        let at1212 = &At::Key(at, k1210);
        match k1210.as_str() {
            "caller" => {
                check_node_instance_key(x1211, at1212)?;
            }
            "release" => {
                check_replica_release_request(x1211, at1212)?;
            }
            _ => {
                return at1212.fail("unknown field");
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
    for (k1213, x1214) in v.as_object().into_iter().flatten() {
        let at1215 = &At::Key(at, k1213);
        match k1213.as_str() {
            "reader" => {
                check_tenant_id(x1214, at1215)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1214, at1215).is_ok())
                    + usize::from(x1214.is_null());
                refuse(
                    matched != 1,
                    at1215,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1214.is_boolean()), at1215, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1214.is_boolean()), at1215, "not boolean")?;
            }
            _ => {
                return at1215.fail("unknown field");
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
    for (k1216, x1217) in v.as_object().into_iter().flatten() {
        let at1218 = &At::Key(at, k1216);
        match k1216.as_str() {
            "templates" => {
                refuse(!(x1217.is_array()), at1218, "not array")?;
                for (i, x1219) in x1217.as_array().into_iter().flatten().enumerate() {
                    let at1220 = &At::Index(at1218, i);
                    check_store_template_record(x1219, at1220)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1217, at1218).is_ok())
                    + usize::from(x1217.is_null());
                refuse(
                    matched != 1,
                    at1218,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1218.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1221, x1222) in v.as_object().into_iter().flatten() {
        let at1223 = &At::Key(at, k1221);
        match k1221.as_str() {
            "objects" => {
                refuse(!(x1222.is_array()), at1223, "not array")?;
                refuse(items_below(x1222, 1), at1223, "fewer than 1 items")?;
                refuse(items_above(x1222, 64), at1223, "more than 64 items")?;
                for (i, x1224) in x1222.as_array().into_iter().flatten().enumerate() {
                    let at1225 = &At::Index(at1223, i);
                    check_origin_object_name(x1224, at1225)?;
                }
            }
            _ => {
                return at1223.fail("unknown field");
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
    for (k1226, x1227) in v.as_object().into_iter().flatten() {
        let at1228 = &At::Key(at, k1226);
        match k1226.as_str() {
            "runtime" => {
                check_template_runtime(x1227, at1228)?;
            }
            "artifact_id" => {
                check_artifact_id(x1227, at1228)?;
            }
            "owner" => {
                check_tenant_id(x1227, at1228)?;
            }
            "name" => {
                refuse(!(x1227.is_string()), at1228, "not string")?;
                refuse(
                    !fits(&RE_22, x1227),
                    at1228,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1227)), at1228, "not integer")?;
                refuse(below(x1227, 1), at1228, "below 1")?;
                refuse(above(x1227, 4294967295), at1228, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1227, at1228)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1227, at1228)?;
            }
            "origin" => {
                refuse(!(x1227.is_string()), at1228, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1227.is_string()), at1228, "not string")?;
                refuse(chars_below(x1227, 1), at1228, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 4096), at1228, "more than 4096 items")?;
                for (i, x1229) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1230 = &At::Index(at1228, i);
                    check_object_copy_ref(x1229, at1230)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 5), at1228, "more than 5 items")?;
                for (i, x1231) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1232 = &At::Index(at1228, i);
                    refuse(!(x1231.is_object()), at1232, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1227)), at1228, "not integer")?;
                refuse(below(x1227, 0), at1228, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1227, at1228).is_ok())
                    + usize::from(x1227.is_null());
                refuse(
                    matched != 1,
                    at1228,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1227.is_boolean()), at1228, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1227.is_boolean()), at1228, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1227)), at1228, "not integer")?;
            }
            "created" => {
                refuse(!(x1227.is_boolean()), at1228, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1227, at1228).is_ok())
                    + usize::from(x1227.is_null());
                refuse(
                    matched != 1,
                    at1228,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 8), at1228, "more than 8 items")?;
                for (i, x1233) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1234 = &At::Index(at1228, i);
                    check_template_startup(x1233, at1234)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 8), at1228, "more than 8 items")?;
                for (i, x1235) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1236 = &At::Index(at1228, i);
                    check_internal_artifact_record(x1235, at1236)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 16), at1228, "more than 16 items")?;
                for (i, x1237) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1238 = &At::Index(at1228, i);
                    check_template_mount_slot(x1237, at1238)?;
                }
            }
            "tools" => {
                check_template_tools(x1227, at1228)?;
            }
            _ => {
                return at1228.fail("unknown field");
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
    for (k1239, x1240) in v.as_object().into_iter().flatten() {
        let at1241 = &At::Key(at, k1239);
        match k1239.as_str() {
            "runtime" => {
                check_template_runtime(x1240, at1241)?;
            }
            "artifact_id" => {
                check_artifact_id(x1240, at1241)?;
            }
            "owner" => {
                check_tenant_id(x1240, at1241)?;
            }
            "name" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(
                    !fits(&RE_22, x1240),
                    at1241,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
            }
            "backend" => {
                check_node_backend(x1240, at1241)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1240, at1241)?;
            }
            "origin" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(chars_below(x1240, 1), at1241, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1240, 128),
                    at1241,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(chars_below(x1240, 1), at1241, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 4096), at1241, "more than 4096 items")?;
                refuse(!unique(x1240), at1241, "items repeat")?;
                for (i, x1242) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1243 = &At::Index(at1241, i);
                    check_manifest_digest(x1242, at1243)?;
                }
            }
            "copies" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 4096), at1241, "more than 4096 items")?;
                for (i, x1244) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1245 = &At::Index(at1241, i);
                    check_object_copy_ref(x1244, at1245)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 5), at1241, "more than 5 items")?;
                for (i, x1246) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1247 = &At::Index(at1241, i);
                    refuse(!(x1246.is_object()), at1247, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
                refuse(below(x1240, 0), at1241, "below 0")?;
            }
            "grants" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 1024), at1241, "more than 1024 items")?;
                refuse(!unique(x1240), at1241, "items repeat")?;
                for (i, x1248) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1249 = &At::Index(at1241, i);
                    check_tenant_id(x1248, at1249)?;
                }
            }
            "start" => {
                check_template_start(x1240, at1241)?;
            }
            "startup" => {
                check_template_startup(x1240, at1241)?;
            }
            "mount_slots" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 16), at1241, "more than 16 items")?;
                for (i, x1250) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1251 = &At::Index(at1241, i);
                    check_template_mount_slot(x1250, at1251)?;
                }
            }
            "verified" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 64), at1241, "more than 64 items")?;
                refuse(!unique(x1240), at1241, "items repeat")?;
                for (i, x1252) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1253 = &At::Index(at1241, i);
                    check_origin_object_name(x1252, at1253)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x1240, at1241)?;
            }
            _ => {
                return at1241.fail("unknown field");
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
    for (k1254, x1255) in v.as_object().into_iter().flatten() {
        let at1256 = &At::Key(at, k1254);
        match k1254.as_str() {
            "owner" => {
                check_tenant_id(x1255, at1256)?;
            }
            "template" => {
                check_artifact_id(x1255, at1256)?;
            }
            "startup" => {
                check_template_startup(x1255, at1256)?;
            }
            _ => {
                return at1256.fail("unknown field");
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
    for (k1257, x1258) in v.as_object().into_iter().flatten() {
        let at1259 = &At::Key(at, k1257);
        match k1257.as_str() {
            "id" => {
                check_artifact_id(x1258, at1259)?;
            }
            "tenant_id" => {
                check_tenant_id(x1258, at1259)?;
            }
            "state" => {
                check_store_toolkit_state(x1258, at1259)?;
            }
            "description" => {
                refuse(!(x1258.is_string()), at1259, "not string")?;
                refuse(
                    chars_above(x1258, 1024),
                    at1259,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1258, at1259)?;
            }
            "pushed" => {
                refuse(!(x1258.is_boolean()), at1259, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1258, at1259)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1258)), at1259, "not integer")?;
                refuse(below(x1258, 1), at1259, "below 1")?;
            }
            "error" => {
                refuse(!(x1258.is_string()), at1259, "not string")?;
                refuse(
                    chars_above(x1258, 4096),
                    at1259,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1258, at1259)?;
            }
            "copy" => {
                refuse(!(x1258.is_string()), at1259, "not string")?;
                refuse(!fits(&RE_4, x1258), at1259, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1258)), at1259, "not integer")?;
            }
            _ => {
                return at1259.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1260, x1261) in v.as_object().into_iter().flatten() {
        let at1262 = &At::Key(at, k1260);
        match k1260.as_str() {
            "description" => {
                refuse(!(x1261.is_string()), at1262, "not string")?;
                refuse(
                    chars_above(x1261, 1024),
                    at1262,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1261, at1262)?;
            }
            "pushed" => {
                refuse(!(x1261.is_boolean()), at1262, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1261, at1262)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1261)), at1262, "not integer")?;
                refuse(below(x1261, 1), at1262, "below 1")?;
            }
            "origin" => {
                refuse(!(x1261.is_string()), at1262, "not string")?;
                refuse(chars_below(x1261, 1), at1262, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1261, 256),
                    at1262,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1261.is_string()), at1262, "not string")?;
                refuse(
                    chars_above(x1261, 4096),
                    at1262,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1262.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1263, x1264) in v.as_object().into_iter().flatten() {
        let at1265 = &At::Key(at, k1263);
        match k1263.as_str() {
            "revision" => {
                refuse(!(is_integer(x1264)), at1265, "not integer")?;
                refuse(below(x1264, 0), at1265, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1264.is_array()), at1265, "not array")?;
                for (i, x1266) in x1264.as_array().into_iter().flatten().enumerate() {
                    let at1267 = &At::Index(at1265, i);
                    check_store_toolkit(x1266, at1267)?;
                }
            }
            "hosts" => {
                refuse(!(x1264.is_array()), at1265, "not array")?;
                refuse(items_above(x1264, 256), at1265, "more than 256 items")?;
                for (i, x1268) in x1264.as_array().into_iter().flatten().enumerate() {
                    let at1269 = &At::Index(at1265, i);
                    check_toolkit_host(x1268, at1269)?;
                }
            }
            _ => {
                return at1265.fail("unknown field");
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
    for (k1270, x1271) in v.as_object().into_iter().flatten() {
        let at1272 = &At::Key(at, k1270);
        match k1270.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1271, at1272).is_ok())
                    + usize::from(x1271.is_null());
                refuse(
                    matched != 1,
                    at1272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1272.fail("unknown field");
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
    for (k1273, x1274) in v.as_object().into_iter().flatten() {
        let at1275 = &At::Key(at, k1273);
        match k1273.as_str() {
            "tenant_id" => {
                check_tenant_id(x1274, at1275)?;
            }
            "id" => {
                check_warm_profile_id(x1274, at1275)?;
            }
            "source" => {
                check_warm_source(x1274, at1275)?;
            }
            "count" => {
                refuse(!(is_integer(x1274)), at1275, "not integer")?;
                refuse(below(x1274, 1), at1275, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1274)), at1275, "not integer")?;
                refuse(below(x1274, 0), at1275, "below 0")?;
            }
            "network" => {
                check_network_input(x1274, at1275)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1274, at1275).is_ok())
                    + usize::from(x1274.is_null());
                refuse(
                    matched != 1,
                    at1275,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1274)), at1275, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1274)), at1275, "not integer")?;
            }
            _ => {
                return at1275.fail("unknown field");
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
    for (k1276, x1277) in v.as_object().into_iter().flatten() {
        let at1278 = &At::Key(at, k1276);
        match k1276.as_str() {
            "source" => {
                check_warm_source(x1277, at1278)?;
            }
            "count" => {
                refuse(!(is_integer(x1277)), at1278, "not integer")?;
                refuse(below(x1277, 1), at1278, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1277)), at1278, "not integer")?;
                refuse(below(x1277, 0), at1278, "below 0")?;
            }
            "network" => {
                check_network_input(x1277, at1278)?;
            }
            "budget" => {
                refuse(!(is_integer(x1277)), at1278, "not integer")?;
                refuse(below(x1277, 0), at1278, "below 0")?;
            }
            _ => {
                return at1278.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1279, x1280) in v.as_object().into_iter().flatten() {
        let at1281 = &At::Key(at, k1279);
        match k1279.as_str() {
            "kind" => {
                refuse(!(x1280.is_string()), at1281, "not string")?;
                refuse(
                    !(matches!(x1280.as_str(), Some("tcp"))),
                    at1281,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1280)), at1281, "not integer")?;
                refuse(below(x1280, 1), at1281, "below 1")?;
                refuse(above(x1280, 65535), at1281, "above 65535")?;
            }
            _ => {
                return at1281.fail("unknown field");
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
    for (k1282, x1283) in v.as_object().into_iter().flatten() {
        let at1284 = &At::Key(at, k1282);
        match k1282.as_str() {
            "generation" => {
                refuse(!(is_integer(x1283)), at1284, "not integer")?;
                refuse(below(x1283, 0), at1284, "below 0")?;
            }
            "entries" => {
                refuse(!(x1283.is_array()), at1284, "not array")?;
                for (i, x1285) in x1283.as_array().into_iter().flatten().enumerate() {
                    let at1286 = &At::Index(at1284, i);
                    check_template_catalog_entry(x1285, at1286)?;
                }
            }
            "complete" => {
                refuse(!(x1283.is_boolean()), at1284, "not boolean")?;
            }
            _ => {
                return at1284.fail("unknown field");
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
    for (k1287, x1288) in v.as_object().into_iter().flatten() {
        let at1289 = &At::Key(at, k1287);
        match k1287.as_str() {
            "owner" => {
                check_tenant_id(x1288, at1289)?;
            }
            "name" => {
                refuse(!(x1288.is_string()), at1289, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1288, at1289)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1288, at1289).is_ok())
                    + usize::from(x1288.is_null());
                refuse(
                    matched != 1,
                    at1289,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1289.fail("unknown field");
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
    for (k1290, x1291) in v.as_object().into_iter().flatten() {
        let at1292 = &At::Key(at, k1290);
        match k1290.as_str() {
            "generation" => {
                refuse(!(is_integer(x1291)), at1292, "not integer")?;
                refuse(below(x1291, 0), at1292, "below 0")?;
            }
            "entries" => {
                refuse(!(x1291.is_array()), at1292, "not array")?;
                for (i, x1293) in x1291.as_array().into_iter().flatten().enumerate() {
                    let at1294 = &At::Index(at1292, i);
                    check_template_catalog_entry(x1293, at1294)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1291, at1292).is_ok())
                    + usize::from(x1291.is_null());
                refuse(
                    matched != 1,
                    at1292,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1292.fail("unknown field");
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
    for (k1295, x1296) in v.as_object().into_iter().flatten() {
        let at1297 = &At::Key(at, k1295);
        match k1295.as_str() {
            "record" => {
                check_store_template_record(x1296, at1297)?;
            }
            "published" => {
                refuse(!(x1296.is_boolean()), at1297, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1296.is_array()), at1297, "not array")?;
                refuse(items_above(x1296, 1024), at1297, "more than 1024 items")?;
                for (i, x1298) in x1296.as_array().into_iter().flatten().enumerate() {
                    let at1299 = &At::Index(at1297, i);
                    check_tenant_id(x1298, at1299)?;
                }
            }
            "ready" => {
                refuse(!(x1296.is_boolean()), at1297, "not boolean")?;
            }
            _ => {
                return at1297.fail("unknown field");
            }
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
    for (k1300, x1301) in v.as_object().into_iter().flatten() {
        let at1302 = &At::Key(at, k1300);
        match k1300.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 1), at1302, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 1), at1302, "below 1")?;
            }
            _ => {
                return at1302.fail("unknown field");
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

fn check_template_firmware(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sha256"), at, "missing field sha256")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1303, x1304) in v.as_object().into_iter().flatten() {
        let at1305 = &At::Key(at, k1303);
        match k1303.as_str() {
            "sha256" => {
                refuse(!(x1304.is_string()), at1305, "not string")?;
                refuse(!fits(&RE_1, x1304), at1305, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1304)), at1305, "not integer")?;
                refuse(below(x1304, 1), at1305, "below 1")?;
            }
            _ => {
                return at1305.fail("unknown field");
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
    for (k1306, x1307) in v.as_object().into_iter().flatten() {
        let at1308 = &At::Key(at, k1306);
        match k1306.as_str() {
            "kind" => {
                refuse(!(x1307.is_string()), at1308, "not string")?;
                refuse(
                    !(matches!(x1307.as_str(), Some("uefi"))),
                    at1308,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1307, at1308)?;
            }
            "firmware_state" => {
                refuse(!(x1307.is_string()), at1308, "not string")?;
                refuse(
                    !(matches!(x1307.as_str(), Some("volatile"))),
                    at1308,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1307, at1308)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1307, at1308)?;
            }
            _ => {
                return at1308.fail("unknown field");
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
    for (k1309, x1310) in v.as_object().into_iter().flatten() {
        let at1311 = &At::Key(at, k1309);
        match k1309.as_str() {
            "action" => {
                check_template_hook_action(x1310, at1311)?;
            }
            "mode" => {
                check_template_hook_mode(x1310, at1311)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1310, at1311)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 100), at1311, "below 100")?;
                refuse(above(x1310, 600000), at1311, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1310, at1311)?;
            }
            _ => {
                return at1311.fail("unknown field");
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
    for (k1312, x1313) in v.as_object().into_iter().flatten() {
        let at1314 = &At::Key(at, k1312);
        match k1312.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1313, at1314)?;
            }
            "after_restore" => {
                check_template_hook(x1313, at1314)?;
            }
            _ => {
                return at1314.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1315, x1316) in v.as_object().into_iter().flatten() {
        let at1317 = &At::Key(at, k1315);
        match k1315.as_str() {
            "kind" => {
                refuse(!(x1316.is_string()), at1317, "not string")?;
                refuse(
                    !(matches!(x1316.as_str(), Some("linux_kernel"))),
                    at1317,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1317.fail("unknown field");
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
    for (k1318, x1319) in v.as_object().into_iter().flatten() {
        let at1320 = &At::Key(at, k1318);
        match k1318.as_str() {
            "probe" => {
                check_template_liveness_probe(x1319, at1320)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 1000), at1320, "below 1000")?;
                refuse(above(x1319, 600000), at1320, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 100), at1320, "below 100")?;
                refuse(above(x1319, 60000), at1320, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 1), at1320, "below 1")?;
                refuse(above(x1319, 100), at1320, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 0), at1320, "below 0")?;
                refuse(above(x1319, 3600000), at1320, "above 3600000")?;
            }
            _ => {
                return at1320.fail("unknown field");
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
    for (k1321, x1322) in v.as_object().into_iter().flatten() {
        let at1323 = &At::Key(at, k1321);
        match k1321.as_str() {
            "name" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_above(x1322, 32), at1323, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x1322),
                    at1323,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_below(x1322, 2), at1323, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1322, 4096),
                    at1323,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_above(x1322, 64), at1323, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x1322),
                    at1323,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_below(x1322, 1), at1323, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1322, 256),
                    at1323,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1322, at1323)?;
            }
            "required" => {
                refuse(!(x1322.is_boolean()), at1323, "not boolean")?;
            }
            _ => {
                return at1323.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "os" => {
                refuse(!(x1325.is_string()), at1326, "not string")?;
                refuse(
                    !(matches!(
                        x1325.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1326,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1325.is_string()), at1326, "not string")?;
                refuse(
                    !(matches!(x1325.as_str(), Some("x86_64" | "aarch64"))),
                    at1326,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1326.fail("unknown field");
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
    for (k1327, x1328) in v.as_object().into_iter().flatten() {
        let at1329 = &At::Key(at, k1327);
        match k1327.as_str() {
            "request" => {
                check_node_template_publish_request(x1328, at1329)?;
            }
            "backend" => {
                check_node_backend(x1328, at1329)?;
            }
            "name" => {
                refuse(!(x1328.is_string()), at1329, "not string")?;
                refuse(
                    !fits(&RE_22, x1328),
                    at1329,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1328, at1329)?;
            }
            "grants" => {
                refuse(!(x1328.is_array()), at1329, "not array")?;
                refuse(items_above(x1328, 1024), at1329, "more than 1024 items")?;
                refuse(!unique(x1328), at1329, "items repeat")?;
                for (i, x1330) in x1328.as_array().into_iter().flatten().enumerate() {
                    let at1331 = &At::Index(at1329, i);
                    check_tenant_id(x1330, at1331)?;
                }
            }
            "start" => {
                check_template_start(x1328, at1329)?;
            }
            "startup" => {
                check_published_startup_plan(x1328, at1329)?;
            }
            _ => {
                return at1329.fail("unknown field");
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
    for (k1332, x1333) in v.as_object().into_iter().flatten() {
        let at1334 = &At::Key(at, k1332);
        match k1332.as_str() {
            "probe" => {
                check_readiness_probe(x1333, at1334)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1333)), at1334, "not integer")?;
                refuse(below(x1333, 100), at1334, "below 100")?;
                refuse(above(x1333, 60000), at1334, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1333)), at1334, "not integer")?;
                refuse(below(x1333, 1), at1334, "below 1")?;
                refuse(above(x1333, 1800), at1334, "above 1800")?;
            }
            _ => {
                return at1334.fail("unknown field");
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
    for (k1335, x1336) in v.as_object().into_iter().flatten() {
        let at1337 = &At::Key(at, k1335);
        match k1335.as_str() {
            "platform" => {
                check_template_platform(x1336, at1337)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1336, at1337).is_ok())
                    + usize::from(check_template_firmware_boot(x1336, at1337).is_ok());
                refuse(
                    matched != 1,
                    at1337,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1337.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1338, x1339) in v.as_object().into_iter().flatten() {
        let at1340 = &At::Key(at, k1338);
        match k1338.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1339.is_boolean()), at1340, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1339.is_boolean()), at1340, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1339.is_boolean()), at1340, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1339.is_boolean()), at1340, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1339.is_boolean()), at1340, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1339.is_boolean()), at1340, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1339.is_boolean()), at1340, "not boolean")?;
            }
            _ => {
                return at1340.fail("unknown field");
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
    for (k1341, x1342) in v.as_object().into_iter().flatten() {
        let at1343 = &At::Key(at, k1341);
        match k1341.as_str() {
            "stop" => {
                check_application_stop(x1342, at1343)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1342)), at1343, "not integer")?;
                refuse(below(x1342, 0), at1343, "below 0")?;
                refuse(above(x1342, 4294967294), at1343, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1342.is_array()), at1343, "not array")?;
                refuse(items_below(x1342, 1), at1343, "fewer than 1 items")?;
                refuse(items_above(x1342, 256), at1343, "more than 256 items")?;
                for (i, x1344) in x1342.as_array().into_iter().flatten().enumerate() {
                    let at1345 = &At::Index(at1343, i);
                    refuse(!(x1344.is_string()), at1345, "not string")?;
                    refuse(chars_below(x1344, 1), at1345, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1344, 4096),
                        at1345,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1342.is_object()), at1343, "not object")?;
                refuse(fields_above(x1342, 128), at1343, "more than 128 fields")?;
                for (k1346, x1347) in x1342.as_object().into_iter().flatten() {
                    let at1348 = &At::Key(at1343, k1346);
                    refuse(!(x1347.is_string()), at1348, "not string")?;
                    refuse(
                        chars_above(x1347, 32768),
                        at1348,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1342, at1343).is_ok())
                    + usize::from(x1342.is_null());
                refuse(
                    matched != 1,
                    at1343,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1342, at1343).is_ok())
                    + usize::from(x1342.is_null());
                refuse(
                    matched != 1,
                    at1343,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1342, at1343)?;
            }
            "liveness" => {
                check_template_liveness(x1342, at1343)?;
            }
            "restart" => {
                check_template_restart(x1342, at1343)?;
            }
            "envd" => {
                refuse(!(x1342.is_boolean()), at1343, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1342.is_boolean()), at1343, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1342, at1343)?;
            }
            "disk_atime" => {
                check_disk_atime(x1342, at1343)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1342)), at1343, "not integer")?;
                refuse(below(x1342, 1), at1343, "below 1")?;
                refuse(above(x1342, 1048576), at1343, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1342, at1343)?;
            }
            _ => {
                return at1343.fail("unknown field");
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
    for (k1349, x1350) in v.as_object().into_iter().flatten() {
        let at1351 = &At::Key(at, k1349);
        match k1349.as_str() {
            "artifact_id" => {
                check_artifact_id(x1350, at1351)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1350)), at1351, "not integer")?;
                refuse(below(x1350, 1), at1351, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1350)), at1351, "not integer")?;
                refuse(below(x1350, 128), at1351, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1350, at1351)?;
            }
            "class" => {
                check_node_class(x1350, at1351)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1350.is_string()), at1351, "not string")?;
                refuse(
                    !fits(&RE_3, x1350),
                    at1351,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1350)), at1351, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1350, at1351)?;
            }
            _ => {
                return at1351.fail("unknown field");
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
    for (k1352, x1353) in v.as_object().into_iter().flatten() {
        let at1354 = &At::Key(at, k1352);
        match k1352.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1353)), at1354, "not integer")?;
                refuse(below(x1353, 1), at1354, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1353)), at1354, "not integer")?;
                refuse(below(x1353, 1), at1354, "below 1")?;
            }
            "refused" => {
                refuse(!(x1353.is_array()), at1354, "not array")?;
                refuse(items_above(x1353, 1024), at1354, "more than 1024 items")?;
                for (i, x1355) in x1353.as_array().into_iter().flatten().enumerate() {
                    let at1356 = &At::Index(at1354, i);
                    check_template_target_refusal(x1355, at1356)?;
                }
            }
            _ => {
                return at1354.fail("unknown field");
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
    for (k1357, x1358) in v.as_object().into_iter().flatten() {
        let at1359 = &At::Key(at, k1357);
        match k1357.as_str() {
            "fence" => {
                refuse(!(is_integer(x1358)), at1359, "not integer")?;
                refuse(below(x1358, 1), at1359, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1358)), at1359, "not integer")?;
                refuse(below(x1358, 1), at1359, "below 1")?;
            }
            "templates" => {
                refuse(!(x1358.is_array()), at1359, "not array")?;
                refuse(items_above(x1358, 1024), at1359, "more than 1024 items")?;
                for (i, x1360) in x1358.as_array().into_iter().flatten().enumerate() {
                    let at1361 = &At::Index(at1359, i);
                    check_registered_template_ref(x1360, at1361)?;
                }
            }
            "toolkits" => {
                refuse(!(x1358.is_array()), at1359, "not array")?;
                refuse(items_above(x1358, 8192), at1359, "more than 8192 items")?;
                for (i, x1362) in x1358.as_array().into_iter().flatten().enumerate() {
                    let at1363 = &At::Index(at1359, i);
                    check_pushed_toolkit(x1362, at1363)?;
                }
            }
            "tools" => {
                refuse(!(x1358.is_array()), at1359, "not array")?;
                refuse(items_above(x1358, 256), at1359, "more than 256 items")?;
                for (i, x1364) in x1358.as_array().into_iter().flatten().enumerate() {
                    let at1365 = &At::Index(at1359, i);
                    check_tools_image(x1364, at1365)?;
                }
            }
            "kernels" => {
                refuse(!(x1358.is_array()), at1359, "not array")?;
                refuse(items_above(x1358, 256), at1359, "more than 256 items")?;
                for (i, x1366) in x1358.as_array().into_iter().flatten().enumerate() {
                    let at1367 = &At::Index(at1359, i);
                    check_tools_kernel(x1366, at1367)?;
                }
            }
            _ => {
                return at1359.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "artifact_id" => {
                check_artifact_id(x1369, at1370)?;
            }
            "reason" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    !(matches!(
                        x1369.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1370,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1370.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "release" => {
                check_tools_release_name(x1372, at1373)?;
            }
            "image" => {
                check_tools_image(x1372, at1373)?;
            }
            "kernel" => {
                check_tools_kernel(x1372, at1373)?;
            }
            _ => {
                return at1373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1374, x1375) in v.as_object().into_iter().flatten() {
        let at1376 = &At::Key(at, k1374);
        match k1374.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1375)), at1376, "not integer")?;
                refuse(below(x1375, 1), at1376, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1375)), at1376, "not integer")?;
                refuse(below(x1375, 1), at1376, "below 1")?;
            }
            _ => {
                return at1376.fail("unknown field");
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
    for (k1377, x1378) in v.as_object().into_iter().flatten() {
        let at1379 = &At::Key(at, k1377);
        match k1377.as_str() {
            "tenant_id" => {
                check_tenant_id(x1378, at1379)?;
            }
            "archived" => {
                refuse(!(is_integer(x1378)), at1379, "not integer")?;
                refuse(below(x1378, 1), at1379, "below 1")?;
            }
            _ => {
                return at1379.fail("unknown field");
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
    for (k1380, x1381) in v.as_object().into_iter().flatten() {
        let at1382 = &At::Key(at, k1380);
        match k1380.as_str() {
            "tenant_id" => {
                check_tenant_id(x1381, at1382)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1381, at1382)?;
            }
            "revoked" => {
                refuse(!(x1381.is_boolean()), at1382, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1381, at1382)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1381, at1382)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1381.is_number()), at1382, "not number")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1381, at1382)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1381, at1382)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 1), at1382, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 1), at1382, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 1), at1382, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1381, at1382)?;
            }
            "max_class" => {
                check_sandbox_class(x1381, at1382)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1381, at1382)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1381, at1382)?;
            }
            "virt" => {
                check_tenant_virt(x1381, at1382)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1381, at1382)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 1), at1382, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
            }
            _ => {
                return at1382.fail("unknown field");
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
    for (k1383, x1384) in v.as_object().into_iter().flatten() {
        let at1385 = &At::Key(at, k1383);
        match k1383.as_str() {
            "revision" => {
                refuse(!(is_integer(x1384)), at1385, "not integer")?;
                refuse(below(x1384, 0), at1385, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1384)), at1385, "not integer")?;
                refuse(below(x1384, 0), at1385, "below 0")?;
            }
            "policies" => {
                refuse(!(x1384.is_array()), at1385, "not array")?;
                for (i, x1386) in x1384.as_array().into_iter().flatten().enumerate() {
                    let at1387 = &At::Index(at1385, i);
                    check_tenant_policy(x1386, at1387)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1384.is_array()), at1385, "not array")?;
                for (i, x1388) in x1384.as_array().into_iter().flatten().enumerate() {
                    let at1389 = &At::Index(at1385, i);
                    check_store_warm_profile(x1388, at1389)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1384.is_array()), at1385, "not array")?;
                for (i, x1390) in x1384.as_array().into_iter().flatten().enumerate() {
                    let at1391 = &At::Index(at1385, i);
                    check_warm_template_view(x1390, at1391)?;
                }
            }
            _ => {
                return at1385.fail("unknown field");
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
    for (k1392, x1393) in v.as_object().into_iter().flatten() {
        let at1394 = &At::Key(at, k1392);
        match k1392.as_str() {
            "tenant_id" => {
                check_tenant_id(x1393, at1394)?;
            }
            "name" => {
                check_tenant_name(x1393, at1394)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1393)), at1394, "not integer")?;
            }
            _ => {
                return at1394.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1395, x1396) in v.as_object().into_iter().flatten() {
        let at1397 = &At::Key(at, k1395);
        match k1395.as_str() {
            "name" => {
                check_tenant_name(x1396, at1397)?;
            }
            _ => {
                return at1397.fail("unknown field");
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
    for (k1398, x1399) in v.as_object().into_iter().flatten() {
        let at1400 = &At::Key(at, k1398);
        match k1398.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1399) || x1399.is_null()),
                    at1400,
                    "not integer or null",
                )?;
                refuse(below(x1399, 1), at1400, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1399) || x1399.is_null()),
                    at1400,
                    "not integer or null",
                )?;
                refuse(below(x1399, 1), at1400, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1399)), at1400, "not integer")?;
                refuse(below(x1399, 1), at1400, "below 1")?;
                refuse(above(x1399, 3600), at1400, "above 3600")?;
            }
            _ => {
                return at1400.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1401, x1402) in v.as_object().into_iter().flatten() {
        let at1403 = &At::Key(at, k1401);
        match k1401.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1402, at1403)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1402, at1403)?;
            }
            _ => {
                return at1403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1404, x1405) in v.as_object().into_iter().flatten() {
        let at1406 = &At::Key(at, k1404);
        match k1404.as_str() {
            "operation_id" => {
                check_operation_id(x1405, at1406)?;
            }
            "error" => {
                refuse(!(x1405.is_string()), at1406, "not string")?;
                refuse(
                    chars_above(x1405, 4096),
                    at1406,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1406.fail("unknown field");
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
    for (k1407, x1408) in v.as_object().into_iter().flatten() {
        let at1409 = &At::Key(at, k1407);
        match k1407.as_str() {
            "hosts" => {
                refuse(!(x1408.is_array()), at1409, "not array")?;
                refuse(items_above(x1408, 256), at1409, "more than 256 items")?;
                refuse(!unique(x1408), at1409, "items repeat")?;
                for (i, x1410) in x1408.as_array().into_iter().flatten().enumerate() {
                    let at1411 = &At::Index(at1409, i);
                    check_toolkit_host(x1410, at1411)?;
                }
            }
            _ => {
                return at1409.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1412, x1413) in v.as_object().into_iter().flatten() {
        let at1414 = &At::Key(at, k1412);
        match k1412.as_str() {
            "tenant_id" => {
                check_tenant_id(x1413, at1414)?;
            }
            "pushed" => {
                refuse(!(x1413.is_boolean()), at1414, "not boolean")?;
            }
            _ => {
                return at1414.fail("unknown field");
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
    for (k1415, x1416) in v.as_object().into_iter().flatten() {
        let at1417 = &At::Key(at, k1415);
        match k1415.as_str() {
            "operation_id" => {
                check_operation_id(x1416, at1417)?;
            }
            "digest" => {
                check_node_image_digest(x1416, at1417)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1416)), at1417, "not integer")?;
                refuse(below(x1416, 1), at1417, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1416, at1417)?;
            }
            "origin" => {
                refuse(!(x1416.is_string()), at1417, "not string")?;
                refuse(chars_below(x1416, 1), at1417, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1416, 256),
                    at1417,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1417.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1418, x1419) in v.as_object().into_iter().flatten() {
        let at1420 = &At::Key(at, k1418);
        match k1418.as_str() {
            "description" => {
                refuse(!(x1419.is_string()), at1420, "not string")?;
                refuse(
                    chars_above(x1419, 1024),
                    at1420,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1419, at1420)?;
            }
            "pushed" => {
                refuse(!(x1419.is_boolean()), at1420, "not boolean")?;
            }
            _ => {
                return at1420.fail("unknown field");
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
    for (k1421, x1422) in v.as_object().into_iter().flatten() {
        let at1423 = &At::Key(at, k1421);
        match k1421.as_str() {
            "system" => {
                refuse(!(x1422.is_string()), at1423, "not string")?;
                refuse(
                    !(matches!(x1422.as_str(), Some("linux" | "windows" | "macos"))),
                    at1423,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1422.is_string()), at1423, "not string")?;
                refuse(
                    !(matches!(x1422.as_str(), Some("x86_64" | "aarch64"))),
                    at1423,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1422.is_string()), at1423, "not string")?;
                refuse(
                    !(matches!(x1422.as_str(), Some("plain" | "envd" | "agent"))),
                    at1423,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1422, at1423)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1422)), at1423, "not integer")?;
                refuse(below(x1422, 1), at1423, "below 1")?;
            }
            "format" => {
                refuse(!(x1422.is_string()), at1423, "not string")?;
                refuse(
                    !(matches!(x1422.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1423,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1422.is_string()), at1423, "not string")?;
                refuse(
                    !fits(&RE_5, x1422),
                    at1423,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1422, at1423)?;
            }
            "envd_version" => {
                check_envd_version(x1422, at1423)?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1422)), at1423, "not integer")?;
                refuse(below(x1422, 1), at1423, "below 1")?;
            }
            "copy" => {
                refuse(!(x1422.is_string()), at1423, "not string")?;
                refuse(!fits(&RE_4, x1422), at1423, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1423.fail("unknown field");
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
    for (k1424, x1425) in v.as_object().into_iter().flatten() {
        let at1426 = &At::Key(at, k1424);
        match k1424.as_str() {
            "architecture" => {
                refuse(!(x1425.is_string()), at1426, "not string")?;
                refuse(
                    !(matches!(x1425.as_str(), Some("x86_64" | "aarch64"))),
                    at1426,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1425.is_string()), at1426, "not string")?;
                refuse(
                    !(matches!(x1425.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1426,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1425, at1426)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 1), at1426, "below 1")?;
            }
            "release" => {
                refuse(!(x1425.is_string()), at1426, "not string")?;
                refuse(chars_below(x1425, 1), at1426, "shorter than 1 characters")?;
                refuse(chars_above(x1425, 64), at1426, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_25, x1425),
                    at1426,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 1), at1426, "below 1")?;
            }
            "copy" => {
                refuse(!(x1425.is_string()), at1426, "not string")?;
                refuse(!fits(&RE_4, x1425), at1426, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1426.fail("unknown field");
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
    for (k1427, x1428) in v.as_object().into_iter().flatten() {
        let at1429 = &At::Key(at, k1427);
        match k1427.as_str() {
            "name" => {
                check_tools_release_name(x1428, at1429)?;
            }
            "state" => {
                check_tools_release_state(x1428, at1429)?;
            }
            "images" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_below(x1428, 1), at1429, "fewer than 1 items")?;
                refuse(items_above(x1428, 16), at1429, "more than 16 items")?;
                for (i, x1430) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1431 = &At::Index(at1429, i);
                    check_tools_image(x1430, at1431)?;
                }
            }
            "kernels" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_above(x1428, 8), at1429, "more than 8 items")?;
                for (i, x1432) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1433 = &At::Index(at1429, i);
                    check_tools_kernel(x1432, at1433)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1428)), at1429, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1428)), at1429, "not integer")?;
                refuse(below(x1428, 1), at1429, "below 1")?;
            }
            _ => {
                return at1429.fail("unknown field");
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
    for (k1434, x1435) in v.as_object().into_iter().flatten() {
        let at1436 = &At::Key(at, k1434);
        match k1434.as_str() {
            "origin_id" => {
                check_origin_id(x1435, at1436)?;
            }
            "images" => {
                refuse(!(x1435.is_array()), at1436, "not array")?;
                refuse(items_below(x1435, 1), at1436, "fewer than 1 items")?;
                refuse(items_above(x1435, 16), at1436, "more than 16 items")?;
                for (i, x1437) in x1435.as_array().into_iter().flatten().enumerate() {
                    let at1438 = &At::Index(at1436, i);
                    check_tools_image(x1437, at1438)?;
                }
            }
            "kernels" => {
                refuse(!(x1435.is_array()), at1436, "not array")?;
                refuse(items_above(x1435, 8), at1436, "more than 8 items")?;
                for (i, x1439) in x1435.as_array().into_iter().flatten().enumerate() {
                    let at1440 = &At::Index(at1436, i);
                    check_tools_kernel(x1439, at1440)?;
                }
            }
            _ => {
                return at1436.fail("unknown field");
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
    for (k1441, x1442) in v.as_object().into_iter().flatten() {
        let at1443 = &At::Key(at, k1441);
        match k1441.as_str() {
            "releases" => {
                refuse(!(x1442.is_array()), at1443, "not array")?;
                refuse(items_above(x1442, 4096), at1443, "more than 4096 items")?;
                for (i, x1444) in x1442.as_array().into_iter().flatten().enumerate() {
                    let at1445 = &At::Index(at1443, i);
                    check_tools_release(x1444, at1445)?;
                }
            }
            _ => {
                return at1443.fail("unknown field");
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
    for (k1446, x1447) in v.as_object().into_iter().flatten() {
        let at1448 = &At::Key(at, k1446);
        match k1446.as_str() {
            "operation_id" => {
                refuse(!(x1447.is_string()), at1448, "not string")?;
                refuse(!fits(&RE_4, x1447), at1448, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1447.is_string()), at1448, "not string")?;
                refuse(!fits(&RE_4, x1447), at1448, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1447)), at1448, "not integer")?;
                refuse(below(x1447, 0), at1448, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1447, at1448)?;
            }
            "env" => {
                refuse(!(x1447.is_object()), at1448, "not object")?;
                refuse(fields_above(x1447, 128), at1448, "more than 128 fields")?;
                for (k1449, x1450) in x1447.as_object().into_iter().flatten() {
                    let at1451 = &At::Key(at1448, k1449);
                    refuse(!(x1450.is_string()), at1451, "not string")?;
                    refuse(
                        chars_above(x1450, 32768),
                        at1451,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1447.is_array()), at1448, "not array")?;
                refuse(items_above(x1447, 128), at1448, "more than 128 items")?;
                refuse(!unique(x1447), at1448, "items repeat")?;
                for (i, x1452) in x1447.as_array().into_iter().flatten().enumerate() {
                    let at1453 = &At::Index(at1448, i);
                    refuse(!(x1452.is_string()), at1453, "not string")?;
                    refuse(
                        chars_above(x1452, 256),
                        at1453,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1447)), at1448, "not integer")?;
                refuse(below(x1447, 0), at1448, "below 0")?;
                refuse(above(x1447, 4294967294), at1448, "above 4294967294")?;
            }
            _ => {
                return at1448.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1454, x1455) in v.as_object().into_iter().flatten() {
        let at1456 = &At::Key(at, k1454);
        match k1454.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1455)), at1456, "not integer")?;
                refuse(below(x1455, 1), at1456, "below 1")?;
                refuse(above(x1455, 32), at1456, "above 32")?;
            }
            _ => {
                return at1456.fail("unknown field");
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
    for (k1457, x1458) in v.as_object().into_iter().flatten() {
        let at1459 = &At::Key(at, k1457);
        match k1457.as_str() {
            "tenant_id" => {
                check_tenant_id(x1458, at1459)?;
            }
            "operation_id" => {
                check_operation_id(x1458, at1459)?;
            }
            "source" => {
                check_warm_source(x1458, at1459)?;
            }
            "key" => {
                check_warm_key(x1458, at1459)?;
            }
            _ => {
                return at1459.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1460, x1461) in v.as_object().into_iter().flatten() {
        let at1462 = &At::Key(at, k1460);
        match k1460.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1461, at1462)?;
            }
            _ => {
                return at1462.fail("unknown field");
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
    for (k1463, x1464) in v.as_object().into_iter().flatten() {
        let at1465 = &At::Key(at, k1463);
        match k1463.as_str() {
            "reason" => {
                refuse(!(x1464.is_string()), at1465, "not string")?;
                refuse(
                    !(matches!(
                        x1464.as_str(),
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
                    at1465,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1464.is_string()), at1465, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1464)), at1465, "not integer")?;
            }
            _ => {
                return at1465.fail("unknown field");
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
    for (k1466, x1467) in v.as_object().into_iter().flatten() {
        let at1468 = &At::Key(at, k1466);
        match k1466.as_str() {
            "state" => {
                check_warm_resolution_state(x1467, at1468)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1467, at1468).is_ok())
                    + usize::from(x1467.is_null());
                refuse(
                    matched != 1,
                    at1468,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1467.is_string()), at1468, "not string")?;
            }
            _ => {
                return at1468.fail("unknown field");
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
    for (k1469, x1470) in v.as_object().into_iter().flatten() {
        let at1471 = &At::Key(at, k1469);
        match k1469.as_str() {
            "tenant_id" => {
                check_tenant_id(x1470, at1471)?;
            }
            "source" => {
                check_warm_source(x1470, at1471)?;
            }
            _ => {
                return at1471.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1472, x1473) in v.as_object().into_iter().flatten() {
        let at1474 = &At::Key(at, k1472);
        match k1472.as_str() {
            "kind" => {
                refuse(!(x1473.is_string()), at1474, "not string")?;
                refuse(
                    !(matches!(x1473.as_str(), Some("restore"))),
                    at1474,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1473.is_string()), at1474, "not string")?;
                refuse(chars_below(x1473, 1), at1474, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1473, 256),
                    at1474,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1474.fail("unknown field");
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
    for (k1475, x1476) in v.as_object().into_iter().flatten() {
        let at1477 = &At::Key(at, k1475);
        match k1475.as_str() {
            "tenant_id" => {
                check_tenant_id(x1476, at1477)?;
            }
            "sandbox_ids" => {
                refuse(!(x1476.is_array()), at1477, "not array")?;
                refuse(items_below(x1476, 1), at1477, "fewer than 1 items")?;
                refuse(items_above(x1476, 64), at1477, "more than 64 items")?;
                refuse(!unique(x1476), at1477, "items repeat")?;
                for (i, x1478) in x1476.as_array().into_iter().flatten().enumerate() {
                    let at1479 = &At::Index(at1477, i);
                    check_sandbox_id(x1478, at1479)?;
                }
            }
            _ => {
                return at1477.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1480, x1481) in v.as_object().into_iter().flatten() {
        let at1482 = &At::Key(at, k1480);
        match k1480.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1481, at1482)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1481, at1482)?;
            }
            _ => {
                return at1482.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1483, x1484) in v.as_object().into_iter().flatten() {
        let at1485 = &At::Key(at, k1483);
        match k1483.as_str() {
            "results" => {
                refuse(!(x1484.is_array()), at1485, "not array")?;
                for (i, x1486) in x1484.as_array().into_iter().flatten().enumerate() {
                    let at1487 = &At::Index(at1485, i);
                    check_warm_stock_kill_result(x1486, at1487)?;
                }
            }
            _ => {
                return at1485.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1488, x1489) in v.as_object().into_iter().flatten() {
        let at1490 = &At::Key(at, k1488);
        match k1488.as_str() {
            "sandboxes" => {
                refuse(!(x1489.is_array()), at1490, "not array")?;
                refuse(items_above(x1489, 1024), at1490, "more than 1024 items")?;
                for (i, x1491) in x1489.as_array().into_iter().flatten().enumerate() {
                    let at1492 = &At::Index(at1490, i);
                    check_warm_stock_listed(x1491, at1492)?;
                }
            }
            "truncated" => {
                refuse(!(x1489.is_boolean()), at1490, "not boolean")?;
            }
            _ => {
                return at1490.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1493, x1494) in v.as_object().into_iter().flatten() {
        let at1495 = &At::Key(at, k1493);
        match k1493.as_str() {
            "tenant_id" => {
                check_tenant_id(x1494, at1495)?;
            }
            "key" => {
                check_warm_key(x1494, at1495)?;
            }
            _ => {
                return at1495.fail("unknown field");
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
    for (k1496, x1497) in v.as_object().into_iter().flatten() {
        let at1498 = &At::Key(at, k1496);
        match k1496.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1497, at1498)?;
            }
            "node" => {
                check_node_id(x1497, at1498)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 0), at1498, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1497.is_boolean()), at1498, "not boolean")?;
            }
            _ => {
                return at1498.fail("unknown field");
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
    for (k1499, x1500) in v.as_object().into_iter().flatten() {
        let at1501 = &At::Key(at, k1499);
        match k1499.as_str() {
            "tenant_id" => {
                check_tenant_id(x1500, at1501)?;
            }
            "template" => {
                refuse(!(x1500.is_string()), at1501, "not string")?;
                refuse(chars_below(x1500, 1), at1501, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1500, 256),
                    at1501,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1500, at1501)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1500, at1501).is_ok())
                    + usize::from(x1500.is_null());
                refuse(
                    matched != 1,
                    at1501,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1501.fail("unknown field");
            }
        }
    }
    Ok(())
}

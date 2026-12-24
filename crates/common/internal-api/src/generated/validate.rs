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
        "ArtifactIndexRequest" => check_artifact_index_request,
        "ArtifactKind" => check_artifact_kind,
        "ArtifactManifest" => check_artifact_manifest,
        "ArtifactProgress" => check_artifact_progress,
        "ArtifactProgressState" => check_artifact_progress_state,
        "ArtifactProviderIdentity" => check_artifact_provider_identity,
        "ArtifactPurge" => check_artifact_purge,
        "ArtifactQueryRequest" => check_artifact_query_request,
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
        "ConfirmAnchorCommand" => check_confirm_anchor_command,
        "CoordinatorPlan" => check_coordinator_plan,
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
        "StoreArtifactIndex" => check_store_artifact_index,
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
    "ArtifactIndexRequest",
    "ArtifactKind",
    "ArtifactManifest",
    "ArtifactProgress",
    "ArtifactProgressState",
    "ArtifactProviderIdentity",
    "ArtifactPurge",
    "ArtifactQueryRequest",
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
    "ConfirmAnchorCommand",
    "CoordinatorPlan",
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
    "StoreArtifactIndex",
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
        &["committed", "stale", "pending", "superseded", "deleted"],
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

impl Validated for models::ArtifactIndexRequest {
    const NAME: &'static str = "ArtifactIndexRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_index_request(value, &At::Root)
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

impl Validated for models::ArtifactPurge {
    const NAME: &'static str = "ArtifactPurge";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_purge(value, &At::Root)
    }
}

impl Validated for models::ArtifactQueryRequest {
    const NAME: &'static str = "ArtifactQueryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_query_request(value, &At::Root)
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

impl Validated for models::StoreArtifactIndex {
    const NAME: &'static str = "StoreArtifactIndex";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_artifact_index(value, &At::Root)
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
static RE_4: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$").ok()
});
static RE_5: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").ok());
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
            Some("committed" | "superseded" | "deleted" | "abandoned" | "expired" | "refused")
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
    for (k60, x61) in v.as_object().into_iter().flatten() {
        let at62 = &At::Key(at, k60);
        match k60.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x61, at62)?;
            }
            "operation_id" => {
                let matched =
                    usize::from(check_operation_id(x61, at62).is_ok()) + usize::from(x61.is_null());
                refuse(
                    matched != 1,
                    at62,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenancy" => {
                check_tenancy(x61, at62)?;
            }
            "archive_attempt_id" => {
                check_operation_id(x61, at62)?;
            }
            "commit_not_after" => {
                refuse(!(is_integer(x61)), at62, "not integer")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x61, at62)?;
            }
            "artifact" => {
                check_archive_artifact(x61, at62)?;
            }
            "resume_mode" => {
                check_resume_mode(x61, at62)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x61, at62)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x61)), at62, "not integer")?;
            }
            _ => {
                return at62.fail("unknown field");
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
    for (k63, x64) in v.as_object().into_iter().flatten() {
        let at65 = &At::Key(at, k63);
        match k63.as_str() {
            "operation_id" => {
                check_operation_id(x64, at65)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x64, at65)?;
            }
            "failure" => {
                check_archive_failure(x64, at65)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x64, at65).is_ok())
                    + usize::from(x64.is_null());
                refuse(
                    matched != 1,
                    at65,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x64.is_string()), at65, "not string")?;
                refuse(chars_above(x64, 4096), at65, "longer than 4096 characters")?;
            }
            _ => {
                return at65.fail("unknown field");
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
    for (k66, x67) in v.as_object().into_iter().flatten() {
        let at68 = &At::Key(at, k66);
        match k66.as_str() {
            "state" => {
                refuse(!(x67.is_string()), at68, "not string")?;
                refuse(
                    !(matches!(x67.as_str(), Some("archived"))),
                    at68,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x67, at68)?;
            }
            "tenant_id" => {
                check_tenant_id(x67, at68)?;
            }
            "tenancy" => {
                check_tenancy(x67, at68)?;
            }
            "artifact_id" => {
                check_artifact_id(x67, at68)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x67, at68)?;
            }
            "source" => {
                check_node_instance_key(x67, at68)?;
            }
            "reverted_owner" => {
                let matched = usize::from(check_node_instance_key(x67, at68).is_ok())
                    + usize::from(x67.is_null());
                refuse(
                    matched != 1,
                    at68,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x67, at68)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x67, at68)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x67)), at68, "not integer")?;
            }
            _ => {
                return at68.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archived_anchor_counts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenants"), at, "missing field tenants")?;
    for (k69, x70) in v.as_object().into_iter().flatten() {
        let at71 = &At::Key(at, k69);
        match k69.as_str() {
            "tenants" => {
                refuse(!(x70.is_array()), at71, "not array")?;
                for (i, x72) in x70.as_array().into_iter().flatten().enumerate() {
                    let at73 = &At::Index(at71, i);
                    check_tenant_archived_count(x72, at73)?;
                }
            }
            _ => {
                return at71.fail("unknown field");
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
    for (k74, x75) in v.as_object().into_iter().flatten() {
        let at76 = &At::Key(at, k74);
        match k74.as_str() {
            "kind" => {
                refuse(!(x75.is_string()), at76, "not string")?;
                refuse(
                    !(matches!(x75.as_str(), Some("archived"))),
                    at76,
                    "not a value of the enumeration",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x75, at76)?;
            }
            "tenancy" => {
                check_tenancy(x75, at76)?;
            }
            _ => {
                return at76.fail("unknown field");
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
    for (k77, x78) in v.as_object().into_iter().flatten() {
        let at79 = &At::Key(at, k77);
        match k77.as_str() {
            "name" => {
                refuse(!(x78.is_string()), at79, "not string")?;
                refuse(chars_below(x78, 1), at79, "shorter than 1 characters")?;
                refuse(chars_above(x78, 240), at79, "longer than 240 characters")?;
            }
            "digest" => {
                refuse(!(x78.is_string()), at79, "not string")?;
                refuse(!fits(&RE_1, x78), at79, "does not match ^[0-9a-f]{64}$")?;
            }
            "size" => {
                refuse(!(is_integer(x78)), at79, "not integer")?;
                refuse(below(x78, 0), at79, "below 0")?;
            }
            "media_type" => {
                refuse(!(x78.is_string()), at79, "not string")?;
                refuse(chars_below(x78, 1), at79, "shorter than 1 characters")?;
                refuse(chars_above(x78, 256), at79, "longer than 256 characters")?;
            }
            _ => {
                return at79.fail("unknown field");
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

fn check_artifact_index_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    for (k80, x81) in v.as_object().into_iter().flatten() {
        let at82 = &At::Key(at, k80);
        match k80.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x81, at82)?;
            }
            "object_digests" => {
                refuse(!(x81.is_array()), at82, "not array")?;
                refuse(items_below(x81, 1), at82, "fewer than 1 items")?;
                refuse(items_above(x81, 4096), at82, "more than 4096 items")?;
                refuse(!unique(x81), at82, "items repeat")?;
                for (i, x83) in x81.as_array().into_iter().flatten().enumerate() {
                    let at84 = &At::Index(at82, i);
                    check_origin_object_name(x83, at84)?;
                }
            }
            _ => {
                return at82.fail("unknown field");
            }
        }
    }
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
    for (k85, x86) in v.as_object().into_iter().flatten() {
        let at87 = &At::Key(at, k85);
        match k85.as_str() {
            "version" => {
                refuse(!(is_integer(x86)), at87, "not integer")?;
                refuse(below(x86, 1), at87, "below 1")?;
                refuse(above(x86, 65535), at87, "above 65535")?;
            }
            "artifact_id" => {
                check_artifact_id(x86, at87)?;
            }
            "kind" => {
                check_artifact_kind(x86, at87)?;
            }
            "tenant_id" => {
                check_tenant_id(x86, at87)?;
            }
            "parent" => {
                refuse(
                    !(x86.is_string() || x86.is_null()),
                    at87,
                    "not string or null",
                )?;
                refuse(!fits(&RE_1, x86), at87, "does not match ^[0-9a-f]{64}$")?;
            }
            "blobs" => {
                refuse(!(x86.is_array()), at87, "not array")?;
                refuse(items_below(x86, 1), at87, "fewer than 1 items")?;
                refuse(items_above(x86, 16384), at87, "more than 16384 items")?;
                for (i, x88) in x86.as_array().into_iter().flatten().enumerate() {
                    let at89 = &At::Index(at87, i);
                    check_artifact_blob(x88, at89)?;
                }
            }
            _ => {
                return at87.fail("unknown field");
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
    for (k90, x91) in v.as_object().into_iter().flatten() {
        let at92 = &At::Key(at, k90);
        match k90.as_str() {
            "state" => {
                check_artifact_progress_state(x91, at92)?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x91, at92).is_ok())
                    + usize::from(x91.is_null());
                refuse(
                    matched != 1,
                    at92,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x91) || x91.is_null()),
                    at92,
                    "not integer or null",
                )?;
                refuse(below(x91, 1), at92, "below 1")?;
            }
            "error" => {
                refuse(
                    !(x91.is_string() || x91.is_null()),
                    at92,
                    "not string or null",
                )?;
            }
            _ => {
                return at92.fail("unknown field");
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
    for (k93, x94) in v.as_object().into_iter().flatten() {
        let at95 = &At::Key(at, k93);
        match k93.as_str() {
            "node_instance_key" => {
                refuse(!(x94.is_string()), at95, "not string")?;
                refuse(chars_below(x94, 1), at95, "shorter than 1 characters")?;
                refuse(chars_above(x94, 256), at95, "longer than 256 characters")?;
            }
            "endpoint_id" => {
                refuse(!(x94.is_string()), at95, "not string")?;
                refuse(chars_below(x94, 1), at95, "shorter than 1 characters")?;
                refuse(chars_above(x94, 256), at95, "longer than 256 characters")?;
            }
            _ => {
                return at95.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_purge(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(
        missing(v, "condemnation_id"),
        at,
        "missing field condemnation_id",
    )?;
    refuse(missing(v, "purged"), at, "missing field purged")?;
    for (k96, x97) in v.as_object().into_iter().flatten() {
        let at98 = &At::Key(at, k96);
        match k96.as_str() {
            "origin_id" => {
                check_origin_id(x97, at98)?;
            }
            "condemnation_id" => {
                refuse(!(is_integer(x97)), at98, "not integer")?;
                refuse(below(x97, 1), at98, "below 1")?;
            }
            "purged" => {
                refuse(!(x97.is_boolean()), at98, "not boolean")?;
            }
            _ => {
                return at98.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_query_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k99, x100) in v.as_object().into_iter().flatten() {
        let at101 = &At::Key(at, k99);
        match k99.as_str() {
            "tenant_id" => {
                check_tenant_id(x100, at101)?;
            }
            "kind" => {
                let matched = usize::from(check_artifact_kind(x100, at101).is_ok())
                    + usize::from(x100.is_null());
                refuse(
                    matched != 1,
                    at101,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at101.fail("unknown field");
            }
        }
    }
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
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    for (k102, x103) in v.as_object().into_iter().flatten() {
        let at104 = &At::Key(at, k102);
        match k102.as_str() {
            "operation_id" => {
                check_operation_id(x103, at104)?;
            }
            "manifest" => {
                check_artifact_manifest(x103, at104)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x103, at104)?;
            }
            "durable_locations" => {
                refuse(!(x103.is_array()), at104, "not array")?;
                refuse(items_below(x103, 1), at104, "fewer than 1 items")?;
                refuse(!unique(x103), at104, "items repeat")?;
                for (i, x105) in x103.as_array().into_iter().flatten().enumerate() {
                    let at106 = &At::Index(at104, i);
                    refuse(!(x105.is_string()), at106, "not string")?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x103, at104).is_ok())
                    + usize::from(x103.is_null());
                refuse(
                    matched != 1,
                    at104,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x103, at104).is_ok())
                    + usize::from(x103.is_null());
                refuse(
                    matched != 1,
                    at104,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x103.is_array()), at104, "not array")?;
                refuse(items_above(x103, 4096), at104, "more than 4096 items")?;
                for (i, x107) in x103.as_array().into_iter().flatten().enumerate() {
                    let at108 = &At::Index(at104, i);
                    check_object_copy_ref(x107, at108)?;
                }
            }
            "object_digests" => {
                refuse(!(x103.is_array()), at104, "not array")?;
                refuse(!unique(x103), at104, "items repeat")?;
                for (i, x109) in x103.as_array().into_iter().flatten().enumerate() {
                    let at110 = &At::Index(at104, i);
                    check_origin_object_name(x109, at110)?;
                }
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x103) || x103.is_null()),
                    at104,
                    "not integer or null",
                )?;
                refuse(below(x103, 1), at104, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x103) || x103.is_null()),
                    at104,
                    "not integer or null",
                )?;
                refuse(below(x103, 1), at104, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x103) || x103.is_null()),
                    at104,
                    "not integer or null",
                )?;
                refuse(below(x103, 1), at104, "below 1")?;
            }
            _ => {
                return at104.fail("unknown field");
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
    for (k111, x112) in v.as_object().into_iter().flatten() {
        let at113 = &At::Key(at, k111);
        match k111.as_str() {
            "operation_id" => {
                check_operation_id(x112, at113)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x112.is_string()), at113, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x112.is_string()), at113, "not string")?;
                refuse(chars_below(x112, 1), at113, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x112, at113)?;
            }
            "agent_wire" => {
                check_agent_wire(x112, at113)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x112, at113).is_ok())
                    + usize::from(x112.is_null());
                refuse(
                    matched != 1,
                    at113,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x112, at113)?;
            }
            "origin" => {
                check_node_instance_key(x112, at113)?;
            }
            _ => {
                return at113.fail("unknown field");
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
    for (k114, x115) in v.as_object().into_iter().flatten() {
        let at116 = &At::Key(at, k114);
        match k114.as_str() {
            "artifact_id" => {
                check_artifact_id(x115, at116)?;
            }
            "tenant_id" => {
                check_tenant_id(x115, at116)?;
            }
            "created_by" => {
                refuse(!(x115.is_string()), at116, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x115, at116)?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x115, at116).is_ok())
                    + usize::from(x115.is_null());
                refuse(
                    matched != 1,
                    at116,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "operation_id" => {
                check_operation_id(x115, at116)?;
            }
            "toolkit" => {
                check_toolkit_stage(x115, at116)?;
            }
            _ => {
                return at116.fail("unknown field");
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
    for (k117, x118) in v.as_object().into_iter().flatten() {
        let at119 = &At::Key(at, k117);
        match k117.as_str() {
            "kind" => {
                check_authorized_artifact_kind(x118, at119)?;
            }
            "sealed" => {
                let matched = usize::from(check_sealed_artifact_descriptor(x118, at119).is_ok())
                    + usize::from(x118.is_null());
                refuse(
                    matched != 1,
                    at119,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "committed" => {
                let matched = usize::from(check_committed_artifact_descriptor(x118, at119).is_ok())
                    + usize::from(x118.is_null());
                refuse(
                    matched != 1,
                    at119,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                let matched = usize::from(check_ready_artifact_descriptor(x118, at119).is_ok())
                    + usize::from(x118.is_null());
                refuse(
                    matched != 1,
                    at119,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "held" => {
                check_held_artifact_descriptor(x118, at119)?;
            }
            _ => {
                return at119.fail("unknown field");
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
    for (k120, x121) in v.as_object().into_iter().flatten() {
        let at122 = &At::Key(at, k120);
        match k120.as_str() {
            "kind" => {
                refuse(!(x121.is_string()), at122, "not string")?;
                refuse(
                    !(matches!(x121.as_str(), Some("boot"))),
                    at122,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x121.is_string()), at122, "not string")?;
                refuse(chars_below(x121, 1), at122, "shorter than 1 characters")?;
                refuse(chars_above(x121, 256), at122, "longer than 256 characters")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x121)), at122, "not integer")?;
                refuse(below(x121, 1), at122, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x121)), at122, "not integer")?;
                refuse(below(x121, 1), at122, "below 1")?;
            }
            "vcpus_resize" => {
                check_vcpus_resize(x121, at122)?;
            }
            "mem_resize" => {
                check_mem_resize(x121, at122)?;
            }
            _ => {
                return at122.fail("unknown field");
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
    for (k123, x124) in v.as_object().into_iter().flatten() {
        let at125 = &At::Key(at, k123);
        match k123.as_str() {
            "artifact_id" => {
                check_artifact_id(x124, at125)?;
            }
            "kind" => {
                check_artifact_kind(x124, at125)?;
            }
            "tenant_id" => {
                check_tenant_id(x124, at125)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x124.is_string()), at125, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x124.is_string()), at125, "not string")?;
                refuse(chars_below(x124, 1), at125, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x124, at125)?;
            }
            "agent_wire" => {
                check_agent_wire(x124, at125)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x124, at125).is_ok())
                    + usize::from(x124.is_null());
                refuse(
                    matched != 1,
                    at125,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x124, at125)?;
            }
            "origin" => {
                check_node_instance_key(x124, at125)?;
            }
            _ => {
                return at125.fail("unknown field");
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
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    refuse(missing(v, "doomed"), at, "missing field doomed")?;
    refuse(missing(v, "acknowledged"), at, "missing field acknowledged")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "decided_at"), at, "missing field decided_at")?;
    refuse(missing(v, "purged_at"), at, "missing field purged_at")?;
    for (k126, x127) in v.as_object().into_iter().flatten() {
        let at128 = &At::Key(at, k126);
        match k126.as_str() {
            "origin_id" => {
                check_origin_id(x127, at128)?;
            }
            "condemnation_id" => {
                refuse(!(is_integer(x127)), at128, "not integer")?;
                refuse(below(x127, 1), at128, "below 1")?;
            }
            "fence" => {
                refuse(!(is_integer(x127)), at128, "not integer")?;
                refuse(below(x127, 1), at128, "below 1")?;
            }
            "holder" => {
                refuse(!(x127.is_string()), at128, "not string")?;
            }
            "mode" => {
                check_condemnation_mode(x127, at128)?;
            }
            "state" => {
                check_condemnation_state(x127, at128)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x127)), at128, "not integer")?;
            }
            "candidates" => {
                refuse(!(x127.is_array()), at128, "not array")?;
                refuse(!unique(x127), at128, "items repeat")?;
                for (i, x129) in x127.as_array().into_iter().flatten().enumerate() {
                    let at130 = &At::Index(at128, i);
                    check_origin_object_key(x129, at130)?;
                }
            }
            "doomed" => {
                refuse(!(x127.is_array()), at128, "not array")?;
                refuse(!unique(x127), at128, "items repeat")?;
                for (i, x131) in x127.as_array().into_iter().flatten().enumerate() {
                    let at132 = &At::Index(at128, i);
                    check_origin_object_key(x131, at132)?;
                }
            }
            "acknowledged" => {
                refuse(!(x127.is_array()), at128, "not array")?;
                for (i, x133) in x127.as_array().into_iter().flatten().enumerate() {
                    let at134 = &At::Index(at128, i);
                    check_node_instance_key(x133, at134)?;
                }
            }
            "artifacts" => {
                refuse(!(x127.is_array()), at128, "not array")?;
                refuse(!unique(x127), at128, "items repeat")?;
                for (i, x135) in x127.as_array().into_iter().flatten().enumerate() {
                    let at136 = &At::Index(at128, i);
                    check_artifact_id(x135, at136)?;
                }
            }
            "deleted" => {
                refuse(!(x127.is_boolean()), at128, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x127)), at128, "not integer")?;
            }
            "decided_at" => {
                refuse(
                    !(is_integer(x127) || x127.is_null()),
                    at128,
                    "not integer or null",
                )?;
            }
            "purged_at" => {
                refuse(
                    !(is_integer(x127) || x127.is_null()),
                    at128,
                    "not integer or null",
                )?;
            }
            _ => {
                return at128.fail("unknown field");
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
    for (k137, x138) in v.as_object().into_iter().flatten() {
        let at139 = &At::Key(at, k137);
        match k137.as_str() {
            "holder" => {
                refuse(!(x138.is_string()), at139, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x138)), at139, "not integer")?;
                refuse(below(x138, 1), at139, "below 1")?;
            }
            "acknowledged" => {
                refuse(!(x138.is_array()), at139, "not array")?;
                for (i, x140) in x138.as_array().into_iter().flatten().enumerate() {
                    let at141 = &At::Index(at139, i);
                    check_node_instance_key(x140, at141)?;
                }
            }
            "claimed" => {
                refuse(!(x138.is_array()), at139, "not array")?;
                refuse(!unique(x138), at139, "items repeat")?;
                for (i, x142) in x138.as_array().into_iter().flatten().enumerate() {
                    let at143 = &At::Index(at139, i);
                    check_origin_object_key(x142, at143)?;
                }
            }
            _ => {
                return at139.fail("unknown field");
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
    for (k144, x145) in v.as_object().into_iter().flatten() {
        let at146 = &At::Key(at, k144);
        match k144.as_str() {
            "condemnations" => {
                refuse(!(x145.is_array()), at146, "not array")?;
                for (i, x147) in x145.as_array().into_iter().flatten().enumerate() {
                    let at148 = &At::Index(at146, i);
                    check_condemnation(x147, at148)?;
                }
            }
            _ => {
                return at146.fail("unknown field");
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
    for (k149, x150) in v.as_object().into_iter().flatten() {
        let at151 = &At::Key(at, k149);
        match k149.as_str() {
            "holder" => {
                refuse(!(x150.is_string()), at151, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x150)), at151, "not integer")?;
                refuse(below(x150, 1), at151, "below 1")?;
            }
            "deleted" => {
                refuse(!(x150.is_boolean()), at151, "not boolean")?;
            }
            _ => {
                return at151.fail("unknown field");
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
    refuse(
        missing(v, "deleted_before"),
        at,
        "missing field deleted_before",
    )?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k152, x153) in v.as_object().into_iter().flatten() {
        let at154 = &At::Key(at, k152);
        match k152.as_str() {
            "holder" => {
                refuse(!(x153.is_string()), at154, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
                refuse(below(x153, 1), at154, "below 1")?;
            }
            "mode" => {
                check_condemnation_mode(x153, at154)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
            }
            "deleted_before" => {
                refuse(!(is_integer(x153)), at154, "not integer")?;
            }
            "candidates" => {
                refuse(!(x153.is_array()), at154, "not array")?;
                refuse(items_above(x153, 50000), at154, "more than 50000 items")?;
                refuse(!unique(x153), at154, "items repeat")?;
                for (i, x155) in x153.as_array().into_iter().flatten().enumerate() {
                    let at156 = &At::Index(at154, i);
                    check_origin_object_key(x155, at156)?;
                }
            }
            _ => {
                return at154.fail("unknown field");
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

fn check_confirm_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k157, x158) in v.as_object().into_iter().flatten() {
        let at159 = &At::Key(at, k157);
        match k157.as_str() {
            "command" => {
                refuse(!(x158.is_string()), at159, "not string")?;
                refuse(
                    !(matches!(x158.as_str(), Some("confirm"))),
                    at159,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x158, at159)?;
            }
            "tenancy" => {
                check_tenancy(x158, at159)?;
            }
            "operation_id" => {
                check_operation_id(x158, at159)?;
            }
            _ => {
                return at159.fail("unknown field");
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
    for (k160, x161) in v.as_object().into_iter().flatten() {
        let at162 = &At::Key(at, k160);
        match k160.as_str() {
            "source_node" => {
                let matched = usize::from(check_node_instance_key(x161, at162).is_ok())
                    + usize::from(x161.is_null());
                refuse(
                    matched != 1,
                    at162,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node" => {
                let matched = usize::from(check_node_instance_key(x161, at162).is_ok())
                    + usize::from(x161.is_null());
                refuse(
                    matched != 1,
                    at162,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_request" => {
                let matched = usize::from(check_node_fork_source_request(x161, at162).is_ok())
                    + usize::from(x161.is_null());
                refuse(
                    matched != 1,
                    at162,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "accepted_at" => {
                refuse(!(is_integer(x161)), at162, "not integer")?;
                refuse(below(x161, 0), at162, "below 0")?;
            }
            "fork_network_authority" => {
                check_node_network_authority(x161, at162)?;
            }
            "template_prepare_request" => {
                check_node_template_prepare_request(x161, at162)?;
            }
            "template_publish" => {
                check_template_publish_plan(x161, at162)?;
            }
            "migration_on_timeout" => {
                check_handoff_on_timeout(x161, at162)?;
            }
            "toolkit_build" => {
                check_toolkit_build_plan(x161, at162)?;
            }
            _ => {
                return at162.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_endpoint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "endpoint"), at, "missing field endpoint")?;
    refuse(missing(v, "protocol"), at, "missing field protocol")?;
    for (k163, x164) in v.as_object().into_iter().flatten() {
        let at165 = &At::Key(at, k163);
        match k163.as_str() {
            "mode" => {
                refuse(!(x164.is_string()), at165, "not string")?;
                refuse(
                    !(matches!(x164.as_str(), Some("redirect" | "proxy"))),
                    at165,
                    "not a value of the enumeration",
                )?;
            }
            "endpoint" => {
                refuse(!(x164.is_string()), at165, "not string")?;
            }
            "protocol" => {
                refuse(!(x164.is_string()), at165, "not string")?;
                refuse(
                    !(matches!(x164.as_str(), Some("sandbox-vsock-http-upgrade-v1"))),
                    at165,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at165.fail("unknown field");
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
    for (k166, x167) in v.as_object().into_iter().flatten() {
        let at168 = &At::Key(at, k166);
        match k166.as_str() {
            "node_tag" => {
                check_node_tag(x167, at168)?;
            }
            "data_plane_address" => {
                refuse(!(x167.is_string()), at168, "not string")?;
            }
            _ => {
                return at168.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_node_table(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k169, x170) in v.as_object().into_iter().flatten() {
        let at171 = &At::Key(at, k169);
        match k169.as_str() {
            "nodes" => {
                refuse(!(x170.is_array()), at171, "not array")?;
                for (i, x172) in x170.as_array().into_iter().flatten().enumerate() {
                    let at173 = &At::Index(at171, i);
                    check_data_plane_node(x172, at173)?;
                }
            }
            _ => {
                return at171.fail("unknown field");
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
    for (k174, x175) in v.as_object().into_iter().flatten() {
        let at176 = &At::Key(at, k174);
        match k174.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x175, at176)?;
            }
            "data_plane_address" => {
                refuse(!(x175.is_string()), at176, "not string")?;
            }
            _ => {
                return at176.fail("unknown field");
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
    for (k177, x178) in v.as_object().into_iter().flatten() {
        let at179 = &At::Key(at, k177);
        match k177.as_str() {
            "command" => {
                refuse(!(x178.is_string()), at179, "not string")?;
                refuse(
                    !(matches!(x178.as_str(), Some("delete"))),
                    at179,
                    "not a value of the enumeration",
                )?;
            }
            "expect" => {
                check_anchor_expectation(x178, at179)?;
            }
            "reason" => {
                check_deleted_reason(x178, at179)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x178, at179).is_ok())
                    + usize::from(x178.is_null());
                refuse(
                    matched != 1,
                    at179,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x178, at179).is_ok())
                    + usize::from(x178.is_null());
                refuse(
                    matched != 1,
                    at179,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x178, at179).is_ok())
                    + usize::from(x178.is_null());
                refuse(
                    matched != 1,
                    at179,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x178)), at179, "not integer")?;
            }
            "node_fence" => {
                check_node_anchor_fence(x178, at179)?;
            }
            _ => {
                return at179.fail("unknown field");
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
    for (k180, x181) in v.as_object().into_iter().flatten() {
        let at182 = &At::Key(at, k180);
        match k180.as_str() {
            "state" => {
                refuse(!(x181.is_string()), at182, "not string")?;
                refuse(
                    !(matches!(x181.as_str(), Some("deleted"))),
                    at182,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x181, at182)?;
            }
            "tenant_id" => {
                check_tenant_id(x181, at182)?;
            }
            "tenancy" => {
                check_tenancy(x181, at182)?;
            }
            "reason" => {
                check_deleted_reason(x181, at182)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x181, at182).is_ok())
                    + usize::from(x181.is_null());
                refuse(
                    matched != 1,
                    at182,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x181, at182).is_ok())
                    + usize::from(x181.is_null());
                refuse(
                    matched != 1,
                    at182,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x181, at182).is_ok())
                    + usize::from(x181.is_null());
                refuse(
                    matched != 1,
                    at182,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x181)), at182, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x181)), at182, "not integer")?;
            }
            _ => {
                return at182.fail("unknown field");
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
        !fits(&RE_4, v),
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
    for (k183, x184) in v.as_object().into_iter().flatten() {
        let at185 = &At::Key(at, k183);
        match k183.as_str() {
            "epoch" => {
                refuse(!(x184.is_string()), at185, "not string")?;
                refuse(!fits(&RE_5, x184), at185, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x184)), at185, "not integer")?;
                refuse(below(x184, 0), at185, "below 0")?;
            }
            "names" => {
                refuse(!(x184.is_array()), at185, "not array")?;
                refuse(items_above(x184, 128), at185, "more than 128 items")?;
                for (i, x186) in x184.as_array().into_iter().flatten().enumerate() {
                    let at187 = &At::Index(at185, i);
                    refuse(!(x186.is_string()), at187, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x184.is_boolean()), at185, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x184.is_boolean()), at185, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x184.is_boolean()), at185, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x184.is_string()), at185, "not string")?;
                refuse(!fits(&RE_5, x184), at185, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x184.is_string()), at185, "not string")?;
                refuse(
                    chars_above(x184, 4096),
                    at185,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x184)), at185, "not integer")?;
                refuse(below(x184, 0), at185, "below 0")?;
                refuse(above(x184, 4294967294), at185, "above 4294967294")?;
            }
            _ => {
                return at185.fail("unknown field");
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
    for (k188, x189) in v.as_object().into_iter().flatten() {
        let at190 = &At::Key(at, k188);
        match k188.as_str() {
            "node_id" => {
                check_node_id(x189, at190)?;
            }
            "instance_uid" => {
                check_instance_uid(x189, at190)?;
            }
            "state" => {
                check_evacuation_state(x189, at190)?;
            }
            "started_at" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
                refuse(below(x189, 0), at190, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x189, at190).is_ok())
                    + usize::from(x189.is_null());
                refuse(
                    matched != 1,
                    at190,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x189, at190).is_ok())
                    + usize::from(x189.is_null());
                refuse(
                    matched != 1,
                    at190,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x189.is_array()), at190, "not array")?;
                refuse(items_above(x189, 1024), at190, "more than 1024 items")?;
                for (i, x191) in x189.as_array().into_iter().flatten().enumerate() {
                    let at192 = &At::Index(at190, i);
                    check_evacuation_failure(x191, at192)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x189)), at190, "not integer")?;
                refuse(below(x189, 0), at190, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x189, at190).is_ok())
                    + usize::from(x189.is_null());
                refuse(
                    matched != 1,
                    at190,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at190.fail("unknown field");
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
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x194, at195)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x194, at195)?;
            }
            "reason" => {
                check_migration_reason(x194, at195)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x194, at195).is_ok())
                    + usize::from(x194.is_null());
                refuse(
                    matched != 1,
                    at195,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x194, at195).is_ok())
                    + usize::from(x194.is_null());
                refuse(
                    matched != 1,
                    at195,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x194)), at195, "not integer")?;
            }
            _ => {
                return at195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k196, x197) in v.as_object().into_iter().flatten() {
        let at198 = &At::Key(at, k196);
        match k196.as_str() {
            "evacuations" => {
                refuse(!(x197.is_array()), at198, "not array")?;
                for (i, x199) in x197.as_array().into_iter().flatten().enumerate() {
                    let at200 = &At::Index(at198, i);
                    check_evacuation(x199, at200)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x197, at198).is_ok()) + usize::from(x197.is_null());
                refuse(
                    matched != 1,
                    at198,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at198.fail("unknown field");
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
    for (k201, x202) in v.as_object().into_iter().flatten() {
        let at203 = &At::Key(at, k201);
        match k201.as_str() {
            "instance_uid" => {
                check_instance_uid(x202, at203)?;
            }
            "state" => {
                check_evacuation_state(x202, at203)?;
            }
            "started" => {
                refuse(!(is_integer(x202)), at203, "not integer")?;
                refuse(below(x202, 0), at203, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x202, at203).is_ok())
                    + usize::from(x202.is_null());
                refuse(
                    matched != 1,
                    at203,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x202, at203).is_ok())
                    + usize::from(x202.is_null());
                refuse(
                    matched != 1,
                    at203,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x202.is_array()), at203, "not array")?;
                refuse(items_above(x202, 1024), at203, "more than 1024 items")?;
                for (i, x204) in x202.as_array().into_iter().flatten().enumerate() {
                    let at205 = &At::Index(at203, i);
                    check_evacuation_failure(x204, at205)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x202)), at203, "not integer")?;
                refuse(below(x202, 0), at203, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x202, at203).is_ok())
                    + usize::from(x202.is_null());
                refuse(
                    matched != 1,
                    at203,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at203.fail("unknown field");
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
    for (k206, x207) in v.as_object().into_iter().flatten() {
        let at208 = &At::Key(at, k206);
        match k206.as_str() {
            "node_id" => {
                check_node_id(x207, at208)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x207)), at208, "not integer")?;
                refuse(below(x207, 1), at208, "below 1")?;
                refuse(above(x207, 604800), at208, "above 604800")?;
            }
            _ => {
                return at208.fail("unknown field");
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
    for (k209, x210) in v.as_object().into_iter().flatten() {
        let at211 = &At::Key(at, k209);
        match k209.as_str() {
            "node_id" => {
                check_node_id(x210, at211)?;
            }
            "instance_uid" => {
                check_instance_uid(x210, at211)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x210)), at211, "not integer")?;
            }
            _ => {
                return at211.fail("unknown field");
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
    for (k212, x213) in v.as_object().into_iter().flatten() {
        let at214 = &At::Key(at, k212);
        match k212.as_str() {
            "kind" => {
                refuse(!(x213.is_string()), at214, "not string")?;
                refuse(
                    !(matches!(x213.as_str(), Some("exec"))),
                    at214,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x213.is_array()), at214, "not array")?;
                refuse(items_below(x213, 1), at214, "fewer than 1 items")?;
                refuse(items_above(x213, 256), at214, "more than 256 items")?;
                for (i, x215) in x213.as_array().into_iter().flatten().enumerate() {
                    let at216 = &At::Index(at214, i);
                    refuse(!(x215.is_string()), at216, "not string")?;
                    refuse(chars_below(x215, 1), at216, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x215, 4096),
                        at216,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at214.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_execution_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_5, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_expired_operation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "operations" => {
                refuse(!(x218.is_array()), at219, "not array")?;
                for (i, x220) in x218.as_array().into_iter().flatten().enumerate() {
                    let at221 = &At::Index(at219, i);
                    check_internal_operation_view(x220, at221)?;
                }
            }
            "next" => {
                refuse(
                    !(x218.is_string() || x218.is_null()),
                    at219,
                    "not string or null",
                )?;
            }
            _ => {
                return at219.fail("unknown field");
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
    for (k222, x223) in v.as_object().into_iter().flatten() {
        let at224 = &At::Key(at, k222);
        match k222.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 0), at224, "below 0")?;
                refuse(above(x223, 1000), at224, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 0), at224, "below 0")?;
                refuse(above(x223, 1000), at224, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 0), at224, "below 0")?;
                refuse(above(x223, 1000), at224, "above 1000")?;
            }
            _ => {
                return at224.fail("unknown field");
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
    for (k225, x226) in v.as_object().into_iter().flatten() {
        let at227 = &At::Key(at, k225);
        match k225.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "rescued" => {
                refuse(!(x226.is_boolean()), at227, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x226.is_boolean()), at227, "not boolean")?;
            }
            _ => {
                return at227.fail("unknown field");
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
    for (k228, x229) in v.as_object().into_iter().flatten() {
        let at230 = &At::Key(at, k228);
        match k228.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
            }
            _ => {
                return at230.fail("unknown field");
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
    for (k231, x232) in v.as_object().into_iter().flatten() {
        let at233 = &At::Key(at, k231);
        match k231.as_str() {
            "pid" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, 1), at233, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, 0), at233, "below 0")?;
            }
            "state" => {
                refuse(!(x232.is_string()), at233, "not string")?;
                refuse(chars_above(x232, 1), at233, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x232.is_string()), at233, "not string")?;
                refuse(chars_above(x232, 64), at233, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, 0), at233, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, 0), at233, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, 0), at233, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, -1000), at233, "below -1000")?;
                refuse(above(x232, 1000), at233, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x232.is_string()), at233, "not string")?;
                refuse(chars_above(x232, 256), at233, "longer than 256 characters")?;
            }
            _ => {
                return at233.fail("unknown field");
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
    for (k234, x235) in v.as_object().into_iter().flatten() {
        let at236 = &At::Key(at, k234);
        match k234.as_str() {
            "seq" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "trigger" => {
                refuse(!(x235.is_string()), at236, "not string")?;
                refuse(
                    !(matches!(x235.as_str(), Some("timer" | "event"))),
                    at236,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "truncated" => {
                refuse(!(x235.is_boolean()), at236, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x235, at236)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x235, at236)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x235, at236)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x235, at236)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "top" => {
                refuse(!(x235.is_array()), at236, "not array")?;
                refuse(items_above(x235, 64), at236, "more than 64 items")?;
                for (i, x237) in x235.as_array().into_iter().flatten().enumerate() {
                    let at238 = &At::Index(at236, i);
                    check_guest_diagnostic_process(x237, at238)?;
                }
            }
            "kills" => {
                refuse(!(x235.is_array()), at236, "not array")?;
                refuse(items_above(x235, 32), at236, "more than 32 items")?;
                for (i, x239) in x235.as_array().into_iter().flatten().enumerate() {
                    let at240 = &At::Index(at236, i);
                    check_guest_oom_kill(x239, at240)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x235.is_array()), at236, "not array")?;
                refuse(items_above(x235, 32), at236, "more than 32 items")?;
                for (i, x241) in x235.as_array().into_iter().flatten().enumerate() {
                    let at242 = &At::Index(at236, i);
                    refuse(!(x241.is_string()), at242, "not string")?;
                    refuse(chars_above(x241, 256), at242, "longer than 256 characters")?;
                }
            }
            _ => {
                return at236.fail("unknown field");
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
    for (k243, x244) in v.as_object().into_iter().flatten() {
        let at245 = &At::Key(at, k243);
        match k243.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            _ => {
                return at245.fail("unknown field");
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
    for (k246, x247) in v.as_object().into_iter().flatten() {
        let at248 = &At::Key(at, k246);
        match k246.as_str() {
            "point" => {
                refuse(!(x247.is_string()), at248, "not string")?;
                refuse(
                    !(matches!(x247.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at248,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x247.is_string()), at248, "not string")?;
                refuse(
                    !(matches!(
                        x247.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at248,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x247.is_string()), at248, "not string")?;
                refuse(
                    !(matches!(
                        x247.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at248,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x247)), at248, "not integer")?;
                refuse(below(x247, 0), at248, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x247)), at248, "not integer")?;
                refuse(below(x247, 0), at248, "below 0")?;
            }
            _ => {
                return at248.fail("unknown field");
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
    for (k249, x250) in v.as_object().into_iter().flatten() {
        let at251 = &At::Key(at, k249);
        match k249.as_str() {
            "egress_mode" => {
                check_egress_mode(x250, at251)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x250)), at251, "not integer")?;
                refuse(below(x250, 1), at251, "below 1")?;
            }
            _ => {
                return at251.fail("unknown field");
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
    for (k252, x253) in v.as_object().into_iter().flatten() {
        let at254 = &At::Key(at, k252);
        match k252.as_str() {
            "pid" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
                refuse(below(x253, 1), at254, "below 1")?;
            }
            "process" => {
                refuse(!(x253.is_string()), at254, "not string")?;
                refuse(chars_above(x253, 64), at254, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
                refuse(below(x253, 0), at254, "below 0")?;
            }
            "scope" => {
                refuse(!(x253.is_string()), at254, "not string")?;
                refuse(
                    !(matches!(x253.as_str(), Some("cgroup" | "guest" | "early"))),
                    at254,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
                refuse(below(x253, 0), at254, "below 0")?;
            }
            _ => {
                return at254.fail("unknown field");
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
    for (k255, x256) in v.as_object().into_iter().flatten() {
        let at257 = &At::Key(at, k255);
        match k255.as_str() {
            "name" => {
                refuse(!(x256.is_string()), at257, "not string")?;
                refuse(chars_below(x256, 1), at257, "shorter than 1 characters")?;
                refuse(chars_above(x256, 128), at257, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x256.is_boolean()), at257, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x256)), at257, "not integer")?;
                refuse(below(x256, 0), at257, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x256)), at257, "not integer")?;
                refuse(below(x256, 0), at257, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x256, at257)?;
            }
            _ => {
                return at257.fail("unknown field");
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
    for (k258, x259) in v.as_object().into_iter().flatten() {
        let at260 = &At::Key(at, k258);
        match k258.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x259)), at260, "not integer")?;
                refuse(below(x259, -1), at260, "below -1")?;
                refuse(above(x259, 255), at260, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x259.is_boolean()), at260, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x259.is_boolean()), at260, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x259)), at260, "not integer")?;
                refuse(below(x259, 0), at260, "below 0")?;
            }
            _ => {
                return at260.fail("unknown field");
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
    for (k261, x262) in v.as_object().into_iter().flatten() {
        let at263 = &At::Key(at, k261);
        match k261.as_str() {
            "expect_tenancy" => {
                check_tenancy(x262, at263)?;
            }
            "target" => {
                check_node_instance_key(x262, at263)?;
            }
            "operation_id" => {
                check_operation_id(x262, at263)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
            }
            _ => {
                return at263.fail("unknown field");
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
    for (k264, x265) in v.as_object().into_iter().flatten() {
        let at266 = &At::Key(at, k264);
        match k264.as_str() {
            "owner" => {
                check_node_instance_key(x265, at266)?;
            }
            "tenancy" => {
                check_tenancy(x265, at266)?;
            }
            "operation_id" => {
                check_operation_id(x265, at266)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x265)), at266, "not integer")?;
            }
            _ => {
                return at266.fail("unknown field");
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
    for (k267, x268) in v.as_object().into_iter().flatten() {
        let at269 = &At::Key(at, k267);
        match k267.as_str() {
            "commit" => {
                check_archive_commit_request(x268, at269)?;
            }
            "handoff" => {
                check_handoff_plan(x268, at269)?;
            }
            "peers" => {
                check_peer_held(x268, at269)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            _ => {
                return at269.fail("unknown field");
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
    for (k270, x271) in v.as_object().into_iter().flatten() {
        let at272 = &At::Key(at, k270);
        match k270.as_str() {
            "owner" => {
                check_node_instance_key(x271, at272)?;
            }
            "tenancy" => {
                check_tenancy(x271, at272)?;
            }
            "operation_id" => {
                check_operation_id(x271, at272)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x271, at272)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at272.fail("unknown field");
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
    for (k273, x274) in v.as_object().into_iter().flatten() {
        let at275 = &At::Key(at, k273);
        match k273.as_str() {
            "kind" => {
                refuse(!(x274.is_string()), at275, "not string")?;
                refuse(
                    !(matches!(x274.as_str(), Some("paused"))),
                    at275,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at275.fail("unknown field");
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
    for (k276, x277) in v.as_object().into_iter().flatten() {
        let at278 = &At::Key(at, k276);
        match k276.as_str() {
            "migration_id" => {
                check_operation_id(x277, at278)?;
            }
            "target" => {
                check_node_instance_key(x277, at278)?;
            }
            "restore_operation_id" => {
                check_operation_id(x277, at278)?;
            }
            "mode" => {
                check_handoff_mode(x277, at278)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 60), at278, "below 60")?;
                refuse(above(x277, 3600), at278, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 2), at278, "below 2")?;
                refuse(above(x277, 16), at278, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 1), at278, "below 1")?;
                refuse(above(x277, 86400), at278, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x277, at278)?;
            }
            _ => {
                return at278.fail("unknown field");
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
    for (k279, x280) in v.as_object().into_iter().flatten() {
        let at281 = &At::Key(at, k279);
        match k279.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x280, at281)?;
            }
            "migration_id" => {
                check_operation_id(x280, at281)?;
            }
            "source" => {
                check_node_instance_key(x280, at281)?;
            }
            "artifact_id" => {
                check_artifact_id(x280, at281)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x280, at281)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x280, at281)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x280) || x280.is_null()),
                    at281,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x280, at281).is_ok())
                    + usize::from(x280.is_null());
                refuse(
                    matched != 1,
                    at281,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x280)), at281, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x280)), at281, "not integer")?;
            }
            "attempts" => {
                refuse(!(x280.is_array()), at281, "not array")?;
                for (i, x282) in x280.as_array().into_iter().flatten().enumerate() {
                    let at283 = &At::Index(at281, i);
                    check_handoff_attempt(x282, at283)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x280, at281)?;
            }
            "anchor" => {
                check_sandbox_anchor(x280, at281)?;
            }
            "peers" => {
                check_peer_held(x280, at281)?;
            }
            _ => {
                return at281.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k284, x285) in v.as_object().into_iter().flatten() {
        let at286 = &At::Key(at, k284);
        match k284.as_str() {
            "recoveries" => {
                refuse(!(x285.is_array()), at286, "not array")?;
                for (i, x287) in x285.as_array().into_iter().flatten().enumerate() {
                    let at288 = &At::Index(at286, i);
                    check_handoff_recovery(x287, at288)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x285, at286).is_ok())
                    + usize::from(x285.is_null());
                refuse(
                    matched != 1,
                    at286,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at286.fail("unknown field");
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
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "operation_digest" => {
                check_manifest_digest(x290, at291)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x290, at291)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x290, at291)?;
            }
            "network_authority" => {
                check_node_network_authority(x290, at291)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 1), at291, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x290, at291)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x290, at291)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x290, at291)?;
            }
            _ => {
                return at291.fail("unknown field");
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
    for (k292, x293) in v.as_object().into_iter().flatten() {
        let at294 = &At::Key(at, k292);
        match k292.as_str() {
            "migration_id" => {
                check_operation_id(x293, at294)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x293, at294)?;
            }
            "artifact_id" => {
                check_artifact_id(x293, at294)?;
            }
            "round" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 1), at294, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x293, at294)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 0), at294, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x293, at294)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x293, at294)?;
            }
            _ => {
                return at294.fail("unknown field");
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
    for (k295, x296) in v.as_object().into_iter().flatten() {
        let at297 = &At::Key(at, k295);
        match k295.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 1), at297, "below 1")?;
                refuse(above(x296, 32), at297, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 1), at297, "below 1")?;
                refuse(above(x296, 65536), at297, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 1), at297, "below 1")?;
                refuse(above(x296, 60000), at297, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 1), at297, "below 1")?;
                refuse(above(x296, 600), at297, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x296, at297)?;
            }
            _ => {
                return at297.fail("unknown field");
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
    for (k298, x299) in v.as_object().into_iter().flatten() {
        let at300 = &At::Key(at, k298);
        match k298.as_str() {
            "kind" => {
                refuse(!(x299.is_string()), at300, "not string")?;
                refuse(
                    !(matches!(x299.as_str(), Some("running"))),
                    at300,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x299)), at300, "not integer")?;
                refuse(below(x299, 1), at300, "below 1")?;
                refuse(above(x299, 3600), at300, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x299, at300)?;
            }
            _ => {
                return at300.fail("unknown field");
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
    for (k301, x302) in v.as_object().into_iter().flatten() {
        let at303 = &At::Key(at, k301);
        match k301.as_str() {
            "artifact_id" => {
                check_artifact_id(x302, at303)?;
            }
            "kind" => {
                check_artifact_kind(x302, at303)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x302, at303)?;
            }
            "tenant_id" => {
                check_tenant_id(x302, at303)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x302.is_string()), at303, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x302.is_string()), at303, "not string")?;
                refuse(chars_below(x302, 1), at303, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x302, at303)?;
            }
            "agent_wire" => {
                check_agent_wire(x302, at303)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x302, at303).is_ok())
                    + usize::from(x302.is_null());
                refuse(
                    matched != 1,
                    at303,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x302, at303)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x302)), at303, "not integer")?;
                refuse(below(x302, 1), at303, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x302)), at303, "not integer")?;
                refuse(below(x302, 1), at303, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x302)), at303, "not integer")?;
                refuse(below(x302, 1), at303, "below 1")?;
            }
            "root" => {
                check_blob_digest(x302, at303)?;
            }
            "holders" => {
                refuse(!(x302.is_array()), at303, "not array")?;
                refuse(items_below(x302, 1), at303, "fewer than 1 items")?;
                refuse(items_above(x302, 16), at303, "more than 16 items")?;
                for (i, x304) in x302.as_array().into_iter().flatten().enumerate() {
                    let at305 = &At::Index(at303, i);
                    check_peer_holder(x304, at305)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x302, at303).is_ok())
                    + usize::from(x302.is_null());
                refuse(
                    matched != 1,
                    at303,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x302, at303).is_ok())
                    + usize::from(x302.is_null());
                refuse(
                    matched != 1,
                    at303,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at303.fail("unknown field");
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
    for (k306, x307) in v.as_object().into_iter().flatten() {
        let at308 = &At::Key(at, k306);
        match k306.as_str() {
            "kind" => {
                refuse(!(x307.is_string()), at308, "not string")?;
                refuse(
                    !(matches!(x307.as_str(), Some("http"))),
                    at308,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 1), at308, "below 1")?;
                refuse(above(x307, 65535), at308, "above 65535")?;
            }
            "path" => {
                refuse(!(x307.is_string()), at308, "not string")?;
                refuse(
                    chars_above(x307, 2048),
                    at308,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_6, x307), at308, "does not match ^/")?;
            }
            _ => {
                return at308.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_instance_uid(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_5, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_internal_artifact_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    for (k309, x310) in v.as_object().into_iter().flatten() {
        let at311 = &At::Key(at, k309);
        match k309.as_str() {
            "artifacts" => {
                refuse(!(x310.is_array()), at311, "not array")?;
                for (i, x312) in x310.as_array().into_iter().flatten().enumerate() {
                    let at313 = &At::Index(at311, i);
                    check_internal_artifact_record(x312, at313)?;
                }
            }
            _ => {
                return at311.fail("unknown field");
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
    refuse(missing(v, "purges"), at, "missing field purges")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k314, x315) in v.as_object().into_iter().flatten() {
        let at316 = &At::Key(at, k314);
        match k314.as_str() {
            "artifact_id" => {
                check_artifact_id(x315, at316)?;
            }
            "tenant_id" => {
                check_tenant_id(x315, at316)?;
            }
            "created_by" => {
                refuse(!(x315.is_string()), at316, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x315, at316)?;
            }
            "state" => {
                check_artifact_state(x315, at316)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x315.is_string() || x315.is_null()),
                    at316,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x315.is_string() || x315.is_null()),
                    at316,
                    "not string or null",
                )?;
                refuse(chars_below(x315, 1), at316, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x315) || x315.is_null()),
                    at316,
                    "not integer or null",
                )?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x315) || x315.is_null()),
                    at316,
                    "not integer or null",
                )?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x315) || x315.is_null()),
                    at316,
                    "not integer or null",
                )?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
                refuse(below(x315, 0), at316, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x315.is_array()), at316, "not array")?;
                refuse(!unique(x315), at316, "items repeat")?;
                for (i, x317) in x315.as_array().into_iter().flatten().enumerate() {
                    let at318 = &At::Index(at316, i);
                    refuse(!(x317.is_string()), at318, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x315, at316)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x315, at316)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x315.is_array()), at316, "not array")?;
                refuse(!unique(x315), at316, "items repeat")?;
                for (i, x319) in x315.as_array().into_iter().flatten().enumerate() {
                    let at320 = &At::Index(at316, i);
                    check_origin_object_name(x319, at320)?;
                }
            }
            "grants" => {
                refuse(!(x315.is_array()), at316, "not array")?;
                refuse(items_above(x315, 1024), at316, "more than 1024 items")?;
                refuse(!unique(x315), at316, "items repeat")?;
                for (i, x321) in x315.as_array().into_iter().flatten().enumerate() {
                    let at322 = &At::Index(at316, i);
                    check_tenant_id(x321, at322)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x315) || x315.is_null()),
                    at316,
                    "not integer or null",
                )?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x315) || x315.is_null()),
                    at316,
                    "not integer or null",
                )?;
            }
            "purges" => {
                refuse(!(x315.is_array()), at316, "not array")?;
                for (i, x323) in x315.as_array().into_iter().flatten().enumerate() {
                    let at324 = &At::Index(at316, i);
                    check_artifact_purge(x323, at324)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
            }
            _ => {
                return at316.fail("unknown field");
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
    for (k325, x326) in v.as_object().into_iter().flatten() {
        let at327 = &At::Key(at, k325);
        match k325.as_str() {
            "code" => {
                check_internal_error_code(x326, at327)?;
            }
            "message" => {
                refuse(!(x326.is_string()), at327, "not string")?;
            }
            "retryable" => {
                refuse(!(x326.is_boolean()), at327, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x326.is_string()), at327, "not string")?;
                refuse(!fits(&RE_5, x326), at327, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at327.fail("unknown field");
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
    for (k328, x329) in v.as_object().into_iter().flatten() {
        let at330 = &At::Key(at, k328);
        match k328.as_str() {
            "slot" => {
                refuse(!(is_integer(x329)), at330, "not integer")?;
                refuse(below(x329, 0), at330, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x329, at330)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x329, at330).is_ok())
                    + usize::from(x329.is_null());
                refuse(
                    matched != 1,
                    at330,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x329, at330).is_ok())
                    + usize::from(x329.is_null());
                refuse(
                    matched != 1,
                    at330,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x329.is_array()), at330, "not array")?;
                refuse(items_above(x329, 8), at330, "more than 8 items")?;
                for (i, x331) in x329.as_array().into_iter().flatten().enumerate() {
                    let at332 = &At::Index(at330, i);
                    check_node_instance_key(x331, at332)?;
                }
            }
            "labels" => {
                refuse(!(x329.is_object()), at330, "not object")?;
                for (k333, x334) in x329.as_object().into_iter().flatten() {
                    let at335 = &At::Key(at330, k333);
                    refuse(!(x334.is_string()), at335, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x329, at330)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x329, at330)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x329, at330).is_ok())
                    + usize::from(x329.is_null());
                refuse(
                    matched != 1,
                    at330,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x329, at330)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x329, at330)?;
            }
            _ => {
                return at330.fail("unknown field");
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
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "operation_id" => {
                check_operation_id(x337, at338)?;
            }
            "tenant_id" => {
                check_tenant_id(x337, at338)?;
            }
            "idempotency_key" => {
                refuse(!(x337.is_string()), at338, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x337, at338)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x337, at338)?;
            }
            "status" => {
                check_operation_status(x337, at338)?;
            }
            "phase" => {
                check_operation_phase(x337, at338)?;
            }
            "revision" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 1), at338, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x337, at338)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x337.is_array()), at338, "not array")?;
                for (i, x339) in x337.as_array().into_iter().flatten().enumerate() {
                    let at340 = &At::Index(at338, i);
                    check_internal_operation_child(x339, at340)?;
                }
            }
            "result" => {
                refuse(
                    !(x337.is_object() || x337.is_null()),
                    at338,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x337) || x337.is_null()),
                    at338,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
            }
            _ => {
                return at338.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k341, x342) in v.as_object().into_iter().flatten() {
        let at343 = &At::Key(at, k341);
        match k341.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x342) || x342.is_null()),
                    at343,
                    "not integer or null",
                )?;
                refuse(below(x342, 1), at343, "below 1")?;
                refuse(above(x342, 604800), at343, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x342, at343)?;
            }
            "auto_resume" => {
                refuse(!(x342.is_boolean()), at343, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x342, at343)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x342)), at343, "not integer")?;
                refuse(below(x342, 0), at343, "below 0")?;
                refuse(above(x342, 604800), at343, "above 604800")?;
            }
            _ => {
                return at343.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_local_only_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k344, x345) in v.as_object().into_iter().flatten() {
        let at346 = &At::Key(at, k344);
        match k344.as_str() {
            "kind" => {
                refuse(!(x345.is_string()), at346, "not string")?;
                refuse(
                    !(matches!(x345.as_str(), Some("local_only"))),
                    at346,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at346.fail("unknown field");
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
    for (k347, x348) in v.as_object().into_iter().flatten() {
        let at349 = &At::Key(at, k347);
        match k347.as_str() {
            "mode" => {
                check_mem_resize_mode(x348, at349)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 1), at349, "below 1")?;
            }
            _ => {
                return at349.fail("unknown field");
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
    for (k350, x351) in v.as_object().into_iter().flatten() {
        let at352 = &At::Key(at, k350);
        match k350.as_str() {
            "document_digest" => {
                check_manifest_digest(x351, at352)?;
            }
            _ => {
                return at352.fail("unknown field");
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
    for (k353, x354) in v.as_object().into_iter().flatten() {
        let at355 = &At::Key(at, k353);
        match k353.as_str() {
            "code" => {
                refuse(!(x354.is_string()), at355, "not string")?;
                refuse(
                    !(matches!(x354.as_str(), Some("migration_failed"))),
                    at355,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x354, at355)?;
            }
            "message" => {
                refuse(!(x354.is_string()), at355, "not string")?;
            }
            "retryable" => {
                refuse(!(x354.is_boolean()), at355, "not boolean")?;
            }
            _ => {
                return at355.fail("unknown field");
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
    for (k356, x357) in v.as_object().into_iter().flatten() {
        let at358 = &At::Key(at, k356);
        match k356.as_str() {
            "reason" => {
                check_migration_reason(x357, at358)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x357, at358).is_ok())
                    + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x357.is_string()), at358, "not string")?;
                refuse(
                    chars_above(x357, 4096),
                    at358,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at358.fail("unknown field");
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
    for (k359, x360) in v.as_object().into_iter().flatten() {
        let at361 = &At::Key(at, k359);
        match k359.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x360, at361)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x360, at361).is_ok()) + usize::from(x360.is_null());
                refuse(
                    matched != 1,
                    at361,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x360, at361).is_ok()) + usize::from(x360.is_null());
                refuse(
                    matched != 1,
                    at361,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x360, at361)?;
            }
            _ => {
                return at361.fail("unknown field");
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
    for (k362, x363) in v.as_object().into_iter().flatten() {
        let at364 = &At::Key(at, k362);
        match k362.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x363, at364).is_ok())
                    + usize::from(x363.is_null());
                refuse(
                    matched != 1,
                    at364,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x363, at364).is_ok())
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
    for (k365, x366) in v.as_object().into_iter().flatten() {
        let at367 = &At::Key(at, k365);
        match k365.as_str() {
            "migration_id" => {
                check_operation_id(x366, at367)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x366, at367)?;
            }
            "status" => {
                check_operation_status(x366, at367)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x366, at367).is_ok())
                    + usize::from(x366.is_null());
                refuse(
                    matched != 1,
                    at367,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x366, at367).is_ok()) + usize::from(x366.is_null());
                refuse(
                    matched != 1,
                    at367,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x366, at367).is_ok()) + usize::from(x366.is_null());
                refuse(
                    matched != 1,
                    at367,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x366, at367).is_ok())
                    + usize::from(x366.is_null());
                refuse(
                    matched != 1,
                    at367,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x366, at367).is_ok())
                    + usize::from(x366.is_null());
                refuse(
                    matched != 1,
                    at367,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x366, at367).is_ok())
                    + usize::from(x366.is_null());
                refuse(
                    matched != 1,
                    at367,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x366)), at367, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x366)), at367, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x366)), at367, "not integer")?;
            }
            _ => {
                return at367.fail("unknown field");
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
    for (k368, x369) in v.as_object().into_iter().flatten() {
        let at370 = &At::Key(at, k368);
        match k368.as_str() {
            "run_id" => {
                refuse(!(x369.is_string()), at370, "not string")?;
                refuse(!fits(&RE_5, x369), at370, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x369.is_string()), at370, "not string")?;
                refuse(!fits(&RE_5, x369), at370, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x369)), at370, "not integer")?;
                refuse(below(x369, 1), at370, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x369)), at370, "not integer")?;
                refuse(below(x369, 1), at370, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x369)), at370, "not integer")?;
                refuse(below(x369, 1), at370, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x369)), at370, "not integer")?;
                refuse(below(x369, 1), at370, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x369)), at370, "not integer")?;
                refuse(below(x369, 1), at370, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x369, at370)?;
            }
            "active_digest" => {
                check_manifest_digest(x369, at370)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x369)), at370, "not integer")?;
            }
            "failure" => {
                refuse(!(x369.is_string()), at370, "not string")?;
                refuse(
                    chars_above(x369, 4096),
                    at370,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at370.fail("unknown field");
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
    for (k371, x372) in v.as_object().into_iter().flatten() {
        let at373 = &At::Key(at, k371);
        match k371.as_str() {
            "egress_connect_v4" => {
                refuse(!(x372.is_boolean()), at373, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x372.is_boolean()), at373, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x372.is_boolean()), at373, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x372.is_array()), at373, "not array")?;
                refuse(!unique(x372), at373, "items repeat")?;
                for (i, x374) in x372.as_array().into_iter().flatten().enumerate() {
                    let at375 = &At::Index(at373, i);
                    refuse(!(x374.is_string()), at375, "not string")?;
                    refuse(
                        !(matches!(x374.as_str(), Some("ipv4" | "ipv6"))),
                        at375,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x372.is_boolean()), at373, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x372)), at373, "not integer")?;
                refuse(below(x372, 576), at373, "below 576")?;
                refuse(above(x372, 65535), at373, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x372)), at373, "not integer")?;
                refuse(below(x372, 1), at373, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x372)), at373, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x372)), at373, "not integer")?;
            }
            _ => {
                return at373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "servers" => {
                refuse(!(x377.is_array()), at378, "not array")?;
                refuse(items_below(x377, 1), at378, "fewer than 1 items")?;
                refuse(items_above(x377, 3), at378, "more than 3 items")?;
                refuse(!unique(x377), at378, "items repeat")?;
                for (i, x379) in x377.as_array().into_iter().flatten().enumerate() {
                    let at380 = &At::Index(at378, i);
                    check_network_dns_server(x379, at380)?;
                }
            }
            _ => {
                return at378.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "address" => {
                refuse(!(x382.is_string()), at383, "not string")?;
                refuse(chars_below(x382, 2), at383, "shorter than 2 characters")?;
                refuse(chars_above(x382, 45), at383, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x382)), at383, "not integer")?;
                refuse(below(x382, 1), at383, "below 1")?;
                refuse(above(x382, 65535), at383, "above 65535")?;
            }
            _ => {
                return at383.fail("unknown field");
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
    for (k384, x385) in v.as_object().into_iter().flatten() {
        let at386 = &At::Key(at, k384);
        match k384.as_str() {
            "egress_mode" => {
                check_egress_mode(x385, at386)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x385)), at386, "not integer")?;
                refuse(below(x385, 1), at386, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x385, at386)?;
            }
            "policy" => {
                check_network_policy_selection(x385, at386)?;
            }
            "dns" => {
                check_network_dns(x385, at386)?;
            }
            _ => {
                return at386.fail("unknown field");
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
    for (k387, x388) in v.as_object().into_iter().flatten() {
        let at389 = &At::Key(at, k387);
        match k387.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x388, at389)?;
            }
            "rules" => {
                refuse(!(x388.is_array()), at389, "not array")?;
                refuse(items_below(x388, 1), at389, "fewer than 1 items")?;
                refuse(items_above(x388, 1024), at389, "more than 1024 items")?;
                for (i, x390) in x388.as_array().into_iter().flatten().enumerate() {
                    let at391 = &At::Index(at389, i);
                    check_network_policy_rule(x390, at391)?;
                }
            }
            _ => {
                return at389.fail("unknown field");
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
    for (k392, x393) in v.as_object().into_iter().flatten() {
        let at394 = &At::Key(at, k392);
        match k392.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x393)), at394, "not integer")?;
                refuse(below(x393, 0), at394, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x393, at394)?;
            }
            "restrictions" => {
                refuse(!(x393.is_array()), at394, "not array")?;
                refuse(items_above(x393, 16), at394, "more than 16 items")?;
                refuse(!unique(x393), at394, "items repeat")?;
                for (i, x395) in x393.as_array().into_iter().flatten().enumerate() {
                    let at396 = &At::Index(at394, i);
                    check_network_policy_pin(x395, at396)?;
                }
            }
            "grants" => {
                refuse(!(x393.is_array()), at394, "not array")?;
                refuse(items_above(x393, 16), at394, "more than 16 items")?;
                refuse(!unique(x393), at394, "items repeat")?;
                for (i, x397) in x393.as_array().into_iter().flatten().enumerate() {
                    let at398 = &At::Index(at394, i);
                    check_network_policy_pin(x397, at398)?;
                }
            }
            "inline_digest" => {
                refuse(!(x393.is_string()), at394, "not string")?;
                refuse(
                    !fits(&RE_3, x393),
                    at394,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at394.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k399, x400) in v.as_object().into_iter().flatten() {
        let at401 = &At::Key(at, k399);
        match k399.as_str() {
            "tenant_id" => {
                check_tenant_id(x400, at401)?;
            }
            "digest" => {
                check_manifest_digest(x400, at401)?;
            }
            _ => {
                return at401.fail("unknown field");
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
    for (k402, x403) in v.as_object().into_iter().flatten() {
        let at404 = &At::Key(at, k402);
        match k402.as_str() {
            "tenant_id" => {
                check_tenant_id(x403, at404)?;
            }
            "epoch" => {
                refuse(!(x403.is_string()), at404, "not string")?;
                refuse(!fits(&RE_5, x403), at404, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x403, at404)?;
            }
            "after" => {
                refuse(!(is_integer(x403)), at404, "not integer")?;
                refuse(below(x403, 0), at404, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x403)), at404, "not integer")?;
                refuse(below(x403, 0), at404, "below 0")?;
            }
            _ => {
                return at404.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k405, x406) in v.as_object().into_iter().flatten() {
        let at407 = &At::Key(at, k405);
        match k405.as_str() {
            "allow" => {
                check_network_policy_allow(x406, at407)?;
            }
            "deny" => {
                refuse(!(x406.is_array()), at407, "not array")?;
                refuse(items_above(x406, 1024), at407, "more than 1024 items")?;
                for (i, x408) in x406.as_array().into_iter().flatten().enumerate() {
                    let at409 = &At::Index(at407, i);
                    check_network_policy_rule(x408, at409)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x406, at407)?;
            }
            _ => {
                return at407.fail("unknown field");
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
    for (k410, x411) in v.as_object().into_iter().flatten() {
        let at412 = &At::Key(at, k410);
        match k410.as_str() {
            "tenant_id" => {
                check_tenant_id(x411, at412)?;
            }
            "reference" => {
                check_network_policy_reference(x411, at412)?;
            }
            "content_digest" => {
                refuse(!(x411.is_string()), at412, "not string")?;
                refuse(
                    !fits(&RE_3, x411),
                    at412,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x411, at412)?;
            }
            "revision" => {
                refuse(!(is_integer(x411)), at412, "not integer")?;
                refuse(below(x411, 1), at412, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x411.is_string()), at412, "not string")?;
                refuse(!fits(&RE_5, x411), at412, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at412.fail("unknown field");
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
    for (k413, x414) in v.as_object().into_iter().flatten() {
        let at415 = &At::Key(at, k413);
        match k413.as_str() {
            "reference" => {
                check_network_policy_reference(x414, at415)?;
            }
            "content_digest" => {
                refuse(!(x414.is_string()), at415, "not string")?;
                refuse(
                    !fits(&RE_3, x414),
                    at415,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at415.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k416, x417) in v.as_object().into_iter().flatten() {
        let at418 = &At::Key(at, k416);
        match k416.as_str() {
            "first" => {
                refuse(!(is_integer(x417)), at418, "not integer")?;
                refuse(below(x417, 1), at418, "below 1")?;
                refuse(above(x417, 65535), at418, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x417)), at418, "not integer")?;
                refuse(below(x417, 1), at418, "below 1")?;
                refuse(above(x417, 65535), at418, "above 65535")?;
            }
            _ => {
                return at418.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k419, x420) in v.as_object().into_iter().flatten() {
        let at421 = &At::Key(at, k419);
        match k419.as_str() {
            "metadata" => {
                check_network_policy_metadata(x420, at421)?;
            }
            "document" => {
                check_network_policy_document(x420, at421)?;
            }
            _ => {
                return at421.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k422, x423) in v.as_object().into_iter().flatten() {
        let at424 = &At::Key(at, k422);
        match k422.as_str() {
            "policy_id" => {
                check_network_policy_id(x423, at424)?;
            }
            "version" => {
                check_network_policy_version(x423, at424)?;
            }
            _ => {
                return at424.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k425, x426) in v.as_object().into_iter().flatten() {
        let at427 = &At::Key(at, k425);
        match k425.as_str() {
            "domains" => {
                refuse(!(x426.is_array()), at427, "not array")?;
                refuse(items_below(x426, 1), at427, "fewer than 1 items")?;
                refuse(items_above(x426, 16384), at427, "more than 16384 items")?;
                for (i, x428) in x426.as_array().into_iter().flatten().enumerate() {
                    let at429 = &At::Index(at427, i);
                    refuse(!(x428.is_string()), at429, "not string")?;
                    refuse(chars_below(x428, 1), at429, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x428, 1024),
                        at429,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x426.is_array()), at427, "not array")?;
                refuse(items_below(x426, 1), at427, "fewer than 1 items")?;
                refuse(items_above(x426, 16384), at427, "more than 16384 items")?;
                for (i, x430) in x426.as_array().into_iter().flatten().enumerate() {
                    let at431 = &At::Index(at427, i);
                    refuse(!(x430.is_string()), at431, "not string")?;
                    refuse(chars_below(x430, 1), at431, "shorter than 1 characters")?;
                    refuse(chars_above(x430, 64), at431, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x426, at427)?;
            }
            "ports" => {
                refuse(!(x426.is_array()), at427, "not array")?;
                refuse(items_below(x426, 1), at427, "fewer than 1 items")?;
                refuse(items_above(x426, 1024), at427, "more than 1024 items")?;
                for (i, x432) in x426.as_array().into_iter().flatten().enumerate() {
                    let at433 = &At::Index(at427, i);
                    check_network_policy_port_range(x432, at433)?;
                }
            }
            _ => {
                return at427.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k434, x435) in v.as_object().into_iter().flatten() {
        let at436 = &At::Key(at, k434);
        match k434.as_str() {
            "restrictions" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 16), at436, "more than 16 items")?;
                refuse(!unique(x435), at436, "items repeat")?;
                for (i, x437) in x435.as_array().into_iter().flatten().enumerate() {
                    let at438 = &At::Index(at436, i);
                    check_network_policy_reference(x437, at438)?;
                }
            }
            "grants" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 16), at436, "more than 16 items")?;
                refuse(!unique(x435), at436, "items repeat")?;
                for (i, x439) in x435.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at436, i);
                    check_network_policy_reference(x439, at440)?;
                }
            }
            "inline" => {
                check_network_policy_document(x435, at436)?;
            }
            _ => {
                return at436.fail("unknown field");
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
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "tenant_id" => {
                check_tenant_id(x442, at443)?;
            }
            "cursor" => {
                check_network_policy_cursor(x442, at443)?;
            }
            "limit" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 1), at443, "below 1")?;
                refuse(above(x442, 128), at443, "above 128")?;
            }
            "required" => {
                refuse(!(x442.is_array()), at443, "not array")?;
                refuse(items_above(x442, 16), at443, "more than 16 items")?;
                for (i, x444) in x442.as_array().into_iter().flatten().enumerate() {
                    let at445 = &At::Index(at443, i);
                    check_network_policy_reference(x444, at445)?;
                }
            }
            _ => {
                return at443.fail("unknown field");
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
    for (k446, x447) in v.as_object().into_iter().flatten() {
        let at448 = &At::Key(at, k446);
        match k446.as_str() {
            "cursor" => {
                check_network_policy_cursor(x447, at448)?;
            }
            "has_more" => {
                refuse(!(x447.is_boolean()), at448, "not boolean")?;
            }
            "reset" => {
                refuse(!(x447.is_boolean()), at448, "not boolean")?;
            }
            "changes" => {
                refuse(!(x447.is_array()), at448, "not array")?;
                refuse(items_above(x447, 128), at448, "more than 128 items")?;
                for (i, x449) in x447.as_array().into_iter().flatten().enumerate() {
                    let at450 = &At::Index(at448, i);
                    check_network_policy_metadata(x449, at450)?;
                }
            }
            "required" => {
                refuse(!(x447.is_array()), at448, "not array")?;
                refuse(items_above(x447, 16), at448, "more than 16 items")?;
                for (i, x451) in x447.as_array().into_iter().flatten().enumerate() {
                    let at452 = &At::Index(at448, i);
                    check_network_policy_record(x451, at452)?;
                }
            }
            _ => {
                return at448.fail("unknown field");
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
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "instance" => {
                check_node_instance_key(x454, at455)?;
            }
            "probe" => {
                check_node_probe(x454, at455)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x454.is_string()), at455, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 1), at455, "below 1")?;
            }
            _ => {
                return at455.fail("unknown field");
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
    for (k456, x457) in v.as_object().into_iter().flatten() {
        let at458 = &At::Key(at, k456);
        match k456.as_str() {
            "migration_id" => {
                check_operation_id(x457, at458)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x457, at458)?;
            }
            "tenancy" => {
                check_tenancy(x457, at458)?;
            }
            "held" => {
                check_held_artifact_descriptor(x457, at458)?;
            }
            "deadline_at" => {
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

fn check_node_artifact_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "already_held"), at, "missing field already_held")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k459, x460) in v.as_object().into_iter().flatten() {
        let at461 = &At::Key(at, k459);
        match k459.as_str() {
            "artifact_id" => {
                check_artifact_id(x460, at461)?;
            }
            "already_held" => {
                refuse(!(x460.is_boolean()), at461, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x460)), at461, "not integer")?;
                refuse(below(x460, 0), at461, "below 0")?;
            }
            "bytes" => {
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

fn check_node_artifact_prefetch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k462, x463) in v.as_object().into_iter().flatten() {
        let at464 = &At::Key(at, k462);
        match k462.as_str() {
            "migration_id" => {
                check_operation_id(x463, at464)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x463, at464)?;
            }
            "memory_chain" => {
                check_blob_digest(x463, at464)?;
            }
            "holders" => {
                refuse(!(x463.is_array()), at464, "not array")?;
                refuse(items_below(x463, 1), at464, "fewer than 1 items")?;
                refuse(items_above(x463, 16), at464, "more than 16 items")?;
                for (i, x465) in x463.as_array().into_iter().flatten().enumerate() {
                    let at466 = &At::Index(at464, i);
                    check_peer_holder(x465, at466)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 0), at464, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x463, at464)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x463, at464)?;
            }
            _ => {
                return at464.fail("unknown field");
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
    for (k467, x468) in v.as_object().into_iter().flatten() {
        let at469 = &At::Key(at, k467);
        match k467.as_str() {
            "objects" => {
                refuse(!(is_integer(x468)), at469, "not integer")?;
                refuse(below(x468, 0), at469, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x468)), at469, "not integer")?;
                refuse(below(x468, 0), at469, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x468)), at469, "not integer")?;
                refuse(below(x468, 0), at469, "below 0")?;
            }
            _ => {
                return at469.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k470, x471) in v.as_object().into_iter().flatten() {
        let at472 = &At::Key(at, k470);
        match k470.as_str() {
            "tenant_id" => {
                check_tenant_id(x471, at472)?;
            }
            _ => {
                return at472.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k473, x474) in v.as_object().into_iter().flatten() {
        let at475 = &At::Key(at, k473);
        match k473.as_str() {
            "artifact_id" => {
                check_artifact_id(x474, at475)?;
            }
            "dropped" => {
                refuse(!(x474.is_boolean()), at475, "not boolean")?;
            }
            _ => {
                return at475.fail("unknown field");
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
    for (k476, x477) in v.as_object().into_iter().flatten() {
        let at478 = &At::Key(at, k476);
        match k476.as_str() {
            "kind" => {
                refuse(!(x477.is_string()), at478, "not string")?;
                refuse(
                    !(matches!(x477.as_str(), Some("boot_configured"))),
                    at478,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x477.is_string()), at478, "not string")?;
                refuse(chars_below(x477, 1), at478, "shorter than 1 characters")?;
                refuse(chars_above(x477, 256), at478, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x477, at478)?;
            }
            "mounts" => {
                refuse(!(x477.is_array()), at478, "not array")?;
                refuse(items_above(x477, 64), at478, "more than 64 items")?;
                for (i, x479) in x477.as_array().into_iter().flatten().enumerate() {
                    let at480 = &At::Index(at478, i);
                    check_node_mount_declaration(x479, at480)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x477, at478)?;
            }
            "toolkit_mounts" => {
                refuse(!(x477.is_array()), at478, "not array")?;
                refuse(items_above(x477, 8), at478, "more than 8 items")?;
                for (i, x481) in x477.as_array().into_iter().flatten().enumerate() {
                    let at482 = &At::Index(at478, i);
                    check_node_toolkit_mount(x481, at482)?;
                }
            }
            "export_path" => {
                refuse(!(x477.is_string()), at478, "not string")?;
                refuse(chars_below(x477, 2), at478, "shorter than 2 characters")?;
                refuse(
                    chars_above(x477, 4096),
                    at478,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x477, at478)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x477)), at478, "not integer")?;
                refuse(below(x477, 1), at478, "below 1")?;
                refuse(above(x477, 32), at478, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x477, at478)?;
            }
            _ => {
                return at478.fail("unknown field");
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
    for (k483, x484) in v.as_object().into_iter().flatten() {
        let at485 = &At::Key(at, k483);
        match k483.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 0), at485, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 0), at485, "below 0")?;
            }
            _ => {
                return at485.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "kind" => {
                refuse(!(x487.is_string()), at488, "not string")?;
                refuse(
                    !(matches!(x487.as_str(), Some("boot_registered"))),
                    at488,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x487, at488)?;
            }
            "application" => {
                check_template_start(x487, at488)?;
            }
            "mounts" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 64), at488, "more than 64 items")?;
                for (i, x489) in x487.as_array().into_iter().flatten().enumerate() {
                    let at490 = &At::Index(at488, i);
                    check_node_mount_declaration(x489, at490)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x487, at488)?;
            }
            "toolkit_mounts" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 8), at488, "more than 8 items")?;
                for (i, x491) in x487.as_array().into_iter().flatten().enumerate() {
                    let at492 = &At::Index(at488, i);
                    check_node_toolkit_mount(x491, at492)?;
                }
            }
            "export_path" => {
                refuse(!(x487.is_string()), at488, "not string")?;
                refuse(chars_below(x487, 2), at488, "shorter than 2 characters")?;
                refuse(
                    chars_above(x487, 4096),
                    at488,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 16), at488, "more than 16 items")?;
                for (i, x493) in x487.as_array().into_iter().flatten().enumerate() {
                    let at494 = &At::Index(at488, i);
                    refuse(!(x493.is_string()), at494, "not string")?;
                    refuse(chars_below(x493, 2), at494, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x493, 4096),
                        at494,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x487, at488)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 1), at488, "below 1")?;
                refuse(above(x487, 32), at488, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x487, at488)?;
            }
            _ => {
                return at488.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k495, x496) in v.as_object().into_iter().flatten() {
        let at497 = &At::Key(at, k495);
        match k495.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x496, at497)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x496, at497).is_ok())
                    + usize::from(x496.is_null());
                refuse(
                    matched != 1,
                    at497,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at497.fail("unknown field");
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
    for (k498, x499) in v.as_object().into_iter().flatten() {
        let at500 = &At::Key(at, k498);
        match k498.as_str() {
            "instance_uid" => {
                refuse(!(x499.is_string()), at500, "not string")?;
                refuse(!fits(&RE_5, x499), at500, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at500.fail("unknown field");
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
    for (k501, x502) in v.as_object().into_iter().flatten() {
        let at503 = &At::Key(at, k501);
        match k501.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x502, at503)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x502, at503).is_ok())
                    + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x502, at503)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x502, at503).is_ok())
                    + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x502, at503)?;
            }
            _ => {
                return at503.fail("unknown field");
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
    for (k504, x505) in v.as_object().into_iter().flatten() {
        let at506 = &At::Key(at, k504);
        match k504.as_str() {
            "restore_format" => {
                check_restore_format(x505, at506)?;
            }
            "cpu_template" => {
                refuse(!(x505.is_string()), at506, "not string")?;
                refuse(chars_below(x505, 1), at506, "shorter than 1 characters")?;
            }
            _ => {
                return at506.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k507, x508) in v.as_object().into_iter().flatten() {
        let at509 = &At::Key(at, k507);
        match k507.as_str() {
            "mode" => {
                check_condemnation_mode(x508, at509)?;
            }
            "candidates" => {
                refuse(!(x508.is_array()), at509, "not array")?;
                refuse(items_above(x508, 50000), at509, "more than 50000 items")?;
                refuse(!unique(x508), at509, "items repeat")?;
                for (i, x510) in x508.as_array().into_iter().flatten().enumerate() {
                    let at511 = &At::Index(at509, i);
                    check_origin_object_key(x510, at511)?;
                }
            }
            _ => {
                return at509.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k512, x513) in v.as_object().into_iter().flatten() {
        let at514 = &At::Key(at, k512);
        match k512.as_str() {
            "instance" => {
                check_node_instance_key(x513, at514)?;
            }
            "claimed" => {
                refuse(!(x513.is_array()), at514, "not array")?;
                refuse(!unique(x513), at514, "items repeat")?;
                for (i, x515) in x513.as_array().into_iter().flatten().enumerate() {
                    let at516 = &At::Index(at514, i);
                    check_origin_object_key(x515, at516)?;
                }
            }
            _ => {
                return at514.fail("unknown field");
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
    for (k517, x518) in v.as_object().into_iter().flatten() {
        let at519 = &At::Key(at, k517);
        match k517.as_str() {
            "instance" => {
                check_node_instance_key(x518, at519)?;
            }
            "cell_id" => {
                refuse(!(x518.is_string()), at519, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x518)), at519, "not integer")?;
                refuse(below(x518, 1), at519, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x518)), at519, "not integer")?;
            }
            _ => {
                return at519.fail("unknown field");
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
    for (k520, x521) in v.as_object().into_iter().flatten() {
        let at522 = &At::Key(at, k520);
        match k520.as_str() {
            "vendor" => {
                refuse(!(x521.is_string()), at522, "not string")?;
            }
            "family" => {
                refuse(!(x521.is_string()), at522, "not string")?;
            }
            "model" => {
                refuse(!(x521.is_string()), at522, "not string")?;
            }
            "meltdown" => {
                refuse(!(x521.is_string()), at522, "not string")?;
                refuse(chars_below(x521, 1), at522, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x521.is_string()), at522, "not string")?;
                refuse(chars_below(x521, 1), at522, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x521.is_array()), at522, "not array")?;
                refuse(items_above(x521, 32), at522, "more than 32 items")?;
                refuse(!unique(x521), at522, "items repeat")?;
                for (i, x523) in x521.as_array().into_iter().flatten().enumerate() {
                    let at524 = &At::Index(at522, i);
                    refuse(!(x523.is_string()), at524, "not string")?;
                    refuse(chars_below(x523, 1), at524, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at522.fail("unknown field");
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
    for (k525, x526) in v.as_object().into_iter().flatten() {
        let at527 = &At::Key(at, k525);
        match k525.as_str() {
            "request_id" => {
                refuse(!(x526.is_string()), at527, "not string")?;
                refuse(!fits(&RE_5, x526), at527, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x526, at527)?;
            }
            "resources" => {
                check_resource_request(x526, at527)?;
            }
            "workload" => {
                check_node_workload(x526, at527)?;
            }
            "not_after" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 0), at527, "below 0")?;
            }
            _ => {
                return at527.fail("unknown field");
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
    for (k528, x529) in v.as_object().into_iter().flatten() {
        let at530 = &At::Key(at, k528);
        match k528.as_str() {
            "outcome" => {
                check_node_create_outcome(x529, at530)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x529, at530).is_ok())
                    + usize::from(x529.is_null());
                refuse(
                    matched != 1,
                    at530,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x529, at530).is_ok())
                    + usize::from(x529.is_null());
                refuse(
                    matched != 1,
                    at530,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x529, at530).is_ok())
                    + usize::from(x529.is_null());
                refuse(
                    matched != 1,
                    at530,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x529, at530).is_ok())
                    + usize::from(x529.is_null());
                refuse(
                    matched != 1,
                    at530,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x529, at530).is_ok())
                    + usize::from(x529.is_null());
                refuse(
                    matched != 1,
                    at530,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at530.fail("unknown field");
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
    for (k531, x532) in v.as_object().into_iter().flatten() {
        let at533 = &At::Key(at, k531);
        match k531.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 0), at533, "below 0")?;
            }
            _ => {
                return at533.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k534, x535) in v.as_object().into_iter().flatten() {
        let at536 = &At::Key(at, k534);
        match k534.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x535, at536)?;
            }
            _ => {
                return at536.fail("unknown field");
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
    for (k537, x538) in v.as_object().into_iter().flatten() {
        let at539 = &At::Key(at, k537);
        match k537.as_str() {
            "instance_uid" => {
                refuse(!(x538.is_string()), at539, "not string")?;
                refuse(!fits(&RE_5, x538), at539, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x538, at539)?;
            }
            "execution_id" => {
                check_execution_id(x538, at539)?;
            }
            _ => {
                return at539.fail("unknown field");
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
    for (k540, x541) in v.as_object().into_iter().flatten() {
        let at542 = &At::Key(at, k540);
        match k540.as_str() {
            "egress_mode" => {
                check_egress_mode(x541, at542)?;
            }
            "policy_digest" => {
                refuse(!(x541.is_string()), at542, "not string")?;
                refuse(
                    !fits(&RE_3, x541),
                    at542,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x541.is_array()), at542, "not array")?;
                refuse(!unique(x541), at542, "items repeat")?;
                for (i, x543) in x541.as_array().into_iter().flatten().enumerate() {
                    let at544 = &At::Index(at542, i);
                    check_node_network_requirement(x543, at544)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x541)), at542, "not integer")?;
                refuse(below(x541, 1), at542, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x541, at542)?;
            }
            "policy" => {
                check_network_policy_binding(x541, at542)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x541)), at542, "not integer")?;
                refuse(below(x541, 1), at542, "below 1")?;
            }
            "dns" => {
                check_network_dns(x541, at542)?;
            }
            _ => {
                return at542.fail("unknown field");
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
    for (k545, x546) in v.as_object().into_iter().flatten() {
        let at547 = &At::Key(at, k545);
        match k545.as_str() {
            "toolkit" => {
                check_artifact_id(x546, at547)?;
            }
            "name" => {
                refuse(!(x546.is_string()), at547, "not string")?;
                refuse(
                    !fits(&RE_9, x546),
                    at547,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x546, at547)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x546)), at547, "not integer")?;
                refuse(below(x546, 1), at547, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x546)), at547, "not integer")?;
                refuse(below(x546, 0), at547, "below 0")?;
                refuse(above(x546, 23), at547, "above 23")?;
            }
            _ => {
                return at547.fail("unknown field");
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
    for (k548, x549) in v.as_object().into_iter().flatten() {
        let at550 = &At::Key(at, k548);
        match k548.as_str() {
            "tenant_id" => {
                check_tenant_id(x549, at550)?;
            }
            "toolkit" => {
                check_artifact_id(x549, at550)?;
            }
            "name" => {
                refuse(!(x549.is_string()), at550, "not string")?;
                refuse(
                    !fits(&RE_9, x549),
                    at550,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x549, at550)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x549)), at550, "not integer")?;
                refuse(below(x549, 1), at550, "below 1")?;
            }
            "copy" => {
                refuse(!(x549.is_string()), at550, "not string")?;
                refuse(!fits(&RE_5, x549), at550, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at550.fail("unknown field");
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
    for (k551, x552) in v.as_object().into_iter().flatten() {
        let at553 = &At::Key(at, k551);
        match k551.as_str() {
            "mutation" => {
                check_node_mutation_request(x552, at553)?;
            }
            "artifact_id" => {
                check_artifact_id(x552, at553)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x552)), at553, "not integer")?;
                refuse(below(x552, 0), at553, "below 0")?;
                refuse(above(x552, 16), at553, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x552, at553)?;
            }
            "memory_compression" => {
                check_memory_compression(x552, at553)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x552)), at553, "not integer")?;
                refuse(below(x552, 100), at553, "below 100")?;
                refuse(above(x552, 600000), at553, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x552.is_boolean()), at553, "not boolean")?;
            }
            _ => {
                return at553.fail("unknown field");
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
    for (k554, x555) in v.as_object().into_iter().flatten() {
        let at556 = &At::Key(at, k554);
        match k554.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x555, at556)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x555, at556)?;
            }
            "execution_id" => {
                check_execution_id(x555, at556)?;
            }
            "continuation" => {
                check_parent_continuation(x555, at556)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x555, at556)?;
            }
            _ => {
                return at556.fail("unknown field");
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
    for (k557, x558) in v.as_object().into_iter().flatten() {
        let at559 = &At::Key(at, k557);
        match k557.as_str() {
            "migration_id" => {
                check_operation_id(x558, at559)?;
            }
            "template_ref" => {
                refuse(!(x558.is_string()), at559, "not string")?;
                refuse(chars_below(x558, 1), at559, "shorter than 1 characters")?;
                refuse(chars_above(x558, 256), at559, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x558, at559)?;
            }
            "egress_mode" => {
                check_egress_mode(x558, at559)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x558)), at559, "not integer")?;
                refuse(below(x558, 1), at559, "below 1")?;
                refuse(above(x558, 86400), at559, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x558.is_object()), at559, "not object")?;
                for (k560, x561) in x558.as_object().into_iter().flatten() {
                    let at562 = &At::Key(at559, k560);
                    refuse(!(is_integer(x561)), at562, "not integer")?;
                    refuse(below(x561, 1), at562, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x558.is_array()), at559, "not array")?;
                refuse(items_above(x558, 24), at559, "more than 24 items")?;
                for (i, x563) in x558.as_array().into_iter().flatten().enumerate() {
                    let at564 = &At::Index(at559, i);
                    check_pushed_toolkit(x563, at564)?;
                }
            }
            _ => {
                return at559.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "migration_id" => {
                check_operation_id(x566, at567)?;
            }
            "held_before" => {
                refuse(!(x566.is_boolean()), at567, "not boolean")?;
            }
            _ => {
                return at567.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k568, x569) in v.as_object().into_iter().flatten() {
        let at570 = &At::Key(at, k568);
        match k568.as_str() {
            "migration_id" => {
                check_operation_id(x569, at570)?;
            }
            _ => {
                return at570.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k571, x572) in v.as_object().into_iter().flatten() {
        let at573 = &At::Key(at, k571);
        match k571.as_str() {
            "released" => {
                refuse(!(x572.is_boolean()), at573, "not boolean")?;
            }
            _ => {
                return at573.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k574, x575) in v.as_object().into_iter().flatten() {
        let at576 = &At::Key(at, k574);
        match k574.as_str() {
            "node_id" => {
                check_node_id(x575, at576)?;
            }
            "instance_uid" => {
                check_instance_uid(x575, at576)?;
            }
            _ => {
                return at576.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k577, x578) in v.as_object().into_iter().flatten() {
        let at579 = &At::Key(at, k577);
        match k577.as_str() {
            "mutation" => {
                check_node_mutation_request(x578, at579)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x578, at579).is_ok())
                    + usize::from(x578.is_null());
                refuse(
                    matched != 1,
                    at579,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at579.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k580, x581) in v.as_object().into_iter().flatten() {
        let at582 = &At::Key(at, k580);
        match k580.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x581, at582)?;
            }
            "capture" => {
                check_node_live_fs_capture(x581, at582)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x581)), at582, "not integer")?;
                refuse(below(x581, 1), at582, "below 1")?;
                refuse(above(x581, 600000), at582, "above 600000")?;
            }
            _ => {
                return at582.fail("unknown field");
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
    for (k583, x584) in v.as_object().into_iter().flatten() {
        let at585 = &At::Key(at, k583);
        match k583.as_str() {
            "request_id" => {
                refuse(!(x584.is_string()), at585, "not string")?;
                refuse(!fits(&RE_5, x584), at585, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x584, at585)?;
            }
            "operation_id" => {
                check_operation_id(x584, at585)?;
            }
            "operation_digest" => {
                check_manifest_digest(x584, at585)?;
            }
            "slot" => {
                refuse(!(is_integer(x584)), at585, "not integer")?;
                refuse(below(x584, 0), at585, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x584, at585)?;
            }
            "tenant_id" => {
                check_tenant_id(x584, at585)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x584, at585)?;
            }
            "resources" => {
                check_resource_request(x584, at585)?;
            }
            "class" => {
                check_sandbox_class(x584, at585)?;
            }
            "limits" => {
                check_sandbox_limits(x584, at585)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x584, at585)?;
            }
            "network" => {
                check_node_network_input(x584, at585)?;
            }
            "labels" => {
                refuse(!(x584.is_object()), at585, "not object")?;
                for (k586, x587) in x584.as_object().into_iter().flatten() {
                    let at588 = &At::Key(at585, k586);
                    refuse(!(x587.is_string()), at588, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x584, at585)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x584, at585)?;
            }
            "archive_target" => {
                check_archive_target(x584, at585)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x584, at585)?;
            }
            _ => {
                return at585.fail("unknown field");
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
    for (k589, x590) in v.as_object().into_iter().flatten() {
        let at591 = &At::Key(at, k589);
        match k589.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x590, at591)?;
            }
            "slot" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 0), at591, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x590, at591).is_ok())
                    + usize::from(x590.is_null());
                refuse(
                    matched != 1,
                    at591,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x590, at591).is_ok())
                    + usize::from(x590.is_null());
                refuse(
                    matched != 1,
                    at591,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at591.fail("unknown field");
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
    for (k592, x593) in v.as_object().into_iter().flatten() {
        let at594 = &At::Key(at, k592);
        match k592.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x593, at594)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x593)), at594, "not integer")?;
                refuse(below(x593, 2), at594, "below 2")?;
                refuse(above(x593, 1048576), at594, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x593.is_boolean()), at594, "not boolean")?;
            }
            _ => {
                return at594.fail("unknown field");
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
    for (k595, x596) in v.as_object().into_iter().flatten() {
        let at597 = &At::Key(at, k595);
        match k595.as_str() {
            "name" => {
                refuse(!(x596.is_string()), at597, "not string")?;
                refuse(chars_above(x596, 32), at597, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x596),
                    at597,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x596.is_string()), at597, "not string")?;
                refuse(chars_below(x596, 2), at597, "shorter than 2 characters")?;
                refuse(
                    chars_above(x596, 4096),
                    at597,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x596, at597)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x596, at597)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x596, at597)?;
            }
            "cache" => {
                refuse(!(x596.is_boolean()), at597, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x596)), at597, "not integer")?;
                refuse(below(x596, 1), at597, "below 1")?;
                refuse(above(x596, 3600), at597, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x596, at597)?;
            }
            _ => {
                return at597.fail("unknown field");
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
    for (k598, x599) in v.as_object().into_iter().flatten() {
        let at600 = &At::Key(at, k598);
        match k598.as_str() {
            "dax" => {
                check_node_mount_dax(x599, at600)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x599, at600)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x599)), at600, "not integer")?;
                refuse(below(x599, 1), at600, "below 1")?;
                refuse(above(x599, 64), at600, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x599)), at600, "not integer")?;
                refuse(below(x599, 1), at600, "below 1")?;
                refuse(above(x599, 32768), at600, "above 32768")?;
            }
            _ => {
                return at600.fail("unknown field");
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
    for (k601, x602) in v.as_object().into_iter().flatten() {
        let at603 = &At::Key(at, k601);
        match k601.as_str() {
            "kind" => {
                check_node_mount_source_kind(x602, at603)?;
            }
            "path" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(chars_below(x602, 1), at603, "shorter than 1 characters")?;
                refuse(
                    chars_above(x602, 4096),
                    at603,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(chars_below(x602, 1), at603, "shorter than 1 characters")?;
                refuse(chars_above(x602, 107), at603, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(chars_below(x602, 1), at603, "shorter than 1 characters")?;
                refuse(chars_above(x602, 512), at603, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(chars_above(x602, 64), at603, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x602),
                    at603,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(chars_below(x602, 1), at603, "shorter than 1 characters")?;
                refuse(chars_above(x602, 256), at603, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x602.is_object()), at603, "not object")?;
                for (k604, x605) in x602.as_object().into_iter().flatten() {
                    let at606 = &At::Key(at603, k604);
                    refuse(!(x605.is_string()), at606, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x602)), at603, "not integer")?;
                refuse(below(x602, 1), at603, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x602, at603)?;
            }
            "owner" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(
                    !fits(&RE_13, x602),
                    at603,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x602)), at603, "not integer")?;
                refuse(below(x602, 0), at603, "below 0")?;
                refuse(above(x602, 4095), at603, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x602, at603)?;
            }
            "subpath" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(chars_below(x602, 1), at603, "shorter than 1 characters")?;
                refuse(chars_above(x602, 512), at603, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x602.is_string()), at603, "not string")?;
                refuse(
                    !fits(&RE_8, x602),
                    at603,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at603.fail("unknown field");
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
    for (k607, x608) in v.as_object().into_iter().flatten() {
        let at609 = &At::Key(at, k607);
        match k607.as_str() {
            "request_id" => {
                refuse(!(x608.is_string()), at609, "not string")?;
                refuse(!fits(&RE_5, x608), at609, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x608, at609)?;
            }
            "operation_digest" => {
                check_manifest_digest(x608, at609)?;
            }
            "tenant_id" => {
                check_tenant_id(x608, at609)?;
            }
            _ => {
                return at609.fail("unknown field");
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
    for (k610, x611) in v.as_object().into_iter().flatten() {
        let at612 = &At::Key(at, k610);
        match k610.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x611)), at612, "not integer")?;
                refuse(below(x611, 0), at612, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x611, at612)?;
            }
            _ => {
                return at612.fail("unknown field");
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
    for (k613, x614) in v.as_object().into_iter().flatten() {
        let at615 = &At::Key(at, k613);
        match k613.as_str() {
            "egress_mode" => {
                check_egress_mode(x614, at615)?;
            }
            "required_capabilities" => {
                refuse(!(x614.is_array()), at615, "not array")?;
                refuse(!unique(x614), at615, "items repeat")?;
                for (i, x616) in x614.as_array().into_iter().flatten().enumerate() {
                    let at617 = &At::Index(at615, i);
                    check_node_network_requirement(x616, at617)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x614)), at615, "not integer")?;
                refuse(below(x614, 1), at615, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x614, at615)?;
            }
            "policy" => {
                check_network_policy_binding(x614, at615)?;
            }
            "inline" => {
                check_network_policy_document(x614, at615)?;
            }
            "dns" => {
                check_network_dns(x614, at615)?;
            }
            _ => {
                return at615.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k618, x619) in v.as_object().into_iter().flatten() {
        let at620 = &At::Key(at, k618);
        match k618.as_str() {
            "tenant_id" => {
                check_tenant_id(x619, at620)?;
            }
            "required" => {
                refuse(!(x619.is_array()), at620, "not array")?;
                refuse(items_above(x619, 16), at620, "more than 16 items")?;
                refuse(!unique(x619), at620, "items repeat")?;
                for (i, x621) in x619.as_array().into_iter().flatten().enumerate() {
                    let at622 = &At::Index(at620, i);
                    check_network_policy_reference(x621, at622)?;
                }
            }
            _ => {
                return at620.fail("unknown field");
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
    for (k623, x624) in v.as_object().into_iter().flatten() {
        let at625 = &At::Key(at, k623);
        match k623.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x624, at625)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 0), at625, "below 0")?;
            }
            "revoked" => {
                refuse(!(x624.is_boolean()), at625, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x624, at625)?;
            }
            _ => {
                return at625.fail("unknown field");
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
    for (k626, x627) in v.as_object().into_iter().flatten() {
        let at628 = &At::Key(at, k626);
        match k626.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x627)), at628, "not integer")?;
                refuse(below(x627, 1), at628, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x627, at628)?;
            }
            "created_at" => {
                refuse(!(is_integer(x627)), at628, "not integer")?;
            }
            _ => {
                return at628.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k629, x630) in v.as_object().into_iter().flatten() {
        let at631 = &At::Key(at, k629);
        match k629.as_str() {
            "notices" => {
                refuse(!(x630.is_array()), at631, "not array")?;
                refuse(items_below(x630, 1), at631, "fewer than 1 items")?;
                refuse(items_above(x630, 1024), at631, "more than 1024 items")?;
                for (i, x632) in x630.as_array().into_iter().flatten().enumerate() {
                    let at633 = &At::Index(at631, i);
                    check_node_notice_request(x632, at633)?;
                }
            }
            _ => {
                return at631.fail("unknown field");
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
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "notices" => {
                refuse(!(x635.is_array()), at636, "not array")?;
                for (i, x637) in x635.as_array().into_iter().flatten().enumerate() {
                    let at638 = &At::Index(at636, i);
                    check_node_notice(x637, at638)?;
                }
            }
            _ => {
                return at636.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_5, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_node_notice_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "subject"), at, "missing field subject")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k639, x640) in v.as_object().into_iter().flatten() {
        let at641 = &At::Key(at, k639);
        match k639.as_str() {
            "kind" => {
                check_node_notice_kind(x640, at641)?;
            }
            "subject" => {
                refuse(!(x640.is_string()), at641, "not string")?;
                refuse(chars_below(x640, 1), at641, "shorter than 1 characters")?;
                refuse(chars_above(x640, 128), at641, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x640, at641)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x640, at641).is_ok())
                    + usize::from(x640.is_null());
                refuse(
                    matched != 1,
                    at641,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x640, at641)?;
            }
            _ => {
                return at641.fail("unknown field");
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
    for (k642, x643) in v.as_object().into_iter().flatten() {
        let at644 = &At::Key(at, k642);
        match k642.as_str() {
            "operation_id" => {
                check_operation_id(x643, at644)?;
            }
            "disposition_url" => {
                refuse(!(x643.is_string()), at644, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x643, at644)?;
            }
            _ => {
                return at644.fail("unknown field");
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
    for (k645, x646) in v.as_object().into_iter().flatten() {
        let at647 = &At::Key(at, k645);
        match k645.as_str() {
            "operation_id" => {
                check_operation_id(x646, at647)?;
            }
            "disposition" => {
                check_disposition(x646, at647)?;
            }
            "phase" => {
                check_node_operation_phase(x646, at647)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x646, at647).is_ok())
                    + usize::from(x646.is_null());
                refuse(
                    matched != 1,
                    at647,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x646, at647).is_ok())
                    + usize::from(x646.is_null());
                refuse(
                    matched != 1,
                    at647,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x646, at647).is_ok())
                    + usize::from(x646.is_null());
                refuse(
                    matched != 1,
                    at647,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x646, at647).is_ok())
                    + usize::from(x646.is_null());
                refuse(
                    matched != 1,
                    at647,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x646, at647).is_ok())
                    + usize::from(x646.is_null());
                refuse(
                    matched != 1,
                    at647,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x646, at647).is_ok())
                    + usize::from(x646.is_null());
                refuse(
                    matched != 1,
                    at647,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x646)), at647, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x646, at647).is_ok())
                    + usize::from(x646.is_null());
                refuse(
                    matched != 1,
                    at647,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at647.fail("unknown field");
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
    for (k648, x649) in v.as_object().into_iter().flatten() {
        let at650 = &At::Key(at, k648);
        match k648.as_str() {
            "mutation" => {
                check_node_mutation_request(x649, at650)?;
            }
            "kind" => {
                check_pause_kind(x649, at650)?;
            }
            "retention" => {
                check_pause_retention(x649, at650)?;
            }
            "reuse" => {
                check_snapshot_reuse(x649, at650)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x649)), at650, "not integer")?;
                refuse(below(x649, 1), at650, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x649, at650)?;
            }
            "memory_compression" => {
                check_memory_compression(x649, at650)?;
            }
            "handoff" => {
                check_handoff_plan(x649, at650)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x649)), at650, "not integer")?;
                refuse(below(x649, 100), at650, "below 100")?;
                refuse(above(x649, 600000), at650, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x649.is_boolean()), at650, "not boolean")?;
            }
            _ => {
                return at650.fail("unknown field");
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
    for (k651, x652) in v.as_object().into_iter().flatten() {
        let at653 = &At::Key(at, k651);
        match k651.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x652, at653)?;
            }
            "source_execution_id" => {
                check_execution_id(x652, at653)?;
            }
            "tenancy" => {
                check_tenancy(x652, at653)?;
            }
            "state" => {
                refuse(!(x652.is_string()), at653, "not string")?;
                refuse(
                    !(matches!(x652.as_str(), Some("paused_local_ready"))),
                    at653,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x652, at653)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x652, at653)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x652)), at653, "not integer")?;
            }
            _ => {
                return at653.fail("unknown field");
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
    for (k654, x655) in v.as_object().into_iter().flatten() {
        let at656 = &At::Key(at, k654);
        match k654.as_str() {
            "endpoint_id" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(!fits(&RE_1, x655), at656, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x655.is_array()), at656, "not array")?;
                refuse(items_above(x655, 32), at656, "more than 32 items")?;
                for (i, x657) in x655.as_array().into_iter().flatten().enumerate() {
                    let at658 = &At::Index(at656, i);
                    refuse(!(x657.is_string()), at658, "not string")?;
                    refuse(chars_below(x657, 1), at658, "shorter than 1 characters")?;
                    refuse(chars_above(x657, 256), at658, "longer than 256 characters")?;
                }
            }
            _ => {
                return at656.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k659, x660) in v.as_object().into_iter().flatten() {
        let at661 = &At::Key(at, k659);
        match k659.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x660)), at661, "not integer")?;
            }
            "outcome" => {
                refuse(!(x660.is_string()), at661, "not string")?;
                refuse(
                    !(matches!(x660.as_str(), Some("unreachable"))),
                    at661,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at661.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k662, x663) in v.as_object().into_iter().flatten() {
        let at664 = &At::Key(at, k662);
        match k662.as_str() {
            "class" => {
                check_node_publication_failure_class(x663, at664)?;
            }
            "reason" => {
                refuse(!(x663.is_string()), at664, "not string")?;
            }
            _ => {
                return at664.fail("unknown field");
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
    for (k665, x666) in v.as_object().into_iter().flatten() {
        let at667 = &At::Key(at, k665);
        match k665.as_str() {
            "operation_id" => {
                check_operation_id(x666, at667)?;
            }
            "fence" => {
                refuse(!(is_integer(x666)), at667, "not integer")?;
                refuse(below(x666, 0), at667, "below 0")?;
            }
            _ => {
                return at667.fail("unknown field");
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
    refuse(missing(v, "failure"), at, "missing field failure")?;
    for (k668, x669) in v.as_object().into_iter().flatten() {
        let at670 = &At::Key(at, k668);
        match k668.as_str() {
            "artifact_id" => {
                check_artifact_id(x669, at670)?;
            }
            "operation_id" => {
                check_operation_id(x669, at670)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x669, at670).is_ok())
                    + usize::from(x669.is_null());
                refuse(
                    matched != 1,
                    at670,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x669, at670).is_ok())
                    + usize::from(x669.is_null());
                refuse(
                    matched != 1,
                    at670,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
                refuse(below(x669, 0), at670, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x669, at670)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x669) || x669.is_null()),
                    at670,
                    "not integer or null",
                )?;
                refuse(below(x669, 1), at670, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x669) || x669.is_null()),
                    at670,
                    "not integer or null",
                )?;
                refuse(below(x669, 1), at670, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x669) || x669.is_null()),
                    at670,
                    "not integer or null",
                )?;
                refuse(below(x669, 1), at670, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x669.is_string() || x669.is_null()),
                    at670,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x669, at670).is_ok())
                    + usize::from(x669.is_null());
                refuse(
                    matched != 1,
                    at670,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x669, at670).is_ok())
                    + usize::from(x669.is_null());
                refuse(
                    matched != 1,
                    at670,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x669.is_array()), at670, "not array")?;
                refuse(items_above(x669, 4096), at670, "more than 4096 items")?;
                for (i, x671) in x669.as_array().into_iter().flatten().enumerate() {
                    let at672 = &At::Index(at670, i);
                    check_object_copy_ref(x671, at672)?;
                }
            }
            "object_digests" => {
                refuse(!(x669.is_array()), at670, "not array")?;
                refuse(!unique(x669), at670, "items repeat")?;
                for (i, x673) in x669.as_array().into_iter().flatten().enumerate() {
                    let at674 = &At::Index(at670, i);
                    check_origin_object_name(x673, at674)?;
                }
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x669, at670).is_ok())
                    + usize::from(x669.is_null());
                refuse(
                    matched != 1,
                    at670,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x669, at670)?;
            }
            _ => {
                return at670.fail("unknown field");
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
    for (k675, x676) in v.as_object().into_iter().flatten() {
        let at677 = &At::Key(at, k675);
        match k675.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x676, at677)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x676, at677)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x676, at677)?;
            }
            "start" => {
                check_template_start(x676, at677)?;
            }
            "memory_compression" => {
                check_memory_compression(x676, at677)?;
            }
            "tools" => {
                check_template_tools(x676, at677)?;
            }
            _ => {
                return at677.fail("unknown field");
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
    for (k678, x679) in v.as_object().into_iter().flatten() {
        let at680 = &At::Key(at, k678);
        match k678.as_str() {
            "instance" => {
                check_node_instance_key(x679, at680)?;
            }
            "node_tag" => {
                check_node_tag(x679, at680)?;
            }
            "control_address" => {
                refuse(!(x679.is_string()), at680, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x679.is_string()), at680, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x679, at680).is_ok())
                    + usize::from(x679.is_null());
                refuse(
                    matched != 1,
                    at680,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x679.is_boolean()), at680, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x679)), at680, "not integer")?;
                refuse(below(x679, 1), at680, "below 1")?;
                refuse(above(x679, 300), at680, "above 300")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x679)), at680, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x679)), at680, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x679, at680)?;
            }
            "capabilities" => {
                refuse(!(x679.is_array()), at680, "not array")?;
                refuse(!unique(x679), at680, "items repeat")?;
                for (i, x681) in x679.as_array().into_iter().flatten().enumerate() {
                    let at682 = &At::Index(at680, i);
                    refuse(!(x681.is_string()), at682, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x679, at680)?;
            }
            "network" => {
                check_network_capability(x679, at680)?;
            }
            "cpu" => {
                check_node_cpu_label(x679, at680)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x679, at680).is_ok())
                    + usize::from(x679.is_null());
                refuse(
                    matched != 1,
                    at680,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x679, at680)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x679, at680)?;
            }
            "peer" => {
                check_node_peer_endpoint(x679, at680)?;
            }
            _ => {
                return at680.fail("unknown field");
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
    for (k683, x684) in v.as_object().into_iter().flatten() {
        let at685 = &At::Key(at, k683);
        match k683.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x684)), at685, "not integer")?;
                refuse(below(x684, 0), at685, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x684.is_array()), at685, "not array")?;
                for (i, x686) in x684.as_array().into_iter().flatten().enumerate() {
                    let at687 = &At::Index(at685, i);
                    check_condemnation(x686, at687)?;
                }
            }
            _ => {
                return at685.fail("unknown field");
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
    for (k688, x689) in v.as_object().into_iter().flatten() {
        let at690 = &At::Key(at, k688);
        match k688.as_str() {
            "instance" => {
                check_node_instance_key(x689, at690)?;
            }
            "node_tag" => {
                check_node_tag(x689, at690)?;
            }
            "control_address" => {
                refuse(!(x689.is_string()), at690, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x689.is_string()), at690, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x689, at690).is_ok())
                    + usize::from(x689.is_null());
                refuse(
                    matched != 1,
                    at690,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x689)), at690, "not integer")?;
                refuse(below(x689, 1), at690, "below 1")?;
                refuse(above(x689, 300), at690, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x689)), at690, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x689, at690)?;
            }
            "capabilities" => {
                refuse(!(x689.is_array()), at690, "not array")?;
                refuse(!unique(x689), at690, "items repeat")?;
                for (i, x691) in x689.as_array().into_iter().flatten().enumerate() {
                    let at692 = &At::Index(at690, i);
                    refuse(!(x691.is_string()), at692, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x689, at690)?;
            }
            "network" => {
                check_network_capability(x689, at690)?;
            }
            "cpu" => {
                check_node_cpu_label(x689, at690)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x689, at690).is_ok())
                    + usize::from(x689.is_null());
                refuse(
                    matched != 1,
                    at690,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x689, at690)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x689, at690)?;
            }
            "peer" => {
                check_node_peer_endpoint(x689, at690)?;
            }
            _ => {
                return at690.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registry_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k693, x694) in v.as_object().into_iter().flatten() {
        let at695 = &At::Key(at, k693);
        match k693.as_str() {
            "revision" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "nodes" => {
                refuse(!(x694.is_array()), at695, "not array")?;
                for (i, x696) in x694.as_array().into_iter().flatten().enumerate() {
                    let at697 = &At::Index(at695, i);
                    check_node_record(x696, at697)?;
                }
            }
            _ => {
                return at695.fail("unknown field");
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
    for (k698, x699) in v.as_object().into_iter().flatten() {
        let at700 = &At::Key(at, k698);
        match k698.as_str() {
            "mutation" => {
                check_node_mutation_request(x699, at700)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
                refuse(below(x699, 1), at700, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
                refuse(below(x699, 1), at700, "below 1")?;
                refuse(above(x699, 32), at700, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
                refuse(below(x699, 1), at700, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x699, at700)?;
            }
            _ => {
                return at700.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k701, x702) in v.as_object().into_iter().flatten() {
        let at703 = &At::Key(at, k701);
        refuse(!(is_integer(x702)), at703, "not integer")?;
        refuse(below(x702, 0), at703, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k704, x705) in v.as_object().into_iter().flatten() {
        let at706 = &At::Key(at, k704);
        match k704.as_str() {
            "revision" => {
                refuse(!(is_integer(x705)), at706, "not integer")?;
                refuse(below(x705, 1), at706, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x705.is_array()), at706, "not array")?;
                for (i, x707) in x705.as_array().into_iter().flatten().enumerate() {
                    let at708 = &At::Index(at706, i);
                    refuse(!(x707.is_string()), at708, "not string")?;
                }
            }
            _ => {
                return at706.fail("unknown field");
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
    for (k709, x710) in v.as_object().into_iter().flatten() {
        let at711 = &At::Key(at, k709);
        match k709.as_str() {
            "mutation" => {
                check_node_mutation_request(x710, at711)?;
            }
            "expected_instance" => {
                check_node_instance_key(x710, at711)?;
            }
            "run" => {
                check_node_run_fence(x710, at711)?;
            }
            "restart" => {
                check_restart_application_request(x710, at711)?;
            }
            _ => {
                return at711.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k712, x713) in v.as_object().into_iter().flatten() {
        let at714 = &At::Key(at, k712);
        match k712.as_str() {
            "tenancy" => {
                check_tenancy(x713, at714)?;
            }
            "operation_id" => {
                check_operation_id(x713, at714)?;
            }
            _ => {
                return at714.fail("unknown field");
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
    for (k715, x716) in v.as_object().into_iter().flatten() {
        let at717 = &At::Key(at, k715);
        match k715.as_str() {
            "tenancy" => {
                check_tenancy(x716, at717)?;
            }
            "operation_id" => {
                check_operation_id(x716, at717)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x716)), at717, "not integer")?;
            }
            _ => {
                return at717.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k718, x719) in v.as_object().into_iter().flatten() {
        let at720 = &At::Key(at, k718);
        match k718.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x719, at720)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x719, at720).is_ok())
                    + usize::from(x719.is_null());
                refuse(
                    matched != 1,
                    at720,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at720.fail("unknown field");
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
    for (k721, x722) in v.as_object().into_iter().flatten() {
        let at723 = &At::Key(at, k721);
        match k721.as_str() {
            "restart_application" => {
                refuse(!(x722.is_boolean()), at723, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x722.is_string()), at723, "not string")?;
                refuse(!fits(&RE_5, x722), at723, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x722, at723)?;
            }
            "operation_digest" => {
                check_manifest_digest(x722, at723)?;
            }
            "tenant_id" => {
                check_tenant_id(x722, at723)?;
            }
            "tenancy" => {
                check_tenancy(x722, at723)?;
            }
            "instance_uid" => {
                refuse(!(x722.is_string()), at723, "not string")?;
                refuse(!fits(&RE_5, x722), at723, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x722, at723)?;
            }
            "resume_mode" => {
                check_resume_mode(x722, at723)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x722, at723)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x722, at723)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x722, at723)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x722, at723)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x722)), at723, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x722)), at723, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x722)), at723, "not integer")?;
                refuse(below(x722, 1), at723, "below 1")?;
            }
            "network_authority" => {
                check_node_network_authority(x722, at723)?;
            }
            "archive_target" => {
                check_archive_target(x722, at723)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x722, at723)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x722, at723)?;
            }
            "expiry" => {
                check_restore_expiry(x722, at723)?;
            }
            "activation" => {
                check_restore_activation(x722, at723)?;
            }
            _ => {
                return at723.fail("unknown field");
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
    for (k724, x725) in v.as_object().into_iter().flatten() {
        let at726 = &At::Key(at, k724);
        match k724.as_str() {
            "kind" => {
                refuse(!(x725.is_string()), at726, "not string")?;
                refuse(
                    !(matches!(x725.as_str(), Some("restore_snapshot_configured"))),
                    at726,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x725.is_string()), at726, "not string")?;
                refuse(chars_below(x725, 1), at726, "shorter than 1 characters")?;
                refuse(chars_above(x725, 256), at726, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x725, at726)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x725, at726)?;
            }
            "mounts" => {
                refuse(!(x725.is_array()), at726, "not array")?;
                refuse(items_above(x725, 64), at726, "more than 64 items")?;
                for (i, x727) in x725.as_array().into_iter().flatten().enumerate() {
                    let at728 = &At::Index(at726, i);
                    check_node_mount_declaration(x727, at728)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x725, at726)?;
            }
            _ => {
                return at726.fail("unknown field");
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
    for (k729, x730) in v.as_object().into_iter().flatten() {
        let at731 = &At::Key(at, k729);
        match k729.as_str() {
            "kind" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(
                    !(matches!(x730.as_str(), Some("restore_snapshot_registered"))),
                    at731,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x730, at731)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x730, at731)?;
            }
            "application" => {
                check_template_start(x730, at731)?;
            }
            "mounts" => {
                refuse(!(x730.is_array()), at731, "not array")?;
                refuse(items_above(x730, 64), at731, "more than 64 items")?;
                for (i, x732) in x730.as_array().into_iter().flatten().enumerate() {
                    let at733 = &At::Index(at731, i);
                    check_node_mount_declaration(x732, at733)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x730, at731)?;
            }
            _ => {
                return at731.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k734, x735) in v.as_object().into_iter().flatten() {
        let at736 = &At::Key(at, k734);
        match k734.as_str() {
            "kind" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(
                    !(matches!(x735.as_str(), Some("restore_startup_local"))),
                    at736,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_below(x735, 1), at736, "shorter than 1 characters")?;
                refuse(chars_above(x735, 256), at736, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x735, at736)?;
            }
            "warm" => {
                check_node_warm_spec(x735, at736)?;
            }
            "mounts" => {
                refuse(!(x735.is_array()), at736, "not array")?;
                refuse(items_above(x735, 64), at736, "more than 64 items")?;
                for (i, x737) in x735.as_array().into_iter().flatten().enumerate() {
                    let at738 = &At::Index(at736, i);
                    check_node_mount_declaration(x737, at738)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x735, at736)?;
            }
            "toolkit_mounts" => {
                refuse(!(x735.is_array()), at736, "not array")?;
                refuse(items_above(x735, 8), at736, "more than 8 items")?;
                for (i, x739) in x735.as_array().into_iter().flatten().enumerate() {
                    let at740 = &At::Index(at736, i);
                    check_node_toolkit_mount(x739, at740)?;
                }
            }
            "export_path" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_below(x735, 2), at736, "shorter than 2 characters")?;
                refuse(
                    chars_above(x735, 4096),
                    at736,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at736.fail("unknown field");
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
    for (k741, x742) in v.as_object().into_iter().flatten() {
        let at743 = &At::Key(at, k741);
        match k741.as_str() {
            "kind" => {
                refuse(!(x742.is_string()), at743, "not string")?;
                refuse(
                    !(matches!(x742.as_str(), Some("restore_startup_registered"))),
                    at743,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x742, at743)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x742, at743)?;
            }
            "warm" => {
                check_node_warm_spec(x742, at743)?;
            }
            "application" => {
                check_template_start(x742, at743)?;
            }
            "mounts" => {
                refuse(!(x742.is_array()), at743, "not array")?;
                refuse(items_above(x742, 64), at743, "more than 64 items")?;
                for (i, x744) in x742.as_array().into_iter().flatten().enumerate() {
                    let at745 = &At::Index(at743, i);
                    check_node_mount_declaration(x744, at745)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x742, at743)?;
            }
            "toolkit_mounts" => {
                refuse(!(x742.is_array()), at743, "not array")?;
                refuse(items_above(x742, 8), at743, "more than 8 items")?;
                for (i, x746) in x742.as_array().into_iter().flatten().enumerate() {
                    let at747 = &At::Index(at743, i);
                    check_node_toolkit_mount(x746, at747)?;
                }
            }
            "export_path" => {
                refuse(!(x742.is_string()), at743, "not string")?;
                refuse(chars_below(x742, 2), at743, "shorter than 2 characters")?;
                refuse(
                    chars_above(x742, 4096),
                    at743,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at743.fail("unknown field");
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
    for (k748, x749) in v.as_object().into_iter().flatten() {
        let at750 = &At::Key(at, k748);
        match k748.as_str() {
            "state" => {
                check_node_restore_state(x749, at750)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x749, at750).is_ok())
                    + usize::from(x749.is_null());
                refuse(
                    matched != 1,
                    at750,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at750.fail("unknown field");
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
    for (k751, x752) in v.as_object().into_iter().flatten() {
        let at753 = &At::Key(at, k751);
        match k751.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x752, at753)?;
            }
            "execution_id" => {
                check_execution_id(x752, at753)?;
            }
            "tenancy" => {
                check_tenancy(x752, at753)?;
            }
            "seq" => {
                check_node_sequence(x752, at753)?;
            }
            "resume_mode" => {
                check_resume_mode(x752, at753)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x752, at753)?;
            }
            "effective_network" => {
                check_node_effective_network(x752, at753)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x752, at753)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x752)), at753, "not integer")?;
            }
            "application_start" => {
                check_application_start(x752, at753)?;
            }
            "resources" => {
                check_resource_request(x752, at753)?;
            }
            _ => {
                return at753.fail("unknown field");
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
    for (k754, x755) in v.as_object().into_iter().flatten() {
        let at756 = &At::Key(at, k754);
        match k754.as_str() {
            "restart_application" => {
                refuse(!(x755.is_boolean()), at756, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x755.is_string()), at756, "not string")?;
                refuse(!fits(&RE_5, x755), at756, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x755, at756)?;
            }
            "operation_digest" => {
                check_manifest_digest(x755, at756)?;
            }
            "tenant_id" => {
                check_tenant_id(x755, at756)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x755, at756)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x755, at756)?;
            }
            "network_authority" => {
                check_node_network_authority(x755, at756)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x755)), at756, "not integer")?;
                refuse(below(x755, 1), at756, "below 1")?;
                refuse(above(x755, 32), at756, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x755)), at756, "not integer")?;
                refuse(below(x755, 1), at756, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x755, at756)?;
            }
            _ => {
                return at756.fail("unknown field");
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
    for (k757, x758) in v.as_object().into_iter().flatten() {
        let at759 = &At::Key(at, k757);
        match k757.as_str() {
            "mutation" => {
                check_node_mutation_request(x758, at759)?;
            }
            "execution_id" => {
                check_execution_id(x758, at759)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x758, at759)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x758, at759)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x758, at759)?;
            }
            _ => {
                return at759.fail("unknown field");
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
    for (k760, x761) in v.as_object().into_iter().flatten() {
        let at762 = &At::Key(at, k760);
        match k760.as_str() {
            "operation_id" => {
                check_operation_id(x761, at762)?;
            }
            "blocks" => {
                refuse(!(is_integer(x761)), at762, "not integer")?;
                refuse(below(x761, 0), at762, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x761)), at762, "not integer")?;
                refuse(below(x761, 1), at762, "below 1")?;
            }
            _ => {
                return at762.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k763, x764) in v.as_object().into_iter().flatten() {
        let at765 = &At::Key(at, k763);
        match k763.as_str() {
            "mutation" => {
                check_node_mutation_request(x764, at765)?;
            }
            _ => {
                return at765.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k766, x767) in v.as_object().into_iter().flatten() {
        let at768 = &At::Key(at, k766);
        match k766.as_str() {
            "tenancy" => {
                check_tenancy(x767, at768)?;
            }
            "execution_id" => {
                check_execution_id(x767, at768)?;
            }
            _ => {
                return at768.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k769, x770) in v.as_object().into_iter().flatten() {
        let at771 = &At::Key(at, k769);
        match k769.as_str() {
            "export_path" => {
                refuse(!(x770.is_string()), at771, "not string")?;
                refuse(chars_below(x770, 2), at771, "shorter than 2 characters")?;
                refuse(
                    chars_above(x770, 4096),
                    at771,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x770.is_array()), at771, "not array")?;
                refuse(items_above(x770, 16), at771, "more than 16 items")?;
                for (i, x772) in x770.as_array().into_iter().flatten().enumerate() {
                    let at773 = &At::Index(at771, i);
                    check_node_export(x772, at773)?;
                }
            }
            _ => {
                return at771.fail("unknown field");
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
    for (k774, x775) in v.as_object().into_iter().flatten() {
        let at776 = &At::Key(at, k774);
        match k774.as_str() {
            "mutation" => {
                check_node_mutation_request(x775, at776)?;
            }
            "labels" => {
                refuse(!(x775.is_object()), at776, "not object")?;
                for (k777, x778) in x775.as_object().into_iter().flatten() {
                    let at779 = &At::Key(at776, k777);
                    refuse(!(x778.is_string()), at779, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x775, at776)?;
            }
            _ => {
                return at776.fail("unknown field");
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
    for (k780, x781) in v.as_object().into_iter().flatten() {
        let at782 = &At::Key(at, k780);
        match k780.as_str() {
            "tenant_id" => {
                check_tenant_id(x781, at782)?;
            }
            "cursor" => {
                refuse(
                    !(x781.is_string() || x781.is_null()),
                    at782,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x781)), at782, "not integer")?;
                refuse(below(x781, 1), at782, "below 1")?;
                refuse(above(x781, 1000), at782, "above 1000")?;
            }
            "labels" => {
                refuse(!(x781.is_object()), at782, "not object")?;
                refuse(fields_above(x781, 16), at782, "more than 16 fields")?;
                for (k783, x784) in x781.as_object().into_iter().flatten() {
                    let at785 = &At::Key(at782, k783);
                    refuse(!(x784.is_string()), at785, "not string")?;
                }
            }
            "states" => {
                refuse(!(x781.is_array()), at782, "not array")?;
                refuse(items_above(x781, 32), at782, "more than 32 items")?;
                for (i, x786) in x781.as_array().into_iter().flatten().enumerate() {
                    let at787 = &At::Index(at782, i);
                    check_node_sandbox_lifecycle(x786, at787)?;
                }
            }
            _ => {
                return at782.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k788, x789) in v.as_object().into_iter().flatten() {
        let at790 = &At::Key(at, k788);
        match k788.as_str() {
            "sandboxes" => {
                refuse(!(x789.is_array()), at790, "not array")?;
                for (i, x791) in x789.as_array().into_iter().flatten().enumerate() {
                    let at792 = &At::Index(at790, i);
                    check_node_sandbox_record(x791, at792)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x789.is_string() || x789.is_null()),
                    at790,
                    "not string or null",
                )?;
            }
            _ => {
                return at790.fail("unknown field");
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
    for (k793, x794) in v.as_object().into_iter().flatten() {
        let at795 = &At::Key(at, k793);
        match k793.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x794, at795)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x794, at795).is_ok())
                    + usize::from(x794.is_null());
                refuse(
                    matched != 1,
                    at795,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x794, at795)?;
            }
            "template_ref" => {
                refuse(!(x794.is_string()), at795, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x794, at795)?;
            }
            "backend" => {
                check_node_backend(x794, at795)?;
            }
            "cpu_template" => {
                refuse(!(x794.is_string()), at795, "not string")?;
                refuse(chars_below(x794, 1), at795, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x794, at795)?;
            }
            "tenancy" => {
                check_tenancy(x794, at795)?;
            }
            "owner" => {
                check_node_instance_key(x794, at795)?;
            }
            "seq" => {
                check_node_sequence(x794, at795)?;
            }
            "resources" => {
                check_resource_request(x794, at795)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x794)), at795, "not integer")?;
                refuse(below(x794, 1), at795, "below 1")?;
                refuse(above(x794, 32), at795, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x794, at795)?;
            }
            "class" => {
                check_sandbox_class(x794, at795)?;
            }
            "limits" => {
                check_sandbox_limits(x794, at795)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x794, at795)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x794, at795)?;
            }
            "labels" => {
                refuse(!(x794.is_object()), at795, "not object")?;
                for (k796, x797) in x794.as_object().into_iter().flatten() {
                    let at798 = &At::Key(at795, k796);
                    refuse(!(x797.is_string()), at798, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x794, at795)?;
            }
            "effective_network" => {
                check_node_effective_network(x794, at795)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x794, at795).is_ok())
                    + usize::from(x794.is_null());
                refuse(
                    matched != 1,
                    at795,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x794, at795).is_ok())
                    + usize::from(x794.is_null());
                refuse(
                    matched != 1,
                    at795,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x794, at795).is_ok())
                    + usize::from(x794.is_null());
                refuse(
                    matched != 1,
                    at795,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x794, at795)?;
            }
            "application_start" => {
                check_application_start(x794, at795)?;
            }
            "warm_key" => {
                check_warm_key(x794, at795)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x794, at795)?;
            }
            "ended_here" => {
                refuse(!(x794.is_boolean()), at795, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x794.is_boolean()), at795, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x794.is_array()), at795, "not array")?;
                refuse(items_above(x794, 64), at795, "more than 64 items")?;
                for (i, x799) in x794.as_array().into_iter().flatten().enumerate() {
                    let at800 = &At::Index(at795, i);
                    check_node_mount_declaration(x799, at800)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x794, at795)?;
            }
            "toolkit_mounts" => {
                refuse(!(x794.is_array()), at795, "not array")?;
                refuse(items_above(x794, 8), at795, "more than 8 items")?;
                for (i, x801) in x794.as_array().into_iter().flatten().enumerate() {
                    let at802 = &At::Index(at795, i);
                    check_node_toolkit_mount(x801, at802)?;
                }
            }
            "export_path" => {
                refuse(!(x794.is_string()), at795, "not string")?;
                refuse(chars_below(x794, 2), at795, "shorter than 2 characters")?;
                refuse(
                    chars_above(x794, 4096),
                    at795,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x794.is_array()), at795, "not array")?;
                refuse(items_above(x794, 16), at795, "more than 16 items")?;
                for (i, x803) in x794.as_array().into_iter().flatten().enumerate() {
                    let at804 = &At::Index(at795, i);
                    check_node_export(x803, at804)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x794, at795)?;
            }
            "created_at" => {
                refuse(!(is_integer(x794)), at795, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x794)), at795, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x794)), at795, "not integer")?;
            }
            _ => {
                return at795.fail("unknown field");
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
    for (k805, x806) in v.as_object().into_iter().flatten() {
        let at807 = &At::Key(at, k805);
        match k805.as_str() {
            "restart_application" => {
                refuse(!(x806.is_boolean()), at807, "not boolean")?;
            }
            "env" => {
                refuse(!(x806.is_object()), at807, "not object")?;
                refuse(fields_above(x806, 128), at807, "more than 128 fields")?;
                for (k808, x809) in x806.as_object().into_iter().flatten() {
                    let at810 = &At::Key(at807, k808);
                    refuse(!(x809.is_string()), at810, "not string")?;
                    refuse(
                        chars_above(x809, 32768),
                        at810,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x806)), at807, "not integer")?;
                refuse(below(x806, 1), at807, "below 1")?;
            }
            "request_id" => {
                refuse(!(x806.is_string()), at807, "not string")?;
                refuse(!fits(&RE_5, x806), at807, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x806, at807)?;
            }
            "operation_id" => {
                check_operation_id(x806, at807)?;
            }
            "tenant_id" => {
                check_tenant_id(x806, at807)?;
            }
            "key" => {
                check_warm_key(x806, at807)?;
            }
            "resources" => {
                check_resource_request(x806, at807)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x806, at807)?;
            }
            "network" => {
                check_node_network_input(x806, at807)?;
            }
            "labels" => {
                refuse(!(x806.is_object()), at807, "not object")?;
                for (k811, x812) in x806.as_object().into_iter().flatten() {
                    let at813 = &At::Key(at807, k811);
                    refuse(!(x812.is_string()), at813, "not string")?;
                }
            }
            "source_policy" => {
                let matched = usize::from(check_source_policy(x806, at807).is_ok())
                    + usize::from(x806.is_null());
                refuse(
                    matched != 1,
                    at807,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x806, at807)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x806, at807)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x806, at807)?;
            }
            "mounts" => {
                refuse(!(x806.is_array()), at807, "not array")?;
                refuse(items_above(x806, 16), at807, "more than 16 items")?;
                for (i, x814) in x806.as_array().into_iter().flatten().enumerate() {
                    let at815 = &At::Index(at807, i);
                    check_node_mount_declaration(x814, at815)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x806, at807)?;
            }
            "toolkit_mounts" => {
                refuse(!(x806.is_array()), at807, "not array")?;
                refuse(items_above(x806, 8), at807, "more than 8 items")?;
                for (i, x816) in x806.as_array().into_iter().flatten().enumerate() {
                    let at817 = &At::Index(at807, i);
                    check_node_toolkit_mount(x816, at817)?;
                }
            }
            "export_path" => {
                refuse(!(x806.is_string()), at807, "not string")?;
                refuse(chars_below(x806, 2), at807, "shorter than 2 characters")?;
                refuse(
                    chars_above(x806, 4096),
                    at807,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at807.fail("unknown field");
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
    for (k818, x819) in v.as_object().into_iter().flatten() {
        let at820 = &At::Key(at, k818);
        match k818.as_str() {
            "outcome" => {
                check_node_take_outcome(x819, at820)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x819, at820).is_ok())
                    + usize::from(x819.is_null());
                refuse(
                    matched != 1,
                    at820,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x819, at820).is_ok())
                    + usize::from(x819.is_null());
                refuse(
                    matched != 1,
                    at820,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at820.fail("unknown field");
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
    for (k821, x822) in v.as_object().into_iter().flatten() {
        let at823 = &At::Key(at, k821);
        match k821.as_str() {
            "mutation" => {
                check_node_mutation_request(x822, at823)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x822, at823)?;
            }
            "workload" => {
                check_node_workload(x822, at823)?;
            }
            "resources" => {
                check_resource_request(x822, at823)?;
            }
            "artifact_id" => {
                check_artifact_id(x822, at823)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x822, at823).is_ok())
                    + usize::from(x822.is_null());
                refuse(
                    matched != 1,
                    at823,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x822, at823)?;
            }
            "hydrate" => {
                refuse(!(x822.is_boolean()), at823, "not boolean")?;
            }
            _ => {
                return at823.fail("unknown field");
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
    for (k824, x825) in v.as_object().into_iter().flatten() {
        let at826 = &At::Key(at, k824);
        match k824.as_str() {
            "mutation" => {
                check_node_mutation_request(x825, at826)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x825, at826)?;
            }
            "object_compression" => {
                check_object_compression(x825, at826)?;
            }
            "origin" => {
                refuse(!(x825.is_string()), at826, "not string")?;
                refuse(chars_below(x825, 1), at826, "shorter than 1 characters")?;
                refuse(chars_above(x825, 128), at826, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x825, at826)?;
            }
            "startup" => {
                check_node_publish_startup(x825, at826)?;
            }
            "drop_page_cache" => {
                refuse(!(x825.is_boolean()), at826, "not boolean")?;
            }
            _ => {
                return at826.fail("unknown field");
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
    for (k827, x828) in v.as_object().into_iter().flatten() {
        let at829 = &At::Key(at, k827);
        match k827.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x828, at829)?;
            }
            "manifest" => {
                refuse(!(x828.is_object()), at829, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x828.is_array()), at829, "not array")?;
                refuse(items_above(x828, 5), at829, "more than 5 items")?;
                for (i, x830) in x828.as_array().into_iter().flatten().enumerate() {
                    let at831 = &At::Index(at829, i);
                    refuse(!(x830.is_object()), at831, "not object")?;
                }
            }
            "images" => {
                refuse(!(x828.is_array()), at829, "not array")?;
                refuse(items_below(x828, 1), at829, "fewer than 1 items")?;
                refuse(items_above(x828, 6), at829, "more than 6 items")?;
                for (i, x832) in x828.as_array().into_iter().flatten().enumerate() {
                    let at833 = &At::Index(at829, i);
                    check_published_image(x832, at833)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x828.is_string()), at829, "not string")?;
                refuse(
                    !fits(&RE_3, x828),
                    at829,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x828.is_array()), at829, "not array")?;
                refuse(items_above(x828, 4096), at829, "more than 4096 items")?;
                for (i, x834) in x828.as_array().into_iter().flatten().enumerate() {
                    let at835 = &At::Index(at829, i);
                    check_object_copy_ref(x834, at835)?;
                }
            }
            "durable_location" => {
                refuse(!(x828.is_string()), at829, "not string")?;
                refuse(chars_below(x828, 1), at829, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x828)), at829, "not integer")?;
                refuse(below(x828, 0), at829, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x828, at829)?;
            }
            _ => {
                return at829.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k836, x837) in v.as_object().into_iter().flatten() {
        let at838 = &At::Key(at, k836);
        match k836.as_str() {
            "operation_id" => {
                check_operation_id(x837, at838)?;
            }
            "state" => {
                check_node_toolkit_build_state(x837, at838)?;
            }
            "digest" => {
                check_node_image_digest(x837, at838)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
                refuse(below(x837, 1), at838, "below 1")?;
            }
            "origin" => {
                refuse(!(x837.is_string()), at838, "not string")?;
                refuse(chars_below(x837, 1), at838, "shorter than 1 characters")?;
                refuse(chars_above(x837, 256), at838, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x837.is_string()), at838, "not string")?;
                refuse(
                    chars_above(x837, 4096),
                    at838,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at838.fail("unknown field");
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
    for (k839, x840) in v.as_object().into_iter().flatten() {
        let at841 = &At::Key(at, k839);
        match k839.as_str() {
            "operation_id" => {
                check_operation_id(x840, at841)?;
            }
            "toolkit" => {
                check_artifact_id(x840, at841)?;
            }
            "tenant_id" => {
                check_tenant_id(x840, at841)?;
            }
            "source" => {
                check_node_toolkit_source(x840, at841)?;
            }
            "format" => {
                check_node_toolkit_format(x840, at841)?;
            }
            "extract" => {
                refuse(!(x840.is_boolean()), at841, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x840, at841)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x840)), at841, "not integer")?;
                refuse(below(x840, 4096), at841, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x840)), at841, "not integer")?;
                refuse(below(x840, 0), at841, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x840.is_array()), at841, "not array")?;
                refuse(items_above(x840, 256), at841, "more than 256 items")?;
                for (i, x842) in x840.as_array().into_iter().flatten().enumerate() {
                    let at843 = &At::Index(at841, i);
                    refuse(!(x842.is_string()), at843, "not string")?;
                    refuse(chars_below(x842, 1), at843, "shorter than 1 characters")?;
                    refuse(chars_above(x842, 253), at843, "longer than 253 characters")?;
                }
            }
            _ => {
                return at841.fail("unknown field");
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
    for (k844, x845) in v.as_object().into_iter().flatten() {
        let at846 = &At::Key(at, k844);
        match k844.as_str() {
            "toolkit" => {
                check_artifact_id(x845, at846)?;
            }
            "digest" => {
                check_node_image_digest(x845, at846)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x845)), at846, "not integer")?;
                refuse(below(x845, 1), at846, "below 1")?;
            }
            "path" => {
                refuse(!(x845.is_string()), at846, "not string")?;
                refuse(chars_below(x845, 2), at846, "shorter than 2 characters")?;
                refuse(
                    chars_above(x845, 4096),
                    at846,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x845, at846)?;
            }
            "index" => {
                refuse(!(is_integer(x845)), at846, "not integer")?;
                refuse(below(x845, 0), at846, "below 0")?;
                refuse(above(x845, 23), at846, "above 23")?;
            }
            "copy" => {
                refuse(!(x845.is_string()), at846, "not string")?;
                refuse(!fits(&RE_5, x845), at846, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at846.fail("unknown field");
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
    for (k847, x848) in v.as_object().into_iter().flatten() {
        let at849 = &At::Key(at, k847);
        match k847.as_str() {
            "uid" => {
                refuse(!(is_integer(x848)), at849, "not integer")?;
                refuse(below(x848, 0), at849, "below 0")?;
                refuse(above(x848, 4294967294), at849, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x848)), at849, "not integer")?;
                refuse(below(x848, 0), at849, "below 0")?;
                refuse(above(x848, 4294967294), at849, "above 4294967294")?;
            }
            _ => {
                return at849.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k850, x851) in v.as_object().into_iter().flatten() {
        let at852 = &At::Key(at, k850);
        match k850.as_str() {
            "url" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(chars_below(x851, 8), at852, "shorter than 8 characters")?;
                refuse(
                    chars_above(x851, 4096),
                    at852,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(chars_below(x851, 8), at852, "shorter than 8 characters")?;
                refuse(
                    chars_above(x851, 1024),
                    at852,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(chars_below(x851, 1), at852, "shorter than 1 characters")?;
                refuse(chars_above(x851, 64), at852, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(chars_below(x851, 1), at852, "shorter than 1 characters")?;
                refuse(chars_above(x851, 256), at852, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(chars_below(x851, 1), at852, "shorter than 1 characters")?;
                refuse(
                    chars_above(x851, 1024),
                    at852,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x851.is_string()), at852, "not string")?;
                refuse(chars_below(x851, 1), at852, "shorter than 1 characters")?;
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
    for (k853, x854) in v.as_object().into_iter().flatten() {
        let at855 = &At::Key(at, k853);
        match k853.as_str() {
            "mutation" => {
                check_node_mutation_request(x854, at855)?;
            }
            "expected_instance" => {
                check_node_instance_key(x854, at855)?;
            }
            "run" => {
                check_node_run_fence(x854, at855)?;
            }
            "update" => {
                check_update_environment_request(x854, at855)?;
            }
            _ => {
                return at855.fail("unknown field");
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
    for (k856, x857) in v.as_object().into_iter().flatten() {
        let at858 = &At::Key(at, k856);
        match k856.as_str() {
            "mutation" => {
                check_node_mutation_request(x857, at858)?;
            }
            "expected_instance" => {
                check_node_instance_key(x857, at858)?;
            }
            "run" => {
                check_node_run_fence(x857, at858)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x857)), at858, "not integer")?;
                refuse(below(x857, 1), at858, "below 1")?;
            }
            "network" => {
                check_node_network_input(x857, at858)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x857)), at858, "not integer")?;
                refuse(below(x857, 1), at858, "below 1")?;
                refuse(above(x857, 30000), at858, "above 30000")?;
            }
            _ => {
                return at858.fail("unknown field");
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
    for (k859, x860) in v.as_object().into_iter().flatten() {
        let at861 = &At::Key(at, k859);
        match k859.as_str() {
            "tenant_id" => {
                check_tenant_id(x860, at861)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x860, at861)?;
            }
            _ => {
                return at861.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k862, x863) in v.as_object().into_iter().flatten() {
        let at864 = &At::Key(at, k862);
        match k862.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x863, at864)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x863, at864).is_ok())
                    + usize::from(x863.is_null());
                refuse(
                    matched != 1,
                    at864,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at864.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k865, x866) in v.as_object().into_iter().flatten() {
        let at867 = &At::Key(at, k865);
        match k865.as_str() {
            "tenant_id" => {
                check_tenant_id(x866, at867)?;
            }
            "key" => {
                check_warm_key(x866, at867)?;
            }
            _ => {
                return at867.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k868, x869) in v.as_object().into_iter().flatten() {
        let at870 = &At::Key(at, k868);
        match k868.as_str() {
            "sandboxes" => {
                refuse(!(x869.is_array()), at870, "not array")?;
                refuse(items_above(x869, 1024), at870, "more than 1024 items")?;
                for (i, x871) in x869.as_array().into_iter().flatten().enumerate() {
                    let at872 = &At::Index(at870, i);
                    check_node_warm_listed(x871, at872)?;
                }
            }
            "truncated" => {
                refuse(!(x869.is_boolean()), at870, "not boolean")?;
            }
            _ => {
                return at870.fail("unknown field");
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
    for (k873, x874) in v.as_object().into_iter().flatten() {
        let at875 = &At::Key(at, k873);
        match k873.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x874, at875)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x874)), at875, "not integer")?;
                refuse(below(x874, 0), at875, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x874.is_boolean()), at875, "not boolean")?;
            }
            _ => {
                return at875.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k876, x877) in v.as_object().into_iter().flatten() {
        let at878 = &At::Key(at, k876);
        match k876.as_str() {
            "key" => {
                check_warm_key(x877, at878)?;
            }
            "frozen" => {
                refuse(!(x877.is_boolean()), at878, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x877.is_boolean()), at878, "not boolean")?;
            }
            _ => {
                return at878.fail("unknown field");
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
    for (k879, x880) in v.as_object().into_iter().flatten() {
        let at881 = &At::Key(at, k879);
        match k879.as_str() {
            "requested_after" => {
                refuse(!(is_integer(x880)), at881, "not integer")?;
                refuse(below(x880, 0), at881, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x880)), at881, "not integer")?;
                refuse(below(x880, 0), at881, "below 0")?;
            }
            "events" => {
                refuse(!(x880.is_array()), at881, "not array")?;
                for (i, x882) in x880.as_array().into_iter().flatten().enumerate() {
                    let at883 = &At::Index(at881, i);
                    check_node_watch_event(x882, at883)?;
                }
            }
            _ => {
                return at881.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k884, x885) in v.as_object().into_iter().flatten() {
        let at886 = &At::Key(at, k884);
        match k884.as_str() {
            "revision" => {
                refuse(!(is_integer(x885)), at886, "not integer")?;
                refuse(below(x885, 1), at886, "below 1")?;
            }
            "node" => {
                check_node_record(x885, at886)?;
            }
            _ => {
                return at886.fail("unknown field");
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
    for (k887, x888) in v.as_object().into_iter().flatten() {
        let at889 = &At::Key(at, k887);
        match k887.as_str() {
            "restart_application" => {
                refuse(!(x888.is_boolean()), at889, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x888, at889)?;
            }
            "start" => {
                check_node_start(x888, at889)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x888)), at889, "not integer")?;
                refuse(below(x888, 1), at889, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x888, at889)?;
            }
            "network" => {
                check_node_network_input(x888, at889)?;
            }
            "labels" => {
                refuse(!(x888.is_object()), at889, "not object")?;
                for (k890, x891) in x888.as_object().into_iter().flatten() {
                    let at892 = &At::Key(at889, k890);
                    refuse(!(x891.is_string()), at892, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x888, at889)?;
            }
            "limits" => {
                check_sandbox_limits(x888, at889)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x888, at889)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x888, at889)?;
            }
            "remote_memory" => {
                refuse(!(x888.is_array()), at889, "not array")?;
                refuse(items_above(x888, 1), at889, "more than 1 items")?;
                refuse(!unique(x888), at889, "items repeat")?;
                for (i, x893) in x888.as_array().into_iter().flatten().enumerate() {
                    let at894 = &At::Index(at889, i);
                    check_remote_memory_backend(x893, at894)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x888, at889)?;
            }
            "archive_target" => {
                check_archive_target(x888, at889)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x888)), at889, "not integer")?;
                refuse(below(x888, 1), at889, "below 1")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x888, at889)?;
            }
            "env" => {
                refuse(!(x888.is_object()), at889, "not object")?;
                refuse(fields_above(x888, 128), at889, "more than 128 fields")?;
                for (k895, x896) in x888.as_object().into_iter().flatten() {
                    let at897 = &At::Key(at889, k895);
                    refuse(!(x896.is_string()), at897, "not string")?;
                    refuse(
                        chars_above(x896, 32768),
                        at897,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at889.fail("unknown field");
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
    for (k898, x899) in v.as_object().into_iter().flatten() {
        let at900 = &At::Key(at, k898);
        match k898.as_str() {
            "name" => {
                check_origin_object_name(x899, at900)?;
            }
            "copy" => {
                refuse(!(x899.is_string()), at900, "not string")?;
                refuse(!fits(&RE_5, x899), at900, "does not match ^[0-9a-f]{32}$")?;
            }
            "new" => {
                refuse(!(x899.is_boolean()), at900, "not boolean")?;
            }
            _ => {
                return at900.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k901, x902) in v.as_object().into_iter().flatten() {
        let at903 = &At::Key(at, k901);
        match k901.as_str() {
            "reached" => {
                refuse(!(x902.is_array()), at903, "not array")?;
                for (i, x904) in x902.as_array().into_iter().flatten().enumerate() {
                    let at905 = &At::Index(at903, i);
                    check_origin_object_key(x904, at905)?;
                }
            }
            _ => {
                return at903.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k906, x907) in v.as_object().into_iter().flatten() {
        let at908 = &At::Key(at, k906);
        match k906.as_str() {
            "keys" => {
                refuse(!(x907.is_array()), at908, "not array")?;
                refuse(items_above(x907, 1000), at908, "more than 1000 items")?;
                for (i, x909) in x907.as_array().into_iter().flatten().enumerate() {
                    let at910 = &At::Index(at908, i);
                    check_origin_object_key(x909, at910)?;
                }
            }
            _ => {
                return at908.fail("unknown field");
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
    for (k911, x912) in v.as_object().into_iter().flatten() {
        let at913 = &At::Key(at, k911);
        match k911.as_str() {
            "operation_id" => {
                check_operation_id(x912, at913)?;
            }
            "tenant_id" => {
                check_tenant_id(x912, at913)?;
            }
            "idempotency_key" => {
                refuse(!(x912.is_string()), at913, "not string")?;
                refuse(chars_below(x912, 1), at913, "shorter than 1 characters")?;
                refuse(chars_above(x912, 256), at913, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x912, at913)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x912, at913).is_ok())
                    + usize::from(x912.is_null());
                refuse(
                    matched != 1,
                    at913,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x912, at913)?;
            }
            "requested_completion" => {
                check_requested_completion(x912, at913)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x912, at913).is_ok())
                    + usize::from(x912.is_null());
                refuse(
                    matched != 1,
                    at913,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x912, at913).is_ok())
                    + usize::from(x912.is_null());
                refuse(
                    matched != 1,
                    at913,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x912.is_array()), at913, "not array")?;
                for (i, x914) in x912.as_array().into_iter().flatten().enumerate() {
                    let at915 = &At::Index(at913, i);
                    check_internal_operation_child(x914, at915)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x912)), at913, "not integer")?;
            }
            _ => {
                return at913.fail("unknown field");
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
    for (k916, x917) in v.as_object().into_iter().flatten() {
        let at918 = &At::Key(at, k916);
        match k916.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x917)), at918, "not integer")?;
                refuse(below(x917, 1), at918, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x917, at918)?;
            }
            _ => {
                return at918.fail("unknown field");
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
    for (k919, x920) in v.as_object().into_iter().flatten() {
        let at921 = &At::Key(at, k919);
        match k919.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x920)), at921, "not integer")?;
                refuse(below(x920, 0), at921, "below 0")?;
            }
            "events" => {
                refuse(!(x920.is_array()), at921, "not array")?;
                for (i, x922) in x920.as_array().into_iter().flatten().enumerate() {
                    let at923 = &At::Index(at921, i);
                    check_operation_event(x922, at923)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x920) || x920.is_null()),
                    at921,
                    "not integer or null",
                )?;
            }
            _ => {
                return at921.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k924, x925) in v.as_object().into_iter().flatten() {
        let at926 = &At::Key(at, k924);
        match k924.as_str() {
            "error" => {
                check_internal_error(x925, at926)?;
            }
            _ => {
                return at926.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_5, v), at, "does not match ^[0-9a-f]{32}$")?;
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
    for (k927, x928) in v.as_object().into_iter().flatten() {
        let at929 = &At::Key(at, k927);
        match k927.as_str() {
            "operation_id" => {
                check_operation_id(x928, at929)?;
            }
            "holder" => {
                refuse(!(x928.is_string()), at929, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x928)), at929, "not integer")?;
                refuse(below(x928, 1), at929, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x928)), at929, "not integer")?;
            }
            _ => {
                return at929.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k930, x931) in v.as_object().into_iter().flatten() {
        let at932 = &At::Key(at, k930);
        match k930.as_str() {
            "holder" => {
                refuse(!(x931.is_string()), at932, "not string")?;
                refuse(chars_below(x931, 1), at932, "shorter than 1 characters")?;
                refuse(chars_above(x931, 256), at932, "longer than 256 characters")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x931)), at932, "not integer")?;
                refuse(below(x931, 1), at932, "below 1")?;
                refuse(above(x931, 3600), at932, "above 3600")?;
            }
            _ => {
                return at932.fail("unknown field");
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
    for (k933, x934) in v.as_object().into_iter().flatten() {
        let at935 = &At::Key(at, k933);
        match k933.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x934)), at935, "not integer")?;
                refuse(below(x934, 1), at935, "below 1")?;
            }
            "holder" => {
                refuse(!(x934.is_string()), at935, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x934)), at935, "not integer")?;
                refuse(below(x934, 1), at935, "below 1")?;
            }
            "status" => {
                check_operation_status(x934, at935)?;
            }
            "phase" => {
                check_operation_phase(x934, at935)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x934, at935).is_ok())
                    + usize::from(x934.is_null());
                refuse(
                    matched != 1,
                    at935,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x934, at935).is_ok())
                    + usize::from(x934.is_null());
                refuse(
                    matched != 1,
                    at935,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x934.is_array()), at935, "not array")?;
                for (i, x936) in x934.as_array().into_iter().flatten().enumerate() {
                    let at937 = &At::Index(at935, i);
                    check_internal_operation_child(x936, at937)?;
                }
            }
            "result" => {
                refuse(
                    !(x934.is_object() || x934.is_null()),
                    at935,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x934, at935).is_ok())
                    + usize::from(x934.is_null());
                refuse(
                    matched != 1,
                    at935,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at935.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k938, x939) in v.as_object().into_iter().flatten() {
        let at940 = &At::Key(at, k938);
        match k938.as_str() {
            "copies" => {
                refuse(!(x939.is_array()), at940, "not array")?;
                for (i, x941) in x939.as_array().into_iter().flatten().enumerate() {
                    let at942 = &At::Index(at940, i);
                    check_origin_copies_answer_copies_item(x941, at942)?;
                }
            }
            _ => {
                return at940.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k943, x944) in v.as_object().into_iter().flatten() {
        let at945 = &At::Key(at, k943);
        match k943.as_str() {
            "name" => {
                refuse(!(x944.is_string()), at945, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x944.is_string() || x944.is_null()),
                    at945,
                    "not string or null",
                )?;
            }
            _ => {
                return at945.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k946, x947) in v.as_object().into_iter().flatten() {
        let at948 = &At::Key(at, k946);
        match k946.as_str() {
            "names" => {
                refuse(!(x947.is_array()), at948, "not array")?;
                refuse(items_below(x947, 1), at948, "fewer than 1 items")?;
                refuse(items_above(x947, 4096), at948, "more than 4096 items")?;
                refuse(!unique(x947), at948, "items repeat")?;
                for (i, x949) in x947.as_array().into_iter().flatten().enumerate() {
                    let at950 = &At::Index(at948, i);
                    refuse(!(x949.is_string()), at950, "not string")?;
                    refuse(chars_below(x949, 1), at950, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at948.fail("unknown field");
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
    for (k951, x952) in v.as_object().into_iter().flatten() {
        let at953 = &At::Key(at, k951);
        match k951.as_str() {
            "root" => {
                check_blob_digest(x952, at953)?;
            }
            "holders" => {
                refuse(!(x952.is_array()), at953, "not array")?;
                refuse(items_below(x952, 1), at953, "fewer than 1 items")?;
                refuse(items_above(x952, 16), at953, "more than 16 items")?;
                refuse(!unique(x952), at953, "items repeat")?;
                for (i, x954) in x952.as_array().into_iter().flatten().enumerate() {
                    let at955 = &At::Index(at953, i);
                    check_node_instance_key(x954, at955)?;
                }
            }
            _ => {
                return at953.fail("unknown field");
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
    for (k956, x957) in v.as_object().into_iter().flatten() {
        let at958 = &At::Key(at, k956);
        match k956.as_str() {
            "instance" => {
                check_node_instance_key(x957, at958)?;
            }
            "endpoint_id" => {
                refuse(!(x957.is_string()), at958, "not string")?;
                refuse(chars_below(x957, 1), at958, "shorter than 1 characters")?;
                refuse(chars_above(x957, 256), at958, "longer than 256 characters")?;
            }
            "direct_addresses" => {
                refuse(!(x957.is_array()), at958, "not array")?;
                refuse(items_above(x957, 32), at958, "more than 32 items")?;
                for (i, x959) in x957.as_array().into_iter().flatten().enumerate() {
                    let at960 = &At::Index(at958, i);
                    refuse(!(x959.is_string()), at960, "not string")?;
                }
            }
            _ => {
                return at958.fail("unknown field");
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
    for (k961, x962) in v.as_object().into_iter().flatten() {
        let at963 = &At::Key(at, k961);
        match k961.as_str() {
            "kind" => {
                refuse(!(x962.is_string()), at963, "not string")?;
                refuse(
                    !(matches!(x962.as_str(), Some("pending"))),
                    at963,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x962, at963)?;
            }
            "tenancy" => {
                check_tenancy(x962, at963)?;
            }
            "operation_id" => {
                check_operation_id(x962, at963)?;
            }
            _ => {
                return at963.fail("unknown field");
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
    for (k964, x965) in v.as_object().into_iter().flatten() {
        let at966 = &At::Key(at, k964);
        match k964.as_str() {
            "artifact_id" => {
                check_artifact_id(x965, at966)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x965, at966)?;
            }
            "source" => {
                check_node_instance_key(x965, at966)?;
            }
            "resume_mode" => {
                check_resume_mode(x965, at966)?;
            }
            "operation_id" => {
                check_operation_id(x965, at966)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x965)), at966, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x965)), at966, "not integer")?;
            }
            _ => {
                return at966.fail("unknown field");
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
    for (k967, x968) in v.as_object().into_iter().flatten() {
        let at969 = &At::Key(at, k967);
        match k967.as_str() {
            "role" => {
                check_published_image_role(x968, at969)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x968, at969)?;
            }
            "filesystem" => {
                check_template_filesystem(x968, at969)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x968, at969).is_ok())
                    + usize::from(x968.is_null());
                refuse(
                    matched != 1,
                    at969,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at969.fail("unknown field");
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
    for (k970, x971) in v.as_object().into_iter().flatten() {
        let at972 = &At::Key(at, k970);
        match k970.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x971, at972)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x971, at972)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x971)), at972, "not integer")?;
                refuse(below(x971, 1), at972, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x971)), at972, "not integer")?;
                refuse(below(x971, 128), at972, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x971, at972)?;
            }
            _ => {
                return at972.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k973, x974) in v.as_object().into_iter().flatten() {
        let at975 = &At::Key(at, k973);
        match k973.as_str() {
            "digest" => {
                check_node_image_digest(x974, at975)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x974)), at975, "not integer")?;
                refuse(below(x974, 1), at975, "below 1")?;
            }
            "copy" => {
                refuse(!(x974.is_string()), at975, "not string")?;
                refuse(!fits(&RE_5, x974), at975, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at975.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k976, x977) in v.as_object().into_iter().flatten() {
        let at978 = &At::Key(at, k976);
        match k976.as_str() {
            "toolkits" => {
                refuse(!(x977.is_array()), at978, "not array")?;
                for (i, x979) in x977.as_array().into_iter().flatten().enumerate() {
                    let at980 = &At::Index(at978, i);
                    check_pushed_toolkit(x979, at980)?;
                }
            }
            _ => {
                return at978.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x981) in v.as_array().into_iter().flatten().enumerate() {
        let at982 = &At::Index(at, i);
        check_remote_memory_backend(x981, at982)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x983) in v.as_array().into_iter().flatten().enumerate() {
        let at984 = &At::Index(at, i);
        check_rootfs_realization(x983, at984)?;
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
    for (k985, x986) in v.as_object().into_iter().flatten() {
        let at987 = &At::Key(at, k985);
        match k985.as_str() {
            "publication_root" => {
                refuse(!(x986.is_boolean()), at987, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x986.is_boolean()), at987, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x986.is_string()), at987, "not string")?;
                refuse(!fits(&RE_1, x986), at987, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x986.is_array()), at987, "not array")?;
                refuse(items_above(x986, 8), at987, "more than 8 items")?;
                for (i, x988) in x986.as_array().into_iter().flatten().enumerate() {
                    let at989 = &At::Index(at987, i);
                    check_range_provider_hint(x988, at989)?;
                }
            }
            "partial" => {
                refuse(!(x986.is_boolean()), at987, "not boolean")?;
                refuse(!(x986.as_bool() == Some(true)), at987, "not true")?;
            }
            _ => {
                return at987.fail("unknown field");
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
    for (k990, x991) in v.as_object().into_iter().flatten() {
        let at992 = &At::Key(at, k990);
        match k990.as_str() {
            "publication_root" => {
                refuse(!(x991.is_boolean()), at992, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x991.is_boolean()), at992, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x991, at992).is_ok())
                    + usize::from(x991.is_null());
                refuse(
                    matched != 1,
                    at992,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x991.is_string()), at992, "not string")?;
                refuse(!fits(&RE_1, x991), at992, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched =
                    usize::from(check_tenant_id(x991, at992).is_ok()) + usize::from(x991.is_null());
                refuse(
                    matched != 1,
                    at992,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x991.is_string()), at992, "not string")?;
                refuse(chars_below(x991, 1), at992, "shorter than 1 characters")?;
                refuse(chars_above(x991, 240), at992, "longer than 240 characters")?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x991, at992).is_ok())
                    + usize::from(x991.is_null());
                refuse(
                    matched != 1,
                    at992,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at992.fail("unknown field");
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
    for (k993, x994) in v.as_object().into_iter().flatten() {
        let at995 = &At::Key(at, k993);
        match k993.as_str() {
            "consumer_endpoint" => {
                refuse(!(x994.is_string()), at995, "not string")?;
                refuse(chars_below(x994, 1), at995, "shorter than 1 characters")?;
                refuse(chars_above(x994, 256), at995, "longer than 256 characters")?;
            }
            "member_cursor" => {
                refuse(
                    !(x994.is_string() || x994.is_null()),
                    at995,
                    "not string or null",
                )?;
                refuse(chars_above(x994, 256), at995, "longer than 256 characters")?;
            }
            "interests" => {
                refuse(!(x994.is_array()), at995, "not array")?;
                refuse(items_above(x994, 64), at995, "more than 64 items")?;
                for (i, x996) in x994.as_array().into_iter().flatten().enumerate() {
                    let at997 = &At::Index(at995, i);
                    check_range_discovery_interest(x996, at997)?;
                }
            }
            _ => {
                return at995.fail("unknown field");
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
    for (k998, x999) in v.as_object().into_iter().flatten() {
        let at1000 = &At::Key(at, k998);
        match k998.as_str() {
            "members" => {
                refuse(!(x999.is_array()), at1000, "not array")?;
                refuse(items_above(x999, 256), at1000, "more than 256 items")?;
                for (i, x1001) in x999.as_array().into_iter().flatten().enumerate() {
                    let at1002 = &At::Index(at1000, i);
                    check_range_peer_member(x1001, at1002)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x999.is_string() || x999.is_null()),
                    at1000,
                    "not string or null",
                )?;
                refuse(chars_above(x999, 256), at1000, "longer than 256 characters")?;
            }
            "interests" => {
                refuse(!(x999.is_array()), at1000, "not array")?;
                refuse(items_above(x999, 64), at1000, "more than 64 items")?;
                for (i, x1003) in x999.as_array().into_iter().flatten().enumerate() {
                    let at1004 = &At::Index(at1000, i);
                    check_range_discovery_coverage(x1003, at1004)?;
                }
            }
            _ => {
                return at1000.fail("unknown field");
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
    for (k1005, x1006) in v.as_object().into_iter().flatten() {
        let at1007 = &At::Key(at, k1005);
        match k1005.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1006, at1007)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1006)), at1007, "not integer")?;
                refuse(below(x1006, 0), at1007, "below 0")?;
            }
            _ => {
                return at1007.fail("unknown field");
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
    for (k1008, x1009) in v.as_object().into_iter().flatten() {
        let at1010 = &At::Key(at, k1008);
        match k1008.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1009, at1010)?;
            }
            "direct_addresses" => {
                refuse(!(x1009.is_array()), at1010, "not array")?;
                refuse(items_above(x1009, 32), at1010, "more than 32 items")?;
                for (i, x1011) in x1009.as_array().into_iter().flatten().enumerate() {
                    let at1012 = &At::Index(at1010, i);
                    refuse(!(x1011.is_string()), at1012, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1009.is_string()), at1010, "not string")?;
                refuse(
                    !fits(&RE_18, x1009),
                    at1010,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1009.is_string()), at1010, "not string")?;
                refuse(
                    !fits(&RE_18, x1009),
                    at1010,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1009)), at1010, "not integer")?;
                refuse(below(x1009, 0), at1010, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1009)), at1010, "not integer")?;
                refuse(below(x1009, 0), at1010, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1009)), at1010, "not integer")?;
                refuse(below(x1009, 0), at1010, "below 0")?;
            }
            _ => {
                return at1010.fail("unknown field");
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
    for (k1013, x1014) in v.as_object().into_iter().flatten() {
        let at1015 = &At::Key(at, k1013);
        match k1013.as_str() {
            "artifact_id" => {
                check_artifact_id(x1014, at1015)?;
            }
            "kind" => {
                check_artifact_kind(x1014, at1015)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1014, at1015)?;
            }
            "tenant_id" => {
                check_tenant_id(x1014, at1015)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1014.is_string()), at1015, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1014.is_string()), at1015, "not string")?;
                refuse(chars_below(x1014, 1), at1015, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1014, at1015)?;
            }
            "agent_wire" => {
                check_agent_wire(x1014, at1015)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1014, at1015).is_ok())
                    + usize::from(x1014.is_null());
                refuse(
                    matched != 1,
                    at1015,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1014, at1015)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1014) || x1014.is_null()),
                    at1015,
                    "not integer or null",
                )?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1014) || x1014.is_null()),
                    at1015,
                    "not integer or null",
                )?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1014) || x1014.is_null()),
                    at1015,
                    "not integer or null",
                )?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1014)), at1015, "not integer")?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1014.is_string()), at1015, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1014)), at1015, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1014, at1015).is_ok())
                    + usize::from(x1014.is_null());
                refuse(
                    matched != 1,
                    at1015,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1014, at1015).is_ok())
                    + usize::from(x1014.is_null());
                refuse(
                    matched != 1,
                    at1015,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1014.is_array()), at1015, "not array")?;
                refuse(items_above(x1014, 8), at1015, "more than 8 items")?;
                for (i, x1016) in x1014.as_array().into_iter().flatten().enumerate() {
                    let at1017 = &At::Index(at1015, i);
                    check_peer_holder(x1016, at1017)?;
                }
            }
            _ => {
                return at1015.fail("unknown field");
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
    for (k1018, x1019) in v.as_object().into_iter().flatten() {
        let at1020 = &At::Key(at, k1018);
        match k1018.as_str() {
            "cell_id" => {
                refuse(!(x1019.is_string()), at1020, "not string")?;
            }
            "holder" => {
                refuse(!(x1019.is_string()), at1020, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1019)), at1020, "not integer")?;
                refuse(below(x1019, 1), at1020, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1019)), at1020, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1019)), at1020, "not integer")?;
            }
            _ => {
                return at1020.fail("unknown field");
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
    for (k1021, x1022) in v.as_object().into_iter().flatten() {
        let at1023 = &At::Key(at, k1021);
        match k1021.as_str() {
            "holder" => {
                refuse(!(x1022.is_string()), at1023, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1022)), at1023, "not integer")?;
                refuse(below(x1022, 1), at1023, "below 1")?;
                refuse(above(x1022, 300), at1023, "above 300")?;
            }
            _ => {
                return at1023.fail("unknown field");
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
    for (k1024, x1025) in v.as_object().into_iter().flatten() {
        let at1026 = &At::Key(at, k1024);
        match k1024.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1025, at1026)?;
            }
            "tenancy" => {
                check_tenancy(x1025, at1026)?;
            }
            "operation_id" => {
                check_operation_id(x1025, at1026)?;
            }
            _ => {
                return at1026.fail("unknown field");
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
    for (k1027, x1028) in v.as_object().into_iter().flatten() {
        let at1029 = &At::Key(at, k1027);
        match k1027.as_str() {
            "artifact_id" => {
                check_artifact_id(x1028, at1029)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1028, at1029)?;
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
            "boot_fingerprint" => {
                check_boot_fingerprint(x1028, at1029)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1028)), at1029, "not integer")?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1028)), at1029, "not integer")?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1028)), at1029, "not integer")?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1028)), at1029, "not integer")?;
                refuse(below(x1028, 1), at1029, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1028.is_string()), at1029, "not string")?;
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
            _ => {
                return at1029.fail("unknown field");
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
    for (k1030, x1031) in v.as_object().into_iter().flatten() {
        let at1032 = &At::Key(at, k1030);
        match k1030.as_str() {
            "runtime" => {
                refuse(!(x1031.is_object()), at1032, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1031, at1032)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1031, at1032)?;
            }
            "origin" => {
                refuse(!(x1031.is_string()), at1032, "not string")?;
                refuse(chars_below(x1031, 1), at1032, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1031, 128),
                    at1032,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1031.is_string()), at1032, "not string")?;
                refuse(chars_below(x1031, 1), at1032, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1031.is_array()), at1032, "not array")?;
                refuse(items_above(x1031, 4096), at1032, "more than 4096 items")?;
                for (i, x1033) in x1031.as_array().into_iter().flatten().enumerate() {
                    let at1034 = &At::Index(at1032, i);
                    check_object_copy_ref(x1033, at1034)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1031.is_array()), at1032, "not array")?;
                refuse(items_above(x1031, 5), at1032, "more than 5 items")?;
                for (i, x1035) in x1031.as_array().into_iter().flatten().enumerate() {
                    let at1036 = &At::Index(at1032, i);
                    refuse(!(x1035.is_object()), at1036, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1031, at1032)?;
            }
            "startups" => {
                refuse(!(x1031.is_array()), at1032, "not array")?;
                refuse(items_above(x1031, 8), at1032, "more than 8 items")?;
                for (i, x1037) in x1031.as_array().into_iter().flatten().enumerate() {
                    let at1038 = &At::Index(at1032, i);
                    check_registered_startup_ref(x1037, at1038)?;
                }
            }
            "level" => {
                check_distribution_level(x1031, at1032)?;
            }
            "flat_disk" => {
                refuse(!(x1031.is_boolean()), at1032, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1031.is_boolean()), at1032, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1031, at1032)?;
            }
            "kernel" => {
                check_tools_kernel(x1031, at1032)?;
            }
            _ => {
                return at1032.fail("unknown field");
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
    for (i, x1039) in v.as_array().into_iter().flatten().enumerate() {
        let at1040 = &At::Index(at, i);
        check_remote_memory_backend(x1039, at1040)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k1041, x1042) in v.as_object().into_iter().flatten() {
        let at1043 = &At::Key(at, k1041);
        match k1041.as_str() {
            "kind" => {
                refuse(!(x1042.is_string()), at1043, "not string")?;
                refuse(
                    !(matches!(x1042.as_str(), Some("remote"))),
                    at1043,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x1042.is_array()), at1043, "not array")?;
                refuse(items_below(x1042, 1), at1043, "fewer than 1 items")?;
                refuse(items_above(x1042, 5), at1043, "more than 5 items")?;
                for (i, x1044) in x1042.as_array().into_iter().flatten().enumerate() {
                    let at1045 = &At::Index(at1043, i);
                    check_source_class(x1044, at1045)?;
                }
            }
            _ => {
                return at1043.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1046, x1047) in v.as_object().into_iter().flatten() {
        let at1048 = &At::Key(at, k1046);
        match k1046.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1047, at1048)?;
            }
            _ => {
                return at1048.fail("unknown field");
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
            Some("committed" | "stale" | "pending" | "superseded" | "deleted")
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
    for (k1049, x1050) in v.as_object().into_iter().flatten() {
        let at1051 = &At::Key(at, k1049);
        match k1049.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1050, at1051)?;
            }
            "tenancy" => {
                check_tenancy(x1050, at1051)?;
            }
            "round" => {
                refuse(!(is_integer(x1050)), at1051, "not integer")?;
                refuse(below(x1050, 1), at1051, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1050, at1051)?;
            }
            "artifact" => {
                check_archive_artifact(x1050, at1051)?;
            }
            "resume_mode" => {
                check_resume_mode(x1050, at1051)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1050, at1051)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1050)), at1051, "not integer")?;
            }
            _ => {
                return at1051.fail("unknown field");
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
    for (k1052, x1053) in v.as_object().into_iter().flatten() {
        let at1054 = &At::Key(at, k1052);
        match k1052.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1053, at1054)?;
            }
            _ => {
                return at1054.fail("unknown field");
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
    for (k1055, x1056) in v.as_object().into_iter().flatten() {
        let at1057 = &At::Key(at, k1055);
        match k1055.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1056, at1057)?;
            }
            "tenancy" => {
                check_tenancy(x1056, at1057)?;
            }
            _ => {
                return at1057.fail("unknown field");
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
    for (k1058, x1059) in v.as_object().into_iter().flatten() {
        let at1060 = &At::Key(at, k1058);
        match k1058.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1059)), at1060, "not integer")?;
                refuse(below(x1059, 1), at1060, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1059)), at1060, "not integer")?;
                refuse(below(x1059, 1), at1060, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1059)), at1060, "not integer")?;
                refuse(below(x1059, 1), at1060, "below 1")?;
            }
            _ => {
                return at1060.fail("unknown field");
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
    for (k1061, x1062) in v.as_object().into_iter().flatten() {
        let at1063 = &At::Key(at, k1061);
        match k1061.as_str() {
            "operation_id" => {
                refuse(!(x1062.is_string()), at1063, "not string")?;
                refuse(!fits(&RE_5, x1062), at1063, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1062.is_string()), at1063, "not string")?;
                refuse(!fits(&RE_5, x1062), at1063, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1062)), at1063, "not integer")?;
                refuse(below(x1062, 0), at1063, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1062)), at1063, "not integer")?;
                refuse(below(x1062, 0), at1063, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1062)), at1063, "not integer")?;
                refuse(below(x1062, 100), at1063, "below 100")?;
                refuse(above(x1062, 1860000), at1063, "above 1860000")?;
            }
            _ => {
                return at1063.fail("unknown field");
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
    for (k1064, x1065) in v.as_object().into_iter().flatten() {
        let at1066 = &At::Key(at, k1064);
        match k1064.as_str() {
            "family" => {
                refuse(!(x1065.is_string()), at1066, "not string")?;
                refuse(chars_below(x1065, 1), at1066, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1065, 512),
                    at1066,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 0), at1066, "below 0")?;
            }
            "virt" => {
                check_virt(x1065, at1066)?;
            }
            _ => {
                return at1066.fail("unknown field");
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
    for (k1067, x1068) in v.as_object().into_iter().flatten() {
        let at1069 = &At::Key(at, k1067);
        match k1067.as_str() {
            "command" => {
                refuse(!(x1068.is_string()), at1069, "not string")?;
                refuse(
                    !(matches!(x1068.as_str(), Some("resume"))),
                    at1069,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1068, at1069)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1068, at1069)?;
            }
            "target" => {
                check_node_instance_key(x1068, at1069)?;
            }
            "operation_id" => {
                check_operation_id(x1068, at1069)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1068)), at1069, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1068, at1069)?;
            }
            _ => {
                return at1069.fail("unknown field");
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
    for (k1070, x1071) in v.as_object().into_iter().flatten() {
        let at1072 = &At::Key(at, k1070);
        match k1070.as_str() {
            "command" => {
                refuse(!(x1071.is_string()), at1072, "not string")?;
                refuse(
                    !(matches!(x1071.as_str(), Some("revert"))),
                    at1072,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1071, at1072)?;
            }
            "tenancy" => {
                check_tenancy(x1071, at1072)?;
            }
            "operation_id" => {
                check_operation_id(x1071, at1072)?;
            }
            _ => {
                return at1072.fail("unknown field");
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
    for (k1073, x1074) in v.as_object().into_iter().flatten() {
        let at1075 = &At::Key(at, k1073);
        match k1073.as_str() {
            "layers" => {
                refuse(!(is_integer(x1074)), at1075, "not integer")?;
                refuse(below(x1074, 0), at1075, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1074, at1075)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1074)), at1075, "not integer")?;
                refuse(below(x1074, 1), at1075, "below 1")?;
            }
            _ => {
                return at1075.fail("unknown field");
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
    for (k1076, x1077) in v.as_object().into_iter().flatten() {
        let at1078 = &At::Key(at, k1076);
        match k1076.as_str() {
            "document_digest" => {
                check_manifest_digest(x1077, at1078)?;
            }
            _ => {
                return at1078.fail("unknown field");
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
    for (i, x1079) in v.as_array().into_iter().flatten().enumerate() {
        let at1080 = &At::Index(at, i);
        check_rootfs_realization(x1079, at1080)?;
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
    for (k1081, x1082) in v.as_object().into_iter().flatten() {
        let at1083 = &At::Key(at, k1081);
        match k1081.as_str() {
            "anchors" => {
                refuse(!(x1082.is_array()), at1083, "not array")?;
                for (i, x1084) in x1082.as_array().into_iter().flatten().enumerate() {
                    let at1085 = &At::Index(at1083, i);
                    check_sandbox_anchor(x1084, at1085)?;
                }
            }
            _ => {
                return at1083.fail("unknown field");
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
    for (k1086, x1087) in v.as_object().into_iter().flatten() {
        let at1088 = &At::Key(at, k1086);
        match k1086.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1087, at1088)?;
            }
            "samples" => {
                refuse(!(x1087.is_array()), at1088, "not array")?;
                for (i, x1089) in x1087.as_array().into_iter().flatten().enumerate() {
                    let at1090 = &At::Index(at1088, i);
                    check_sandbox_diagnostics_sample(x1089, at1090)?;
                }
            }
            "truncated" => {
                refuse(!(x1087.is_boolean()), at1088, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1087.is_array()), at1088, "not array")?;
                for (i, x1091) in x1087.as_array().into_iter().flatten().enumerate() {
                    let at1092 = &At::Index(at1088, i);
                    check_sandbox_sentry_report(x1091, at1092)?;
                }
            }
            _ => {
                return at1088.fail("unknown field");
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
    for (k1093, x1094) in v.as_object().into_iter().flatten() {
        let at1095 = &At::Key(at, k1093);
        match k1093.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1094)), at1095, "not integer")?;
                refuse(below(x1094, 1), at1095, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1094)), at1095, "not integer")?;
                refuse(below(x1094, 1), at1095, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1094)), at1095, "not integer")?;
                refuse(below(x1094, 1), at1095, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1094, at1095)?;
            }
            "template_ref" => {
                refuse(!(x1094.is_string()), at1095, "not string")?;
            }
            _ => {
                return at1095.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1096, x1097) in v.as_object().into_iter().flatten() {
        let at1098 = &At::Key(at, k1096);
        match k1096.as_str() {
            "enabled" => {
                refuse(!(x1097.is_boolean()), at1098, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 1), at1098, "below 1")?;
                refuse(above(x1097, 60), at1098, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 1), at1098, "below 1")?;
                refuse(above(x1097, 32), at1098, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 0), at1098, "below 0")?;
                refuse(above(x1097, 100), at1098, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1097.is_boolean()), at1098, "not boolean")?;
            }
            _ => {
                return at1098.fail("unknown field");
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
    for (k1099, x1100) in v.as_object().into_iter().flatten() {
        let at1101 = &At::Key(at, k1099);
        match k1099.as_str() {
            "execution_id" => {
                refuse(!(x1100.is_string()), at1101, "not string")?;
                refuse(!fits(&RE_5, x1100), at1101, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 0), at1101, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1100, at1101)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1100, at1101)?;
            }
            _ => {
                return at1101.fail("unknown field");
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
    for (k1102, x1103) in v.as_object().into_iter().flatten() {
        let at1104 = &At::Key(at, k1102);
        match k1102.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1103.is_number()), at1104, "not number")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            _ => {
                return at1104.fail("unknown field");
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
    for (k1105, x1106) in v.as_object().into_iter().flatten() {
        let at1107 = &At::Key(at, k1105);
        match k1105.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 0), at1107, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 0), at1107, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 0), at1107, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 0), at1107, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 0), at1107, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 0), at1107, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1106.is_array()), at1107, "not array")?;
                refuse(items_above(x1106, 32), at1107, "more than 32 items")?;
                for (i, x1108) in x1106.as_array().into_iter().flatten().enumerate() {
                    let at1109 = &At::Index(at1107, i);
                    check_guest_oom_kill(x1108, at1109)?;
                }
            }
            "supervised" => {
                refuse(!(x1106.is_array()), at1107, "not array")?;
                refuse(items_above(x1106, 32), at1107, "more than 32 items")?;
                for (i, x1110) in x1106.as_array().into_iter().flatten().enumerate() {
                    let at1111 = &At::Index(at1107, i);
                    check_guest_supervised_command(x1110, at1111)?;
                }
            }
            "hooks" => {
                refuse(!(x1106.is_array()), at1107, "not array")?;
                refuse(items_above(x1106, 2), at1107, "more than 2 items")?;
                for (i, x1112) in x1106.as_array().into_iter().flatten().enumerate() {
                    let at1113 = &At::Index(at1107, i);
                    check_guest_hook_run(x1112, at1113)?;
                }
            }
            _ => {
                return at1107.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1114, x1115) in v.as_object().into_iter().flatten() {
        let at1116 = &At::Key(at, k1114);
        match k1114.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1115)), at1116, "not integer")?;
                refuse(below(x1115, 0), at1116, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1115)), at1116, "not integer")?;
                refuse(below(x1115, 0), at1116, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1115)), at1116, "not integer")?;
                refuse(below(x1115, 0), at1116, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1115)), at1116, "not integer")?;
                refuse(below(x1115, 0), at1116, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1115)), at1116, "not integer")?;
                refuse(below(x1115, 0), at1116, "below 0")?;
            }
            _ => {
                return at1116.fail("unknown field");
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
    for (k1117, x1118) in v.as_object().into_iter().flatten() {
        let at1119 = &At::Key(at, k1117);
        match k1117.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1118, at1119).is_ok())
                    + usize::from(x1118.is_null());
                refuse(
                    matched != 1,
                    at1119,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1118, at1119).is_ok())
                    + usize::from(x1118.is_null());
                refuse(
                    matched != 1,
                    at1119,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1119.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1120, x1121) in v.as_object().into_iter().flatten() {
        let at1122 = &At::Key(at, k1120);
        match k1120.as_str() {
            "early_kill" => {
                refuse(!(x1121.is_boolean()), at1122, "not boolean")?;
            }
            _ => {
                return at1122.fail("unknown field");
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
    for (k1123, x1124) in v.as_object().into_iter().flatten() {
        let at1125 = &At::Key(at, k1123);
        match k1123.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
                refuse(below(x1124, 0), at1125, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
                refuse(below(x1124, 0), at1125, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
                refuse(below(x1124, 0), at1125, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
                refuse(below(x1124, 0), at1125, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
                refuse(below(x1124, 0), at1125, "below 0")?;
            }
            _ => {
                return at1125.fail("unknown field");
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
    for (k1126, x1127) in v.as_object().into_iter().flatten() {
        let at1128 = &At::Key(at, k1126);
        match k1126.as_str() {
            "template_ref" => {
                refuse(!(x1127.is_string()), at1128, "not string")?;
                refuse(chars_below(x1127, 1), at1128, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1127, 256),
                    at1128,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1127, at1128)?;
            }
            "backend" => {
                check_node_backend(x1127, at1128)?;
            }
            "cpu_template" => {
                refuse(!(x1127.is_string()), at1128, "not string")?;
                refuse(chars_below(x1127, 1), at1128, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1127, at1128)?;
            }
            "class" => {
                check_sandbox_class(x1127, at1128)?;
            }
            "limits" => {
                check_sandbox_limits(x1127, at1128)?;
            }
            "labels" => {
                refuse(!(x1127.is_object()), at1128, "not object")?;
                for (k1129, x1130) in x1127.as_object().into_iter().flatten() {
                    let at1131 = &At::Key(at1128, k1129);
                    refuse(!(x1130.is_string()), at1131, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1127, at1128)?;
            }
            "effective_network" => {
                check_node_effective_network(x1127, at1128)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1127)), at1128, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1127)), at1128, "not integer")?;
                refuse(below(x1127, 0), at1128, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1127)), at1128, "not integer")?;
                refuse(below(x1127, 0), at1128, "below 0")?;
                refuse(above(x1127, 4294967294), at1128, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1127, at1128)?;
            }
            "env" => {
                refuse(!(x1127.is_object()), at1128, "not object")?;
                refuse(fields_above(x1127, 256), at1128, "more than 256 fields")?;
                for (k1132, x1133) in x1127.as_object().into_iter().flatten() {
                    let at1134 = &At::Key(at1128, k1132);
                    refuse(!(x1133.is_string()), at1134, "not string")?;
                    refuse(
                        chars_above(x1133, 32768),
                        at1134,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1127)), at1128, "not integer")?;
                refuse(below(x1127, 1), at1128, "below 1")?;
                refuse(above(x1127, 32), at1128, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1127, at1128)?;
            }
            "mounts" => {
                refuse(!(x1127.is_array()), at1128, "not array")?;
                refuse(items_above(x1127, 64), at1128, "more than 64 items")?;
                for (i, x1135) in x1127.as_array().into_iter().flatten().enumerate() {
                    let at1136 = &At::Index(at1128, i);
                    check_node_mount_declaration(x1135, at1136)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1127, at1128)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1127.is_array()), at1128, "not array")?;
                refuse(items_above(x1127, 8), at1128, "more than 8 items")?;
                for (i, x1137) in x1127.as_array().into_iter().flatten().enumerate() {
                    let at1138 = &At::Index(at1128, i);
                    check_node_toolkit_mount(x1137, at1138)?;
                }
            }
            "export_path" => {
                refuse(!(x1127.is_string()), at1128, "not string")?;
                refuse(chars_below(x1127, 2), at1128, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1127, 4096),
                    at1128,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1127.is_array()), at1128, "not array")?;
                refuse(items_above(x1127, 16), at1128, "more than 16 items")?;
                for (i, x1139) in x1127.as_array().into_iter().flatten().enumerate() {
                    let at1140 = &At::Index(at1128, i);
                    check_node_export(x1139, at1140)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1127, at1128)?;
            }
            _ => {
                return at1128.fail("unknown field");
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
    for (k1141, x1142) in v.as_object().into_iter().flatten() {
        let at1143 = &At::Key(at, k1141);
        match k1141.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1142, at1143)?;
            }
            "container" => {
                refuse(!(x1142.is_string()), at1143, "not string")?;
                refuse(
                    chars_above(x1142, 1024),
                    at1143,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1142.is_string()), at1143, "not string")?;
                refuse(
                    chars_above(x1142, 1048576),
                    at1143,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1142.is_string()), at1143, "not string")?;
                refuse(
                    chars_above(x1142, 65536),
                    at1143,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1142, at1143)?;
            }
            "error" => {
                refuse(!(x1142.is_string()), at1143, "not string")?;
                refuse(
                    chars_above(x1142, 1024),
                    at1143,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1143.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1144, x1145) in v.as_object().into_iter().flatten() {
        let at1146 = &At::Key(at, k1144);
        match k1144.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1145, at1146)?;
            }
            "sentries" => {
                refuse(!(x1145.is_array()), at1146, "not array")?;
                refuse(items_above(x1145, 64), at1146, "more than 64 items")?;
                for (i, x1147) in x1145.as_array().into_iter().flatten().enumerate() {
                    let at1148 = &At::Index(at1146, i);
                    check_sandbox_sentry_dump(x1147, at1148)?;
                }
            }
            _ => {
                return at1146.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1149, x1150) in v.as_object().into_iter().flatten() {
        let at1151 = &At::Key(at, k1149);
        match k1149.as_str() {
            "containers" => {
                refuse(!(x1150.is_array()), at1151, "not array")?;
                refuse(items_above(x1150, 64), at1151, "more than 64 items")?;
                for (i, x1152) in x1150.as_array().into_iter().flatten().enumerate() {
                    let at1153 = &At::Index(at1151, i);
                    refuse(!(x1152.is_string()), at1153, "not string")?;
                    refuse(
                        chars_above(x1152, 1024),
                        at1153,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1151.fail("unknown field");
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
    for (k1154, x1155) in v.as_object().into_iter().flatten() {
        let at1156 = &At::Key(at, k1154);
        match k1154.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
                refuse(below(x1155, 0), at1156, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1155.is_boolean()), at1156, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
                refuse(below(x1155, 0), at1156, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1155.is_array()), at1156, "not array")?;
                refuse(items_above(x1155, 1024), at1156, "more than 1024 items")?;
                for (i, x1157) in x1155.as_array().into_iter().flatten().enumerate() {
                    let at1158 = &At::Index(at1156, i);
                    check_sandbox_sentry_stuck(x1157, at1158)?;
                }
            }
            _ => {
                return at1156.fail("unknown field");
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
    for (k1159, x1160) in v.as_object().into_iter().flatten() {
        let at1161 = &At::Key(at, k1159);
        match k1159.as_str() {
            "name" => {
                refuse(!(x1160.is_string()), at1161, "not string")?;
                refuse(
                    chars_above(x1160, 128),
                    at1161,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1160.is_string()), at1161, "not string")?;
                refuse(
                    !(matches!(x1160.as_str(), Some("counter" | "gauge"))),
                    at1161,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1160.is_object()), at1161, "not object")?;
                for (k1162, x1163) in x1160.as_object().into_iter().flatten() {
                    let at1164 = &At::Key(at1161, k1162);
                    refuse(!(x1163.is_string()), at1164, "not string")?;
                    refuse(
                        chars_above(x1163, 256),
                        at1164,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1160)), at1161, "not integer")?;
                refuse(below(x1160, 0), at1161, "below 0")?;
            }
            _ => {
                return at1161.fail("unknown field");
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
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "execution_id" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(!fits(&RE_5, x1166), at1167, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1166, at1167)?;
            }
            "container" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(
                    chars_above(x1166, 1024),
                    at1167,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(
                    chars_above(x1166, 65536),
                    at1167,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1166.is_array()), at1167, "not array")?;
                refuse(items_above(x1166, 4096), at1167, "more than 4096 items")?;
                for (i, x1168) in x1166.as_array().into_iter().flatten().enumerate() {
                    let at1169 = &At::Index(at1167, i);
                    check_sandbox_sentry_metric(x1168, at1169)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1166, at1167)?;
            }
            "error" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(
                    chars_above(x1166, 1024),
                    at1167,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1167.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1170, x1171) in v.as_object().into_iter().flatten() {
        let at1172 = &At::Key(at, k1170);
        match k1170.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1171)), at1172, "not integer")?;
                refuse(below(x1171, 0), at1172, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1171)), at1172, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1171)), at1172, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1171)), at1172, "not integer")?;
            }
            "comm" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
                refuse(chars_above(x1171, 64), at1172, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1171)), at1172, "not integer")?;
                refuse(below(x1171, 0), at1172, "below 0")?;
            }
            "request" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
                refuse(chars_above(x1171, 64), at1172, "longer than 64 characters")?;
            }
            _ => {
                return at1172.fail("unknown field");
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
    for (k1173, x1174) in v.as_object().into_iter().flatten() {
        let at1175 = &At::Key(at, k1173);
        match k1173.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1174, at1175)?;
            }
            "execution_id" => {
                check_execution_id(x1174, at1175)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1174)), at1175, "not integer")?;
                refuse(below(x1174, 0), at1175, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1174, at1175)?;
            }
            "network" => {
                check_sandbox_network_usage(x1174, at1175)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1174, at1175)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1174, at1175)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1174)), at1175, "not integer")?;
                refuse(below(x1174, 0), at1175, "below 0")?;
            }
            _ => {
                return at1175.fail("unknown field");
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
    for (k1176, x1177) in v.as_object().into_iter().flatten() {
        let at1178 = &At::Key(at, k1176);
        match k1176.as_str() {
            "artifact_id" => {
                check_artifact_id(x1177, at1178)?;
            }
            "tenant_id" => {
                check_tenant_id(x1177, at1178)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1177.is_string()), at1178, "not string")?;
                refuse(chars_below(x1177, 1), at1178, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1177, at1178)?;
            }
            "agent_wire" => {
                check_agent_wire(x1177, at1178)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1177, at1178).is_ok())
                    + usize::from(x1177.is_null());
                refuse(
                    matched != 1,
                    at1178,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1177, at1178)?;
            }
            "origin" => {
                check_node_instance_key(x1177, at1178)?;
            }
            "operation_id" => {
                check_operation_id(x1177, at1178)?;
            }
            _ => {
                return at1178.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1179, x1180) in v.as_object().into_iter().flatten() {
        let at1181 = &At::Key(at, k1179);
        match k1179.as_str() {
            "key_id" => {
                refuse(!(x1180.is_string()), at1181, "not string")?;
                refuse(
                    !fits(&RE_20, x1180),
                    at1181,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1180.is_string()), at1181, "not string")?;
                refuse(chars_below(x1180, 38), at1181, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1180, 131072),
                    at1181,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_21, x1180),
                    at1181,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1181.fail("unknown field");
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
    for (k1182, x1183) in v.as_object().into_iter().flatten() {
        let at1184 = &At::Key(at, k1182);
        match k1182.as_str() {
            "caller" => {
                check_node_instance_key(x1183, at1184)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1183, at1184)?;
            }
            _ => {
                return at1184.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1185, x1186) in v.as_object().into_iter().flatten() {
        let at1187 = &At::Key(at, k1185);
        match k1185.as_str() {
            "caller" => {
                check_node_instance_key(x1186, at1187)?;
            }
            "commit" => {
                check_archive_commit_request(x1186, at1187)?;
            }
            _ => {
                return at1187.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_artifact_index(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k1188, x1189) in v.as_object().into_iter().flatten() {
        let at1190 = &At::Key(at, k1188);
        match k1188.as_str() {
            "caller" => {
                check_node_instance_key(x1189, at1190)?;
            }
            "index" => {
                check_artifact_index_request(x1189, at1190)?;
            }
            _ => {
                return at1190.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1191, x1192) in v.as_object().into_iter().flatten() {
        let at1193 = &At::Key(at, k1191);
        match k1191.as_str() {
            "templates" => {
                refuse(!(x1192.is_array()), at1193, "not array")?;
                refuse(items_above(x1192, 1024), at1193, "more than 1024 items")?;
                for (i, x1194) in x1192.as_array().into_iter().flatten().enumerate() {
                    let at1195 = &At::Index(at1193, i);
                    check_registered_template_ref(x1194, at1195)?;
                }
            }
            _ => {
                return at1193.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1196, x1197) in v.as_object().into_iter().flatten() {
        let at1198 = &At::Key(at, k1196);
        match k1196.as_str() {
            "caller" => {
                check_node_instance_key(x1197, at1198)?;
            }
            "request" => {
                check_handoff_commit_request(x1197, at1198)?;
            }
            _ => {
                return at1198.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1199, x1200) in v.as_object().into_iter().flatten() {
        let at1201 = &At::Key(at, k1199);
        match k1199.as_str() {
            "caller" => {
                check_node_instance_key(x1200, at1201)?;
            }
            "commit" => {
                check_replica_commit_request(x1200, at1201)?;
            }
            _ => {
                return at1201.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1202, x1203) in v.as_object().into_iter().flatten() {
        let at1204 = &At::Key(at, k1202);
        match k1202.as_str() {
            "caller" => {
                check_node_instance_key(x1203, at1204)?;
            }
            "release" => {
                check_replica_release_request(x1203, at1204)?;
            }
            _ => {
                return at1204.fail("unknown field");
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
    for (k1205, x1206) in v.as_object().into_iter().flatten() {
        let at1207 = &At::Key(at, k1205);
        match k1205.as_str() {
            "reader" => {
                check_tenant_id(x1206, at1207)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1206, at1207).is_ok())
                    + usize::from(x1206.is_null());
                refuse(
                    matched != 1,
                    at1207,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1206.is_boolean()), at1207, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1206.is_boolean()), at1207, "not boolean")?;
            }
            _ => {
                return at1207.fail("unknown field");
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
    for (k1208, x1209) in v.as_object().into_iter().flatten() {
        let at1210 = &At::Key(at, k1208);
        match k1208.as_str() {
            "templates" => {
                refuse(!(x1209.is_array()), at1210, "not array")?;
                for (i, x1211) in x1209.as_array().into_iter().flatten().enumerate() {
                    let at1212 = &At::Index(at1210, i);
                    check_store_template_record(x1211, at1212)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1209, at1210).is_ok())
                    + usize::from(x1209.is_null());
                refuse(
                    matched != 1,
                    at1210,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1210.fail("unknown field");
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
    for (k1213, x1214) in v.as_object().into_iter().flatten() {
        let at1215 = &At::Key(at, k1213);
        match k1213.as_str() {
            "runtime" => {
                refuse(!(x1214.is_object()), at1215, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1214, at1215)?;
            }
            "owner" => {
                check_tenant_id(x1214, at1215)?;
            }
            "name" => {
                refuse(!(x1214.is_string()), at1215, "not string")?;
                refuse(
                    !fits(&RE_22, x1214),
                    at1215,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1214)), at1215, "not integer")?;
                refuse(below(x1214, 1), at1215, "below 1")?;
                refuse(above(x1214, 4294967295), at1215, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1214, at1215)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1214, at1215)?;
            }
            "origin" => {
                refuse(!(x1214.is_string()), at1215, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1214.is_string()), at1215, "not string")?;
                refuse(chars_below(x1214, 1), at1215, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1214.is_array()), at1215, "not array")?;
                refuse(items_above(x1214, 4096), at1215, "more than 4096 items")?;
                for (i, x1216) in x1214.as_array().into_iter().flatten().enumerate() {
                    let at1217 = &At::Index(at1215, i);
                    check_object_copy_ref(x1216, at1217)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1214.is_array()), at1215, "not array")?;
                refuse(items_above(x1214, 5), at1215, "more than 5 items")?;
                for (i, x1218) in x1214.as_array().into_iter().flatten().enumerate() {
                    let at1219 = &At::Index(at1215, i);
                    refuse(!(x1218.is_object()), at1219, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1214)), at1215, "not integer")?;
                refuse(below(x1214, 0), at1215, "below 0")?;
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
            "created_at" => {
                refuse(!(is_integer(x1214)), at1215, "not integer")?;
            }
            "created" => {
                refuse(!(x1214.is_boolean()), at1215, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1214, at1215).is_ok())
                    + usize::from(x1214.is_null());
                refuse(
                    matched != 1,
                    at1215,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1214.is_array()), at1215, "not array")?;
                refuse(items_above(x1214, 8), at1215, "more than 8 items")?;
                for (i, x1220) in x1214.as_array().into_iter().flatten().enumerate() {
                    let at1221 = &At::Index(at1215, i);
                    check_template_startup(x1220, at1221)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1214.is_array()), at1215, "not array")?;
                refuse(items_above(x1214, 8), at1215, "more than 8 items")?;
                for (i, x1222) in x1214.as_array().into_iter().flatten().enumerate() {
                    let at1223 = &At::Index(at1215, i);
                    check_internal_artifact_record(x1222, at1223)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1214.is_array()), at1215, "not array")?;
                refuse(items_above(x1214, 16), at1215, "more than 16 items")?;
                for (i, x1224) in x1214.as_array().into_iter().flatten().enumerate() {
                    let at1225 = &At::Index(at1215, i);
                    check_template_mount_slot(x1224, at1225)?;
                }
            }
            "tools" => {
                check_template_tools(x1214, at1215)?;
            }
            _ => {
                return at1215.fail("unknown field");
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
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    refuse(missing(v, "runtime"), at, "missing field runtime")?;
    for (k1226, x1227) in v.as_object().into_iter().flatten() {
        let at1228 = &At::Key(at, k1226);
        match k1226.as_str() {
            "runtime" => {
                refuse(!(x1227.is_object()), at1228, "not object")?;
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
            "created_by" => {
                refuse(!(x1227.is_string()), at1228, "not string")?;
            }
            "backend" => {
                check_node_backend(x1227, at1228)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1227, at1228)?;
            }
            "origin" => {
                refuse(!(x1227.is_string()), at1228, "not string")?;
                refuse(chars_below(x1227, 1), at1228, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1227, 128),
                    at1228,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1227.is_string()), at1228, "not string")?;
                refuse(chars_below(x1227, 1), at1228, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 4096), at1228, "more than 4096 items")?;
                refuse(!unique(x1227), at1228, "items repeat")?;
                for (i, x1229) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1230 = &At::Index(at1228, i);
                    check_manifest_digest(x1229, at1230)?;
                }
            }
            "copies" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 4096), at1228, "more than 4096 items")?;
                for (i, x1231) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1232 = &At::Index(at1228, i);
                    check_object_copy_ref(x1231, at1232)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 5), at1228, "more than 5 items")?;
                for (i, x1233) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1234 = &At::Index(at1228, i);
                    refuse(!(x1233.is_object()), at1234, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1227)), at1228, "not integer")?;
                refuse(below(x1227, 0), at1228, "below 0")?;
            }
            "grants" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 1024), at1228, "more than 1024 items")?;
                refuse(!unique(x1227), at1228, "items repeat")?;
                for (i, x1235) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1236 = &At::Index(at1228, i);
                    check_tenant_id(x1235, at1236)?;
                }
            }
            "start" => {
                check_template_start(x1227, at1228)?;
            }
            "startup" => {
                check_template_startup(x1227, at1228)?;
            }
            "mount_slots" => {
                refuse(!(x1227.is_array()), at1228, "not array")?;
                refuse(items_above(x1227, 16), at1228, "more than 16 items")?;
                for (i, x1237) in x1227.as_array().into_iter().flatten().enumerate() {
                    let at1238 = &At::Index(at1228, i);
                    check_template_mount_slot(x1237, at1238)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x1227, at1228)?;
            }
            _ => {
                return at1228.fail("unknown field");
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
    for (k1239, x1240) in v.as_object().into_iter().flatten() {
        let at1241 = &At::Key(at, k1239);
        match k1239.as_str() {
            "owner" => {
                check_tenant_id(x1240, at1241)?;
            }
            "template" => {
                check_artifact_id(x1240, at1241)?;
            }
            "startup" => {
                check_template_startup(x1240, at1241)?;
            }
            _ => {
                return at1241.fail("unknown field");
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
    for (k1242, x1243) in v.as_object().into_iter().flatten() {
        let at1244 = &At::Key(at, k1242);
        match k1242.as_str() {
            "id" => {
                check_artifact_id(x1243, at1244)?;
            }
            "tenant_id" => {
                check_tenant_id(x1243, at1244)?;
            }
            "state" => {
                check_store_toolkit_state(x1243, at1244)?;
            }
            "description" => {
                refuse(!(x1243.is_string()), at1244, "not string")?;
                refuse(
                    chars_above(x1243, 1024),
                    at1244,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1243, at1244)?;
            }
            "pushed" => {
                refuse(!(x1243.is_boolean()), at1244, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1243, at1244)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
                refuse(below(x1243, 1), at1244, "below 1")?;
            }
            "error" => {
                refuse(!(x1243.is_string()), at1244, "not string")?;
                refuse(
                    chars_above(x1243, 4096),
                    at1244,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1243, at1244)?;
            }
            "copy" => {
                refuse(!(x1243.is_string()), at1244, "not string")?;
                refuse(!fits(&RE_5, x1243), at1244, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
            }
            _ => {
                return at1244.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1245, x1246) in v.as_object().into_iter().flatten() {
        let at1247 = &At::Key(at, k1245);
        match k1245.as_str() {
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
            "origin" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(chars_below(x1246, 1), at1247, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1246, 256),
                    at1247,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(
                    chars_above(x1246, 4096),
                    at1247,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1247.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1248, x1249) in v.as_object().into_iter().flatten() {
        let at1250 = &At::Key(at, k1248);
        match k1248.as_str() {
            "toolkits" => {
                refuse(!(x1249.is_array()), at1250, "not array")?;
                for (i, x1251) in x1249.as_array().into_iter().flatten().enumerate() {
                    let at1252 = &At::Index(at1250, i);
                    check_store_toolkit(x1251, at1252)?;
                }
            }
            "hosts" => {
                refuse(!(x1249.is_array()), at1250, "not array")?;
                refuse(items_above(x1249, 256), at1250, "more than 256 items")?;
                for (i, x1253) in x1249.as_array().into_iter().flatten().enumerate() {
                    let at1254 = &At::Index(at1250, i);
                    check_toolkit_host(x1253, at1254)?;
                }
            }
            _ => {
                return at1250.fail("unknown field");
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
    for (k1255, x1256) in v.as_object().into_iter().flatten() {
        let at1257 = &At::Key(at, k1255);
        match k1255.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1256, at1257).is_ok())
                    + usize::from(x1256.is_null());
                refuse(
                    matched != 1,
                    at1257,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1257.fail("unknown field");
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
    for (k1258, x1259) in v.as_object().into_iter().flatten() {
        let at1260 = &At::Key(at, k1258);
        match k1258.as_str() {
            "tenant_id" => {
                check_tenant_id(x1259, at1260)?;
            }
            "id" => {
                check_warm_profile_id(x1259, at1260)?;
            }
            "source" => {
                check_warm_source(x1259, at1260)?;
            }
            "count" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
                refuse(below(x1259, 1), at1260, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
                refuse(below(x1259, 0), at1260, "below 0")?;
            }
            "network" => {
                check_network_input(x1259, at1260)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1259, at1260).is_ok())
                    + usize::from(x1259.is_null());
                refuse(
                    matched != 1,
                    at1260,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
            }
            _ => {
                return at1260.fail("unknown field");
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
    for (k1261, x1262) in v.as_object().into_iter().flatten() {
        let at1263 = &At::Key(at, k1261);
        match k1261.as_str() {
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
            "budget" => {
                refuse(
                    !(is_integer(x1262) || x1262.is_null()),
                    at1263,
                    "not integer or null",
                )?;
                refuse(below(x1262, 0), at1263, "below 0")?;
            }
            _ => {
                return at1263.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1264, x1265) in v.as_object().into_iter().flatten() {
        let at1266 = &At::Key(at, k1264);
        match k1264.as_str() {
            "kind" => {
                refuse(!(x1265.is_string()), at1266, "not string")?;
                refuse(
                    !(matches!(x1265.as_str(), Some("tcp"))),
                    at1266,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1265)), at1266, "not integer")?;
                refuse(below(x1265, 1), at1266, "below 1")?;
                refuse(above(x1265, 65535), at1266, "above 65535")?;
            }
            _ => {
                return at1266.fail("unknown field");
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
    for (k1267, x1268) in v.as_object().into_iter().flatten() {
        let at1269 = &At::Key(at, k1267);
        match k1267.as_str() {
            "generation" => {
                refuse(!(is_integer(x1268)), at1269, "not integer")?;
                refuse(below(x1268, 0), at1269, "below 0")?;
            }
            "entries" => {
                refuse(!(x1268.is_array()), at1269, "not array")?;
                for (i, x1270) in x1268.as_array().into_iter().flatten().enumerate() {
                    let at1271 = &At::Index(at1269, i);
                    check_template_catalog_entry(x1270, at1271)?;
                }
            }
            "complete" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            _ => {
                return at1269.fail("unknown field");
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
    for (k1272, x1273) in v.as_object().into_iter().flatten() {
        let at1274 = &At::Key(at, k1272);
        match k1272.as_str() {
            "owner" => {
                check_tenant_id(x1273, at1274)?;
            }
            "name" => {
                refuse(!(x1273.is_string()), at1274, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1273, at1274)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1273, at1274).is_ok())
                    + usize::from(x1273.is_null());
                refuse(
                    matched != 1,
                    at1274,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1274.fail("unknown field");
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
    for (k1275, x1276) in v.as_object().into_iter().flatten() {
        let at1277 = &At::Key(at, k1275);
        match k1275.as_str() {
            "generation" => {
                refuse(!(is_integer(x1276)), at1277, "not integer")?;
                refuse(below(x1276, 0), at1277, "below 0")?;
            }
            "entries" => {
                refuse(!(x1276.is_array()), at1277, "not array")?;
                for (i, x1278) in x1276.as_array().into_iter().flatten().enumerate() {
                    let at1279 = &At::Index(at1277, i);
                    check_template_catalog_entry(x1278, at1279)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1276, at1277).is_ok())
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

fn check_template_catalog_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    refuse(missing(v, "published"), at, "missing field published")?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k1280, x1281) in v.as_object().into_iter().flatten() {
        let at1282 = &At::Key(at, k1280);
        match k1280.as_str() {
            "record" => {
                check_store_template_record(x1281, at1282)?;
            }
            "published" => {
                refuse(!(x1281.is_boolean()), at1282, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1281.is_array()), at1282, "not array")?;
                refuse(items_above(x1281, 1024), at1282, "more than 1024 items")?;
                for (i, x1283) in x1281.as_array().into_iter().flatten().enumerate() {
                    let at1284 = &At::Index(at1282, i);
                    check_tenant_id(x1283, at1284)?;
                }
            }
            "ready" => {
                refuse(!(x1281.is_boolean()), at1282, "not boolean")?;
            }
            _ => {
                return at1282.fail("unknown field");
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
    for (k1285, x1286) in v.as_object().into_iter().flatten() {
        let at1287 = &At::Key(at, k1285);
        match k1285.as_str() {
            "action" => {
                check_template_hook_action(x1286, at1287)?;
            }
            "mode" => {
                check_template_hook_mode(x1286, at1287)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1286, at1287)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1286)), at1287, "not integer")?;
                refuse(below(x1286, 100), at1287, "below 100")?;
                refuse(above(x1286, 600000), at1287, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1286, at1287)?;
            }
            _ => {
                return at1287.fail("unknown field");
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
    for (k1288, x1289) in v.as_object().into_iter().flatten() {
        let at1290 = &At::Key(at, k1288);
        match k1288.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1289, at1290)?;
            }
            "after_restore" => {
                check_template_hook(x1289, at1290)?;
            }
            _ => {
                return at1290.fail("unknown field");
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
    for (k1291, x1292) in v.as_object().into_iter().flatten() {
        let at1293 = &At::Key(at, k1291);
        match k1291.as_str() {
            "probe" => {
                check_template_liveness_probe(x1292, at1293)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 1000), at1293, "below 1000")?;
                refuse(above(x1292, 600000), at1293, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 100), at1293, "below 100")?;
                refuse(above(x1292, 60000), at1293, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 1), at1293, "below 1")?;
                refuse(above(x1292, 100), at1293, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 0), at1293, "below 0")?;
                refuse(above(x1292, 3600000), at1293, "above 3600000")?;
            }
            _ => {
                return at1293.fail("unknown field");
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
    for (k1294, x1295) in v.as_object().into_iter().flatten() {
        let at1296 = &At::Key(at, k1294);
        match k1294.as_str() {
            "name" => {
                refuse(!(x1295.is_string()), at1296, "not string")?;
                refuse(chars_above(x1295, 32), at1296, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x1295),
                    at1296,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1295.is_string()), at1296, "not string")?;
                refuse(chars_below(x1295, 2), at1296, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1295, 4096),
                    at1296,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1295.is_string()), at1296, "not string")?;
                refuse(chars_above(x1295, 64), at1296, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x1295),
                    at1296,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1295.is_string()), at1296, "not string")?;
                refuse(chars_below(x1295, 1), at1296, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1295, 256),
                    at1296,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1295, at1296)?;
            }
            "required" => {
                refuse(!(x1295.is_boolean()), at1296, "not boolean")?;
            }
            _ => {
                return at1296.fail("unknown field");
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
    for (k1297, x1298) in v.as_object().into_iter().flatten() {
        let at1299 = &At::Key(at, k1297);
        match k1297.as_str() {
            "request" => {
                check_node_template_publish_request(x1298, at1299)?;
            }
            "backend" => {
                check_node_backend(x1298, at1299)?;
            }
            "name" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(
                    !fits(&RE_22, x1298),
                    at1299,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1298, at1299)?;
            }
            "grants" => {
                refuse(!(x1298.is_array()), at1299, "not array")?;
                refuse(items_above(x1298, 1024), at1299, "more than 1024 items")?;
                refuse(!unique(x1298), at1299, "items repeat")?;
                for (i, x1300) in x1298.as_array().into_iter().flatten().enumerate() {
                    let at1301 = &At::Index(at1299, i);
                    check_tenant_id(x1300, at1301)?;
                }
            }
            "start" => {
                check_template_start(x1298, at1299)?;
            }
            "startup" => {
                check_published_startup_plan(x1298, at1299)?;
            }
            _ => {
                return at1299.fail("unknown field");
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
    for (k1302, x1303) in v.as_object().into_iter().flatten() {
        let at1304 = &At::Key(at, k1302);
        match k1302.as_str() {
            "probe" => {
                check_readiness_probe(x1303, at1304)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1303)), at1304, "not integer")?;
                refuse(below(x1303, 100), at1304, "below 100")?;
                refuse(above(x1303, 60000), at1304, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1303)), at1304, "not integer")?;
                refuse(below(x1303, 1), at1304, "below 1")?;
                refuse(above(x1303, 1800), at1304, "above 1800")?;
            }
            _ => {
                return at1304.fail("unknown field");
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
    for (k1305, x1306) in v.as_object().into_iter().flatten() {
        let at1307 = &At::Key(at, k1305);
        match k1305.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1306.is_boolean()), at1307, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1306.is_boolean()), at1307, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1306.is_boolean()), at1307, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1306.is_boolean()), at1307, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1306.is_boolean()), at1307, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1306.is_boolean()), at1307, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1306.is_boolean()), at1307, "not boolean")?;
            }
            _ => {
                return at1307.fail("unknown field");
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
    for (k1308, x1309) in v.as_object().into_iter().flatten() {
        let at1310 = &At::Key(at, k1308);
        match k1308.as_str() {
            "stop" => {
                check_application_stop(x1309, at1310)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1309)), at1310, "not integer")?;
                refuse(below(x1309, 0), at1310, "below 0")?;
                refuse(above(x1309, 4294967294), at1310, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1309.is_array()), at1310, "not array")?;
                refuse(items_below(x1309, 1), at1310, "fewer than 1 items")?;
                refuse(items_above(x1309, 256), at1310, "more than 256 items")?;
                for (i, x1311) in x1309.as_array().into_iter().flatten().enumerate() {
                    let at1312 = &At::Index(at1310, i);
                    refuse(!(x1311.is_string()), at1312, "not string")?;
                    refuse(chars_below(x1311, 1), at1312, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1311, 4096),
                        at1312,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1309.is_object()), at1310, "not object")?;
                refuse(fields_above(x1309, 128), at1310, "more than 128 fields")?;
                for (k1313, x1314) in x1309.as_object().into_iter().flatten() {
                    let at1315 = &At::Key(at1310, k1313);
                    refuse(!(x1314.is_string()), at1315, "not string")?;
                    refuse(
                        chars_above(x1314, 32768),
                        at1315,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1309, at1310).is_ok())
                    + usize::from(x1309.is_null());
                refuse(
                    matched != 1,
                    at1310,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1309, at1310).is_ok())
                    + usize::from(x1309.is_null());
                refuse(
                    matched != 1,
                    at1310,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1309, at1310)?;
            }
            "liveness" => {
                check_template_liveness(x1309, at1310)?;
            }
            "restart" => {
                check_template_restart(x1309, at1310)?;
            }
            "envd" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1309, at1310)?;
            }
            "disk_atime" => {
                check_disk_atime(x1309, at1310)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1309)), at1310, "not integer")?;
                refuse(below(x1309, 1), at1310, "below 1")?;
                refuse(above(x1309, 1048576), at1310, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1309, at1310)?;
            }
            _ => {
                return at1310.fail("unknown field");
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
    for (k1316, x1317) in v.as_object().into_iter().flatten() {
        let at1318 = &At::Key(at, k1316);
        match k1316.as_str() {
            "artifact_id" => {
                check_artifact_id(x1317, at1318)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1317)), at1318, "not integer")?;
                refuse(below(x1317, 1), at1318, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1317)), at1318, "not integer")?;
                refuse(below(x1317, 128), at1318, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1317, at1318)?;
            }
            "class" => {
                check_node_class(x1317, at1318)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1317.is_string()), at1318, "not string")?;
                refuse(
                    !fits(&RE_3, x1317),
                    at1318,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1317)), at1318, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1317, at1318)?;
            }
            _ => {
                return at1318.fail("unknown field");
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
    for (k1319, x1320) in v.as_object().into_iter().flatten() {
        let at1321 = &At::Key(at, k1319);
        match k1319.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1320)), at1321, "not integer")?;
                refuse(below(x1320, 1), at1321, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1320)), at1321, "not integer")?;
                refuse(below(x1320, 1), at1321, "below 1")?;
            }
            "refused" => {
                refuse(!(x1320.is_array()), at1321, "not array")?;
                refuse(items_above(x1320, 1024), at1321, "more than 1024 items")?;
                for (i, x1322) in x1320.as_array().into_iter().flatten().enumerate() {
                    let at1323 = &At::Index(at1321, i);
                    check_template_target_refusal(x1322, at1323)?;
                }
            }
            _ => {
                return at1321.fail("unknown field");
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
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "fence" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
                refuse(below(x1325, 1), at1326, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
                refuse(below(x1325, 1), at1326, "below 1")?;
            }
            "templates" => {
                refuse(!(x1325.is_array()), at1326, "not array")?;
                refuse(items_above(x1325, 1024), at1326, "more than 1024 items")?;
                for (i, x1327) in x1325.as_array().into_iter().flatten().enumerate() {
                    let at1328 = &At::Index(at1326, i);
                    check_registered_template_ref(x1327, at1328)?;
                }
            }
            "toolkits" => {
                refuse(!(x1325.is_array()), at1326, "not array")?;
                refuse(items_above(x1325, 8192), at1326, "more than 8192 items")?;
                for (i, x1329) in x1325.as_array().into_iter().flatten().enumerate() {
                    let at1330 = &At::Index(at1326, i);
                    check_pushed_toolkit(x1329, at1330)?;
                }
            }
            "tools" => {
                refuse(!(x1325.is_array()), at1326, "not array")?;
                refuse(items_above(x1325, 256), at1326, "more than 256 items")?;
                for (i, x1331) in x1325.as_array().into_iter().flatten().enumerate() {
                    let at1332 = &At::Index(at1326, i);
                    check_tools_image(x1331, at1332)?;
                }
            }
            "kernels" => {
                refuse(!(x1325.is_array()), at1326, "not array")?;
                refuse(items_above(x1325, 256), at1326, "more than 256 items")?;
                for (i, x1333) in x1325.as_array().into_iter().flatten().enumerate() {
                    let at1334 = &At::Index(at1326, i);
                    check_tools_kernel(x1333, at1334)?;
                }
            }
            _ => {
                return at1326.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1335, x1336) in v.as_object().into_iter().flatten() {
        let at1337 = &At::Key(at, k1335);
        match k1335.as_str() {
            "artifact_id" => {
                check_artifact_id(x1336, at1337)?;
            }
            "reason" => {
                refuse(!(x1336.is_string()), at1337, "not string")?;
                refuse(
                    !(matches!(
                        x1336.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1337,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1337.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1338, x1339) in v.as_object().into_iter().flatten() {
        let at1340 = &At::Key(at, k1338);
        match k1338.as_str() {
            "release" => {
                check_tools_release_name(x1339, at1340)?;
            }
            "image" => {
                check_tools_image(x1339, at1340)?;
            }
            "kernel" => {
                check_tools_kernel(x1339, at1340)?;
            }
            _ => {
                return at1340.fail("unknown field");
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
    for (k1341, x1342) in v.as_object().into_iter().flatten() {
        let at1343 = &At::Key(at, k1341);
        match k1341.as_str() {
            "tenant_id" => {
                check_tenant_id(x1342, at1343)?;
            }
            "archived" => {
                refuse(!(is_integer(x1342)), at1343, "not integer")?;
                refuse(below(x1342, 1), at1343, "below 1")?;
            }
            _ => {
                return at1343.fail("unknown field");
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
    for (k1344, x1345) in v.as_object().into_iter().flatten() {
        let at1346 = &At::Key(at, k1344);
        match k1344.as_str() {
            "tenant_id" => {
                check_tenant_id(x1345, at1346)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 0), at1346, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1345, at1346)?;
            }
            "revoked" => {
                refuse(!(x1345.is_boolean()), at1346, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1345, at1346)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 0), at1346, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 0), at1346, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1345, at1346)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 0), at1346, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1345.is_number()), at1346, "not number")?;
                refuse(below(x1345, 0), at1346, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1345, at1346)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 0), at1346, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1345, at1346)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1345, at1346)?;
            }
            "max_class" => {
                check_sandbox_class(x1345, at1346)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1345, at1346)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1345, at1346)?;
            }
            "virt" => {
                check_tenant_virt(x1345, at1346)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1345, at1346)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
            }
            _ => {
                return at1346.fail("unknown field");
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
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "revision" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "policies" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                for (i, x1350) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1351 = &At::Index(at1349, i);
                    check_tenant_policy(x1350, at1351)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                for (i, x1352) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1353 = &At::Index(at1349, i);
                    check_store_warm_profile(x1352, at1353)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                for (i, x1354) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1355 = &At::Index(at1349, i);
                    check_warm_template_view(x1354, at1355)?;
                }
            }
            _ => {
                return at1349.fail("unknown field");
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
    for (k1356, x1357) in v.as_object().into_iter().flatten() {
        let at1358 = &At::Key(at, k1356);
        match k1356.as_str() {
            "tenant_id" => {
                check_tenant_id(x1357, at1358)?;
            }
            "name" => {
                check_tenant_name(x1357, at1358)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
            }
            _ => {
                return at1358.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1359, x1360) in v.as_object().into_iter().flatten() {
        let at1361 = &At::Key(at, k1359);
        match k1359.as_str() {
            "name" => {
                check_tenant_name(x1360, at1361)?;
            }
            _ => {
                return at1361.fail("unknown field");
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
    for (k1362, x1363) in v.as_object().into_iter().flatten() {
        let at1364 = &At::Key(at, k1362);
        match k1362.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1363) || x1363.is_null()),
                    at1364,
                    "not integer or null",
                )?;
                refuse(below(x1363, 1), at1364, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1363) || x1363.is_null()),
                    at1364,
                    "not integer or null",
                )?;
                refuse(below(x1363, 1), at1364, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1363)), at1364, "not integer")?;
                refuse(below(x1363, 1), at1364, "below 1")?;
                refuse(above(x1363, 3600), at1364, "above 3600")?;
            }
            _ => {
                return at1364.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1365, x1366) in v.as_object().into_iter().flatten() {
        let at1367 = &At::Key(at, k1365);
        match k1365.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1366, at1367)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1366, at1367)?;
            }
            _ => {
                return at1367.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "operation_id" => {
                check_operation_id(x1369, at1370)?;
            }
            "error" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    chars_above(x1369, 4096),
                    at1370,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1370.fail("unknown field");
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
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "hosts" => {
                refuse(!(x1372.is_array()), at1373, "not array")?;
                refuse(items_above(x1372, 256), at1373, "more than 256 items")?;
                refuse(!unique(x1372), at1373, "items repeat")?;
                for (i, x1374) in x1372.as_array().into_iter().flatten().enumerate() {
                    let at1375 = &At::Index(at1373, i);
                    check_toolkit_host(x1374, at1375)?;
                }
            }
            _ => {
                return at1373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1376, x1377) in v.as_object().into_iter().flatten() {
        let at1378 = &At::Key(at, k1376);
        match k1376.as_str() {
            "tenant_id" => {
                check_tenant_id(x1377, at1378)?;
            }
            "pushed" => {
                refuse(!(x1377.is_boolean()), at1378, "not boolean")?;
            }
            _ => {
                return at1378.fail("unknown field");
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
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k1379, x1380) in v.as_object().into_iter().flatten() {
        let at1381 = &At::Key(at, k1379);
        match k1379.as_str() {
            "operation_id" => {
                check_operation_id(x1380, at1381)?;
            }
            "digest" => {
                check_node_image_digest(x1380, at1381)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1380)), at1381, "not integer")?;
                refuse(below(x1380, 1), at1381, "below 1")?;
            }
            "origin" => {
                refuse(!(x1380.is_string()), at1381, "not string")?;
                refuse(chars_below(x1380, 1), at1381, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1380, 256),
                    at1381,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1381.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1382, x1383) in v.as_object().into_iter().flatten() {
        let at1384 = &At::Key(at, k1382);
        match k1382.as_str() {
            "description" => {
                refuse(!(x1383.is_string()), at1384, "not string")?;
                refuse(
                    chars_above(x1383, 1024),
                    at1384,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1383, at1384)?;
            }
            "pushed" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            _ => {
                return at1384.fail("unknown field");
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
    for (k1385, x1386) in v.as_object().into_iter().flatten() {
        let at1387 = &At::Key(at, k1385);
        match k1385.as_str() {
            "system" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !(matches!(x1386.as_str(), Some("linux" | "windows" | "macos"))),
                    at1387,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !(matches!(x1386.as_str(), Some("x86_64" | "aarch64"))),
                    at1387,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !(matches!(x1386.as_str(), Some("plain" | "envd" | "agent"))),
                    at1387,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1386, at1387)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1386)), at1387, "not integer")?;
                refuse(below(x1386, 1), at1387, "below 1")?;
            }
            "format" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !(matches!(x1386.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1387,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !fits(&RE_4, x1386),
                    at1387,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1386, at1387)?;
            }
            "envd_version" => {
                check_envd_version(x1386, at1387)?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1386)), at1387, "not integer")?;
                refuse(below(x1386, 1), at1387, "below 1")?;
            }
            "copy" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(!fits(&RE_5, x1386), at1387, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1387.fail("unknown field");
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
    for (k1388, x1389) in v.as_object().into_iter().flatten() {
        let at1390 = &At::Key(at, k1388);
        match k1388.as_str() {
            "architecture" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !(matches!(x1389.as_str(), Some("x86_64" | "aarch64"))),
                    at1390,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !(matches!(x1389.as_str(), Some("firecracker" | "cloud-hv"))),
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
            "release" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(chars_below(x1389, 1), at1390, "shorter than 1 characters")?;
                refuse(chars_above(x1389, 64), at1390, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_25, x1389),
                    at1390,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1389)), at1390, "not integer")?;
                refuse(below(x1389, 1), at1390, "below 1")?;
            }
            "copy" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(!fits(&RE_5, x1389), at1390, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1390.fail("unknown field");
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
    for (k1391, x1392) in v.as_object().into_iter().flatten() {
        let at1393 = &At::Key(at, k1391);
        match k1391.as_str() {
            "name" => {
                check_tools_release_name(x1392, at1393)?;
            }
            "state" => {
                check_tools_release_state(x1392, at1393)?;
            }
            "images" => {
                refuse(!(x1392.is_array()), at1393, "not array")?;
                refuse(items_below(x1392, 1), at1393, "fewer than 1 items")?;
                refuse(items_above(x1392, 16), at1393, "more than 16 items")?;
                for (i, x1394) in x1392.as_array().into_iter().flatten().enumerate() {
                    let at1395 = &At::Index(at1393, i);
                    check_tools_image(x1394, at1395)?;
                }
            }
            "kernels" => {
                refuse(!(x1392.is_array()), at1393, "not array")?;
                refuse(items_above(x1392, 8), at1393, "more than 8 items")?;
                for (i, x1396) in x1392.as_array().into_iter().flatten().enumerate() {
                    let at1397 = &At::Index(at1393, i);
                    check_tools_kernel(x1396, at1397)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1392)), at1393, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1392)), at1393, "not integer")?;
                refuse(below(x1392, 1), at1393, "below 1")?;
            }
            _ => {
                return at1393.fail("unknown field");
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
    for (k1398, x1399) in v.as_object().into_iter().flatten() {
        let at1400 = &At::Key(at, k1398);
        match k1398.as_str() {
            "images" => {
                refuse(!(x1399.is_array()), at1400, "not array")?;
                refuse(items_below(x1399, 1), at1400, "fewer than 1 items")?;
                refuse(items_above(x1399, 16), at1400, "more than 16 items")?;
                for (i, x1401) in x1399.as_array().into_iter().flatten().enumerate() {
                    let at1402 = &At::Index(at1400, i);
                    check_tools_image(x1401, at1402)?;
                }
            }
            "kernels" => {
                refuse(!(x1399.is_array()), at1400, "not array")?;
                refuse(items_above(x1399, 8), at1400, "more than 8 items")?;
                for (i, x1403) in x1399.as_array().into_iter().flatten().enumerate() {
                    let at1404 = &At::Index(at1400, i);
                    check_tools_kernel(x1403, at1404)?;
                }
            }
            _ => {
                return at1400.fail("unknown field");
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
    for (k1405, x1406) in v.as_object().into_iter().flatten() {
        let at1407 = &At::Key(at, k1405);
        match k1405.as_str() {
            "releases" => {
                refuse(!(x1406.is_array()), at1407, "not array")?;
                refuse(items_above(x1406, 4096), at1407, "more than 4096 items")?;
                for (i, x1408) in x1406.as_array().into_iter().flatten().enumerate() {
                    let at1409 = &At::Index(at1407, i);
                    check_tools_release(x1408, at1409)?;
                }
            }
            _ => {
                return at1407.fail("unknown field");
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
    for (k1410, x1411) in v.as_object().into_iter().flatten() {
        let at1412 = &At::Key(at, k1410);
        match k1410.as_str() {
            "operation_id" => {
                refuse(!(x1411.is_string()), at1412, "not string")?;
                refuse(!fits(&RE_5, x1411), at1412, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1411.is_string()), at1412, "not string")?;
                refuse(!fits(&RE_5, x1411), at1412, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1411)), at1412, "not integer")?;
                refuse(below(x1411, 0), at1412, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1411, at1412)?;
            }
            "env" => {
                refuse(!(x1411.is_object()), at1412, "not object")?;
                refuse(fields_above(x1411, 128), at1412, "more than 128 fields")?;
                for (k1413, x1414) in x1411.as_object().into_iter().flatten() {
                    let at1415 = &At::Key(at1412, k1413);
                    refuse(!(x1414.is_string()), at1415, "not string")?;
                    refuse(
                        chars_above(x1414, 32768),
                        at1415,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1411.is_array()), at1412, "not array")?;
                refuse(items_above(x1411, 128), at1412, "more than 128 items")?;
                refuse(!unique(x1411), at1412, "items repeat")?;
                for (i, x1416) in x1411.as_array().into_iter().flatten().enumerate() {
                    let at1417 = &At::Index(at1412, i);
                    refuse(!(x1416.is_string()), at1417, "not string")?;
                    refuse(
                        chars_above(x1416, 256),
                        at1417,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1411)), at1412, "not integer")?;
                refuse(below(x1411, 0), at1412, "below 0")?;
                refuse(above(x1411, 4294967294), at1412, "above 4294967294")?;
            }
            _ => {
                return at1412.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1418, x1419) in v.as_object().into_iter().flatten() {
        let at1420 = &At::Key(at, k1418);
        match k1418.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1419)), at1420, "not integer")?;
                refuse(below(x1419, 1), at1420, "below 1")?;
                refuse(above(x1419, 32), at1420, "above 32")?;
            }
            _ => {
                return at1420.fail("unknown field");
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
    for (k1421, x1422) in v.as_object().into_iter().flatten() {
        let at1423 = &At::Key(at, k1421);
        match k1421.as_str() {
            "tenant_id" => {
                check_tenant_id(x1422, at1423)?;
            }
            "operation_id" => {
                check_operation_id(x1422, at1423)?;
            }
            "source" => {
                check_warm_source(x1422, at1423)?;
            }
            "key" => {
                check_warm_key(x1422, at1423)?;
            }
            _ => {
                return at1423.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1424, x1425) in v.as_object().into_iter().flatten() {
        let at1426 = &At::Key(at, k1424);
        match k1424.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1425, at1426)?;
            }
            _ => {
                return at1426.fail("unknown field");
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
    for (k1427, x1428) in v.as_object().into_iter().flatten() {
        let at1429 = &At::Key(at, k1427);
        match k1427.as_str() {
            "reason" => {
                refuse(!(x1428.is_string()), at1429, "not string")?;
                refuse(
                    !(matches!(
                        x1428.as_str(),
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
                    at1429,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1428.is_string()), at1429, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1428)), at1429, "not integer")?;
            }
            _ => {
                return at1429.fail("unknown field");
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
    for (k1430, x1431) in v.as_object().into_iter().flatten() {
        let at1432 = &At::Key(at, k1430);
        match k1430.as_str() {
            "state" => {
                check_warm_resolution_state(x1431, at1432)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1431, at1432).is_ok())
                    + usize::from(x1431.is_null());
                refuse(
                    matched != 1,
                    at1432,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1431.is_string()), at1432, "not string")?;
            }
            _ => {
                return at1432.fail("unknown field");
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
    for (k1433, x1434) in v.as_object().into_iter().flatten() {
        let at1435 = &At::Key(at, k1433);
        match k1433.as_str() {
            "tenant_id" => {
                check_tenant_id(x1434, at1435)?;
            }
            "source" => {
                check_warm_source(x1434, at1435)?;
            }
            _ => {
                return at1435.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1436, x1437) in v.as_object().into_iter().flatten() {
        let at1438 = &At::Key(at, k1436);
        match k1436.as_str() {
            "kind" => {
                refuse(!(x1437.is_string()), at1438, "not string")?;
                refuse(
                    !(matches!(x1437.as_str(), Some("restore"))),
                    at1438,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1437.is_string()), at1438, "not string")?;
                refuse(chars_below(x1437, 1), at1438, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1437, 256),
                    at1438,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1438.fail("unknown field");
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
    for (k1439, x1440) in v.as_object().into_iter().flatten() {
        let at1441 = &At::Key(at, k1439);
        match k1439.as_str() {
            "tenant_id" => {
                check_tenant_id(x1440, at1441)?;
            }
            "sandbox_ids" => {
                refuse(!(x1440.is_array()), at1441, "not array")?;
                refuse(items_below(x1440, 1), at1441, "fewer than 1 items")?;
                refuse(items_above(x1440, 64), at1441, "more than 64 items")?;
                refuse(!unique(x1440), at1441, "items repeat")?;
                for (i, x1442) in x1440.as_array().into_iter().flatten().enumerate() {
                    let at1443 = &At::Index(at1441, i);
                    check_sandbox_id(x1442, at1443)?;
                }
            }
            _ => {
                return at1441.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1444, x1445) in v.as_object().into_iter().flatten() {
        let at1446 = &At::Key(at, k1444);
        match k1444.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1445, at1446)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1445, at1446)?;
            }
            _ => {
                return at1446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1447, x1448) in v.as_object().into_iter().flatten() {
        let at1449 = &At::Key(at, k1447);
        match k1447.as_str() {
            "results" => {
                refuse(!(x1448.is_array()), at1449, "not array")?;
                for (i, x1450) in x1448.as_array().into_iter().flatten().enumerate() {
                    let at1451 = &At::Index(at1449, i);
                    check_warm_stock_kill_result(x1450, at1451)?;
                }
            }
            _ => {
                return at1449.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1452, x1453) in v.as_object().into_iter().flatten() {
        let at1454 = &At::Key(at, k1452);
        match k1452.as_str() {
            "sandboxes" => {
                refuse(!(x1453.is_array()), at1454, "not array")?;
                refuse(items_above(x1453, 1024), at1454, "more than 1024 items")?;
                for (i, x1455) in x1453.as_array().into_iter().flatten().enumerate() {
                    let at1456 = &At::Index(at1454, i);
                    check_warm_stock_listed(x1455, at1456)?;
                }
            }
            "truncated" => {
                refuse(!(x1453.is_boolean()), at1454, "not boolean")?;
            }
            _ => {
                return at1454.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1457, x1458) in v.as_object().into_iter().flatten() {
        let at1459 = &At::Key(at, k1457);
        match k1457.as_str() {
            "tenant_id" => {
                check_tenant_id(x1458, at1459)?;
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
    for (k1460, x1461) in v.as_object().into_iter().flatten() {
        let at1462 = &At::Key(at, k1460);
        match k1460.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1461, at1462)?;
            }
            "node" => {
                check_node_id(x1461, at1462)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1461)), at1462, "not integer")?;
                refuse(below(x1461, 0), at1462, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1461.is_boolean()), at1462, "not boolean")?;
            }
            _ => {
                return at1462.fail("unknown field");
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
    for (k1463, x1464) in v.as_object().into_iter().flatten() {
        let at1465 = &At::Key(at, k1463);
        match k1463.as_str() {
            "tenant_id" => {
                check_tenant_id(x1464, at1465)?;
            }
            "template" => {
                refuse(!(x1464.is_string()), at1465, "not string")?;
                refuse(chars_below(x1464, 1), at1465, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1464, 256),
                    at1465,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1464, at1465)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1464, at1465).is_ok())
                    + usize::from(x1464.is_null());
                refuse(
                    matched != 1,
                    at1465,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1465.fail("unknown field");
            }
        }
    }
    Ok(())
}

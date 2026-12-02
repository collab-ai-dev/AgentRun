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
        &RE_23, &RE_24, &RE_25,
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
static RE_20: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_21: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,19})$").ok());
static RE_22: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$").ok());
static RE_23: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9A-Za-z._+-]+$").ok());
static RE_24: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_25: LazyLock<Option<Regex>> =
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
    for (k217, x218) in v.as_object().into_iter().flatten() {
        let at219 = &At::Key(at, k217);
        match k217.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x218)), at219, "not integer")?;
                refuse(below(x218, 0), at219, "below 0")?;
                refuse(above(x218, 1000), at219, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x218)), at219, "not integer")?;
                refuse(below(x218, 0), at219, "below 0")?;
                refuse(above(x218, 1000), at219, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x218)), at219, "not integer")?;
                refuse(below(x218, 0), at219, "below 0")?;
                refuse(above(x218, 1000), at219, "above 1000")?;
            }
            _ => {
                return at219.fail("unknown field");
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
    for (k220, x221) in v.as_object().into_iter().flatten() {
        let at222 = &At::Key(at, k220);
        match k220.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x221)), at222, "not integer")?;
                refuse(below(x221, 0), at222, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x221)), at222, "not integer")?;
                refuse(below(x221, 0), at222, "below 0")?;
            }
            "rescued" => {
                refuse(!(x221.is_boolean()), at222, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x221.is_boolean()), at222, "not boolean")?;
            }
            _ => {
                return at222.fail("unknown field");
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
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            _ => {
                return at225.fail("unknown field");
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
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "pid" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 1), at228, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 0), at228, "below 0")?;
            }
            "state" => {
                refuse(!(x227.is_string()), at228, "not string")?;
                refuse(chars_above(x227, 1), at228, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x227.is_string()), at228, "not string")?;
                refuse(chars_above(x227, 64), at228, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 0), at228, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 0), at228, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, 0), at228, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x227)), at228, "not integer")?;
                refuse(below(x227, -1000), at228, "below -1000")?;
                refuse(above(x227, 1000), at228, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x227.is_string()), at228, "not string")?;
                refuse(chars_above(x227, 256), at228, "longer than 256 characters")?;
            }
            _ => {
                return at228.fail("unknown field");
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
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "seq" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "trigger" => {
                refuse(!(x230.is_string()), at231, "not string")?;
                refuse(
                    !(matches!(x230.as_str(), Some("timer" | "event"))),
                    at231,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "truncated" => {
                refuse(!(x230.is_boolean()), at231, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x230, at231)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x230, at231)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x230, at231)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x230, at231)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "top" => {
                refuse(!(x230.is_array()), at231, "not array")?;
                refuse(items_above(x230, 64), at231, "more than 64 items")?;
                for (i, x232) in x230.as_array().into_iter().flatten().enumerate() {
                    let at233 = &At::Index(at231, i);
                    check_guest_diagnostic_process(x232, at233)?;
                }
            }
            "kills" => {
                refuse(!(x230.is_array()), at231, "not array")?;
                refuse(items_above(x230, 32), at231, "more than 32 items")?;
                for (i, x234) in x230.as_array().into_iter().flatten().enumerate() {
                    let at235 = &At::Index(at231, i);
                    check_guest_oom_kill(x234, at235)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x230.is_array()), at231, "not array")?;
                refuse(items_above(x230, 32), at231, "more than 32 items")?;
                for (i, x236) in x230.as_array().into_iter().flatten().enumerate() {
                    let at237 = &At::Index(at231, i);
                    refuse(!(x236.is_string()), at237, "not string")?;
                    refuse(chars_above(x236, 256), at237, "longer than 256 characters")?;
                }
            }
            _ => {
                return at231.fail("unknown field");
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
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            _ => {
                return at240.fail("unknown field");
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
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "point" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(
                    !(matches!(x242.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at243,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(
                    !(matches!(
                        x242.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at243,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(
                    !(matches!(
                        x242.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at243,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            _ => {
                return at243.fail("unknown field");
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
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "egress_mode" => {
                check_egress_mode(x245, at246)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 1), at246, "below 1")?;
            }
            _ => {
                return at246.fail("unknown field");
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
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "pid" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 1), at249, "below 1")?;
            }
            "process" => {
                refuse(!(x248.is_string()), at249, "not string")?;
                refuse(chars_above(x248, 64), at249, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "scope" => {
                refuse(!(x248.is_string()), at249, "not string")?;
                refuse(
                    !(matches!(x248.as_str(), Some("cgroup" | "guest" | "early"))),
                    at249,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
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
    for (k250, x251) in v.as_object().into_iter().flatten() {
        let at252 = &At::Key(at, k250);
        match k250.as_str() {
            "name" => {
                refuse(!(x251.is_string()), at252, "not string")?;
                refuse(chars_below(x251, 1), at252, "shorter than 1 characters")?;
                refuse(chars_above(x251, 128), at252, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x251.is_boolean()), at252, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x251)), at252, "not integer")?;
                refuse(below(x251, 0), at252, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x251)), at252, "not integer")?;
                refuse(below(x251, 0), at252, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x251, at252)?;
            }
            _ => {
                return at252.fail("unknown field");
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
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, -1), at255, "below -1")?;
                refuse(above(x254, 255), at255, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x254.is_boolean()), at255, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x254.is_boolean()), at255, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            _ => {
                return at255.fail("unknown field");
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
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "expect_tenancy" => {
                check_tenancy(x257, at258)?;
            }
            "target" => {
                check_node_instance_key(x257, at258)?;
            }
            "operation_id" => {
                check_operation_id(x257, at258)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
            }
            _ => {
                return at258.fail("unknown field");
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
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "owner" => {
                check_node_instance_key(x260, at261)?;
            }
            "tenancy" => {
                check_tenancy(x260, at261)?;
            }
            "operation_id" => {
                check_operation_id(x260, at261)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
            }
            _ => {
                return at261.fail("unknown field");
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
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "commit" => {
                check_archive_commit_request(x263, at264)?;
            }
            "handoff" => {
                check_handoff_plan(x263, at264)?;
            }
            "peers" => {
                check_peer_held(x263, at264)?;
            }
            "source_ms" => {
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
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "owner" => {
                check_node_instance_key(x266, at267)?;
            }
            "tenancy" => {
                check_tenancy(x266, at267)?;
            }
            "operation_id" => {
                check_operation_id(x266, at267)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x266, at267)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x266, at267).is_ok())
                    + usize::from(x266.is_null());
                refuse(
                    matched != 1,
                    at267,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x266, at267).is_ok())
                    + usize::from(x266.is_null());
                refuse(
                    matched != 1,
                    at267,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at267.fail("unknown field");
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
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "kind" => {
                refuse(!(x269.is_string()), at270, "not string")?;
                refuse(
                    !(matches!(x269.as_str(), Some("paused"))),
                    at270,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at270.fail("unknown field");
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
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "migration_id" => {
                check_operation_id(x272, at273)?;
            }
            "target" => {
                check_node_instance_key(x272, at273)?;
            }
            "restore_operation_id" => {
                check_operation_id(x272, at273)?;
            }
            "mode" => {
                check_handoff_mode(x272, at273)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, 60), at273, "below 60")?;
                refuse(above(x272, 3600), at273, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, 2), at273, "below 2")?;
                refuse(above(x272, 16), at273, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, 1), at273, "below 1")?;
                refuse(above(x272, 86400), at273, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x272, at273)?;
            }
            _ => {
                return at273.fail("unknown field");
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
    for (k274, x275) in v.as_object().into_iter().flatten() {
        let at276 = &At::Key(at, k274);
        match k274.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x275, at276)?;
            }
            "migration_id" => {
                check_operation_id(x275, at276)?;
            }
            "source" => {
                check_node_instance_key(x275, at276)?;
            }
            "artifact_id" => {
                check_artifact_id(x275, at276)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x275, at276)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x275, at276)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x275) || x275.is_null()),
                    at276,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x275, at276).is_ok())
                    + usize::from(x275.is_null());
                refuse(
                    matched != 1,
                    at276,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
            }
            "attempts" => {
                refuse(!(x275.is_array()), at276, "not array")?;
                for (i, x277) in x275.as_array().into_iter().flatten().enumerate() {
                    let at278 = &At::Index(at276, i);
                    check_handoff_attempt(x277, at278)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x275, at276)?;
            }
            "anchor" => {
                check_sandbox_anchor(x275, at276)?;
            }
            "peers" => {
                check_peer_held(x275, at276)?;
            }
            _ => {
                return at276.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k279, x280) in v.as_object().into_iter().flatten() {
        let at281 = &At::Key(at, k279);
        match k279.as_str() {
            "recoveries" => {
                refuse(!(x280.is_array()), at281, "not array")?;
                for (i, x282) in x280.as_array().into_iter().flatten().enumerate() {
                    let at283 = &At::Index(at281, i);
                    check_handoff_recovery(x282, at283)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x280, at281).is_ok())
                    + usize::from(x280.is_null());
                refuse(
                    matched != 1,
                    at281,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at281.fail("unknown field");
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
    for (k284, x285) in v.as_object().into_iter().flatten() {
        let at286 = &At::Key(at, k284);
        match k284.as_str() {
            "operation_digest" => {
                check_manifest_digest(x285, at286)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x285, at286)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x285, at286)?;
            }
            "network_authority" => {
                check_node_network_authority(x285, at286)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x285)), at286, "not integer")?;
                refuse(below(x285, 1), at286, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x285, at286)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x285, at286)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x285, at286)?;
            }
            _ => {
                return at286.fail("unknown field");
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
    for (k287, x288) in v.as_object().into_iter().flatten() {
        let at289 = &At::Key(at, k287);
        match k287.as_str() {
            "migration_id" => {
                check_operation_id(x288, at289)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x288, at289)?;
            }
            "artifact_id" => {
                check_artifact_id(x288, at289)?;
            }
            "round" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 1), at289, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x288, at289)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x288, at289)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x288, at289)?;
            }
            _ => {
                return at289.fail("unknown field");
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
    for (k290, x291) in v.as_object().into_iter().flatten() {
        let at292 = &At::Key(at, k290);
        match k290.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 1), at292, "below 1")?;
                refuse(above(x291, 32), at292, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 1), at292, "below 1")?;
                refuse(above(x291, 65536), at292, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 1), at292, "below 1")?;
                refuse(above(x291, 60000), at292, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x291)), at292, "not integer")?;
                refuse(below(x291, 1), at292, "below 1")?;
                refuse(above(x291, 600), at292, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x291, at292)?;
            }
            _ => {
                return at292.fail("unknown field");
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
    for (k293, x294) in v.as_object().into_iter().flatten() {
        let at295 = &At::Key(at, k293);
        match k293.as_str() {
            "kind" => {
                refuse(!(x294.is_string()), at295, "not string")?;
                refuse(
                    !(matches!(x294.as_str(), Some("running"))),
                    at295,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x294)), at295, "not integer")?;
                refuse(below(x294, 1), at295, "below 1")?;
                refuse(above(x294, 3600), at295, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x294, at295)?;
            }
            _ => {
                return at295.fail("unknown field");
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
    for (k296, x297) in v.as_object().into_iter().flatten() {
        let at298 = &At::Key(at, k296);
        match k296.as_str() {
            "artifact_id" => {
                check_artifact_id(x297, at298)?;
            }
            "kind" => {
                check_artifact_kind(x297, at298)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x297, at298)?;
            }
            "tenant_id" => {
                check_tenant_id(x297, at298)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x297.is_string()), at298, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x297.is_string()), at298, "not string")?;
                refuse(chars_below(x297, 1), at298, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x297, at298)?;
            }
            "agent_wire" => {
                check_agent_wire(x297, at298)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x297, at298).is_ok())
                    + usize::from(x297.is_null());
                refuse(
                    matched != 1,
                    at298,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x297, at298)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 1), at298, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 1), at298, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x297)), at298, "not integer")?;
                refuse(below(x297, 1), at298, "below 1")?;
            }
            "root" => {
                check_blob_digest(x297, at298)?;
            }
            "holders" => {
                refuse(!(x297.is_array()), at298, "not array")?;
                refuse(items_below(x297, 1), at298, "fewer than 1 items")?;
                refuse(items_above(x297, 16), at298, "more than 16 items")?;
                for (i, x299) in x297.as_array().into_iter().flatten().enumerate() {
                    let at300 = &At::Index(at298, i);
                    check_peer_holder(x299, at300)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x297, at298).is_ok())
                    + usize::from(x297.is_null());
                refuse(
                    matched != 1,
                    at298,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x297, at298).is_ok())
                    + usize::from(x297.is_null());
                refuse(
                    matched != 1,
                    at298,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at298.fail("unknown field");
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
    for (k301, x302) in v.as_object().into_iter().flatten() {
        let at303 = &At::Key(at, k301);
        match k301.as_str() {
            "kind" => {
                refuse(!(x302.is_string()), at303, "not string")?;
                refuse(
                    !(matches!(x302.as_str(), Some("http"))),
                    at303,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x302)), at303, "not integer")?;
                refuse(below(x302, 1), at303, "below 1")?;
                refuse(above(x302, 65535), at303, "above 65535")?;
            }
            "path" => {
                refuse(!(x302.is_string()), at303, "not string")?;
                refuse(
                    chars_above(x302, 2048),
                    at303,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_6, x302), at303, "does not match ^/")?;
            }
            _ => {
                return at303.fail("unknown field");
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
    for (k304, x305) in v.as_object().into_iter().flatten() {
        let at306 = &At::Key(at, k304);
        match k304.as_str() {
            "artifacts" => {
                refuse(!(x305.is_array()), at306, "not array")?;
                for (i, x307) in x305.as_array().into_iter().flatten().enumerate() {
                    let at308 = &At::Index(at306, i);
                    check_internal_artifact_record(x307, at308)?;
                }
            }
            _ => {
                return at306.fail("unknown field");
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
    for (k309, x310) in v.as_object().into_iter().flatten() {
        let at311 = &At::Key(at, k309);
        match k309.as_str() {
            "artifact_id" => {
                check_artifact_id(x310, at311)?;
            }
            "tenant_id" => {
                check_tenant_id(x310, at311)?;
            }
            "created_by" => {
                refuse(!(x310.is_string()), at311, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x310, at311)?;
            }
            "state" => {
                check_artifact_state(x310, at311)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x310.is_string() || x310.is_null()),
                    at311,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x310.is_string() || x310.is_null()),
                    at311,
                    "not string or null",
                )?;
                refuse(chars_below(x310, 1), at311, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x310) || x310.is_null()),
                    at311,
                    "not integer or null",
                )?;
                refuse(below(x310, 1), at311, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x310) || x310.is_null()),
                    at311,
                    "not integer or null",
                )?;
                refuse(below(x310, 1), at311, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x310) || x310.is_null()),
                    at311,
                    "not integer or null",
                )?;
                refuse(below(x310, 1), at311, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 0), at311, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x310.is_array()), at311, "not array")?;
                refuse(!unique(x310), at311, "items repeat")?;
                for (i, x312) in x310.as_array().into_iter().flatten().enumerate() {
                    let at313 = &At::Index(at311, i);
                    refuse(!(x312.is_string()), at313, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x310, at311)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x310, at311)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x310.is_array()), at311, "not array")?;
                refuse(!unique(x310), at311, "items repeat")?;
                for (i, x314) in x310.as_array().into_iter().flatten().enumerate() {
                    let at315 = &At::Index(at311, i);
                    check_origin_object_name(x314, at315)?;
                }
            }
            "grants" => {
                refuse(!(x310.is_array()), at311, "not array")?;
                refuse(items_above(x310, 1024), at311, "more than 1024 items")?;
                refuse(!unique(x310), at311, "items repeat")?;
                for (i, x316) in x310.as_array().into_iter().flatten().enumerate() {
                    let at317 = &At::Index(at311, i);
                    check_tenant_id(x316, at317)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x310, at311).is_ok())
                    + usize::from(x310.is_null());
                refuse(
                    matched != 1,
                    at311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x310) || x310.is_null()),
                    at311,
                    "not integer or null",
                )?;
                refuse(below(x310, 1), at311, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x310) || x310.is_null()),
                    at311,
                    "not integer or null",
                )?;
            }
            "purges" => {
                refuse(!(x310.is_array()), at311, "not array")?;
                for (i, x318) in x310.as_array().into_iter().flatten().enumerate() {
                    let at319 = &At::Index(at311, i);
                    check_artifact_purge(x318, at319)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
            }
            _ => {
                return at311.fail("unknown field");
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
    for (k320, x321) in v.as_object().into_iter().flatten() {
        let at322 = &At::Key(at, k320);
        match k320.as_str() {
            "code" => {
                check_internal_error_code(x321, at322)?;
            }
            "message" => {
                refuse(!(x321.is_string()), at322, "not string")?;
            }
            "retryable" => {
                refuse(!(x321.is_boolean()), at322, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x321.is_string()), at322, "not string")?;
                refuse(!fits(&RE_5, x321), at322, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at322.fail("unknown field");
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
    for (k323, x324) in v.as_object().into_iter().flatten() {
        let at325 = &At::Key(at, k323);
        match k323.as_str() {
            "slot" => {
                refuse(!(is_integer(x324)), at325, "not integer")?;
                refuse(below(x324, 0), at325, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x324, at325)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x324, at325).is_ok())
                    + usize::from(x324.is_null());
                refuse(
                    matched != 1,
                    at325,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x324, at325).is_ok())
                    + usize::from(x324.is_null());
                refuse(
                    matched != 1,
                    at325,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x324.is_array()), at325, "not array")?;
                refuse(items_above(x324, 8), at325, "more than 8 items")?;
                for (i, x326) in x324.as_array().into_iter().flatten().enumerate() {
                    let at327 = &At::Index(at325, i);
                    check_node_instance_key(x326, at327)?;
                }
            }
            "labels" => {
                refuse(!(x324.is_object()), at325, "not object")?;
                for (k328, x329) in x324.as_object().into_iter().flatten() {
                    let at330 = &At::Key(at325, k328);
                    refuse(!(x329.is_string()), at330, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x324, at325)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x324, at325)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x324, at325).is_ok())
                    + usize::from(x324.is_null());
                refuse(
                    matched != 1,
                    at325,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x324, at325)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x324, at325)?;
            }
            _ => {
                return at325.fail("unknown field");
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
    for (k331, x332) in v.as_object().into_iter().flatten() {
        let at333 = &At::Key(at, k331);
        match k331.as_str() {
            "operation_id" => {
                check_operation_id(x332, at333)?;
            }
            "tenant_id" => {
                check_tenant_id(x332, at333)?;
            }
            "idempotency_key" => {
                refuse(!(x332.is_string()), at333, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x332, at333)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x332, at333).is_ok())
                    + usize::from(x332.is_null());
                refuse(
                    matched != 1,
                    at333,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x332, at333)?;
            }
            "status" => {
                check_operation_status(x332, at333)?;
            }
            "phase" => {
                check_operation_phase(x332, at333)?;
            }
            "revision" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 1), at333, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x332, at333)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x332, at333).is_ok())
                    + usize::from(x332.is_null());
                refuse(
                    matched != 1,
                    at333,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x332, at333).is_ok())
                    + usize::from(x332.is_null());
                refuse(
                    matched != 1,
                    at333,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x332, at333).is_ok())
                    + usize::from(x332.is_null());
                refuse(
                    matched != 1,
                    at333,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x332, at333).is_ok())
                    + usize::from(x332.is_null());
                refuse(
                    matched != 1,
                    at333,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x332.is_array()), at333, "not array")?;
                for (i, x334) in x332.as_array().into_iter().flatten().enumerate() {
                    let at335 = &At::Index(at333, i);
                    check_internal_operation_child(x334, at335)?;
                }
            }
            "result" => {
                refuse(
                    !(x332.is_object() || x332.is_null()),
                    at333,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x332, at333).is_ok())
                    + usize::from(x332.is_null());
                refuse(
                    matched != 1,
                    at333,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x332) || x332.is_null()),
                    at333,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
            }
            _ => {
                return at333.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x337) || x337.is_null()),
                    at338,
                    "not integer or null",
                )?;
                refuse(below(x337, 1), at338, "below 1")?;
                refuse(above(x337, 604800), at338, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x337, at338)?;
            }
            "auto_resume" => {
                refuse(!(x337.is_boolean()), at338, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x337, at338)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
                refuse(above(x337, 604800), at338, "above 604800")?;
            }
            _ => {
                return at338.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_local_only_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "kind" => {
                refuse(!(x340.is_string()), at341, "not string")?;
                refuse(
                    !(matches!(x340.as_str(), Some("local_only"))),
                    at341,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at341.fail("unknown field");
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
    for (k342, x343) in v.as_object().into_iter().flatten() {
        let at344 = &At::Key(at, k342);
        match k342.as_str() {
            "mode" => {
                check_mem_resize_mode(x343, at344)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
                refuse(below(x343, 1), at344, "below 1")?;
            }
            _ => {
                return at344.fail("unknown field");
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
    for (k345, x346) in v.as_object().into_iter().flatten() {
        let at347 = &At::Key(at, k345);
        match k345.as_str() {
            "document_digest" => {
                check_manifest_digest(x346, at347)?;
            }
            _ => {
                return at347.fail("unknown field");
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
    for (k348, x349) in v.as_object().into_iter().flatten() {
        let at350 = &At::Key(at, k348);
        match k348.as_str() {
            "code" => {
                refuse(!(x349.is_string()), at350, "not string")?;
                refuse(
                    !(matches!(x349.as_str(), Some("migration_failed"))),
                    at350,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x349, at350)?;
            }
            "message" => {
                refuse(!(x349.is_string()), at350, "not string")?;
            }
            "retryable" => {
                refuse(!(x349.is_boolean()), at350, "not boolean")?;
            }
            _ => {
                return at350.fail("unknown field");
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
    for (k351, x352) in v.as_object().into_iter().flatten() {
        let at353 = &At::Key(at, k351);
        match k351.as_str() {
            "reason" => {
                check_migration_reason(x352, at353)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x352, at353).is_ok())
                    + usize::from(x352.is_null());
                refuse(
                    matched != 1,
                    at353,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x352.is_string()), at353, "not string")?;
                refuse(
                    chars_above(x352, 4096),
                    at353,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at353.fail("unknown field");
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
    for (k354, x355) in v.as_object().into_iter().flatten() {
        let at356 = &At::Key(at, k354);
        match k354.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x355, at356)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x355, at356).is_ok()) + usize::from(x355.is_null());
                refuse(
                    matched != 1,
                    at356,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x355, at356).is_ok()) + usize::from(x355.is_null());
                refuse(
                    matched != 1,
                    at356,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x355, at356)?;
            }
            _ => {
                return at356.fail("unknown field");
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
    for (k357, x358) in v.as_object().into_iter().flatten() {
        let at359 = &At::Key(at, k357);
        match k357.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x358, at359).is_ok())
                    + usize::from(x358.is_null());
                refuse(
                    matched != 1,
                    at359,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x358, at359).is_ok())
                    + usize::from(x358.is_null());
                refuse(
                    matched != 1,
                    at359,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at359.fail("unknown field");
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
    for (k360, x361) in v.as_object().into_iter().flatten() {
        let at362 = &At::Key(at, k360);
        match k360.as_str() {
            "migration_id" => {
                check_operation_id(x361, at362)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x361, at362)?;
            }
            "status" => {
                check_operation_status(x361, at362)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x361, at362).is_ok())
                    + usize::from(x361.is_null());
                refuse(
                    matched != 1,
                    at362,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x361, at362).is_ok()) + usize::from(x361.is_null());
                refuse(
                    matched != 1,
                    at362,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x361, at362).is_ok()) + usize::from(x361.is_null());
                refuse(
                    matched != 1,
                    at362,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x361, at362).is_ok())
                    + usize::from(x361.is_null());
                refuse(
                    matched != 1,
                    at362,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x361, at362).is_ok())
                    + usize::from(x361.is_null());
                refuse(
                    matched != 1,
                    at362,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x361, at362).is_ok())
                    + usize::from(x361.is_null());
                refuse(
                    matched != 1,
                    at362,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x361)), at362, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x361)), at362, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x361)), at362, "not integer")?;
            }
            _ => {
                return at362.fail("unknown field");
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
    for (k363, x364) in v.as_object().into_iter().flatten() {
        let at365 = &At::Key(at, k363);
        match k363.as_str() {
            "run_id" => {
                refuse(!(x364.is_string()), at365, "not string")?;
                refuse(!fits(&RE_5, x364), at365, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x364.is_string()), at365, "not string")?;
                refuse(!fits(&RE_5, x364), at365, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x364)), at365, "not integer")?;
                refuse(below(x364, 1), at365, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x364)), at365, "not integer")?;
                refuse(below(x364, 1), at365, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x364)), at365, "not integer")?;
                refuse(below(x364, 1), at365, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x364)), at365, "not integer")?;
                refuse(below(x364, 1), at365, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x364)), at365, "not integer")?;
                refuse(below(x364, 1), at365, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x364, at365)?;
            }
            "active_digest" => {
                check_manifest_digest(x364, at365)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x364)), at365, "not integer")?;
            }
            "failure" => {
                refuse(!(x364.is_string()), at365, "not string")?;
                refuse(
                    chars_above(x364, 4096),
                    at365,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at365.fail("unknown field");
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
    for (k366, x367) in v.as_object().into_iter().flatten() {
        let at368 = &At::Key(at, k366);
        match k366.as_str() {
            "egress_connect_v4" => {
                refuse(!(x367.is_boolean()), at368, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x367.is_boolean()), at368, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x367.is_boolean()), at368, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x367.is_array()), at368, "not array")?;
                refuse(!unique(x367), at368, "items repeat")?;
                for (i, x369) in x367.as_array().into_iter().flatten().enumerate() {
                    let at370 = &At::Index(at368, i);
                    refuse(!(x369.is_string()), at370, "not string")?;
                    refuse(
                        !(matches!(x369.as_str(), Some("ipv4" | "ipv6"))),
                        at370,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x367.is_boolean()), at368, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x367)), at368, "not integer")?;
                refuse(below(x367, 576), at368, "below 576")?;
                refuse(above(x367, 65535), at368, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x367)), at368, "not integer")?;
                refuse(below(x367, 1), at368, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x367)), at368, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x367)), at368, "not integer")?;
            }
            _ => {
                return at368.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k371, x372) in v.as_object().into_iter().flatten() {
        let at373 = &At::Key(at, k371);
        match k371.as_str() {
            "servers" => {
                refuse(!(x372.is_array()), at373, "not array")?;
                refuse(items_below(x372, 1), at373, "fewer than 1 items")?;
                refuse(items_above(x372, 3), at373, "more than 3 items")?;
                refuse(!unique(x372), at373, "items repeat")?;
                for (i, x374) in x372.as_array().into_iter().flatten().enumerate() {
                    let at375 = &At::Index(at373, i);
                    check_network_dns_server(x374, at375)?;
                }
            }
            _ => {
                return at373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "address" => {
                refuse(!(x377.is_string()), at378, "not string")?;
                refuse(chars_below(x377, 2), at378, "shorter than 2 characters")?;
                refuse(chars_above(x377, 45), at378, "longer than 45 characters")?;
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
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "egress_mode" => {
                check_egress_mode(x380, at381)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x380, at381)?;
            }
            "policy" => {
                check_network_policy_selection(x380, at381)?;
            }
            "dns" => {
                check_network_dns(x380, at381)?;
            }
            _ => {
                return at381.fail("unknown field");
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
    for (k382, x383) in v.as_object().into_iter().flatten() {
        let at384 = &At::Key(at, k382);
        match k382.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x383, at384)?;
            }
            "rules" => {
                refuse(!(x383.is_array()), at384, "not array")?;
                refuse(items_below(x383, 1), at384, "fewer than 1 items")?;
                refuse(items_above(x383, 1024), at384, "more than 1024 items")?;
                for (i, x385) in x383.as_array().into_iter().flatten().enumerate() {
                    let at386 = &At::Index(at384, i);
                    check_network_policy_rule(x385, at386)?;
                }
            }
            _ => {
                return at384.fail("unknown field");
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
    for (k387, x388) in v.as_object().into_iter().flatten() {
        let at389 = &At::Key(at, k387);
        match k387.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 0), at389, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x388, at389)?;
            }
            "restrictions" => {
                refuse(!(x388.is_array()), at389, "not array")?;
                refuse(items_above(x388, 16), at389, "more than 16 items")?;
                refuse(!unique(x388), at389, "items repeat")?;
                for (i, x390) in x388.as_array().into_iter().flatten().enumerate() {
                    let at391 = &At::Index(at389, i);
                    check_network_policy_pin(x390, at391)?;
                }
            }
            "grants" => {
                refuse(!(x388.is_array()), at389, "not array")?;
                refuse(items_above(x388, 16), at389, "more than 16 items")?;
                refuse(!unique(x388), at389, "items repeat")?;
                for (i, x392) in x388.as_array().into_iter().flatten().enumerate() {
                    let at393 = &At::Index(at389, i);
                    check_network_policy_pin(x392, at393)?;
                }
            }
            "inline_digest" => {
                refuse(!(x388.is_string()), at389, "not string")?;
                refuse(
                    !fits(&RE_3, x388),
                    at389,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at389.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k394, x395) in v.as_object().into_iter().flatten() {
        let at396 = &At::Key(at, k394);
        match k394.as_str() {
            "tenant_id" => {
                check_tenant_id(x395, at396)?;
            }
            "digest" => {
                check_manifest_digest(x395, at396)?;
            }
            _ => {
                return at396.fail("unknown field");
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
    for (k397, x398) in v.as_object().into_iter().flatten() {
        let at399 = &At::Key(at, k397);
        match k397.as_str() {
            "tenant_id" => {
                check_tenant_id(x398, at399)?;
            }
            "epoch" => {
                refuse(!(x398.is_string()), at399, "not string")?;
                refuse(!fits(&RE_5, x398), at399, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x398, at399)?;
            }
            "after" => {
                refuse(!(is_integer(x398)), at399, "not integer")?;
                refuse(below(x398, 0), at399, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x398)), at399, "not integer")?;
                refuse(below(x398, 0), at399, "below 0")?;
            }
            _ => {
                return at399.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k400, x401) in v.as_object().into_iter().flatten() {
        let at402 = &At::Key(at, k400);
        match k400.as_str() {
            "allow" => {
                check_network_policy_allow(x401, at402)?;
            }
            "deny" => {
                refuse(!(x401.is_array()), at402, "not array")?;
                refuse(items_above(x401, 1024), at402, "more than 1024 items")?;
                for (i, x403) in x401.as_array().into_iter().flatten().enumerate() {
                    let at404 = &At::Index(at402, i);
                    check_network_policy_rule(x403, at404)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x401, at402)?;
            }
            _ => {
                return at402.fail("unknown field");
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
    for (k405, x406) in v.as_object().into_iter().flatten() {
        let at407 = &At::Key(at, k405);
        match k405.as_str() {
            "tenant_id" => {
                check_tenant_id(x406, at407)?;
            }
            "reference" => {
                check_network_policy_reference(x406, at407)?;
            }
            "content_digest" => {
                refuse(!(x406.is_string()), at407, "not string")?;
                refuse(
                    !fits(&RE_3, x406),
                    at407,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x406, at407)?;
            }
            "revision" => {
                refuse(!(is_integer(x406)), at407, "not integer")?;
                refuse(below(x406, 1), at407, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x406.is_string()), at407, "not string")?;
                refuse(!fits(&RE_5, x406), at407, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at407.fail("unknown field");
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
    for (k408, x409) in v.as_object().into_iter().flatten() {
        let at410 = &At::Key(at, k408);
        match k408.as_str() {
            "reference" => {
                check_network_policy_reference(x409, at410)?;
            }
            "content_digest" => {
                refuse(!(x409.is_string()), at410, "not string")?;
                refuse(
                    !fits(&RE_3, x409),
                    at410,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at410.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "first" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 1), at413, "below 1")?;
                refuse(above(x412, 65535), at413, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 1), at413, "below 1")?;
                refuse(above(x412, 65535), at413, "above 65535")?;
            }
            _ => {
                return at413.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "metadata" => {
                check_network_policy_metadata(x415, at416)?;
            }
            "document" => {
                check_network_policy_document(x415, at416)?;
            }
            _ => {
                return at416.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k417, x418) in v.as_object().into_iter().flatten() {
        let at419 = &At::Key(at, k417);
        match k417.as_str() {
            "policy_id" => {
                check_network_policy_id(x418, at419)?;
            }
            "version" => {
                check_network_policy_version(x418, at419)?;
            }
            _ => {
                return at419.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k420, x421) in v.as_object().into_iter().flatten() {
        let at422 = &At::Key(at, k420);
        match k420.as_str() {
            "domains" => {
                refuse(!(x421.is_array()), at422, "not array")?;
                refuse(items_below(x421, 1), at422, "fewer than 1 items")?;
                refuse(items_above(x421, 16384), at422, "more than 16384 items")?;
                for (i, x423) in x421.as_array().into_iter().flatten().enumerate() {
                    let at424 = &At::Index(at422, i);
                    refuse(!(x423.is_string()), at424, "not string")?;
                    refuse(chars_below(x423, 1), at424, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x423, 1024),
                        at424,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x421.is_array()), at422, "not array")?;
                refuse(items_below(x421, 1), at422, "fewer than 1 items")?;
                refuse(items_above(x421, 16384), at422, "more than 16384 items")?;
                for (i, x425) in x421.as_array().into_iter().flatten().enumerate() {
                    let at426 = &At::Index(at422, i);
                    refuse(!(x425.is_string()), at426, "not string")?;
                    refuse(chars_below(x425, 1), at426, "shorter than 1 characters")?;
                    refuse(chars_above(x425, 64), at426, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x421, at422)?;
            }
            "ports" => {
                refuse(!(x421.is_array()), at422, "not array")?;
                refuse(items_below(x421, 1), at422, "fewer than 1 items")?;
                refuse(items_above(x421, 1024), at422, "more than 1024 items")?;
                for (i, x427) in x421.as_array().into_iter().flatten().enumerate() {
                    let at428 = &At::Index(at422, i);
                    check_network_policy_port_range(x427, at428)?;
                }
            }
            _ => {
                return at422.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k429, x430) in v.as_object().into_iter().flatten() {
        let at431 = &At::Key(at, k429);
        match k429.as_str() {
            "restrictions" => {
                refuse(!(x430.is_array()), at431, "not array")?;
                refuse(items_above(x430, 16), at431, "more than 16 items")?;
                refuse(!unique(x430), at431, "items repeat")?;
                for (i, x432) in x430.as_array().into_iter().flatten().enumerate() {
                    let at433 = &At::Index(at431, i);
                    check_network_policy_reference(x432, at433)?;
                }
            }
            "grants" => {
                refuse(!(x430.is_array()), at431, "not array")?;
                refuse(items_above(x430, 16), at431, "more than 16 items")?;
                refuse(!unique(x430), at431, "items repeat")?;
                for (i, x434) in x430.as_array().into_iter().flatten().enumerate() {
                    let at435 = &At::Index(at431, i);
                    check_network_policy_reference(x434, at435)?;
                }
            }
            "inline" => {
                check_network_policy_document(x430, at431)?;
            }
            _ => {
                return at431.fail("unknown field");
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
    for (k436, x437) in v.as_object().into_iter().flatten() {
        let at438 = &At::Key(at, k436);
        match k436.as_str() {
            "tenant_id" => {
                check_tenant_id(x437, at438)?;
            }
            "cursor" => {
                check_network_policy_cursor(x437, at438)?;
            }
            "limit" => {
                refuse(!(is_integer(x437)), at438, "not integer")?;
                refuse(below(x437, 1), at438, "below 1")?;
                refuse(above(x437, 128), at438, "above 128")?;
            }
            "required" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                refuse(items_above(x437, 16), at438, "more than 16 items")?;
                for (i, x439) in x437.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at438, i);
                    check_network_policy_reference(x439, at440)?;
                }
            }
            _ => {
                return at438.fail("unknown field");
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
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "cursor" => {
                check_network_policy_cursor(x442, at443)?;
            }
            "has_more" => {
                refuse(!(x442.is_boolean()), at443, "not boolean")?;
            }
            "reset" => {
                refuse(!(x442.is_boolean()), at443, "not boolean")?;
            }
            "changes" => {
                refuse(!(x442.is_array()), at443, "not array")?;
                refuse(items_above(x442, 128), at443, "more than 128 items")?;
                for (i, x444) in x442.as_array().into_iter().flatten().enumerate() {
                    let at445 = &At::Index(at443, i);
                    check_network_policy_metadata(x444, at445)?;
                }
            }
            "required" => {
                refuse(!(x442.is_array()), at443, "not array")?;
                refuse(items_above(x442, 16), at443, "more than 16 items")?;
                for (i, x446) in x442.as_array().into_iter().flatten().enumerate() {
                    let at447 = &At::Index(at443, i);
                    check_network_policy_record(x446, at447)?;
                }
            }
            _ => {
                return at443.fail("unknown field");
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
    for (k448, x449) in v.as_object().into_iter().flatten() {
        let at450 = &At::Key(at, k448);
        match k448.as_str() {
            "instance" => {
                check_node_instance_key(x449, at450)?;
            }
            "probe" => {
                check_node_probe(x449, at450)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x449)), at450, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x449.is_string()), at450, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x449)), at450, "not integer")?;
                refuse(below(x449, 1), at450, "below 1")?;
            }
            _ => {
                return at450.fail("unknown field");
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
    for (k451, x452) in v.as_object().into_iter().flatten() {
        let at453 = &At::Key(at, k451);
        match k451.as_str() {
            "migration_id" => {
                check_operation_id(x452, at453)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x452, at453)?;
            }
            "tenancy" => {
                check_tenancy(x452, at453)?;
            }
            "held" => {
                check_held_artifact_descriptor(x452, at453)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x452)), at453, "not integer")?;
                refuse(below(x452, 0), at453, "below 0")?;
            }
            _ => {
                return at453.fail("unknown field");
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
    for (k454, x455) in v.as_object().into_iter().flatten() {
        let at456 = &At::Key(at, k454);
        match k454.as_str() {
            "artifact_id" => {
                check_artifact_id(x455, at456)?;
            }
            "already_held" => {
                refuse(!(x455.is_boolean()), at456, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x455)), at456, "not integer")?;
                refuse(below(x455, 0), at456, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x455)), at456, "not integer")?;
                refuse(below(x455, 0), at456, "below 0")?;
            }
            _ => {
                return at456.fail("unknown field");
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
    for (k457, x458) in v.as_object().into_iter().flatten() {
        let at459 = &At::Key(at, k457);
        match k457.as_str() {
            "migration_id" => {
                check_operation_id(x458, at459)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x458, at459)?;
            }
            "memory_chain" => {
                check_blob_digest(x458, at459)?;
            }
            "holders" => {
                refuse(!(x458.is_array()), at459, "not array")?;
                refuse(items_below(x458, 1), at459, "fewer than 1 items")?;
                refuse(items_above(x458, 16), at459, "more than 16 items")?;
                for (i, x460) in x458.as_array().into_iter().flatten().enumerate() {
                    let at461 = &At::Index(at459, i);
                    check_peer_holder(x460, at461)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x458)), at459, "not integer")?;
                refuse(below(x458, 0), at459, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x458, at459)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x458, at459)?;
            }
            _ => {
                return at459.fail("unknown field");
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
    for (k462, x463) in v.as_object().into_iter().flatten() {
        let at464 = &At::Key(at, k462);
        match k462.as_str() {
            "objects" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 0), at464, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 0), at464, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 0), at464, "below 0")?;
            }
            _ => {
                return at464.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k465, x466) in v.as_object().into_iter().flatten() {
        let at467 = &At::Key(at, k465);
        match k465.as_str() {
            "tenant_id" => {
                check_tenant_id(x466, at467)?;
            }
            _ => {
                return at467.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k468, x469) in v.as_object().into_iter().flatten() {
        let at470 = &At::Key(at, k468);
        match k468.as_str() {
            "artifact_id" => {
                check_artifact_id(x469, at470)?;
            }
            "dropped" => {
                refuse(!(x469.is_boolean()), at470, "not boolean")?;
            }
            _ => {
                return at470.fail("unknown field");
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
    for (k471, x472) in v.as_object().into_iter().flatten() {
        let at473 = &At::Key(at, k471);
        match k471.as_str() {
            "kind" => {
                refuse(!(x472.is_string()), at473, "not string")?;
                refuse(
                    !(matches!(x472.as_str(), Some("boot_configured"))),
                    at473,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x472.is_string()), at473, "not string")?;
                refuse(chars_below(x472, 1), at473, "shorter than 1 characters")?;
                refuse(chars_above(x472, 256), at473, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x472, at473)?;
            }
            "mounts" => {
                refuse(!(x472.is_array()), at473, "not array")?;
                refuse(items_above(x472, 64), at473, "more than 64 items")?;
                for (i, x474) in x472.as_array().into_iter().flatten().enumerate() {
                    let at475 = &At::Index(at473, i);
                    check_node_mount_declaration(x474, at475)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x472, at473)?;
            }
            "toolkit_mounts" => {
                refuse(!(x472.is_array()), at473, "not array")?;
                refuse(items_above(x472, 8), at473, "more than 8 items")?;
                for (i, x476) in x472.as_array().into_iter().flatten().enumerate() {
                    let at477 = &At::Index(at473, i);
                    check_node_toolkit_mount(x476, at477)?;
                }
            }
            "export_path" => {
                refuse(!(x472.is_string()), at473, "not string")?;
                refuse(chars_below(x472, 2), at473, "shorter than 2 characters")?;
                refuse(
                    chars_above(x472, 4096),
                    at473,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x472, at473)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x472)), at473, "not integer")?;
                refuse(below(x472, 1), at473, "below 1")?;
                refuse(above(x472, 32), at473, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x472, at473)?;
            }
            _ => {
                return at473.fail("unknown field");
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
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 0), at480, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 0), at480, "below 0")?;
            }
            _ => {
                return at480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "kind" => {
                refuse(!(x482.is_string()), at483, "not string")?;
                refuse(
                    !(matches!(x482.as_str(), Some("boot_registered"))),
                    at483,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x482, at483)?;
            }
            "application" => {
                check_template_start(x482, at483)?;
            }
            "mounts" => {
                refuse(!(x482.is_array()), at483, "not array")?;
                refuse(items_above(x482, 64), at483, "more than 64 items")?;
                for (i, x484) in x482.as_array().into_iter().flatten().enumerate() {
                    let at485 = &At::Index(at483, i);
                    check_node_mount_declaration(x484, at485)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x482, at483)?;
            }
            "toolkit_mounts" => {
                refuse(!(x482.is_array()), at483, "not array")?;
                refuse(items_above(x482, 8), at483, "more than 8 items")?;
                for (i, x486) in x482.as_array().into_iter().flatten().enumerate() {
                    let at487 = &At::Index(at483, i);
                    check_node_toolkit_mount(x486, at487)?;
                }
            }
            "export_path" => {
                refuse(!(x482.is_string()), at483, "not string")?;
                refuse(chars_below(x482, 2), at483, "shorter than 2 characters")?;
                refuse(
                    chars_above(x482, 4096),
                    at483,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x482.is_array()), at483, "not array")?;
                refuse(items_above(x482, 16), at483, "more than 16 items")?;
                for (i, x488) in x482.as_array().into_iter().flatten().enumerate() {
                    let at489 = &At::Index(at483, i);
                    refuse(!(x488.is_string()), at489, "not string")?;
                    refuse(chars_below(x488, 2), at489, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x488, 4096),
                        at489,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x482, at483)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x482)), at483, "not integer")?;
                refuse(below(x482, 1), at483, "below 1")?;
                refuse(above(x482, 32), at483, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x482, at483)?;
            }
            _ => {
                return at483.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k490, x491) in v.as_object().into_iter().flatten() {
        let at492 = &At::Key(at, k490);
        match k490.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x491, at492)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x491, at492).is_ok())
                    + usize::from(x491.is_null());
                refuse(
                    matched != 1,
                    at492,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at492.fail("unknown field");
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
    for (k493, x494) in v.as_object().into_iter().flatten() {
        let at495 = &At::Key(at, k493);
        match k493.as_str() {
            "instance_uid" => {
                refuse(!(x494.is_string()), at495, "not string")?;
                refuse(!fits(&RE_5, x494), at495, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at495.fail("unknown field");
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
    for (k496, x497) in v.as_object().into_iter().flatten() {
        let at498 = &At::Key(at, k496);
        match k496.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x497, at498)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x497, at498).is_ok())
                    + usize::from(x497.is_null());
                refuse(
                    matched != 1,
                    at498,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x497, at498)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x497, at498).is_ok())
                    + usize::from(x497.is_null());
                refuse(
                    matched != 1,
                    at498,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x497, at498)?;
            }
            _ => {
                return at498.fail("unknown field");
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
    for (k499, x500) in v.as_object().into_iter().flatten() {
        let at501 = &At::Key(at, k499);
        match k499.as_str() {
            "restore_format" => {
                check_restore_format(x500, at501)?;
            }
            "cpu_template" => {
                refuse(!(x500.is_string()), at501, "not string")?;
                refuse(chars_below(x500, 1), at501, "shorter than 1 characters")?;
            }
            _ => {
                return at501.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k502, x503) in v.as_object().into_iter().flatten() {
        let at504 = &At::Key(at, k502);
        match k502.as_str() {
            "mode" => {
                check_condemnation_mode(x503, at504)?;
            }
            "candidates" => {
                refuse(!(x503.is_array()), at504, "not array")?;
                refuse(items_above(x503, 50000), at504, "more than 50000 items")?;
                refuse(!unique(x503), at504, "items repeat")?;
                for (i, x505) in x503.as_array().into_iter().flatten().enumerate() {
                    let at506 = &At::Index(at504, i);
                    check_origin_object_key(x505, at506)?;
                }
            }
            _ => {
                return at504.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k507, x508) in v.as_object().into_iter().flatten() {
        let at509 = &At::Key(at, k507);
        match k507.as_str() {
            "instance" => {
                check_node_instance_key(x508, at509)?;
            }
            "claimed" => {
                refuse(!(x508.is_array()), at509, "not array")?;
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

fn check_node_contact_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k512, x513) in v.as_object().into_iter().flatten() {
        let at514 = &At::Key(at, k512);
        match k512.as_str() {
            "instance" => {
                check_node_instance_key(x513, at514)?;
            }
            "cell_id" => {
                refuse(!(x513.is_string()), at514, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x513)), at514, "not integer")?;
                refuse(below(x513, 1), at514, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x513)), at514, "not integer")?;
            }
            _ => {
                return at514.fail("unknown field");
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
    for (k515, x516) in v.as_object().into_iter().flatten() {
        let at517 = &At::Key(at, k515);
        match k515.as_str() {
            "vendor" => {
                refuse(!(x516.is_string()), at517, "not string")?;
            }
            "family" => {
                refuse(!(x516.is_string()), at517, "not string")?;
            }
            "model" => {
                refuse(!(x516.is_string()), at517, "not string")?;
            }
            "meltdown" => {
                refuse(!(x516.is_string()), at517, "not string")?;
                refuse(chars_below(x516, 1), at517, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x516.is_string()), at517, "not string")?;
                refuse(chars_below(x516, 1), at517, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x516.is_array()), at517, "not array")?;
                refuse(items_above(x516, 32), at517, "more than 32 items")?;
                refuse(!unique(x516), at517, "items repeat")?;
                for (i, x518) in x516.as_array().into_iter().flatten().enumerate() {
                    let at519 = &At::Index(at517, i);
                    refuse(!(x518.is_string()), at519, "not string")?;
                    refuse(chars_below(x518, 1), at519, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at517.fail("unknown field");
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
    for (k520, x521) in v.as_object().into_iter().flatten() {
        let at522 = &At::Key(at, k520);
        match k520.as_str() {
            "request_id" => {
                refuse(!(x521.is_string()), at522, "not string")?;
                refuse(!fits(&RE_5, x521), at522, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x521, at522)?;
            }
            "resources" => {
                check_resource_request(x521, at522)?;
            }
            "workload" => {
                check_node_workload(x521, at522)?;
            }
            "not_after" => {
                refuse(!(is_integer(x521)), at522, "not integer")?;
                refuse(below(x521, 0), at522, "below 0")?;
            }
            _ => {
                return at522.fail("unknown field");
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
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "outcome" => {
                check_node_create_outcome(x524, at525)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x524, at525).is_ok())
                    + usize::from(x524.is_null());
                refuse(
                    matched != 1,
                    at525,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x524, at525).is_ok())
                    + usize::from(x524.is_null());
                refuse(
                    matched != 1,
                    at525,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x524, at525).is_ok())
                    + usize::from(x524.is_null());
                refuse(
                    matched != 1,
                    at525,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x524, at525).is_ok())
                    + usize::from(x524.is_null());
                refuse(
                    matched != 1,
                    at525,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x524, at525).is_ok())
                    + usize::from(x524.is_null());
                refuse(
                    matched != 1,
                    at525,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at525.fail("unknown field");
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
    for (k526, x527) in v.as_object().into_iter().flatten() {
        let at528 = &At::Key(at, k526);
        match k526.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x527)), at528, "not integer")?;
                refuse(below(x527, 0), at528, "below 0")?;
            }
            _ => {
                return at528.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k529, x530) in v.as_object().into_iter().flatten() {
        let at531 = &At::Key(at, k529);
        match k529.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x530, at531)?;
            }
            _ => {
                return at531.fail("unknown field");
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
    for (k532, x533) in v.as_object().into_iter().flatten() {
        let at534 = &At::Key(at, k532);
        match k532.as_str() {
            "instance_uid" => {
                refuse(!(x533.is_string()), at534, "not string")?;
                refuse(!fits(&RE_5, x533), at534, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x533, at534)?;
            }
            "execution_id" => {
                check_execution_id(x533, at534)?;
            }
            _ => {
                return at534.fail("unknown field");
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
    for (k535, x536) in v.as_object().into_iter().flatten() {
        let at537 = &At::Key(at, k535);
        match k535.as_str() {
            "egress_mode" => {
                check_egress_mode(x536, at537)?;
            }
            "policy_digest" => {
                refuse(!(x536.is_string()), at537, "not string")?;
                refuse(
                    !fits(&RE_3, x536),
                    at537,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x536.is_array()), at537, "not array")?;
                refuse(!unique(x536), at537, "items repeat")?;
                for (i, x538) in x536.as_array().into_iter().flatten().enumerate() {
                    let at539 = &At::Index(at537, i);
                    check_node_network_requirement(x538, at539)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x536)), at537, "not integer")?;
                refuse(below(x536, 1), at537, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x536, at537)?;
            }
            "policy" => {
                check_network_policy_binding(x536, at537)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x536)), at537, "not integer")?;
                refuse(below(x536, 1), at537, "below 1")?;
            }
            "dns" => {
                check_network_dns(x536, at537)?;
            }
            _ => {
                return at537.fail("unknown field");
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
    for (k540, x541) in v.as_object().into_iter().flatten() {
        let at542 = &At::Key(at, k540);
        match k540.as_str() {
            "toolkit" => {
                check_artifact_id(x541, at542)?;
            }
            "name" => {
                refuse(!(x541.is_string()), at542, "not string")?;
                refuse(
                    !fits(&RE_9, x541),
                    at542,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x541, at542)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x541)), at542, "not integer")?;
                refuse(below(x541, 1), at542, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x541)), at542, "not integer")?;
                refuse(below(x541, 0), at542, "below 0")?;
                refuse(above(x541, 23), at542, "above 23")?;
            }
            _ => {
                return at542.fail("unknown field");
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
    for (k543, x544) in v.as_object().into_iter().flatten() {
        let at545 = &At::Key(at, k543);
        match k543.as_str() {
            "tenant_id" => {
                check_tenant_id(x544, at545)?;
            }
            "toolkit" => {
                check_artifact_id(x544, at545)?;
            }
            "name" => {
                refuse(!(x544.is_string()), at545, "not string")?;
                refuse(
                    !fits(&RE_9, x544),
                    at545,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x544, at545)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x544)), at545, "not integer")?;
                refuse(below(x544, 1), at545, "below 1")?;
            }
            _ => {
                return at545.fail("unknown field");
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
    for (k546, x547) in v.as_object().into_iter().flatten() {
        let at548 = &At::Key(at, k546);
        match k546.as_str() {
            "mutation" => {
                check_node_mutation_request(x547, at548)?;
            }
            "artifact_id" => {
                check_artifact_id(x547, at548)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 0), at548, "below 0")?;
                refuse(above(x547, 16), at548, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x547, at548)?;
            }
            "memory_compression" => {
                check_memory_compression(x547, at548)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 100), at548, "below 100")?;
                refuse(above(x547, 600000), at548, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x547.is_boolean()), at548, "not boolean")?;
            }
            _ => {
                return at548.fail("unknown field");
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
    for (k549, x550) in v.as_object().into_iter().flatten() {
        let at551 = &At::Key(at, k549);
        match k549.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x550, at551)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x550, at551)?;
            }
            "execution_id" => {
                check_execution_id(x550, at551)?;
            }
            "continuation" => {
                check_parent_continuation(x550, at551)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x550, at551)?;
            }
            _ => {
                return at551.fail("unknown field");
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
    for (k552, x553) in v.as_object().into_iter().flatten() {
        let at554 = &At::Key(at, k552);
        match k552.as_str() {
            "migration_id" => {
                check_operation_id(x553, at554)?;
            }
            "template_ref" => {
                refuse(!(x553.is_string()), at554, "not string")?;
                refuse(chars_below(x553, 1), at554, "shorter than 1 characters")?;
                refuse(chars_above(x553, 256), at554, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x553, at554)?;
            }
            "egress_mode" => {
                check_egress_mode(x553, at554)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x553)), at554, "not integer")?;
                refuse(below(x553, 1), at554, "below 1")?;
                refuse(above(x553, 86400), at554, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x553.is_object()), at554, "not object")?;
                for (k555, x556) in x553.as_object().into_iter().flatten() {
                    let at557 = &At::Key(at554, k555);
                    refuse(!(is_integer(x556)), at557, "not integer")?;
                    refuse(below(x556, 1), at557, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x553.is_array()), at554, "not array")?;
                refuse(items_above(x553, 24), at554, "more than 24 items")?;
                for (i, x558) in x553.as_array().into_iter().flatten().enumerate() {
                    let at559 = &At::Index(at554, i);
                    check_pushed_toolkit(x558, at559)?;
                }
            }
            _ => {
                return at554.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k560, x561) in v.as_object().into_iter().flatten() {
        let at562 = &At::Key(at, k560);
        match k560.as_str() {
            "migration_id" => {
                check_operation_id(x561, at562)?;
            }
            "held_before" => {
                refuse(!(x561.is_boolean()), at562, "not boolean")?;
            }
            _ => {
                return at562.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k563, x564) in v.as_object().into_iter().flatten() {
        let at565 = &At::Key(at, k563);
        match k563.as_str() {
            "migration_id" => {
                check_operation_id(x564, at565)?;
            }
            _ => {
                return at565.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k566, x567) in v.as_object().into_iter().flatten() {
        let at568 = &At::Key(at, k566);
        match k566.as_str() {
            "released" => {
                refuse(!(x567.is_boolean()), at568, "not boolean")?;
            }
            _ => {
                return at568.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k569, x570) in v.as_object().into_iter().flatten() {
        let at571 = &At::Key(at, k569);
        match k569.as_str() {
            "node_id" => {
                check_node_id(x570, at571)?;
            }
            "instance_uid" => {
                check_instance_uid(x570, at571)?;
            }
            _ => {
                return at571.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k572, x573) in v.as_object().into_iter().flatten() {
        let at574 = &At::Key(at, k572);
        match k572.as_str() {
            "mutation" => {
                check_node_mutation_request(x573, at574)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x573, at574).is_ok())
                    + usize::from(x573.is_null());
                refuse(
                    matched != 1,
                    at574,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at574.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k575, x576) in v.as_object().into_iter().flatten() {
        let at577 = &At::Key(at, k575);
        match k575.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x576, at577)?;
            }
            "capture" => {
                check_node_live_fs_capture(x576, at577)?;
            }
            _ => {
                return at577.fail("unknown field");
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
    for (k578, x579) in v.as_object().into_iter().flatten() {
        let at580 = &At::Key(at, k578);
        match k578.as_str() {
            "request_id" => {
                refuse(!(x579.is_string()), at580, "not string")?;
                refuse(!fits(&RE_5, x579), at580, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x579, at580)?;
            }
            "operation_id" => {
                check_operation_id(x579, at580)?;
            }
            "operation_digest" => {
                check_manifest_digest(x579, at580)?;
            }
            "slot" => {
                refuse(!(is_integer(x579)), at580, "not integer")?;
                refuse(below(x579, 0), at580, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x579, at580)?;
            }
            "tenant_id" => {
                check_tenant_id(x579, at580)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x579, at580)?;
            }
            "resources" => {
                check_resource_request(x579, at580)?;
            }
            "class" => {
                check_sandbox_class(x579, at580)?;
            }
            "limits" => {
                check_sandbox_limits(x579, at580)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x579, at580)?;
            }
            "network" => {
                check_node_network_input(x579, at580)?;
            }
            "labels" => {
                refuse(!(x579.is_object()), at580, "not object")?;
                for (k581, x582) in x579.as_object().into_iter().flatten() {
                    let at583 = &At::Key(at580, k581);
                    refuse(!(x582.is_string()), at583, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x579, at580)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x579, at580)?;
            }
            "archive_target" => {
                check_archive_target(x579, at580)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x579, at580)?;
            }
            _ => {
                return at580.fail("unknown field");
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
    for (k584, x585) in v.as_object().into_iter().flatten() {
        let at586 = &At::Key(at, k584);
        match k584.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x585, at586)?;
            }
            "slot" => {
                refuse(!(is_integer(x585)), at586, "not integer")?;
                refuse(below(x585, 0), at586, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x585, at586).is_ok())
                    + usize::from(x585.is_null());
                refuse(
                    matched != 1,
                    at586,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x585, at586).is_ok())
                    + usize::from(x585.is_null());
                refuse(
                    matched != 1,
                    at586,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at586.fail("unknown field");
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
    for (k587, x588) in v.as_object().into_iter().flatten() {
        let at589 = &At::Key(at, k587);
        match k587.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x588, at589)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x588)), at589, "not integer")?;
                refuse(below(x588, 2), at589, "below 2")?;
                refuse(above(x588, 1048576), at589, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x588.is_boolean()), at589, "not boolean")?;
            }
            _ => {
                return at589.fail("unknown field");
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
    for (k590, x591) in v.as_object().into_iter().flatten() {
        let at592 = &At::Key(at, k590);
        match k590.as_str() {
            "name" => {
                refuse(!(x591.is_string()), at592, "not string")?;
                refuse(chars_above(x591, 32), at592, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x591),
                    at592,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x591.is_string()), at592, "not string")?;
                refuse(chars_below(x591, 2), at592, "shorter than 2 characters")?;
                refuse(
                    chars_above(x591, 4096),
                    at592,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x591, at592)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x591, at592)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x591, at592)?;
            }
            "cache" => {
                refuse(!(x591.is_boolean()), at592, "not boolean")?;
            }
            _ => {
                return at592.fail("unknown field");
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
    for (k593, x594) in v.as_object().into_iter().flatten() {
        let at595 = &At::Key(at, k593);
        match k593.as_str() {
            "dax" => {
                check_node_mount_dax(x594, at595)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x594, at595)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
                refuse(below(x594, 1), at595, "below 1")?;
                refuse(above(x594, 64), at595, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
                refuse(below(x594, 1), at595, "below 1")?;
                refuse(above(x594, 32768), at595, "above 32768")?;
            }
            _ => {
                return at595.fail("unknown field");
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
    for (k596, x597) in v.as_object().into_iter().flatten() {
        let at598 = &At::Key(at, k596);
        match k596.as_str() {
            "kind" => {
                check_node_mount_source_kind(x597, at598)?;
            }
            "path" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(chars_below(x597, 1), at598, "shorter than 1 characters")?;
                refuse(
                    chars_above(x597, 4096),
                    at598,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(chars_below(x597, 1), at598, "shorter than 1 characters")?;
                refuse(chars_above(x597, 107), at598, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(chars_below(x597, 1), at598, "shorter than 1 characters")?;
                refuse(chars_above(x597, 512), at598, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(chars_above(x597, 64), at598, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x597),
                    at598,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(chars_below(x597, 1), at598, "shorter than 1 characters")?;
                refuse(chars_above(x597, 256), at598, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x597.is_object()), at598, "not object")?;
                for (k599, x600) in x597.as_object().into_iter().flatten() {
                    let at601 = &At::Key(at598, k599);
                    refuse(!(x600.is_string()), at601, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 1), at598, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x597, at598)?;
            }
            "owner" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(
                    !fits(&RE_13, x597),
                    at598,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 0), at598, "below 0")?;
                refuse(above(x597, 4095), at598, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x597, at598)?;
            }
            "subpath" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(chars_below(x597, 1), at598, "shorter than 1 characters")?;
                refuse(chars_above(x597, 512), at598, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(
                    !fits(&RE_8, x597),
                    at598,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at598.fail("unknown field");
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
    for (k602, x603) in v.as_object().into_iter().flatten() {
        let at604 = &At::Key(at, k602);
        match k602.as_str() {
            "request_id" => {
                refuse(!(x603.is_string()), at604, "not string")?;
                refuse(!fits(&RE_5, x603), at604, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x603, at604)?;
            }
            "operation_digest" => {
                check_manifest_digest(x603, at604)?;
            }
            "tenant_id" => {
                check_tenant_id(x603, at604)?;
            }
            _ => {
                return at604.fail("unknown field");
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
    for (k605, x606) in v.as_object().into_iter().flatten() {
        let at607 = &At::Key(at, k605);
        match k605.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x606)), at607, "not integer")?;
                refuse(below(x606, 0), at607, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x606, at607)?;
            }
            _ => {
                return at607.fail("unknown field");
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
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "egress_mode" => {
                check_egress_mode(x609, at610)?;
            }
            "required_capabilities" => {
                refuse(!(x609.is_array()), at610, "not array")?;
                refuse(!unique(x609), at610, "items repeat")?;
                for (i, x611) in x609.as_array().into_iter().flatten().enumerate() {
                    let at612 = &At::Index(at610, i);
                    check_node_network_requirement(x611, at612)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 1), at610, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x609, at610)?;
            }
            "policy" => {
                check_network_policy_binding(x609, at610)?;
            }
            "inline" => {
                check_network_policy_document(x609, at610)?;
            }
            "dns" => {
                check_network_dns(x609, at610)?;
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k613, x614) in v.as_object().into_iter().flatten() {
        let at615 = &At::Key(at, k613);
        match k613.as_str() {
            "tenant_id" => {
                check_tenant_id(x614, at615)?;
            }
            "required" => {
                refuse(!(x614.is_array()), at615, "not array")?;
                refuse(items_above(x614, 16), at615, "more than 16 items")?;
                refuse(!unique(x614), at615, "items repeat")?;
                for (i, x616) in x614.as_array().into_iter().flatten().enumerate() {
                    let at617 = &At::Index(at615, i);
                    check_network_policy_reference(x616, at617)?;
                }
            }
            _ => {
                return at615.fail("unknown field");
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
    for (k618, x619) in v.as_object().into_iter().flatten() {
        let at620 = &At::Key(at, k618);
        match k618.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x619, at620)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x619)), at620, "not integer")?;
                refuse(below(x619, 0), at620, "below 0")?;
            }
            "revoked" => {
                refuse(!(x619.is_boolean()), at620, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x619, at620)?;
            }
            _ => {
                return at620.fail("unknown field");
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
    for (k621, x622) in v.as_object().into_iter().flatten() {
        let at623 = &At::Key(at, k621);
        match k621.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x622)), at623, "not integer")?;
                refuse(below(x622, 1), at623, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x622, at623)?;
            }
            "created_at" => {
                refuse(!(is_integer(x622)), at623, "not integer")?;
            }
            _ => {
                return at623.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k624, x625) in v.as_object().into_iter().flatten() {
        let at626 = &At::Key(at, k624);
        match k624.as_str() {
            "notices" => {
                refuse(!(x625.is_array()), at626, "not array")?;
                refuse(items_below(x625, 1), at626, "fewer than 1 items")?;
                refuse(items_above(x625, 1024), at626, "more than 1024 items")?;
                for (i, x627) in x625.as_array().into_iter().flatten().enumerate() {
                    let at628 = &At::Index(at626, i);
                    check_node_notice_request(x627, at628)?;
                }
            }
            _ => {
                return at626.fail("unknown field");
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
    for (k629, x630) in v.as_object().into_iter().flatten() {
        let at631 = &At::Key(at, k629);
        match k629.as_str() {
            "notices" => {
                refuse(!(x630.is_array()), at631, "not array")?;
                for (i, x632) in x630.as_array().into_iter().flatten().enumerate() {
                    let at633 = &At::Index(at631, i);
                    check_node_notice(x632, at633)?;
                }
            }
            _ => {
                return at631.fail("unknown field");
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
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "kind" => {
                check_node_notice_kind(x635, at636)?;
            }
            "subject" => {
                refuse(!(x635.is_string()), at636, "not string")?;
                refuse(chars_below(x635, 1), at636, "shorter than 1 characters")?;
                refuse(chars_above(x635, 128), at636, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x635, at636)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x635, at636).is_ok())
                    + usize::from(x635.is_null());
                refuse(
                    matched != 1,
                    at636,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x635, at636)?;
            }
            _ => {
                return at636.fail("unknown field");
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
    for (k637, x638) in v.as_object().into_iter().flatten() {
        let at639 = &At::Key(at, k637);
        match k637.as_str() {
            "operation_id" => {
                check_operation_id(x638, at639)?;
            }
            "disposition_url" => {
                refuse(!(x638.is_string()), at639, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x638, at639)?;
            }
            _ => {
                return at639.fail("unknown field");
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
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "operation_id" => {
                check_operation_id(x641, at642)?;
            }
            "disposition" => {
                check_disposition(x641, at642)?;
            }
            "phase" => {
                check_node_operation_phase(x641, at642)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x641)), at642, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at642.fail("unknown field");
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
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "mutation" => {
                check_node_mutation_request(x644, at645)?;
            }
            "kind" => {
                check_pause_kind(x644, at645)?;
            }
            "retention" => {
                check_pause_retention(x644, at645)?;
            }
            "reuse" => {
                check_snapshot_reuse(x644, at645)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 1), at645, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x644, at645)?;
            }
            "memory_compression" => {
                check_memory_compression(x644, at645)?;
            }
            "handoff" => {
                check_handoff_plan(x644, at645)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 100), at645, "below 100")?;
                refuse(above(x644, 600000), at645, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x644.is_boolean()), at645, "not boolean")?;
            }
            _ => {
                return at645.fail("unknown field");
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
    for (k646, x647) in v.as_object().into_iter().flatten() {
        let at648 = &At::Key(at, k646);
        match k646.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x647, at648)?;
            }
            "source_execution_id" => {
                check_execution_id(x647, at648)?;
            }
            "tenancy" => {
                check_tenancy(x647, at648)?;
            }
            "state" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(
                    !(matches!(x647.as_str(), Some("paused_local_ready"))),
                    at648,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x647, at648)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x647, at648)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
            }
            _ => {
                return at648.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k649, x650) in v.as_object().into_iter().flatten() {
        let at651 = &At::Key(at, k649);
        match k649.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x650)), at651, "not integer")?;
            }
            "outcome" => {
                refuse(!(x650.is_string()), at651, "not string")?;
                refuse(
                    !(matches!(x650.as_str(), Some("unreachable"))),
                    at651,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at651.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k652, x653) in v.as_object().into_iter().flatten() {
        let at654 = &At::Key(at, k652);
        match k652.as_str() {
            "class" => {
                check_node_publication_failure_class(x653, at654)?;
            }
            "reason" => {
                refuse(!(x653.is_string()), at654, "not string")?;
            }
            _ => {
                return at654.fail("unknown field");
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
    for (k655, x656) in v.as_object().into_iter().flatten() {
        let at657 = &At::Key(at, k655);
        match k655.as_str() {
            "operation_id" => {
                check_operation_id(x656, at657)?;
            }
            "fence" => {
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
    for (k658, x659) in v.as_object().into_iter().flatten() {
        let at660 = &At::Key(at, k658);
        match k658.as_str() {
            "artifact_id" => {
                check_artifact_id(x659, at660)?;
            }
            "operation_id" => {
                check_operation_id(x659, at660)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x659, at660).is_ok())
                    + usize::from(x659.is_null());
                refuse(
                    matched != 1,
                    at660,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x659, at660).is_ok())
                    + usize::from(x659.is_null());
                refuse(
                    matched != 1,
                    at660,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x659)), at660, "not integer")?;
                refuse(below(x659, 0), at660, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x659, at660)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x659) || x659.is_null()),
                    at660,
                    "not integer or null",
                )?;
                refuse(below(x659, 1), at660, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x659) || x659.is_null()),
                    at660,
                    "not integer or null",
                )?;
                refuse(below(x659, 1), at660, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x659) || x659.is_null()),
                    at660,
                    "not integer or null",
                )?;
                refuse(below(x659, 1), at660, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x659.is_string() || x659.is_null()),
                    at660,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x659, at660).is_ok())
                    + usize::from(x659.is_null());
                refuse(
                    matched != 1,
                    at660,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x659, at660).is_ok())
                    + usize::from(x659.is_null());
                refuse(
                    matched != 1,
                    at660,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x659.is_array()), at660, "not array")?;
                refuse(items_above(x659, 4096), at660, "more than 4096 items")?;
                for (i, x661) in x659.as_array().into_iter().flatten().enumerate() {
                    let at662 = &At::Index(at660, i);
                    check_object_copy_ref(x661, at662)?;
                }
            }
            "object_digests" => {
                refuse(!(x659.is_array()), at660, "not array")?;
                refuse(!unique(x659), at660, "items repeat")?;
                for (i, x663) in x659.as_array().into_iter().flatten().enumerate() {
                    let at664 = &At::Index(at660, i);
                    check_origin_object_name(x663, at664)?;
                }
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x659, at660).is_ok())
                    + usize::from(x659.is_null());
                refuse(
                    matched != 1,
                    at660,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x659, at660)?;
            }
            _ => {
                return at660.fail("unknown field");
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
    for (k665, x666) in v.as_object().into_iter().flatten() {
        let at667 = &At::Key(at, k665);
        match k665.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x666, at667)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x666, at667)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x666, at667)?;
            }
            "start" => {
                check_template_start(x666, at667)?;
            }
            "memory_compression" => {
                check_memory_compression(x666, at667)?;
            }
            "tools" => {
                check_template_tools(x666, at667)?;
            }
            _ => {
                return at667.fail("unknown field");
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
    for (k668, x669) in v.as_object().into_iter().flatten() {
        let at670 = &At::Key(at, k668);
        match k668.as_str() {
            "instance" => {
                check_node_instance_key(x669, at670)?;
            }
            "node_tag" => {
                check_node_tag(x669, at670)?;
            }
            "control_address" => {
                refuse(!(x669.is_string()), at670, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x669.is_string()), at670, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x669, at670).is_ok())
                    + usize::from(x669.is_null());
                refuse(
                    matched != 1,
                    at670,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x669.is_boolean()), at670, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
                refuse(below(x669, 1), at670, "below 1")?;
                refuse(above(x669, 300), at670, "above 300")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x669, at670)?;
            }
            "capabilities" => {
                refuse(!(x669.is_array()), at670, "not array")?;
                refuse(!unique(x669), at670, "items repeat")?;
                for (i, x671) in x669.as_array().into_iter().flatten().enumerate() {
                    let at672 = &At::Index(at670, i);
                    refuse(!(x671.is_string()), at672, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x669, at670)?;
            }
            "network" => {
                check_network_capability(x669, at670)?;
            }
            "cpu" => {
                check_node_cpu_label(x669, at670)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x669, at670).is_ok())
                    + usize::from(x669.is_null());
                refuse(
                    matched != 1,
                    at670,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x669, at670)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x669, at670)?;
            }
            _ => {
                return at670.fail("unknown field");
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
    for (k673, x674) in v.as_object().into_iter().flatten() {
        let at675 = &At::Key(at, k673);
        match k673.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x674)), at675, "not integer")?;
                refuse(below(x674, 0), at675, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x674.is_array()), at675, "not array")?;
                for (i, x676) in x674.as_array().into_iter().flatten().enumerate() {
                    let at677 = &At::Index(at675, i);
                    check_condemnation(x676, at677)?;
                }
            }
            _ => {
                return at675.fail("unknown field");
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
                let matched = usize::from(check_node_registration_request_m1(x679, at680).is_ok())
                    + usize::from(x679.is_null());
                refuse(
                    matched != 1,
                    at680,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x679)), at680, "not integer")?;
                refuse(below(x679, 1), at680, "below 1")?;
                refuse(above(x679, 300), at680, "above 300")?;
            }
            "sent_at" => {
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
            _ => {
                return at680.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registry_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k683, x684) in v.as_object().into_iter().flatten() {
        let at685 = &At::Key(at, k683);
        match k683.as_str() {
            "revision" => {
                refuse(!(is_integer(x684)), at685, "not integer")?;
                refuse(below(x684, 0), at685, "below 0")?;
            }
            "nodes" => {
                refuse(!(x684.is_array()), at685, "not array")?;
                for (i, x686) in x684.as_array().into_iter().flatten().enumerate() {
                    let at687 = &At::Index(at685, i);
                    check_node_record(x686, at687)?;
                }
            }
            _ => {
                return at685.fail("unknown field");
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
    for (k688, x689) in v.as_object().into_iter().flatten() {
        let at690 = &At::Key(at, k688);
        match k688.as_str() {
            "mutation" => {
                check_node_mutation_request(x689, at690)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x689)), at690, "not integer")?;
                refuse(below(x689, 1), at690, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x689)), at690, "not integer")?;
                refuse(below(x689, 1), at690, "below 1")?;
                refuse(above(x689, 32), at690, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x689)), at690, "not integer")?;
                refuse(below(x689, 1), at690, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x689, at690)?;
            }
            _ => {
                return at690.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k691, x692) in v.as_object().into_iter().flatten() {
        let at693 = &At::Key(at, k691);
        refuse(!(is_integer(x692)), at693, "not integer")?;
        refuse(below(x692, 0), at693, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k694, x695) in v.as_object().into_iter().flatten() {
        let at696 = &At::Key(at, k694);
        match k694.as_str() {
            "revision" => {
                refuse(!(is_integer(x695)), at696, "not integer")?;
                refuse(below(x695, 1), at696, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x695.is_array()), at696, "not array")?;
                for (i, x697) in x695.as_array().into_iter().flatten().enumerate() {
                    let at698 = &At::Index(at696, i);
                    refuse(!(x697.is_string()), at698, "not string")?;
                }
            }
            _ => {
                return at696.fail("unknown field");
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
    for (k699, x700) in v.as_object().into_iter().flatten() {
        let at701 = &At::Key(at, k699);
        match k699.as_str() {
            "mutation" => {
                check_node_mutation_request(x700, at701)?;
            }
            "expected_instance" => {
                check_node_instance_key(x700, at701)?;
            }
            "run" => {
                check_node_run_fence(x700, at701)?;
            }
            "restart" => {
                check_restart_application_request(x700, at701)?;
            }
            _ => {
                return at701.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k702, x703) in v.as_object().into_iter().flatten() {
        let at704 = &At::Key(at, k702);
        match k702.as_str() {
            "tenancy" => {
                check_tenancy(x703, at704)?;
            }
            "operation_id" => {
                check_operation_id(x703, at704)?;
            }
            _ => {
                return at704.fail("unknown field");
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
    for (k705, x706) in v.as_object().into_iter().flatten() {
        let at707 = &At::Key(at, k705);
        match k705.as_str() {
            "tenancy" => {
                check_tenancy(x706, at707)?;
            }
            "operation_id" => {
                check_operation_id(x706, at707)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x706)), at707, "not integer")?;
            }
            _ => {
                return at707.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k708, x709) in v.as_object().into_iter().flatten() {
        let at710 = &At::Key(at, k708);
        match k708.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x709, at710)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x709, at710).is_ok())
                    + usize::from(x709.is_null());
                refuse(
                    matched != 1,
                    at710,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at710.fail("unknown field");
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
    for (k711, x712) in v.as_object().into_iter().flatten() {
        let at713 = &At::Key(at, k711);
        match k711.as_str() {
            "restart_application" => {
                refuse(!(x712.is_boolean()), at713, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x712.is_string()), at713, "not string")?;
                refuse(!fits(&RE_5, x712), at713, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x712, at713)?;
            }
            "operation_digest" => {
                check_manifest_digest(x712, at713)?;
            }
            "tenant_id" => {
                check_tenant_id(x712, at713)?;
            }
            "tenancy" => {
                check_tenancy(x712, at713)?;
            }
            "instance_uid" => {
                refuse(!(x712.is_string()), at713, "not string")?;
                refuse(!fits(&RE_5, x712), at713, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x712, at713)?;
            }
            "resume_mode" => {
                check_resume_mode(x712, at713)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x712, at713)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x712, at713)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x712, at713)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x712, at713)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x712)), at713, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x712)), at713, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x712)), at713, "not integer")?;
                refuse(below(x712, 1), at713, "below 1")?;
            }
            "network_authority" => {
                check_node_network_authority(x712, at713)?;
            }
            "archive_target" => {
                check_archive_target(x712, at713)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x712, at713)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x712, at713)?;
            }
            "expiry" => {
                check_restore_expiry(x712, at713)?;
            }
            "activation" => {
                check_restore_activation(x712, at713)?;
            }
            _ => {
                return at713.fail("unknown field");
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
    for (k714, x715) in v.as_object().into_iter().flatten() {
        let at716 = &At::Key(at, k714);
        match k714.as_str() {
            "kind" => {
                refuse(!(x715.is_string()), at716, "not string")?;
                refuse(
                    !(matches!(x715.as_str(), Some("restore_snapshot_configured"))),
                    at716,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x715.is_string()), at716, "not string")?;
                refuse(chars_below(x715, 1), at716, "shorter than 1 characters")?;
                refuse(chars_above(x715, 256), at716, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x715, at716)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x715, at716)?;
            }
            "mounts" => {
                refuse(!(x715.is_array()), at716, "not array")?;
                refuse(items_above(x715, 64), at716, "more than 64 items")?;
                for (i, x717) in x715.as_array().into_iter().flatten().enumerate() {
                    let at718 = &At::Index(at716, i);
                    check_node_mount_declaration(x717, at718)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x715, at716)?;
            }
            _ => {
                return at716.fail("unknown field");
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
    for (k719, x720) in v.as_object().into_iter().flatten() {
        let at721 = &At::Key(at, k719);
        match k719.as_str() {
            "kind" => {
                refuse(!(x720.is_string()), at721, "not string")?;
                refuse(
                    !(matches!(x720.as_str(), Some("restore_snapshot_registered"))),
                    at721,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x720, at721)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x720, at721)?;
            }
            "application" => {
                check_template_start(x720, at721)?;
            }
            "mounts" => {
                refuse(!(x720.is_array()), at721, "not array")?;
                refuse(items_above(x720, 64), at721, "more than 64 items")?;
                for (i, x722) in x720.as_array().into_iter().flatten().enumerate() {
                    let at723 = &At::Index(at721, i);
                    check_node_mount_declaration(x722, at723)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x720, at721)?;
            }
            _ => {
                return at721.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k724, x725) in v.as_object().into_iter().flatten() {
        let at726 = &At::Key(at, k724);
        match k724.as_str() {
            "kind" => {
                refuse(!(x725.is_string()), at726, "not string")?;
                refuse(
                    !(matches!(x725.as_str(), Some("restore_startup_local"))),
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
            "warm" => {
                check_node_warm_spec(x725, at726)?;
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
            "toolkit_mounts" => {
                refuse(!(x725.is_array()), at726, "not array")?;
                refuse(items_above(x725, 8), at726, "more than 8 items")?;
                for (i, x729) in x725.as_array().into_iter().flatten().enumerate() {
                    let at730 = &At::Index(at726, i);
                    check_node_toolkit_mount(x729, at730)?;
                }
            }
            "export_path" => {
                refuse(!(x725.is_string()), at726, "not string")?;
                refuse(chars_below(x725, 2), at726, "shorter than 2 characters")?;
                refuse(
                    chars_above(x725, 4096),
                    at726,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at726.fail("unknown field");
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
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "kind" => {
                refuse(!(x732.is_string()), at733, "not string")?;
                refuse(
                    !(matches!(x732.as_str(), Some("restore_startup_registered"))),
                    at733,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x732, at733)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x732, at733)?;
            }
            "warm" => {
                check_node_warm_spec(x732, at733)?;
            }
            "application" => {
                check_template_start(x732, at733)?;
            }
            "mounts" => {
                refuse(!(x732.is_array()), at733, "not array")?;
                refuse(items_above(x732, 64), at733, "more than 64 items")?;
                for (i, x734) in x732.as_array().into_iter().flatten().enumerate() {
                    let at735 = &At::Index(at733, i);
                    check_node_mount_declaration(x734, at735)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x732, at733)?;
            }
            "toolkit_mounts" => {
                refuse(!(x732.is_array()), at733, "not array")?;
                refuse(items_above(x732, 8), at733, "more than 8 items")?;
                for (i, x736) in x732.as_array().into_iter().flatten().enumerate() {
                    let at737 = &At::Index(at733, i);
                    check_node_toolkit_mount(x736, at737)?;
                }
            }
            "export_path" => {
                refuse(!(x732.is_string()), at733, "not string")?;
                refuse(chars_below(x732, 2), at733, "shorter than 2 characters")?;
                refuse(
                    chars_above(x732, 4096),
                    at733,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at733.fail("unknown field");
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
    for (k738, x739) in v.as_object().into_iter().flatten() {
        let at740 = &At::Key(at, k738);
        match k738.as_str() {
            "state" => {
                check_node_restore_state(x739, at740)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x739, at740).is_ok())
                    + usize::from(x739.is_null());
                refuse(
                    matched != 1,
                    at740,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at740.fail("unknown field");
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
    for (k741, x742) in v.as_object().into_iter().flatten() {
        let at743 = &At::Key(at, k741);
        match k741.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x742, at743)?;
            }
            "execution_id" => {
                check_execution_id(x742, at743)?;
            }
            "tenancy" => {
                check_tenancy(x742, at743)?;
            }
            "seq" => {
                check_node_sequence(x742, at743)?;
            }
            "resume_mode" => {
                check_resume_mode(x742, at743)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x742, at743)?;
            }
            "effective_network" => {
                check_node_effective_network(x742, at743)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x742, at743)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x742)), at743, "not integer")?;
            }
            "application_start" => {
                check_application_start(x742, at743)?;
            }
            "resources" => {
                check_resource_request(x742, at743)?;
            }
            _ => {
                return at743.fail("unknown field");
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
    for (k744, x745) in v.as_object().into_iter().flatten() {
        let at746 = &At::Key(at, k744);
        match k744.as_str() {
            "restart_application" => {
                refuse(!(x745.is_boolean()), at746, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x745.is_string()), at746, "not string")?;
                refuse(!fits(&RE_5, x745), at746, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x745, at746)?;
            }
            "operation_digest" => {
                check_manifest_digest(x745, at746)?;
            }
            "tenant_id" => {
                check_tenant_id(x745, at746)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x745, at746)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x745, at746)?;
            }
            "network_authority" => {
                check_node_network_authority(x745, at746)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x745)), at746, "not integer")?;
                refuse(below(x745, 1), at746, "below 1")?;
                refuse(above(x745, 32), at746, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x745)), at746, "not integer")?;
                refuse(below(x745, 1), at746, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x745, at746)?;
            }
            _ => {
                return at746.fail("unknown field");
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
    for (k747, x748) in v.as_object().into_iter().flatten() {
        let at749 = &At::Key(at, k747);
        match k747.as_str() {
            "mutation" => {
                check_node_mutation_request(x748, at749)?;
            }
            "execution_id" => {
                check_execution_id(x748, at749)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x748, at749)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x748, at749)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x748, at749)?;
            }
            _ => {
                return at749.fail("unknown field");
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
    for (k750, x751) in v.as_object().into_iter().flatten() {
        let at752 = &At::Key(at, k750);
        match k750.as_str() {
            "operation_id" => {
                check_operation_id(x751, at752)?;
            }
            "blocks" => {
                refuse(!(is_integer(x751)), at752, "not integer")?;
                refuse(below(x751, 0), at752, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x751)), at752, "not integer")?;
                refuse(below(x751, 1), at752, "below 1")?;
            }
            _ => {
                return at752.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k753, x754) in v.as_object().into_iter().flatten() {
        let at755 = &At::Key(at, k753);
        match k753.as_str() {
            "mutation" => {
                check_node_mutation_request(x754, at755)?;
            }
            _ => {
                return at755.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k756, x757) in v.as_object().into_iter().flatten() {
        let at758 = &At::Key(at, k756);
        match k756.as_str() {
            "tenancy" => {
                check_tenancy(x757, at758)?;
            }
            "execution_id" => {
                check_execution_id(x757, at758)?;
            }
            _ => {
                return at758.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k759, x760) in v.as_object().into_iter().flatten() {
        let at761 = &At::Key(at, k759);
        match k759.as_str() {
            "export_path" => {
                refuse(!(x760.is_string()), at761, "not string")?;
                refuse(chars_below(x760, 2), at761, "shorter than 2 characters")?;
                refuse(
                    chars_above(x760, 4096),
                    at761,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x760.is_array()), at761, "not array")?;
                refuse(items_above(x760, 16), at761, "more than 16 items")?;
                for (i, x762) in x760.as_array().into_iter().flatten().enumerate() {
                    let at763 = &At::Index(at761, i);
                    check_node_export(x762, at763)?;
                }
            }
            _ => {
                return at761.fail("unknown field");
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
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "mutation" => {
                check_node_mutation_request(x765, at766)?;
            }
            "labels" => {
                refuse(!(x765.is_object()), at766, "not object")?;
                for (k767, x768) in x765.as_object().into_iter().flatten() {
                    let at769 = &At::Key(at766, k767);
                    refuse(!(x768.is_string()), at769, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x765, at766)?;
            }
            _ => {
                return at766.fail("unknown field");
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
    for (k770, x771) in v.as_object().into_iter().flatten() {
        let at772 = &At::Key(at, k770);
        match k770.as_str() {
            "tenant_id" => {
                check_tenant_id(x771, at772)?;
            }
            "cursor" => {
                refuse(
                    !(x771.is_string() || x771.is_null()),
                    at772,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x771)), at772, "not integer")?;
                refuse(below(x771, 1), at772, "below 1")?;
                refuse(above(x771, 1000), at772, "above 1000")?;
            }
            "labels" => {
                refuse(!(x771.is_object()), at772, "not object")?;
                refuse(fields_above(x771, 16), at772, "more than 16 fields")?;
                for (k773, x774) in x771.as_object().into_iter().flatten() {
                    let at775 = &At::Key(at772, k773);
                    refuse(!(x774.is_string()), at775, "not string")?;
                }
            }
            "states" => {
                refuse(!(x771.is_array()), at772, "not array")?;
                refuse(items_above(x771, 32), at772, "more than 32 items")?;
                for (i, x776) in x771.as_array().into_iter().flatten().enumerate() {
                    let at777 = &At::Index(at772, i);
                    check_node_sandbox_lifecycle(x776, at777)?;
                }
            }
            _ => {
                return at772.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k778, x779) in v.as_object().into_iter().flatten() {
        let at780 = &At::Key(at, k778);
        match k778.as_str() {
            "sandboxes" => {
                refuse(!(x779.is_array()), at780, "not array")?;
                for (i, x781) in x779.as_array().into_iter().flatten().enumerate() {
                    let at782 = &At::Index(at780, i);
                    check_node_sandbox_record(x781, at782)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x779.is_string() || x779.is_null()),
                    at780,
                    "not string or null",
                )?;
            }
            _ => {
                return at780.fail("unknown field");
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
    for (k783, x784) in v.as_object().into_iter().flatten() {
        let at785 = &At::Key(at, k783);
        match k783.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x784, at785)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x784, at785).is_ok())
                    + usize::from(x784.is_null());
                refuse(
                    matched != 1,
                    at785,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x784, at785)?;
            }
            "template_ref" => {
                refuse(!(x784.is_string()), at785, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x784, at785)?;
            }
            "backend" => {
                check_node_backend(x784, at785)?;
            }
            "cpu_template" => {
                refuse(!(x784.is_string()), at785, "not string")?;
                refuse(chars_below(x784, 1), at785, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x784, at785)?;
            }
            "tenancy" => {
                check_tenancy(x784, at785)?;
            }
            "owner" => {
                check_node_instance_key(x784, at785)?;
            }
            "seq" => {
                check_node_sequence(x784, at785)?;
            }
            "resources" => {
                check_resource_request(x784, at785)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x784)), at785, "not integer")?;
                refuse(below(x784, 1), at785, "below 1")?;
                refuse(above(x784, 32), at785, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x784, at785)?;
            }
            "class" => {
                check_sandbox_class(x784, at785)?;
            }
            "limits" => {
                check_sandbox_limits(x784, at785)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x784, at785)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x784, at785)?;
            }
            "labels" => {
                refuse(!(x784.is_object()), at785, "not object")?;
                for (k786, x787) in x784.as_object().into_iter().flatten() {
                    let at788 = &At::Key(at785, k786);
                    refuse(!(x787.is_string()), at788, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x784, at785)?;
            }
            "effective_network" => {
                check_node_effective_network(x784, at785)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x784, at785).is_ok())
                    + usize::from(x784.is_null());
                refuse(
                    matched != 1,
                    at785,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x784, at785).is_ok())
                    + usize::from(x784.is_null());
                refuse(
                    matched != 1,
                    at785,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x784, at785).is_ok())
                    + usize::from(x784.is_null());
                refuse(
                    matched != 1,
                    at785,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x784, at785)?;
            }
            "application_start" => {
                check_application_start(x784, at785)?;
            }
            "warm_key" => {
                check_warm_key(x784, at785)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x784, at785)?;
            }
            "ended_here" => {
                refuse(!(x784.is_boolean()), at785, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x784.is_boolean()), at785, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x784.is_array()), at785, "not array")?;
                refuse(items_above(x784, 64), at785, "more than 64 items")?;
                for (i, x789) in x784.as_array().into_iter().flatten().enumerate() {
                    let at790 = &At::Index(at785, i);
                    check_node_mount_declaration(x789, at790)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x784, at785)?;
            }
            "toolkit_mounts" => {
                refuse(!(x784.is_array()), at785, "not array")?;
                refuse(items_above(x784, 8), at785, "more than 8 items")?;
                for (i, x791) in x784.as_array().into_iter().flatten().enumerate() {
                    let at792 = &At::Index(at785, i);
                    check_node_toolkit_mount(x791, at792)?;
                }
            }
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
                for (i, x793) in x784.as_array().into_iter().flatten().enumerate() {
                    let at794 = &At::Index(at785, i);
                    check_node_export(x793, at794)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x784, at785)?;
            }
            "created_at" => {
                refuse(!(is_integer(x784)), at785, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x784)), at785, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x784)), at785, "not integer")?;
            }
            _ => {
                return at785.fail("unknown field");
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
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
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
    for (k795, x796) in v.as_object().into_iter().flatten() {
        let at797 = &At::Key(at, k795);
        match k795.as_str() {
            "restart_application" => {
                refuse(!(x796.is_boolean()), at797, "not boolean")?;
            }
            "env" => {
                refuse(!(x796.is_object()), at797, "not object")?;
                refuse(fields_above(x796, 128), at797, "more than 128 fields")?;
                for (k798, x799) in x796.as_object().into_iter().flatten() {
                    let at800 = &At::Key(at797, k798);
                    refuse(!(x799.is_string()), at800, "not string")?;
                    refuse(
                        chars_above(x799, 32768),
                        at800,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x796)), at797, "not integer")?;
                refuse(below(x796, 1), at797, "below 1")?;
            }
            "request_id" => {
                refuse(!(x796.is_string()), at797, "not string")?;
                refuse(!fits(&RE_5, x796), at797, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x796, at797)?;
            }
            "operation_id" => {
                check_operation_id(x796, at797)?;
            }
            "tenant_id" => {
                check_tenant_id(x796, at797)?;
            }
            "key" => {
                check_warm_key(x796, at797)?;
            }
            "resources" => {
                check_resource_request(x796, at797)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x796, at797)?;
            }
            "network" => {
                check_node_network_input(x796, at797)?;
            }
            "labels" => {
                refuse(!(x796.is_object()), at797, "not object")?;
                for (k801, x802) in x796.as_object().into_iter().flatten() {
                    let at803 = &At::Key(at797, k801);
                    refuse(!(x802.is_string()), at803, "not string")?;
                }
            }
            "source_policy" => {
                let matched = usize::from(check_source_policy(x796, at797).is_ok())
                    + usize::from(x796.is_null());
                refuse(
                    matched != 1,
                    at797,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x796, at797)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x796, at797)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x796, at797)?;
            }
            "mounts" => {
                refuse(!(x796.is_array()), at797, "not array")?;
                refuse(items_above(x796, 16), at797, "more than 16 items")?;
                for (i, x804) in x796.as_array().into_iter().flatten().enumerate() {
                    let at805 = &At::Index(at797, i);
                    check_node_mount_declaration(x804, at805)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x796, at797)?;
            }
            "toolkit_mounts" => {
                refuse(!(x796.is_array()), at797, "not array")?;
                refuse(items_above(x796, 8), at797, "more than 8 items")?;
                for (i, x806) in x796.as_array().into_iter().flatten().enumerate() {
                    let at807 = &At::Index(at797, i);
                    check_node_toolkit_mount(x806, at807)?;
                }
            }
            "export_path" => {
                refuse(!(x796.is_string()), at797, "not string")?;
                refuse(chars_below(x796, 2), at797, "shorter than 2 characters")?;
                refuse(
                    chars_above(x796, 4096),
                    at797,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at797.fail("unknown field");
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
    for (k808, x809) in v.as_object().into_iter().flatten() {
        let at810 = &At::Key(at, k808);
        match k808.as_str() {
            "outcome" => {
                check_node_take_outcome(x809, at810)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x809, at810).is_ok())
                    + usize::from(x809.is_null());
                refuse(
                    matched != 1,
                    at810,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x809, at810).is_ok())
                    + usize::from(x809.is_null());
                refuse(
                    matched != 1,
                    at810,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at810.fail("unknown field");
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
    for (k811, x812) in v.as_object().into_iter().flatten() {
        let at813 = &At::Key(at, k811);
        match k811.as_str() {
            "mutation" => {
                check_node_mutation_request(x812, at813)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x812, at813)?;
            }
            "workload" => {
                check_node_workload(x812, at813)?;
            }
            "resources" => {
                check_resource_request(x812, at813)?;
            }
            "artifact_id" => {
                check_artifact_id(x812, at813)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x812, at813).is_ok())
                    + usize::from(x812.is_null());
                refuse(
                    matched != 1,
                    at813,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x812, at813)?;
            }
            "hydrate" => {
                refuse(!(x812.is_boolean()), at813, "not boolean")?;
            }
            _ => {
                return at813.fail("unknown field");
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
    for (k814, x815) in v.as_object().into_iter().flatten() {
        let at816 = &At::Key(at, k814);
        match k814.as_str() {
            "mutation" => {
                check_node_mutation_request(x815, at816)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x815, at816)?;
            }
            "object_compression" => {
                check_object_compression(x815, at816)?;
            }
            "origin" => {
                refuse(!(x815.is_string()), at816, "not string")?;
                refuse(chars_below(x815, 1), at816, "shorter than 1 characters")?;
                refuse(chars_above(x815, 128), at816, "longer than 128 characters")?;
            }
            "startup" => {
                check_node_publish_startup(x815, at816)?;
            }
            "drop_page_cache" => {
                refuse(!(x815.is_boolean()), at816, "not boolean")?;
            }
            _ => {
                return at816.fail("unknown field");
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
    for (k817, x818) in v.as_object().into_iter().flatten() {
        let at819 = &At::Key(at, k817);
        match k817.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x818, at819)?;
            }
            "manifest" => {
                refuse(!(x818.is_object()), at819, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x818.is_array()), at819, "not array")?;
                refuse(items_above(x818, 5), at819, "more than 5 items")?;
                for (i, x820) in x818.as_array().into_iter().flatten().enumerate() {
                    let at821 = &At::Index(at819, i);
                    refuse(!(x820.is_object()), at821, "not object")?;
                }
            }
            "images" => {
                refuse(!(x818.is_array()), at819, "not array")?;
                refuse(items_below(x818, 1), at819, "fewer than 1 items")?;
                refuse(items_above(x818, 6), at819, "more than 6 items")?;
                for (i, x822) in x818.as_array().into_iter().flatten().enumerate() {
                    let at823 = &At::Index(at819, i);
                    check_published_image(x822, at823)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x818.is_string()), at819, "not string")?;
                refuse(
                    !fits(&RE_3, x818),
                    at819,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at819.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k824, x825) in v.as_object().into_iter().flatten() {
        let at826 = &At::Key(at, k824);
        match k824.as_str() {
            "operation_id" => {
                check_operation_id(x825, at826)?;
            }
            "state" => {
                check_node_toolkit_build_state(x825, at826)?;
            }
            "digest" => {
                check_node_image_digest(x825, at826)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x825)), at826, "not integer")?;
                refuse(below(x825, 1), at826, "below 1")?;
            }
            "origin" => {
                refuse(!(x825.is_string()), at826, "not string")?;
                refuse(chars_below(x825, 1), at826, "shorter than 1 characters")?;
                refuse(chars_above(x825, 256), at826, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x825.is_string()), at826, "not string")?;
                refuse(
                    chars_above(x825, 4096),
                    at826,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at826.fail("unknown field");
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
    for (k827, x828) in v.as_object().into_iter().flatten() {
        let at829 = &At::Key(at, k827);
        match k827.as_str() {
            "operation_id" => {
                check_operation_id(x828, at829)?;
            }
            "toolkit" => {
                check_artifact_id(x828, at829)?;
            }
            "tenant_id" => {
                check_tenant_id(x828, at829)?;
            }
            "source" => {
                check_node_toolkit_source(x828, at829)?;
            }
            "format" => {
                check_node_toolkit_format(x828, at829)?;
            }
            "extract" => {
                refuse(!(x828.is_boolean()), at829, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x828, at829)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x828)), at829, "not integer")?;
                refuse(below(x828, 4096), at829, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x828)), at829, "not integer")?;
                refuse(below(x828, 0), at829, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x828.is_array()), at829, "not array")?;
                refuse(items_above(x828, 256), at829, "more than 256 items")?;
                for (i, x830) in x828.as_array().into_iter().flatten().enumerate() {
                    let at831 = &At::Index(at829, i);
                    refuse(!(x830.is_string()), at831, "not string")?;
                    refuse(chars_below(x830, 1), at831, "shorter than 1 characters")?;
                    refuse(chars_above(x830, 253), at831, "longer than 253 characters")?;
                }
            }
            _ => {
                return at829.fail("unknown field");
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
    for (k832, x833) in v.as_object().into_iter().flatten() {
        let at834 = &At::Key(at, k832);
        match k832.as_str() {
            "toolkit" => {
                check_artifact_id(x833, at834)?;
            }
            "digest" => {
                check_node_image_digest(x833, at834)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x833)), at834, "not integer")?;
                refuse(below(x833, 1), at834, "below 1")?;
            }
            "path" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 2), at834, "shorter than 2 characters")?;
                refuse(
                    chars_above(x833, 4096),
                    at834,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x833, at834)?;
            }
            "index" => {
                refuse(!(is_integer(x833)), at834, "not integer")?;
                refuse(below(x833, 0), at834, "below 0")?;
                refuse(above(x833, 23), at834, "above 23")?;
            }
            _ => {
                return at834.fail("unknown field");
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
    for (k835, x836) in v.as_object().into_iter().flatten() {
        let at837 = &At::Key(at, k835);
        match k835.as_str() {
            "uid" => {
                refuse(!(is_integer(x836)), at837, "not integer")?;
                refuse(below(x836, 0), at837, "below 0")?;
                refuse(above(x836, 4294967294), at837, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x836)), at837, "not integer")?;
                refuse(below(x836, 0), at837, "below 0")?;
                refuse(above(x836, 4294967294), at837, "above 4294967294")?;
            }
            _ => {
                return at837.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k838, x839) in v.as_object().into_iter().flatten() {
        let at840 = &At::Key(at, k838);
        match k838.as_str() {
            "url" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 8), at840, "shorter than 8 characters")?;
                refuse(
                    chars_above(x839, 4096),
                    at840,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 8), at840, "shorter than 8 characters")?;
                refuse(
                    chars_above(x839, 1024),
                    at840,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 1), at840, "shorter than 1 characters")?;
                refuse(chars_above(x839, 64), at840, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 1), at840, "shorter than 1 characters")?;
                refuse(chars_above(x839, 256), at840, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 1), at840, "shorter than 1 characters")?;
                refuse(
                    chars_above(x839, 1024),
                    at840,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 1), at840, "shorter than 1 characters")?;
                refuse(
                    chars_above(x839, 4096),
                    at840,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at840.fail("unknown field");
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
    for (k841, x842) in v.as_object().into_iter().flatten() {
        let at843 = &At::Key(at, k841);
        match k841.as_str() {
            "mutation" => {
                check_node_mutation_request(x842, at843)?;
            }
            "expected_instance" => {
                check_node_instance_key(x842, at843)?;
            }
            "run" => {
                check_node_run_fence(x842, at843)?;
            }
            "update" => {
                check_update_environment_request(x842, at843)?;
            }
            _ => {
                return at843.fail("unknown field");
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
    for (k844, x845) in v.as_object().into_iter().flatten() {
        let at846 = &At::Key(at, k844);
        match k844.as_str() {
            "mutation" => {
                check_node_mutation_request(x845, at846)?;
            }
            "expected_instance" => {
                check_node_instance_key(x845, at846)?;
            }
            "run" => {
                check_node_run_fence(x845, at846)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x845)), at846, "not integer")?;
                refuse(below(x845, 1), at846, "below 1")?;
            }
            "network" => {
                check_node_network_input(x845, at846)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x845)), at846, "not integer")?;
                refuse(below(x845, 1), at846, "below 1")?;
                refuse(above(x845, 30000), at846, "above 30000")?;
            }
            _ => {
                return at846.fail("unknown field");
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
    for (k847, x848) in v.as_object().into_iter().flatten() {
        let at849 = &At::Key(at, k847);
        match k847.as_str() {
            "tenant_id" => {
                check_tenant_id(x848, at849)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x848, at849)?;
            }
            _ => {
                return at849.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k850, x851) in v.as_object().into_iter().flatten() {
        let at852 = &At::Key(at, k850);
        match k850.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x851, at852)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x851, at852).is_ok())
                    + usize::from(x851.is_null());
                refuse(
                    matched != 1,
                    at852,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at852.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k853, x854) in v.as_object().into_iter().flatten() {
        let at855 = &At::Key(at, k853);
        match k853.as_str() {
            "tenant_id" => {
                check_tenant_id(x854, at855)?;
            }
            "key" => {
                check_warm_key(x854, at855)?;
            }
            _ => {
                return at855.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k856, x857) in v.as_object().into_iter().flatten() {
        let at858 = &At::Key(at, k856);
        match k856.as_str() {
            "sandboxes" => {
                refuse(!(x857.is_array()), at858, "not array")?;
                refuse(items_above(x857, 1024), at858, "more than 1024 items")?;
                for (i, x859) in x857.as_array().into_iter().flatten().enumerate() {
                    let at860 = &At::Index(at858, i);
                    check_node_warm_listed(x859, at860)?;
                }
            }
            "truncated" => {
                refuse(!(x857.is_boolean()), at858, "not boolean")?;
            }
            _ => {
                return at858.fail("unknown field");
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
    for (k861, x862) in v.as_object().into_iter().flatten() {
        let at863 = &At::Key(at, k861);
        match k861.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x862, at863)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x862.is_boolean()), at863, "not boolean")?;
            }
            _ => {
                return at863.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k864, x865) in v.as_object().into_iter().flatten() {
        let at866 = &At::Key(at, k864);
        match k864.as_str() {
            "key" => {
                check_warm_key(x865, at866)?;
            }
            "frozen" => {
                refuse(!(x865.is_boolean()), at866, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x865.is_boolean()), at866, "not boolean")?;
            }
            _ => {
                return at866.fail("unknown field");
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
    for (k867, x868) in v.as_object().into_iter().flatten() {
        let at869 = &At::Key(at, k867);
        match k867.as_str() {
            "requested_after" => {
                refuse(!(is_integer(x868)), at869, "not integer")?;
                refuse(below(x868, 0), at869, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x868)), at869, "not integer")?;
                refuse(below(x868, 0), at869, "below 0")?;
            }
            "events" => {
                refuse(!(x868.is_array()), at869, "not array")?;
                for (i, x870) in x868.as_array().into_iter().flatten().enumerate() {
                    let at871 = &At::Index(at869, i);
                    check_node_watch_event(x870, at871)?;
                }
            }
            _ => {
                return at869.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k872, x873) in v.as_object().into_iter().flatten() {
        let at874 = &At::Key(at, k872);
        match k872.as_str() {
            "revision" => {
                refuse(!(is_integer(x873)), at874, "not integer")?;
                refuse(below(x873, 1), at874, "below 1")?;
            }
            "node" => {
                check_node_record(x873, at874)?;
            }
            _ => {
                return at874.fail("unknown field");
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
    for (k875, x876) in v.as_object().into_iter().flatten() {
        let at877 = &At::Key(at, k875);
        match k875.as_str() {
            "restart_application" => {
                refuse(!(x876.is_boolean()), at877, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x876, at877)?;
            }
            "start" => {
                check_node_start(x876, at877)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x876)), at877, "not integer")?;
                refuse(below(x876, 1), at877, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x876, at877)?;
            }
            "network" => {
                check_node_network_input(x876, at877)?;
            }
            "labels" => {
                refuse(!(x876.is_object()), at877, "not object")?;
                for (k878, x879) in x876.as_object().into_iter().flatten() {
                    let at880 = &At::Key(at877, k878);
                    refuse(!(x879.is_string()), at880, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x876, at877)?;
            }
            "limits" => {
                check_sandbox_limits(x876, at877)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x876, at877)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x876, at877)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x876, at877)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x876, at877)?;
            }
            "archive_target" => {
                check_archive_target(x876, at877)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x876)), at877, "not integer")?;
                refuse(below(x876, 1), at877, "below 1")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x876, at877)?;
            }
            "env" => {
                refuse(!(x876.is_object()), at877, "not object")?;
                refuse(fields_above(x876, 128), at877, "more than 128 fields")?;
                for (k881, x882) in x876.as_object().into_iter().flatten() {
                    let at883 = &At::Key(at877, k881);
                    refuse(!(x882.is_string()), at883, "not string")?;
                    refuse(
                        chars_above(x882, 32768),
                        at883,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at877.fail("unknown field");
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
    for (k884, x885) in v.as_object().into_iter().flatten() {
        let at886 = &At::Key(at, k884);
        match k884.as_str() {
            "name" => {
                check_origin_object_name(x885, at886)?;
            }
            "copy" => {
                refuse(!(x885.is_string()), at886, "not string")?;
                refuse(!fits(&RE_5, x885), at886, "does not match ^[0-9a-f]{32}$")?;
            }
            "new" => {
                refuse(!(x885.is_boolean()), at886, "not boolean")?;
            }
            _ => {
                return at886.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k887, x888) in v.as_object().into_iter().flatten() {
        let at889 = &At::Key(at, k887);
        match k887.as_str() {
            "reached" => {
                refuse(!(x888.is_array()), at889, "not array")?;
                for (i, x890) in x888.as_array().into_iter().flatten().enumerate() {
                    let at891 = &At::Index(at889, i);
                    check_origin_object_key(x890, at891)?;
                }
            }
            _ => {
                return at889.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k892, x893) in v.as_object().into_iter().flatten() {
        let at894 = &At::Key(at, k892);
        match k892.as_str() {
            "keys" => {
                refuse(!(x893.is_array()), at894, "not array")?;
                refuse(items_above(x893, 1000), at894, "more than 1000 items")?;
                for (i, x895) in x893.as_array().into_iter().flatten().enumerate() {
                    let at896 = &At::Index(at894, i);
                    check_origin_object_key(x895, at896)?;
                }
            }
            _ => {
                return at894.fail("unknown field");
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
    for (k897, x898) in v.as_object().into_iter().flatten() {
        let at899 = &At::Key(at, k897);
        match k897.as_str() {
            "operation_id" => {
                check_operation_id(x898, at899)?;
            }
            "tenant_id" => {
                check_tenant_id(x898, at899)?;
            }
            "idempotency_key" => {
                refuse(!(x898.is_string()), at899, "not string")?;
                refuse(chars_below(x898, 1), at899, "shorter than 1 characters")?;
                refuse(chars_above(x898, 256), at899, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x898, at899)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x898, at899).is_ok())
                    + usize::from(x898.is_null());
                refuse(
                    matched != 1,
                    at899,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x898, at899)?;
            }
            "requested_completion" => {
                check_requested_completion(x898, at899)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x898, at899).is_ok())
                    + usize::from(x898.is_null());
                refuse(
                    matched != 1,
                    at899,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x898, at899).is_ok())
                    + usize::from(x898.is_null());
                refuse(
                    matched != 1,
                    at899,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x898.is_array()), at899, "not array")?;
                for (i, x900) in x898.as_array().into_iter().flatten().enumerate() {
                    let at901 = &At::Index(at899, i);
                    check_internal_operation_child(x900, at901)?;
                }
            }
            "deadline" => {
                refuse(
                    !(is_integer(x898) || x898.is_null()),
                    at899,
                    "not integer or null",
                )?;
            }
            _ => {
                return at899.fail("unknown field");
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
    for (k902, x903) in v.as_object().into_iter().flatten() {
        let at904 = &At::Key(at, k902);
        match k902.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x903)), at904, "not integer")?;
                refuse(below(x903, 1), at904, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x903, at904)?;
            }
            _ => {
                return at904.fail("unknown field");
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
    for (k905, x906) in v.as_object().into_iter().flatten() {
        let at907 = &At::Key(at, k905);
        match k905.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x906)), at907, "not integer")?;
                refuse(below(x906, 0), at907, "below 0")?;
            }
            "events" => {
                refuse(!(x906.is_array()), at907, "not array")?;
                for (i, x908) in x906.as_array().into_iter().flatten().enumerate() {
                    let at909 = &At::Index(at907, i);
                    check_operation_event(x908, at909)?;
                }
            }
            _ => {
                return at907.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k910, x911) in v.as_object().into_iter().flatten() {
        let at912 = &At::Key(at, k910);
        match k910.as_str() {
            "error" => {
                check_internal_error(x911, at912)?;
            }
            _ => {
                return at912.fail("unknown field");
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
    for (k913, x914) in v.as_object().into_iter().flatten() {
        let at915 = &At::Key(at, k913);
        match k913.as_str() {
            "operation_id" => {
                check_operation_id(x914, at915)?;
            }
            "holder" => {
                refuse(!(x914.is_string()), at915, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x914)), at915, "not integer")?;
                refuse(below(x914, 1), at915, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x914)), at915, "not integer")?;
            }
            _ => {
                return at915.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k916, x917) in v.as_object().into_iter().flatten() {
        let at918 = &At::Key(at, k916);
        match k916.as_str() {
            "holder" => {
                refuse(!(x917.is_string()), at918, "not string")?;
                refuse(chars_below(x917, 1), at918, "shorter than 1 characters")?;
                refuse(chars_above(x917, 256), at918, "longer than 256 characters")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x917)), at918, "not integer")?;
                refuse(below(x917, 1), at918, "below 1")?;
                refuse(above(x917, 3600), at918, "above 3600")?;
            }
            _ => {
                return at918.fail("unknown field");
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
    for (k919, x920) in v.as_object().into_iter().flatten() {
        let at921 = &At::Key(at, k919);
        match k919.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x920)), at921, "not integer")?;
                refuse(below(x920, 1), at921, "below 1")?;
            }
            "holder" => {
                refuse(!(x920.is_string()), at921, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x920)), at921, "not integer")?;
                refuse(below(x920, 1), at921, "below 1")?;
            }
            "status" => {
                check_operation_status(x920, at921)?;
            }
            "phase" => {
                check_operation_phase(x920, at921)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x920, at921).is_ok())
                    + usize::from(x920.is_null());
                refuse(
                    matched != 1,
                    at921,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x920, at921).is_ok())
                    + usize::from(x920.is_null());
                refuse(
                    matched != 1,
                    at921,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x920.is_array()), at921, "not array")?;
                for (i, x922) in x920.as_array().into_iter().flatten().enumerate() {
                    let at923 = &At::Index(at921, i);
                    check_internal_operation_child(x922, at923)?;
                }
            }
            "result" => {
                refuse(
                    !(x920.is_object() || x920.is_null()),
                    at921,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x920, at921).is_ok())
                    + usize::from(x920.is_null());
                refuse(
                    matched != 1,
                    at921,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at921.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k924, x925) in v.as_object().into_iter().flatten() {
        let at926 = &At::Key(at, k924);
        match k924.as_str() {
            "copies" => {
                refuse(!(x925.is_array()), at926, "not array")?;
                for (i, x927) in x925.as_array().into_iter().flatten().enumerate() {
                    let at928 = &At::Index(at926, i);
                    check_origin_copies_answer_copies_item(x927, at928)?;
                }
            }
            _ => {
                return at926.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k929, x930) in v.as_object().into_iter().flatten() {
        let at931 = &At::Key(at, k929);
        match k929.as_str() {
            "name" => {
                refuse(!(x930.is_string()), at931, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x930.is_string() || x930.is_null()),
                    at931,
                    "not string or null",
                )?;
            }
            _ => {
                return at931.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k932, x933) in v.as_object().into_iter().flatten() {
        let at934 = &At::Key(at, k932);
        match k932.as_str() {
            "names" => {
                refuse(!(x933.is_array()), at934, "not array")?;
                refuse(items_below(x933, 1), at934, "fewer than 1 items")?;
                refuse(items_above(x933, 4096), at934, "more than 4096 items")?;
                refuse(!unique(x933), at934, "items repeat")?;
                for (i, x935) in x933.as_array().into_iter().flatten().enumerate() {
                    let at936 = &At::Index(at934, i);
                    refuse(!(x935.is_string()), at936, "not string")?;
                    refuse(chars_below(x935, 1), at936, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at934.fail("unknown field");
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
    for (k937, x938) in v.as_object().into_iter().flatten() {
        let at939 = &At::Key(at, k937);
        match k937.as_str() {
            "root" => {
                check_blob_digest(x938, at939)?;
            }
            "holders" => {
                refuse(!(x938.is_array()), at939, "not array")?;
                refuse(items_below(x938, 1), at939, "fewer than 1 items")?;
                refuse(items_above(x938, 16), at939, "more than 16 items")?;
                refuse(!unique(x938), at939, "items repeat")?;
                for (i, x940) in x938.as_array().into_iter().flatten().enumerate() {
                    let at941 = &At::Index(at939, i);
                    check_node_instance_key(x940, at941)?;
                }
            }
            _ => {
                return at939.fail("unknown field");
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
    for (k942, x943) in v.as_object().into_iter().flatten() {
        let at944 = &At::Key(at, k942);
        match k942.as_str() {
            "instance" => {
                check_node_instance_key(x943, at944)?;
            }
            "endpoint_id" => {
                refuse(!(x943.is_string()), at944, "not string")?;
                refuse(chars_below(x943, 1), at944, "shorter than 1 characters")?;
                refuse(chars_above(x943, 256), at944, "longer than 256 characters")?;
            }
            "direct_addresses" => {
                refuse(!(x943.is_array()), at944, "not array")?;
                refuse(items_above(x943, 32), at944, "more than 32 items")?;
                for (i, x945) in x943.as_array().into_iter().flatten().enumerate() {
                    let at946 = &At::Index(at944, i);
                    refuse(!(x945.is_string()), at946, "not string")?;
                }
            }
            _ => {
                return at944.fail("unknown field");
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
    for (k947, x948) in v.as_object().into_iter().flatten() {
        let at949 = &At::Key(at, k947);
        match k947.as_str() {
            "kind" => {
                refuse(!(x948.is_string()), at949, "not string")?;
                refuse(
                    !(matches!(x948.as_str(), Some("pending"))),
                    at949,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x948, at949)?;
            }
            "tenancy" => {
                check_tenancy(x948, at949)?;
            }
            "operation_id" => {
                check_operation_id(x948, at949)?;
            }
            _ => {
                return at949.fail("unknown field");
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
    for (k950, x951) in v.as_object().into_iter().flatten() {
        let at952 = &At::Key(at, k950);
        match k950.as_str() {
            "artifact_id" => {
                check_artifact_id(x951, at952)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x951, at952)?;
            }
            "source" => {
                check_node_instance_key(x951, at952)?;
            }
            "resume_mode" => {
                check_resume_mode(x951, at952)?;
            }
            "operation_id" => {
                check_operation_id(x951, at952)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x951)), at952, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x951)), at952, "not integer")?;
            }
            _ => {
                return at952.fail("unknown field");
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
    for (k953, x954) in v.as_object().into_iter().flatten() {
        let at955 = &At::Key(at, k953);
        match k953.as_str() {
            "role" => {
                check_published_image_role(x954, at955)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x954, at955)?;
            }
            "filesystem" => {
                check_template_filesystem(x954, at955)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x954, at955).is_ok())
                    + usize::from(x954.is_null());
                refuse(
                    matched != 1,
                    at955,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at955.fail("unknown field");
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
    for (k956, x957) in v.as_object().into_iter().flatten() {
        let at958 = &At::Key(at, k956);
        match k956.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x957, at958)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x957, at958)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x957)), at958, "not integer")?;
                refuse(below(x957, 1), at958, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x957)), at958, "not integer")?;
                refuse(below(x957, 128), at958, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x957, at958)?;
            }
            _ => {
                return at958.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k959, x960) in v.as_object().into_iter().flatten() {
        let at961 = &At::Key(at, k959);
        match k959.as_str() {
            "digest" => {
                check_node_image_digest(x960, at961)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x960)), at961, "not integer")?;
                refuse(below(x960, 1), at961, "below 1")?;
            }
            _ => {
                return at961.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k962, x963) in v.as_object().into_iter().flatten() {
        let at964 = &At::Key(at, k962);
        match k962.as_str() {
            "toolkits" => {
                refuse(!(x963.is_array()), at964, "not array")?;
                for (i, x965) in x963.as_array().into_iter().flatten().enumerate() {
                    let at966 = &At::Index(at964, i);
                    check_pushed_toolkit(x965, at966)?;
                }
            }
            _ => {
                return at964.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x967) in v.as_array().into_iter().flatten().enumerate() {
        let at968 = &At::Index(at, i);
        check_remote_memory_backend(x967, at968)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x969) in v.as_array().into_iter().flatten().enumerate() {
        let at970 = &At::Index(at, i);
        check_rootfs_realization(x969, at970)?;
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
    for (k971, x972) in v.as_object().into_iter().flatten() {
        let at973 = &At::Key(at, k971);
        match k971.as_str() {
            "publication_root" => {
                refuse(!(x972.is_boolean()), at973, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x972.is_boolean()), at973, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x972.is_string()), at973, "not string")?;
                refuse(!fits(&RE_1, x972), at973, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x972.is_array()), at973, "not array")?;
                refuse(items_above(x972, 8), at973, "more than 8 items")?;
                for (i, x974) in x972.as_array().into_iter().flatten().enumerate() {
                    let at975 = &At::Index(at973, i);
                    check_range_provider_hint(x974, at975)?;
                }
            }
            "partial" => {
                refuse(!(x972.is_boolean()), at973, "not boolean")?;
                refuse(!(x972.as_bool() == Some(true)), at973, "not true")?;
            }
            _ => {
                return at973.fail("unknown field");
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
    for (k976, x977) in v.as_object().into_iter().flatten() {
        let at978 = &At::Key(at, k976);
        match k976.as_str() {
            "publication_root" => {
                refuse(!(x977.is_boolean()), at978, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x977.is_boolean()), at978, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x977, at978).is_ok())
                    + usize::from(x977.is_null());
                refuse(
                    matched != 1,
                    at978,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x977.is_string()), at978, "not string")?;
                refuse(!fits(&RE_1, x977), at978, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched =
                    usize::from(check_tenant_id(x977, at978).is_ok()) + usize::from(x977.is_null());
                refuse(
                    matched != 1,
                    at978,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x977.is_string()), at978, "not string")?;
                refuse(chars_below(x977, 1), at978, "shorter than 1 characters")?;
                refuse(chars_above(x977, 240), at978, "longer than 240 characters")?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x977, at978).is_ok())
                    + usize::from(x977.is_null());
                refuse(
                    matched != 1,
                    at978,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at978.fail("unknown field");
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
    for (k979, x980) in v.as_object().into_iter().flatten() {
        let at981 = &At::Key(at, k979);
        match k979.as_str() {
            "consumer_endpoint" => {
                refuse(!(x980.is_string()), at981, "not string")?;
                refuse(chars_below(x980, 1), at981, "shorter than 1 characters")?;
                refuse(chars_above(x980, 256), at981, "longer than 256 characters")?;
            }
            "member_cursor" => {
                refuse(
                    !(x980.is_string() || x980.is_null()),
                    at981,
                    "not string or null",
                )?;
                refuse(chars_above(x980, 256), at981, "longer than 256 characters")?;
            }
            "interests" => {
                refuse(!(x980.is_array()), at981, "not array")?;
                refuse(items_above(x980, 64), at981, "more than 64 items")?;
                for (i, x982) in x980.as_array().into_iter().flatten().enumerate() {
                    let at983 = &At::Index(at981, i);
                    check_range_discovery_interest(x982, at983)?;
                }
            }
            _ => {
                return at981.fail("unknown field");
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
    for (k984, x985) in v.as_object().into_iter().flatten() {
        let at986 = &At::Key(at, k984);
        match k984.as_str() {
            "members" => {
                refuse(!(x985.is_array()), at986, "not array")?;
                refuse(items_above(x985, 256), at986, "more than 256 items")?;
                for (i, x987) in x985.as_array().into_iter().flatten().enumerate() {
                    let at988 = &At::Index(at986, i);
                    check_range_peer_member(x987, at988)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x985.is_string() || x985.is_null()),
                    at986,
                    "not string or null",
                )?;
                refuse(chars_above(x985, 256), at986, "longer than 256 characters")?;
            }
            "interests" => {
                refuse(!(x985.is_array()), at986, "not array")?;
                refuse(items_above(x985, 64), at986, "more than 64 items")?;
                for (i, x989) in x985.as_array().into_iter().flatten().enumerate() {
                    let at990 = &At::Index(at986, i);
                    check_range_discovery_coverage(x989, at990)?;
                }
            }
            _ => {
                return at986.fail("unknown field");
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
    for (k991, x992) in v.as_object().into_iter().flatten() {
        let at993 = &At::Key(at, k991);
        match k991.as_str() {
            "identity" => {
                check_artifact_provider_identity(x992, at993)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x992)), at993, "not integer")?;
                refuse(below(x992, 0), at993, "below 0")?;
            }
            _ => {
                return at993.fail("unknown field");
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
    for (k994, x995) in v.as_object().into_iter().flatten() {
        let at996 = &At::Key(at, k994);
        match k994.as_str() {
            "identity" => {
                check_artifact_provider_identity(x995, at996)?;
            }
            "direct_addresses" => {
                refuse(!(x995.is_array()), at996, "not array")?;
                refuse(items_above(x995, 32), at996, "more than 32 items")?;
                for (i, x997) in x995.as_array().into_iter().flatten().enumerate() {
                    let at998 = &At::Index(at996, i);
                    refuse(!(x997.is_string()), at998, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x995.is_string()), at996, "not string")?;
                refuse(
                    !fits(&RE_18, x995),
                    at996,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x995.is_string()), at996, "not string")?;
                refuse(
                    !fits(&RE_18, x995),
                    at996,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x995)), at996, "not integer")?;
                refuse(below(x995, 0), at996, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x995)), at996, "not integer")?;
                refuse(below(x995, 0), at996, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x995)), at996, "not integer")?;
                refuse(below(x995, 0), at996, "below 0")?;
            }
            _ => {
                return at996.fail("unknown field");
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
    for (k999, x1000) in v.as_object().into_iter().flatten() {
        let at1001 = &At::Key(at, k999);
        match k999.as_str() {
            "artifact_id" => {
                check_artifact_id(x1000, at1001)?;
            }
            "kind" => {
                check_artifact_kind(x1000, at1001)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1000, at1001)?;
            }
            "tenant_id" => {
                check_tenant_id(x1000, at1001)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 1), at1001, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1000, at1001)?;
            }
            "agent_wire" => {
                check_agent_wire(x1000, at1001)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1000, at1001).is_ok())
                    + usize::from(x1000.is_null());
                refuse(
                    matched != 1,
                    at1001,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1000, at1001)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1000) || x1000.is_null()),
                    at1001,
                    "not integer or null",
                )?;
                refuse(below(x1000, 1), at1001, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1000) || x1000.is_null()),
                    at1001,
                    "not integer or null",
                )?;
                refuse(below(x1000, 1), at1001, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1000) || x1000.is_null()),
                    at1001,
                    "not integer or null",
                )?;
                refuse(below(x1000, 1), at1001, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1000)), at1001, "not integer")?;
                refuse(below(x1000, 1), at1001, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1000)), at1001, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1000, at1001).is_ok())
                    + usize::from(x1000.is_null());
                refuse(
                    matched != 1,
                    at1001,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1000, at1001).is_ok())
                    + usize::from(x1000.is_null());
                refuse(
                    matched != 1,
                    at1001,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1000.is_array()), at1001, "not array")?;
                refuse(items_above(x1000, 8), at1001, "more than 8 items")?;
                for (i, x1002) in x1000.as_array().into_iter().flatten().enumerate() {
                    let at1003 = &At::Index(at1001, i);
                    check_peer_holder(x1002, at1003)?;
                }
            }
            _ => {
                return at1001.fail("unknown field");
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
    for (k1004, x1005) in v.as_object().into_iter().flatten() {
        let at1006 = &At::Key(at, k1004);
        match k1004.as_str() {
            "cell_id" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
            }
            "holder" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1005)), at1006, "not integer")?;
                refuse(below(x1005, 1), at1006, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1005)), at1006, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1005)), at1006, "not integer")?;
            }
            _ => {
                return at1006.fail("unknown field");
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
    for (k1007, x1008) in v.as_object().into_iter().flatten() {
        let at1009 = &At::Key(at, k1007);
        match k1007.as_str() {
            "holder" => {
                refuse(!(x1008.is_string()), at1009, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1008)), at1009, "not integer")?;
                refuse(below(x1008, 1), at1009, "below 1")?;
                refuse(above(x1008, 300), at1009, "above 300")?;
            }
            _ => {
                return at1009.fail("unknown field");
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
    for (k1010, x1011) in v.as_object().into_iter().flatten() {
        let at1012 = &At::Key(at, k1010);
        match k1010.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1011, at1012)?;
            }
            "tenancy" => {
                check_tenancy(x1011, at1012)?;
            }
            "operation_id" => {
                check_operation_id(x1011, at1012)?;
            }
            _ => {
                return at1012.fail("unknown field");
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
    for (k1013, x1014) in v.as_object().into_iter().flatten() {
        let at1015 = &At::Key(at, k1013);
        match k1013.as_str() {
            "artifact_id" => {
                check_artifact_id(x1014, at1015)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1014, at1015)?;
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
            "boot_fingerprint" => {
                check_boot_fingerprint(x1014, at1015)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1014)), at1015, "not integer")?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1014)), at1015, "not integer")?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1014)), at1015, "not integer")?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1014)), at1015, "not integer")?;
                refuse(below(x1014, 1), at1015, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1014.is_string()), at1015, "not string")?;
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
            _ => {
                return at1015.fail("unknown field");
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
    for (k1016, x1017) in v.as_object().into_iter().flatten() {
        let at1018 = &At::Key(at, k1016);
        match k1016.as_str() {
            "runtime" => {
                refuse(!(x1017.is_object()), at1018, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1017, at1018)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1017, at1018)?;
            }
            "origin" => {
                refuse(!(x1017.is_string()), at1018, "not string")?;
                refuse(chars_below(x1017, 1), at1018, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1017, 128),
                    at1018,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1017.is_string()), at1018, "not string")?;
                refuse(chars_below(x1017, 1), at1018, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1017.is_array()), at1018, "not array")?;
                refuse(items_above(x1017, 4096), at1018, "more than 4096 items")?;
                for (i, x1019) in x1017.as_array().into_iter().flatten().enumerate() {
                    let at1020 = &At::Index(at1018, i);
                    check_object_copy_ref(x1019, at1020)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1017.is_array()), at1018, "not array")?;
                refuse(items_above(x1017, 5), at1018, "more than 5 items")?;
                for (i, x1021) in x1017.as_array().into_iter().flatten().enumerate() {
                    let at1022 = &At::Index(at1018, i);
                    refuse(!(x1021.is_object()), at1022, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1017, at1018)?;
            }
            "startups" => {
                refuse(!(x1017.is_array()), at1018, "not array")?;
                refuse(items_above(x1017, 8), at1018, "more than 8 items")?;
                for (i, x1023) in x1017.as_array().into_iter().flatten().enumerate() {
                    let at1024 = &At::Index(at1018, i);
                    check_registered_startup_ref(x1023, at1024)?;
                }
            }
            "level" => {
                check_distribution_level(x1017, at1018)?;
            }
            "flat_disk" => {
                refuse(!(x1017.is_boolean()), at1018, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1017.is_boolean()), at1018, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1017, at1018)?;
            }
            "kernel" => {
                check_tools_kernel(x1017, at1018)?;
            }
            _ => {
                return at1018.fail("unknown field");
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
    for (i, x1025) in v.as_array().into_iter().flatten().enumerate() {
        let at1026 = &At::Index(at, i);
        check_remote_memory_backend(x1025, at1026)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k1027, x1028) in v.as_object().into_iter().flatten() {
        let at1029 = &At::Key(at, k1027);
        match k1027.as_str() {
            "kind" => {
                refuse(!(x1028.is_string()), at1029, "not string")?;
                refuse(
                    !(matches!(x1028.as_str(), Some("remote"))),
                    at1029,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x1028.is_array()), at1029, "not array")?;
                refuse(items_below(x1028, 1), at1029, "fewer than 1 items")?;
                refuse(items_above(x1028, 5), at1029, "more than 5 items")?;
                for (i, x1030) in x1028.as_array().into_iter().flatten().enumerate() {
                    let at1031 = &At::Index(at1029, i);
                    check_source_class(x1030, at1031)?;
                }
            }
            _ => {
                return at1029.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1032, x1033) in v.as_object().into_iter().flatten() {
        let at1034 = &At::Key(at, k1032);
        match k1032.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1033, at1034)?;
            }
            _ => {
                return at1034.fail("unknown field");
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
    for (k1035, x1036) in v.as_object().into_iter().flatten() {
        let at1037 = &At::Key(at, k1035);
        match k1035.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1036, at1037)?;
            }
            "tenancy" => {
                check_tenancy(x1036, at1037)?;
            }
            "round" => {
                refuse(!(is_integer(x1036)), at1037, "not integer")?;
                refuse(below(x1036, 1), at1037, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1036, at1037)?;
            }
            "artifact" => {
                check_archive_artifact(x1036, at1037)?;
            }
            "resume_mode" => {
                check_resume_mode(x1036, at1037)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1036, at1037)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1036)), at1037, "not integer")?;
            }
            _ => {
                return at1037.fail("unknown field");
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
    for (k1038, x1039) in v.as_object().into_iter().flatten() {
        let at1040 = &At::Key(at, k1038);
        match k1038.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1039, at1040)?;
            }
            _ => {
                return at1040.fail("unknown field");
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
    for (k1041, x1042) in v.as_object().into_iter().flatten() {
        let at1043 = &At::Key(at, k1041);
        match k1041.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1042, at1043)?;
            }
            "tenancy" => {
                check_tenancy(x1042, at1043)?;
            }
            _ => {
                return at1043.fail("unknown field");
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
    for (k1044, x1045) in v.as_object().into_iter().flatten() {
        let at1046 = &At::Key(at, k1044);
        match k1044.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1045)), at1046, "not integer")?;
                refuse(below(x1045, 1), at1046, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1045)), at1046, "not integer")?;
                refuse(below(x1045, 1), at1046, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1045)), at1046, "not integer")?;
                refuse(below(x1045, 1), at1046, "below 1")?;
            }
            _ => {
                return at1046.fail("unknown field");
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
    for (k1047, x1048) in v.as_object().into_iter().flatten() {
        let at1049 = &At::Key(at, k1047);
        match k1047.as_str() {
            "operation_id" => {
                refuse(!(x1048.is_string()), at1049, "not string")?;
                refuse(!fits(&RE_5, x1048), at1049, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1048.is_string()), at1049, "not string")?;
                refuse(!fits(&RE_5, x1048), at1049, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1048)), at1049, "not integer")?;
                refuse(below(x1048, 0), at1049, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1048)), at1049, "not integer")?;
                refuse(below(x1048, 0), at1049, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1048)), at1049, "not integer")?;
                refuse(below(x1048, 100), at1049, "below 100")?;
                refuse(above(x1048, 1860000), at1049, "above 1860000")?;
            }
            _ => {
                return at1049.fail("unknown field");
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
    for (k1050, x1051) in v.as_object().into_iter().flatten() {
        let at1052 = &At::Key(at, k1050);
        match k1050.as_str() {
            "family" => {
                refuse(!(x1051.is_string()), at1052, "not string")?;
                refuse(chars_below(x1051, 1), at1052, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1051, 512),
                    at1052,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1051)), at1052, "not integer")?;
                refuse(below(x1051, 0), at1052, "below 0")?;
            }
            "virt" => {
                check_virt(x1051, at1052)?;
            }
            _ => {
                return at1052.fail("unknown field");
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
    for (k1053, x1054) in v.as_object().into_iter().flatten() {
        let at1055 = &At::Key(at, k1053);
        match k1053.as_str() {
            "command" => {
                refuse(!(x1054.is_string()), at1055, "not string")?;
                refuse(
                    !(matches!(x1054.as_str(), Some("resume"))),
                    at1055,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1054, at1055)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1054, at1055)?;
            }
            "target" => {
                check_node_instance_key(x1054, at1055)?;
            }
            "operation_id" => {
                check_operation_id(x1054, at1055)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1054)), at1055, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1054, at1055)?;
            }
            _ => {
                return at1055.fail("unknown field");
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
    for (k1056, x1057) in v.as_object().into_iter().flatten() {
        let at1058 = &At::Key(at, k1056);
        match k1056.as_str() {
            "command" => {
                refuse(!(x1057.is_string()), at1058, "not string")?;
                refuse(
                    !(matches!(x1057.as_str(), Some("revert"))),
                    at1058,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1057, at1058)?;
            }
            "tenancy" => {
                check_tenancy(x1057, at1058)?;
            }
            "operation_id" => {
                check_operation_id(x1057, at1058)?;
            }
            _ => {
                return at1058.fail("unknown field");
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
    for (k1059, x1060) in v.as_object().into_iter().flatten() {
        let at1061 = &At::Key(at, k1059);
        match k1059.as_str() {
            "layers" => {
                refuse(!(is_integer(x1060)), at1061, "not integer")?;
                refuse(below(x1060, 0), at1061, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1060, at1061)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1060)), at1061, "not integer")?;
                refuse(below(x1060, 1), at1061, "below 1")?;
            }
            _ => {
                return at1061.fail("unknown field");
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
    for (k1062, x1063) in v.as_object().into_iter().flatten() {
        let at1064 = &At::Key(at, k1062);
        match k1062.as_str() {
            "document_digest" => {
                check_manifest_digest(x1063, at1064)?;
            }
            _ => {
                return at1064.fail("unknown field");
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
    for (i, x1065) in v.as_array().into_iter().flatten().enumerate() {
        let at1066 = &At::Index(at, i);
        check_rootfs_realization(x1065, at1066)?;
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
    for (k1067, x1068) in v.as_object().into_iter().flatten() {
        let at1069 = &At::Key(at, k1067);
        match k1067.as_str() {
            "anchors" => {
                refuse(!(x1068.is_array()), at1069, "not array")?;
                for (i, x1070) in x1068.as_array().into_iter().flatten().enumerate() {
                    let at1071 = &At::Index(at1069, i);
                    check_sandbox_anchor(x1070, at1071)?;
                }
            }
            _ => {
                return at1069.fail("unknown field");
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
    for (k1072, x1073) in v.as_object().into_iter().flatten() {
        let at1074 = &At::Key(at, k1072);
        match k1072.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1073, at1074)?;
            }
            "samples" => {
                refuse(!(x1073.is_array()), at1074, "not array")?;
                for (i, x1075) in x1073.as_array().into_iter().flatten().enumerate() {
                    let at1076 = &At::Index(at1074, i);
                    check_sandbox_diagnostics_sample(x1075, at1076)?;
                }
            }
            "truncated" => {
                refuse(!(x1073.is_boolean()), at1074, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1073.is_array()), at1074, "not array")?;
                for (i, x1077) in x1073.as_array().into_iter().flatten().enumerate() {
                    let at1078 = &At::Index(at1074, i);
                    check_sandbox_sentry_report(x1077, at1078)?;
                }
            }
            _ => {
                return at1074.fail("unknown field");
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
    for (k1079, x1080) in v.as_object().into_iter().flatten() {
        let at1081 = &At::Key(at, k1079);
        match k1079.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1080)), at1081, "not integer")?;
                refuse(below(x1080, 1), at1081, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1080)), at1081, "not integer")?;
                refuse(below(x1080, 1), at1081, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1080)), at1081, "not integer")?;
                refuse(below(x1080, 1), at1081, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1080, at1081)?;
            }
            "template_ref" => {
                refuse(!(x1080.is_string()), at1081, "not string")?;
            }
            _ => {
                return at1081.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1082, x1083) in v.as_object().into_iter().flatten() {
        let at1084 = &At::Key(at, k1082);
        match k1082.as_str() {
            "enabled" => {
                refuse(!(x1083.is_boolean()), at1084, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1083)), at1084, "not integer")?;
                refuse(below(x1083, 1), at1084, "below 1")?;
                refuse(above(x1083, 60), at1084, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1083)), at1084, "not integer")?;
                refuse(below(x1083, 1), at1084, "below 1")?;
                refuse(above(x1083, 32), at1084, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1083)), at1084, "not integer")?;
                refuse(below(x1083, 0), at1084, "below 0")?;
                refuse(above(x1083, 100), at1084, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1083.is_boolean()), at1084, "not boolean")?;
            }
            _ => {
                return at1084.fail("unknown field");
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
    for (k1085, x1086) in v.as_object().into_iter().flatten() {
        let at1087 = &At::Key(at, k1085);
        match k1085.as_str() {
            "execution_id" => {
                refuse(!(x1086.is_string()), at1087, "not string")?;
                refuse(!fits(&RE_5, x1086), at1087, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1086)), at1087, "not integer")?;
                refuse(below(x1086, 0), at1087, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1086, at1087)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1086, at1087)?;
            }
            _ => {
                return at1087.fail("unknown field");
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
    for (k1088, x1089) in v.as_object().into_iter().flatten() {
        let at1090 = &At::Key(at, k1088);
        match k1088.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1089.is_number()), at1090, "not number")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            _ => {
                return at1090.fail("unknown field");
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
    for (k1091, x1092) in v.as_object().into_iter().flatten() {
        let at1093 = &At::Key(at, k1091);
        match k1091.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 0), at1093, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 0), at1093, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 0), at1093, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 0), at1093, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 0), at1093, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 0), at1093, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1092.is_array()), at1093, "not array")?;
                refuse(items_above(x1092, 32), at1093, "more than 32 items")?;
                for (i, x1094) in x1092.as_array().into_iter().flatten().enumerate() {
                    let at1095 = &At::Index(at1093, i);
                    check_guest_oom_kill(x1094, at1095)?;
                }
            }
            "supervised" => {
                refuse(!(x1092.is_array()), at1093, "not array")?;
                refuse(items_above(x1092, 32), at1093, "more than 32 items")?;
                for (i, x1096) in x1092.as_array().into_iter().flatten().enumerate() {
                    let at1097 = &At::Index(at1093, i);
                    check_guest_supervised_command(x1096, at1097)?;
                }
            }
            "hooks" => {
                refuse(!(x1092.is_array()), at1093, "not array")?;
                refuse(items_above(x1092, 2), at1093, "more than 2 items")?;
                for (i, x1098) in x1092.as_array().into_iter().flatten().enumerate() {
                    let at1099 = &At::Index(at1093, i);
                    check_guest_hook_run(x1098, at1099)?;
                }
            }
            _ => {
                return at1093.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1100, x1101) in v.as_object().into_iter().flatten() {
        let at1102 = &At::Key(at, k1100);
        match k1100.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1101)), at1102, "not integer")?;
                refuse(below(x1101, 0), at1102, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1101)), at1102, "not integer")?;
                refuse(below(x1101, 0), at1102, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1101)), at1102, "not integer")?;
                refuse(below(x1101, 0), at1102, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1101)), at1102, "not integer")?;
                refuse(below(x1101, 0), at1102, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1101)), at1102, "not integer")?;
                refuse(below(x1101, 0), at1102, "below 0")?;
            }
            _ => {
                return at1102.fail("unknown field");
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
    for (k1103, x1104) in v.as_object().into_iter().flatten() {
        let at1105 = &At::Key(at, k1103);
        match k1103.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1104, at1105).is_ok())
                    + usize::from(x1104.is_null());
                refuse(
                    matched != 1,
                    at1105,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1104, at1105).is_ok())
                    + usize::from(x1104.is_null());
                refuse(
                    matched != 1,
                    at1105,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1105.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1106, x1107) in v.as_object().into_iter().flatten() {
        let at1108 = &At::Key(at, k1106);
        match k1106.as_str() {
            "early_kill" => {
                refuse(!(x1107.is_boolean()), at1108, "not boolean")?;
            }
            _ => {
                return at1108.fail("unknown field");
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
    for (k1109, x1110) in v.as_object().into_iter().flatten() {
        let at1111 = &At::Key(at, k1109);
        match k1109.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1110)), at1111, "not integer")?;
                refuse(below(x1110, 0), at1111, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1110)), at1111, "not integer")?;
                refuse(below(x1110, 0), at1111, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1110)), at1111, "not integer")?;
                refuse(below(x1110, 0), at1111, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1110)), at1111, "not integer")?;
                refuse(below(x1110, 0), at1111, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1110)), at1111, "not integer")?;
                refuse(below(x1110, 0), at1111, "below 0")?;
            }
            _ => {
                return at1111.fail("unknown field");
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
    for (k1112, x1113) in v.as_object().into_iter().flatten() {
        let at1114 = &At::Key(at, k1112);
        match k1112.as_str() {
            "template_ref" => {
                refuse(!(x1113.is_string()), at1114, "not string")?;
                refuse(chars_below(x1113, 1), at1114, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1113, 256),
                    at1114,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1113, at1114)?;
            }
            "backend" => {
                check_node_backend(x1113, at1114)?;
            }
            "cpu_template" => {
                refuse(!(x1113.is_string()), at1114, "not string")?;
                refuse(chars_below(x1113, 1), at1114, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1113, at1114)?;
            }
            "class" => {
                check_sandbox_class(x1113, at1114)?;
            }
            "limits" => {
                check_sandbox_limits(x1113, at1114)?;
            }
            "labels" => {
                refuse(!(x1113.is_object()), at1114, "not object")?;
                for (k1115, x1116) in x1113.as_object().into_iter().flatten() {
                    let at1117 = &At::Key(at1114, k1115);
                    refuse(!(x1116.is_string()), at1117, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1113, at1114)?;
            }
            "effective_network" => {
                check_node_effective_network(x1113, at1114)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1113)), at1114, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1113)), at1114, "not integer")?;
                refuse(below(x1113, 0), at1114, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1113)), at1114, "not integer")?;
                refuse(below(x1113, 0), at1114, "below 0")?;
                refuse(above(x1113, 4294967294), at1114, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1113, at1114)?;
            }
            "env" => {
                refuse(!(x1113.is_object()), at1114, "not object")?;
                refuse(fields_above(x1113, 256), at1114, "more than 256 fields")?;
                for (k1118, x1119) in x1113.as_object().into_iter().flatten() {
                    let at1120 = &At::Key(at1114, k1118);
                    refuse(!(x1119.is_string()), at1120, "not string")?;
                    refuse(
                        chars_above(x1119, 32768),
                        at1120,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1113)), at1114, "not integer")?;
                refuse(below(x1113, 1), at1114, "below 1")?;
                refuse(above(x1113, 32), at1114, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1113, at1114)?;
            }
            "mounts" => {
                refuse(!(x1113.is_array()), at1114, "not array")?;
                refuse(items_above(x1113, 64), at1114, "more than 64 items")?;
                for (i, x1121) in x1113.as_array().into_iter().flatten().enumerate() {
                    let at1122 = &At::Index(at1114, i);
                    check_node_mount_declaration(x1121, at1122)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1113, at1114)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1113.is_array()), at1114, "not array")?;
                refuse(items_above(x1113, 8), at1114, "more than 8 items")?;
                for (i, x1123) in x1113.as_array().into_iter().flatten().enumerate() {
                    let at1124 = &At::Index(at1114, i);
                    check_node_toolkit_mount(x1123, at1124)?;
                }
            }
            "export_path" => {
                refuse(!(x1113.is_string()), at1114, "not string")?;
                refuse(chars_below(x1113, 2), at1114, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1113, 4096),
                    at1114,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1113.is_array()), at1114, "not array")?;
                refuse(items_above(x1113, 16), at1114, "more than 16 items")?;
                for (i, x1125) in x1113.as_array().into_iter().flatten().enumerate() {
                    let at1126 = &At::Index(at1114, i);
                    check_node_export(x1125, at1126)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1113, at1114)?;
            }
            _ => {
                return at1114.fail("unknown field");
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
    for (k1127, x1128) in v.as_object().into_iter().flatten() {
        let at1129 = &At::Key(at, k1127);
        match k1127.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1128, at1129)?;
            }
            "container" => {
                refuse(!(x1128.is_string()), at1129, "not string")?;
                refuse(
                    chars_above(x1128, 1024),
                    at1129,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1128.is_string()), at1129, "not string")?;
                refuse(
                    chars_above(x1128, 1048576),
                    at1129,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1128.is_string()), at1129, "not string")?;
                refuse(
                    chars_above(x1128, 65536),
                    at1129,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1128, at1129)?;
            }
            "error" => {
                refuse(!(x1128.is_string()), at1129, "not string")?;
                refuse(
                    chars_above(x1128, 1024),
                    at1129,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1129.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1130, x1131) in v.as_object().into_iter().flatten() {
        let at1132 = &At::Key(at, k1130);
        match k1130.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1131, at1132)?;
            }
            "sentries" => {
                refuse(!(x1131.is_array()), at1132, "not array")?;
                refuse(items_above(x1131, 64), at1132, "more than 64 items")?;
                for (i, x1133) in x1131.as_array().into_iter().flatten().enumerate() {
                    let at1134 = &At::Index(at1132, i);
                    check_sandbox_sentry_dump(x1133, at1134)?;
                }
            }
            _ => {
                return at1132.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1135, x1136) in v.as_object().into_iter().flatten() {
        let at1137 = &At::Key(at, k1135);
        match k1135.as_str() {
            "containers" => {
                refuse(!(x1136.is_array()), at1137, "not array")?;
                refuse(items_above(x1136, 64), at1137, "more than 64 items")?;
                for (i, x1138) in x1136.as_array().into_iter().flatten().enumerate() {
                    let at1139 = &At::Index(at1137, i);
                    refuse(!(x1138.is_string()), at1139, "not string")?;
                    refuse(
                        chars_above(x1138, 1024),
                        at1139,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1137.fail("unknown field");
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
    for (k1140, x1141) in v.as_object().into_iter().flatten() {
        let at1142 = &At::Key(at, k1140);
        match k1140.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1141)), at1142, "not integer")?;
                refuse(below(x1141, 0), at1142, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1141.is_boolean()), at1142, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1141)), at1142, "not integer")?;
                refuse(below(x1141, 0), at1142, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1141.is_array()), at1142, "not array")?;
                refuse(items_above(x1141, 1024), at1142, "more than 1024 items")?;
                for (i, x1143) in x1141.as_array().into_iter().flatten().enumerate() {
                    let at1144 = &At::Index(at1142, i);
                    check_sandbox_sentry_stuck(x1143, at1144)?;
                }
            }
            _ => {
                return at1142.fail("unknown field");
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
    for (k1145, x1146) in v.as_object().into_iter().flatten() {
        let at1147 = &At::Key(at, k1145);
        match k1145.as_str() {
            "name" => {
                refuse(!(x1146.is_string()), at1147, "not string")?;
                refuse(
                    chars_above(x1146, 128),
                    at1147,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1146.is_string()), at1147, "not string")?;
                refuse(
                    !(matches!(x1146.as_str(), Some("counter" | "gauge"))),
                    at1147,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1146.is_object()), at1147, "not object")?;
                for (k1148, x1149) in x1146.as_object().into_iter().flatten() {
                    let at1150 = &At::Key(at1147, k1148);
                    refuse(!(x1149.is_string()), at1150, "not string")?;
                    refuse(
                        chars_above(x1149, 256),
                        at1150,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1146)), at1147, "not integer")?;
                refuse(below(x1146, 0), at1147, "below 0")?;
            }
            _ => {
                return at1147.fail("unknown field");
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
    for (k1151, x1152) in v.as_object().into_iter().flatten() {
        let at1153 = &At::Key(at, k1151);
        match k1151.as_str() {
            "execution_id" => {
                refuse(!(x1152.is_string()), at1153, "not string")?;
                refuse(!fits(&RE_5, x1152), at1153, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 0), at1153, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1152, at1153)?;
            }
            "container" => {
                refuse(!(x1152.is_string()), at1153, "not string")?;
                refuse(
                    chars_above(x1152, 1024),
                    at1153,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1152.is_string()), at1153, "not string")?;
                refuse(
                    chars_above(x1152, 65536),
                    at1153,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 0), at1153, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1152.is_array()), at1153, "not array")?;
                refuse(items_above(x1152, 4096), at1153, "more than 4096 items")?;
                for (i, x1154) in x1152.as_array().into_iter().flatten().enumerate() {
                    let at1155 = &At::Index(at1153, i);
                    check_sandbox_sentry_metric(x1154, at1155)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1152, at1153)?;
            }
            "error" => {
                refuse(!(x1152.is_string()), at1153, "not string")?;
                refuse(
                    chars_above(x1152, 1024),
                    at1153,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1153.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1156, x1157) in v.as_object().into_iter().flatten() {
        let at1158 = &At::Key(at, k1156);
        match k1156.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1157)), at1158, "not integer")?;
                refuse(below(x1157, 0), at1158, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1157)), at1158, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1157)), at1158, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1157)), at1158, "not integer")?;
            }
            "comm" => {
                refuse(!(x1157.is_string()), at1158, "not string")?;
                refuse(chars_above(x1157, 64), at1158, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1157)), at1158, "not integer")?;
                refuse(below(x1157, 0), at1158, "below 0")?;
            }
            "request" => {
                refuse(!(x1157.is_string()), at1158, "not string")?;
                refuse(chars_above(x1157, 64), at1158, "longer than 64 characters")?;
            }
            _ => {
                return at1158.fail("unknown field");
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
    for (k1159, x1160) in v.as_object().into_iter().flatten() {
        let at1161 = &At::Key(at, k1159);
        match k1159.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1160, at1161)?;
            }
            "execution_id" => {
                check_execution_id(x1160, at1161)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1160)), at1161, "not integer")?;
                refuse(below(x1160, 0), at1161, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1160, at1161)?;
            }
            "network" => {
                check_sandbox_network_usage(x1160, at1161)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1160, at1161)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1160, at1161)?;
            }
            "agent_unresponsive_since_ms" => {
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
    for (k1162, x1163) in v.as_object().into_iter().flatten() {
        let at1164 = &At::Key(at, k1162);
        match k1162.as_str() {
            "artifact_id" => {
                check_artifact_id(x1163, at1164)?;
            }
            "tenant_id" => {
                check_tenant_id(x1163, at1164)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1163.is_string()), at1164, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1163.is_string()), at1164, "not string")?;
                refuse(chars_below(x1163, 1), at1164, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1163, at1164)?;
            }
            "agent_wire" => {
                check_agent_wire(x1163, at1164)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1163, at1164).is_ok())
                    + usize::from(x1163.is_null());
                refuse(
                    matched != 1,
                    at1164,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1163, at1164)?;
            }
            "origin" => {
                check_node_instance_key(x1163, at1164)?;
            }
            "operation_id" => {
                check_operation_id(x1163, at1164)?;
            }
            _ => {
                return at1164.fail("unknown field");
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
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "caller" => {
                check_node_instance_key(x1166, at1167)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1166, at1167)?;
            }
            _ => {
                return at1167.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1168, x1169) in v.as_object().into_iter().flatten() {
        let at1170 = &At::Key(at, k1168);
        match k1168.as_str() {
            "caller" => {
                check_node_instance_key(x1169, at1170)?;
            }
            "commit" => {
                check_archive_commit_request(x1169, at1170)?;
            }
            _ => {
                return at1170.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_artifact_index(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k1171, x1172) in v.as_object().into_iter().flatten() {
        let at1173 = &At::Key(at, k1171);
        match k1171.as_str() {
            "caller" => {
                check_node_instance_key(x1172, at1173)?;
            }
            "index" => {
                check_artifact_index_request(x1172, at1173)?;
            }
            _ => {
                return at1173.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1174, x1175) in v.as_object().into_iter().flatten() {
        let at1176 = &At::Key(at, k1174);
        match k1174.as_str() {
            "templates" => {
                refuse(!(x1175.is_array()), at1176, "not array")?;
                refuse(items_above(x1175, 1024), at1176, "more than 1024 items")?;
                for (i, x1177) in x1175.as_array().into_iter().flatten().enumerate() {
                    let at1178 = &At::Index(at1176, i);
                    check_registered_template_ref(x1177, at1178)?;
                }
            }
            _ => {
                return at1176.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1179, x1180) in v.as_object().into_iter().flatten() {
        let at1181 = &At::Key(at, k1179);
        match k1179.as_str() {
            "caller" => {
                check_node_instance_key(x1180, at1181)?;
            }
            "request" => {
                check_handoff_commit_request(x1180, at1181)?;
            }
            _ => {
                return at1181.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1182, x1183) in v.as_object().into_iter().flatten() {
        let at1184 = &At::Key(at, k1182);
        match k1182.as_str() {
            "caller" => {
                check_node_instance_key(x1183, at1184)?;
            }
            "commit" => {
                check_replica_commit_request(x1183, at1184)?;
            }
            _ => {
                return at1184.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1185, x1186) in v.as_object().into_iter().flatten() {
        let at1187 = &At::Key(at, k1185);
        match k1185.as_str() {
            "caller" => {
                check_node_instance_key(x1186, at1187)?;
            }
            "release" => {
                check_replica_release_request(x1186, at1187)?;
            }
            _ => {
                return at1187.fail("unknown field");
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
    for (k1188, x1189) in v.as_object().into_iter().flatten() {
        let at1190 = &At::Key(at, k1188);
        match k1188.as_str() {
            "reader" => {
                check_tenant_id(x1189, at1190)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1189, at1190).is_ok())
                    + usize::from(x1189.is_null());
                refuse(
                    matched != 1,
                    at1190,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1189.is_boolean()), at1190, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1189.is_boolean()), at1190, "not boolean")?;
            }
            _ => {
                return at1190.fail("unknown field");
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
    for (k1191, x1192) in v.as_object().into_iter().flatten() {
        let at1193 = &At::Key(at, k1191);
        match k1191.as_str() {
            "templates" => {
                refuse(!(x1192.is_array()), at1193, "not array")?;
                for (i, x1194) in x1192.as_array().into_iter().flatten().enumerate() {
                    let at1195 = &At::Index(at1193, i);
                    check_store_template_record(x1194, at1195)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1192, at1193).is_ok())
                    + usize::from(x1192.is_null());
                refuse(
                    matched != 1,
                    at1193,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1193.fail("unknown field");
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
    for (k1196, x1197) in v.as_object().into_iter().flatten() {
        let at1198 = &At::Key(at, k1196);
        match k1196.as_str() {
            "runtime" => {
                refuse(!(x1197.is_object()), at1198, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1197, at1198)?;
            }
            "owner" => {
                check_tenant_id(x1197, at1198)?;
            }
            "name" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
                refuse(
                    !fits(&RE_20, x1197),
                    at1198,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1197)), at1198, "not integer")?;
                refuse(below(x1197, 1), at1198, "below 1")?;
                refuse(above(x1197, 4294967295), at1198, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1197, at1198)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1197, at1198)?;
            }
            "origin" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
                refuse(chars_below(x1197, 1), at1198, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1197.is_array()), at1198, "not array")?;
                refuse(items_above(x1197, 4096), at1198, "more than 4096 items")?;
                for (i, x1199) in x1197.as_array().into_iter().flatten().enumerate() {
                    let at1200 = &At::Index(at1198, i);
                    check_object_copy_ref(x1199, at1200)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1197.is_array()), at1198, "not array")?;
                refuse(items_above(x1197, 5), at1198, "more than 5 items")?;
                for (i, x1201) in x1197.as_array().into_iter().flatten().enumerate() {
                    let at1202 = &At::Index(at1198, i);
                    refuse(!(x1201.is_object()), at1202, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1197)), at1198, "not integer")?;
                refuse(below(x1197, 0), at1198, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1197, at1198).is_ok())
                    + usize::from(x1197.is_null());
                refuse(
                    matched != 1,
                    at1198,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1197.is_boolean()), at1198, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1197.is_boolean()), at1198, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1197)), at1198, "not integer")?;
            }
            "created" => {
                refuse(!(x1197.is_boolean()), at1198, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1197, at1198).is_ok())
                    + usize::from(x1197.is_null());
                refuse(
                    matched != 1,
                    at1198,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1197.is_array()), at1198, "not array")?;
                refuse(items_above(x1197, 8), at1198, "more than 8 items")?;
                for (i, x1203) in x1197.as_array().into_iter().flatten().enumerate() {
                    let at1204 = &At::Index(at1198, i);
                    check_template_startup(x1203, at1204)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1197.is_array()), at1198, "not array")?;
                refuse(items_above(x1197, 8), at1198, "more than 8 items")?;
                for (i, x1205) in x1197.as_array().into_iter().flatten().enumerate() {
                    let at1206 = &At::Index(at1198, i);
                    check_internal_artifact_record(x1205, at1206)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1197.is_array()), at1198, "not array")?;
                refuse(items_above(x1197, 16), at1198, "more than 16 items")?;
                for (i, x1207) in x1197.as_array().into_iter().flatten().enumerate() {
                    let at1208 = &At::Index(at1198, i);
                    check_template_mount_slot(x1207, at1208)?;
                }
            }
            "tools" => {
                check_template_tools(x1197, at1198)?;
            }
            _ => {
                return at1198.fail("unknown field");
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
    for (k1209, x1210) in v.as_object().into_iter().flatten() {
        let at1211 = &At::Key(at, k1209);
        match k1209.as_str() {
            "runtime" => {
                refuse(!(x1210.is_object()), at1211, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1210, at1211)?;
            }
            "owner" => {
                check_tenant_id(x1210, at1211)?;
            }
            "name" => {
                refuse(!(x1210.is_string()), at1211, "not string")?;
                refuse(
                    !fits(&RE_20, x1210),
                    at1211,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1210.is_string()), at1211, "not string")?;
            }
            "backend" => {
                check_node_backend(x1210, at1211)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1210, at1211)?;
            }
            "origin" => {
                refuse(!(x1210.is_string()), at1211, "not string")?;
                refuse(chars_below(x1210, 1), at1211, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1210, 128),
                    at1211,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1210.is_string()), at1211, "not string")?;
                refuse(chars_below(x1210, 1), at1211, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 4096), at1211, "more than 4096 items")?;
                refuse(!unique(x1210), at1211, "items repeat")?;
                for (i, x1212) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1213 = &At::Index(at1211, i);
                    check_manifest_digest(x1212, at1213)?;
                }
            }
            "copies" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 4096), at1211, "more than 4096 items")?;
                for (i, x1214) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1215 = &At::Index(at1211, i);
                    check_object_copy_ref(x1214, at1215)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 5), at1211, "more than 5 items")?;
                for (i, x1216) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1217 = &At::Index(at1211, i);
                    refuse(!(x1216.is_object()), at1217, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "grants" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 1024), at1211, "more than 1024 items")?;
                refuse(!unique(x1210), at1211, "items repeat")?;
                for (i, x1218) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1219 = &At::Index(at1211, i);
                    check_tenant_id(x1218, at1219)?;
                }
            }
            "start" => {
                check_template_start(x1210, at1211)?;
            }
            "startup" => {
                check_template_startup(x1210, at1211)?;
            }
            "mount_slots" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 16), at1211, "more than 16 items")?;
                for (i, x1220) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1221 = &At::Index(at1211, i);
                    check_template_mount_slot(x1220, at1221)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x1210, at1211)?;
            }
            _ => {
                return at1211.fail("unknown field");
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
    for (k1222, x1223) in v.as_object().into_iter().flatten() {
        let at1224 = &At::Key(at, k1222);
        match k1222.as_str() {
            "owner" => {
                check_tenant_id(x1223, at1224)?;
            }
            "template" => {
                check_artifact_id(x1223, at1224)?;
            }
            "startup" => {
                check_template_startup(x1223, at1224)?;
            }
            _ => {
                return at1224.fail("unknown field");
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
    for (k1225, x1226) in v.as_object().into_iter().flatten() {
        let at1227 = &At::Key(at, k1225);
        match k1225.as_str() {
            "id" => {
                check_artifact_id(x1226, at1227)?;
            }
            "tenant_id" => {
                check_tenant_id(x1226, at1227)?;
            }
            "state" => {
                check_store_toolkit_state(x1226, at1227)?;
            }
            "description" => {
                refuse(!(x1226.is_string()), at1227, "not string")?;
                refuse(
                    chars_above(x1226, 1024),
                    at1227,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1226, at1227)?;
            }
            "pushed" => {
                refuse(!(x1226.is_boolean()), at1227, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1226, at1227)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1226)), at1227, "not integer")?;
                refuse(below(x1226, 1), at1227, "below 1")?;
            }
            "error" => {
                refuse(!(x1226.is_string()), at1227, "not string")?;
                refuse(
                    chars_above(x1226, 4096),
                    at1227,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1226, at1227)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1226)), at1227, "not integer")?;
            }
            _ => {
                return at1227.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1228, x1229) in v.as_object().into_iter().flatten() {
        let at1230 = &At::Key(at, k1228);
        match k1228.as_str() {
            "description" => {
                refuse(!(x1229.is_string()), at1230, "not string")?;
                refuse(
                    chars_above(x1229, 1024),
                    at1230,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1229, at1230)?;
            }
            "pushed" => {
                refuse(!(x1229.is_boolean()), at1230, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1229, at1230)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1229)), at1230, "not integer")?;
                refuse(below(x1229, 1), at1230, "below 1")?;
            }
            "origin" => {
                refuse(!(x1229.is_string()), at1230, "not string")?;
                refuse(chars_below(x1229, 1), at1230, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1229, 256),
                    at1230,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1229.is_string()), at1230, "not string")?;
                refuse(
                    chars_above(x1229, 4096),
                    at1230,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1230.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1231, x1232) in v.as_object().into_iter().flatten() {
        let at1233 = &At::Key(at, k1231);
        match k1231.as_str() {
            "toolkits" => {
                refuse(!(x1232.is_array()), at1233, "not array")?;
                for (i, x1234) in x1232.as_array().into_iter().flatten().enumerate() {
                    let at1235 = &At::Index(at1233, i);
                    check_store_toolkit(x1234, at1235)?;
                }
            }
            "hosts" => {
                refuse(!(x1232.is_array()), at1233, "not array")?;
                refuse(items_above(x1232, 256), at1233, "more than 256 items")?;
                for (i, x1236) in x1232.as_array().into_iter().flatten().enumerate() {
                    let at1237 = &At::Index(at1233, i);
                    check_toolkit_host(x1236, at1237)?;
                }
            }
            _ => {
                return at1233.fail("unknown field");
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
    for (k1238, x1239) in v.as_object().into_iter().flatten() {
        let at1240 = &At::Key(at, k1238);
        match k1238.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1239, at1240).is_ok())
                    + usize::from(x1239.is_null());
                refuse(
                    matched != 1,
                    at1240,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1240.fail("unknown field");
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
    for (k1241, x1242) in v.as_object().into_iter().flatten() {
        let at1243 = &At::Key(at, k1241);
        match k1241.as_str() {
            "tenant_id" => {
                check_tenant_id(x1242, at1243)?;
            }
            "id" => {
                check_warm_profile_id(x1242, at1243)?;
            }
            "source" => {
                check_warm_source(x1242, at1243)?;
            }
            "count" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
                refuse(below(x1242, 1), at1243, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
                refuse(below(x1242, 0), at1243, "below 0")?;
            }
            "network" => {
                check_network_input(x1242, at1243)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1242, at1243).is_ok())
                    + usize::from(x1242.is_null());
                refuse(
                    matched != 1,
                    at1243,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
            }
            _ => {
                return at1243.fail("unknown field");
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
    for (k1244, x1245) in v.as_object().into_iter().flatten() {
        let at1246 = &At::Key(at, k1244);
        match k1244.as_str() {
            "source" => {
                check_warm_source(x1245, at1246)?;
            }
            "count" => {
                refuse(!(is_integer(x1245)), at1246, "not integer")?;
                refuse(below(x1245, 1), at1246, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1245)), at1246, "not integer")?;
                refuse(below(x1245, 0), at1246, "below 0")?;
            }
            "network" => {
                check_network_input(x1245, at1246)?;
            }
            "budget" => {
                refuse(
                    !(is_integer(x1245) || x1245.is_null()),
                    at1246,
                    "not integer or null",
                )?;
                refuse(below(x1245, 0), at1246, "below 0")?;
            }
            _ => {
                return at1246.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1247, x1248) in v.as_object().into_iter().flatten() {
        let at1249 = &At::Key(at, k1247);
        match k1247.as_str() {
            "kind" => {
                refuse(!(x1248.is_string()), at1249, "not string")?;
                refuse(
                    !(matches!(x1248.as_str(), Some("tcp"))),
                    at1249,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1248)), at1249, "not integer")?;
                refuse(below(x1248, 1), at1249, "below 1")?;
                refuse(above(x1248, 65535), at1249, "above 65535")?;
            }
            _ => {
                return at1249.fail("unknown field");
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
    for (k1250, x1251) in v.as_object().into_iter().flatten() {
        let at1252 = &At::Key(at, k1250);
        match k1250.as_str() {
            "generation" => {
                refuse(!(is_integer(x1251)), at1252, "not integer")?;
                refuse(below(x1251, 0), at1252, "below 0")?;
            }
            "entries" => {
                refuse(!(x1251.is_array()), at1252, "not array")?;
                for (i, x1253) in x1251.as_array().into_iter().flatten().enumerate() {
                    let at1254 = &At::Index(at1252, i);
                    check_template_catalog_entry(x1253, at1254)?;
                }
            }
            "complete" => {
                refuse(!(x1251.is_boolean()), at1252, "not boolean")?;
            }
            _ => {
                return at1252.fail("unknown field");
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
    for (k1255, x1256) in v.as_object().into_iter().flatten() {
        let at1257 = &At::Key(at, k1255);
        match k1255.as_str() {
            "owner" => {
                check_tenant_id(x1256, at1257)?;
            }
            "name" => {
                refuse(!(x1256.is_string()), at1257, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1256, at1257)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1256, at1257).is_ok())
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

fn check_template_catalog_page_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_template_catalog_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "entries"), at, "missing field entries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1258, x1259) in v.as_object().into_iter().flatten() {
        let at1260 = &At::Key(at, k1258);
        match k1258.as_str() {
            "generation" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
                refuse(below(x1259, 0), at1260, "below 0")?;
            }
            "entries" => {
                refuse(!(x1259.is_array()), at1260, "not array")?;
                for (i, x1261) in x1259.as_array().into_iter().flatten().enumerate() {
                    let at1262 = &At::Index(at1260, i);
                    check_template_catalog_entry(x1261, at1262)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1259, at1260).is_ok())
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

fn check_template_catalog_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    refuse(missing(v, "published"), at, "missing field published")?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k1263, x1264) in v.as_object().into_iter().flatten() {
        let at1265 = &At::Key(at, k1263);
        match k1263.as_str() {
            "record" => {
                check_store_template_record(x1264, at1265)?;
            }
            "published" => {
                refuse(!(x1264.is_boolean()), at1265, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1264.is_array()), at1265, "not array")?;
                refuse(items_above(x1264, 1024), at1265, "more than 1024 items")?;
                for (i, x1266) in x1264.as_array().into_iter().flatten().enumerate() {
                    let at1267 = &At::Index(at1265, i);
                    check_tenant_id(x1266, at1267)?;
                }
            }
            "ready" => {
                refuse(!(x1264.is_boolean()), at1265, "not boolean")?;
            }
            _ => {
                return at1265.fail("unknown field");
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
    for (k1268, x1269) in v.as_object().into_iter().flatten() {
        let at1270 = &At::Key(at, k1268);
        match k1268.as_str() {
            "action" => {
                check_template_hook_action(x1269, at1270)?;
            }
            "mode" => {
                check_template_hook_mode(x1269, at1270)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1269, at1270)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1269)), at1270, "not integer")?;
                refuse(below(x1269, 100), at1270, "below 100")?;
                refuse(above(x1269, 600000), at1270, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1269, at1270)?;
            }
            _ => {
                return at1270.fail("unknown field");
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
    for (k1271, x1272) in v.as_object().into_iter().flatten() {
        let at1273 = &At::Key(at, k1271);
        match k1271.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1272, at1273)?;
            }
            "after_restore" => {
                check_template_hook(x1272, at1273)?;
            }
            _ => {
                return at1273.fail("unknown field");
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
    for (k1274, x1275) in v.as_object().into_iter().flatten() {
        let at1276 = &At::Key(at, k1274);
        match k1274.as_str() {
            "probe" => {
                check_template_liveness_probe(x1275, at1276)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 1000), at1276, "below 1000")?;
                refuse(above(x1275, 600000), at1276, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 100), at1276, "below 100")?;
                refuse(above(x1275, 60000), at1276, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 1), at1276, "below 1")?;
                refuse(above(x1275, 100), at1276, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
                refuse(above(x1275, 3600000), at1276, "above 3600000")?;
            }
            _ => {
                return at1276.fail("unknown field");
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
    for (k1277, x1278) in v.as_object().into_iter().flatten() {
        let at1279 = &At::Key(at, k1277);
        match k1277.as_str() {
            "name" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(chars_above(x1278, 32), at1279, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x1278),
                    at1279,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(chars_below(x1278, 2), at1279, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1278, 4096),
                    at1279,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(chars_above(x1278, 64), at1279, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x1278),
                    at1279,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(chars_below(x1278, 1), at1279, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1278, 256),
                    at1279,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1278, at1279)?;
            }
            "required" => {
                refuse(!(x1278.is_boolean()), at1279, "not boolean")?;
            }
            _ => {
                return at1279.fail("unknown field");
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
    for (k1280, x1281) in v.as_object().into_iter().flatten() {
        let at1282 = &At::Key(at, k1280);
        match k1280.as_str() {
            "request" => {
                check_node_template_publish_request(x1281, at1282)?;
            }
            "backend" => {
                check_node_backend(x1281, at1282)?;
            }
            "name" => {
                refuse(!(x1281.is_string()), at1282, "not string")?;
                refuse(
                    !fits(&RE_20, x1281),
                    at1282,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1281, at1282)?;
            }
            "grants" => {
                refuse(!(x1281.is_array()), at1282, "not array")?;
                refuse(items_above(x1281, 1024), at1282, "more than 1024 items")?;
                refuse(!unique(x1281), at1282, "items repeat")?;
                for (i, x1283) in x1281.as_array().into_iter().flatten().enumerate() {
                    let at1284 = &At::Index(at1282, i);
                    check_tenant_id(x1283, at1284)?;
                }
            }
            "start" => {
                check_template_start(x1281, at1282)?;
            }
            "startup" => {
                check_published_startup_plan(x1281, at1282)?;
            }
            _ => {
                return at1282.fail("unknown field");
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
    for (k1285, x1286) in v.as_object().into_iter().flatten() {
        let at1287 = &At::Key(at, k1285);
        match k1285.as_str() {
            "probe" => {
                check_readiness_probe(x1286, at1287)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1286)), at1287, "not integer")?;
                refuse(below(x1286, 100), at1287, "below 100")?;
                refuse(above(x1286, 60000), at1287, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1286)), at1287, "not integer")?;
                refuse(below(x1286, 1), at1287, "below 1")?;
                refuse(above(x1286, 1800), at1287, "above 1800")?;
            }
            _ => {
                return at1287.fail("unknown field");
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
    for (k1288, x1289) in v.as_object().into_iter().flatten() {
        let at1290 = &At::Key(at, k1288);
        match k1288.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1289.is_boolean()), at1290, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1289.is_boolean()), at1290, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1289.is_boolean()), at1290, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1289.is_boolean()), at1290, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1289.is_boolean()), at1290, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1289.is_boolean()), at1290, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1289.is_boolean()), at1290, "not boolean")?;
            }
            _ => {
                return at1290.fail("unknown field");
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
    for (k1291, x1292) in v.as_object().into_iter().flatten() {
        let at1293 = &At::Key(at, k1291);
        match k1291.as_str() {
            "stop" => {
                check_application_stop(x1292, at1293)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 0), at1293, "below 0")?;
                refuse(above(x1292, 4294967294), at1293, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1292.is_array()), at1293, "not array")?;
                refuse(items_below(x1292, 1), at1293, "fewer than 1 items")?;
                refuse(items_above(x1292, 256), at1293, "more than 256 items")?;
                for (i, x1294) in x1292.as_array().into_iter().flatten().enumerate() {
                    let at1295 = &At::Index(at1293, i);
                    refuse(!(x1294.is_string()), at1295, "not string")?;
                    refuse(chars_below(x1294, 1), at1295, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1294, 4096),
                        at1295,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1292.is_object()), at1293, "not object")?;
                refuse(fields_above(x1292, 128), at1293, "more than 128 fields")?;
                for (k1296, x1297) in x1292.as_object().into_iter().flatten() {
                    let at1298 = &At::Key(at1293, k1296);
                    refuse(!(x1297.is_string()), at1298, "not string")?;
                    refuse(
                        chars_above(x1297, 32768),
                        at1298,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1292, at1293).is_ok())
                    + usize::from(x1292.is_null());
                refuse(
                    matched != 1,
                    at1293,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1292, at1293).is_ok())
                    + usize::from(x1292.is_null());
                refuse(
                    matched != 1,
                    at1293,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1292, at1293)?;
            }
            "liveness" => {
                check_template_liveness(x1292, at1293)?;
            }
            "restart" => {
                check_template_restart(x1292, at1293)?;
            }
            "envd" => {
                refuse(!(x1292.is_boolean()), at1293, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1292.is_boolean()), at1293, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1292, at1293)?;
            }
            "disk_atime" => {
                check_disk_atime(x1292, at1293)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 1), at1293, "below 1")?;
                refuse(above(x1292, 1048576), at1293, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1292, at1293)?;
            }
            _ => {
                return at1293.fail("unknown field");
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
    for (k1299, x1300) in v.as_object().into_iter().flatten() {
        let at1301 = &At::Key(at, k1299);
        match k1299.as_str() {
            "artifact_id" => {
                check_artifact_id(x1300, at1301)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1300)), at1301, "not integer")?;
                refuse(below(x1300, 1), at1301, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1300)), at1301, "not integer")?;
                refuse(below(x1300, 128), at1301, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1300, at1301)?;
            }
            "class" => {
                check_node_class(x1300, at1301)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1300.is_string()), at1301, "not string")?;
                refuse(
                    !fits(&RE_3, x1300),
                    at1301,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1300)), at1301, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1300, at1301)?;
            }
            _ => {
                return at1301.fail("unknown field");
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
    for (k1302, x1303) in v.as_object().into_iter().flatten() {
        let at1304 = &At::Key(at, k1302);
        match k1302.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1303)), at1304, "not integer")?;
                refuse(below(x1303, 1), at1304, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1303)), at1304, "not integer")?;
                refuse(below(x1303, 1), at1304, "below 1")?;
            }
            "refused" => {
                refuse(!(x1303.is_array()), at1304, "not array")?;
                refuse(items_above(x1303, 1024), at1304, "more than 1024 items")?;
                for (i, x1305) in x1303.as_array().into_iter().flatten().enumerate() {
                    let at1306 = &At::Index(at1304, i);
                    check_template_target_refusal(x1305, at1306)?;
                }
            }
            _ => {
                return at1304.fail("unknown field");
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
    for (k1307, x1308) in v.as_object().into_iter().flatten() {
        let at1309 = &At::Key(at, k1307);
        match k1307.as_str() {
            "fence" => {
                refuse(!(is_integer(x1308)), at1309, "not integer")?;
                refuse(below(x1308, 1), at1309, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1308)), at1309, "not integer")?;
                refuse(below(x1308, 1), at1309, "below 1")?;
            }
            "templates" => {
                refuse(!(x1308.is_array()), at1309, "not array")?;
                refuse(items_above(x1308, 1024), at1309, "more than 1024 items")?;
                for (i, x1310) in x1308.as_array().into_iter().flatten().enumerate() {
                    let at1311 = &At::Index(at1309, i);
                    check_registered_template_ref(x1310, at1311)?;
                }
            }
            "toolkits" => {
                refuse(!(x1308.is_array()), at1309, "not array")?;
                refuse(items_above(x1308, 8192), at1309, "more than 8192 items")?;
                for (i, x1312) in x1308.as_array().into_iter().flatten().enumerate() {
                    let at1313 = &At::Index(at1309, i);
                    check_pushed_toolkit(x1312, at1313)?;
                }
            }
            "tools" => {
                refuse(!(x1308.is_array()), at1309, "not array")?;
                refuse(items_above(x1308, 256), at1309, "more than 256 items")?;
                for (i, x1314) in x1308.as_array().into_iter().flatten().enumerate() {
                    let at1315 = &At::Index(at1309, i);
                    check_tools_image(x1314, at1315)?;
                }
            }
            "kernels" => {
                refuse(!(x1308.is_array()), at1309, "not array")?;
                refuse(items_above(x1308, 256), at1309, "more than 256 items")?;
                for (i, x1316) in x1308.as_array().into_iter().flatten().enumerate() {
                    let at1317 = &At::Index(at1309, i);
                    check_tools_kernel(x1316, at1317)?;
                }
            }
            _ => {
                return at1309.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1318, x1319) in v.as_object().into_iter().flatten() {
        let at1320 = &At::Key(at, k1318);
        match k1318.as_str() {
            "artifact_id" => {
                check_artifact_id(x1319, at1320)?;
            }
            "reason" => {
                refuse(!(x1319.is_string()), at1320, "not string")?;
                refuse(
                    !(matches!(
                        x1319.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1320,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1320.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1321, x1322) in v.as_object().into_iter().flatten() {
        let at1323 = &At::Key(at, k1321);
        match k1321.as_str() {
            "release" => {
                check_tools_release_name(x1322, at1323)?;
            }
            "image" => {
                check_tools_image(x1322, at1323)?;
            }
            "kernel" => {
                check_tools_kernel(x1322, at1323)?;
            }
            _ => {
                return at1323.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenancy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_21, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,19})$",
    )?;
    Ok(())
}

fn check_tenant_archived_count(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "tenant_id" => {
                check_tenant_id(x1325, at1326)?;
            }
            "archived" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
                refuse(below(x1325, 1), at1326, "below 1")?;
            }
            _ => {
                return at1326.fail("unknown field");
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
    for (k1327, x1328) in v.as_object().into_iter().flatten() {
        let at1329 = &At::Key(at, k1327);
        match k1327.as_str() {
            "tenant_id" => {
                check_tenant_id(x1328, at1329)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1328, at1329)?;
            }
            "revoked" => {
                refuse(!(x1328.is_boolean()), at1329, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1328, at1329)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1328, at1329)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1328.is_number()), at1329, "not number")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1328, at1329)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1328, at1329)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 1), at1329, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 1), at1329, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 1), at1329, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1328, at1329)?;
            }
            "max_class" => {
                check_sandbox_class(x1328, at1329)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1328, at1329)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1328, at1329)?;
            }
            "virt" => {
                check_tenant_virt(x1328, at1329)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1328, at1329)?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
            }
            _ => {
                return at1329.fail("unknown field");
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
    for (k1330, x1331) in v.as_object().into_iter().flatten() {
        let at1332 = &At::Key(at, k1330);
        match k1330.as_str() {
            "revision" => {
                refuse(!(is_integer(x1331)), at1332, "not integer")?;
                refuse(below(x1331, 0), at1332, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1331)), at1332, "not integer")?;
                refuse(below(x1331, 0), at1332, "below 0")?;
            }
            "policies" => {
                refuse(!(x1331.is_array()), at1332, "not array")?;
                for (i, x1333) in x1331.as_array().into_iter().flatten().enumerate() {
                    let at1334 = &At::Index(at1332, i);
                    check_tenant_policy(x1333, at1334)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1331.is_array()), at1332, "not array")?;
                for (i, x1335) in x1331.as_array().into_iter().flatten().enumerate() {
                    let at1336 = &At::Index(at1332, i);
                    check_store_warm_profile(x1335, at1336)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1331.is_array()), at1332, "not array")?;
                for (i, x1337) in x1331.as_array().into_iter().flatten().enumerate() {
                    let at1338 = &At::Index(at1332, i);
                    check_warm_template_view(x1337, at1338)?;
                }
            }
            _ => {
                return at1332.fail("unknown field");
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
    for (k1339, x1340) in v.as_object().into_iter().flatten() {
        let at1341 = &At::Key(at, k1339);
        match k1339.as_str() {
            "tenant_id" => {
                check_tenant_id(x1340, at1341)?;
            }
            "name" => {
                check_tenant_name(x1340, at1341)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1340)), at1341, "not integer")?;
            }
            _ => {
                return at1341.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1342, x1343) in v.as_object().into_iter().flatten() {
        let at1344 = &At::Key(at, k1342);
        match k1342.as_str() {
            "name" => {
                check_tenant_name(x1343, at1344)?;
            }
            _ => {
                return at1344.fail("unknown field");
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
    for (k1345, x1346) in v.as_object().into_iter().flatten() {
        let at1347 = &At::Key(at, k1345);
        match k1345.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1346) || x1346.is_null()),
                    at1347,
                    "not integer or null",
                )?;
                refuse(below(x1346, 1), at1347, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1346) || x1346.is_null()),
                    at1347,
                    "not integer or null",
                )?;
                refuse(below(x1346, 1), at1347, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1346)), at1347, "not integer")?;
                refuse(below(x1346, 1), at1347, "below 1")?;
                refuse(above(x1346, 3600), at1347, "above 3600")?;
            }
            _ => {
                return at1347.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1348, x1349) in v.as_object().into_iter().flatten() {
        let at1350 = &At::Key(at, k1348);
        match k1348.as_str() {
            "operation_id" => {
                check_operation_id(x1349, at1350)?;
            }
            "error" => {
                refuse(!(x1349.is_string()), at1350, "not string")?;
                refuse(
                    chars_above(x1349, 4096),
                    at1350,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1350.fail("unknown field");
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
        !fits(&RE_22, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_toolkit_hosts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1351, x1352) in v.as_object().into_iter().flatten() {
        let at1353 = &At::Key(at, k1351);
        match k1351.as_str() {
            "hosts" => {
                refuse(!(x1352.is_array()), at1353, "not array")?;
                refuse(items_above(x1352, 256), at1353, "more than 256 items")?;
                refuse(!unique(x1352), at1353, "items repeat")?;
                for (i, x1354) in x1352.as_array().into_iter().flatten().enumerate() {
                    let at1355 = &At::Index(at1353, i);
                    check_toolkit_host(x1354, at1355)?;
                }
            }
            _ => {
                return at1353.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1356, x1357) in v.as_object().into_iter().flatten() {
        let at1358 = &At::Key(at, k1356);
        match k1356.as_str() {
            "tenant_id" => {
                check_tenant_id(x1357, at1358)?;
            }
            "pushed" => {
                refuse(!(x1357.is_boolean()), at1358, "not boolean")?;
            }
            _ => {
                return at1358.fail("unknown field");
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
    for (k1359, x1360) in v.as_object().into_iter().flatten() {
        let at1361 = &At::Key(at, k1359);
        match k1359.as_str() {
            "operation_id" => {
                check_operation_id(x1360, at1361)?;
            }
            "digest" => {
                check_node_image_digest(x1360, at1361)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 1), at1361, "below 1")?;
            }
            "origin" => {
                refuse(!(x1360.is_string()), at1361, "not string")?;
                refuse(chars_below(x1360, 1), at1361, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1360, 256),
                    at1361,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1361.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1362, x1363) in v.as_object().into_iter().flatten() {
        let at1364 = &At::Key(at, k1362);
        match k1362.as_str() {
            "description" => {
                refuse(!(x1363.is_string()), at1364, "not string")?;
                refuse(
                    chars_above(x1363, 1024),
                    at1364,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1363, at1364)?;
            }
            "pushed" => {
                refuse(!(x1363.is_boolean()), at1364, "not boolean")?;
            }
            _ => {
                return at1364.fail("unknown field");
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
    for (k1365, x1366) in v.as_object().into_iter().flatten() {
        let at1367 = &At::Key(at, k1365);
        match k1365.as_str() {
            "system" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(
                    !(matches!(x1366.as_str(), Some("linux" | "windows" | "macos"))),
                    at1367,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(
                    !(matches!(x1366.as_str(), Some("x86_64" | "aarch64"))),
                    at1367,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(
                    !(matches!(x1366.as_str(), Some("plain" | "envd" | "agent"))),
                    at1367,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1366, at1367)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1366)), at1367, "not integer")?;
                refuse(below(x1366, 1), at1367, "below 1")?;
            }
            "format" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(
                    !(matches!(x1366.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1367,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(
                    !fits(&RE_4, x1366),
                    at1367,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1366, at1367)?;
            }
            "envd_version" => {
                check_envd_version(x1366, at1367)?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1366)), at1367, "not integer")?;
                refuse(below(x1366, 1), at1367, "below 1")?;
            }
            "copy" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(!fits(&RE_5, x1366), at1367, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1367.fail("unknown field");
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
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "architecture" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    !(matches!(x1369.as_str(), Some("x86_64" | "aarch64"))),
                    at1370,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    !(matches!(x1369.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1370,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1369, at1370)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 1), at1370, "below 1")?;
            }
            "release" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(chars_below(x1369, 1), at1370, "shorter than 1 characters")?;
                refuse(chars_above(x1369, 64), at1370, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_23, x1369),
                    at1370,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 1), at1370, "below 1")?;
            }
            "copy" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(!fits(&RE_5, x1369), at1370, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1370.fail("unknown field");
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
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "name" => {
                check_tools_release_name(x1372, at1373)?;
            }
            "state" => {
                check_tools_release_state(x1372, at1373)?;
            }
            "images" => {
                refuse(!(x1372.is_array()), at1373, "not array")?;
                refuse(items_below(x1372, 1), at1373, "fewer than 1 items")?;
                refuse(items_above(x1372, 16), at1373, "more than 16 items")?;
                for (i, x1374) in x1372.as_array().into_iter().flatten().enumerate() {
                    let at1375 = &At::Index(at1373, i);
                    check_tools_image(x1374, at1375)?;
                }
            }
            "kernels" => {
                refuse(!(x1372.is_array()), at1373, "not array")?;
                refuse(items_above(x1372, 8), at1373, "more than 8 items")?;
                for (i, x1376) in x1372.as_array().into_iter().flatten().enumerate() {
                    let at1377 = &At::Index(at1373, i);
                    check_tools_kernel(x1376, at1377)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
                refuse(below(x1372, 1), at1373, "below 1")?;
            }
            _ => {
                return at1373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_24, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_tools_release_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    for (k1378, x1379) in v.as_object().into_iter().flatten() {
        let at1380 = &At::Key(at, k1378);
        match k1378.as_str() {
            "images" => {
                refuse(!(x1379.is_array()), at1380, "not array")?;
                refuse(items_below(x1379, 1), at1380, "fewer than 1 items")?;
                refuse(items_above(x1379, 16), at1380, "more than 16 items")?;
                for (i, x1381) in x1379.as_array().into_iter().flatten().enumerate() {
                    let at1382 = &At::Index(at1380, i);
                    check_tools_image(x1381, at1382)?;
                }
            }
            "kernels" => {
                refuse(!(x1379.is_array()), at1380, "not array")?;
                refuse(items_above(x1379, 8), at1380, "more than 8 items")?;
                for (i, x1383) in x1379.as_array().into_iter().flatten().enumerate() {
                    let at1384 = &At::Index(at1380, i);
                    check_tools_kernel(x1383, at1384)?;
                }
            }
            _ => {
                return at1380.fail("unknown field");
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
    for (k1385, x1386) in v.as_object().into_iter().flatten() {
        let at1387 = &At::Key(at, k1385);
        match k1385.as_str() {
            "releases" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_above(x1386, 4096), at1387, "more than 4096 items")?;
                for (i, x1388) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1389 = &At::Index(at1387, i);
                    check_tools_release(x1388, at1389)?;
                }
            }
            _ => {
                return at1387.fail("unknown field");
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
    for (k1390, x1391) in v.as_object().into_iter().flatten() {
        let at1392 = &At::Key(at, k1390);
        match k1390.as_str() {
            "operation_id" => {
                refuse(!(x1391.is_string()), at1392, "not string")?;
                refuse(!fits(&RE_5, x1391), at1392, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1391.is_string()), at1392, "not string")?;
                refuse(!fits(&RE_5, x1391), at1392, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1391)), at1392, "not integer")?;
                refuse(below(x1391, 0), at1392, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1391, at1392)?;
            }
            "env" => {
                refuse(!(x1391.is_object()), at1392, "not object")?;
                refuse(fields_above(x1391, 128), at1392, "more than 128 fields")?;
                for (k1393, x1394) in x1391.as_object().into_iter().flatten() {
                    let at1395 = &At::Key(at1392, k1393);
                    refuse(!(x1394.is_string()), at1395, "not string")?;
                    refuse(
                        chars_above(x1394, 32768),
                        at1395,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1391.is_array()), at1392, "not array")?;
                refuse(items_above(x1391, 128), at1392, "more than 128 items")?;
                refuse(!unique(x1391), at1392, "items repeat")?;
                for (i, x1396) in x1391.as_array().into_iter().flatten().enumerate() {
                    let at1397 = &At::Index(at1392, i);
                    refuse(!(x1396.is_string()), at1397, "not string")?;
                    refuse(
                        chars_above(x1396, 256),
                        at1397,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1391)), at1392, "not integer")?;
                refuse(below(x1391, 0), at1392, "below 0")?;
                refuse(above(x1391, 4294967294), at1392, "above 4294967294")?;
            }
            _ => {
                return at1392.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1398, x1399) in v.as_object().into_iter().flatten() {
        let at1400 = &At::Key(at, k1398);
        match k1398.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1399)), at1400, "not integer")?;
                refuse(below(x1399, 1), at1400, "below 1")?;
                refuse(above(x1399, 32), at1400, "above 32")?;
            }
            _ => {
                return at1400.fail("unknown field");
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
    for (k1401, x1402) in v.as_object().into_iter().flatten() {
        let at1403 = &At::Key(at, k1401);
        match k1401.as_str() {
            "tenant_id" => {
                check_tenant_id(x1402, at1403)?;
            }
            "operation_id" => {
                check_operation_id(x1402, at1403)?;
            }
            "source" => {
                check_warm_source(x1402, at1403)?;
            }
            "key" => {
                check_warm_key(x1402, at1403)?;
            }
            _ => {
                return at1403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1404, x1405) in v.as_object().into_iter().flatten() {
        let at1406 = &At::Key(at, k1404);
        match k1404.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1405, at1406)?;
            }
            _ => {
                return at1406.fail("unknown field");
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
    for (k1407, x1408) in v.as_object().into_iter().flatten() {
        let at1409 = &At::Key(at, k1407);
        match k1407.as_str() {
            "reason" => {
                refuse(!(x1408.is_string()), at1409, "not string")?;
                refuse(
                    !(matches!(
                        x1408.as_str(),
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
                    at1409,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1408.is_string()), at1409, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1408)), at1409, "not integer")?;
            }
            _ => {
                return at1409.fail("unknown field");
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
        !fits(&RE_25, v),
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
    for (k1410, x1411) in v.as_object().into_iter().flatten() {
        let at1412 = &At::Key(at, k1410);
        match k1410.as_str() {
            "state" => {
                check_warm_resolution_state(x1411, at1412)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1411, at1412).is_ok())
                    + usize::from(x1411.is_null());
                refuse(
                    matched != 1,
                    at1412,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1411.is_string()), at1412, "not string")?;
            }
            _ => {
                return at1412.fail("unknown field");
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
    for (k1413, x1414) in v.as_object().into_iter().flatten() {
        let at1415 = &At::Key(at, k1413);
        match k1413.as_str() {
            "tenant_id" => {
                check_tenant_id(x1414, at1415)?;
            }
            "source" => {
                check_warm_source(x1414, at1415)?;
            }
            _ => {
                return at1415.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1416, x1417) in v.as_object().into_iter().flatten() {
        let at1418 = &At::Key(at, k1416);
        match k1416.as_str() {
            "kind" => {
                refuse(!(x1417.is_string()), at1418, "not string")?;
                refuse(
                    !(matches!(x1417.as_str(), Some("restore"))),
                    at1418,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1417.is_string()), at1418, "not string")?;
                refuse(chars_below(x1417, 1), at1418, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1417, 256),
                    at1418,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1418.fail("unknown field");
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
    for (k1419, x1420) in v.as_object().into_iter().flatten() {
        let at1421 = &At::Key(at, k1419);
        match k1419.as_str() {
            "tenant_id" => {
                check_tenant_id(x1420, at1421)?;
            }
            "sandbox_ids" => {
                refuse(!(x1420.is_array()), at1421, "not array")?;
                refuse(items_below(x1420, 1), at1421, "fewer than 1 items")?;
                refuse(items_above(x1420, 64), at1421, "more than 64 items")?;
                refuse(!unique(x1420), at1421, "items repeat")?;
                for (i, x1422) in x1420.as_array().into_iter().flatten().enumerate() {
                    let at1423 = &At::Index(at1421, i);
                    check_sandbox_id(x1422, at1423)?;
                }
            }
            _ => {
                return at1421.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1424, x1425) in v.as_object().into_iter().flatten() {
        let at1426 = &At::Key(at, k1424);
        match k1424.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1425, at1426)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1425, at1426)?;
            }
            _ => {
                return at1426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1427, x1428) in v.as_object().into_iter().flatten() {
        let at1429 = &At::Key(at, k1427);
        match k1427.as_str() {
            "results" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                for (i, x1430) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1431 = &At::Index(at1429, i);
                    check_warm_stock_kill_result(x1430, at1431)?;
                }
            }
            _ => {
                return at1429.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1432, x1433) in v.as_object().into_iter().flatten() {
        let at1434 = &At::Key(at, k1432);
        match k1432.as_str() {
            "sandboxes" => {
                refuse(!(x1433.is_array()), at1434, "not array")?;
                refuse(items_above(x1433, 1024), at1434, "more than 1024 items")?;
                for (i, x1435) in x1433.as_array().into_iter().flatten().enumerate() {
                    let at1436 = &At::Index(at1434, i);
                    check_warm_stock_listed(x1435, at1436)?;
                }
            }
            "truncated" => {
                refuse(!(x1433.is_boolean()), at1434, "not boolean")?;
            }
            _ => {
                return at1434.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1437, x1438) in v.as_object().into_iter().flatten() {
        let at1439 = &At::Key(at, k1437);
        match k1437.as_str() {
            "tenant_id" => {
                check_tenant_id(x1438, at1439)?;
            }
            "key" => {
                check_warm_key(x1438, at1439)?;
            }
            _ => {
                return at1439.fail("unknown field");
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
    for (k1440, x1441) in v.as_object().into_iter().flatten() {
        let at1442 = &At::Key(at, k1440);
        match k1440.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1441, at1442)?;
            }
            "node" => {
                check_node_id(x1441, at1442)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1441)), at1442, "not integer")?;
                refuse(below(x1441, 0), at1442, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1441.is_boolean()), at1442, "not boolean")?;
            }
            _ => {
                return at1442.fail("unknown field");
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
    for (k1443, x1444) in v.as_object().into_iter().flatten() {
        let at1445 = &At::Key(at, k1443);
        match k1443.as_str() {
            "tenant_id" => {
                check_tenant_id(x1444, at1445)?;
            }
            "template" => {
                refuse(!(x1444.is_string()), at1445, "not string")?;
                refuse(chars_below(x1444, 1), at1445, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1444, 256),
                    at1445,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1444, at1445)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1444, at1445).is_ok())
                    + usize::from(x1444.is_null());
                refuse(
                    matched != 1,
                    at1445,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1445.fail("unknown field");
            }
        }
    }
    Ok(())
}
